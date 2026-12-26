//! v5.2 DSH-05c / P0-3：交付报告引用、已处理答案的复验证据与收尾状态分类。

use crate::{
    memory::{self, decision::DecisionCardStatus},
    workflow::Task,
    workspace::Workspace,
};
use std::collections::BTreeSet;

fn tokenize_refs(text: &str, prefix: &str) -> Vec<String> {
    let mut refs = Vec::new();
    for word in text.split(|c: char| {
        !(c.is_ascii_alphanumeric() || c == ':' || c == '-' || c == '_' || c == '.')
    }) {
        if let Some(id) = word.strip_prefix(prefix)
            && !id.is_empty()
            && !refs.contains(&word.to_owned())
        {
            refs.push(word.to_owned());
        }
    }
    refs
}

fn case_owner(workspace: &Workspace, case_id: &str) -> Option<String> {
    let Ok(paths) = workspace.files(&workspace.data_path("manifests")) else {
        return None;
    };
    for path in paths {
        let Ok(text) = workspace.read(&path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<crate::delivery::ArtifactManifest>(&text) else {
            continue;
        };
        if manifest
            .verification_cases
            .iter()
            .any(|case| case.id == case_id)
        {
            return Some(manifest.id.clone());
        }
    }
    None
}

fn owner_passed(workspace: &Workspace, owner: &str) -> bool {
    crate::delivery::status(workspace, owner).is_ok_and(|v| v["passed"] == true)
}

/// 报告中的显式引用必须真实存在且属于本轮；旧报告、旧证据与其他任务结果不得冒用。
pub fn validate_references(workspace: &Workspace, task: &Task, text: &str) -> Vec<String> {
    let mut issues = Vec::new();
    let task_artifacts: BTreeSet<&str> =
        task.contract.artifacts.iter().map(String::as_str).collect();
    for id in tokenize_refs(text, "artifact:") {
        let id = id.strip_prefix("artifact:").unwrap_or("");
        if !task_artifacts.contains(id) {
            issues.push(format!("报告引用了非本轮产物：artifact:{id}"));
        } else if crate::delivery::read_manifest(workspace, id).is_err() {
            issues.push(format!("报告引用的产物未登记：artifact:{id}"));
        }
    }
    for id in tokenize_refs(text, "case:") {
        let id = id.strip_prefix("case:").unwrap_or("");
        if case_owner(workspace, id).is_none() {
            issues.push(format!("报告引用的验收用例不存在：case:{id}"));
        }
    }
    for id in tokenize_refs(text, "decision:") {
        let id = id.strip_prefix("decision:").unwrap_or("");
        let Ok(inventory) = memory::records(workspace) else {
            issues.push("决策记录不可读".into());
            break;
        };
        if !inventory.contains_key(id) {
            issues.push(format!("报告引用的决策不存在：decision:{id}"));
        }
    }
    let run_id = crate::workflow_autopilot::run_id_of(task);
    for token in tokenize_refs(text, "review:") {
        let Some(rest) = token.strip_prefix("review:") else {
            continue;
        };
        let Some(stem) = rest.strip_prefix(&format!("{run_id}-")) else {
            issues.push(format!("报告引用了其他轮次评审：review:{token}"));
            continue;
        };
        if !stem.starts_with('r') || !stem[1..].chars().all(|c| c.is_ascii_digit()) {
            issues.push(format!("评审引用格式无效：review:{token}"));
        }
    }
    issues
}

/// `applied_at` 只是声明；必须有真实存在且当前有效的复验证据（artifact:<id> / case:<id>）。
pub fn applied_answer_gaps(workspace: &Workspace, task: &Task) -> Vec<String> {
    let Ok(inventory) = memory::records(workspace) else {
        return Vec::new();
    };
    let mut gaps = Vec::new();
    for (id, hit) in &inventory {
        let Some(card) = &hit.record.decision_card else {
            continue;
        };
        if card.status != DecisionCardStatus::Answered || card.applied_at.is_none() {
            continue;
        }
        let related = task.contract.context_refs.iter().any(|item| item == id)
            || card
                .impact_scope
                .pages
                .iter()
                .chain(&card.impact_scope.sections)
                .chain(&card.impact_scope.rules)
                .any(|scope| !scope.is_empty() && task.contract.goal.contains(scope.as_str()));
        if !related {
            continue;
        }
        let note = card.applied_note.as_deref().unwrap_or("");
        let mut evidence = tokenize_refs(note, "artifact:");
        evidence.extend(tokenize_refs(note, "case:"));
        let mut valid = false;
        for token in evidence {
            let owner = if let Some(artifact_id) = token.strip_prefix("artifact:") {
                if task.contract.artifacts.contains(&artifact_id.to_owned())
                    && crate::delivery::read_manifest(workspace, artifact_id).is_ok()
                {
                    Some(artifact_id.to_owned())
                } else {
                    None
                }
            } else {
                token
                    .strip_prefix("case:")
                    .and_then(|case_id| case_owner(workspace, case_id))
            };
            if owner
                .as_deref()
                .is_some_and(|owner| owner_passed(workspace, owner))
            {
                valid = true;
                break;
            }
        }
        if !valid {
            gaps.push(format!(
                "{id}: 已回写 applied_at 但缺少当前有效的 artifact:/case: 复验证据"
            ));
        }
    }
    gaps
}

/// 区分等待决定、等待能力、执行失败、已验证与已签收。
pub fn finishing_state(workspace: &Workspace, task: &Task) -> String {
    let Ok(inventory) = memory::records(workspace) else {
        return "执行失败".into();
    };
    let open_l3 = inventory.values().any(|hit| {
        hit.record
            .decision_card
            .as_ref()
            .is_some_and(|card| card.blocking && card.status == DecisionCardStatus::Open)
    });
    let gate = crate::workflow_autopilot::finish_gates(workspace, task);
    if task.status == crate::workflow::TaskStatus::Completed && gate.is_ok() {
        let signed = !task.contract.artifacts.is_empty()
            && task.contract.artifacts.iter().all(|id| {
                let path = workspace.data_path(&format!("signoffs/{id}.json"));
                workspace.exists(&path).unwrap_or(false)
                    && workspace
                        .read(&path)
                        .ok()
                        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                        .and_then(|v| v["overall"]["decision"].as_str().map(str::to_owned))
                        == Some("approved".into())
            });
        return if signed { "已签收" } else { "已验证" }.into();
    }
    match gate {
        Ok(()) => {
            if task.status == crate::workflow::TaskStatus::Running {
                "已验证".into()
            } else if open_l3 {
                "等待决定".into()
            } else {
                "执行失败".into()
            }
        }
        Err(error) => match error.code.as_str() {
            "AUTOPILOT_REVIEW_ESCALATED" | "AUTOPILOT_ANSWERS_UNAPPLIED" => "等待决定".into(),
            "AUTOPILOT_REPORT_MISSING" | "AUTOPILOT_REVIEW_MISSING" => if open_l3 {
                "等待决定"
            } else {
                "等待能力"
            }
            .into(),
            _ => "执行失败".into(),
        },
    }
}
