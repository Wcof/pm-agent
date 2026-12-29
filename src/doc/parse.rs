use crate::contracts::{StudioResult, digest};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

// ─────────────────────────── Markdown parser ───────────────────────────

#[derive(Debug, Clone)]
pub(super) struct ParsedSection {
    pub(super) anchor: String,
    pub(super) explicit: bool,
    pub(super) level: usize,
    pub(super) title: String,
    pub(super) start: usize, // 0-based line index, inclusive
    pub(super) end: usize,   // 0-based line index, exclusive
    pub(super) parent: Option<usize>,
    pub(super) locked: bool,
    pub(super) effective_locked: bool,
    pub(super) is_rule: bool,
    pub(super) rule_status: Option<String>,
    pub(super) rule: Option<Value>,
}

#[derive(Debug, Clone)]
pub(super) struct ParsedDoc {
    pub(super) lines: Vec<String>,
    pub(super) frontmatter: Value,
    pub(super) sections: Vec<ParsedSection>,
    pub(super) rules: Vec<Value>,
    pub(super) diagnostics: Vec<Value>,
}

pub(super) fn parse_frontmatter(text: &str) -> (Value, usize) {
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| line.trim() == "---") else {
        return (json!({}), 0);
    };
    let mut end = first.len();
    for (index, line) in lines.enumerate() {
        if line.trim() == "---" {
            let raw = &text[first.len()..end];
            let raw = raw.strip_suffix('\n').unwrap_or(raw);
            let value = serde_yaml_ng::from_str::<Value>(raw).unwrap_or(Value::Null);
            return (if value.is_object() { value } else { json!({}) }, index + 2);
        }
        end += line.len();
    }
    (json!({}), 0)
}

impl ParsedDoc {
    /// 标题按行号递增，最近的前置标题即这一行所属的最深章节。
    pub(super) fn section_at(&self, line: usize) -> Option<usize> {
        self.sections
            .partition_point(|s| s.start <= line)
            .checked_sub(1)
    }
}

pub(super) fn heading_parts(line: &str) -> Option<(usize, String)> {
    let line = line.trim_end_matches('\r').trim_start();
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    if line.len() == hashes
        || !line
            .as_bytes()
            .get(hashes)
            .is_some_and(u8::is_ascii_whitespace)
    {
        return None;
    }
    Some((hashes, line[hashes..].trim().to_owned()))
}

pub(super) fn split_anchor(raw: &str) -> (Option<String>, String) {
    let Some(open) = raw.find('[') else {
        return (None, raw.to_owned());
    };
    let Some(close_rel) = raw[open + 1..].find(']') else {
        return (None, raw.to_owned());
    };
    let inside = &raw[open + 1..open + 1 + close_rel];
    if !inside.is_empty()
        && inside.len() <= 100
        && inside
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        let mut rest = String::new();
        rest.push_str(&raw[..open]);
        rest.push_str(&raw[open + 1 + close_rel + 1..]);
        (Some(inside.to_owned()), rest)
    } else {
        (None, raw.to_owned())
    }
}

pub(super) fn parse_rule_fields(
    lines: &[String],
    start: usize,
    end: usize,
) -> Option<Map<String, Value>> {
    let mut fields = Map::new();
    for line in lines.iter().take(end).skip(start) {
        let trimmed = line.trim_start();
        let Some(content) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        else {
            continue;
        };
        let content = content.trim_start();
        let (key, value) = if let Some(rest) = content.strip_prefix("**") {
            let Some(end_marker) = rest.find("**") else {
                continue;
            };
            let key = rest[..end_marker].trim();
            let after = rest[end_marker + 2..].trim_start();
            let Some(value) = after.strip_prefix(':').or_else(|| after.strip_prefix('：')) else {
                continue;
            };
            (key.to_owned(), value.trim().to_owned())
        } else if let Some(index) = content.find([':', '：']) {
            (
                content[..index].trim().to_owned(),
                content[index
                    + content[index..]
                        .chars()
                        .next()
                        .map(char::len_utf8)
                        .unwrap_or(1)..]
                    .trim()
                    .to_owned(),
            )
        } else {
            continue;
        };
        let key = key.to_ascii_lowercase();
        if matches!(
            key.as_str(),
            "status" | "source_refs" | "actor" | "precondition" | "decision" | "effect" | "failure"
        ) {
            fields.insert(key, Value::String(value));
        }
    }
    (!fields.is_empty()).then_some(fields)
}

