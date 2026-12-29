//! v5.2 DSH-05c / P0-3：交付报告引用、已处理答案的复验证据与收尾状态分类。

use crate::{
    memory::{self, decision::DecisionCardStatus},
    workflow::Task,
    workflow_autopilot::DeliveryChecks,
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

/// 老式短引用只在整个项目内唯一时可解析。限定引用也必须核对真实登记。
pub(crate) fn case_owner(
    workspace: &Workspace,
    reference: &str,
    task: Option<&Task>,
) -> Option<String> {
    let (owner, case_id) = reference
        .split_once(':')
        .map_or((None, reference), |(o, c)| (Some(o), c));
    let mut found = None;
    for path in workspace.files(&workspace.data_path("manifests")).ok()? {
        if !path.ends_with(".json") {
            continue;
        }
        let id = path.rsplit('/').next()?.strip_suffix(".json")?;
        if owner.is_some_and(|name| name != id) {
            continue;
        }
        let manifest = crate::delivery::read_manifest(workspace, id).ok()?;
        if manifest
            .verification_cases
            .iter()
            .any(|case| case.id == case_id)
            && found.replace(manifest.id).is_some()
        {
            return None;
        }
    }
    found.filter(|id| task.is_none_or(|t| t.contract.artifacts.contains(id)))
}

/// 报告中的显式引用必须真实存在且属于本轮；旧报告、旧证据与其他任务结果不得冒用。
pub fn validate_references(workspace: &Workspace, task: &Task, text: &str) -> Vec<String> {
    references_with_checks(DeliveryChecks::live(workspace), task, text)
}

pub(crate) fn references_with_checks(
    checks: DeliveryChecks<'_>,
    task: &Task,
    text: &str,
) -> Vec<String> {
    let workspace = checks.workspace;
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
        if !case_owner(workspace, id, Some(task)).is_some_and(|owner| checks.passed(&owner)) {
            issues.push(format!(
                "报告引用的验收用例不存在、归属不明或当前未通过：case:{id}"
            ));
        }
    }
    for id in tokenize_refs(text, "decision:") {
        let id = id.strip_prefix("decision:").unwrap_or("");
        let Ok(inventory) = memory::records(workspace) else {
            issues.push("决策记录不可读".into());
            break;
        };
        if !inventory.get(id).is_some_and(|hit| {
            hit.record
                .decision_card
                .as_ref()
                .is_some_and(|card| crate::review_policy::related(task, id, card))
                || (hit.record.kind == memory::RecordKind::Decision && task.inputs.contains_key(id))
        }) {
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
        if !matches!(stem, "r1" | "r2")
            || !crate::workflow_review::valid_reference(
                workspace,
                task,
                if stem == "r1" { 1 } else { 2 },
            )
        {
            issues.push(format!("评审引用无效或缺隔离原件：{token}"));
        }
    }
    issues
}

/// `applied_at` 只是声明；必须有真实存在且当前有效的复验证据（artifact:<id> / case:<id>）。
pub fn applied_answer_gaps(workspace: &Workspace, task: &Task) -> Vec<String> {
    answers_with_checks(DeliveryChecks::live(workspace), task)
}

pub(crate) fn answers_with_checks(checks: DeliveryChecks<'_>, task: &Task) -> Vec<String> {
    let workspace = checks.workspace;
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
        let related = crate::review_policy::related(task, id, card);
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
                    .and_then(|case_id| case_owner(workspace, case_id, Some(task)))
            };
            if owner.as_deref().is_some_and(|owner| checks.passed(owner)) {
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

pub(crate) fn state_with_policy(
    workspace: &Workspace,
    task: &Task,
    policy: &serde_json::Value,
) -> String {
    if task.status != crate::workflow::TaskStatus::Cancelled && policy["state"] == "escalated" {
        "等待决定".into()
    } else {
        finishing_state(workspace, task)
    }
}

/// 区分进行中、待评审、等待决定、等待能力、执行失败、已验证与已签收。
///
/// 运行中的任务尚未写报告是正常状态，不是"等待能力"；只有评审/报告齐备
/// 通过门禁才可显示"已验证"，人工签收仍单独判定。
pub fn finishing_state(workspace: &Workspace, task: &Task) -> String {
    if task.status == crate::workflow::TaskStatus::Cancelled {
        return "已取消".into();
    }
    let Ok(open_l3) = blocking_decision(workspace, task) else {
        return "执行失败".into();
    };
    if task.status == crate::workflow::TaskStatus::Completed
        || task.status == crate::workflow::TaskStatus::Running
    {
        let gate = crate::workflow_autopilot::finish_gates(workspace, task);
        if gate.is_ok() {
            if !task.contract.autopilot && task.status == crate::workflow::TaskStatus::Running {
                return "进行中".into();
            }

            if task
                .contract
                .artifacts
                .iter()
                .any(|id| !DeliveryChecks::live(workspace).passed(id))
                || crate::memory::records(workspace).is_ok_and(|records| {
                    !crate::workflow::invalidated_inputs(workspace, task, &records).is_empty()
                })
            {
                return "待复验".into();
            }
            let signed = task.status == crate::workflow::TaskStatus::Completed
                && !task.contract.artifacts.is_empty()
                && task.contract.artifacts.iter().all(|id| {
                    crate::delivery::read_manifest(workspace, id)
                        .and_then(|m| crate::delivery::signoff::view(workspace, &m))
                        .is_ok_and(|v| {
                            v["overall"]["decision"] == "approved" && v["overall"]["stale"] == false
                        })
                });
            return if signed { "已签收" } else { "已验证" }.into();
        }
        if open_l3 {
            return "等待决定".into();
        }
        if task.status == crate::workflow::TaskStatus::Running
            && !task.contract.autopilot
            && !task.results.contains_key("delivery")
        {
            return "进行中".into();
        }
        if let Err(error) = gate {
            return match error.code.as_str() {
                "AUTOPILOT_REVIEW_ESCALATED" | "AUTOPILOT_ANSWERS_UNAPPLIED" => "等待决定".into(),
                "AUTOPILOT_REVIEW_MISSING"
                | "AUTOPILOT_REVIEW_INVALID"
                | "AUTOPILOT_REVIEW_UNRESOLVED"
                | "AUTOPILOT_REVIEW_ISOLATION_INVALID" => "待评审".into(),
                "AUTOPILOT_REVIEW_ROUND_LIMIT" => "等待决定".into(),
                _ => {
                    if task.status == crate::workflow::TaskStatus::Running {
                        "进行中".into()
                    } else {
                        "执行失败".into()
                    }
                }
            };
        }
    }
    match task.status {
        crate::workflow::TaskStatus::WaitingInput => "等待决定".into(),
        crate::workflow::TaskStatus::WaitingCapability => "等待能力".into(),
        crate::workflow::TaskStatus::Running => "进行中".into(),
        _ => "执行失败".into(),
    }
}

pub(crate) fn blocking_decision(
    ws: &Workspace,
    task: &Task,
) -> crate::contracts::StudioResult<bool> {
    Ok(memory::records(ws)?.iter().any(|(id, hit)| {
        hit.record.decision_card.as_ref().is_some_and(|card| {
            let scope = &card.impact_scope;
            card.blocking
                && card.status == DecisionCardStatus::Open
                && (crate::review_policy::related(task, id, card)
                    || (scope.pages.is_empty()
                        && scope.sections.is_empty()
                        && scope.rules.is_empty()
                        && task.contract.autopilot
                        && task.contract.change_tier == crate::workflow::ChangeTier::FullDelivery))
        })
    }))
}
