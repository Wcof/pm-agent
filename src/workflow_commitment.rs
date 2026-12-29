//! v5.2 DSH-05c / P0-2：本期承诺对账与用户认可的范围变更依据。
//!
//! 原则：AI 在 `basis` 里写的自由文本只是建议，不是用户同意；
//! 只有真实的人类已答决策卡（`decision_card.status = answered`）才能把
//! 已承诺的验收项或功能移出本期，且必须明确指向被移出的对象。

use crate::{
    memory::{self, decision::DecisionCardStatus},
    workflow::Task,
    workflow_autopilot::DeliveryChecks,
    workspace::Workspace,
};
use std::collections::{BTreeMap, BTreeSet};

fn contains_needle(haystack: &str, needle: &str) -> bool {
    let needle = needle.trim();
    if needle.is_empty() {
        return false;
    }
    if needle.starts_with('F') && needle.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
        return haystack
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'))
            .any(|v| v.eq_ignore_ascii_case(needle));
    }
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// 只采纳人实际选中的选项或自定义回答。
fn answered_decisions(workspace: &Workspace) -> std::collections::BTreeMap<String, String> {
    let inventory = match memory::records(workspace) {
        Ok(items) => items,
        Err(_) => return BTreeMap::new(),
    };
    inventory
        .into_iter()
        .filter_map(|(id, hit)| {
            let card = hit.record.decision_card?;
            if card.status != DecisionCardStatus::Answered
                || card.answered_by.as_deref() != Some("human")
            {
                return None;
            }
            let answer = card.answer.as_deref()?;
            let text = match card.options.iter().find(|option| option.id == answer) {
                Some(option) => option.label.clone(),
                None if answer == "custom" => card.answer_note.unwrap_or_default(),
                _ => return None,
            };
            if ![
                "延期", "移出", "替代", "取消", "删除", "废止", "合并", "下期", "不做",
            ]
            .iter()
            .any(|w| text.contains(w))
                || [
                    "保留",
                    "不取消",
                    "不删除",
                    "不延期",
                    "不同意",
                    "禁止",
                    "不移出",
                    "不合并",
                    "不替代",
                    "继续",
                    "不废止",
                ]
                .iter()
                .any(|w| text.contains(w))
            {
                return None;
            }
            Some((id, text))
        })
        .collect()
}

// 只识别完整的延期安排，不能把“延期到二期是否合适”等提议当作已批准。
fn deferred_until(action: &str) -> bool {
    let Some(target) = action
        .strip_prefix("延期到")
        .or_else(|| action.strip_prefix("延期至"))
    else {
        return false;
    };
    let target = target.trim();
    if matches!(
        target,
        "下期"
            | "下周"
            | "下月"
            | "下季度"
            | "明年"
            | "下个版本"
            | "下一版本"
            | "下个迭代"
            | "下一迭代"
    ) {
        return true;
    }
    let numbered = target.strip_prefix('第').unwrap_or(target);
    if ["期", "阶段", "季度", "版", "月", "周", "个迭代", "次迭代"]
        .iter()
        .any(|unit| {
            numbered.strip_suffix(unit).is_some_and(|n| {
                !n.is_empty()
                    && n.chars()
                        .all(|c| c.is_ascii_digit() || "零一二三四五六七八九十两".contains(c))
            })
        })
    {
        return true;
    }
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if let Some(version) = target.strip_prefix(['v', 'V']) {
        return version.split('.').all(digits);
    }
    let mut date = target.split('-');
    matches!((date.next(), date.next(), date.next(), date.next()),
        (Some(y), Some(m), Some(d), None) if y.len() == 4 && m.len() == 2 && d.len() == 2 && [y,m,d].into_iter().all(digits))
}

// 处置动作必须紧邻完整对象。删除清单中的条目还需明确移除，延期不等于移除。
fn explicit_change(answer: &str, subject: &str, removal: bool) -> bool {
    let actions = ["删除", "移出", "取消", "废止", "合并", "替代"];
    let suffix = answer.strip_prefix(subject).unwrap_or_default().trim();
    if actions.contains(&suffix)
        || actions.iter().any(|verb| {
            answer
                .strip_prefix(verb)
                .is_some_and(|s| s.trim() == subject)
        })
    {
        return true;
    }
    !removal
        && (matches!(suffix, "移出本期" | "下期" | "不做" | "本期不做" | "延期")
            || deferred_until(suffix)
            || ["延期", "不做"].iter().any(|verb| {
                answer
                    .strip_prefix(verb)
                    .is_some_and(|s| s.trim() == subject)
            }))
}

