//! v5.2 DSH-05b：自主交付 run-report 的集中解析与结构校验。
//!
//! 位置固定为 `<data>/artifacts/deliveries/<run_id>.md`（执行方案第 1 节）。
//! 报告属于受控 M1 写入，独立于原型源码和用户 PRD 列表。

pub const RUN_REPORT_SECTIONS: [&str; 6] = [
    "本轮结论",
    "交付物清单",
    "待你拍板",
    "不确定清单",
    "评审结论",
    "自检结果",
];

/// 轻量读取 frontmatter 的单个标量字段（不解析完整 YAML，保持和模板一致）。
pub fn meta_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let rest = text.strip_prefix("---\n")?;
    let (header, _) = rest.split_once("\n---\n")?;
    header.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        (name.trim() == key).then(|| value.trim().trim_matches('"'))
    })
}

pub fn validate_run_report_text(text: &str) -> Vec<String> {
    let mut issues = Vec::new();
    let template = super::document_template(text);
    if template.as_deref() != Some("run-report") {
        issues.push("template 必须是 run-report".into());
    }
    let mut headings = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let title = line.trim_start_matches('#').trim();
        if RUN_REPORT_SECTIONS
            .iter()
            .any(|section| title.starts_with(section))
        {
            headings.push((index, title));
        }
    }
    for section in RUN_REPORT_SECTIONS {
        let Some((start, _)) = headings
            .iter()
            .find(|(_, title)| title.starts_with(section))
        else {
            issues.push(format!("缺少章节：{section}"));
            continue;
        };
        let end = headings
            .iter()
            .map(|(index, _)| *index)
            .find(|index| *index > *start)
            .unwrap_or(text.lines().count());
        let mut body = text.lines().skip(start + 1).take(end - start - 1);
        let has_content = body.any(|line| {
            let value = line.trim();
            !value.is_empty()
                && (value != "待评审" || section == "评审结论")
                && !value.starts_with('<')
                && value.trim_start_matches(['-', '*', '·', ' ']).trim() != "无"
        });
        if !has_content {
            issues.push(format!("章节缺少实质内容：{section}"));
        }
    }
    issues
}

/// v5.2 DSH-05c：在结构校验之上核对本轮关联，旧轮报告不能冒用。
pub fn validate_run_report_for(text: &str, run_id: &str, task_id: Option<&str>) -> Vec<String> {
    let mut issues = validate_run_report_text(text);
    match meta_value(text, "run_id") {
        None => issues.push("缺少 run_id".into()),
        Some(value) if value != run_id => {
            issues.push(format!("run_id 与本轮不符：{value} ≠ {run_id}"));
        }
        _ => {}
    }
    if let Some(expected) = task_id {
        match meta_value(text, "task_id") {
            None => issues.push("缺少 task_id（必须与本轮任务一致）".into()),
            Some(value) if value != expected => {
                issues.push(format!("task_id 与任务不符：{value} ≠ {expected}"));
            }
            _ => {}
        }
    }
    if meta_value(text, "status") == Some("已签收") {
        issues.push("报告不能自称已签收；人工签收独立于任务状态".into());
    }
    issues
}

pub fn run_report_path(workspace: &crate::workspace::Workspace, run_id: &str) -> String {
    workspace.data_path(&format!("artifacts/deliveries/{run_id}.md"))
}
