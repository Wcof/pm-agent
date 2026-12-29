//! v5.2 DSH-06：独立评审原件的轮次读取、越权与作者处置状态机。
//!
//! 原件位置：`<data>/artifacts/reviews/<run_id>-r<n>.md`（经 M1，`template: review-report`）。
//! 作者不得改写原件，只能在 run-report 的「评审结论」一节逐项引用问题 ID 处置。

use crate::{
    contracts::{StudioError, StudioResult},
    doc::review_report::{
        Disposition, ReviewIssue, parse_dispositions, parse_review_issues,
        validate_review_report_for,
    },
    doc::run_report::meta_value,
    workflow::Task,
    workflow_autopilot::DeliveryChecks,
    workspace::Workspace,
};
use std::{fs, path::Path};

#[derive(Debug, Clone)]
pub struct ReviewRound {
    pub round: u32,
    pub path: String,
    pub text: String,
}

/// 评审版本只覆盖业务原稿、来源和当前任务契约。任务进度、交付摘要、签收、交接单和
/// 评审原件本身是运行元数据，写入它们不能让报告自我失效。
pub fn current_review_revision(workspace: &Workspace, task: &Task) -> StudioResult<String> {
    version(workspace, &task.id, true)
}

/// 受信启动器与验收端共用版本算法。读到旧契约仍按全量覆盖，不从项目选择算法。
pub fn launch_revision(root: &Path, id: &str, run: &str) -> StudioResult<String> {
    crate::contracts::validate_id(id)?;
    let ws = Workspace::open_readonly(root)?;
    let task: serde_json::Value =
        serde_json::from_str(&ws.read(&format!(".pm-studio/runs/{id}.json"))?)?;
    if task["id"] != id
        || !task["contract"].is_object()
        || task["contract"]["run_id"].as_str().unwrap_or(id) != run
    {
        return Err(StudioError::new(
            "TASK_NOT_FOUND",
            id,
            "核对当前任务及运行身份",
        ));
    }
    version(&ws, id, true)
}

fn version(workspace: &Workspace, id: &str, scoped: bool) -> StudioResult<String> {
    let skip = if scoped {
        independent_candidates(workspace, id).unwrap_or_default()
    } else {
        Default::default()
    };
    let data_root = workspace.config().data_root.as_str();
    let excluded = [
        format!("{data_root}/artifacts/reviews/"),
        format!("{data_root}/artifacts/deliveries/"),
        format!("{data_root}/signoffs/"),
        format!("{data_root}/handoffs/"),
    ];
    let mut entries = Vec::new();
    for path in workspace.files(data_root)? {
        if skip.contains(&path) || excluded.iter().any(|prefix| path.starts_with(prefix)) {
            continue;
        }
        entries.push((
            path.clone(),
            crate::contracts::digest(&workspace.read_bytes(&path)?),
        ));
    }
    let task_path = format!(".pm-studio/runs/{id}.json");
    let contract = workspace
        .read(&task_path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value.get("contract").cloned())
        .ok_or_else(|| StudioError::new("TASK_NOT_FOUND", id, "重新读取当前任务后再评审"))?;
    entries.push((
        format!("{task_path}#contract"),
        crate::contracts::digest(&serde_json::to_vec(&contract)?),
    ));
    let config_path = ".pm-studio/project.json";
    entries.push((
        config_path.into(),
        crate::contracts::digest(&workspace.read_bytes(config_path)?),
    ));
    entries.sort();
    Ok(crate::contracts::digest(&serde_json::to_vec(&entries)?))
}

