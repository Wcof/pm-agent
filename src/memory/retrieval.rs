//! 从当前业务原稿和项目记录生成导航。发现、阅读与正式依赖彼此独立。
use super::*;
use crate::change_impact::navigation;
use serde_json::{Value, json};
use std::{collections::VecDeque, path::Path};

type Inventory = BTreeMap<String, ContextHit>;

/// 原话核对和风险核验共用选择方向。只展开采用的决定，不经同源反查其他委托。
pub(crate) fn request_refs<'a>(inventory: &'a Inventory, id: &'a String) -> &'a [String] {
    if let Some(hit) = inventory.get(id)
        && hit.record.kind == RecordKind::Decision
        && hit.record.status == RecordStatus::Accepted
        && !history(&hit.record)
    {
        return &hit.record.source_refs;
    }
    std::slice::from_ref(id)
}

pub fn retrieve(
    ws: &Workspace,
    query: &str,
    limit: usize,
    budget: usize,
) -> StudioResult<ContextBundle> {
    project(ws, query, limit, budget, &[], false)
}

fn terms(query: &str) -> BTreeSet<String> {
    let raw: String = query.chars().take(512).collect();
    let mut focus = raw.clone();
    for word in [
        "只调整",
        "帮我",
        "优化",
        "修改",
        "调整",
        "处理",
        "流程",
        "页面文案",
        "页面",
        "文案",
        "需求",
        "请问",
        "一下",
        "如何",
    ] {
        focus = focus.replace(word, " ");
    }
    let mut result = search_terms(if focus.trim().is_empty() {
        &raw
    } else {
        &focus
    });
    for token in raw.split_whitespace().take(32) {
        if token.contains(':') || token.ends_with(".html") {
            result.insert(token.trim_end_matches(".html").to_lowercase());
        }
    }
    result
}

pub(crate) fn history(record: &KnowledgeRecord) -> bool {
    record.superseded()
        || ["retro-source-", "retro-event-", "source-version-"]
            .iter()
            .any(|p| record.id.starts_with(p))
}
fn pending(hit: &ContextHit) -> bool {
    hit.record
        .decision_card
        .as_ref()
        .is_some_and(|card| card.status == DecisionCardStatus::Open)
        || (hit.record.kind == RecordKind::Decision
            && hit.record.status == RecordStatus::Proposed
            && hit.record.decision_card.is_none())
}
fn rank(hit: &ContextHit) -> usize {
    if history(&hit.record) {
        return 0;
    }
    if pending(hit) {
        return 65;
    }
    match (hit.record.kind, hit.record.status) {
        (RecordKind::Decision, RecordStatus::Accepted) => 70,
        (RecordKind::Constraint, RecordStatus::Accepted) => 68,
        (RecordKind::Requirement, _) => 45,
        (RecordKind::Source, _) => 30,
        (_, RecordStatus::Accepted) => 25,
        _ => 10,
    }
}
fn match_score(hit: &ContextHit, terms: &BTreeSet<String>) -> usize {
    if terms.contains(&hit.id.to_lowercase()) {
        return 500;
    }
    let r = &hit.record;
    let title = r.title.to_lowercase();
    let module = hit
        .path
        .rsplit_once("/knowledge/")
        .and_then(|(_, s)| s.split_once('/'))
        .map(|(dir, _)| dir.to_lowercase())
        .unwrap_or_default();
    let body = format!(
        "{} {} {}",
        r.body,
        r.rationale,
        r.decision_card
            .as_ref()
            .map(|c| c.question.as_str())
            .unwrap_or_default()
    )
    .to_lowercase();
    let mut matches = 0;
    let mut score = 0;
    for word in terms {
        let weight = if title.contains(word) {
            5
        } else if module.contains(word) {
            4
        } else if body.contains(word) || hit.id.to_ascii_lowercase().contains(word) {
            2
        } else {
            continue;
        };
        matches += 1;
        score += weight;
    }
    // 长目标只有孤立的双字前缀重合，且没有对象、模块或完整短语时不作为业务命中。
    if matches == 1
        && terms.len() >= 4
        && !terms.iter().any(|s| {
            s.chars().count() > 2 && (title.contains(s) || body.contains(s) || module.contains(s))
        })
    {
        let suffix = terms.iter().filter(|t| t.chars().count() >= 4).any(|t| {
            let tail = t.chars().skip(t.chars().count() - 2).collect::<String>();
            title.contains(&tail) || body.contains(&tail) || module.contains(&tail)
        });
        if !suffix {
            return 0;
        }
    }
    score.min(90)
}
fn linked(hit: &ContextHit, include_history: bool) -> impl Iterator<Item = &String> {
    hit.record.source_refs.iter().chain(
        hit.record
            .relations
            .iter()
            .filter(move |r| include_history || r.kind != RelationKind::Supersedes)
            .map(|r| &r.target),
    )
}

