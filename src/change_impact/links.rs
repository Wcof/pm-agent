//! 从原稿重建有出处的双向关系。公共页面和整张图不是功能间的等价关系。
use super::*;
use std::collections::VecDeque;

/// 旧原稿和过期依据仍可用于定位。只隐藏受影响规则的结论，保留编号和用例供复验。
pub(super) fn stale_rules(
    ws: &Workspace,
    manifests: &[(String, Value)],
    related: &BTreeSet<String>,
) -> StudioResult<BTreeSet<String>> {
    use crate::memory;
    let mut stale = BTreeSet::new();
    let mut inventory = None;
    let mut provenance = BTreeMap::new();
    for (_, manifest) in manifests {
        if !matches!(manifest["kind"].as_str(), Some("prototype" | "document")) {
            continue;
        }
        let mut rules = manifest["business_rules"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|rule| Some((rule["id"].as_str()?, rule)))
            .filter(|(id, _)| related.contains(*id))
            .peekable();
        if rules.peek().is_none() {
            continue;
        }
        let files_changed = [
            manifest["rule_contract"].as_str(),
            manifest["path"].as_str(),
        ]
        .into_iter()
        .flatten()
        .any(|path| {
            manifest["file_digests"][path]
                .as_str()
                .is_some_and(|expected| {
                    !ws.read_bytes(path)
                        .is_ok_and(|bytes| crate::contracts::digest(&bytes) == expected)
                })
        });
        let inputs = manifest["input_digests"].as_object();
        if inputs.is_some() && inventory.is_none() {
            inventory = Some(memory::records(ws)?);
        }
        for (id, rule) in rules {
            if files_changed {
                stale.insert(id.to_owned());
                continue;
            }
            // 老项目无输入摘要时沿用原稿比对，不能把旁引或同源的另一条决定判为失效。
            if let (Some(inputs), Some(records)) = (inputs, &inventory) {
                let refs = strings(rule, "source_refs");
                let current =
                    memory::dependency_digests(records, &refs).is_ok_and(|deps| {
                        !deps.is_empty()
                            && deps.keys().all(|key| {
                                inputs.get(key).and_then(Value::as_str).is_some_and(|hash| {
                                    memory::current_input(records.get(key), hash)
                                }) && *provenance.entry(key.clone()).or_insert_with(|| {
                                    memory::provenance::issues(ws, records, std::iter::once(key))
                                        .is_empty()
                                })
                            })
                    });
                if !current {
                    stale.insert(id.to_owned());
                }
            }
        }
    }
    Ok(stale)
}

impl CaseInfo {
    pub(super) fn from_case(manifest: &Value, case: &Value) -> Option<Self> {
        let id = case["id"].as_str()?;
        let covers = strings(case, "covers");
        let mut info = Self {
            owner: manifest["id"].as_str().unwrap_or_default().to_owned(),
            id: id.to_owned(),
            check: case["check"].as_str().unwrap_or("").to_owned(),
            ..CaseInfo::default()
        };
        for cover in &covers {
            if let Some(page) = cover.strip_prefix("page:") {
                info.covered_pages.insert(page.to_owned());
            }
            if let Some(rule) = cover.strip_prefix("rule:") {
                info.covered_rules.insert(rule.to_owned());
            }
        }
        for step in case["steps"].as_array().into_iter().flatten() {
            if step["action"].as_str() == Some("open")
                && let Some(page) = step["page"].as_str()
            {
                info.open_pages.insert(page.to_owned());
            }
            if let Some(selector) = step["selector"].as_str() {
                info.selectors.insert(selector.to_owned());
                if matches!(
                    step["action"].as_str(),
                    Some("click" | "fill" | "check" | "press")
                ) {
                    info.controls.insert(selector.to_owned());
                }
            }
        }
        Some(info)
    }
}

