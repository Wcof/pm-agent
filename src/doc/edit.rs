use super::*;
use crate::contracts::{StudioError, StudioResult, digest};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

// ─────────────────────────── Markdown 表格解析与重建 ───────────────────────────

#[derive(Debug, Clone)]
pub(super) struct TableBlock {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) header: Vec<String>,
    pub(super) rows: Vec<Vec<String>>,
    pub(super) separator: String,
}

pub(super) fn split_table_row(line: &str) -> Vec<String> {
    let mut text = line.trim();
    if text.starts_with('|') {
        text = &text[1..];
    }
    if text.ends_with('|') {
        text = &text[..text.len() - 1];
    }
    text.split('|').map(|cell| cell.trim().to_owned()).collect()
}

pub(super) fn is_table_separator(line: &str) -> bool {
    let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains('|')
        && compact.chars().all(|c| c == '|' || c == '-' || c == ':')
        && compact.contains('-')
}

pub(super) fn find_tables(doc: &ParsedDoc, index: usize) -> Vec<TableBlock> {
    let section = &doc.sections[index];
    let mut blocks = Vec::new();
    let mut i = section.start + 1;
    while i + 1 < section.end {
        if doc.lines[i].contains('|') && is_table_separator(&doc.lines[i + 1]) {
            let header = split_table_row(&doc.lines[i]);
            let separator = doc.lines[i + 1].clone();
            let mut rows = Vec::new();
            let mut j = i + 2;
            while j < section.end && doc.lines[j].contains('|') && !doc.lines[j].trim().is_empty() {
                rows.push(split_table_row(&doc.lines[j]));
                j += 1;
            }
            blocks.push(TableBlock {
                start: i,
                end: j,
                header,
                rows,
                separator,
            });
            i = j;
        } else {
            i += 1;
        }
    }
    blocks
}

pub(super) fn parse_tables(doc: &ParsedDoc, index: usize) -> Vec<Value> {
    find_tables(doc, index)
        .into_iter()
        .enumerate()
        .map(|(table_index, block)| {
            json!({
                "table_index": table_index,
                "line_start": block.start + 1,
                "line_end": block.end,
                "headers": block.header,
                "columns": block.header,
                "rows": block.rows,
                "row_count": block.rows.len(),
            })
        })
        .collect()
}

pub(super) fn format_table(block: &TableBlock) -> Vec<String> {
    let columns = block
        .header
        .len()
        .max(block.rows.iter().map(Vec::len).max().unwrap_or(0));
    let mut widths = vec![0usize; columns];
    for row in std::iter::once(&block.header).chain(block.rows.iter()) {
        for (index, cell) in row.iter().enumerate().take(columns) {
            widths[index] = widths[index].max(cell.chars().count()).max(3);
        }
    }
    let render = |row: &[String]| {
        let cells: Vec<String> = (0..columns)
            .map(|index| {
                let cell = row.get(index).cloned().unwrap_or_default();
                let pad = widths[index].saturating_sub(cell.chars().count());
                format!("{cell}{}", " ".repeat(pad))
            })
            .collect();
        format!("| {} |", cells.join(" | "))
    };
    let separator = block.separator.clone();
    std::iter::once(render(&block.header))
        .chain(std::iter::once(separator))
        .chain(block.rows.iter().map(|row| render(row)))
        .collect()
}

