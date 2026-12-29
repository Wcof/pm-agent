use super::*;
use crate::{
    contracts::{ChangeSet, FileChange, StudioError, StudioResult, digest},
    workspace::Workspace,
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

// ─────────────────────────── doc_compile_contract ───────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocCompileContractInput {
    pub path: String,
    /// true 时把确定性投影写入 rule_contract_path（默认同目录 <stem>.rules.json）
    #[serde(default)]
    pub write: Option<bool>,
    #[serde(default)]
    pub rule_contract_path: Option<String>,
}

pub(super) fn fatal_diagnostics(diagnostics: &[Value]) -> bool {
    diagnostics.iter().any(|diagnostic| {
        matches!(
            diagnostic["code"].as_str(),
            Some(
                "DUPLICATE_RULE_ID"
                    | "MISSING_RULE_FIELD"
                    | "INVALID_RULE_STATUS"
                    | "PRD_BOARD_UNBOUND"
            )
        )
    })
}

pub(super) fn default_rule_contract_path(path: &str) -> String {
    let normalized_path = norm(path);
    let path = Path::new(&normalized_path);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("prd");
    let parent = path
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    if parent.is_empty() {
        format!("{stem}.rules.json")
    } else {
        format!("{parent}/{stem}.rules.json")
    }
}

pub fn doc_compile_contract(root: &Path, input: &DocCompileContractInput) -> StudioResult<Value> {
    compile_for_run(root, input, None)
}

pub(super) fn compile_for_run(
    root: &Path,
    input: &DocCompileContractInput,
    run: Option<&str>,
) -> StudioResult<Value> {
    let write = input.write.unwrap_or(false);
    let workspace = if write {
        Workspace::open(root)?
    } else {
        Workspace::inspect(root)?
    };
    // The projection replaces the whole contract, so no chapter lease authorizes it.
    let _lease = if write {
        crate::workbench::requests::guard_doc_replacements(
            workspace.root(),
            &[text_change(norm(&input.path), String::new())],
            run,
        )?
    } else {
        Vec::new()
    };
    let revision = if write {
        Some(workspace.snapshot()?.revision)
    } else {
        None
    };
    let (text, _) = read_doc_text(workspace.root(), &input.path)?;
    let (mut result, contract) = project_contract(&workspace, input, &text)?;
    if let Some(revision) = revision
        && result["fatal"] == false
        && result["rule_count"] != 0
    {
        workspace.commit(document_change_set(revision, vec![contract]))?;
        result["written"] = json!(true);
    }
    Ok(result)
}

fn contract_path(input: &DocCompileContractInput, doc: &ParsedDoc) -> String {
    input
        .rule_contract_path
        .as_deref()
        .or_else(|| {
            doc.frontmatter
                .get("rule_contract_path")
                .and_then(Value::as_str)
        })
        .map(norm)
        .unwrap_or_else(|| default_rule_contract_path(&input.path))
}

// 使用待提交的正文做结构检查，避免在持有工作区写锁时重入读取或编译旧版本。
pub(super) fn project_contract(
    workspace: &Workspace,
    input: &DocCompileContractInput,
    text: &str,
) -> StudioResult<(Value, FileChange)> {
    let doc = parse_doc(text);
    let mut diagnostics = doc.diagnostics.clone();
    diagnostics.extend(crate::delivery::prd_template_diagnostics_for(
        workspace, text, None,
    )?);
    let target_norm = contract_path(input, &doc);
    checked_path(workspace.root(), &target_norm)?;
    if !target_norm.starts_with(&workspace.data_path("artifacts/"))
        || !target_norm.ends_with(".json")
    {
        return Err(StudioError::new(
            "PATH_REJECTED",
            target_norm,
            "规则契约须为业务产物目录下的 JSON 文件",
        ));
    }
    let fatal = fatal_diagnostics(&diagnostics);
    if !fatal && doc.rules.is_empty() {
        diagnostics.push(json!({
            "code": "EMPTY_RULE_PROJECTION", "severity": "warning",
            "message": "正文没有可编译的规则，不写入规则契约",
        }));
    }
    let structure_warnings = if document_template(text).is_none() {
        json!(["未声明 template：按自由文档宽容处理，不触发 4 条模板门禁"])
    } else {
        json!([])
    };
    let rules_json = serde_json::to_string_pretty(&doc.rules)?;
    let bytes = format!("{rules_json}\n");
    let contract_digest = digest(bytes.as_bytes());
    let result = json!({
        "path": target_norm,
        "digest": contract_digest,
        "rule_count": doc.rules.len(),
        "diagnostics": diagnostics,
        "structure_warnings": structure_warnings,
        "fatal": fatal,
        "written": false,
        "source_digest": digest(text.as_bytes()),
        "rules": doc.rules,
    });
    Ok((result, text_change(target_norm, bytes)))
}

