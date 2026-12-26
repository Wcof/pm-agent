use super::*;
use crate::{
    contracts::{StudioError, StudioResult},
    workspace::Workspace,
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

// ─────────────────────────── doc_read ───────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocReadInput {
    /// 项目内相对 Markdown 路径
    pub path: String,
    /// outline | section | slice | contract | comments | history
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub anchors: Option<Vec<String>>,
    #[serde(default)]
    pub anchor: Option<String>,
    /// [start, end] 行号（1-based，包含两端）
    #[serde(default)]
    pub line_range: Option<Vec<u64>>,
    /// 单个画板文件名（如 create.html）。mode=slice/contract 时可选过滤。
    #[serde(default)]
    pub board: Option<String>,
    /// 多个画板文件名；与 board 合并，最多 16 个。
    #[serde(default)]
    pub boards: Option<Vec<String>>,
    /// 目标规则 ID（支持 R05 或完整 R05-guide-mapping），与 board 关联规则取并集。
    #[serde(default)]
    pub rule_ids: Option<Vec<String>>,
    /// slice 是否带无页面绑定的全局摘要（默认 true）。
    #[serde(default)]
    pub include_global: Option<bool>,
    /// 按端过滤（如 "H5" / "Web"）。
    #[serde(default)]
    pub platform: Option<String>,
    /// mode=features 按端过滤时是否自动包含「通用」端（默认 true）。
    #[serde(default)]
    pub include_shared: Option<bool>,
    /// 按模块前缀/子串过滤。
    #[serde(default)]
    pub module: Option<String>,
    /// 按优先级过滤（如 "P0"）。
    #[serde(default)]
    pub priority: Option<String>,
    /// 按用户故事 ID 过滤（如 "US01"）。
    #[serde(default)]
    pub story_id: Option<String>,
    /// 按功能 ID 过滤（如 "F01"）。
    #[serde(default)]
    pub feature_id: Option<String>,
    /// mode=slice 时显式指定功能清单路径。
    #[serde(default)]
    pub feature_doc: Option<String>,
}

pub(super) fn read_comments(dir: &Path) -> Value {
    load_sidecar_json(dir, "comments.json", json!({"version": 1, "comments": []}))
        .unwrap_or_else(|_| json!({"version": 1, "comments": []}))
}

pub(super) fn read_history(dir: &Path) -> StudioResult<Value> {
    let history = load_sidecar_json(
        dir,
        "history.json",
        json!({"version": 1, "entries": [], "checkpoints": []}),
    )?;
    if !history.is_object()
        || ["entries", "checkpoints"]
            .iter()
            .any(|key| !history[*key].is_null() && !history[*key].is_array())
    {
        return Err(invalid("文档历史格式无效", "请保留原文件并核对编辑历史"));
    }
    Ok(history)
}

