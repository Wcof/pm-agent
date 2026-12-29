use super::*;
use crate::{
    contracts::{StudioError, StudioResult, digest},
    workspace::Workspace,
};
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn doc_edit_impl(root: &Path, input: &DocEditInput, ui: bool) -> StudioResult<Value> {
    let root = root.canonicalize()?;
    if input.path.is_empty() {
        return Err(StudioError::new(
            "PATH_REJECTED",
            "",
            "传入项目内相对 Markdown 路径",
        ));
    }
    let workspace = Workspace::open(&root)?;
    let _lease = if ui {
        None
    } else {
        crate::workbench::requests::guard_doc_edit(&root, input)?
    };
    let dir = sidecar_dir(&root, &input.path)?;
    doc_edit_locked(&workspace, &dir, input, ui)
}

pub(super) fn doc_edit_locked(
    workspace: &Workspace,
    dir: &Path,
    input: &DocEditInput,
    ui: bool,
) -> StudioResult<Value> {
    let root = workspace.root();
    let revision = workspace.snapshot()?.revision;
    let (text, file_digest) = read_doc_text(root, &input.path)?;
    let save = |content: &str, history: &mut Value| {
        save_document(
            workspace,
            &revision,
            &input.path,
            &text,
            content,
            history,
            ui || input.sync_contract != Some(false),
        )
    };
    let mut history = read_history(dir)?;
    if history["entries"].is_null() {
        history["entries"] = json!([]);
    }
    if history["checkpoints"].is_null() {
        history["checkpoints"] = json!([]);
    }
    let action = input.action.as_str();
    let default_owner = if ui { "human" } else { "ai" };
    match action {
        "undo" | "redo" => {
            if !ui && input.owner.as_deref() == Some("human") {
                return Err(invalid(
                    "AI 通道不能撤销人工修改（owner=human）",
                    "仅工作台人工 UI 可撤销人工修改",
                ));
            }
            let owner = if ui {
                input.owner.as_deref().unwrap_or("human")
            } else {
                "ai"
            };
            if !matches!(owner, "human" | "ai") {
                return Err(invalid("owner 只能是 human 或 ai", "使用默认 owner"));
            }
            let entries = history["entries"].as_array_mut().unwrap();
            let index = if action == "undo" {
                entries
                    .iter()
                    .rposition(|entry| entry["owner"] == owner && entry["undone"] != true)
            } else {
                entries
                    .iter()
                    .rposition(|entry| entry["owner"] == owner && entry["undone"] == true)
            };
            let Some(index) = index else {
                return Ok(json!({"undone": false, "file_digest": file_digest}));
            };
            let entry = entries[index].clone();
            let expected = if action == "undo" {
                entry["after_digest"].as_str().unwrap_or("")
            } else {
                entry["before_digest"].as_str().unwrap_or("")
            };
            if expected != file_digest {
                return Err(StudioError::new(
                    "UNDO_CONFLICT",
                    "文档在撤销前已再次变化",
                    "重新读取后重试",
                ));
            }
            let target = if action == "undo" {
                entry["before"].as_str().unwrap_or("")
            } else {
                entry["after"].as_str().unwrap_or("")
            };
            entries[index]["undone"] = json!(action == "undo");
            let updated = entries[index].clone();
            let sync = save(target, &mut history)?;
            return Ok(
                json!({"changed":true, "contract_sync":sync, "undone": action == "undo", "redo": action == "redo", "entry": updated, "file_digest": digest(target.as_bytes())}),
            );
        }
        "undo_group" => {
            let group_id = input
                .group_id
                .as_deref()
                .ok_or_else(|| invalid("undo_group 需要 group_id", "传入 group_id"))?;
            let checkpoints = history["checkpoints"].as_array_mut().unwrap();
            let index = checkpoints
                .iter()
                .position(|item| item["group_id"] == group_id)
                .ok_or_else(|| StudioError::new("GROUP_NOT_FOUND", group_id, "没有对应检查点"))?;
            let checkpoint = &mut checkpoints[index];
            if let Some(actor) = input.actor_id.as_deref()
                && checkpoint["actor_id"].as_str() != Some(actor)
            {
                return Err(StudioError::new(
                    "GROUP_OWNERSHIP_MISMATCH",
                    group_id,
                    "group_id 不属于该 actor_id",
                ));
            }
            if checkpoint["interrupted"].as_bool() == Some(true) {
                return Err(StudioError::new(
                    "UNDO_CONFLICT",
                    group_id,
                    "该轮次中途被人类修改（interrupted），拒绝覆盖",
                ));
            }
            if checkpoint["after_digest"].as_str() != Some(file_digest.as_str()) {
                checkpoint["interrupted"] = json!(true);
                save_sidecar_json(dir, "history.json", &history)?;
                return Err(StudioError::new(
                    "UNDO_CONFLICT",
                    group_id,
                    "该轮次之后文档又发生变化，拒绝覆盖",
                ));
            }
            let before = checkpoint["before"].as_str().unwrap_or("").to_owned();
            checkpoint["undone"] = json!(true);
            for entry in history["entries"].as_array_mut().unwrap() {
                if entry["group_id"] == group_id {
                    entry["undone"] = json!(true);
                }
            }
            let sync = save(&before, &mut history)?;
            return Ok(
                json!({"changed":true, "contract_sync":sync, "undone_group": true, "group_id": group_id, "file_digest": digest(before.as_bytes())}),
            );
        }
        "accept_group" => {
            let group_id = input
                .group_id
                .as_deref()
                .ok_or_else(|| invalid("accept_group 需要 group_id", "传入 group_id"))?;
            let checkpoints = history["checkpoints"].as_array_mut().unwrap();
            let checkpoint = checkpoints
                .iter_mut()
                .find(|item| item["group_id"] == group_id)
                .ok_or_else(|| StudioError::new("GROUP_NOT_FOUND", group_id, "没有对应检查点"))?;
            checkpoint["accepted"] = json!(true);
            checkpoint["accepted_at"] = json!(now_ms());
            save_sidecar_json(dir, "history.json", &history)?;
            return Ok(json!({"accepted": true, "group_id": group_id, "file_digest": file_digest}));
        }
        "comment_add" | "comment_resolve" | "comment_delete" => {
            let mut comments = read_comments(dir);
            let items = comments["comments"].as_array_mut().unwrap();
            if action == "comment_add" {
                let anchor = require_anchor(input)?;
                require_section(&parse_doc(&text), anchor)?;
                let body = input
                    .text
                    .clone()
                    .or_else(|| input.comment_text.clone())
                    .or_else(|| input.content.clone())
                    .unwrap_or_default();
                if body.trim().is_empty() || body.chars().count() > 4000 {
                    return Err(invalid("批注内容需 1 至 4000 字符", "填写批注"));
                }
                let comment = json!({
                    "id": format!("comment-{}", &digest(format!("{}:{}:{}", anchor, body, now_ms()).as_bytes())[..12]),
                    "anchor": anchor,
                    "text": body,
                    "author": input.author.clone().unwrap_or_else(|| "human".into()),
                    "created_at": now_ms(),
                    "resolved": false,
                    "resolved_at": null,
                });
                items.push(comment.clone());
                save_sidecar_json(dir, "comments.json", &comments)?;
                return Ok(json!({"comment": comment, "file_digest": file_digest}));
            }
            let comment_id = input
                .comment_id
                .as_deref()
                .ok_or_else(|| invalid("需要 comment_id", "传入 comment_id"))?;
            let index = items
                .iter()
                .position(|item| item["id"] == comment_id)
                .ok_or_else(|| {
                    StudioError::new(
                        "COMMENT_NOT_FOUND",
                        comment_id,
                        "先用 doc_read comments 查看批注",
                    )
                })?;
            if action == "comment_resolve" {
                items[index]["resolved"] = json!(true);
                items[index]["resolved_at"] = json!(now_ms());
                let comment = items[index].clone();
                save_sidecar_json(dir, "comments.json", &comments)?;
                return Ok(json!({"comment": comment, "file_digest": file_digest}));
            }
            items.remove(index);
            save_sidecar_json(dir, "comments.json", &comments)?;
            return Ok(json!({"deleted": comment_id, "file_digest": file_digest}));
        }
        _ => {}
    }

    // expected_digest + 同文件跨章节自动 rebase。
    let mut rebased = false;
    if let Some(expected) = input.expected_digest.as_deref()
        && expected != file_digest
    {
        let baseline = history_snapshot_baseline(&history, expected).ok_or_else(|| {
            StudioError::new(
                "REVISION_CONFLICT",
                "expected_digest 已过期",
                "重新读取文档后再编辑",
            )
        })?;
        let old = parse_doc(&baseline);
        let now = parse_doc(&text);
        let anchor = rebase_anchor(input).ok_or_else(|| {
            StudioError::new(
                "REVISION_CONFLICT",
                "缺少可重定位的 anchor",
                "重新读取文档后再编辑",
            )
        })?;
        let own_only = input.own_only.unwrap_or(false);
        match (
            text_by_anchor(&old, &anchor, own_only),
            text_by_anchor(&now, &anchor, own_only),
        ) {
            (Some(old_text), Some(new_text)) if old_text == new_text => {}
            (Some(_), Some(_)) => {
                return Err(StudioError::new(
                    "REVISION_CONFLICT",
                    "目标章节已被并发修改",
                    "重新读取后再编辑",
                ));
            }
            (None, None) => {}
            _ => {
                return Err(StudioError::new(
                    "REVISION_CONFLICT",
                    "目标章节已被删除或新增",
                    "重新读取后再编辑",
                ));
            }
        }
        rebased = true;
    }

    if !ui && input.owner.as_deref() == Some("human") {
        return Err(invalid(
            "AI 通道不能伪造 owner=human",
            "CLI/MCP 调用请使用默认 owner=ai",
        ));
    }
    let owner = if ui {
        input.owner.as_deref().unwrap_or(default_owner)
    } else {
        "ai"
    };
    if !matches!(owner, "human" | "ai") {
        return Err(invalid("owner 只能是 human 或 ai", "使用默认 owner"));
    }
    let actor_id = input.actor_id.clone().unwrap_or_else(|| {
        if owner == "human" {
            "human".into()
        } else {
            "ai".into()
        }
    });
    let summary = input
        .summary
        .clone()
        .unwrap_or_else(|| input.action.clone());
    let (new_text, changed) = if action == "batch" {
        let ops = input.ops.clone().unwrap_or_default();
        if ops.is_empty() || ops.len() > MAX_BATCH {
            return Err(invalid("batch 需要 1 至 32 条操作", "传入 ops"));
        }
        let mut working = text.clone();
        for (index, op_value) in ops.iter().enumerate() {
            let mut op: DocEditInput =
                serde_json::from_value(op_value.clone()).map_err(|error| {
                    invalid(
                        format!("batch 第 {} 条无效：{error}", index + 1),
                        "检查 ops 内字段",
                    )
                })?;
            if op.path.is_empty() {
                op.path = input.path.clone();
            }
            if matches!(
                op.action.as_str(),
                "comment_add"
                    | "comment_resolve"
                    | "comment_delete"
                    | "set_lock"
                    | "undo"
                    | "redo"
                    | "undo_group"
                    | "accept_group"
                    | "batch"
            ) {
                return Err(invalid(
                    "batch 只接受内容编辑动作",
                    "拆出批注/锁/撤销等外层操作",
                ));
            }
            working = apply_single_edit(&working, &op, ui)?;
        }
        (working, true)
    } else {
        let new_text = apply_single_edit(&text, input, ui)?;
        let changed = new_text != text;
        (new_text, changed)
    };

    // 原稿逐字相同时仍可补齐缺失的规则契约。重复提交不增加编辑历史，也不替换现有契约。
    let mut changed = changed;
    let contract_sync = if changed {
        let mut entry = history_entry(
            &text,
            &new_text,
            owner,
            &actor_id,
            input.group_id.as_deref(),
            &summary,
        );
        let mut anchors: Vec<String> = Vec::new();
        if let Some(anchor) = input.anchor.as_deref() {
            anchors.push(anchor.to_owned());
        }
        if let Some(ops) = input.ops.as_deref() {
            for op in ops {
                if let Some(anchor) = op.get("anchor").and_then(Value::as_str) {
                    anchors.push(anchor.to_owned());
                }
            }
        }
        entry["anchors"] = json!(anchors);
        let entry_id = entry["id"].as_str().unwrap_or("").to_owned();
        history["entries"].as_array_mut().unwrap().push(entry);
        while history["entries"].as_array().unwrap().len() > HISTORY_LIMIT {
            history["entries"].as_array_mut().unwrap().remove(0);
        }
        if owner == "ai"
            && let Some(group_id) = input.group_id.as_deref()
        {
            touch_checkpoint(
                &mut history,
                group_id,
                &actor_id,
                owner,
                &text,
                &new_text,
                &entry_id,
                &summary,
            )?;
        }
        save(&new_text, &mut history)?
    } else if (ui || input.sync_contract != Some(false))
        && let Ok((info, contract)) = contract::project_contract(
            workspace,
            &DocCompileContractInput {
                path: input.path.clone(),
                write: None,
                rule_contract_path: None,
            },
            &text,
        )
        && info["fatal"] == false
        && info["rule_count"] != 0
        && !workspace.exists(&contract.path)?
    {
        let result = save(&text, &mut history)?;
        changed = result["synced"] == true;
        result
    } else {
        no_contract_sync()
    };
    let final_digest = digest(new_text.as_bytes());
    Ok(json!({
        "path": norm(&input.path),
        "action": action,
        "file_digest": final_digest,
        "contract_sync": contract_sync,
        "changed": changed,
        "rebased": rebased,
        "owner": owner,
        "group_id": input.group_id,
        "summary": summary,
        "entry_count": history["entries"].as_array().map_or(0, Vec::len),
    }))
}

