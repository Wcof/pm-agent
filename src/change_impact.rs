//! 只读的 A 面影响域分析：把页面、PRD、规则、联动页和验证用例连成一张局部地图。

mod links;
pub(crate) mod navigation;
use crate::{
    contracts::{StudioError, StudioResult},
    workspace::Workspace,
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    UiOnly,
    Interaction,
    LogicData,
    NewFeature,
}

/// 影响域查询的所有字段可选，但至少要给出目标页面、规则、变更类型或变更文件之一。
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeImpactInput {
    #[serde(default)]
    pub target_pages: Vec<String>,
    #[serde(default)]
    pub rule_ids: Vec<String>,
    #[serde(default)]
    pub doc_path: Option<String>,
    pub feature_id: Option<String>,
    pub flow_id: Option<String>,
    pub node_id: Option<String>,
    pub anchor: Option<String>,
    pub selector: Option<String>,
    #[serde(default)]
    pub change_kind: Option<ChangeKind>,
    /// 可选：按已变更文件路径计算知识记录与产物影响（兼容旧 impact 工具）。
    #[serde(default)]
    pub changed_files: Vec<String>,
}

#[derive(Clone)]
struct PageMeta {
    id: String,
    file: String,
    path: String,
}

#[derive(Clone, Default)]
struct CaseInfo {
    owner: String,
    id: String,
    check: String,
    selectors: BTreeSet<String>,
    controls: BTreeSet<String>,
    open_pages: BTreeSet<String>,
    covered_pages: BTreeSet<String>,
    covered_rules: BTreeSet<String>,
}

