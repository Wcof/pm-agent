//! v5.2 DSH-05c / P0-2：本期承诺对账与用户认可的范围变更依据。
//!
//! 原则：AI 在 `basis` 里写的自由文本只是建议，不是用户同意；
//! 只有真实的人类已答决策卡（`decision_card.status = answered`）才能把
//! 已承诺的验收项或功能移出本期，且必须明确指向被移出的对象。

use crate::{
    memory::{self, decision::DecisionCardStatus},
    workflow::Task,
    workspace::Workspace,
};
use std::collections::{BTreeMap, BTreeSet};

fn contains_needle(haystack: &str, needle: &str) -> bool {
    let needle = needle.trim();
    if needle.is_empty() {
        return false;
    }
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// 人类已答决策卡的可核文本（答案、说明、影响范围、正文）。
fn answered_decisions(workspace: &Workspace) -> std::collections::BTreeMap<String, String> {
    let inventory = match memory::records(workspace) {
        Ok(items) => items,
        Err(_) => return BTreeMap::new(),
    };
    inventory
        .into_iter()
        .filter_map(|(id, hit)| {
            let card = hit.record.decision_card?;
            if card.status != DecisionCardStatus::Answered || card.answer.is_none() {
                return None;
            }
            let mut text = hit.record.body.clone();
            if let Some(answer) = &card.answer {
                text.push('\n');
                text.push_str(answer);
                if let Some(option) = card.options.iter().find(|option| &option.id == answer) {
                    text.push('\n');
                    text.push_str(&option.label);
                    text.push('\n');
                    text.push_str(&option.summary);
                }
            }
            if let Some(note) = &card.answer_note {
                text.push('\n');
                text.push_str(note);
            }
            text.push('\n');
            text.push_str(&card.impact_scope.pages.join(" "));
            text.push(' ');
            text.push_str(&card.impact_scope.sections.join(" "));
            text.push(' ');
            text.push_str(&card.impact_scope.rules.join(" "));
            Some((id, text))
        })
        .collect()
}

/// `basis` 必须指向一张真实已答决策卡（`decision:<id>` 或 `<id>`），且该卡的
/// 答案/影响范围明确提及被移出的承诺项。自由文本不能证明用户同意。
fn approved_removal(decisions: &BTreeMap<String, String>, basis: &str, item: &str) -> bool {
    let id = basis
        .trim()
        .strip_prefix("decision:")
        .unwrap_or(basis.trim());
    let Some(text) = decisions.get(id) else {
        return false;
    };
    contains_needle(text, item)
}

/// 初始契约的承诺项被 task_revise 删去，且没有对应的人类认可依据 → 静默缩范围。
pub fn scope_removed_without_basis(workspace: &Workspace, task: &Task) -> Vec<String> {
    let Some(initial) = task.contract_basis.first() else {
        return Vec::new();
    };
    let Some(initial_acceptance) = initial.get("acceptance").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let removed: Vec<String> = initial_acceptance
        .iter()
        .filter_map(|item| item.as_str())
        .filter(|item| !task.contract.acceptance.iter().any(|now| now == item))
        .map(str::to_owned)
        .collect();
    if removed.is_empty() {
        return Vec::new();
    }
    let decisions = answered_decisions(workspace);
    let approve = |item: &str| {
        task.contract_basis.iter().skip(1).any(|entry| {
            entry.get("kind").and_then(|v| v.as_str()) == Some("revise")
                && entry
                    .get("basis")
                    .and_then(|v| v.as_str())
                    .is_some_and(|basis| approved_removal(&decisions, basis, item))
        })
    };
    removed.into_iter().filter(|item| !approve(item)).collect()
}

/// 本轮任务的承诺文本（目标、验收与产物、显式上下文引用）。
fn task_haystack(task: &Task) -> String {
    [
        task.contract.goal.as_str(),
        &task.contract.artifacts.join(" "),
        &task.contract.acceptance.join(" "),
        &task.contract.context_refs.join(" "),
    ]
    .join(" ")
}

/// 功能是否与本轮任务相关：ID / 名称 / 关联页面 / 规则 / 故事出现在任务语境，
/// 或通过 context_refs 直接指向该功能的记录。
fn feature_in_scope(feature: &serde_json::Value, haystack: &str, refs: &[String]) -> bool {
    let id = feature["id"].as_str().unwrap_or("");
    if !id.is_empty()
        && (refs.iter().any(|item| item == id || item.ends_with(id))
            || contains_needle(haystack, id))
    {
        return true;
    }
    for field in ["name", "description", "module"] {
        let value = feature[field].as_str().unwrap_or("");
        if !value.is_empty() && contains_needle(haystack, value) {
            return true;
        }
    }
    for key in ["boards", "rules", "stories", "prd_anchors"] {
        if let Some(items) = feature["links"][key].as_array() {
            for item in items.iter().filter_map(|v| v.as_str()) {
                if !item.is_empty() && contains_needle(haystack, item) {
                    return true;
                }
            }
        }
    }
    false
}

/// 唯一正式画布目录及其登记页。
fn canvas_index(workspace: &Workspace) -> (BTreeSet<String>, BTreeMap<String, Vec<String>>) {
    let mut pages = BTreeSet::new();
    let mut verified: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let dirs = crate::canvas_diag::canvas_dirs(workspace).unwrap_or_default();
    let primary = crate::canvas_diag::primary_prototype_dir(workspace, &dirs)
        .unwrap_or_default()
        .unwrap_or_default();
    if !primary.is_empty() {
        let prefix = format!("{primary}/");
        for path in workspace.files(&primary).unwrap_or_default() {
            if path.starts_with(&prefix)
                && let Some(name) = path.rsplit('/').next()
            {
                pages.insert(name.to_ascii_lowercase());
            }
        }
    }
    let Ok(manifests) = workspace.files(&workspace.data_path("manifests")) else {
        return (pages, verified);
    };
    for path in manifests {
        if !path.ends_with(".json") {
            continue;
        }
        let Ok(text) = workspace.read(&path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<crate::delivery::ArtifactManifest>(&text) else {
            continue;
        };
        let mut candidates = vec![manifest.path.clone()];
        candidates.extend(manifest.prototype_pages.values().cloned());
        for candidate in candidates {
            let name = candidate
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if crate::delivery::status(workspace, &manifest.id)
                .is_ok_and(|value| value["passed"] == true)
            {
                verified.entry(name).or_default().push(manifest.id.clone());
            }
        }
    }
    (pages, verified)
}

/// 功能清单中本轮本期功能的承诺缺口。
/// - 已标延期 / 后续 / 不做 / 取消 的条目，只有在存在明确指向该功能的人类已答决策卡时才移出本期；
/// - 缺少原型关联时要求有明确去向（等效证据或用户认可的延期）；
/// - 页面文件只认唯一正式画布目录中的登记页，且须有当前通过的有效验证证据，
///   同名文件或仅存在 HTML 不能冒充已实现。
pub fn commitment_gaps(workspace: &Workspace, task: &Task) -> Vec<String> {
    let data_root = workspace.config().data_root.clone();
    let Ok(files) = workspace.files(&data_root) else {
        return Vec::new();
    };
    let haystack = task_haystack(task);
    let decisions = answered_decisions(workspace);
    let (pages, verified) = canvas_index(workspace);
    let mut gaps = Vec::new();
    for path in &files {
        if !path.ends_with(".md") {
            continue;
        }
        let Ok(text) = workspace.read(path) else {
            continue;
        };
        if crate::doc::feature_list_summary(&text).is_none() {
            continue;
        }
        let Ok(read) = crate::doc::doc_read(
            workspace.root(),
            &crate::doc::DocReadInput {
                path: path.clone(),
                mode: Some("features".into()),
                ..Default::default()
            },
        ) else {
            continue;
        };
        let Some(features) = read["features"].as_array() else {
            continue;
        };
        for feature in features {
            if !feature_in_scope(feature, &haystack, &task.contract.context_refs) {
                continue;
            }
            let id = feature["id"].as_str().unwrap_or("?");
            let name = feature["name"].as_str().unwrap_or("");
            let status = feature["status"].as_str().unwrap_or("");
            let deferred = ["延期", "后续", "不做", "取消", "废止"]
                .iter()
                .any(|word| status.contains(word));
            let approved = [id, name].iter().any(|needle| {
                !needle.is_empty() && decisions.values().any(|text| contains_needle(text, needle))
            });
            if deferred {
                if !approved {
                    gaps.push(format!("{id}: 标为延期但缺少用户认可的范围变更依据"));
                }
                continue;
            }
            let boards: Vec<String> = feature["links"]["boards"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| item.as_str())
                .map(str::to_owned)
                .filter(|item| !item.is_empty())
                .collect();
            let rules: Vec<String> = feature["links"]["rules"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| item.as_str())
                .map(str::to_owned)
                .collect();
            let equivalent = rules
                .iter()
                .any(|rule| decisions.values().any(|text| contains_needle(text, rule)));
            if boards.is_empty() && !equivalent && !approved {
                gaps.push(format!("{id}: 本期功能缺少原型关联与明确去向"));
                continue;
            }
            for board in boards {
                let key = board.to_ascii_lowercase();
                if !pages.contains(&key) {
                    let confirmed = decisions
                        .values()
                        .any(|text| contains_needle(text, &board) || contains_needle(text, id));
                    if !confirmed {
                        gaps.push(format!("{id}: 引用的页面 {board} 不存在或未登记在正式画布"));
                    }
                } else if !verified.contains_key(&key)
                    && !equivalent
                    && !approved
                    && !decisions.values().any(|text| contains_needle(text, &board))
                {
                    gaps.push(format!("{id}: 页面 {board} 缺少当前通过的有效复验证据"));
                }
            }
        }
    }
    gaps.sort();
    gaps.dedup();
    gaps
}