pub(super) fn text_change(path: String, content: String) -> FileChange {
    FileChange {
        path,
        content,
        encoding: None,
        deleted: false,
    }
}

pub(super) fn document_change_set(
    expected_revision: String,
    changes: Vec<FileChange>,
) -> ChangeSet {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    ChangeSet {
        operation_id: format!("doc-{}-{stamp}", std::process::id()),
        expected_revision,
        changes,
        reason: "保存文档及其关联记录".into(),
    }
}

pub(super) fn no_contract_sync() -> Value {
    json!({"synced": false, "path": null, "rule_count": 0, "warning": null})
}

pub(super) fn bounded_history(history: &mut Value) -> StudioResult<String> {
    loop {
        let content = serde_json::to_string(history)?;
        if content.len() as u64 <= crate::workspace::MAX_FILE_BYTES {
            return Ok(content);
        }
        // 同时限制条数和字节数。至少保留最近一次撤销记录与当前检查点。
        if let Some(entries) = history["entries"].as_array_mut()
            && entries.len() > 1
        {
            entries.remove(0);
        } else if let Some(checkpoints) = history["checkpoints"].as_array_mut()
            && checkpoints.len() > 1
        {
            checkpoints.remove(0);
        } else {
            return Err(StudioError::new(
                "SIZE_LIMIT",
                "单次编辑历史超过 4 MiB",
                "拆分文档后重试",
            ));
        }
    }
}

// 同名文件也可能由其他文档或人工独立维护。只接续原稿在同一路径的完整投影。
fn matches_previous_projection(
    input: &DocCompileContractInput,
    before: &str,
    target: &str,
    stored: &Value,
) -> bool {
    let previous = parse_doc(before);
    !previous.rules.is_empty()
        && !fatal_diagnostics(&previous.diagnostics)
        && contract_path(input, &previous) == target
        && stored.as_array() == Some(&previous.rules)
}

/// 结构诊断允许保留草稿。通过诊断后的契约与历史、正文一同提交和恢复。
pub(super) fn save_document(
    workspace: &Workspace,
    revision: &str,
    path: &str,
    before: &str,
    text: &str,
    history: &mut Value,
    sync: bool,
) -> StudioResult<Value> {
    if norm(path).starts_with(&workspace.data_path("artifacts/reviews/")) {
        return Err(StudioError::new(
            "REVIEW_IMMUTABLE",
            path,
            "评审原件只读，答复请写入交付报告",
        ));
    }
    if text.len() as u64 > MAX_DOC_BYTES {
        return Err(StudioError::new("SIZE_LIMIT", path, "单文件上限 2 MiB"));
    }
    let mut changes = vec![text_change(norm(path), text.to_owned())];
    let mut status = no_contract_sync();
    if sync {
        let input = DocCompileContractInput {
            path: path.to_owned(),
            write: None,
            rule_contract_path: None,
        };
        match project_contract(workspace, &input, text) {
            Ok((result, contract)) => {
                status["path"] = json!(contract.path);
                status["rule_count"] = result["rule_count"].clone();
                if result["fatal"] == true {
                    status["warning"] = json!("规则契约未同步，请检查规则字段和画板绑定");
                } else if !workspace.exists(&contract.path)? {
                    if result["rule_count"] != 0 {
                        changes.push(contract);
                        status["synced"] = json!(true);
                    }
                } else if result["rule_count"] == 0 {
                    status["warning"] =
                        json!("正文没有可编译的规则，未同步。已保留原契约，请核对后复验");
                } else {
                    let stored =
                        serde_json::from_slice::<Value>(&workspace.read_bytes(&contract.path)?)
                            .unwrap_or(Value::Null);
                    if stored == result["rules"] {
                        status["synced"] = json!(true);
                    } else if matches_previous_projection(&input, before, &contract.path, &stored) {
                        changes.push(contract);
                        status["synced"] = json!(true);
                    } else {
                        status["warning"] = json!(
                            "已有规则与原稿不一致，未同步。已保留原契约，请核对后再决定是否重新编译"
                        );
                    }
                }
            }
            Err(error) if error.code == "PATH_REJECTED" => {
                status["warning"] = json!(format!("规则契约未同步，{}", error.next_action));
            }
            Err(error) => return Err(error),
        }
    }
    changes.push(text_change(history_path(path), bounded_history(history)?));
    workspace.commit_document(document_change_set(revision.to_owned(), changes))?;
    Ok(status)
}