#[test]
fn deferral_requires_an_unconditional_answer_for_the_whole_item() {
    for answer in [
        "撤单延期",
        "撤单延期到二期",
        "撤单延期至下个迭代",
        "撤单延期至 V2.1",
        "撤单延期到 2027-02-01",
    ] {
        assert!(explicit_change(answer, "撤单", false), "{answer}");
        assert!(!explicit_change(answer, "撤单", true), "{answer}");
    }
    for answer in [
        "撤单明细延期",
        "撤单延期到",
        "撤单延期到二期待定",
        "撤单延期至 V2.1 吗",
        "撤单延期到二期，需审批",
        "撤单延期至下周是否可行",
    ] {
        assert!(!explicit_change(answer, "撤单", false), "{answer}");
    }
}

// 功能授权必须直接作用于完整条目，不能把删按钮、取消延期或另一项的处置外推到本项。
fn feature_decision(text: &str, row: &serde_json::Value, removal: bool) -> bool {
    let id = row["id"].as_str().unwrap_or_default();
    if id.is_empty() || !contains_needle(text, id) {
        return false;
    }
    let name = row["name"].as_str().unwrap_or_default();
    let compact = text.split_whitespace().collect::<String>();
    let answer = compact.trim_end_matches(['。', '！']);
    let answer = ["用户认可：", "同意", "确认", "批准"]
        .iter()
        .find_map(|p| answer.strip_prefix(p))
        .unwrap_or(answer);
    [
        id.to_owned(),
        format!("{id}{name}"),
        format!("功能{id}"),
        format!("{id}功能"),
    ]
    .iter()
    .any(|subject| explicit_change(answer, subject, removal))
}

/// 只接受直接处置整条验收的答案，不能把“撤单明细导出延期”扩展成“撤单延期”。
fn approved_removal(decisions: &BTreeMap<String, String>, basis: &str, item: &str) -> bool {
    let id = basis
        .trim()
        .strip_prefix("decision:")
        .unwrap_or(basis.trim());
    let Some(text) = decisions.get(id) else {
        return false;
    };
    let item = item.trim().trim_end_matches('。');
    if item.is_empty() {
        return false;
    }
    let mut answer = text.trim().trim_end_matches(['。', '！']);
    for prefix in ["用户认可：", "同意", "确认", "批准", "将", "把"] {
        if let Some(rest) = answer.strip_prefix(prefix) {
            answer = rest.trim_start();
        }
    }
    explicit_change(answer, item, false)
}