/// 保守排除没有被委托、原稿、登记、其他知识或正式依据引用的草案。
/// 未知结构和无法核实的范围退回全量。仅单向指向参考来源的候选不反向拥有该来源。
fn independent_candidates(
    ws: &Workspace,
    id: &str,
) -> StudioResult<std::collections::BTreeSet<String>> {
    use crate::memory::{self, RecordKind, RecordStatus, SourceKind};
    use std::collections::BTreeSet;
    let task = crate::workflow::read_task(ws, id)?;
    let inventory = memory::records(ws)?;
    let mut used = BTreeSet::new();
    for item in crate::review_policy::siblings(ws, &task)?
        .iter()
        .chain(std::iter::once(&task))
    {
        used.extend(item.inputs.keys().cloned());
        used.extend(item.contract.context_refs.iter().cloned());
        for basis in &item.contract_basis {
            used.extend(
                basis["context_refs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str().map(str::to_owned)),
            );
        }
        for result in item.results.values().chain(&item.history) {
            used.extend(result.source_refs.iter().cloned());
            used.extend(
                result
                    .acceptance
                    .iter()
                    .flat_map(|a| a.evidence_refs.iter().cloned()),
            );
            used.extend(
                result
                    .activities
                    .iter()
                    .flat_map(|a| a.evidence_refs.iter().cloned()),
            );
        }
    }
    // 更新未采用的推断时会自动为它保留一份来源历史。本人历史不构成其他对象对它的正式采用。
    let mut archives = std::collections::BTreeMap::new();
    for hit in inventory.values() {
        let r = &hit.record;
        if let [target] = r.source_refs.as_slice()
            && hit.id.starts_with("source-version-")
            && r.kind == RecordKind::Source
            && r.title.starts_with("历史依据：")
            && r.status == RecordStatus::Accepted
            && r.source.as_ref().is_some_and(|s| {
                matches!(
                    s.kind,
                    SourceKind::ExternalObservation | SourceKind::ModelInference
                )
            })
            && r.decision_card.is_none()
            && r.assets.is_empty()
            && r.relations.len() == 2
            && r.relations.iter().all(|link| {
                link.target == *target
                    && matches!(
                        link.kind,
                        memory::RelationKind::DerivedFrom | memory::RelationKind::References
                    )
            })
        {
            archives.insert(hit.id.as_str(), target.as_str());
            continue;
        }
        used.extend(hit.record.source_refs.iter().cloned());
        used.extend(hit.record.relations.iter().map(|r| r.target.clone()));
    }
    let mut candidates: std::collections::BTreeMap<_, _> = inventory
        .iter()
        .filter_map(|(id, hit)| {
            let r = &hit.record;
            let draft = matches!(
                r.kind,
                RecordKind::Concept | RecordKind::Observation | RecordKind::Assumption
            ) || (r.kind == RecordKind::Source
                && r.source.as_ref().is_some_and(|s| {
                    matches!(
                        s.kind,
                        SourceKind::ModelInference | SourceKind::ExternalObservation
                    )
                }));
            (draft
                && r.status == RecordStatus::Proposed
                && r.decision_card.is_none()
                && r.relations.is_empty()
                && r.assets.is_empty()
                && !used.contains(id)
                && !id.starts_with("retro-")
                && !id.starts_with("source-version-"))
            .then_some((id.as_str(), hit.path.clone()))
        })
        .collect();
    if !candidates.is_empty() {
        for area in [
            ws.data_path("artifacts"),
            ws.data_path("manifests"),
            ".pm-studio/runs".into(),
        ] {
            for path in ws.files(&area)? {
                if path.starts_with(&ws.data_path("artifacts/reviews/"))
                    || path.starts_with(&ws.data_path("artifacts/deliveries/"))
                {
                    continue;
                }
                if let Ok(text) = String::from_utf8(ws.read_bytes(&path)?) {
                    for token in
                        text.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
                    {
                        candidates.remove(token);
                        if let Some(parent) = archives.get(token) {
                            candidates.remove(parent);
                        }
                    }
                }
            }
        }
    }
    for (id, parent) in &archives {
        if used.contains(*id) {
            candidates.remove(parent);
        }
    }
    for (id, parent) in archives {
        if candidates.contains_key(parent) {
            candidates.insert(id, inventory[id].path.clone());
        }
    }
    Ok(candidates.into_values().collect())
}

/// 读取同一 run 的评审原件（按轮次排序）。文件名必须是 `<run_id>-r<n>.md`。
pub fn review_rounds(workspace: &Workspace, run_id: &str) -> StudioResult<Vec<ReviewRound>> {
    let directory = workspace.data_path("artifacts/reviews");
    let prefix = format!("{run_id}-r");
    let mut rounds = Vec::new();
    for path in workspace.files(&directory)? {
        let Some(name) = path.rsplit('/').next() else {
            continue;
        };
        let Some(middle) = name
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(".md"))
        else {
            continue;
        };
        let Ok(round) = middle.parse::<u32>() else {
            continue;
        };
        if path != format!("{directory}/{prefix}{round}.md") {
            continue;
        }
        rounds.push(ReviewRound {
            round,
            path: path.clone(),
            text: workspace.read(&path)?,
        });
    }
    rounds.sort_by_key(|round| round.round);
    Ok(rounds)
}

