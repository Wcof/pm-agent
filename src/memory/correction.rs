//! v5.2 DSH-07：项目内纠正记录、稳定关联检索与四态生命周期。

use super::*;
use std::collections::{BTreeMap, BTreeSet};

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// 已保存 / 已采用 / 已撤销（替代）/ 已复验。
pub fn retro_state_label(status: RecordStatus) -> &'static str {
    match status {
        RecordStatus::Proposed => "已保存",
        RecordStatus::Accepted => "已采用",
        RecordStatus::Superseded => "已撤销",
    }
}

fn commit_records(
    workspace: &Workspace,
    operation_id: &str,
    reason: &str,
    proposed: Vec<KnowledgeRecord>,
) -> StudioResult<crate::contracts::CommitReceipt> {
    let changes = prepare_records(workspace, proposed)?;
    let change = crate::contracts::ChangeSet {
        operation_id: operation_id.into(),
        expected_revision: workspace.snapshot()?.revision,
        reason: reason.into(),
        changes,
    };
    workspace.prepare(&change)?;
    workspace.commit(change)
}

fn passing_evidence(workspace: &Workspace, reason: &str) -> bool {
    let tokens: Vec<&str> = reason
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == ':' || c == '-' || c == '_'))
        .filter(|word| word.starts_with("artifact:") || word.starts_with("case:"))
        .collect();
    for token in tokens {
        let target = token
            .strip_prefix("artifact:")
            .or_else(|| token.strip_prefix("case:"))
            .unwrap_or("");
        let owner = if token.starts_with("artifact:") {
            crate::delivery::read_manifest(workspace, target)
                .ok()
                .map(|_| target.to_owned())
        } else {
            workspace
                .files(&workspace.data_path("manifests"))
                .ok()
                .and_then(|paths| {
                    paths.into_iter().find_map(|path| {
                        let text = workspace.read(&path).ok()?;
                        let manifest: crate::delivery::ArtifactManifest =
                            serde_json::from_str(&text).ok()?;
                        manifest
                            .verification_cases
                            .iter()
                            .any(|case| case.id == target)
                            .then_some(manifest.id)
                    })
                })
        };
        if owner.as_deref().is_some_and(|owner| {
            crate::delivery::status(workspace, owner).is_ok_and(|v| v["passed"] == true)
        }) {
            return true;
        }
    }
    false
}

/// 验收复盘回流（v5.2 DSH-07）：把用户在工作台提交的反馈记为候选纠正。
/// 来源是本次用户反馈本身（user_statement，captured_at 取当前时刻）；同文同对象去重，
/// 已撤销或被替代的记录不会因重复提交而重新生效。候选不等于已采用。
pub fn retro_record(
    root: &std::path::Path,
    title: &str,
    body: &str,
) -> StudioResult<serde_json::Value> {
    retro_record_linked(root, title, body, None)
}

