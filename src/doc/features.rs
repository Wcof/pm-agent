use super::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

// ─────────────────── 单源用户故事 × 多端功能清单 / Mermaid 流程图 ───────────────────

pub(super) fn header_key(value: &str) -> String {
    value
        .chars()
        .filter(|character| {
            !character.is_whitespace() && !matches!(character, '（' | '）' | '(' | ')' | '：' | ':')
        })
        .collect::<String>()
        .to_lowercase()
}

pub(super) fn column_index(headers: &[String], aliases: &[&str]) -> Option<usize> {
    let keys = headers
        .iter()
        .map(|header| header_key(header))
        .collect::<Vec<_>>();
    for alias in aliases {
        if let Some(index) = keys.iter().position(|key| key == alias) {
            return Some(index);
        }
    }
    for alias in aliases {
        if let Some(index) = keys.iter().position(|key| key.contains(alias)) {
            return Some(index);
        }
    }
    None
}

pub(super) fn normalize_platform(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "web" | "desktop" => "Web".to_owned(),
        "h5" => "H5".to_owned(),
        "小程序" => "小程序".to_owned(),
        "app" => "App".to_owned(),
        "客户端" => "客户端".to_owned(),
        "shared" | "通用" => "通用".to_owned(),
        _ => value.trim().to_owned(),
    }
}