/// 只核对稳定 ID 与单页用例，不执行页面脚本，也不从静态缺口推断功能已取消。
pub(super) fn check_controls(
    page: &PageMeta,
    text: Option<&str>,
    selected: Option<&str>,
    cases: &[CaseInfo],
    gaps: &mut Option<Vec<Value>>,
) {
    if gaps.as_ref().is_some_and(|g| g.len() > 64) {
        return;
    }
    let controls = cases
        .iter()
        .filter(|case| {
            case.open_pages.len() == 1
                && case.open_pages.contains(&page.id)
                && case.covered_pages.iter().all(|id| id == &page.id)
        })
        .flat_map(|case| case.controls.iter().map(String::as_str))
        .chain(selected)
        .filter_map(|s| s.strip_prefix('#'))
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        })
        .collect::<BTreeSet<_>>();
    if controls.is_empty() {
        return;
    }
    let gaps = gaps.get_or_insert_default();
    let mut counts = BTreeMap::new();
    if let Some(html) = text {
        let document = scraper::Html::parse_document(html);
        for element in document.select(&scraper::Selector::parse("[id]").expect("static selector"))
        {
            if let Some(id) = element.value().id().and_then(|id| controls.get(id)) {
                *counts.entry(*id).or_insert(0) += 1;
            }
        }
    }
    for id in controls {
        let state = match counts.get(id) {
            Some(1) => continue,
            Some(_) => "duplicate_in_source",
            None if text.is_none() => "unreadable",
            None => "missing_in_source",
        };
        gaps.push(json!({"page":page.id,"selector":format!("#{id}"),"state":state}));
        if gaps.len() > 64 {
            return;
        }
    }
}

#[derive(Default)]
pub(super) struct Relations {
    pub(super) labels: BTreeMap<String, String>,
    pub(super) sources: BTreeMap<String, BTreeSet<String>>,
    edges: BTreeMap<String, BTreeMap<String, String>>,
    nodes: BTreeSet<String>,
    pub(super) gaps: Vec<String>,
    pub(super) paths: Vec<Value>,
    pub(super) direct: Vec<String>,
    pub(super) indirect: Vec<String>,
    pub(super) required: Vec<String>,
    pub(super) imported: Vec<Value>,
}