// ─────────────────────────── doc_edit ───────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocEditInput {
    /// 项目内相对 Markdown 路径
    #[serde(default)]
    pub path: String,
    /// replace_section | insert_section | delete_section | upsert_rule | edit_table_cell |
    /// upsert_table_row | delete_table_row | set_lock | comment_add | comment_resolve |
    /// comment_delete | batch | undo | redo | undo_group | accept_group
    pub action: String,
    #[serde(default)]
    pub anchor: Option<String>,
    #[serde(default)]
    pub new_anchor: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub level: Option<u32>,
    #[serde(default)]
    pub content: Option<String>,
    /// 仅替换本章节自身导语（到首个子标题之前），保留全部子章节。
    #[serde(default)]
    pub own_only: Option<bool>,
    #[serde(default)]
    pub position: Option<String>,
    #[serde(default)]
    pub relative_to: Option<String>,
    #[serde(default)]
    pub before: Option<String>,
    #[serde(default)]
    pub after: Option<String>,
    #[serde(default)]
    pub expected_digest: Option<String>,
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub actor_id: Option<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub rule: Option<Value>,
    #[serde(default)]
    pub rule_id: Option<String>,
    #[serde(default)]
    pub source_refs: Option<Value>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub decision: Option<String>,
    #[serde(default)]
    pub actor: Option<String>,
    #[serde(default)]
    pub precondition: Option<String>,
    #[serde(default)]
    pub effect: Option<String>,
    #[serde(default)]
    pub failure: Option<String>,
    #[serde(default)]
    pub table_index: Option<u32>,
    #[serde(default)]
    pub row: Option<u32>,
    #[serde(default)]
    pub column: Option<u32>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub values: Option<Vec<String>>,
    #[serde(default)]
    pub cells: Option<Vec<String>>,
    #[serde(default)]
    pub row_values: Option<Vec<String>>,
    #[serde(default)]
    pub locked: Option<bool>,
    #[serde(default)]
    pub comment_id: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub comment_text: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub ops: Option<Vec<Value>>,
    /// false 跳过文档变更后的 .rules.json 静默同步；默认自动同步。
    #[serde(default)]
    pub sync_contract: Option<bool>,
    /// action=compile_contract 时：true 把确定性投影写入 rule_contract_path。
    #[serde(default)]
    pub write: Option<bool>,
    /// action=compile_contract 时指定输出路径（默认同目录 <stem>.rules.json）。
    #[serde(default)]
    pub rule_contract_path: Option<String>,
}

pub(super) fn require_anchor(input: &DocEditInput) -> StudioResult<&str> {
    input
        .anchor
        .as_deref()
        .filter(|anchor| !anchor.is_empty())
        .ok_or_else(|| invalid("缺少 anchor", "传入目标章节 anchor"))
}

pub(super) fn require_section(doc: &ParsedDoc, anchor: &str) -> StudioResult<usize> {
    section_by_anchor(doc, anchor).ok_or_else(|| {
        StudioError::new("ANCHOR_NOT_FOUND", anchor, "先用 doc_read outline 查看锚点")
    })
}

pub(super) fn clause_lock(doc: &ParsedDoc, index: usize, allow_locked: bool) -> StudioResult<()> {
    if doc.sections[index].effective_locked && !allow_locked {
        return Err(StudioError::new(
            "CLAUSE_LOCKED",
            doc.sections[index].anchor.clone(),
            "该章节被人工锁定（含子树或祖先锁），先用文档视图解锁",
        ));
    }
    Ok(())
}

pub(super) fn build_heading(
    level: usize,
    anchor: Option<&str>,
    title: &str,
    locked: bool,
) -> String {
    let mut line = format!(
        "{} {}",
        "#".repeat(level.clamp(1, 6)),
        if let Some(anchor) = anchor {
            format!("[{anchor}] {title}")
        } else {
            title.to_owned()
        }
    );
    if locked {
        line.push_str(" <!-- pm:locked -->");
    }
    line.trim_end().to_owned()
}

/// 内容首行若已是刚生成的同级标题（含带 [anchor] 或剥离后的写法），不重复拼接。
pub(super) fn strip_duplicate_heading(content: &str, heading: &str) -> String {
    let Some((level, raw)) = heading_parts(heading) else {
        return content.to_owned();
    };
    let raw = raw.trim_end_matches("<!-- pm:locked -->").trim();
    let (_, without_anchor) = split_anchor(raw);
    let candidates = [raw.to_owned(), without_anchor.trim().to_owned()];
    let mut lines = content.split('\n').collect::<Vec<_>>();
    let Some(index) = lines.iter().position(|line| !line.trim().is_empty()) else {
        return content.to_owned();
    };
    let Some((actual_level, actual_raw)) = heading_parts(lines[index]) else {
        return content.to_owned();
    };
    if actual_level == level
        && candidates
            .iter()
            .any(|candidate| candidate == actual_raw.trim())
    {
        lines.remove(index);
        let rest = lines.join("\n");
        let rest = rest.trim_start_matches('\n');
        return if rest.is_empty() {
            String::new()
        } else {
            format!("\n{rest}")
        };
    }
    content.to_owned()
}