pub fn doc_edit(root: &Path, input: &DocEditInput) -> StudioResult<Value> {
    if input.action == "compile_contract" {
        return contract::compile_for_run(
            root,
            &DocCompileContractInput {
                path: input.path.clone(),
                write: input.write,
                rule_contract_path: input.rule_contract_path.clone(),
            },
            input.run_id.as_deref(),
        );
    }
    doc_edit_impl(root, input, false)
}

/// 仅工作台人工编辑可以操作锁定章节，和 Agent 共用相同的 M1 事务。
pub fn doc_edit_ui(root: &Path, input: &DocEditInput) -> StudioResult<Value> {
    doc_edit_impl(root, input, true)
}

/// Studio「清单 / 流程」空态的一键标准骨架：走 M1 原子提交，已存在则绝不覆盖。
pub fn doc_create_scaffold(root: &Path, template: &str) -> StudioResult<Value> {
    let (file_name, content) = match template {
        "feature-list" => (
            "feature-list.md",
            include_str!("../../.agents/skills/pm-studio/references/templates/feature-list.md"),
        ),
        "business-flow" => (
            "business-flow.md",
            include_str!("../../.agents/skills/pm-studio/references/templates/business-flow.md"),
        ),
        other => {
            return Err(invalid(
                format!("未知骨架模板 {other}"),
                "template 使用 feature-list 或 business-flow",
            ));
        }
    };
    let workspace = crate::workspace::Workspace::open(root)?;
    let path = format!("{}/{}", workspace.data_path("artifacts"), file_name);
    let full = checked_path(workspace.root(), &path)?;
    if full.exists() {
        return Ok(json!({
            "created": false, "exists": true, "path": path, "template": template
        }));
    }
    let revision = workspace.snapshot()?.revision;
    let seed = digest(format!("{template}:{revision}:{}", std::process::id()).as_bytes());
    let mut operation_id = format!("doc-scaffold-{}-{}", template.replace('-', ""), &seed[..12]);
    let mut attempt = 0u32;
    while checked_path(
        workspace.root(),
        &format!(".pm-studio/transactions/{operation_id}.json"),
    )?
    .exists()
    {
        attempt += 1;
        operation_id = format!(
            "doc-scaffold-{}-{}-{attempt}",
            template.replace('-', ""),
            &seed[..12]
        );
    }
    let receipt = workspace.commit(crate::contracts::ChangeSet {
        operation_id,
        expected_revision: revision,
        reason: format!("创建 {template} 标准骨架"),
        changes: vec![crate::contracts::FileChange {
            path: path.clone(),
            content: content.to_owned(),
            encoding: None,
            deleted: false,
        }],
    })?;
    Ok(json!({
        "created": true,
        "exists": false,
        "path": path,
        "template": template,
        "bytes": content.len(),
        "revision": receipt.revision,
    }))
}