fn disposition<'a>(
    dispositions: &'a [Disposition],
    round: u32,
    issue_id: &str,
) -> Option<&'a Disposition> {
    dispositions
        .iter()
        .find(|item| item.round == round && item.issue_id == issue_id)
}

/// 身份声明与真实隔离证据分别记录：项目内启动记录只是可读诊断，不能作为独立性证明。
/// 仅接受宿主私有回执目录中的 reviewer 回执。目录只能由宿主在调用 CLI/MCP 前通过
/// `PM_STUDIO_REVIEW_RECEIPTS` 注入，项目本身无法指定或写回该路径。
fn isolation_gap(
    workspace: &Workspace,
    task: &Task,
    text: &str,
    require_current_revision: bool,
) -> Option<String> {
    let evidence = meta_value(text, "isolation_evidence")?.trim();
    let Some(launch_id) = evidence.strip_prefix("launch:") else {
        return Some("缺少受信启动记录".into());
    };
    if crate::contracts::validate_id(launch_id).is_err() {
        return Some(format!("隔离证据标识无效：{evidence}"));
    }
    let Some(receipts) = std::env::var_os("PM_STUDIO_REVIEW_RECEIPTS") else {
        return Some("宿主未提供 PM_STUDIO_REVIEW_RECEIPTS 私有回执目录".into());
    };
    let root = Path::new(&receipts);
    if !root.is_absolute() {
        return Some("宿主私有回执目录必须位于项目外且为绝对路径".into());
    }
    let Ok(receipts_root) = root.canonicalize() else {
        return Some("宿主私有回执目录不可读".into());
    };
    if !receipts_root.is_dir() || receipts_root.starts_with(workspace.root()) {
        return Some("宿主私有回执目录不是目录".into());
    }
    let candidate = receipts_root.join(format!("{launch_id}.json"));
    let Ok(receipt_path) = candidate.canonicalize() else {
        return Some(format!("隔离回执不存在：{evidence}"));
    };
    if receipt_path.parent() != Some(receipts_root.as_path()) {
        return Some(format!("隔离回执路径越界：{evidence}"));
    }
    let Ok(bytes) = fs::read(&receipt_path) else {
        return Some(format!("隔离回执不可读：{evidence}"));
    };
    let Ok(record) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Some(format!("隔离回执格式无效：{evidence}"));
    };
    let run_id = crate::workflow_autopilot::run_id_of(task);
    if meta_value(text, "task_id") != Some(task.id.as_str()) {
        return Some(format!("评审原件 task_id 与当前任务不符：{evidence}"));
    }
    let round = meta_value(text, "round")?;
    let reviewed = meta_value(text, "reviewed_revision")?;
    if record["schema_version"] != 1
        || record["kind"] != "review-launch-receipt"
        || record["launch_id"] != launch_id
        || record["role"] != "reviewer"
        || record["status"] != "succeeded"
        || record["scope_violation"] != false
        || record["report_digest"] != crate::contracts::digest(text.as_bytes())
        || record["revision_after"] != reviewed
        || record["report_committed"] != true
        || record["delivery_status"] != "review_recorded"
        || record["run_id"] != run_id
        || record["task_id"] != task.id
        || record["round"].as_u64() != round.parse::<u64>().ok()
        || record["reviewed_revision"] != reviewed
        || record["revision_before"] != reviewed
    {
        return Some(format!("隔离证据与本轮独立评审身份不符：{evidence}"));
    }
    if require_current_revision {
        let scoped = match record.get("revision_algorithm") {
            None => false,
            Some(v) if v == "project-review-v2" => true,
            _ => return Some("无法识别评审回执版本，需核对原启动器".into()),
        };
        match version(workspace, &task.id, scoped) {
            Ok(current) if record["revision_after"] == current => None,
            Ok(_) => Some("评审报告提交后业务版本已变化，须在当前版本重新评审".into()),
            Err(error) => Some(format!("无法核对当前业务版本：{}", error.code)),
        }
    } else {
        None
    }
}

/// v5.2 DSH-06：fixed 的 evidence 必须指到真实存在、当前有效的复验证据。
/// 只接受两种可核引用：`artifact:<id>`（本轮产物，delivery::status 通过）与
/// `case:<id>`（某产物已登记的 verification_cases 用例，所属产物当前通过）。
fn delivery_gap(checks: DeliveryChecks<'_>, id: &str, token: &str) -> Option<String> {
    match checks.status(id) {
        Err(error) => Some(format!("复验证据不可读：{token}（{}）", error.code)),
        Ok(value) if value["passed"] == true => None,
        Ok(value) => {
            let stale = value["current"] == false
                || value["stale_inputs"]
                    .as_array()
                    .is_some_and(|items| !items.is_empty());
            if stale {
                Some(format!("复验证据已过期：{token}"))
            } else {
                Some(format!("复验证据未通过：{token}"))
            }
        }
    }
}