pub(super) fn end_insert_index(doc: &ParsedDoc) -> usize {
    if doc.lines.last().is_some_and(|line| line.is_empty()) {
        doc.lines.len() - 1
    } else {
        doc.lines.len()
    }
}

pub(super) fn text_after_table_edit(
    doc: &ParsedDoc,
    index: usize,
    input: &DocEditInput,
) -> StudioResult<String> {
    let blocks = find_tables(doc, index);
    let table_index = input.table_index.unwrap_or(0) as usize;
    let block = blocks.get(table_index).cloned().ok_or_else(|| {
        StudioError::new(
            "TABLE_NOT_FOUND",
            table_index.to_string(),
            "先用 doc_read section 查看 tables",
        )
    })?;
    let mut block = block;
    match input.action.as_str() {
        "edit_table_cell" => {
            let row = input
                .row
                .ok_or_else(|| invalid("edit_table_cell 需要 row", "传入数据行索引"))?
                as usize;
            let column = input
                .column
                .ok_or_else(|| invalid("edit_table_cell 需要 column", "传入列索引"))?
                as usize;
            let value = input.value.clone().unwrap_or_default();
            let target = block.rows.get_mut(row).ok_or_else(|| {
                StudioError::new("TABLE_ROW_NOT_FOUND", row.to_string(), "核对行号")
            })?;
            if column >= target.len() {
                return Err(StudioError::new(
                    "TABLE_COLUMN_NOT_FOUND",
                    column.to_string(),
                    "核对列号",
                ));
            }
            target[column] = value;
        }
        "upsert_table_row" => {
            let row = input.row.unwrap_or(block.rows.len() as u32) as usize;
            let values = input
                .values
                .clone()
                .or_else(|| input.cells.clone())
                .or_else(|| input.row_values.clone())
                .unwrap_or_default();
            if row > block.rows.len() {
                return Err(StudioError::new(
                    "TABLE_ROW_NOT_FOUND",
                    row.to_string(),
                    "只能追加或更新已有数据行",
                ));
            }
            let mut new_row = vec![String::new(); block.header.len()];
            for (index, value) in values.into_iter().enumerate() {
                if index < new_row.len() {
                    new_row[index] = value;
                }
            }
            if row == block.rows.len() {
                block.rows.push(new_row);
            } else {
                block.rows[row] = new_row;
            }
        }
        "delete_table_row" => {
            let row = input
                .row
                .ok_or_else(|| invalid("delete_table_row 需要 row", "传入数据行索引"))?
                as usize;
            if row >= block.rows.len() {
                return Err(StudioError::new(
                    "TABLE_ROW_NOT_FOUND",
                    row.to_string(),
                    "核对行号",
                ));
            }
            block.rows.remove(row);
        }
        _ => unreachable!(),
    }
    let formatted = format_table(&block);
    let mut lines = doc.lines.clone();
    lines.splice(block.start..block.end, formatted);
    Ok(lines.join("\n"))
}

pub(super) fn text_value(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(text.trim().to_owned()),
        Some(Value::Array(items)) => Some(
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
        ),
        Some(Value::Null) | None => None,
        Some(other) => Some(other.to_string()),
    }
}

