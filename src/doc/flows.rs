use super::*;
use crate::contracts::StudioResult;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) fn mermaid_code_blocks(text: &str) -> Vec<(usize, usize, String)> {
    let lines = text.split('\n').collect::<Vec<_>>();
    let mut blocks = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let trimmed = lines[index].trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let fence = if trimmed.starts_with("```") {
                "```"
            } else {
                "~~~"
            };
            let info = trimmed
                .trim_start_matches(fence)
                .trim()
                .to_ascii_lowercase();
            if info.split_whitespace().next() == Some("mermaid") {
                let mut end = index + 1;
                while end < lines.len() && !lines[end].trim_start().starts_with(fence) {
                    end += 1;
                }
                if end < lines.len() {
                    blocks.push((index, end, lines[index + 1..end].join("\n")));
                    index = end + 1;
                    continue;
                }
            }
        }
        index += 1;
    }
    blocks
}

pub fn mermaid_block_count(text: &str) -> usize {
    mermaid_code_blocks(text).len()
}

pub(super) fn comment_meta_values(text: &str, name: &str) -> Vec<String> {
    let needle = format!("pm:{name}=");
    let mut values = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        let after = &rest[start + 4..];
        let Some(end) = after.find("-->") else { break };
        let comment = &after[..end];
        if let Some(position) = comment.find(&needle) {
            let tail = &comment[position + needle.len()..];
            let value = tail.split_whitespace().next().unwrap_or("");
            for item in value.split([',', '，', '、']) {
                let item = item
                    .trim()
                    .trim_matches(|character| character == '"' || character == '\'');
                if !item.is_empty() {
                    values.push(item.to_owned());
                }
            }
        }
        rest = &after[end + 3..];
    }
    values
}

pub(super) fn flow_diagram_type(code: &str) -> (&'static str, &'static str) {
    let first = code
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("%%"))
        .unwrap_or("")
        .to_lowercase();
    if first.starts_with("flowchart") || first.starts_with("graph") {
        if code.to_lowercase().contains("subgraph") {
            ("swimlane", "泳道图")
        } else {
            ("flowchart", "业务流程图")
        }
    } else if first.starts_with("sequencediagram") {
        ("sequence", "时序图")
    } else if first.starts_with("statediagram") {
        ("state", "状态流转图")
    } else {
        ("unknown", "其他图")
    }
}

pub(super) fn doc_read_flows(path: &str, file_digest: &str, text: &str, doc: &ParsedDoc) -> Value {
    let blocks = mermaid_code_blocks(text);
    let mut diagrams = Vec::new();
    for (index, (start, end, code)) in blocks.into_iter().enumerate() {
        let mut owner: Option<usize> = None;
        for (section_index, section) in doc.sections.iter().enumerate() {
            if section.start <= start
                && start < section.end
                && owner.is_none_or(|old| doc.sections[old].start < section.start)
            {
                owner = Some(section_index);
            }
        }
        let (title, anchor, heading_line, section_text_value) = match owner {
            Some(section_index) => (
                doc.sections[section_index].title.clone(),
                doc.sections[section_index].anchor.clone(),
                doc.sections[section_index].start + 1,
                section_text(doc, section_index),
            ),
            None => ("未命名流程图".to_owned(), String::new(), 0, String::new()),
        };
        let boards = comment_meta_values(&section_text_value, "boards")
            .into_iter()
            .chain(comment_meta_values(&section_text_value, "board"))
            .map(|board| normalize_board_token(&board))
            .filter(|board| !board.is_empty())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let stories = comment_meta_values(&section_text_value, "stories")
            .into_iter()
            .chain(comment_meta_values(&section_text_value, "story"))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let (diagram_type, diagram_label) = flow_diagram_type(&code);
        diagrams.push(json!({
            "id": format!("flow-{}", index + 1),
            "index": index,
            "title": title,
            "anchor": anchor,
            "heading_line": heading_line,
            "line_start": start + 1,
            "line_end": end + 1,
            "diagram_type": diagram_type,
            "diagram_label": diagram_label,
            "code": code,
            "boards": boards,
            "stories": stories,
        }));
    }
    json!({
        "path": norm(path),
        "file_digest": file_digest,
        "mode": "flows",
        "total_diagrams": diagrams.len(),
        "diagrams": diagrams,
    })
}