fn evidence_gap(checks: DeliveryChecks<'_>, task: &Task, token: &str) -> Option<String> {
    let workspace = checks.workspace;
    let token = token.trim();
    if token.is_empty() {
        return Some("fixed 未附复验证据".into());
    }
    if let Some(id) = token.strip_prefix("artifact:") {
        if !task.contract.artifacts.iter().any(|item| item == id) {
            return Some(format!("复验证据不在本轮任务产物内：{token}"));
        }
        return delivery_gap(checks, id, token);
    }
    if let Some(case_id) = token.strip_prefix("case:") {
        if let Some(owner) = crate::workflow_report::case_owner(workspace, case_id, Some(task)) {
            return delivery_gap(checks, &owner, token);
        }
        return Some(format!("复验证据引用不存在：{token}"));
    }
    Some(format!("无法识别的复验证据引用：{token}"))
}

fn decision_gap(workspace: &Workspace, card_id: &str) -> Option<String> {
    let Ok(inventory) = crate::memory::records(workspace) else {
        return Some("无法读取决策记录".into());
    };
    match inventory.get(card_id.trim()) {
        None => Some(format!("to_decision 引用的决策卡不存在：{card_id}")),
        Some(hit) if hit.record.decision_card.is_none() => {
            Some(format!("to_decision 引用不是决策卡：{card_id}"))
        }
        Some(hit)
            if hit.record.decision_card.as_ref().is_some_and(|c| {
                c.status == crate::memory::decision::DecisionCardStatus::Answered
            }) =>
        {
            Some(format!(
                "决策卡 {card_id} 已作答，需按新答案修改复验后回写 fixed"
            ))
        }
        Some(_) => Some(format!("已转决策待解决：{card_id}")),
    }
}

/// 逐项判断问题是否已解除。返回（未解除的问题 ID，说明）。
pub fn unresolved_issues(
    workspace: &Workspace,
    task: &Task,
    rounds: &[ReviewRound],
    dispositions: &[Disposition],
) -> Vec<(String, String)> {
    unresolved_with_checks(DeliveryChecks::live(workspace), task, rounds, dispositions)
}

fn unresolved_with_checks(
    checks: DeliveryChecks<'_>,
    task: &Task,
    rounds: &[ReviewRound],
    dispositions: &[Disposition],
) -> Vec<(String, String)> {
    let workspace = checks.workspace;
    let mut unresolved = Vec::new();
    let mut first_use: std::collections::BTreeMap<&str, u32> = std::collections::BTreeMap::new();
    for item in dispositions.iter().filter(|item| item.kind == "fixed") {
        for token in &item.evidence {
            first_use.entry(token.as_str()).or_insert(item.round);
        }
    }
    for round in rounds {
        for issue in parse_review_issues(&round.text) {
            let key = format!("r{}/{}", round.round, issue.id);
            if issue.severity == "minor" {
                // 轻微项须「明确去向」：有处置即可，不阻断通过；没有处置只提示。
                continue;
            }
            match disposition(dispositions, round.round, &issue.id) {
                None => unresolved.push((key, "没有作者处置".into())),
                Some(item) if item.kind == "fixed" => {
                    if item.evidence.is_empty() {
                        unresolved.push((key, "fixed 未附复验证据".into()));
                    } else {
                        for token in &item.evidence {
                            if let Some(gap) = evidence_gap(checks, task, token) {
                                unresolved.push((key, gap));
                                break;
                            }
                            if first_use
                                .get(token.as_str())
                                .is_some_and(|first| *first < round.round)
                            {
                                unresolved.push((key, format!("跨轮引用旧证据：{token}")));
                                break;
                            }
                        }
                    }
                }
                Some(item) if item.kind == "to_decision" => {
                    if let Some(gap) = decision_gap(workspace, &item.detail) {
                        unresolved.push((key, gap));
                    }
                }
                Some(item) if item.kind == "rebutted" => {
                    unresolved.push((key, "作者反驳需独立复核或人裁定".into()));
                }
                Some(_) => unresolved.push((key, "处置无效".into())),
            }
        }
    }
    unresolved
}