pub(super) fn doc_read_slice(
    path: &str,
    file_digest: &str,
    text: &str,
    doc: &ParsedDoc,
    input: &DocReadInput,
) -> StudioResult<Value> {
    let targets = requested_boards(input)?;
    let rule_tokens = input.rule_ids.as_deref().unwrap_or(&[]);
    if rule_tokens.len() > 32 {
        return Err(invalid("rule_ids 最多 32 个", "按规则拆分查询"));
    }
    let bound = board_bound_sections(doc);
    let all_boards = available_boards(doc);
    let mut selected: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut unmatched_boards = Vec::new();
    for board in &targets {
        let mut hit = false;
        for (index, bindings) in &bound {
            if bindings.iter().any(|candidate| candidate == board) {
                selected.entry(*index).or_default().insert("board".into());
                hit = true;
            }
        }
        if !hit {
            unmatched_boards.push(board.clone());
        }
    }
    let mut explicit_rule_ids: BTreeSet<String> = BTreeSet::new();
    for token in rule_tokens {
        for rule in &doc.rules {
            if rule["id"]
                .as_str()
                .is_some_and(|id| rule_token_matches(id, token))
            {
                explicit_rule_ids.insert(rule["id"].as_str().unwrap_or("").to_ascii_lowercase());
            }
        }
    }
    if !explicit_rule_ids.is_empty() {
        for (index, _) in &bound {
            let content = section_text(doc, *index);
            if doc.rules.iter().any(|rule| {
                rule["id"].as_str().is_some_and(|id| {
                    explicit_rule_ids.contains(&id.to_ascii_lowercase())
                        && contains_rule_token(&content, id)
                })
            }) {
                selected.entry(*index).or_default().insert("rule".into());
            }
        }
        for (index, section) in doc.sections.iter().enumerate() {
            if section.is_rule && explicit_rule_ids.contains(&section.anchor.to_ascii_lowercase()) {
                selected.entry(index).or_default().insert("rule".into());
            }
        }
    }
    let mut matched_rules: BTreeSet<String> = explicit_rule_ids.clone();
    let mut matched_sections = Vec::new();
    for (index, kinds) in &selected {
        let content = section_text(doc, *index);
        for rule in &doc.rules {
            if rule["id"]
                .as_str()
                .is_some_and(|id| contains_rule_token(&content, id))
            {
                matched_rules.insert(rule["id"].as_str().unwrap_or("").to_ascii_lowercase());
            }
        }
        let boards = explicit_board_bindings(&content);
        let matched_by = if kinds.len() == 2 {
            "board+rule"
        } else if kinds.contains("board") {
            "board"
        } else {
            "rule"
        };
        matched_sections.push(slice_section_value(doc, *index, &boards, matched_by));
    }
    let matched_rules = matched_rule_objects(doc, &matched_rules);
    let (global_sections, global_truncated) = if input.include_global.unwrap_or(true) {
        global_section_slice(doc)
    } else {
        (Vec::new(), false)
    };
    let matched_chars: usize = matched_sections
        .iter()
        .filter_map(|section| section["char_count"].as_u64())
        .map(|value| value as usize)
        .sum();
    let global_chars: usize = global_sections
        .iter()
        .filter_map(|section| section["content"].as_str())
        .map(|content| content.chars().count())
        .sum();
    Ok(json!({
        "path": norm(path),
        "file_digest": file_digest,
        "mode": "slice",
        "requested_boards": targets,
        "available_boards": all_boards,
        "unmatched_boards": unmatched_boards,
        "matched_sections": matched_sections,
        "matched_rules": matched_rules,
        "rule_count": matched_rules.len(),
        "total_rule_count": doc.rules.len(),
        "global_sections": global_sections,
        "global_truncated": global_truncated,
        "matched_chars": matched_chars,
        "global_chars": global_chars,
        "slice_chars": matched_chars + global_chars,
        "total_chars": text.chars().count(),
    }))
}

pub(super) fn find_feature_doc_path(
    root: &Path,
    path: &str,
    input: &DocReadInput,
    current_is_feature: bool,
) -> Option<String> {
    if let Some(explicit) = input.feature_doc.as_deref() {
        let normalized = norm(explicit);
        if !normalized.is_empty() && checked_path(root, &normalized).is_ok() {
            return Some(normalized);
        }
        return None;
    }
    if current_is_feature {
        return Some(norm(path));
    }
    let normalized_path = norm(path);
    let path_value = Path::new(&normalized_path);
    let directory = path_value
        .parent()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    let candidate = if directory.is_empty() {
        "feature-list.md".to_owned()
    } else {
        format!("{directory}/feature-list.md")
    };
    if let Ok(full) = checked_path(root, &candidate)
        && full.is_file()
    {
        return Some(candidate);
    }
    for candidate_dir in [
        directory.clone(),
        Workspace::inspect(root)
            .map(|workspace| workspace.data_path("artifacts"))
            .unwrap_or_default(),
    ] {
        if candidate_dir.is_empty() {
            continue;
        }
        let Ok(entries) = fs::read_dir(root.join(&candidate_dir)) else {
            continue;
        };
        let mut names = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().to_string();
                name.to_ascii_lowercase().ends_with(".md").then_some(name)
            })
            .collect::<Vec<_>>();
        names.sort();
        for name in names {
            let relative = format!("{candidate_dir}/{name}");
            if let Ok(full) = checked_path(root, &relative)
                && let Ok(text) = fs::read_to_string(full)
                && document_doc_type(&text).as_deref() == Some("feature-list")
            {
                return Some(relative);
            }
        }
    }
    None
}