pub(super) fn rule_block_from_input(
    op: &DocEditInput,
) -> StudioResult<(String, Option<String>, String, usize)> {
    let empty = Map::new();
    let object = op
        .rule
        .as_ref()
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| op.rule_id.clone())
        .or_else(|| op.anchor.clone())
        .ok_or_else(|| invalid("upsert_rule 需要 rule.id / rule_id / anchor", "传入规则 id"))?;
    validate_id(&id)?;
    let pick = |key: &str, top: &Option<String>| -> Option<String> {
        object
            .get(key)
            .and_then(|value| text_value(Some(value)))
            .or_else(|| top.as_ref().map(|text| text.trim().to_owned()))
    };
    let source_refs = object
        .get("source_refs")
        .and_then(|value| text_value(Some(value)))
        .or_else(|| {
            op.source_refs
                .as_ref()
                .and_then(|value| text_value(Some(value)))
        })
        .unwrap_or_default();
    let status = pick("status", &op.status)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !["decided", "assumed", "unresolved"].contains(&status.as_str()) {
        return Err(invalid(
            "upsert_rule status 必须是 decided | assumed | unresolved",
            "检查规则 status",
        ));
    }
    let fields = [
        ("decision", pick("decision", &op.decision)),
        ("actor", pick("actor", &op.actor)),
        ("precondition", pick("precondition", &op.precondition)),
        ("effect", pick("effect", &op.effect)),
        ("failure", pick("failure", &op.failure)),
    ];
    for (name, value) in &fields {
        if value.as_deref().is_none_or(|text| text.is_empty()) {
            return Err(invalid(
                format!("upsert_rule 缺少 {name}"),
                "补齐 8 个结构化规则字段",
            ));
        }
    }
    if source_refs.is_empty() {
        return Err(invalid(
            "upsert_rule 缺少 source_refs",
            "补齐 8 个结构化规则字段",
        ));
    }
    let clean = |text: &str| text.replace(['\n', '\r'], " ").trim().to_owned();
    let mut content = String::new();
    content.push_str(&format!("- **status**: {}\n", clean(&status)));
    content.push_str(&format!("- **source_refs**: {}\n", clean(&source_refs)));
    for (name, value) in fields {
        content.push_str(&format!(
            "- **{name}**: {}\n",
            clean(value.as_deref().unwrap_or(""))
        ));
    }
    let explicit_title = op
        .title
        .as_deref()
        .or_else(|| object.get("title").and_then(Value::as_str))
        .map(clean)
        .filter(|text| !text.is_empty());
    Ok((
        id,
        explicit_title,
        content.trim_end().to_owned(),
        op.level.unwrap_or(3) as usize,
    ))
}