fn strings(value: &Value, key: &str) -> Vec<String> {
    value[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn manifest_values(workspace: &Workspace) -> StudioResult<Vec<(String, Value)>> {
    let directory = workspace.data_path("manifests");
    let prefix = format!("{directory}/");
    let mut values = Vec::new();
    for path in workspace.files(&directory)? {
        let Some(name) = path.strip_prefix(&prefix) else {
            continue;
        };
        if name.contains('/') || !name.ends_with(".json") {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(&workspace.read(&path)?) else {
            continue;
        };
        if value["id"].is_string() {
            values.push((path, value));
        }
    }
    values.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(values)
}

fn normalize_page_token(token: &str) -> String {
    let base = token
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(token.trim());
    base.strip_suffix(".html")
        .or_else(|| base.strip_suffix(".htm"))
        .unwrap_or(base)
        .to_ascii_lowercase()
}

fn normalize_rule_token(token: &str) -> String {
    token
        .trim()
        .strip_prefix("rule:")
        .unwrap_or(token.trim())
        .to_ascii_lowercase()
}

fn matching_rule(token: &str, all: &BTreeSet<String>) -> Vec<String> {
    let normalized = normalize_rule_token(token);
    let exact: Vec<String> = all
        .iter()
        .filter(|id| id.to_ascii_lowercase() == normalized)
        .cloned()
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    all.iter()
        .filter(|id| {
            id.to_ascii_lowercase()
                .split('-')
                .next()
                .is_some_and(|prefix| prefix == normalized)
        })
        .cloned()
        .collect()
}

fn attribute_references(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut references = BTreeSet::new();
    for name in ["href", "src", "data-pm-goto"] {
        let mut offset = 0;
        while let Some(found) = lower[offset..].find(name) {
            let position = offset + found;
            offset = position + name.len();
            if position > 0 {
                let before = bytes[position - 1];
                if before.is_ascii_alphanumeric() || before == b'-' || before == b'_' {
                    continue;
                }
            }
            let mut cursor = offset;
            while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
            if cursor >= bytes.len() || bytes[cursor] != b'=' {
                continue;
            }
            cursor += 1;
            while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
            if cursor >= bytes.len() || !matches!(bytes[cursor], b'"' | b'\'') {
                continue;
            }
            let quote = bytes[cursor] as char;
            cursor += 1;
            if let Some(end) = lower[cursor..].find(quote) {
                references.insert(lower[cursor..cursor + end].to_string());
            }
        }
    }
    references.into_iter().collect()
}

fn referenced_page(reference: &str, pages: &BTreeMap<String, PageMeta>) -> Option<String> {
    let path = reference
        .split(['#', '?'])
        .next()
        .unwrap_or(reference)
        .trim();
    if path.is_empty()
        || path.starts_with('#')
        || path.contains(':')
        || path.starts_with("javascript")
    {
        return None;
    }
    let base = path.rsplit('/').next().unwrap_or(path);
    let normalized = normalize_page_token(base);
    pages
        .values()
        .find(|page| {
            page.id.to_ascii_lowercase() == normalized
                || page.file.eq_ignore_ascii_case(base)
                || normalize_page_token(&page.file) == normalized
        })
        .map(|page| page.id.clone())
}

fn shared_asset(reference: &str) -> Option<String> {
    let path = reference
        .split(['#', '?'])
        .next()
        .unwrap_or(reference)
        .trim()
        .trim_start_matches("./");
    if path.ends_with(".css") || path.ends_with(".js") || path.ends_with(".mjs") {
        Some(path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase())
    } else {
        None
    }
}

fn fragile_selector(selector: &str) -> bool {
    let trimmed = selector.trim();
    !trimmed.is_empty() && trimmed.bytes().all(|byte| byte.is_ascii_alphabetic())
}

fn section_value(section: &Value, kind: &str, board: Option<&str>) -> Value {
    let mut result = json!({
        "anchor": section["anchor"],
        "title": section["title"],
        "line": section["line_start"],
        "kind": kind,
    });
    if let Some(board) = board {
        result["board"] = json!(board);
    }
    result
}

/// 确定性只读分析：不调用模型、不写文件、不执行项目内代码。
pub fn analyze(workspace: &Workspace, input: &ChangeImpactInput) -> StudioResult<Value> {
    let by_link = input.feature_id.is_some() || input.flow_id.is_some() || input.anchor.is_some();
    if input.node_id.is_some() && input.flow_id.is_none() {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "节点缺少流程 ID",
            "同时给出 flow_id 和 node_id",
        ));
    }
    if !by_link
        && input.target_pages.is_empty()
        && input.rule_ids.is_empty()
        && input.change_kind.is_none()
        && input.changed_files.is_empty()
    {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "至少提供 target_pages、rule_ids、change_kind 或 changed_files 之一",
            "调用 change_impact 时传入 target_pages，例如 [\"create\"]",
        ));
    }
    if !by_link
        && !input.changed_files.is_empty()
        && input.target_pages.is_empty()
        && input.rule_ids.is_empty()
        && input.change_kind.is_none()
    {
        let mut knowledge_impact = crate::delivery::impact(workspace, input.changed_files.clone())?;
        if let Some(obj) = knowledge_impact.as_object_mut() {
            obj.insert("changed_files".into(), json!(input.changed_files));
        }
        return Ok(knowledge_impact);
    }
    if input.target_pages.len() > 32 || input.rule_ids.len() > 32 {
        return Err(StudioError::new(
            "SIZE_LIMIT",
            "影响域查询超过 32 个页面或规则",
            "按单次变更拆分查询",
        ));
    }

    let manifests = manifest_values(workspace)?;
    let mut pages = BTreeMap::new();
    let mut cases = Vec::new();
    let mut rules = BTreeMap::<String, String>::new();
    let mut rule_pages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut prototypes = Vec::new();
    let mut document_paths = Vec::new();
    let mut stale_rules = BTreeSet::new();
    for (_, manifest) in &manifests {
        match manifest["kind"].as_str() {
            Some("prototype") => prototypes.push(manifest.clone()),
            Some("document") => {
                if let Some(path) = manifest["path"].as_str() {
                    document_paths.push(path.to_owned());
                }
            }
            _ => {}
        }
        if manifest["kind"].as_str() == Some("prototype") {
            if let Some(mapping) = manifest["prototype_pages"].as_object() {
                for (id, path) in mapping {
                    if let Some(path) = path.as_str() {
                        pages.insert(
                            id.clone(),
                            PageMeta {
                                id: id.clone(),
                                file: path.rsplit('/').next().unwrap_or(path).to_owned(),
                                path: path.to_owned(),
                            },
                        );
                    }
                }
            }
            if let Some(plan_pages) = manifest["prototype_plan"]["pages"].as_array() {
                for page in plan_pages {
                    if let Some(id) = page["id"].as_str() {
                        pages.entry(id.to_owned()).or_insert_with(|| PageMeta {
                            id: id.to_owned(),
                            file: format!("{id}.html"),
                            path: String::new(),
                        });
                    }
                }
            }
        }
        if matches!(manifest["kind"].as_str(), Some("prototype" | "document")) {
            for rule in manifest["business_rules"].as_array().into_iter().flatten() {
                if let Some(id) = rule["id"].as_str() {
                    let decision = rule["decision"].as_str().unwrap_or("");
                    if rules.get(id).is_some_and(|other| other != decision) {
                        stale_rules.insert(id.to_owned());
                    }
                    rules.insert(id.to_owned(), decision.to_owned());
                    rule_pages.entry(id.to_owned()).or_default();
                }
            }
            for case in manifest["verification_cases"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let Some(info) = CaseInfo::from_case(manifest, case) else {
                    continue;
                };
                for rule in &info.covered_rules {
                    let pages = rule_pages.entry(rule.clone()).or_default();
                    pages.extend(info.covered_pages.iter().cloned());
                    pages.extend(info.open_pages.iter().cloned());
                }
                cases.push(info);
            }
        }
    }

    let mut links = links::Relations::collect(workspace, &manifests, &mut pages, &mut rules)?;
    let all_rule_ids: BTreeSet<String> = rules.keys().cloned().collect();
    let mut target_pages = Vec::new();
    let mut unknown_pages = Vec::new();
    for token in &input.target_pages {
        let normalized = normalize_page_token(token);
        if let Some(page) = pages.get(&normalized).or_else(|| {
            pages.values().find(|page| {
                page.id.eq_ignore_ascii_case(&normalized)
                    || page.file.eq_ignore_ascii_case(&normalized)
                    || normalize_page_token(&page.file) == normalized
            })
        }) {
            if !target_pages.contains(&page.id) {
                target_pages.push(page.id.clone());
            }
        } else {
            unknown_pages.push(token.clone());
        }
    }
    if !unknown_pages.is_empty() {
        let known = pages.keys().cloned().collect::<Vec<_>>().join(", ");
        return Err(StudioError::new(
            "UNKNOWN_PAGE",
            format!(
                "未找到目标页面：{}；已知页面：{known}",
                unknown_pages.join(", ")
            ),
            "使用画布页面 ID（如 create）或文件名（create.html）",
        ));
    }

    let mut explicit_rules = BTreeSet::new();
    let mut unknown_rules = Vec::new();
    for token in &input.rule_ids {
        let found = matching_rule(token, &all_rule_ids);
        if found.is_empty() {
            unknown_rules.push(token.clone());
        } else {
            explicit_rules.extend(found);
        }
    }
    if !unknown_rules.is_empty() {
        return Err(StudioError::new(
            "UNKNOWN_RULE",
            format!("未找到规则：{}", unknown_rules.join(", ")),
            "使用 business_rules 的规则 ID，如 R02-create-entry",
        ));
    }

    if target_pages.is_empty() && !explicit_rules.is_empty() {
        for case in &cases {
            if case
                .covered_rules
                .iter()
                .any(|rule| explicit_rules.contains(rule))
            {
                for page in case
                    .covered_pages
                    .iter()
                    .chain(case.open_pages.iter())
                    .filter(|page| pages.contains_key(*page))
                {
                    if !target_pages.contains(page) {
                        target_pages.push(page.clone());
                    }
                }
            }
        }
        target_pages.sort();
    }
    let reach = links.trace(input, &target_pages, &explicit_rules);
    if by_link {
        for page in pages.keys() {
            if reach.contains(&format!("page:{page}")) && !target_pages.contains(page) {
                target_pages.push(page.clone());
            }
        }
        explicit_rules.extend(
            rules
                .keys()
                .filter(|id| reach.contains(&format!("rule:{id}")))
                .cloned(),
        );
    }
    let target_set: BTreeSet<String> = target_pages.iter().cloned().collect();
    let has_existing =
        !target_pages.is_empty() && target_pages.iter().all(|page| pages.contains_key(page));

    // PRD 页面章节可由 outline 的稳定锚点与标题定位；规则短号在页面章节正文中出现。
    let mut documents = Vec::new();
    if let Some(path) = &input.doc_path {
        documents.push(path.clone());
    } else if !document_paths.is_empty() {
        documents = document_paths.clone();
    }
    let mut prd_sections = Vec::new();
    let mut rule_titles = BTreeMap::new();
    let mut rule_sections = BTreeMap::new();
    let mut mentioned_rules = BTreeSet::new();
    for doc_path in &documents {
        let outline = crate::doc::doc_read(
            workspace.root(),
            &crate::doc::DocReadInput {
                path: doc_path.clone(),
                mode: Some("outline".into()),
                anchors: None,
                anchor: None,
                line_range: None,
                board: None,
                boards: None,
                rule_ids: None,
                include_global: None,
                ..Default::default()
            },
        )?;
        let sections = outline["sections"].as_array().cloned().unwrap_or_default();
        for section in &sections {
            let title = section["title"].as_str().unwrap_or("");
            if let Some(rule_id) = section["anchor"].as_str()
                && rules.contains_key(rule_id)
            {
                rule_titles.insert(rule_id.to_owned(), title.to_owned());
                rule_sections.insert(rule_id.to_owned(), section_value(section, "rule", None));
            }
        }
        let text = workspace.read(doc_path)?;
        let lines = text.lines().collect::<Vec<_>>();
        for page_id in &target_pages {
            let Some(meta) = pages.get(page_id) else {
                continue;
            };
            let title_needle = meta.file.to_ascii_lowercase();
            if let Some(section) = sections.iter().find(|section| {
                section["title"]
                    .as_str()
                    .is_some_and(|title| title.to_ascii_lowercase().contains(&title_needle))
            }) {
                let value = section_value(section, "page", Some(&meta.file));
                if !prd_sections.iter().any(|item| item == &value) {
                    prd_sections.push(value);
                }
                let start = section["line_start"]
                    .as_u64()
                    .unwrap_or(1)
                    .saturating_sub(1) as usize;
                let end = section["line_end"].as_u64().unwrap_or(0) as usize;
                let body = lines
                    .get(start..end.min(lines.len()))
                    .unwrap_or(&[])
                    .join("\n");
                for rule_id in rules.keys() {
                    if let Some(short) = rule_id.split('-').next()
                        && body.contains(&format!("`{short}`"))
                    {
                        mentioned_rules.insert(rule_id.clone());
                    }
                }
            }
        }
    }

    let mut related_rules = explicit_rules.clone();
    for case in &cases {
        let touches = case
            .covered_pages
            .iter()
            .any(|page| target_set.contains(page))
            || case.open_pages.iter().any(|page| target_set.contains(page));
        if touches {
            related_rules.extend(case.covered_rules.iter().cloned());
        }
    }
    related_rules.extend(mentioned_rules);
    related_rules.extend(
        rules
            .keys()
            .filter(|id| reach.contains(&format!("rule:{id}")))
            .cloned(),
    );
    for rule in &related_rules {
        if let Some(section) = rule_sections.get(rule)
            && !prd_sections
                .iter()
                .any(|item| item["anchor"] == rule.as_str())
        {
            prd_sections.push(section.clone());
        }
    }
    prd_sections.sort_by(|left, right| left["line"].as_u64().cmp(&right["line"].as_u64()));

    let mut edges = BTreeSet::new();
    let mut asset_pages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut control_gaps = None;
    for page in pages.values() {
        let text = workspace.read(&page.path);
        if target_set.contains(&page.id) {
            let selected = input
                .selector
                .as_deref()
                .filter(|_| input.target_pages.len() == 1 && target_set.len() == 1);
            links::check_controls(
                page,
                text.as_deref().ok(),
                selected,
                &cases,
                &mut control_gaps,
            );
        }
        let text = text.unwrap_or_default();
        let references = attribute_references(&text);
        for reference in &references {
            if let Some(other) = referenced_page(reference, &pages)
                && other != page.id
            {
                edges.insert((page.id.clone(), other));
            }
            if let Some(asset) = shared_asset(reference) {
                asset_pages
                    .entry(asset)
                    .or_default()
                    .insert(page.id.clone());
            }
        }
    }
    for manifest in &prototypes {
        let path = manifest["path"].as_str().unwrap_or("");
        let directory = path
            .rsplit_once('/')
            .map(|(directory, _)| directory)
            .unwrap_or("");
        let canvas = format!("{directory}/canvas.json");
        if workspace.exists(&canvas).unwrap_or(false)
            && let Ok(value) = serde_json::from_str::<Value>(&workspace.read(&canvas)?)
        {
            for link in value["links"].as_array().into_iter().flatten() {
                let (Some(from), Some(to)) = (link[0].as_str(), link[1].as_str()) else {
                    continue;
                };
                let from_id =
                    referenced_page(from, &pages).unwrap_or_else(|| normalize_page_token(from));
                let to_id = referenced_page(to, &pages).unwrap_or_else(|| normalize_page_token(to));
                if pages.contains_key(&from_id) && pages.contains_key(&to_id) && from_id != to_id {
                    edges.insert((from_id, to_id));
                }
            }
        }
    }
    let mut upstream = BTreeSet::new();
    let mut downstream = BTreeSet::new();
    for (from, to) in &edges {
        if target_set.contains(to) && !target_set.contains(from) {
            upstream.insert(from.clone());
        }
        if target_set.contains(from) && !target_set.contains(to) {
            downstream.insert(to.clone());
        }
    }
    let shared_assets: Vec<String> = asset_pages
        .into_iter()
        .filter(|(_, owners)| owners.len() >= 2)
        .map(|(asset, _)| asset)
        .collect();

    let related_cases: Vec<&CaseInfo> = cases
        .iter()
        .filter(|case| {
            reach.contains(&format!("case:{}:{}", case.owner, case.id))
                || case.open_pages.iter().any(|page| target_set.contains(page))
                || case
                    .covered_pages
                    .iter()
                    .any(|page| target_set.contains(page))
                || case
                    .covered_rules
                    .iter()
                    .any(|rule| related_rules.contains(rule))
        })
        .collect();
    let fragile_selectors: Vec<String> = related_cases
        .iter()
        .flat_map(|case| case.selectors.iter())
        .filter(|selector| fragile_selector(selector))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let verification_cases: Vec<Value> = related_cases
        .iter()
        .map(|case| {
            let mut item = json!({"id": case.id, "artifact_id":case.owner, "check": case.check, "selectors": case.selectors});
            if case
                .selectors
                .iter()
                .any(|selector| fragile_selector(selector))
            {
                item["fragile"] = json!(true);
            }
            item
        })
        .collect();

    let has_cross_page_rule = explicit_rules
        .iter()
        .any(|rule| rule_pages.get(rule).is_some_and(|pages| pages.len() > 1));
    let doc_only = target_pages.is_empty()
        && input.doc_path.is_some()
        && input.anchor.is_some()
        && input.change_kind == Some(ChangeKind::UiOnly)
        && input.rule_ids.is_empty()
        && input.changed_files.is_empty()
        && input.feature_id.is_none()
        && input.node_id.is_none()
        && input.flow_id.is_none();
    let tier = if doc_only {
        "ui_local"
    } else if input.change_kind == Some(ChangeKind::NewFeature) || !has_existing {
        "full_delivery"
    } else if input.change_kind == Some(ChangeKind::UiOnly) && !has_cross_page_rule {
        "ui_local"
    } else {
        "scoped_change"
    };
    let page_list = target_pages.join(",");
    let (tier_reason, minimal_action_path) = match tier {
        "ui_local" if doc_only => (
            "现有文档章节，须对照实际差异",
            "核对改前原稿、文档修订及受影响的规则和用例".to_owned(),
        ),
        "ui_local" => (
            "change_kind=ui_only 且未命中跨页逻辑规则",
            format!(
                "先核实仅有视觉差异，再改目标页 → verify-browser --preview --page {page_list} 预检 → artifact_register(refresh_digests: true) 封板"
            ),
        ),
        "full_delivery" => (
            "change_kind=new_feature 或无现有原型，核实交付范围",
            "按实际范围补充研究、设计和验证".to_owned(),
        ),
        _ => (
            "命中业务规则/上下游页面或包含交互逻辑变更：只更新受影响 PRD 章节 + 受影响页面 + 同步更新受影响用例 → 局部验证后封板",
            "只更新受影响 PRD 章节 + 受影响页面 + 同步更新受影响用例 → 局部验证后封板".to_owned(),
        ),
    };
    let mut warnings = links.gaps;
    if let Some(gaps) = &mut control_gaps
        && !gaps.is_empty()
    {
        warnings.push("页面原稿无法唯一定位操作入口，不代表取消功能。核对动态显示、替代入口和原承诺，按原用例实测".into());
        if gaps.len() > 64 {
            gaps.truncate(64);
            warnings.push("操作入口缺口超过 64 项，请按单页核对".into());
        }
    }
    if input.selector.is_some() {
        warnings.push("选区缺少稳定业务映射，已回退到页面核查".to_string());
    }
    if reach.len() <= 1 {
        warnings.push("未建立关联，仍需核实影响范围".to_string());
    }
    for case in &related_cases {
        for selector in &case.selectors {
            if fragile_selector(selector) {
                warnings.push(format!(
                    "verification case {} 使用脆弱裸标签选择器 {}；改用 #id 或 [data-testid]",
                    case.id, selector
                ));
            }
        }
    }
    if tier == "full_delivery" && target_pages.is_empty() {
        warnings.push("未定位现有原型页面，按 full_delivery 处理".into());
    }
    stale_rules.extend(links::stale_rules(workspace, &manifests, &related_rules)?);
    let business_rules: Vec<Value> = related_rules
        .iter()
        .map(|id| {
            let mut value =
                json!({"id": id, "decision": rules.get(id).cloned().unwrap_or_default()});
            if stale_rules.contains(id) {
                value["decision"] = Value::Null;
                warnings.push(format!("规则 {id} 的登记、原稿或依据已不一致，需重新核实"));
            }
            if let Some(title) = rule_titles.get(id) {
                value["title"] = json!(title);
            }
            if let Some(pages) = rule_pages.get(id) {
                value["pages"] = json!(pages);
            }
            value
        })
        .collect();
    let review_policy = links::review(
        workspace,
        input,
        doc_only,
        tier,
        &target_pages,
        &pages,
        &manifests,
    );
    let mut result = json!({
        "paths":links.paths, "direct":links.direct, "indirect":links.indirect,
        "required":links.required, "source_pages":links.imported,
        "coverage":"仅按当前原稿和登记关系追溯，共页与间接关系仅作候选",
        "selection_scope":if input.selector.is_some(){Some("page")}else{None},
        "review_required": review_policy.required,
        "review_policy": review_policy.to_value(),
        "target_pages": target_pages,
        "change_kind": input.change_kind,
        "change_tier": tier,
        "recommended_tier": tier,
        "tier_reason": tier_reason,
        "minimal_action_path": minimal_action_path,
        "prd_sections": prd_sections,
        "business_rules": business_rules,
        "upstream_pages": upstream,
        "downstream_pages": downstream,
        "shared_assets": shared_assets,
        "verification_cases": verification_cases,
        "fragile_selectors": fragile_selectors,
        "warnings": warnings,
        "doc_paths": documents,
    });
    if let Some(gaps) = control_gaps {
        result["control_gaps"] = json!(gaps);
    }
    if !input.changed_files.is_empty() {
        result["knowledge_impact"] =
            crate::delivery::impact(workspace, input.changed_files.clone())?;
    }
    Ok(result)
}
