//! 项目读取和本机授权分别处理。普通检索和阅读不创建本机状态。
use super::*;
use crate::api::types::{ChangesInput, ContextReadInput, SearchInput};

pub(super) fn search(ws: Workspace, input: SearchInput) -> StudioResult<Value> {
    let mut result = memory::retrieval::project(
        &ws,
        &input.query,
        input.limit,
        input.budget,
        &[],
        input.include_history,
    )?;
    if input.include_personal {
        let root = ws.root().to_owned();
        drop(ws);
        memory::retrieval::supplement(&root, &input.query, input.limit, input.budget, &mut result);
    }
    Ok(serde_json::to_value(result)?)
}

pub(super) fn read(ws: Workspace, input: ContextReadInput) -> StudioResult<Value> {
    if input.id.starts_with("personal-") {
        let root = ws.root().to_owned();
        drop(ws);
        return memory::provenance::read(&root, &input.id);
    }
    let records = memory::records(&ws)?;
    let hit = records.get(&input.id).ok_or_else(|| {
        StudioError::new(
            "RECORD_NOT_FOUND",
            input.id,
            "先用 context_search 查询可用记录",
        )
    })?;
    let mut response = serde_json::to_value(hit)?;
    response["basis"] =
        workflow::source_basis(hit, memory::invalidated(&records).contains(hit.id.as_str()));
    if let Some(state) = memory::provenance::status(&ws, hit, input.check_original) {
        response["original_check"] = json!(state);
    }
    Ok(response)
}

pub(super) fn adopt(root: &Path, input: ChangesInput) -> StudioResult<Value> {
    if input.auto_apply != Some(true)
        || !input.records.is_empty()
        || !input.artifacts.is_empty()
        || !input.modules.is_empty()
        || input.apply_id.is_some()
        || input.reason.trim().is_empty()
    {
        return Err(StudioError::new(
            "INVALID_ADOPTION",
            "摘录需单独采纳",
            "提供采纳理由并指定 auto_apply，不能混合其他写入",
        ));
    }
    let fingerprint = digest(&serde_json::to_vec(&("adoption", &input))?);
    let mut ws = Workspace::open(root)?;
    let previous = ws.begin_operation(
        &input.operation_id,
        fingerprint.clone(),
        &input.expected_revision,
    )?;
    drop(ws);
    let receipt = if let Some(receipt) = previous {
        receipt
    } else {
        let candidate =
            memory::provenance::prepare(root, input.adoption.as_ref().expect("adoption request"))?;
        let mut ws = Workspace::open(root)?;
        if let Some(receipt) =
            ws.begin_operation(&input.operation_id, fingerprint, &input.expected_revision)?
        {
            receipt
        } else {
            let changes = candidate.changes(&ws)?;
            let _lease = candidate.confirm(&ws)?;
            ws.commit(ChangeSet {
                operation_id: input.operation_id,
                expected_revision: input.expected_revision,
                changes,
                reason: "采纳已获分享许可的项目依据".into(),
            })?
        }
    };
    Ok(
        json!({"applied":true,"receipt":receipt,"revision":receipt.revision,"structure_warnings":[]}),
    )
}
