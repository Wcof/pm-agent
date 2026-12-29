use crate::{contracts::StudioResult, workspace::Workspace};
use serde_json::{Value, json};

pub(super) fn project_open_summary(
    root: &std::path::Path,
    input: super::OpenInput,
) -> StudioResult<Value> {
    let budget = input.context_budget.unwrap_or(2000);
    if !(256..=20000).contains(&budget)
        || (input.query.is_none() && input.context_budget.is_some())
        || input.query.as_ref().is_some_and(|q| {
            input.initialize.is_some() || q.trim().is_empty() || q.chars().count() > 512
        })
    {
        return Err(crate::contracts::StudioError::new(
            "INVALID_INPUT",
            "开局查询参数无效",
            "已有项目使用 1–512 字符 query，可选 context_budget 256–20000。初始化请单独调用",
        ));
    }
    if let Some(config) = input.initialize {
        return Ok(serde_json::to_value(Workspace::initialize(root, config)?)?);
    }
    let workspace = &Workspace::open_readonly(root)?;
    let current = workspace.snapshot()?;
    let revision = &current.revision;
    let mut snapshot = serde_json::to_value(&current)?;
    let mut doc_count = 0;
    let artifact_root = workspace.data_path("artifacts");
    let prefix = format!("{artifact_root}/");
    let mut docs = Vec::new();
    let mut prototype_dirs = std::collections::BTreeSet::new();
    let mut features_summary: Option<Value> = None;
    let mut flow_docs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut total_diagrams = 0usize;
    for path in workspace.files(&artifact_root)? {
        let Some(relative) = path.strip_prefix(&prefix) else {
            continue;
        };
        let parts = relative.split('/').collect::<Vec<_>>();
        if parts
            .iter()
            .any(|part| matches!(*part, ".evidence" | ".cache" | "node_modules"))
        {
            continue;
        }
        if path.to_ascii_lowercase().ends_with(".md") {
            doc_count += 1;
            if docs.len() < 12 {
                docs.push(path.clone());
            }
        }
        let small_markdown = path.to_ascii_lowercase().ends_with(".md")
            && std::fs::metadata(workspace.root().join(&path))
                .is_ok_and(|meta| meta.len() <= 512 * 1024);
        if small_markdown && let Ok(text) = workspace.read(&path) {
            if features_summary.is_none()
                && let Some(mut stats) = crate::doc::feature_list_summary(&text)
            {
                stats["doc"] = json!(path);
                features_summary = Some(stats);
            }
            let diagrams = crate::doc::mermaid_block_count(&text);
            if diagrams > 0 {
                flow_docs.insert(path.clone());
                total_diagrams += diagrams;
            }
        }
        if let Some(directory) = parts.first().filter(|_| parts.len() > 1) {
            let lower = relative.to_ascii_lowercase();
            if lower.ends_with(".html") || lower.ends_with("/canvas.json") || lower == "canvas.json"
            {
                prototype_dirs.insert(format!("{artifact_root}/{directory}"));
            }
        }
    }
    let pending_requests = workspace
        .exists(".pm-studio/workbench/requests.json")?
        .then(|| workspace.read(".pm-studio/workbench/requests.json").ok())
        .flatten()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|state| {
            state["requests"].as_array().map(|items| {
                items
                    .iter()
                    .filter(|item| item["status"] == "pending")
                    .count()
            })
        })
        .unwrap_or(0);
    let mut active_tasks = Vec::new();
    let mut active_task_count = 0;
    let mut issues = Vec::new();
    let mut issue_count = 0;
    for path in workspace.files(".pm-studio/runs")? {
        let Some(id) = path
            .strip_prefix(".pm-studio/runs/")
            .and_then(|p| p.strip_suffix(".json"))
        else {
            continue;
        };
        match crate::workflow::read_task(workspace, id) {
            Ok(task) if task.status == crate::workflow::TaskStatus::Running => {
                active_task_count += 1;
                if active_tasks.len() < 8 {
                    let mut item = json!({"id":task.id,"stage":task.stage,"change_tier":task.contract.change_tier});
                    if let Some(run) = task.contract.run_id {
                        item["run_id"] = json!(run);
                    }
                    active_tasks.push(item);
                }
            }
            Err(e) => {
                issue_count += 1;
                if issues.len() < 8 {
                    issues.push(json!({"path":path,"code":e.code}));
                }
            }
            _ => {}
        }
    }
    let prototype_dir_count = prototype_dirs.len();
    let prototype_dir_list = prototype_dirs.into_iter().take(8).collect::<Vec<_>>();
    let mut summary = json!({
        "docs": docs,
        "prototype_dirs": prototype_dir_list.clone(),
        "pending_requests": pending_requests,
        "active_tasks": active_tasks,
    });
    if doc_count > docs.len()
        || active_task_count > active_tasks.len()
        || issue_count > 0
        || prototype_dir_count > prototype_dir_list.len()
    {
        summary["doc_count"] = json!(doc_count);
        summary["active_task_count"] = json!(active_task_count);
        summary["prototype_dir_count"] = json!(prototype_dir_count);
        summary["task_read_issues"] = json!({"total":issue_count,"items":issues});
        summary["truncated"] = json!(true);
        summary["read_more"] = json!({"tasks":{"tool":"task_list","arguments":{"status":"running"}},"artifacts":artifact_root});
    }
    if let Some(features) = features_summary {
        summary["features"] = features;
    }
    if !flow_docs.is_empty() {
        summary["flows"] = json!({
            "docs": flow_docs.into_iter().collect::<Vec<_>>(),
            "total_diagrams": total_diagrams,
        });
    }
    if prototype_dir_count > 1 {
        let mut warnings = crate::canvas_diag::multiple_canvas_warnings(workspace)?;
        if warnings.is_empty() {
            warnings.push(crate::canvas_diag::multiple_canvas_warning(
                &prototype_dir_list,
            ));
        }
        summary["warnings"] = json!(warnings);
        summary["primary_prototype_dir"] = json!(crate::canvas_diag::primary_prototype_dir(
            workspace,
            &prototype_dir_list
        )?);
    }
    let handoff = crate::memory::local::handoff(workspace);
    if handoff["requires_local_review"] == true {
        summary["handoff"] = handoff;
    }
    let records = crate::memory::records(workspace);
    if let Some(query) = input.query {
        let inventory = records.as_ref().map_err(Clone::clone)?;
        let context = crate::memory::retrieval::from_records(
            workspace,
            inventory,
            &query,
            8,
            budget,
            &[],
            false,
        )?;
        let methods = crate::capabilities::search_with_steps(&query, 3, true)?;
        snapshot["focus"] = json!({"query":query,"context":crate::workflow::brief_context(context),"methods":methods});
    }
    if let Ok(inventory) = &records {
        let overview = crate::memory::retrieval::overview(inventory);
        if overview["total"] != 0 {
            summary["memory"] = overview;
        }
    }
    if let Some(decisions) = decisions_summary(records) {
        summary["decisions"] = decisions;
    }
    if let Some(adoption) = crate::adoption::summary_for_workspace(workspace) {
        summary["adoption"] = adoption;
    }
    snapshot["summary"] = crate::recovery::with_summary(summary, workspace.root(), revision);
    Ok(snapshot)
}