/// 逐版核对验收承诺。只接受最后一次承诺之后移出或补录的依据。
pub fn scope_removed_without_basis(workspace: &Workspace, task: &Task) -> Vec<String> {
    let current: BTreeSet<_> = task
        .contract
        .acceptance
        .iter()
        .map(String::as_str)
        .collect();
    let mut removed = Vec::new();
    let mut last = BTreeMap::new();
    for (index, entry) in task.contract_basis.iter().enumerate() {
        // 旧任务可能只有初始快照。新任务的 previous 是每次修改前的完整契约。
        let snapshot = if index == 0 {
            entry
        } else {
            &entry["previous"]
        };
        for item in snapshot["acceptance"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !current.contains(item) && last.insert(item, index).is_none() {
                removed.push(item);
            }
        }
    }
    if removed.is_empty() {
        return Vec::new();
    }
    let decisions = answered_decisions(workspace);
    let approve = |item: &str| {
        task.contract_basis[last[item].max(1)..]
            .iter()
            .any(|entry| {
                entry.get("kind").and_then(|v| v.as_str()) == Some("revise")
                    && entry
                        .get("basis")
                        .and_then(|v| v.as_str())
                        .is_some_and(|basis| approved_removal(&decisions, basis, item))
            })
    };
    removed
        .into_iter()
        .filter(|item| !approve(item))
        .map(str::to_owned)
        .collect()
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
fn canvas_index(checks: DeliveryChecks<'_>) -> (BTreeSet<String>, BTreeMap<String, Vec<String>>) {
    let workspace = checks.workspace;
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
            if !candidate.starts_with(&format!("{primary}/")) {
                continue;
            }
            let name = candidate
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if checks.passed(&manifest.id) {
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
    gaps_with_checks(DeliveryChecks::live(workspace), task)
}

pub(crate) fn gaps_with_checks(checks: DeliveryChecks<'_>, task: &Task) -> Vec<String> {
    let workspace = checks.workspace;
    let data_root = workspace.config().data_root.clone();
    let Ok(files) = workspace.files(&data_root) else {
        return vec!["无法读取承诺范围".into()];
    };
    let haystack = format!(
        "{} {}",
        task_haystack(task),
        task.contract_basis
            .iter()
            .map(|v| format!("{} {} {}", v["goal"], v["acceptance"], v["previous"]))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let mut current = BTreeSet::new();
    let mut proposed_rows = BTreeSet::new();
    let mut dependencies = BTreeMap::<String, Vec<String>>::new();
    let decisions = answered_decisions(workspace);
    let (pages, verified) = canvas_index(checks);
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
            let key = feature_key(path, feature);
            if proposed(feature["status"].as_str().unwrap_or_default()) {
                proposed_rows.insert(key.clone());
            } else {
                current.insert(key);
            }
            for field in ["prev", "next"] {
                for target in feature["links"][field].as_array().into_iter().flatten() {
                    if let Some(id) = target["feature_id"].as_str() {
                        dependencies
                            .entry(id.to_owned())
                            .or_default()
                            .push(format!("{} {}", path, feature["id"]));
                    }
                }
            }
            if !new_product(task)
                && !feature_in_scope(feature, &haystack, &task.contract.context_refs)
            {
                continue;
            }
            let id = feature["id"].as_str().unwrap_or("?");

            let status = feature["status"].as_str().unwrap_or("");
            if proposed(status) {
                continue;
            }
            let deferred = ["下期", "延期", "后续", "不做", "取消", "废止", "替代"]
                .iter()
                .any(|word| status.contains(word));
            let approved = decisions
                .values()
                .any(|text| feature_decision(text, feature, false));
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
            let equivalent = !rules.is_empty()
                && rules.iter().all(|rule| {
                    task.contract.artifacts.iter().any(|artifact| {
                        crate::delivery::read_manifest(workspace, artifact)
                            .is_ok_and(|m| m.business_rules.iter().any(|r| &r.id == rule))
                            && checks.passed(artifact)
                    })
                });
            if boards.is_empty() && !equivalent {
                gaps.push(format!("{id}: 本期功能缺少原型关联与明确去向"));
            }
            for board in boards {
                let key = board.to_ascii_lowercase();
                if !pages.contains(&key) {
                    gaps.push(format!("{id}: 引用的页面 {board} 不存在或未登记在正式画布"));
                } else if !verified.contains_key(&key) {
                    gaps.push(format!("{id}: 页面 {board} 缺少当前通过的有效复验证据"));
                }
            }
        }
    }
    let mut before = task
        .contract_basis
        .first()
        .and_then(|v| v["features"].as_object())
        .cloned()
        .unwrap_or_default();
    match historical_rows(workspace, task) {
        Ok(items) => before.extend(items),
        Err(error) => gaps.push(format!("无法核对清单历史 {}", error.code)),
    }
    for (key, row) in before {
        let id = row["id"].as_str().unwrap_or("");
        if !new_product(task) && !feature_in_scope(&row, &haystack, &task.contract.context_refs) {
            continue;
        }
        if !current.contains(&key) {
            if !decisions.values().any(|v| feature_decision(v, &row, true)) {
                gaps.push(format!(
                    "{id}: 原承诺 {key} 已移除，缺少用户决定，原关联 {}",
                    row["links"]
                ));
            }
            if proposed_rows.contains(&key) {
                gaps.push(format!("{id}: 原承诺降为提议，需用户确认"));
            }
            for path in files.iter().filter(|p| {
                p.starts_with(&workspace.data_path("artifacts/"))
                    && !p.contains("/reviews/")
                    && !p.contains("/deliveries/")
                    && !p.contains("/.evidence/")
                    && (p.ends_with(".md") || p.ends_with(".html"))
            }) {
                if let Ok(text) = workspace.read(path)
                    && crate::doc::feature_list_summary(&text).is_none()
                    && contains_needle(&text, id)
                {
                    gaps.push(format!("{id}: 仍有失效引用 {path}"));
                }
            }
            if let Some(refs) = dependencies.get(id) {
                gaps.push(format!("{id}: 仍有失效引用 {}", refs.join("、")));
            }
        }
    }
    if new_product(task) {
        gaps.extend(product_gaps(checks, task, &files));
    }
    gaps.sort();
    gaps.dedup();
    gaps
}

use crate::contracts::StudioResult;
use serde_json::Value;

pub(crate) fn new_product(task: &Task) -> bool {
    is_product(&task.contract)
        || task
            .contract_basis
            .first()
            .is_some_and(|b| b["new_product"] == true)
        || task.contract_basis.iter().skip(1).any(|v| {
            serde_json::from_value::<crate::workflow::TaskContract>(v["previous"].clone())
                .is_ok_and(|c| is_product(&c))
        })
}
pub(crate) fn is_product(c: &crate::workflow::TaskContract) -> bool {
    if c.scope != crate::workflow::Scope::Project
        || c.interaction != crate::workflow::Interaction::Deliver
    {
        return false;
    }
    // 逐项看创建意图及对象，不能把“积分从 0 改为 100”当成新项目。
    std::iter::once(&c.goal).chain(&c.acceptance).any(|line| {
        let text = line.split_whitespace().collect::<String>();
        [
            "新产品",
            "新建项目",
            "新建正式",
            "从头搭建",
            "从零搭建",
            "从零开发",
            "从0搭建",
            "从0开发",
        ]
        .iter()
        .any(|s| text.contains(s))
            || [
                "新建",
                "做一个",
                "做一套",
                "开发一个",
                "开发一套",
                "设计一个",
                "搭建一套",
                "搭建一个",
                "创建一个",
                "从零",
                "全新",
                "0到1",
                "0→1",
            ]
            .iter()
            .filter_map(|verb| text.split_once(verb))
            .any(|(_, tail)| {
                [
                    "产品",
                    "系统",
                    "平台",
                    "应用",
                    "网站",
                    "小程序",
                    "App",
                    "APP",
                ]
                .iter()
                .any(|object| tail.contains(object))
            })
    })
}

/// 正式新产品检查已有原稿和实际登记。局部存量任务不要求补齐其他模块。
fn product_gaps(checks: DeliveryChecks<'_>, task: &Task, files: &[String]) -> Vec<String> {
    use crate::delivery::ArtifactKind;
    let ws = checks.workspace;
    let mut gaps = Vec::new();
    let mut list = false;
    let mut flow = false;
    for path in files.iter().filter(|p| {
        p.starts_with(&ws.data_path("artifacts/"))
            && p.ends_with(".md")
            && !p.contains("/deliveries/")
            && !p.contains("/reviews/")
            && !p.contains("/.evidence/")
    }) {
        if let Ok(text) = ws.read(path) {
            list |= crate::doc::feature_rows(&text).iter().any(|r| {
                !proposed(r["status"].as_str().unwrap_or_default())
                    && r["name"].as_str().is_some_and(|s| !s.trim().is_empty())
            });
            flow |= crate::doc::has_process(&text);
        }
    }
    if !list {
        gaps.push("缺少本期功能清单正文".into());
    }
    if !flow {
        gaps.push("缺少业务流程正文".into());
    }
    let manifests = task
        .contract
        .artifacts
        .iter()
        .filter_map(|id| crate::delivery::read_manifest(ws, id).ok())
        .collect::<Vec<_>>();
    let mut contracts = BTreeSet::new();
    for doc in manifests
        .iter()
        .filter(|m| m.kind == ArtifactKind::Document)
    {
        if let Ok(text) = ws.read(&doc.path)
            && crate::doc::has_prd_rules(&text)
            && let Some(path) = &doc.rule_contract
        {
            contracts.insert(path);
        }
    }
    if contracts.is_empty() {
        gaps.push("缺少本轮登记的 PRD 规则正文".into());
    }
    let mut prototype = false;
    for m in manifests
        .iter()
        .filter(|m| m.kind == ArtifactKind::Prototype)
    {
        prototype = true;
        if !m
            .rule_contract
            .as_ref()
            .is_some_and(|path| contracts.contains(path))
        {
            gaps.push(format!("{}: 原型未与 PRD 共用规则", m.id));
        }
        if !m.business_rules.iter().any(|r| {
            r.failure_case.as_ref().is_some_and(|failure| {
                failure != &r.success_case
                    && m.verification_cases.iter().any(|case| &case.id == failure)
            })
        }) {
            gaps.push(format!("{}: 缺少异常路径验收用例", m.id));
        }
        if !checks.passed(&m.id) {
            gaps.push(format!("{}: 原型尚无有效实测", m.id));
        }
    }
    if !prototype {
        gaps.push("缺少本轮登记的可交互原型".into());
    }
    gaps
}
fn proposed(status: &str) -> bool {
    ["提议", "候选", "待确认", "建议"]
        .iter()
        .any(|s| status.contains(s))
}
fn feature_key(path: &str, row: &Value) -> String {
    format!(
        "{}#{}:{}",
        path,
        row["platform"].as_str().unwrap_or(""),
        row["id"].as_str().unwrap_or("")
    )
}

pub(crate) fn baseline(ws: &Workspace) -> StudioResult<BTreeMap<String, Value>> {
    let mut rows = BTreeMap::new();
    for path in ws.files(&ws.data_path("artifacts"))? {
        if path.ends_with(".md") && !path.contains("/reviews/") && !path.contains("/deliveries/") {
            let text = ws.read(&path)?;
            for row in crate::doc::feature_rows(&text) {
                if !proposed(row["status"].as_str().unwrap_or_default()) {
                    rows.insert(feature_key(&path, &row), row);
                }
            }
        }
    }
    Ok(rows)
}

// M1 journals already contain the exact pre-edit versions written during this task.
// Follow revision edges, not operation name, directory order or wall-clock time.
fn historical_rows(ws: &Workspace, task: &Task) -> StudioResult<BTreeMap<String, Value>> {
    let mut rows = BTreeMap::new();
    let Some(op) = task
        .contract_basis
        .first()
        .and_then(|v| v["operation"].as_str())
    else {
        return Ok(rows);
    };
    let start = ws.receipt(op)?.revision;
    let mut history = BTreeMap::new();
    for file in ws.files(".pm-studio/transactions")? {
        if !file.ends_with(".json") {
            continue;
        }
        let entry: Value = serde_json::from_str(&ws.read(&file)?)?;
        let Some(next) = entry["receipt"]["revision"].as_str() else {
            continue;
        };
        let Some(prev) = entry["request"]["expected_revision"].as_str() else {
            continue;
        };
        history
            .entry(prev.to_owned())
            .or_insert_with(Vec::new)
            .push((next.to_owned(), file));
    }
    let mut queue = vec![start];
    while let Some(rev) = queue.pop() {
        for (next, file) in history.remove(&rev).into_iter().flatten() {
            queue.push(next);
            let entry: Value = serde_json::from_str(&ws.read(&file)?)?;
            for change in entry["request"]["changes"].as_array().into_iter().flatten() {
                let path = change["path"].as_str().unwrap_or("");
                if path.ends_with(".md")
                    && path.starts_with(&ws.data_path("artifacts/"))
                    && !path.contains("/reviews/")
                    && !path.contains("/deliveries/")
                {
                    for row in
                        crate::doc::feature_rows(change["content"].as_str().unwrap_or_default())
                    {
                        if !proposed(row["status"].as_str().unwrap_or_default()) {
                            rows.entry(feature_key(path, &row)).or_insert(row);
                        }
                    }
                }
            }
        }
    }
    Ok(rows)
}
