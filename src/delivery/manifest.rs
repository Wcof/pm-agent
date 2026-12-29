use super::*;

pub(super) fn save_manifest(
    workspace: &Workspace,
    manifest: &ArtifactManifest,
    operation_id: &str,
    reason: &str,
) -> StudioResult<()> {
    workspace.commit(ChangeSet {
        operation_id: operation_id.into(),
        expected_revision: workspace.snapshot()?.revision,
        reason: reason.into(),
        changes: vec![FileChange {
            path: workspace.data_path(&format!("manifests/{}.json", manifest.id)),
            content: serde_json::to_string_pretty(manifest)?,
            encoding: None,
            deleted: false,
        }],
    })?;
    Ok(())
}

pub fn impact(workspace: &Workspace, changed: Vec<String>) -> StudioResult<serde_json::Value> {
    let inventory = memory::records(workspace)?;
    let by_path: BTreeMap<_, _> = inventory
        .values()
        .map(|hit| (hit.path.as_str(), hit.id.as_str()))
        .collect();
    let mut affected = BTreeSet::new();
    let mut unresolved = Vec::new();
    for value in changed {
        let path = value.strip_prefix("./").unwrap_or(&value);
        if let Some(id) = by_path.get(path) {
            affected.insert((*id).to_owned());
        } else if value.contains('/') {
            unresolved.push(value);
        } else {
            affected.insert(value);
        }
    }
    // 来源变动向下游传播。替代则从新决定回查旧决定，不能沿旧决定扩散至同源业务。
    let mut edges = memory::dependents(&inventory);
    for hit in inventory.values() {
        if hit.record.kind == memory::RecordKind::Decision {
            for relation in &hit.record.relations {
                if relation.kind == memory::RelationKind::Supersedes {
                    edges.entry(&hit.id).or_default().push(&relation.target);
                }
            }
        }
    }
    let mut pending: Vec<_> = affected.iter().cloned().collect();
    while let Some(id) = pending.pop() {
        for &next in edges.get(id.as_str()).into_iter().flatten() {
            if affected.insert(next.to_owned()) {
                pending.push(next.to_owned());
            }
        }
    }
    // 部分旧规则只登记原始材料。它们需要人工比对，不能据此宣告整件产物过期。
    let old_sources: BTreeSet<_> = affected
        .iter()
        .filter_map(|id| inventory.get(id))
        .filter(|hit| hit.record.kind == memory::RecordKind::Decision && hit.record.superseded())
        .flat_map(|hit| &hit.record.source_refs)
        .collect();
    let mut artifacts = Vec::new();
    let mut rule_links = Vec::new();
    let mut source_candidates = Vec::new();
    let mut truncated = false;
    for path in workspace.files(&workspace.data_path("manifests"))? {
        if !path.ends_with(".json") {
            continue;
        }
        let manifest: ArtifactManifest = serde_json::from_str(&workspace.read(&path)?)?;
        for rule in &manifest.business_rules {
            let links = if rule.source_refs.iter().any(|id| affected.contains(id)) {
                &mut rule_links
            } else if rule.source_refs.iter().any(|id| old_sources.contains(id)) {
                &mut source_candidates
            } else {
                continue;
            };
            if links.len() == 64 {
                truncated = true;
                continue;
            }
            links.push(serde_json::json!({
                "artifact_id":manifest.id, "kind":manifest.kind, "path":manifest.path,
                "rule_id":rule.id, "success_case":rule.success_case, "failure_case":rule.failure_case,
            }));
        }
        if manifest
            .input_digests
            .keys()
            .any(|id| affected.contains(id))
        {
            artifacts.push(manifest.id);
        }
    }
    let mut tasks = Vec::new();
    for path in workspace.files(".pm-studio/runs")? {
        if path.ends_with(".json")
            && let Ok(task) = serde_json::from_str::<crate::workflow::Task>(&workspace.read(&path)?)
            && task.inputs.keys().any(|id| affected.contains(id))
        {
            tasks.push(task.id);
        }
    }
    Ok(serde_json::json!({
        "records":affected, "artifacts":artifacts, "tasks":tasks, "unresolved":unresolved,
        "rule_links":rule_links, "source_candidates":source_candidates, "truncated":truncated,
        "limitation":"按已登记依赖追溯。仅共用旧来源的候选需核对，未登记的关联需业务审阅",
    }))
}