fn decision_rank(card: &crate::memory::DecisionCard) -> u8 {
    use crate::memory::{DecisionCardStatus as Status, DecisionLevel as Level};
    if card.needs_apply() {
        return 0;
    }
    match (card.level, card.status) {
        (Level::L3, Status::Open) => 1,
        (Level::L2, Status::Open) => 2,
        (Level::L3, Status::Answered) => 3,
        (Level::L2, Status::Answered) => 4,
        (Level::L1, Status::Logged) => 5,
        _ => 6,
    }
}

/// v5.1 WP1：开局总览的决策分级摘要；无 decision_card 的老项目不附加该键。
fn decisions_summary(
    records: StudioResult<std::collections::BTreeMap<String, crate::memory::ContextHit>>,
) -> Option<Value> {
    use crate::memory::{DecisionCardStatus as Status, DecisionLevel as Level};
    let inventory = match records {
        Ok(inventory) => inventory,
        Err(error) => {
            return Some(json!({
                "status": "read_error",
                "error": {"code": error.code, "message": error.message, "next_action": error.next_action},
                "total": null, "shown": 0, "truncated": false,
                "open_l3": null, "open_l2": null, "logged_l1": null,
                "answered": null, "diverged": null, "pending_apply": null,
                "items": [],
            }));
        }
    };
    let mut cards: Vec<(&str, &crate::memory::DecisionCard)> = inventory
        .values()
        .filter(|hit| !hit.id.starts_with("personal-"))
        .filter_map(|hit| {
            hit.record
                .decision_card
                .as_ref()
                .map(|card| (hit.id.as_str(), card))
        })
        .collect();
    if cards.is_empty() {
        return Some(json!({
            "status": "empty", "total": 0, "shown": 0, "truncated": false, "remaining": 0,
            "remaining_ids": [],
            "open_l3": 0, "open_l2": 0, "logged_l1": 0, "answered": 0,
            "diverged": 0, "pending_apply": 0, "items": [],
        }));
    }
    let total = cards.len();
    let mut open_l3 = 0;
    let mut open_l2 = 0;
    let mut logged_l1 = 0;
    let mut answered = 0;
    let mut diverged = 0;
    let mut pending_apply = 0;
    for (_, card) in &cards {
        if card.level == Level::L3 && card.status == Status::Open {
            open_l3 += 1;
        }
        if card.level == Level::L2 && card.status == Status::Open {
            open_l2 += 1;
        }
        if card.level == Level::L1 && card.status == Status::Logged {
            logged_l1 += 1;
        }
        if card.status == Status::Answered {
            answered += 1;
        }
        if card.diverged_from_proceeded() {
            diverged += 1;
        }
        if card.needs_apply() {
            pending_apply += 1;
        }
    }
    cards.sort_by(|a, b| {
        decision_rank(a.1)
            .cmp(&decision_rank(b.1))
            .then(a.0.cmp(b.0))
    });
    let items: Vec<Value> = cards
        .iter()
        .take(32)
        .map(|(id, card)| {
            json!({
                "id": id,
                "level": card.level,
                "status": card.status,
                "blocking": card.blocking,
                "question": card.question,
                "recommended": card.recommended,
                "proceeded_with": card.proceeded_with,
                "answer": card.answer,
                "diverged_from_proceeded": card.diverged_from_proceeded(),
                "needs_apply": card.needs_apply(),
                "applied_at": card.applied_at,
                "applied_note": card.applied_note,
                "impact_scope": card.impact_scope,
            })
        })
        .collect();
    let shown = items.len();
    let remaining_ids: Vec<&str> = cards.iter().skip(shown).map(|(id, _)| *id).collect();
    Some(json!({
        "status": "ok",
        "total": total,
        "shown": shown,
        "truncated": total > shown,
        "remaining": total - shown,
        "remaining_ids": remaining_ids,
        "open_l3": open_l3,
        "open_l2": open_l2,
        "logged_l1": logged_l1,
        "answered": answered,
        "diverged": diverged,
        "pending_apply": pending_apply,
        "items": items,
    }))
}