/// 仅为已替代决定作证的旧来源不参与默认检索，其他现行引用仍然优先。
pub(crate) fn historical(inventory: &Inventory, stale: &BTreeSet<&str>) -> BTreeSet<String> {
    let mut hidden = BTreeSet::new();
    let mut old = BTreeSet::new();
    let mut current = BTreeSet::new();
    for (id, hit) in inventory {
        if history(&hit.record) || stale.contains(id.as_str()) {
            hidden.insert(id.clone());
            if stale.contains(id.as_str()) {
                old.extend(hit.record.source_refs.iter().cloned());
            }
        } else {
            current.extend(linked(hit, false).cloned());
        }
    }
    hidden.extend(
        old.difference(&current)
            .filter(|id| {
                inventory
                    .get(*id)
                    .is_some_and(|h| h.record.kind == RecordKind::Source)
            })
            .cloned(),
    );
    hidden
}

pub(crate) fn project(
    ws: &Workspace,
    query: &str,
    limit: usize,
    budget: usize,
    seeds: &[String],
    include_history: bool,
) -> StudioResult<ContextBundle> {
    from_records(
        ws,
        &records(ws)?,
        query,
        limit,
        budget,
        seeds,
        include_history,
    )
}

pub(crate) fn from_records(
    ws: &Workspace,
    inventory: &Inventory,
    query: &str,
    limit: usize,
    budget: usize,
    seeds: &[String],
    include_history: bool,
) -> StudioResult<ContextBundle> {
    if query.trim().is_empty() || !(1..=100).contains(&limit) || !(256..=200_000).contains(&budget)
    {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "查询、数量或预算无效",
            "使用非空查询、1 至 100 条和 256 至 200000 字符预算",
        ));
    }
    let stale = invalidated(inventory);
    let hidden = historical(inventory, &stale);
    let words = terms(query);
    let explicit: BTreeSet<_> = seeds.iter().cloned().collect();
    let mut scores = BTreeMap::<String, usize>::new();
    let mut edges: BTreeMap<&String, BTreeSet<&String>> = BTreeMap::new();
    let mut successors = BTreeMap::<&String, Vec<&String>>::new();
    for (id, hit) in inventory {
        for relation in hit
            .record
            .relations
            .iter()
            .filter(|r| r.kind == RelationKind::Supersedes)
        {
            successors.entry(&relation.target).or_default().push(id);
        }
        if hidden.contains(id) && !include_history {
            continue;
        }
        let score = match_score(hit, &words);
        if score > 0 && (explicit.is_empty() || !id.starts_with("retro-")) {
            scores.insert(id.clone(), score);
        }
        for target in linked(hit, include_history) {
            edges.entry(id).or_default().insert(target);
            edges.entry(target).or_default().insert(id);
        }
    }
    let mut anchors = explicit.clone();
    anchors.extend(
        scores
            .iter()
            .filter(|(_, s)| **s == 500)
            .map(|(id, _)| id.clone()),
    );
    // 旧编号和旧称只能指路。主动指定其他对象时，不从历史措辞引入新的业务范围。
    let old_terms: Vec<_> = words
        .iter()
        .filter(|s| {
            anchors.is_empty()
                && !include_history
                && s.chars().count() >= 4
                && s.chars().any(char::is_alphabetic)
        })
        .collect();
    let mut old: Vec<_> = hidden
        .iter()
        .filter(|id| {
            let record = &inventory[*id].record;
            stale.contains(id.as_str())
                && (explicit.contains(*id)
                    || words.contains(&id.to_lowercase())
                    || record.source_refs.iter().any(|source| {
                        hidden.contains(source)
                            && (explicit.contains(source) || words.contains(&source.to_lowercase()))
                    })
                    || (!old_terms.is_empty() && {
                        let title = record.title.to_lowercase();
                        old_terms.iter().any(|s| title.contains(s.as_str()))
                    }))
        })
        .collect();
    let mut followed = BTreeSet::new();
    while let Some(id) = old.pop() {
        if followed.insert(id) {
            let record = &inventory[id].record;
            if !record.superseded() {
                // 命中失效的衍生规则，只回查导致失效的分支。
                old.extend(record.dependencies().filter(|r| stale.contains(r.as_str())));
            }
            for next in successors.get(id).into_iter().flatten() {
                if hidden.contains(*next) {
                    old.push(next);
                } else {
                    anchors.insert((*next).clone());
                }
            }
        }
    }
    // 同一份会议记录可同时写退款和排班。旧称已定位到新决定时，不再把原会议
    // 当成文本检索的独立起点。点名材料、现行依赖和查看历史仍走各自的关系。
    if !include_history && !anchors.is_empty() {
        for id in &followed {
            for source in &inventory[*id].record.source_refs {
                if !anchors.contains(source)
                    && inventory
                        .get(source)
                        .is_some_and(|h| h.record.kind == RecordKind::Source)
                {
                    scores.remove(source);
                }
            }
        }
    }
    let mut lexical: Vec<_> = scores.iter().filter(|(_, s)| **s < 500).collect();
    lexical.sort_by_key(|(id, score)| (std::cmp::Reverse(rank(&inventory[*id]) + **score), *id));
    let mut lexical_sources = BTreeSet::new();
    if anchors.is_empty() {
        for (id, _) in lexical.iter().take(32) {
            let h = &inventory[*id];
            if hidden.contains(*id) {
                continue;
            }
            lexical_sources.insert(*id);
            if h.record.kind == RecordKind::Concept {
                lexical_sources.extend(&h.record.source_refs);
            }
        }
    }
    let mut nav = navigation::find(ws, &words, inventory, &anchors, &lexical_sources)
        .unwrap_or_else(|e| navigation::Navigation {
            gaps: vec![format!("部分原稿未读，需核实 {}", e.code)],
            ..Default::default()
        });
    for id in followed {
        if !inventory[id].record.superseded() {
            nav.gaps
                .push(format!("{id} 依赖的决定已被替代，需重新核对"));
        }
        if let Some(next) = successors.get(id) {
            nav.gaps.push(format!(
                "旧决定 {id} 已被替代，核对 {}",
                next.iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join("、")
            ));
        }
    }
    let mut queue = VecDeque::new();
    let mut reasons = BTreeMap::new();
    for id in anchors.iter().chain(&nav.sources) {
        if inventory.contains_key(id) {
            reasons.insert(
                id.clone(),
                if explicit.contains(id) {
                    "explicit"
                } else {
                    "business"
                },
            );
            queue.push_back((id.clone(), 0));
        } else {
            nav.gaps.push(format!("缺失来源 {id}"));
        }
    }
    if explicit.is_empty() {
        for (id, _) in lexical.into_iter().take(32) {
            queue.push_back((id.clone(), 0));
        }
    }
    let mut visited = BTreeSet::new();
    while let Some((id, depth)) = queue.pop_front() {
        if !visited.insert(id.clone()) {
            continue;
        }
        if visited.len() > 512 {
            nav.gaps.push("资料关联超过 512 项，按模块继续查询".into());
            break;
        }
        let Some(hit) = inventory.get(&id) else {
            nav.gaps.push(format!("缺失知识引用 {id}"));
            continue;
        };
        if !include_history && hidden.contains(&id) {
            if !id.starts_with("retro-")
                && (hit.record.superseded() || !stale.contains(id.as_str()))
            {
                nav.gaps.push(format!("引用 {id} 已被替代或归档"));
            }
            continue;
        }
        if id.starts_with("retro-")
            && !explicit.is_empty()
            && !explicit.contains(&id)
            && !linked(hit, false).any(|target| explicit.contains(target))
        {
            continue;
        }
        let reason =
            reasons
                .entry(id.clone())
                .or_insert(if depth == 0 { "text" } else { "relation" });
        let score = scores.entry(id.clone()).or_default();
        *score = (*score).max(match *reason {
            "explicit" => 500,
            "business" => 110,
            "relation" => 90 - depth * 6,
            _ => 0,
        });
        for conflict in hit
            .record
            .relations
            .iter()
            .filter(|r| r.kind == RelationKind::Contradicts && !hidden.contains(&r.target))
        {
            nav.gaps.push(format!(
                "{id} 与 {} 存在冲突，需核对适用范围",
                conflict.target
            ));
        }
        if depth == 4 || hidden.contains(&id) {
            if edges
                .get(&id)
                .is_some_and(|all| all.iter().any(|n| !visited.contains(*n)))
            {
                nav.gaps.push(format!("从 {id} 继续查询未展开的关联"));
            }
            continue;
        }
        for next in edges.get(&id).into_iter().flatten() {
            // 直接查询来源可反查引用它的知识。从别的知识走到该来源时不扩散到同源的其他业务。
            if depth > 0
                && hit.record.kind == RecordKind::Source
                && !linked(hit, include_history).any(|target| target == *next)
            {
                continue;
            }
            if queue.len() >= 1024 {
                nav.gaps.push("候选关联较多，未完全展开".into());
                break;
            }
            if !visited.contains(*next) {
                queue.push_back(((*next).clone(), depth + 1));
            }
        }
    }
    let mut authority = BTreeSet::new();
    for id in scores.keys() {
        let hit = &inventory[id];
        if rank(hit) >= 65 {
            authority.extend(hit.record.source_refs.iter().cloned());
        }
    }
    let mut ranked: Vec<_> = scores
        .into_iter()
        .filter_map(|(id, score)| {
            let hit = inventory.get(&id)?;
            let archived = hidden.contains(&id);
            let priority = if score >= 500 {
                600
            } else if rank(hit) >= 65 {
                400
            } else if authority.contains(&id) {
                200
            } else {
                0
            };
            Some((id, priority + score + rank(hit), archived))
        })
        .collect();
    ranked.sort_by(|a, b| a.2.cmp(&b.2).then(b.1.cmp(&a.1)).then(a.0.cmp(&b.0)));
    let total = ranked.len();
    let mut hits = Vec::new();
    let mut details = BTreeMap::new();
    let mut unread = vec![];
    let mut left = budget;
    let critical = ranked
        .iter()
        .take(limit)
        .take_while(|(_, score, old)| !*old && *score >= 200)
        .count();
    for (id, score, archived) in ranked {
        if hits.len() >= limit || left == 0 {
            if unread.len() < 16 {
                unread.push(id);
            }
            continue;
        }
        let mut item = inventory[&id].clone();
        item.score = score;
        // 保留同一页关键决定、未决项和依据的空间，避免首篇长文吃掉整轮预算。
        let mut allowance = left / critical.saturating_sub(hits.len()).max(1);
        let cut = truncate(&mut item, &mut allowance);
        left -= item.record.body.chars().count();
        if cut {
            unread.push(id.clone());
        }
        let state = if archived {
            "history"
        } else if pending(&item) {
            "pending"
        } else if item.record.status == RecordStatus::Accepted {
            "accepted"
        } else {
            "candidate"
        };
        let basis = crate::workflow::source_basis(&item, stale.contains(id.as_str()));
        details.insert(id.clone(),json!({"via":reasons.get(&id).copied().unwrap_or("text"),"state":state,"basis":basis["state"],"partial":cut}));
        hits.push(item);
    }
    nav.gaps.sort();
    nav.gaps.dedup();
    let truncated = total > hits.len()
        || !unread.is_empty()
        || nav.gaps.len() > 16
        || nav.objects.len() > 64
        || nav.paths.len() > 32
        || query.chars().count() > 512
        || nav.gaps.iter().any(|s| {
            s.contains("未展开") || s.contains("超过") || s.contains("未完全") || s.contains("未读")
        });
    nav.gaps.truncate(16);
    nav.paths.truncate(32);
    let navigation = json!({"matches":nav.matches,"objects":nav.objects.into_iter().take(64).collect::<Vec<_>>(),"paths":nav.paths,"gaps":nav.gaps,"records":details,"unread":unread,"body_chars":budget-left,"scope":"业务关系与文本仅作导航，采用后单独登记依赖"});
    Ok(ContextBundle {
        hits,
        total,
        truncated,
        revision: ws.snapshot()?.revision,
        navigation,
        personal: None,
    })
}
fn truncate(item: &mut ContextHit, left: &mut usize) -> bool {
    let body = &mut item.record.body;
    let before = body.len();
    if let Some((pos, _)) = body.char_indices().nth(*left) {
        body.truncate(pos);
    }
    *left -= body.chars().count();
    body.len() < before
}