#[allow(clippy::needless_range_loop)]
pub(super) fn parse_doc(text: &str) -> ParsedDoc {
    let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let (frontmatter, body_start) = parse_frontmatter(text);
    let mut sections: Vec<ParsedSection> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut fence = false;
    for index in body_start..lines.len() {
        let rawline = lines[index].trim_end_matches('\r');
        let trimmed = rawline.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        let Some((level, raw)) = heading_parts(&lines[index]) else {
            continue;
        };
        let (explicit_anchor, after_anchor) = split_anchor(&raw);
        let locked = after_anchor.contains("<!-- pm:locked -->");
        let title = after_anchor
            .replace("<!-- pm:locked -->", "")
            .trim()
            .trim_end_matches('#')
            .trim()
            .to_owned();
        while stack
            .last()
            .is_some_and(|last| sections[*last].level >= level)
        {
            if let Some(closed) = stack.pop() {
                sections[closed].end = index;
            }
        }
        let parent = stack.last().copied();
        let index_section = sections.len();
        sections.push(ParsedSection {
            anchor: explicit_anchor.clone().unwrap_or_default(),
            explicit: explicit_anchor.is_some(),
            level,
            title: if title.is_empty() {
                "未命名章节".to_owned()
            } else {
                title
            },
            start: index,
            end: lines.len(),
            parent,
            locked,
            effective_locked: locked,
            is_rule: false,
            rule_status: None,
            rule: None,
        });
        stack.push(index_section);
    }
    // 两遍只读 `.locked` 计算 effective_locked：
    // 1) 向下传播：祖先带锁 → 所有子孙受保护（不误锁兄弟章节）；
    // 2) 向上传播：子孙带锁 → 祖先不可整段替换或删除。
    for index in 0..sections.len() {
        let mut ancestor = sections[index].parent;
        while let Some(parent) = ancestor {
            if sections[parent].locked {
                sections[index].effective_locked = true;
                break;
            }
            ancestor = sections[parent].parent;
        }
    }
    for index in 0..sections.len() {
        if sections[index].locked {
            let mut ancestor = sections[index].parent;
            while let Some(parent) = ancestor {
                sections[parent].effective_locked = true;
                ancestor = sections[parent].parent;
            }
        }
    }
    let mut used_anchor: BTreeSet<String> = BTreeSet::new();
    let mut suffixes = BTreeMap::<String, usize>::new();
    for index in 0..sections.len() {
        if !sections[index].explicit {
            let mut titles = vec![sections[index].title.as_str()];
            let mut parent = sections[index].parent;
            while let Some(up) = parent {
                titles.push(sections[up].title.as_str());
                parent = sections[up].parent;
            }
            titles.reverse();
            let base = format!("sec-{}", &digest(titles.join(" / ").as_bytes())[..10]);
            // 已分配的编号只增不减。保留原有顺序，并跳过前文显式占用的后缀。
            sections[index].anchor = if used_anchor.contains(&base) {
                let suffix = suffixes.entry(base.clone()).or_insert(1);
                loop {
                    *suffix += 1;
                    let candidate = format!("{base}-{suffix}");
                    if !used_anchor.contains(&candidate) {
                        break candidate;
                    }
                }
            } else {
                base
            };
        }
        used_anchor.insert(sections[index].anchor.clone());
    }
    let required = [
        "status",
        "source_refs",
        "actor",
        "precondition",
        "decision",
        "effect",
        "failure",
    ];
    let mut diagnostics: Vec<Value> = Vec::new();
    let mut rules: Vec<Value> = Vec::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for index in 0..sections.len() {
        if !sections[index].explicit {
            continue;
        }
        let fields = parse_rule_fields(&lines, sections[index].start + 1, sections[index].end);
        let Some(fields) = fields else { continue };
        sections[index].is_rule = true;
        let rule_id = sections[index].anchor.clone();
        if seen.insert(rule_id.clone(), index).is_some() {
            diagnostics.push(json!({
                "code": "DUPLICATE_RULE_ID", "rule_id": rule_id,
                "message": format!("重复的业务规则 ID：[{rule_id}]"),
                "line": sections[index].start + 1,
            }));
        }
        for field in required {
            if !fields.contains_key(field) {
                diagnostics.push(json!({
                    "code": "MISSING_RULE_FIELD", "rule_id": rule_id, "field": field,
                    "message": format!("规则 [{rule_id}] 缺少必填字段 {field}"),
                    "line": sections[index].start + 1,
                }));
            }
        }
        let status = fields
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        sections[index].rule_status = Some(status.clone());
        if !["decided", "assumed", "unresolved"].contains(&status.as_str()) {
            diagnostics.push(json!({
                "code": "INVALID_RULE_STATUS", "rule_id": rule_id,
                "message": format!("规则 [{rule_id}] status 必须是 decided | assumed | unresolved"),
                "line": sections[index].start + 1,
            }));
            continue;
        }
        if required.iter().any(|field| !fields.contains_key(*field)) {
            continue;
        }
        if status == "unresolved" {
            diagnostics.push(json!({
                "code": "UNRESOLVED_RULE", "rule_id": rule_id, "severity": "warning",
                "message": format!("规则 [{rule_id}] 状态为 unresolved，进入 M4 交付前需人工拍板"),
                "line": sections[index].start + 1,
            }));
        }
        let source_refs = fields["source_refs"]
            .as_str()
            .unwrap_or("")
            .split([',', '，', '、'])
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(|text| Value::String(text.to_owned()))
            .collect::<Vec<_>>();
        let value = json!({
            "id": rule_id,
            "source_refs": source_refs,
            "decision": fields["decision"],
            "status": status,
            "actor": fields["actor"],
            "precondition": fields["precondition"],
            "effect": fields["effect"],
            "failure": fields["failure"],
        });
        sections[index].rule = Some(value.clone());
        rules.push(value);
    }
    ParsedDoc {
        lines,
        frontmatter,
        sections,
        rules,
        diagnostics,
    }
}