/// 同上，并按稳定关系把纠正绑定到 target（功能 / 规则 / 产物 ID）。
pub fn retro_record_linked(
    root: &std::path::Path,
    title: &str,
    body: &str,
    target: Option<&str>,
) -> StudioResult<serde_json::Value> {
    let workspace = Workspace::open(root)?;
    let title = title.trim();
    let body = body.trim();
    if title.is_empty() || body.is_empty() {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "复盘标题和内容不能为空",
            "填写这次的真实反馈或失败用例",
        ));
    }
    let inventory = records(&workspace)?;
    let target = target.map(str::trim).filter(|value| !value.is_empty());
    let fingerprint = digest(format!("{title}\n{body}\n{}", target.unwrap_or("")).as_bytes());
    let id = format!("retro-{}", &fingerprint[..12]);
    if let Some(hit) = inventory.get(&id) {
        return Ok(serde_json::json!({
            "id": id, "title": title, "status": hit.record.status, "exists": true,
            "state": retro_state_label(hit.record.status)
        }));
    }
    let captured_ms = now_ms();
    let source_id = format!("retro-source-{}", &fingerprint[..12]);
    let mut proposed = Vec::new();
    if !inventory.contains_key(&source_id) {
        proposed.push(KnowledgeRecord {
            schema_version: 1,
            id: source_id.clone(),
            title: format!("验收复盘反馈：{title}"),
            kind: RecordKind::Source,
            status: RecordStatus::Accepted,
            source_refs: Vec::new(),
            relations: Vec::new(),
            rationale: "用户在工作台验收复盘提交的原始反馈".into(),
            revisit_when: None,
            source: Some(SourceMetadata {
                kind: SourceKind::UserStatement,
                locator: format!("pm-studio://workbench/retro/{id}"),
                captured_at: format!("epoch_ms:{captured_ms}"),
                published_at: None,
                access_status: AccessStatus::Obtained,
            }),
            body: body.to_owned(),
            domain: None,
            assets: Vec::new(),
            template: None,
            decision_card: None,
        });
    }
    let mut relations = vec![Relation {
        kind: RelationKind::DerivedFrom,
        target: source_id.clone(),
    }];
    if let Some(target) = target {
        relations.push(Relation {
            kind: RelationKind::References,
            target: target.to_owned(),
        });
    }
    proposed.push(KnowledgeRecord {
        schema_version: 1,
        id: id.clone(),
        title: title.to_owned(),
        kind: RecordKind::Constraint,
        status: RecordStatus::Proposed,
        source_refs: vec![source_id.clone()],
        relations,
        rationale: "工作台验收复盘反馈：候选纠正（已保存，不等于已采用）".into(),
        revisit_when: None,
        source: None,
        body: body.to_owned(),
        domain: None,
        assets: Vec::new(),
        template: None,
        decision_card: None,
    });
    let receipt = commit_records(
        &workspace,
        &format!("retro-record-{}", &digest(id.as_bytes())[..12]),
        "工作台验收复盘反馈：保存候选纠正",
        proposed,
    )?;
    Ok(serde_json::json!({
        "id": id, "title": title, "status": "proposed", "exists": false,
        "source_ref": source_id, "revision": receipt.revision, "state": "已保存",
        "target": target
    }))
}

/// 纠正记录状态迁移：adopt（已采用）/ verify（当前通过复验证据→已复验）/
/// revoke（已撤销）/ supersede（已替代）。撤销与替代保留历史事件且不重新生效。
pub fn retro_transition(
    root: &std::path::Path,
    id: &str,
    action: &str,
    reason: &str,
) -> StudioResult<serde_json::Value> {
    let workspace = Workspace::open(root)?;
    let inventory = records(&workspace)?;
    let hit = inventory
        .get(id)
        .filter(|hit| hit.id.starts_with("retro-") && !hit.id.starts_with("retro-event-"))
        .ok_or_else(|| StudioError::new("UNKNOWN_CORRECTION", id, "核对复盘纠正 ID"))?;
    if !matches!(action, "adopt" | "verify" | "revoke" | "supersede") {
        return Err(StudioError::new(
            "INVALID_INPUT",
            format!("不支持的纠正状态迁移：{action}"),
            "使用 adopt / verify / revoke / supersede",
        ));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "纠正状态变更必须写明依据",
            "填写真实用户认可、复验证据或撤销理由",
        ));
    }
    if hit.record.status == RecordStatus::Superseded {
        return Ok(serde_json::json!({
            "id": id, "state": "已撤销", "exists": true, "changed": false
        }));
    }
    if action == "verify" && !passing_evidence(&workspace, reason) {
        return Err(StudioError::new(
            "CORRECTION_EVIDENCE_INVALID",
            id,
            "verify 必须引用当前通过复验的 artifact:<id> 或 case:<id>",
        ));
    }
    let state = match action {
        "revoke" => "已撤销",
        "supersede" => "已替代",
        "verify" => "已复验",
        _ => "已采用",
    };
    let mut record = hit.record.clone();
    record.status = if matches!(action, "revoke" | "supersede") {
        RecordStatus::Superseded
    } else {
        RecordStatus::Accepted
    };
    if matches!(action, "revoke" | "supersede") {
        record.revisit_when = Some(format!("已{state}：{reason}"));
    }
    let digest_id = digest(format!("{id}\n{action}\n{reason}").as_bytes());
    let event_id = format!("retro-event-{}", &digest_id[..12]);
    let mut proposed = vec![record];
    if !inventory.contains_key(&event_id) {
        proposed.push(KnowledgeRecord {
            schema_version: 1,
            id: event_id.clone(),
            title: format!("复盘纠正{state}：{id}"),
            kind: RecordKind::Source,
            status: RecordStatus::Accepted,
            source_refs: vec![id.to_owned()],
            relations: vec![Relation {
                kind: RelationKind::DerivedFrom,
                target: id.to_owned(),
            }],
            rationale: reason.to_owned(),
            revisit_when: None,
            source: Some(SourceMetadata {
                kind: SourceKind::UserStatement,
                locator: format!("pm-studio://workbench/retro/{id}/{action}"),
                captured_at: format!("epoch_ms:{}", now_ms()),
                published_at: None,
                access_status: AccessStatus::Obtained,
            }),
            body: reason.to_owned(),
            domain: None,
            assets: Vec::new(),
            template: None,
            decision_card: None,
        });
    }
    let receipt = commit_records(
        &workspace,
        &format!("retro-{}-{id}-{}", action, &digest_id[..8]),
        &format!("复盘纠正{state}"),
        proposed,
    )?;
    Ok(serde_json::json!({
        "id": id, "state": state, "changed": true,
        "event_id": event_id, "revision": receipt.revision
    }))
}