pub(super) fn apply_single_edit(
    text: &str,
    op: &DocEditInput,
    allow_locked: bool,
) -> StudioResult<String> {
    let doc = parse_doc(text);
    match op.action.as_str() {
        "replace_section" => {
            let index = require_section(&doc, require_anchor(op)?)?;
            clause_lock(&doc, index, allow_locked)?;
            let section = &doc.sections[index];
            let own_only = op.own_only.unwrap_or(false);
            let splice_end = if own_only {
                own_end(&doc, index)
            } else {
                section.end
            };
            let heading = if let Some(title) = op.title.as_deref() {
                build_heading(
                    section.level,
                    section.explicit.then_some(section.anchor.as_str()),
                    title,
                    section.locked,
                )
            } else {
                doc.lines[section.start].clone()
            };
            let content =
                strip_duplicate_heading(&op.content.clone().unwrap_or_default(), &heading);
            let mut replacement: Vec<String> = vec![heading];
            // 保留原章节的段首、段尾分隔和文件末尾换行，避免局部改字移动空行。
            let body = &doc.lines[section.start + 1..splice_end];
            let leading = body.iter().take_while(|s| s.is_empty()).count();
            let trailing = body[leading..]
                .iter()
                .rev()
                .take_while(|s| s.is_empty())
                .count();
            let trimmed = content.trim_matches('\n');
            if !trimmed.is_empty() {
                replacement.extend_from_slice(&body[..leading]);
                replacement.extend(trimmed.split('\n').map(str::to_owned));
            }
            replacement.extend_from_slice(&body[body.len() - trailing..]);
            let mut lines = doc.lines.clone();
            lines.splice(section.start..splice_end, replacement);
            Ok(lines.join("\n"))
        }
        "insert_section" => {
            let new_anchor = op
                .new_anchor
                .clone()
                .or_else(|| op.anchor.clone())
                .ok_or_else(|| {
                    invalid(
                        "insert_section 需要新章节 anchor",
                        "传入 anchor 或 new_anchor",
                    )
                })?;
            validate_id(&new_anchor)?;
            if doc
                .sections
                .iter()
                .any(|section| section.anchor == new_anchor)
            {
                return Err(StudioError::new(
                    "DUPLICATE_ANCHOR",
                    new_anchor,
                    "显式锚点不能重复",
                ));
            }
            let target = op
                .relative_to
                .clone()
                .or_else(|| op.before.clone())
                .or_else(|| op.after.clone())
                .or_else(|| {
                    if op.new_anchor.is_some() {
                        op.anchor.clone()
                    } else {
                        None
                    }
                });
            let mut position = op.position.clone().unwrap_or_else(|| {
                if op.before.is_some() {
                    "before".into()
                } else if op.after.is_some() {
                    "after".into()
                } else {
                    "end".into()
                }
            });
            if op.before.is_some() {
                position = "before".into();
            }
            if op.after.is_some() {
                position = "after".into();
            }
            let level = op.level.unwrap_or(2).clamp(1, 6) as usize;
            let title = op.title.clone().unwrap_or_else(|| "新章节".to_owned());
            let heading = build_heading(level, Some(&new_anchor), &title, false);
            let content =
                strip_duplicate_heading(&op.content.clone().unwrap_or_default(), &heading);
            let block = format!("{heading}\n{}", content.trim_end_matches('\n'));
            let insert_at = match (target.as_deref(), position.as_str()) {
                (Some(target_anchor), "before") => doc
                    .sections
                    .get(require_section(&doc, target_anchor)?)
                    .map(|s| s.start)
                    .unwrap(),
                (Some(target_anchor), "after") => doc
                    .sections
                    .get(require_section(&doc, target_anchor)?)
                    .map(|s| s.end)
                    .unwrap(),
                _ => end_insert_index(&doc),
            };
            let mut lines = doc.lines.clone();
            lines.splice(insert_at..insert_at, block.split('\n').map(str::to_owned));
            Ok(lines.join("\n"))
        }
        "delete_section" => {
            let index = require_section(&doc, require_anchor(op)?)?;
            clause_lock(&doc, index, allow_locked)?;
            let section = &doc.sections[index];
            let mut lines = doc.lines.clone();
            lines.splice(section.start..section.end, std::iter::empty::<String>());
            Ok(lines.join("\n"))
        }
        "upsert_rule" => {
            let (id, explicit_title, block_content, level) = rule_block_from_input(op)?;
            let existing = section_by_anchor(&doc, &id);
            if let Some(index) = existing {
                clause_lock(&doc, index, allow_locked)?;
            }
            let (title, locked) = match existing {
                Some(index) => (
                    explicit_title.unwrap_or_else(|| doc.sections[index].title.clone()),
                    doc.sections[index].locked,
                ),
                None => (
                    explicit_title.unwrap_or_else(|| format!("规则 {id}")),
                    false,
                ),
            };
            let mut block = String::new();
            block.push_str(&build_heading(level, Some(&id), &title, locked));
            block.push('\n');
            block.push_str(&block_content);
            let mut lines = doc.lines.clone();
            match existing {
                Some(index) => {
                    let section = &doc.sections[index];
                    lines.splice(
                        section.start..section.end,
                        block.split('\n').map(str::to_owned),
                    );
                }
                None => {
                    let at = end_insert_index(&doc);
                    lines.splice(at..at, block.split('\n').map(str::to_owned));
                }
            }
            Ok(lines.join("\n"))
        }
        "edit_table_cell" | "upsert_table_row" | "delete_table_row" => {
            let index = require_section(&doc, require_anchor(op)?)?;
            clause_lock(&doc, index, allow_locked)?;
            text_after_table_edit(&doc, index, op)
        }
        "set_lock" => {
            if !allow_locked {
                return Err(StudioError::new(
                    "LOCK_HUMAN_ONLY",
                    "set_lock 只能由人工 UI 通道调用",
                    "在文档视图中点击锁定/解锁",
                ));
            }
            let index = require_section(&doc, require_anchor(op)?)?;
            let want = op.locked.unwrap_or(!doc.sections[index].locked);
            let mut lines = doc.lines.clone();
            let line = lines[doc.sections[index].start].trim_end().to_owned();
            let line = if want {
                if line.contains("<!-- pm:locked -->") {
                    line
                } else {
                    format!("{line} <!-- pm:locked -->")
                }
            } else {
                line.replace("<!-- pm:locked -->", "").trim_end().to_owned()
            };
            lines[doc.sections[index].start] = line;
            Ok(lines.join("\n"))
        }
        other => Err(invalid(
            format!("未知 doc_edit action：{other}"),
            "合法 action：replace_section / insert_section / delete_section / upsert_rule / edit_table_cell / upsert_table_row / delete_table_row / set_lock / comment_add / comment_resolve / comment_delete / batch / undo / redo / undo_group / accept_group；可调 pm_tool_search(names:[\"doc_edit\"], include_schema:true) 查看示例",
        )),
    }
}