/// 读取 PRD frontmatter 的显式轻量模板名；缺省时返回 None（历史文档保持宽容）。
pub fn document_template(text: &str) -> Option<String> {
    parse_frontmatter(text)
        .0
        .get("template")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// 显式标准 PRD 模板的 A 面结构体检：既有规则字段诊断 + 画板绑定完整度。
pub fn template_prd_diagnostics(
    workspace: &crate::workspace::Workspace,
    path: &str,
) -> StudioResult<Vec<Value>> {
    let text = workspace.read(path)?;
    let doc = parse_doc(&text);
    let mut diagnostics = doc.diagnostics.clone();
    if matches!(
        doc.frontmatter["template"].as_str().map(str::trim),
        Some("prd-feature" | "prd-full")
    ) {
        diagnostics.extend(crate::delivery::prd_template_diagnostics(workspace, path)?);
    }
    Ok(diagnostics)
}

pub fn template_prd_diagnostics_with_extra(
    workspace: &crate::workspace::Workspace,
    path: &str,
    extra: &crate::delivery::ArtifactManifest,
) -> StudioResult<Vec<Value>> {
    let text = workspace.read(path)?;
    let doc = parse_doc(&text);
    let mut diagnostics = doc.diagnostics.clone();
    if matches!(
        doc.frontmatter["template"].as_str().map(str::trim),
        Some("prd-feature" | "prd-full")
    ) {
        diagnostics.extend(crate::delivery::prd_template_diagnostics_with_extra(
            workspace, path, extra,
        )?);
    }
    Ok(diagnostics)
}

/// 提取 `<!-- pm:board=<file>.html -->` 显式画板绑定（只读注释，不触碰正文）。
pub fn board_bindings(text: &str) -> Vec<String> {
    let mut bindings = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        let after = &rest[start + 4..];
        let Some(end) = after.find("-->") else { break };
        let comment = &after[..end];
        if let Some(index) = comment.find("pm:board") {
            let tail = &comment[index + "pm:board".len()..];
            if let Some(equal) = tail.find('=') {
                let value = tail[equal + 1..]
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_matches(|character| character == '"' || character == '\'')
                    .trim_start_matches("./")
                    .to_ascii_lowercase();
                if !value.is_empty() {
                    bindings.push(value);
                }
            }
        }
        rest = &after[end + 3..];
    }
    bindings
}
