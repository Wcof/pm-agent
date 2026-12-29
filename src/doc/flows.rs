use super::*;
use crate::contracts::StudioResult;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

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

// Only explicitly annotated nodes are addressable. The display index can change on reorder.
fn bindings(code: &str, anchor: &str, explicit: bool) -> Vec<Value> {
    let identifiers: BTreeSet<_> = code
        .lines()
        .map(str::trim)
        .filter(|s| !s.starts_with("%%"))
        .flat_map(|s| s.split(|c: char| !(c.is_alphanumeric() || c == '_')))
        .filter(|s| !s.is_empty())
        .collect();
    code.lines().enumerate().filter_map(|(line,raw)| {
        let mut items=raw.trim().strip_prefix("%%")?.trim().strip_prefix("pm:node=")?.split_whitespace();
        let id=items.next()?;
        let mut node=json!({"id":id, "key":format!("{anchor}:{id}"), "line":line+1, "exists":identifiers.contains(id),"stable":explicit});
        for pair in items {
            if let Some((k,v))=pair.split_once('=') && matches!(k,"features"|"rules"|"boards"|"stories") {
                node[k]=json!(super::features::split_link_values(v));
            }
        }
        Some(node)
    }).collect()
}

pub(super) fn doc_read_flows(path: &str, file_digest: &str, text: &str, doc: &ParsedDoc) -> Value {
    let diagrams = flow_diagrams(text, doc);
    json!({
        "path": norm(path),
        "file_digest": file_digest,
        "mode": "flows",
        "total_diagrams": diagrams.len(),
        "diagrams": diagrams,
    })
}

pub(super) fn flow_diagrams(text: &str, doc: &ParsedDoc) -> Vec<Value> {
    let blocks = mermaid_code_blocks(text);
    let mut diagrams = Vec::new();
    for (index, (start, end, code)) in blocks.into_iter().enumerate() {
        let owner = doc.section_at(start);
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
        let stable = owner.is_some_and(|i| doc.sections[i].explicit);
        let nodes = bindings(&code, &anchor, stable);
        diagrams.push(json!({
            "flow_id":stable.then_some(&anchor), "nodes":nodes,
            "granularity":if stable && !nodes.is_empty(){"node"}else{"section"},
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
    diagrams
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

pub(super) fn requested_rules(doc: &ParsedDoc, tokens: &[String]) -> BTreeSet<String> {
    if tokens.is_empty() {
        return BTreeSet::new();
    }
    let wanted: BTreeSet<_> = tokens.iter().map(|t| normalize_rule_token(t)).collect();
    doc.rules
        .iter()
        .filter_map(|rule| rule["id"].as_str())
        .map(str::to_ascii_lowercase)
        .filter(|id| wanted.contains(id) || wanted.contains(id.split('-').next().unwrap_or(id)))
        .collect()
}

// 由调用方按章节统一转成 ASCII 小写，避免每条规则都复制一份正文。
pub(super) fn contains_rule_token(lower: &str, id: &str) -> bool {
    let short = id.split('-').next().unwrap_or(id);
    [id, short].into_iter().any(|token| {
        token.len() >= 3
            && lower.match_indices(token).any(|(start, _)| {
                let before = lower[..start].chars().next_back();
                let after = lower[start + token.len()..].chars().next();
                before.is_none_or(|c| !c.is_ascii_alphanumeric())
                    && after.is_none_or(|c| !c.is_ascii_alphanumeric())
            })
    })
}

pub(super) fn referenced_rules<'a>(
    doc: &'a ParsedDoc,
    content: &str,
) -> impl Iterator<Item = &'a str> {
    let lower = content.to_ascii_lowercase();
    doc.rules
        .iter()
        .filter_map(|rule| rule["id"].as_str())
        .filter(move |id| contains_rule_token(&lower, &id.to_ascii_lowercase()))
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

pub(super) fn available_boards(bound: &[(usize, Vec<String>)]) -> Vec<String> {
    let mut boards = Vec::new();
    let mut seen = BTreeSet::new();
    for (_, found) in bound {
        for board in found {
            if seen.insert(board) {
                boards.push(board.clone());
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
    content: &str,
    boards: &[String],
    matched_by: &str,
) -> Value {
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

pub(super) fn global_section_slice(
    doc: &ParsedDoc,
    bound: &[(usize, Vec<String>)],
) -> (Vec<Value>, bool) {
    // 给 JSON 包装留出余量，保证调用方按序列化串量也 ≤ 4,000 字符。
    const LIMIT: usize = 3_600;
    let candidates = (0..doc.sections.len())
        .filter(|index| doc.sections[*index].level == 2)
        .filter(|index| bound.binary_search_by_key(index, |(i, _)| *i).is_err());
    let mut out = Vec::new();
    let mut used = 2usize;
    let mut truncated_any = false;
    for index in candidates {
        // 即使空预览也要容纳这些字段。当前标题过长时仍给后面的短标题留机会。
        const MIN_BYTES: usize = br#"{"anchor":"","title":"","line_start":0,"line_end":0,"char_count":0,"content":"","truncated":true}"#.len();
        if used + MIN_BYTES >= LIMIT {
            return (out, true);
        }
        let section = &doc.sections[index];
        if used + MIN_BYTES + section.anchor.len() + section.title.len() >= LIMIT {
            truncated_any = true;
            continue;
        }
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

pub(super) fn section_json(
    doc: &ParsedDoc,
    index: usize,
    counts: &BTreeMap<&str, usize>,
    full: bool,
) -> Value {
    let section = &doc.sections[index];
    let lines = &doc.lines[section.start..section.end];
    let comment_count = counts
        .get(section.anchor.as_str())
        .copied()
        .unwrap_or_default();
    if full {
        let content = lines.join("\n");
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
    let chars = lines.iter().map(|line| line.chars().count()).sum::<usize>()
        + lines.len().saturating_sub(1);
    map.insert("char_count".into(), json!(chars));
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