pub(super) fn split_link_values(value: &str) -> Vec<String> {
    value
        .split([',', '，', '、'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(super) fn dependency_ref(value: &str) -> Value {
    let value = value.trim();
    if let Some((platform, feature_id)) = value.split_once(':') {
        json!({
            "platform": normalize_platform(platform),
            "feature_id": feature_id.trim(),
        })
    } else {
        json!({"platform": "", "feature_id": value})
    }
}

pub(super) fn parse_feature_links(raw: &str) -> Value {
    let mut nodes = BTreeSet::new();
    let mut stories: Vec<String> = Vec::new();
    let mut boards: Vec<String> = Vec::new();
    let mut rules: Vec<String> = Vec::new();
    let mut prd_anchors: Vec<String> = Vec::new();
    let mut prev: Vec<Value> = Vec::new();
    let mut next: Vec<Value> = Vec::new();
    for chunk in raw.split([';', '；']) {
        for token in chunk.split_whitespace() {
            let Some((key, value)) = token.split_once(':') else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            match key.as_str() {
                "node" | "nodes" => nodes.extend(split_link_values(value)),
                "story" | "stories" => {
                    for item in split_link_values(value) {
                        if !stories.iter().any(|old| old.eq_ignore_ascii_case(&item)) {
                            stories.push(item);
                        }
                    }
                }
                "board" | "boards" => {
                    for item in split_link_values(value) {
                        let board = normalize_board_token(&item);
                        if !board.is_empty() && !boards.contains(&board) {
                            boards.push(board);
                        }
                    }
                }
                "rule" | "rules" => {
                    for item in split_link_values(value) {
                        if !rules.iter().any(|old| old.eq_ignore_ascii_case(&item)) {
                            rules.push(item);
                        }
                    }
                }
                "prd" | "anchor" | "anchors" => {
                    for item in split_link_values(value) {
                        let anchor = item.trim_start_matches('#').to_owned();
                        if !anchor.is_empty() && !prd_anchors.contains(&anchor) {
                            prd_anchors.push(anchor);
                        }
                    }
                }
                "prev" => {
                    for item in split_link_values(value) {
                        prev.push(dependency_ref(&item));
                    }
                }
                "next" => {
                    for item in split_link_values(value) {
                        next.push(dependency_ref(&item));
                    }
                }
                _ => {}
            }
        }
    }
    json!({
        "nodes": nodes,
        "stories": stories,
        "boards": boards,
        "rules": rules,
        "prd_anchors": prd_anchors,
        "prev": prev,
        "next": next,
    })
}

#[derive(Debug, Default)]
pub(super) struct FeatureTableDoc {
    pub(super) stories: Vec<Value>,
    pub(super) features: Vec<Value>,
    pub(super) story_columns: Value,
    pub(super) feature_columns: Value,
}

pub(super) fn table_cell(row: &[String], index: Option<usize>) -> String {
    index
        .and_then(|index| row.get(index))
        .map(|value| value.trim().to_owned())
        .unwrap_or_default()
}

pub(super) fn parse_feature_tables(doc: &ParsedDoc) -> FeatureTableDoc {
    let mut out = FeatureTableDoc::default();
    let mut story_columns_done = false;
    let mut feature_columns_done = false;
    let mut seen_block_starts: BTreeSet<usize> = BTreeSet::new();
    'sections: for section_index in 0..doc.sections.len() {
        let blocks = find_tables(doc, section_index);
        for (position, block) in blocks.into_iter().enumerate() {
            if !seen_block_starts.insert(block.start) {
                continue;
            }
            let joined = block
                .header
                .iter()
                .map(|header| header_key(header))
                .collect::<Vec<_>>()
                .join("|");
            let is_story = joined.contains("用户故事")
                || joined.contains("验收标准")
                || joined.contains("userstory");
            let is_feature = !is_story
                && (joined.contains("端")
                    || joined.contains("平台")
                    || joined.contains("platform"))
                && (joined.contains("功能") || joined.contains("feature"));
            if (story_columns_done || !is_story) && (feature_columns_done || !is_feature) {
                continue;
            }
            // 只对选中的两类表定位编辑坐标。父章节包含子表，编辑时按所属章节编号。
            let owner = doc.section_at(block.start).unwrap_or(section_index);
            let table_index = if owner == section_index {
                position
            } else {
                find_tables(doc, owner)
                    .iter()
                    .position(|candidate| candidate.start == block.start)
                    .unwrap_or(0)
            };
            let anchor = &doc.sections[owner].anchor;
            if is_story {
                let ids = column_index(&block.header, &["故事id", "storyid", "故事编号", "story"]);
                let role = column_index(&block.header, &["角色", "role", "用户角色"]);
                let story = column_index(
                    &block.header,
                    &["用户故事", "userstory", "故事描述", "storytext"],
                );
                let acceptance = column_index(
                    &block.header,
                    &["验收标准ac", "验收标准", "acceptancecriteria", "ac"],
                );
                let priority = column_index(&block.header, &["优先级", "priority"]);
                let status = column_index(&block.header, &["状态", "status"]);
                out.story_columns = json!({
                    "id": ids, "role": role, "story": story,
                    "acceptance_criteria": acceptance, "priority": priority, "status": status,
                });
                story_columns_done = true;
                for (row_index, row) in block.rows.iter().enumerate() {
                    let id = table_cell(row, ids);
                    if id.is_empty() {
                        continue;
                    }
                    out.stories.push(json!({
                        "id": id,
                        "role": table_cell(row, role),
                        "story": table_cell(row, story),
                        "acceptance_criteria": table_cell(row, acceptance),
                        "priority": table_cell(row, priority),
                        "status": table_cell(row, status),
                        "feature_ids": [],
                        "row_index": row_index,
                        "table_index": table_index,
                        "anchor": anchor,
                    }));
                }
            } else {
                let ids = column_index(&block.header, &["id", "功能id", "featureid", "编号"]);
                let platform = column_index(&block.header, &["端", "终端", "平台", "platform"]);
                let module = column_index(&block.header, &["模块", "module"]);
                let name = column_index(
                    &block.header,
                    &["功能/子功能", "功能子功能", "功能", "feature", "子功能"],
                );
                let description = column_index(
                    &block.header,
                    &["一句话说明", "一句话描述", "说明", "描述", "description"],
                );
                let priority = column_index(&block.header, &["优先级", "priority"]);
                let links = column_index(
                    &block.header,
                    &["关联", "关联性", "关联关系", "links", "link"],
                );
                let status = column_index(&block.header, &["状态", "status"]);
                out.feature_columns = json!({
                    "id": ids, "platform": platform, "module": module, "name": name,
                    "description": description, "priority": priority, "links": links,
                    "status": status,
                });
                feature_columns_done = true;
                for (row_index, row) in block.rows.iter().enumerate() {
                    let id = table_cell(row, ids);
                    if id.is_empty() {
                        continue;
                    }
                    let module_value = table_cell(row, module);
                    let module_path = module_value
                        .split(['/', '／', '>'])
                        .map(str::trim)
                        .filter(|item| !item.is_empty())
                        .map(|item| Value::String(item.to_owned()))
                        .collect::<Vec<_>>();
                    let parent_id = id
                        .rsplit_once('.')
                        .map(|(parent, _)| parent.to_owned())
                        .unwrap_or_default();
                    out.features.push(json!({
                        "id": id,
                        "platform": normalize_platform(&table_cell(row, platform)),
                        "module": module_value,
                        "module_path": module_path,
                        "name": table_cell(row, name),
                        "description": table_cell(row, description),
                        "priority": table_cell(row, priority),
                        "status": table_cell(row, status),
                        "links": parse_feature_links(&table_cell(row, links)),
                        "is_subfeature": !parent_id.is_empty(),
                        "parent_id": if parent_id.is_empty() { Value::Null } else { json!(parent_id) },
                        "row_index": row_index,
                        "table_index": table_index,
                        "anchor": anchor,
                    }));
                }
            }
            if feature_columns_done && story_columns_done {
                break 'sections;
            }
        }
    }
    if out.story_columns.is_null() {
        out.story_columns = json!({});
    }
    if out.feature_columns.is_null() {
        out.feature_columns = json!({});
    }
    let mut by_story: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for feature in &out.features {
        if let Some(stories) = feature["links"]["stories"].as_array() {
            for story in stories {
                if let Some(story_id) = story.as_str() {
                    by_story
                        .entry(story_id.to_ascii_uppercase())
                        .or_default()
                        .push(feature["id"].as_str().unwrap_or("").to_owned());
                }
            }
        }
    }
    for story in &mut out.stories {
        let key = story["id"].as_str().unwrap_or("").to_ascii_uppercase();
        story["feature_ids"] = json!(by_story.get(&key).cloned().unwrap_or_default());
    }
    out
}

pub(super) fn feature_platform_totals(features: &[Value]) -> Value {
    let mut totals: BTreeMap<String, u64> = BTreeMap::new();
    for feature in features {
        let platform = feature["platform"].as_str().unwrap_or("未分类").to_owned();
        *totals.entry(platform).or_insert(0) += 1;
    }
    Value::Object(
        totals
            .into_iter()
            .map(|(key, value)| (key, Value::from(value)))
            .collect(),
    )
}

pub(super) fn feature_matches_filter(feature: &Value, input: &DocReadInput) -> bool {
    if let Some(feature_id) = input.feature_id.as_deref()
        && !feature["id"]
            .as_str()
            .is_some_and(|value| value.eq_ignore_ascii_case(feature_id.trim()))
    {
        return false;
    }
    if let Some(story_id) = input.story_id.as_deref()
        && !feature["links"]["stories"].as_array().is_some_and(|items| {
            items.iter().any(|item| {
                item.as_str()
                    .is_some_and(|value| value.eq_ignore_ascii_case(story_id.trim()))
            })
        })
    {
        return false;
    }
    if let Some(platform) = input.platform.as_deref() {
        let wanted = normalize_platform(platform);
        let actual = feature["platform"].as_str().unwrap_or("");
        let shared = actual == "通用";
        if !(actual == wanted
            || (shared && input.include_shared.unwrap_or(true) && wanted != "通用"))
        {
            return false;
        }
    }
    if let Some(module) = input.module.as_deref() {
        let wanted = module.trim().to_lowercase();
        if !wanted.is_empty() {
            let haystack = feature["module"].as_str().unwrap_or("").to_lowercase();
            if !haystack.contains(&wanted) {
                return false;
            }
        }
    }
    if let Some(priority) = input.priority.as_deref()
        && !feature["priority"]
            .as_str()
            .is_some_and(|value| value.eq_ignore_ascii_case(priority.trim()))
    {
        return false;
    }
    true
}

pub(super) fn doc_read_features(
    path: &str,
    file_digest: &str,
    doc: &ParsedDoc,
    input: &DocReadInput,
) -> Value {
    let parsed = parse_feature_tables(doc);
    let all_features = parsed.features;
    let all_stories = parsed.stories;
    let total_stories = all_stories.len();
    let total_features = all_features.len();
    let feature_table_index = all_features
        .first()
        .and_then(|feature| feature["table_index"].as_u64())
        .unwrap_or(0);
    let story_table_index = all_stories
        .first()
        .and_then(|story| story["table_index"].as_u64())
        .unwrap_or(0);
    let feature_anchor = all_features
        .first()
        .and_then(|feature| feature["anchor"].as_str())
        .unwrap_or("")
        .to_owned();
    let story_anchor = all_stories
        .first()
        .and_then(|story| story["anchor"].as_str())
        .unwrap_or("")
        .to_owned();
    let features = all_features
        .iter()
        .filter(|feature| feature_matches_filter(feature, input))
        .cloned()
        .collect::<Vec<_>>();
    let matched_ids = features
        .iter()
        .filter_map(|feature| feature["id"].as_str().map(|id| id.to_ascii_uppercase()))
        .collect::<BTreeSet<_>>();
    let stories = all_stories
        .into_iter()
        .filter(|story| {
            if let Some(story_id) = input.story_id.as_deref() {
                return story["id"]
                    .as_str()
                    .is_some_and(|value| value.eq_ignore_ascii_case(story_id.trim()));
            }
            if input.platform.is_some() || input.module.is_some() || input.priority.is_some() {
                return story["feature_ids"].as_array().is_some_and(|ids| {
                    ids.iter().any(|id| {
                        id.as_str()
                            .is_some_and(|value| matched_ids.contains(&value.to_ascii_uppercase()))
                    })
                });
            }
            true
        })
        .map(|mut story| {
            let matched = story["feature_ids"]
                .as_array()
                .map(|ids| {
                    ids.iter()
                        .filter(|id| {
                            id.as_str().is_some_and(|value| {
                                matched_ids.contains(&value.to_ascii_uppercase())
                            })
                        })
                        .cloned()
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            story["matched_feature_ids"] = json!(matched);
            story
        })
        .collect::<Vec<_>>();
    let mut modules = BTreeSet::new();
    let mut priorities = BTreeSet::new();
    for feature in &all_features {
        if let Some(module) = feature["module"].as_str()
            && !module.is_empty()
        {
            modules.insert(module.to_owned());
        }
        if let Some(priority) = feature["priority"].as_str()
            && !priority.is_empty()
        {
            priorities.insert(priority.to_owned());
        }
    }
    json!({
        "path": norm(path),
        "file_digest": file_digest,
        "mode": "features",
        "total_stories": total_stories,
        "total_features": total_features,
        "matched_features": features.len(),
        "by_platform": feature_platform_totals(&all_features),
        "modules": modules.into_iter().collect::<Vec<_>>(),
        "priorities": priorities.into_iter().collect::<Vec<_>>(),
        "stories": stories,
        "features": features,
        "columns": parsed.feature_columns,
        "story_columns": parsed.story_columns,
        "feature_table_index": feature_table_index,
        "story_table_index": story_table_index,
        "feature_anchor": feature_anchor,
        "story_anchor": story_anchor,
    })
}

/// `project_open` 的只读紧凑摘要：只返回计数与端分布，不含正文。
pub fn feature_list_summary(text: &str) -> Option<Value> {
    let doc = parse_doc(text);
    let parsed = parse_feature_tables(&doc);
    if parsed.stories.is_empty() && parsed.features.is_empty() {
        return None;
    }
    Some(json!({
        "total_stories": parsed.stories.len(),
        "total_features": parsed.features.len(),
        "by_platform": feature_platform_totals(&parsed.features),
    }))
}

/// frontmatter 的 doc_type（如 prd / feature-list / business-flow）。
pub fn document_doc_type(text: &str) -> Option<String> {
    parse::parse_frontmatter(text)
        .0
        .get("doc_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}