pub(super) fn doc_read_slice_feature(
    root: &Path,
    path: &str,
    file_digest: &str,
    text: &str,
    doc: &ParsedDoc,
    input: &DocReadInput,
) -> StudioResult<Value> {
    let current_table = parse_feature_tables(doc);
    let current_is_feature = document_doc_type(text).as_deref() == Some("feature-list")
        || !current_table.features.is_empty();
    let feature_path = find_feature_doc_path(root, path, input, current_is_feature);
    let (feature_doc_text, feature_doc_digest) = match feature_path.as_deref() {
        Some(feature_path) if norm(feature_path) != norm(path) => {
            match read_doc_text(root, feature_path) {
                Ok((body, digest)) => (body, digest),
                Err(_) => (String::new(), String::new()),
            }
        }
        Some(_) => (text.to_owned(), file_digest.to_owned()),
        None => (String::new(), String::new()),
    };
    let feature_doc = parse_doc(&feature_doc_text);
    let parsed = parse_feature_tables(&feature_doc);
    let all_features = parsed.features.clone();
    let matched_features = all_features
        .iter()
        .filter(|feature| feature_matches_filter(feature, input))
        .cloned()
        .collect::<Vec<_>>();
    let mut boards: Vec<String> = Vec::new();
    let mut anchors: Vec<String> = Vec::new();
    let mut rule_tokens: Vec<String> = Vec::new();
    for feature in &matched_features {
        if let Some(items) = feature["links"]["boards"].as_array() {
            for item in items {
                if let Some(value) = item.as_str()
                    && !boards.iter().any(|old| old == value)
                {
                    boards.push(value.to_owned());
                }
            }
        }
        if let Some(items) = feature["links"]["prd_anchors"].as_array() {
            for item in items {
                if let Some(value) = item.as_str()
                    && !anchors.iter().any(|old| old == value)
                {
                    anchors.push(value.to_owned());
                }
            }
        }
        if let Some(items) = feature["links"]["rules"].as_array() {
            for item in items {
                if let Some(value) = item.as_str()
                    && !rule_tokens
                        .iter()
                        .any(|old| old.eq_ignore_ascii_case(value))
                {
                    rule_tokens.push(value.to_owned());
                }
            }
        }
    }
    let bound = board_bound_sections(doc);
    let mut selected: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    for board in &boards {
        for (index, bindings) in &bound {
            if bindings.iter().any(|candidate| candidate == board) {
                selected.entry(*index).or_default().insert("board".into());
            }
        }
    }
    for anchor in &anchors {
        let anchor = anchor.trim_start_matches('#');
        if let Some(index) = section_by_anchor(doc, anchor) {
            selected.entry(index).or_default().insert("anchor".into());
        }
    }
    let mut explicit_rule_ids: BTreeSet<String> = BTreeSet::new();
    for token in &rule_tokens {
        for rule in &doc.rules {
            if rule["id"]
                .as_str()
                .is_some_and(|id| rule_token_matches(id, token))
            {
                explicit_rule_ids.insert(rule["id"].as_str().unwrap_or("").to_ascii_lowercase());
            }
        }
    }
    for (index, _kinds) in selected.clone() {
        let content = section_text(doc, index);
        for rule in &doc.rules {
            if containing_rule_id(rule, &content) {
                let id = rule["id"].as_str().unwrap_or("").to_ascii_lowercase();
                selected.entry(index).or_default().insert("rule".into());
                let _ = id;
            }
        }
    }
    let mut matched_rule_ids = explicit_rule_ids.clone();
    let mut index_warnings: Vec<Value> = Vec::new();
    let mut warning_rule_ids: BTreeSet<String> = BTreeSet::new();
    for (index, kinds) in &selected {
        let content = section_text(doc, *index);
        for rule in &doc.rules {
            if containing_rule_id(rule, &content) {
                let id = rule["id"].as_str().unwrap_or("").to_ascii_lowercase();
                matched_rule_ids.insert(id.clone());
                if kinds.contains("board")
                    && !explicit_rule_ids.contains(&id)
                    && warning_rule_ids.insert(id.clone())
                {
                    let board = explicit_board_bindings(&content)
                        .first()
                        .cloned()
                        .unwrap_or_default();
                    let feature_id = matched_features
                        .iter()
                        .find(|feature| {
                            feature["links"]["boards"].as_array().is_some_and(|items| {
                                items
                                    .iter()
                                    .any(|item| item.as_str() == Some(board.as_str()))
                            })
                        })
                        .and_then(|feature| feature["id"].as_str())
                        .unwrap_or("")
                        .to_owned();
                    index_warnings.push(json!({
                        "code": "MISSING_RULE_LINK",
                        "feature_id": feature_id,
                        "rule_id": rule["id"].as_str().unwrap_or(""),
                        "board": board,
                        "message": format!("功能清单漏记规则 {}，已按画板绑定自动补入", rule["id"].as_str().unwrap_or("")),
                    }));
                }
            }
        }
    }
    let matched_rules = matched_rule_objects(doc, &matched_rule_ids);
    let mut matched_sections = Vec::new();
    for (index, kinds) in &selected {
        let content = section_text(doc, *index);
        let boards_here = explicit_board_bindings(&content);
        let matched_by = if kinds.len() > 1 {
            kinds.iter().cloned().collect::<Vec<_>>().join("+")
        } else {
            kinds.iter().next().cloned().unwrap_or_default()
        };
        matched_sections.push(slice_section_value(doc, *index, &boards_here, &matched_by));
    }
    let (global_sections, global_truncated) = if input.include_global.unwrap_or(true) {
        global_section_slice(doc)
    } else {
        (Vec::new(), false)
    };
    let mut dependency_context = Vec::new();
    let mut seen_dependencies = BTreeSet::new();
    for feature in &matched_features {
        for direction in ["prev", "next"] {
            if let Some(items) = feature["links"][direction].as_array() {
                for item in items {
                    let dependency_id = item["feature_id"].as_str().unwrap_or("");
                    let dependency_platform = item["platform"].as_str().unwrap_or("");
                    let key = format!("{direction}|{dependency_platform}|{dependency_id}")
                        .to_ascii_lowercase();
                    if !seen_dependencies.insert(key) {
                        continue;
                    }
                    let target = all_features.iter().find(|candidate| {
                        candidate["id"]
                            .as_str()
                            .is_some_and(|id| id.eq_ignore_ascii_case(dependency_id))
                            && (dependency_platform.is_empty()
                                || candidate["platform"].as_str().is_some_and(|value| {
                                    value.eq_ignore_ascii_case(dependency_platform)
                                }))
                    });
                    if let Some(target) = target {
                        let rule_values = target["links"]["rules"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default();
                        let rule_summaries = rule_values
                            .iter()
                            .filter_map(|token| token.as_str())
                            .filter_map(|token| {
                                doc.rules.iter().find(|rule| {
                                    rule["id"].as_str().is_some_and(|id| rule_token_matches(id, token))
                                })
                            })
                            .map(|rule| json!({
                                "id": rule["id"],
                                "decision": rule["decision"].as_str().unwrap_or("").chars().take(120).collect::<String>(),
                            }))
                            .collect::<Vec<_>>();
                        dependency_context.push(json!({
                            "direction": direction,
                            "from_feature_id": feature["id"],
                            "feature_id": target["id"],
                            "platform": target["platform"],
                            "module": target["module"],
                            "name": target["name"],
                            "description": target["description"],
                            "priority": target["priority"],
                            "status": target["status"],
                            "boards": target["links"]["boards"],
                            "rules": target["links"]["rules"],
                            "rule_summaries": rule_summaries,
                        }));
                    } else {
                        dependency_context.push(json!({
                            "direction": direction,
                            "from_feature_id": feature["id"],
                            "feature_id": dependency_id,
                            "platform": dependency_platform,
                            "missing": true,
                        }));
                    }
                }
            }
        }
    }
    let story = input.story_id.as_deref().and_then(|story_id| {
        parsed
            .stories
            .iter()
            .find(|story| {
                story["id"]
                    .as_str()
                    .is_some_and(|value| value.eq_ignore_ascii_case(story_id.trim()))
            })
            .cloned()
    });
    let matched_chars: usize = matched_sections
        .iter()
        .filter_map(|section| section["char_count"].as_u64())
        .map(|value| value as usize)
        .sum();
    let global_chars: usize = global_sections
        .iter()
        .filter_map(|section| section["content"].as_str())
        .map(|content| content.chars().count())
        .sum();
    Ok(json!({
        "path": norm(path),
        "file_digest": file_digest,
        "mode": "slice",
        "feature_doc": feature_path,
        "feature_doc_digest": feature_doc_digest,
        "requested_story_id": input.story_id,
        "requested_feature_id": input.feature_id,
        "requested_platform": input.platform,
        "story": story,
        "matched_features": matched_features,
        "matched_sections": matched_sections,
        "matched_rules": matched_rules,
        "rule_count": matched_rules.len(),
        "total_rule_count": doc.rules.len(),
        "global_sections": global_sections,
        "global_truncated": global_truncated,
        "matched_chars": matched_chars,
        "global_chars": global_chars,
        "slice_chars": matched_chars + global_chars,
        "total_chars": text.chars().count(),
        "available_boards": available_boards(doc),
        "dependency_context": dependency_context,
        "index_warnings": index_warnings,
    }))
}

pub(super) fn containing_rule_id(rule: &Value, content: &str) -> bool {
    rule["id"]
        .as_str()
        .is_some_and(|id| contains_rule_token(content, id))
}

pub fn doc_read(root: &Path, input: &DocReadInput) -> StudioResult<Value> {
    let root = root.canonicalize()?;
    let (text, file_digest) = read_doc_text(&root, &input.path)?;
    let doc = parse_doc(&text);
    let dir = sidecar_dir(&root, &input.path)?;
    let comments = read_comments(&dir);
    let mode = input.mode.as_deref().unwrap_or("outline");
    match mode {
        "outline" => {
            let sections: Vec<Value> = (0..doc.sections.len())
                .map(|index| section_json(&doc, index, &comments, false))
                .collect();
            Ok(json!({
                "path": norm(&input.path),
                "file_digest": file_digest,
                "char_count": text.chars().count(),
                "frontmatter": doc.frontmatter,
                "doc_id": doc.frontmatter.get("doc_id").cloned().unwrap_or(Value::Null),
                "doc_type": doc.frontmatter.get("doc_type").cloned().unwrap_or(Value::Null),
                "sections": sections,
                "rule_count": doc.rules.len(),
                "diagnostics": doc.diagnostics,
            }))
        }
        "section" => {
            let mut anchors: Vec<String> = input.anchors.clone().unwrap_or_default();
            if let Some(anchor) = input.anchor.as_deref() {
                anchors.push(anchor.to_owned());
            }
            let range = input.line_range.as_ref();
            if anchors.is_empty() && range.is_none() {
                return Err(invalid(
                    "section 模式需要 anchors 或 line_range",
                    "传入 anchors 数组",
                ));
            }
            if anchors.len() > 16 {
                return Err(invalid("anchors 最多 16 个", "减少 anchors"));
            }
            let mut out_sections = Vec::new();
            let mut tables_all = Vec::new();
            for anchor in &anchors {
                let index = section_by_anchor(&doc, anchor).ok_or_else(|| {
                    StudioError::new("ANCHOR_NOT_FOUND", anchor, "先用 doc_read outline 查看锚点")
                })?;
                let value = section_json(&doc, index, &comments, true);
                tables_all.extend(value["tables"].as_array().cloned().unwrap_or_default());
                out_sections.push(value);
            }
            if let Some(range) = range {
                if range.len() != 2 || range[0] == 0 || range[1] < range[0] {
                    return Err(invalid(
                        "line_range 需要 [start, end] 两个 1-based 行号",
                        "传入合法区间",
                    ));
                }
                let start = (range[0] as usize).saturating_sub(1).min(doc.lines.len());
                let end = (range[1] as usize).min(doc.lines.len());
                let content = doc.lines[start.min(end)..end].join("\n");
                out_sections.push(json!({
                    "anchor": null, "line_start": start + 1, "line_end": end,
                    "content": content, "char_count": content.chars().count(),
                }));
            }
            Ok(json!({
                "path": norm(&input.path), "file_digest": file_digest,
                "sections": out_sections, "tables": tables_all,
            }))
        }
        "slice" => {
            if input.story_id.is_some()
                || input.feature_id.is_some()
                || input.platform.is_some()
                || input.feature_doc.is_some()
            {
                doc_read_slice_feature(&root, &input.path, &file_digest, &text, &doc, input)
            } else {
                doc_read_slice(&input.path, &file_digest, &text, &doc, input)
            }
        }
        "features" => Ok(doc_read_features(&input.path, &file_digest, &doc, input)),
        "flows" => Ok(doc_read_flows(&input.path, &file_digest, &text, &doc)),
        "contract" => {
            let filter_boards = requested_boards(input)?;
            let has_filter = !filter_boards.is_empty()
                || input
                    .rule_ids
                    .as_ref()
                    .is_some_and(|values| !values.is_empty());
            if !has_filter {
                return Ok(json!({
                    "path": norm(&input.path), "file_digest": file_digest,
                    "rules": doc.rules, "rule_count": doc.rules.len(), "diagnostics": doc.diagnostics,
                }));
            }
            if input
                .rule_ids
                .as_ref()
                .is_some_and(|values| values.len() > 32)
            {
                return Err(invalid("rule_ids 最多 32 个", "按规则拆分查询"));
            }
            let mut keep: BTreeSet<String> = BTreeSet::new();
            for token in input.rule_ids.as_deref().unwrap_or(&[]) {
                for rule in &doc.rules {
                    if rule["id"]
                        .as_str()
                        .is_some_and(|id| rule_token_matches(id, token))
                    {
                        keep.insert(rule["id"].as_str().unwrap_or("").to_ascii_lowercase());
                    }
                }
            }
            for board in &filter_boards {
                for (index, bindings) in board_bound_sections(&doc) {
                    if bindings.iter().any(|candidate| candidate == board) {
                        let content = section_text(&doc, index);
                        for rule in &doc.rules {
                            if rule["id"]
                                .as_str()
                                .is_some_and(|id| contains_rule_token(&content, id))
                            {
                                keep.insert(rule["id"].as_str().unwrap_or("").to_ascii_lowercase());
                            }
                        }
                    }
                }
            }
            let rules = doc
                .rules
                .iter()
                .filter(|rule| {
                    rule["id"]
                        .as_str()
                        .is_some_and(|id| keep.contains(&id.to_ascii_lowercase()))
                })
                .cloned()
                .collect::<Vec<_>>();
            Ok(json!({
                "path": norm(&input.path), "file_digest": file_digest,
                "rules": rules, "rule_count": rules.len(), "total_rule_count": doc.rules.len(),
                "available_boards": available_boards(&doc), "diagnostics": doc.diagnostics,
            }))
        }
        "comments" => {
            let items = comments["comments"].as_array().cloned().unwrap_or_default();
            let mut groups: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            for comment in &items {
                let anchor = comment["anchor"].as_str().unwrap_or("").to_owned();
                groups.entry(anchor).or_default().push(comment.clone());
            }
            Ok(json!({
                "path": norm(&input.path), "file_digest": file_digest,
                "comments": items,
                "groups": groups.into_iter().map(|(anchor, items)| json!({"anchor": anchor, "comments": items})).collect::<Vec<_>>(),
            }))
        }
        "history" => {
            let history = read_history(&dir)?;
            let entries = history["entries"].as_array().cloned().unwrap_or_default();
            let checkpoints = history["checkpoints"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let summary: Vec<Value> = entries
                .iter()
                .map(|entry| json!({
                    "id": entry["id"], "at": entry["at"], "owner": entry["owner"],
                    "actor_id": entry["actor_id"], "group_id": entry["group_id"],
                    "undone": entry["undone"], "summary": entry["summary"],
                    "anchors": entry.get("anchors").cloned().unwrap_or(json!([])),
                    "before_digest": entry["before_digest"], "after_digest": entry["after_digest"],
                }))
                .collect();
            Ok(json!({
                "path": norm(&input.path), "file_digest": file_digest,
                "history": summary, "entries": summary, "checkpoints": checkpoints,
                "undoable_human": entries.iter().filter(|entry| {
                    entry["owner"] == "human" && entry["undone"] != true
                }).count(),
            }))
        }
        other => Err(invalid(
            format!("未知 doc_read mode {other}"),
            "使用 outline、section、slice、features、flows、contract、comments 或 history",
        )),
    }
}