pub(super) fn section_text(doc: &ParsedDoc, index: usize) -> String {
    doc.lines[doc.sections[index].start..doc.sections[index].end].join("\n")
}

pub(super) fn normalize_board_token(token: &str) -> String {
    let mut value = token
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim_start_matches("./")
        .to_ascii_lowercase();
    if !value.is_empty() && !value.contains('.') {
        value.push_str(".html");
    }
    value
}

pub(super) fn requested_boards(input: &DocReadInput) -> StudioResult<Vec<String>> {
    let mut boards = Vec::new();
    if let Some(board) = input.board.as_deref() {
        let value = normalize_board_token(board);
        if !value.is_empty() {
            boards.push(value);
        }
    }
    if let Some(extra) = input.boards.as_ref() {
        for board in extra {
            let value = normalize_board_token(board);
            if !value.is_empty() && !boards.contains(&value) {
                boards.push(value);
            }
        }
    }
    if boards.len() > 16 {
        return Err(invalid("boards 最多 16 个", "按单页拆分查询"));
    }
    Ok(boards)
}

pub(super) fn normalize_rule_token(token: &str) -> String {
    token
        .trim()
        .strip_prefix("rule:")
        .unwrap_or(token.trim())
        .to_ascii_lowercase()
}

pub(super) fn rule_token_matches(rule_id: &str, token: &str) -> bool {
    let token = normalize_rule_token(token);
    let id = rule_id.to_ascii_lowercase();
    id == token || id.split('-').next() == Some(token.as_str())
}

pub(super) fn contains_rule_token(text: &str, rule_id: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let id = rule_id.to_ascii_lowercase();
    let short = id.split('-').next().unwrap_or(&id);
    [id.as_str(), short].into_iter().any(|token| {
        token.len() >= 3
            && lower.match_indices(token).any(|(start, _)| {
                let before = lower[..start].chars().next_back();
                let after = lower[start + token.len()..].chars().next();
                before.is_none_or(|c| !c.is_ascii_alphanumeric())
                    && after.is_none_or(|c| !c.is_ascii_alphanumeric())
            })
    })
}

pub(super) fn explicit_board_bindings(text: &str) -> Vec<String> {
    let mut boards = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("<!--") && trimmed.ends_with("-->") && trimmed.contains("pm:board") {
            for board in board_bindings(trimmed) {
                if !boards.contains(&board) {
                    boards.push(board);
                }
            }
        }
    }
    boards
}

pub(super) fn board_bound_sections(doc: &ParsedDoc) -> Vec<(usize, Vec<String>)> {
    (0..doc.sections.len())
        .filter(|index| doc.sections[*index].level == 2)
        .filter_map(|index| {
            let boards = explicit_board_bindings(&section_text(doc, index));
            (!boards.is_empty()).then_some((index, boards))
        })
        .collect()
}

pub(super) fn available_boards(doc: &ParsedDoc) -> Vec<String> {
    let mut boards = Vec::new();
    for (_, found) in board_bound_sections(doc) {
        for board in found {
            if !boards.contains(&board) {
                boards.push(board);
            }
        }
    }
    boards
}

pub(super) fn matched_rule_objects(doc: &ParsedDoc, ids: &BTreeSet<String>) -> Vec<Value> {
    doc.rules
        .iter()
        .filter(|rule| {
            rule["id"]
                .as_str()
                .is_some_and(|id| ids.contains(&id.to_ascii_lowercase()))
        })
        .cloned()
        .collect()
}

pub(super) fn slice_section_value(
    doc: &ParsedDoc,
    index: usize,
    boards: &[String],
    matched_by: &str,
) -> Value {
    let content = section_text(doc, index);
    json!({
        "anchor": doc.sections[index].anchor,
        "title": doc.sections[index].title,
        "level": doc.sections[index].level,
        "line_start": doc.sections[index].start + 1,
        "line_end": doc.sections[index].end,
        "char_count": content.chars().count(),
        "content": content,
        "boards": boards,
        "matched_by": matched_by,
    })
}