impl Relations {
    fn link(&mut self, a: &str, b: &str, path: &str) {
        for (key, value) in [(a, b), (b, a)] {
            self.edges
                .entry(key.into())
                .or_default()
                .insert(value.into(), path.into());
        }
    }
    fn references(&mut self, key: &str, links: &Value, path: &str) {
        for (field, kind) in [
            ("features", "feature"),
            ("rules", "rule"),
            ("boards", "page"),
            ("prd_anchors", "section"),
            ("stories", "story"),
            ("nodes", "node"),
        ] {
            for item in strings(links, field) {
                let id = if kind == "page" {
                    normalize_page_token(&item)
                } else {
                    item
                };
                self.link(key, &format!("{kind}:{id}"), path);
            }
        }
    }
    pub(super) fn collect(
        ws: &Workspace,
        manifests: &[(String, Value)],
        pages: &mut BTreeMap<String, PageMeta>,
        rules: &mut BTreeMap<String, String>,
    ) -> StudioResult<Self> {
        let mut map = Self::default();
        if let Some(record) = crate::adoption::read_record(ws.root())
            && let Some(dir) = record.canvas_dir
        {
            for board in record.ingested_boards {
                let file = board.board_file;
                let path = format!("{dir}/{file}");
                let id = normalize_page_token(&file);
                if !ws.exists(&path)? {
                    map.gaps.push(format!("导入页缺失 {path}"));
                    continue;
                }
                let registered = pages.values().any(|p| p.path == path);
                map.imported.push(json!({"page":id,"path":path,"source_file":board.source_file,"source_sha256":board.source_sha256,"registered":registered,"status":if registered{"已登记，需核对当前证据"}else{"未登记，尚无已核实规则"}}));
                if !registered {
                    pages
                        .entry(id.clone())
                        .or_insert(PageMeta { id, file, path });
                }
            }
        }
        for (path, m) in manifests {
            for rule in m["business_rules"].as_array().into_iter().flatten() {
                if let Some(id) = rule["id"].as_str() {
                    let key = format!("rule:{id}");
                    map.labels.insert(
                        key.clone(),
                        rule["decision"]
                            .as_str()
                            .unwrap_or_default()
                            .chars()
                            .take(1024)
                            .collect(),
                    );
                    map.sources
                        .entry(key)
                        .or_default()
                        .extend(strings(rule, "source_refs"));
                }
            }
            for case in m["verification_cases"].as_array().into_iter().flatten() {
                let key = format!(
                    "case:{}:{}",
                    m["id"].as_str().unwrap_or_default(),
                    case["id"].as_str().unwrap_or_default()
                );
                map.labels.insert(
                    key.clone(),
                    case["title"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .take(256)
                        .collect(),
                );
                for target in strings(case, "covers") {
                    if target.starts_with("rule:")
                        || target.starts_with("feature:")
                        || target.starts_with("page:")
                    {
                        map.link(&key, &target, path);
                    }
                }
            }
        }
        for page in pages.values() {
            let file = normalize_page_token(&page.file);
            if file != page.id {
                map.link(
                    &format!("page:{file}"),
                    &format!("page:{}", page.id),
                    &page.path,
                );
            }
        }
        for path in ws.files(&ws.data_path("artifacts"))? {
            if !path.ends_with(".md")
                || ["/.evidence/", "/reviews/", "/deliveries/"]
                    .iter()
                    .any(|s| path.contains(s))
            {
                continue;
            }
            let links = crate::doc::document_links(ws.root(), &path, &ws.read(&path)?)?;
            for row in links.features {
                let key = format!("feature:{}", row["id"].as_str().unwrap_or_default());
                if !map.nodes.insert(key.clone()) {
                    map.gaps.push(format!("{path} 中 {key} 重复，需核实归属"));
                }
                let label = ["module", "name", "description"]
                    .iter()
                    .filter_map(|field| row[field].as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                map.labels
                    .insert(key.clone(), label.chars().take(1024).collect());
                map.references(&key, &row["links"], &path);
                for dir in ["prev", "next"] {
                    for dep in row["links"][dir].as_array().into_iter().flatten() {
                        if let Some(id) = dep["feature_id"].as_str() {
                            map.link(&key, &format!("feature:{id}"), &path);
                        }
                    }
                }
            }
            for flow in &links.diagrams {
                let anchor = flow["anchor"].as_str().unwrap_or_default();
                let key = format!("flow:{anchor}");
                map.references(&key, flow, &path);
                for node in flow["nodes"].as_array().into_iter().flatten() {
                    let id = format!("node:{}", node["key"].as_str().unwrap_or_default());
                    if node["exists"] != true
                        || node["stable"] != true
                        || !map.nodes.insert(id.clone())
                    {
                        map.gaps.push(format!("{path} 需核实节点 {id}"));
                        continue;
                    }
                    map.labels.insert(
                        id.clone(),
                        node["label"]
                            .as_str()
                            .unwrap_or_default()
                            .chars()
                            .take(256)
                            .collect(),
                    );
                    map.link(&key, &id, &path);
                    map.references(&id, node, &path);
                }
            }
            for (anchor, body, rule) in links.sections {
                let section = format!("section:{anchor}");
                if map
                    .labels
                    .insert(section.clone(), body.chars().take(1024).collect())
                    .is_some()
                {
                    map.gaps
                        .push(format!("{path} 中 {section} 不唯一，需核实原稿"));
                }
                if rule
                    || (anchor.starts_with('R')
                        && anchor.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
                {
                    rules.entry(anchor.clone()).or_default();
                    for line in body.lines() {
                        if let Some(refs) = line
                            .trim_start_matches([' ', '-'])
                            .strip_prefix("source_refs:")
                        {
                            map.sources
                                .entry(format!("rule:{anchor}"))
                                .or_default()
                                .extend(
                                    refs.split([',', '，', ' ', '[', ']', '`'])
                                        .filter(|id| crate::contracts::validate_id(id).is_ok())
                                        .map(str::to_owned),
                                );
                        }
                    }
                    map.link(&section, &format!("rule:{anchor}"), &path);
                }
                for board in crate::doc::board_bindings(&body) {
                    map.link(
                        &section,
                        &format!("page:{}", normalize_page_token(&board)),
                        &path,
                    );
                }
                for token in body.split('`').skip(1).step_by(2) {
                    if token.starts_with('R')
                        && token.len() < 100
                        && !token.contains(char::is_whitespace)
                    {
                        map.link(&section, &format!("rule:{token}"), &path);
                    }
                }
            }
        }
        // 未登记的页面和仅出现在关联栏中的对象也能按标识反查，不能由此证明它们存在。
        for key in map.edges.keys() {
            map.labels.entry(key.clone()).or_default();
        }
        Ok(map)
    }
    pub(super) fn trace(
        &mut self,
        input: &ChangeImpactInput,
        pages: &[String],
        rules: &BTreeSet<String>,
    ) -> BTreeSet<String> {
        let mut queue = VecDeque::new();
        if let Some(id) = &input.feature_id {
            queue.push_back(format!("feature:{id}"));
        }
        if let Some(id) = &input.flow_id {
            queue.push_back(match &input.node_id {
                Some(n) => format!("node:{id}:{n}"),
                None => format!("flow:{id}"),
            });
        }
        if let Some(id) = &input.anchor {
            queue.push_back(format!("section:{id}"));
        }
        queue.extend(pages.iter().map(|id| format!("page:{id}")));
        queue.extend(rules.iter().map(|id| format!("rule:{id}")));
        self.trace_from(queue)
    }
    pub(super) fn trace_from(&mut self, mut queue: VecDeque<String>) -> BTreeSet<String> {
        self.required = queue.iter().cloned().collect();
        let mut seen: BTreeSet<_> = queue.iter().cloned().collect();
        while let Some(from) = queue.pop_front() {
            let root = self.required.contains(&from);
            if !root
                && ["page:", "flow:", "story:", "case:"]
                    .iter()
                    .any(|s| from.starts_with(s))
            {
                continue;
            }
            for (to, path) in self.edges.get(&from).into_iter().flatten() {
                if !seen.insert(to.clone()) {
                    continue;
                }
                if seen.len() > 512 {
                    self.gaps.push("关联超过 512 项，按模块继续查询".into());
                    return seen;
                }
                if root {
                    self.direct.push(to.clone());
                } else {
                    self.indirect.push(to.clone());
                }
                self.paths.push(json!({"from":from,"to":to,"source":path}));
                if (to.starts_with("feature:") || to.starts_with("node:"))
                    && !self.nodes.contains(to)
                {
                    self.gaps.push(format!("{path} 中 {from} 指向缺失的 {to}"));
                    continue;
                }
                queue.push_back(to.clone());
            }
        }
        seen
    }
}

pub(super) fn review(
    ws: &Workspace,
    input: &ChangeImpactInput,
    doc_only: bool,
    tier: &str,
    targets: &[String],
    pages: &BTreeMap<String, PageMeta>,
    manifests: &[(String, Value)],
) -> crate::review_policy::ReviewPolicy {
    use crate::{review_policy, workflow::ChangeTier};
    if doc_only {
        return review_policy::document_diff(
            ws,
            input.doc_path.as_deref().unwrap_or_default(),
            input.anchor.as_deref().unwrap_or_default(),
        );
    }
    let risk = match tier {
        "full_delivery" => ChangeTier::FullDelivery,
        "ui_local" => ChangeTier::UiLocal,
        _ => ChangeTier::ScopedChange,
    };
    if risk == ChangeTier::UiLocal
        && input.target_pages.len() == 1
        && input.rule_ids.is_empty()
        && input.changed_files.is_empty()
        && input.doc_path.is_none()
        && input.feature_id.is_none()
        && input.flow_id.is_none()
        && input.node_id.is_none()
        && let [target] = targets
        && let Some(page) = pages.get(target)
        && let Some(policy) = review_policy::page_diff(ws, &page.path, manifests)
    {
        return policy;
    }
    review_policy::assess_text(risk, &input.rule_ids.join(" "))
}