/// 必须在释放项目锁之后调用。可选资料共用同一显示预算，按项目优先排序。
pub(crate) fn supplement(
    root: &Path,
    query: &str,
    limit: usize,
    budget: usize,
    bundle: &mut ContextBundle,
) {
    let mut left = budget
        .saturating_sub(bundle.navigation["body_chars"].as_u64().unwrap_or_default() as usize);
    let slots = limit.saturating_sub(bundle.hits.len());
    if slots == 0 || left == 0 {
        bundle.personal =
            Some(json!({"state":"not_searched","reason":"预算已用完","truncated":true}));
        bundle.truncated = true;
        return;
    }
    let (mut hits, mut info) = provenance::search(root, &terms(query), slots);
    bundle.total += info["total"].as_u64().unwrap_or_default() as usize;
    for mut item in hits.drain(..) {
        if left == 0 {
            info["truncated"] = json!(true);
            break;
        }
        if truncate(&mut item, &mut left) {
            info["truncated"] = json!(true);
        }
        bundle.hits.push(item);
    }
    bundle.truncated |= info["truncated"] == true;
    bundle.navigation["body_chars"] = json!(budget - left);
    bundle.personal = Some(info);
}

pub(crate) fn overview(inventory: &Inventory) -> Value {
    let mut list = Vec::new();
    let stale = invalidated(inventory);
    for hit in inventory.values().filter(|h| {
        !history(&h.record)
            && !stale.contains(h.id.as_str())
            && (pending(h)
                || h.record.status == RecordStatus::Accepted
                    && matches!(h.record.kind, RecordKind::Constraint | RecordKind::Decision))
    }) {
        list.push((rank(hit), hit));
    }
    list.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    json!({"total":list.len(),"items":list.iter().take(12).map(|(_,h)|json!({"id":h.id,"title":h.record.title.chars().take(100).collect::<String>(),"pending":pending(h),"refs":h.record.source_refs.iter().take(6).collect::<Vec<_>>() })).collect::<Vec<_>>(),"truncated":list.len()>12})
}
