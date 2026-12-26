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
    workspace::Workspace,
};

#[derive(Debug, Clone)]
pub struct ReviewRound {
    pub round: u32,
    pub path: String,
    pub text: String,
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

/// 身份声明与真实隔离证据分别记录：作者不能自行写一份 reviewer 报告冒充独立评审。
/// 仅接受经 launch.mjs 产生、角色为 reviewer、无越权且属本轮本任务的启动记录。
fn isolation_gap(workspace: &Workspace, task: &Task, text: &str) -> Option<String> {
    let evidence = meta_value(text, "isolation_evidence")?.trim();
    let launch_id = evidence.strip_prefix("launch:")?;
    if crate::contracts::validate_id(launch_id).is_err() {
        return Some(format!("隔离证据标识无效：{evidence}"));
    }
    let path = format!(".pm-studio/launches/{launch_id}.json");
    if !workspace.exists(&path).unwrap_or(false) {
        return Some(format!("隔离证据不存在：{evidence}"));
    }
    let Ok(record) = workspace.read(&path).and_then(|text| {
        serde_json::from_str::<serde_json::Value>(&text)
            .map_err(|_| StudioError::new("INVALID_INPUT", &path, "启动记录格式无效"))
    }) else {
        return Some(format!("隔离证据不可读：{evidence}"));
    };
    let run_id = crate::workflow_autopilot::run_id_of(task);
    if record["kind"] != "launch"
        || record["role"] != "reviewer"
        || record["status"] != "succeeded"
        || record["scope_violation"] == true
        || record["run_id"] != run_id
        || record["task_id"] != task.id
    {
        return Some(format!("隔离证据与本轮独立评审身份不符：{evidence}"));
    }
    None
}

/// v5.2 DSH-06：fixed 的 evidence 必须指到真实存在、当前有效的复验证据。
/// 只接受两种可核引用：`artifact:<id>`（本轮产物，delivery::status 通过）与
/// `case:<id>`（某产物已登记的 verification_cases 用例，所属产物当前通过）。
fn delivery_gap(workspace: &Workspace, id: &str, token: &str) -> Option<String> {
    match crate::delivery::status(workspace, id) {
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

fn evidence_gap(workspace: &Workspace, task: &Task, token: &str) -> Option<String> {
    let token = token.trim();
    if token.is_empty() {
        return Some("fixed 未附复验证据".into());
    }
    if let Some(id) = token.strip_prefix("artifact:") {
        if !task.contract.artifacts.iter().any(|item| item == id) {
            return Some(format!("复验证据不在本轮任务产物内：{token}"));
        }
        return delivery_gap(workspace, id, token);
    }
    if let Some(case_id) = token.strip_prefix("case:") {
        if let Ok(paths) = workspace.files(&workspace.data_path("manifests")) {
            for path in paths {
                let Ok(text) = workspace.read(&path) else {
                    continue;
                };
                let Ok(manifest) = serde_json::from_str::<crate::delivery::ArtifactManifest>(&text)
                else {
                    continue;
                };
                if manifest
                    .verification_cases
                    .iter()
                    .any(|case| case.id == case_id)
                {
                    return delivery_gap(workspace, &manifest.id, token);
                }
            }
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
                            if let Some(gap) = evidence_gap(workspace, task, token) {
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
    let run_id = crate::workflow_autopilot::run_id_of(task);
    let rounds = review_rounds(workspace, run_id)?;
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
        if let Some(gap) = isolation_gap(workspace, task, &round.text) {
            return Err(StudioError::new(
                "AUTOPILOT_REVIEW_ISOLATION_INVALID",
                format!("{}：{}", round.path, gap),
                "评审原件须关联真实独立 reviewer 启动记录（isolation_evidence: launch:<launch_id>）；作者声明不能代替隔离证据",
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
    let unresolved = unresolved_issues(workspace, task, &rounds, &dispositions);
    if !unresolved.is_empty() {
        let detail = unresolved
            .iter()
            .map(|(id, why)| format!("{id}（{why}）"))
            .collect::<Vec<_>>()
            .join("；");
        let code = if max_round >= 2 {
            "AUTOPILOT_REVIEW_ESCALATED"
        } else {
            "AUTOPILOT_REVIEW_UNRESOLVED"
        };
        return Err(StudioError::new(
            code,
            detail,
            if max_round >= 2 {
                "两轮评审已用完仍有未结问题：交给人裁定，不得继续发起第三轮"
            } else {
                "逐项在 run-report 的「评审结论」一节回写处置：fixed + evidence / to_decision: <card_id> / rebutted: <理由>"
            },
        ));
    }
    Ok(())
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