/// 06 起强制的本轮评审关卡。05c 的收尾门禁在报告校验之后调用。
pub fn gate(workspace: &Workspace, task: &Task, report_text: &str) -> StudioResult<()> {
    gate_with_checks(DeliveryChecks::live(workspace), task, report_text)
}

pub(crate) fn gate_with_checks(
    checks: DeliveryChecks<'_>,
    task: &Task,
    report_text: &str,
) -> StudioResult<()> {
    let workspace = checks.workspace;
    let run_id = crate::workflow_autopilot::run_id_of(task);
    let rounds = review_rounds(workspace, run_id)?;
    let mut used = rounds.len();
    let mut outstanding = Vec::new();
    for sibling in crate::review_policy::siblings(workspace, task)? {
        let other = crate::workflow_autopilot::run_id_of(&sibling);
        let previous = review_rounds(workspace, other)?;
        used += previous.len();
        if !previous.is_empty() {
            let path = crate::doc::run_report::run_report_path(workspace, other);
            let report = if workspace.exists(&path)? {
                workspace.read(&path)?
            } else {
                String::new()
            };
            if !unresolved_with_checks(checks, &sibling, &previous, &parse_dispositions(&report))
                .is_empty()
            {
                outstanding.push(sibling.id);
            }
        }
    }
    if used > 2 || (used == 2 && rounds.is_empty()) {
        return Err(StudioError::new(
            "AUTOPILOT_REVIEW_ROUND_LIMIT",
            run_id,
            "整次委托评审已用尽，转交人工决定",
        ));
    }
    if !outstanding.is_empty() {
        return Err(StudioError::new(
            if used >= 2 {
                "AUTOPILOT_REVIEW_ESCALATED"
            } else {
                "AUTOPILOT_REVIEW_UNRESOLVED"
            },
            outstanding.join("、"),
            "同一委托的前序问题需在原运行处置并复验",
        ));
    }
    if rounds.is_empty() {
        return Err(StudioError::new(
            "AUTOPILOT_REVIEW_MISSING",
            run_id,
            "本轮尚无独立评审原件（artifacts/reviews/<run_id>-r1.md，template: review-report）",
        ));
    }
    let max_round = rounds.iter().map(|item| item.round).max().unwrap_or(0);
    if max_round > 2 {
        return Err(StudioError::new(
            "AUTOPILOT_REVIEW_ROUND_LIMIT",
            format!("{run_id}: r{max_round}"),
            "最多两轮独立评审；仍有争议交给人裁定，不得循环发起第三轮",
        ));
    }
    for round in &rounds {
        let issues = validate_review_report_for(&round.text, run_id, Some(round.round));
        if !issues.is_empty() {
            return Err(StudioError::new(
                "AUTOPILOT_REVIEW_INVALID",
                format!("{}：{}", round.path, issues.join("；")),
                "评审原件须使用 template: review-report 四节结构，run_id/round 与文件名一致，问题逐项给 severity 与依据",
            ));
        }
    }
    if max_round >= 2 && !rounds.iter().any(|item| item.round == 1) {
        return Err(StudioError::new(
            "AUTOPILOT_REVIEW_INVALID",
            format!("{run_id}: 缺第 1 轮原件"),
            "评审轮次须从 r1 起连续",
        ));
    }
    let dispositions = parse_dispositions(report_text);
    let unresolved = unresolved_with_checks(checks, task, &rounds, &dispositions);
    if !unresolved.is_empty() {
        let detail = unresolved
            .iter()
            .map(|(id, why)| format!("{id}（{why}）"))
            .collect::<Vec<_>>()
            .join("；");
        let code = if used >= 2 {
            "AUTOPILOT_REVIEW_ESCALATED"
        } else {
            "AUTOPILOT_REVIEW_UNRESOLVED"
        };
        return Err(StudioError::new(
            code,
            detail,
            if used >= 2 {
                "两轮评审已用完仍有未结问题：交给人裁定，不得继续发起第三轮"
            } else {
                "逐项在 run-report 的「评审结论」一节回写处置：fixed + evidence / to_decision: <card_id> / rebutted: <理由>"
            },
        ));
    }
    for round in &rounds {
        if let Some(gap) = isolation_gap(workspace, task, &round.text, round.round == max_round) {
            return Err(StudioError::new(
                "AUTOPILOT_REVIEW_ISOLATION_INVALID",
                format!("{}：{}", round.path, gap),
                "评审原件须关联宿主私有目录中的真实 reviewer 回执（isolation_evidence: launch:<launch_id>）；作者声明和项目内记录都不能代替隔离证据",
            ));
        }
    }
    Ok(())
}

