//! 检索导航与 change_impact 共用业务关系。只取线索，不把页面共用或候选当成写入范围。
use super::*;
use crate::memory::ContextHit;

#[derive(Default)]
pub(crate) struct Navigation {
    pub sources: BTreeSet<String>,
    pub objects: BTreeSet<String>,
    pub matches: Vec<String>,
    pub paths: Vec<Value>,
    pub gaps: Vec<String>,
}

pub(crate) fn find(
    ws: &Workspace,
    terms: &BTreeSet<String>,
    records: &BTreeMap<String, ContextHit>,
    seeds: &BTreeSet<String>,
    lexical_sources: &BTreeSet<&String>,
) -> StudioResult<Navigation> {
    let manifests = manifest_values(ws)?;
    let mut pages = BTreeMap::new();
    for (_, m) in &manifests {
        for (id, path) in m["prototype_pages"].as_object().into_iter().flatten() {
            if let Some(path) = path.as_str() {
                pages.insert(
                    id.clone(),
                    PageMeta {
                        id: id.clone(),
                        file: path.rsplit('/').next().unwrap_or_default().into(),
                        path: path.into(),
                    },
                );
            }
        }
    }
    let mut map = links::Relations::collect(ws, &manifests, &mut pages, &mut BTreeMap::new())?;
    for id in pages.keys() {
        map.labels.entry(format!("page:{id}")).or_default();
    }
    for (id, hit) in records {
        if let Some(card) = &hit.record.decision_card {
            let scope = &card.impact_scope;
            for (kind, items) in [
                ("rule", &scope.rules),
                ("section", &scope.sections),
                ("page", &scope.pages),
            ] {
                for item in items {
                    let token = if kind == "page" {
                        normalize_page_token(item)
                    } else {
                        item.trim_start_matches('#').to_owned()
                    };
                    map.sources
                        .entry(format!("{kind}:{token}"))
                        .or_default()
                        .insert(id.clone());
                }
            }
        }
    }
    let mut ranked = BTreeMap::new();
    for (key, label) in &map.labels {
        let id = key
            .split_once(':')
            .map_or(key.as_str(), |(_, id)| id)
            .to_lowercase();
        let text = label.to_lowercase();
        let score = if terms.contains(&key.to_lowercase()) {
            1500
        } else if terms.contains(&id) {
            1000
        } else {
            terms.iter().filter(|t| text.contains(t.as_str())).count()
        };
        if score > 0 {
            ranked.insert(key.clone(), score);
        }
    }
    for (key, refs) in &map.sources {
        if !seeds.is_disjoint(refs) {
            ranked.insert(key.clone(), 2000);
        } else if refs.iter().any(|id| lexical_sources.contains(id)) {
            // 只沿业务原稿登记的同一来源反查术语，不推测退款必定等于撤单。
            ranked.entry(key.clone()).or_insert(1);
        }
    }
    let best = ranked.values().copied().max().unwrap_or_default();
    let mut matches: Vec<_> = ranked
        .into_iter()
        .filter_map(|(k, score)| (score == best).then_some(k))
        .collect();
    if matches.len() > 32 {
        matches.truncate(32);
        map.gaps.push("业务对象超过 32 个，请缩小查询范围".into());
    }
    let objects = map.trace_from(matches.iter().cloned().collect());
    let mut sources = BTreeSet::new();
    for key in &objects {
        // 共享页面与整张图不可用于反推另一个功能的依据。
        if key.starts_with("page:") && !matches.contains(key) {
            continue;
        }
        if let Some(ids) = map.sources.get(key) {
            sources.extend(ids.iter().cloned());
        }
    }
    Ok(Navigation {
        sources,
        objects,
        matches,
        paths: map.paths,
        gaps: map.gaps,
    })
}