pub(super) fn global_section_slice(doc: &ParsedDoc) -> (Vec<Value>, bool) {
    // 给 JSON 包装留出余量，保证调用方按序列化串量也 ≤ 4,000 字符。
    const LIMIT: usize = 3_600;
    let candidates: Vec<usize> = (0..doc.sections.len())
        .filter(|index| doc.sections[*index].level == 2)
        .filter(|index| explicit_board_bindings(&section_text(doc, *index)).is_empty())
        .collect();
    let mut out = Vec::new();
    let mut used = 2usize;
    let mut truncated_any = false;
    for index in candidates {
        let full = section_text(doc, index);
        let total_chars = full.chars().count();
        let mut take = total_chars.min(320);
        loop {
            let preview: String = full.chars().take(take).collect();
            let value = json!({
                "anchor": doc.sections[index].anchor,
                "title": doc.sections[index].title,
                "line_start": doc.sections[index].start + 1,
                "line_end": doc.sections[index].end,
                "char_count": total_chars,
                "content": preview,
                "truncated": take < total_chars,
            });
            let bytes = serde_json::to_vec(&value).map_or(LIMIT + 1, |v| v.len());
            if used + bytes < LIMIT {
                used += bytes + 1;
                out.push(value);
                truncated_any |= take < total_chars;
                break;
            }
            if take == 0 {
                truncated_any = true;
                break;
            }
            take /= 2;
        }
        if used >= LIMIT {
            truncated_any = true;
            break;
        }
    }
    (out, truncated_any)
}

pub(super) fn section_json(doc: &ParsedDoc, index: usize, comments: &Value, full: bool) -> Value {
    let section = &doc.sections[index];
    let content = doc.lines[section.start..section.end].join("\n");
    let comment_count = comments["comments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|comment| comment["anchor"].as_str() == Some(section.anchor.as_str()))
        .count();
    if full {
        return json!({
            "anchor": section.anchor,
            "explicit": section.explicit,
            "level": section.level,
            "title": section.title,
            "locked": section.locked,
            "effective_locked": section.effective_locked,
            "is_rule": section.is_rule,
            "rule_status": section.rule_status,
            "line_start": section.start + 1,
            "line_end": section.end,
            "char_count": content.chars().count(),
            "comment_count": comment_count,
            "content": content,
            "tables": parse_tables(doc, index),
        });
    }
    let mut map = serde_json::Map::new();
    map.insert("anchor".into(), json!(section.anchor));
    map.insert("level".into(), json!(section.level));
    map.insert("title".into(), json!(section.title));
    map.insert("line_start".into(), json!(section.start + 1));
    map.insert("line_end".into(), json!(section.end));
    map.insert("char_count".into(), json!(content.chars().count()));
    if section.explicit != section.is_rule {
        map.insert("explicit".into(), json!(section.explicit));
    }
    if section.locked {
        map.insert("locked".into(), json!(true));
    }
    if section.effective_locked {
        map.insert("effective_locked".into(), json!(true));
    }
    if section.is_rule {
        map.insert("is_rule".into(), json!(true));
        if let Some(status) = &section.rule_status {
            map.insert("rule_status".into(), json!(status));
        }
    } else if let Some(status) = &section.rule_status {
        map.insert("rule_status".into(), json!(status));
    }
    if comment_count > 0 {
        map.insert("comment_count".into(), json!(comment_count));
    }
    Value::Object(map)
}

pub(super) fn section_by_anchor(doc: &ParsedDoc, anchor: &str) -> Option<usize> {
    doc.sections
        .iter()
        .position(|section| section.anchor == anchor)
}

pub(super) fn own_end(doc: &ParsedDoc, index: usize) -> usize {
    let section = &doc.sections[index];
    if let Some(next) = doc.sections.get(index + 1)
        && next.start < section.end
    {
        return next.start;
    }
    section.end
}

pub(super) fn text_by_anchor(doc: &ParsedDoc, anchor: &str, own_only: bool) -> Option<String> {
    section_by_anchor(doc, anchor).map(|index| {
        let end = if own_only {
            own_end(doc, index)
        } else {
            doc.sections[index].end
        };
        doc.lines[doc.sections[index].start..end].join("\n")
    })
}