pub(crate) fn valid_reference(ws: &Workspace, task: &Task, n: u32) -> bool {
    let run = crate::workflow_autopilot::run_id_of(task);
    let Ok(rounds) = review_rounds(ws, run) else {
        return false;
    };
    rounds.iter().any(|r| {
        r.round == n
            && validate_review_report_for(&r.text, run, Some(n)).is_empty()
            && isolation_gap(
                ws,
                task,
                &r.text,
                rounds.last().is_some_and(|last| last.round == n),
            )
            .is_none()
    })
}

pub fn view(workspace: &Workspace, task: &Task) -> serde_json::Value {
    let run_id = crate::workflow_autopilot::run_id_of(task);
    let Ok(rounds) = review_rounds(workspace, run_id) else {
        return serde_json::json!({"state": "error"});
    };
    if rounds.is_empty() {
        return serde_json::json!({"state": "missing", "rounds": []});
    }
    let mut invalid = Vec::new();
    for round in &rounds {
        if let Some(reason) = isolation_gap(
            workspace,
            task,
            &round.text,
            rounds.last().is_some_and(|last| last.round == round.round),
        ) {
            invalid.push(reason);
        }
        invalid.extend(validate_review_report_for(
            &round.text,
            run_id,
            Some(round.round),
        ));
    }
    let issues: Vec<ReviewIssue> = rounds
        .iter()
        .flat_map(|round| parse_review_issues(&round.text))
        .collect();
    serde_json::json!({
        "state": if invalid.is_empty() { "recorded" } else { "invalid" },
        "rounds": rounds.iter().map(|item| item.round).collect::<Vec<_>>(),
        "issue_count": issues.len(),
        "invalid": invalid,
    })
}

/// changes_prepare 的 artifacts 入口对评审原件的校验：结构/轮次 + 历史原件不可覆盖。
pub fn guard_artifact_change(
    workspace: &Workspace,
    artifact: &crate::contracts::FileChange,
) -> StudioResult<()> {
    let stem = artifact
        .path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .trim_end_matches(".md");
    let Some((run_id, round_text)) = stem.rsplit_once("-r") else {
        return Err(StudioError::new(
            "AUTOPILOT_REVIEW_INVALID",
            artifact.path.clone(),
            "评审原件文件名须为 <run_id>-r<n>.md",
        ));
    };
    if !matches!(round_text, "1" | "2")
        || artifact.path != workspace.data_path(&format!("artifacts/reviews/{stem}.md"))
    {
        return Err(StudioError::new(
            "AUTOPILOT_REVIEW_INVALID",
            &artifact.path,
            "只接受评审目录下的 r1 或 r2 原件",
        ));
    }
    let task_id = meta_value(&artifact.content, "task_id").unwrap_or_default();
    crate::contracts::validate_id(task_id)
        .map_err(|_| StudioError::new("AUTOPILOT_REVIEW_INVALID", task_id, "评审任务身份无效"))?;
    let owner = workspace
        .read(&format!(".pm-studio/runs/{task_id}.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    if !owner.is_some_and(|task| {
        task["id"] == task_id && task["contract"]["run_id"].as_str().unwrap_or(task_id) == run_id
    }) || (round_text == "2"
        && !workspace.exists(&workspace.data_path(&format!("artifacts/reviews/{run_id}-r1.md")))?)
    {
        return Err(StudioError::new(
            "AUTOPILOT_REVIEW_INVALID",
            &artifact.path,
            "请核对评审任务、运行身份和上轮原件",
        ));
    }
    let issues =
        validate_review_report_for(&artifact.content, run_id, round_text.parse::<u32>().ok());
    if !issues.is_empty() {
        return Err(StudioError::new(
            "AUTOPILOT_REVIEW_INVALID",
            format!("{}：{}", artifact.path, issues.join("；")),
            "评审原件须用 template: review-report 四节结构，run_id/round 与文件名一致，问题逐项给 severity 与依据",
        ));
    }
    if artifact.deleted
        || (workspace.exists(&artifact.path)?
            && workspace.read(&artifact.path)? != artifact.content)
    {
        return Err(StudioError::new(
            "REVIEW_IMMUTABLE",
            artifact.path.clone(),
            "评审原件不可覆盖或删除；作者只能在 run-report 的评审结论一节逐项答复",
        ));
    }
    Ok(())
}
