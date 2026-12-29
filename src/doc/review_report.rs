//! v5.2 DSH-06：独立评审报告的结构校验、问题解析与作者处置解析。
//!
//! 评审原件在 `<data>/artifacts/reviews/<run_id>-r<n>.md`，只允许本轮评审身份
//! 提交自己的原件（见 workflow_review）。作者答复写在 run-report 的
//! `## 评审结论` 一节，用 `- r<n> <问题ID> fixed: … | evidence: …` 等行引用。

use super::run_report::meta_value;

pub const REVIEW_SECTIONS: [&str; 4] = [
    "评审范围与版本",
    "关键预期与反例",
    "问题",
    "已审范围、限制与结果",
];

pub const REVIEW_CATEGORIES: [&str; 5] = [
    "missing_info",
    "wrong_judgment",
    "method_issue",
    "not_as_requested",
    "quality",
];

pub const REVIEW_SEVERITIES: [&str; 3] = ["blocker", "major", "minor"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewIssue {
    pub id: String,
    pub category: String,
    pub severity: String,
    pub location: String,
    pub evidence: String,
}

/// 取 `## <name>` 一节的正文（到下一个一级/二级标题为止）。
pub fn section_body<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut start: Option<usize> = None;
    let mut cursor = 0usize;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with('#') {
            if let Some(from) = start {
                return Some(text[from..cursor].trim());
            }
            if line.trim_start_matches('#').trim().starts_with(name) {
                start = Some(cursor + line.len());
            }
        }
        cursor += line.len();
    }
    start.map(|from| text[from..].trim())
}

pub fn validate_review_report_text(text: &str) -> Vec<String> {
    let mut issues = Vec::new();
    if super::document_template(text).as_deref() != Some("review-report") {
        issues.push("template 必须是 review-report".into());
    }
    for section in REVIEW_SECTIONS {
        if !text
            .lines()
            .any(|line| line.trim_start_matches('#').trim().starts_with(section))
        {
            issues.push(format!("缺少章节：{section}"));
        }
    }
    issues
}

/// 解析「问题」章节的问题行：`- <ID> | <category> | <severity> | <位置> | <依据>`。
/// 「无发现」行和模板占位行（含 `<`）不算问题。
pub fn parse_review_issues(text: &str) -> Vec<ReviewIssue> {
    let Some(body) = section_body(text, "问题") else {
        return Vec::new();
    };
    let mut issues = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("- ") else {
            continue;
        };
        if rest.contains('<') || rest.starts_with("无发现") || rest.trim() == "无" {
            continue;
        }
        let parts: Vec<&str> = rest.split('|').map(str::trim).collect();
        if parts.len() < 5 {
            continue;
        }
        issues.push(ReviewIssue {
            id: parts[0].to_string(),
            category: parts[1].to_string(),
            severity: parts[2].to_string(),
            location: parts[3].to_string(),
            evidence: parts[4..].join(" | "),
        });
    }
    issues
}

pub fn validate_review_report_for(text: &str, run_id: &str, round: Option<u32>) -> Vec<String> {
    let mut issues = validate_review_report_text(text);
    if meta_value(text, "task_id")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_none()
    {
        issues.push("缺少 task_id".into());
    }
    match meta_value(text, "run_id") {
        None => issues.push("缺少 run_id".into()),
        Some(value) if value != run_id => {
            issues.push(format!("run_id 与本轮不符：{value} ≠ {run_id}"));
        }
        _ => {}
    }
    match meta_value(text, "round") {
        None => issues.push("缺少 round".into()),
        Some(value) => match value.parse::<u32>() {
            Ok(parsed) if (1..=2).contains(&parsed) => {
                if round.is_some_and(|expected| expected != parsed) {
                    issues.push(format!("round 与文件名不符：{parsed}"));
                }
            }
            _ => issues.push(format!("round 只能是 1 或 2：{value}")),
        },
    }
    if meta_value(text, "reviewer")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_none()
    {
        issues.push("缺少 reviewer 身份声明".into());
    }
    if meta_value(text, "reviewed_revision")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_none()
    {
        issues.push("缺少 reviewed_revision（所审业务版本）".into());
    }
    for field in ["isolation_evidence", "before_revision", "after_revision"] {
        if meta_value(text, field)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .is_none()
        {
            issues.push(format!("缺少 {field}（隔离证据与评审前后摘要）"));
        }
    }
    let reviewed = meta_value(text, "reviewed_revision").unwrap_or("");
    let before = meta_value(text, "before_revision").unwrap_or("");
    let after = meta_value(text, "after_revision").unwrap_or("");
    if reviewed != before || after != before {
        issues.push("reviewed_revision / before_revision / after_revision 不一致：评审基线变化或并发改动，须重新评审".into());
    }
    if meta_value(text, "scope_violation") == Some("true") {
        issues.push("scope_violation：评审越权，原报告作废".into());
    }
    let body = section_body(text, "问题").unwrap_or("");
    if body.trim().is_empty() {
        issues.push("问题章节为空：无发现也须写明已审范围、限制与结果".into());
    } else if !body.contains("无发现") && body.trim() != "无" {
        let parsed = parse_review_issues(text);
        if parsed.is_empty() {
            issues.push(
                "问题章节没有可解析的问题行（格式：- <ID> | <category> | <severity> | <位置> | <依据>）"
                    .into(),
            );
        }
        for issue in &parsed {
            if !REVIEW_CATEGORIES.contains(&issue.category.as_str()) {
                issues.push(format!("{}: 未知 category {}", issue.id, issue.category));
            }
            if !REVIEW_SEVERITIES.contains(&issue.severity.as_str()) {
                issues.push(format!("{}: 未知 severity {}", issue.id, issue.severity));
            }
        }
    }
    issues
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disposition {
    pub round: u32,
    pub issue_id: String,
    pub kind: String,
    pub detail: String,
    pub evidence: Vec<String>,
}

/// 解析 run-report `## 评审结论` 一节的作者处置行：
/// `- r1 <问题ID> fixed: <说明> | evidence: <引用>`
/// `- r1 <问题ID> to_decision: <card_id>`
/// `- r1 <问题ID> rebutted: <理由>`
pub fn parse_dispositions(report_text: &str) -> Vec<Disposition> {
    let Some(body) = section_body(report_text, "评审结论") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("- ") else {
            continue;
        };
        let mut head = rest;
        let mut evidence: Vec<String> = Vec::new();
        if let Some((before, after)) = rest.split_once("| evidence:") {
            head = before.trim();
            evidence = after
                .split([',', '，', '、'])
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect();
        }
        let parts: Vec<&str> = head.splitn(3, char::is_whitespace).collect();
        if parts.len() < 3 {
            continue;
        }
        let Some(round) = parts[0]
            .strip_prefix('r')
            .and_then(|v| v.parse::<u32>().ok())
        else {
            continue;
        };
        let issue_id = parts[1].trim().to_string();
        let detail = parts[2].trim();
        let Some((kind, remainder)) = detail.split_once(':') else {
            continue;
        };
        let kind = kind.trim().to_string();
        if !["fixed", "to_decision", "rebutted"].contains(&kind.as_str()) {
            continue;
        }
        out.push(Disposition {
            round,
            issue_id,
            kind,
            detail: remainder.trim().to_string(),
            evidence,
        });
    }
    out
}