pub(super) fn history_entry(
    before: &str,
    after: &str,
    owner: &str,
    actor_id: &str,
    group_id: Option<&str>,
    summary: &str,
) -> Value {
    json!({
        "id": format!("entry-{}", &digest(format!("{}:{}:{}", now_ms(), before.len(), after.len()).as_bytes())[..16]),
        "at": now_ms(),
        "owner": owner,
        "actor_id": actor_id,
        "group_id": group_id,
        "undone": false,
        "before": before,
        "after": after,
        "before_digest": digest(before.as_bytes()),
        "after_digest": digest(after.as_bytes()),
        "summary": summary,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn touch_checkpoint(
    history: &mut Value,
    group_id: &str,
    actor_id: &str,
    owner: &str,
    before: &str,
    after: &str,
    entry_id: &str,
    summary: &str,
) -> StudioResult<()> {
    let checkpoints = history["checkpoints"].as_array_mut().unwrap();
    let before_digest = digest(before.as_bytes());
    let after_digest = digest(after.as_bytes());
    if let Some(checkpoint) = checkpoints
        .iter_mut()
        .find(|item| item["group_id"] == group_id)
    {
        if checkpoint["actor_id"].as_str() != Some(actor_id)
            || checkpoint["owner"].as_str() != Some(owner)
        {
            return Err(StudioError::new(
                "GROUP_OWNERSHIP_MISMATCH",
                group_id,
                "同一 group_id 只能由首次创建的 actor_id 复用",
            ));
        }
        if checkpoint["interrupted"].as_bool() != Some(true)
            && checkpoint["after_digest"].as_str() != Some(before_digest.as_str())
        {
            checkpoint["interrupted"] = json!(true);
            checkpoint["interrupted_at"] = json!(now_ms());
        }
        checkpoint["after_digest"] = json!(after_digest);
        checkpoint["after"] = json!(after);
        checkpoint["updated_at"] = json!(now_ms());
        if let Some(steps) = checkpoint["steps"].as_array_mut() {
            steps.push(json!(entry_id));
        }
    } else {
        checkpoints.push(json!({
            "group_id": group_id,
            "owner": owner,
            "actor_id": actor_id,
            "created_at": now_ms(),
            "updated_at": now_ms(),
            "steps": [entry_id],
            "before": before,
            "after": after,
            "before_digest": before_digest,
            "after_digest": after_digest,
            "interrupted": false,
            "accepted": false,
            "summary": summary,
        }));
        while checkpoints.len() > CHECKPOINT_LIMIT {
            checkpoints.remove(0);
        }
    }
    Ok(())
}

pub(super) fn history_snapshot_baseline(history: &Value, expected_digest: &str) -> Option<String> {
    let entries = history["entries"].as_array()?;
    for entry in entries.iter().rev() {
        if entry["after_digest"].as_str() == Some(expected_digest)
            && let Some(text) = entry["after"].as_str()
        {
            return Some(text.to_owned());
        }
        if entry["before_digest"].as_str() == Some(expected_digest)
            && let Some(text) = entry["before"].as_str()
        {
            return Some(text.to_owned());
        }
    }
    None
}

pub(super) fn rebase_anchor(input: &DocEditInput) -> Option<String> {
    if input.anchor.is_some() {
        input.anchor.clone()
    } else if let Some(ops) = &input.ops {
        ops.iter()
            .find_map(|op| op.get("anchor").and_then(Value::as_str).map(str::to_owned))
    } else {
        None
    }
}