/// 替代旧纠正：旧记录标为已替代并保留历史，新记录以 Supersedes 关系指向旧记录。
pub fn retro_supersede(
    root: &std::path::Path,
    old_id: &str,
    title: &str,
    body: &str,
    target: Option<&str>,
) -> StudioResult<serde_json::Value> {
    let transition =
        retro_transition(root, old_id, "supersede", &format!("由新纠正替代：{title}"))?;
    let created = retro_record_linked(root, title, body, target)?;
    let new_id = created["id"].as_str().unwrap_or("").to_owned();
    let workspace = Workspace::open(root)?;
    if let Some(hit) = records(&workspace)?.get(&new_id) {
        let mut record = hit.record.clone();
        if !record
            .relations
            .iter()
            .any(|relation| relation.kind == RelationKind::References && relation.target == old_id)
        {
            record.relations.push(Relation {
                kind: RelationKind::References,
                target: old_id.to_owned(),
            });
            commit_records(
                &workspace,
                &format!("retro-supersede-link-{}", &digest(new_id.as_bytes())[..10]),
                "记录复盘纠正替代关系",
                vec![record],
            )?;
        }
    }
    Ok(serde_json::json!({
        "old_id": old_id, "id": new_id, "state": "已保存",
        "transition": transition, "created": created
    }))
}

/// 四态与历史的可读投影：已保存 / 已命中 / 已采用 / 已复验 / 已撤销。
pub fn correction_states(workspace: &Workspace) -> BTreeMap<String, String> {
    let inventory = match records(workspace) {
        Ok(items) => items,
        Err(_) => return BTreeMap::new(),
    };
    let verified: BTreeSet<String> = inventory
        .values()
        .filter(|hit| hit.id.starts_with("retro-event-") && hit.record.title.contains("已复验"))
        .filter_map(|hit| {
            hit.record
                .relations
                .iter()
                .find(|relation| relation.kind == RelationKind::DerivedFrom)
                .map(|relation| relation.target.clone())
        })
        .collect();
    inventory
        .into_iter()
        .filter(|(id, _)| id.starts_with("retro-") && !id.starts_with("retro-event-"))
        .filter(|(_, hit)| hit.record.kind == RecordKind::Constraint)
        .map(|(id, hit)| {
            let state = if hit.record.status == RecordStatus::Accepted && verified.contains(&id) {
                "已复验"
            } else {
                retro_state_label(hit.record.status)
            };
            (id, state.to_owned())
        })
        .collect()
}

/// v5.2 DSH-07：按稳定 relation 找关联纠正（不以词面相似自动合并不同业务）。
pub fn linked_corrections(
    workspace: &Workspace,
    seeds: &[String],
) -> StudioResult<Vec<ContextHit>> {
    if seeds.is_empty() {
        return Ok(Vec::new());
    }
    let inventory = records(workspace)?;
    Ok(inventory
        .into_values()
        .filter(|hit| hit.id.starts_with("retro-"))
        .filter(|hit| hit.record.status != RecordStatus::Superseded)
        .filter(|hit| {
            hit.record
                .relations
                .iter()
                .any(|relation| seeds.iter().any(|seed| seed == &relation.target))
                || hit
                    .record
                    .source_refs
                    .iter()
                    .any(|source| seeds.iter().any(|seed| seed == source))
        })
        .collect())
}

/// 把按稳定关系命中的纠正补入本轮 context（关键词只做补充发现）。
pub fn attach_linked_corrections(
    workspace: &Workspace,
    context: &mut ContextBundle,
    hits: &mut Vec<String>,
) -> StudioResult<()> {
    for hit in linked_corrections(workspace, hits)? {
        if !hits.contains(&hit.id) {
            hits.push(hit.id.clone());
            context.hits.push(hit);
        }
    }
    Ok(())
}
