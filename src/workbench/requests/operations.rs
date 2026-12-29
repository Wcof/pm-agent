//! 派单创建的幂等操作号：仅对带 operation_id 的 create 生效，旧调用完全不变。
use super::{WorkbenchRequestsInput, clean_target};
use crate::contracts::{StudioError, StudioResult, digest, validate_id};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// 操作号记录与 requests.json 同一文件、同一原子写入；容量独立于 200 条派单上限。
/// 满额后拒绝新的 operation_id 创建，不静默淘汰已记录操作号。
pub(super) const MAX_OPERATIONS: usize = 2000;

pub(super) fn validate(input: &WorkbenchRequestsInput) -> StudioResult<()> {
    let Some(operation_id) = input.operation_id.as_deref() else {
        return Ok(());
    };
    validate_id(operation_id)?;
    if input.action.as_deref().unwrap_or("list") != "create" {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "operation_id 只用于 create",
            "其他动作使用 id / run_id；改变内容或目标请使用新的 operation_id",
        ));
    }
    if input.kind.as_deref() == Some("canvas") {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "画布派单不支持 operation_id",
            "kind=canvas 由 design_requests 创建；只对普通/文档派单使用 operation_id",
        ));
    }
    Ok(())
}

pub(super) fn fingerprint(input: &WorkbenchRequestsInput) -> String {
    content_digest(&json!({
        "kind":input.kind.as_deref().unwrap_or("workbench"),
        "prompt":input.prompt.as_deref().unwrap_or("").trim(),
        "target":clean_target(input.target.clone()),
        "source_plugin":input.source_plugin,
    }))
}

fn content_digest(row: &Value) -> String {
    digest(
        &serde_json::to_vec(&json!({
            "kind":row["kind"], "prompt":row["prompt"],
            "target":row["target"], "source_plugin":row["source_plugin"],
        }))
        .expect("JSON values serialize"),
    )
}

/// 双向核对仍在队列里的派单。终态被裁剪后，回执可单独存在。
pub(super) fn check_log(state: &Value) -> StudioResult<()> {
    let invalid = || {
        StudioError::new(
            "OPERATION_LOG_INVALID",
            "派单与操作回执无法核对，未修改队列",
            "保留原操作号，核对来源和备份，勿重发",
        )
    };
    let entries = state["operations"].as_array().ok_or_else(invalid)?;
    if entries.len() > MAX_OPERATIONS {
        return Err(invalid());
    }
    let mut by_request = HashMap::new();
    let mut ids = HashSet::new();
    for op in entries {
        let id = op["operation_id"].as_str().ok_or_else(invalid)?;
        let request = op["request_id"].as_str().ok_or_else(invalid)?;
        let hash = op["digest"].as_str().ok_or_else(invalid)?;
        if validate_id(id).is_err()
            || validate_id(request).is_err()
            || !op["created_at"].is_u64()
            || hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
            || !ids.insert(id)
            || by_request.insert(request, (id, hash)).is_some()
        {
            return Err(invalid());
        }
    }
    let mut seen = HashSet::new();
    for row in state["requests"].as_array().ok_or_else(invalid)? {
        let key = row["id"].as_str().ok_or_else(invalid)?;
        if !seen.insert(key) {
            return Err(invalid());
        }
        match (by_request.get(key), row.get("operation_id")) {
            (None, None) => continue,
            (Some(&(op, hash)), Some(value))
                if value.as_str() == Some(op) && content_digest(row) == hash =>
            {
                continue;
            }
            _ => return Err(invalid()),
        }
    }
    Ok(())
}

fn entry_index(state: &Value, operation_id: &str) -> Option<usize> {
    state["operations"].as_array().and_then(|items| {
        items
            .iter()
            .position(|item| item["operation_id"].as_str() == Some(operation_id))
    })
}

/// 同号同内容返回原派单（已被裁剪则只返回原编号与 pruned 标记）；同号异内容拒绝。
pub(super) fn replay(
    state: &Value,
    operation_id: &str,
    digest: &str,
) -> StudioResult<Option<Value>> {
    let Some(index) = entry_index(state, operation_id) else {
        return Ok(None);
    };
    let entry = &state["operations"][index];
    if entry["digest"].as_str() != Some(digest) {
        return Err(StudioError::new(
            "OPERATION_CONFLICT",
            operation_id,
            "同一 operation_id 对应不同输入；改变内容或目标请使用新的 operation_id",
        ));
    }
    let request_id = entry["request_id"].as_str().unwrap_or("");
    let existing = state["requests"].as_array().and_then(|items| {
        items
            .iter()
            .find(|item| item["id"].as_str() == Some(request_id))
    });
    if let Some(request) = existing {
        return Ok(Some(json!({"request": request, "replayed": true})));
    }
    Ok(Some(json!({
        "request": null,
        "request_id": request_id,
        "replayed": true,
        "pruned": true,
        "note": "原派单已被历史裁剪，保留原编号供核对；不会重新创建",
    })))
}

pub(super) fn ensure_capacity(state: &Value, operation_id: &str) -> StudioResult<()> {
    if entry_index(state, operation_id).is_some() {
        return Ok(());
    }
    let used = state["operations"].as_array().map_or(0, Vec::len);
    if used >= MAX_OPERATIONS {
        return Err(StudioError::new(
            "OPERATION_LOG_FULL",
            operation_id,
            "操作号记录已达 2000 条上限，保留原操作号核对已有回执，暂停新建，勿改号或省略操作号重发",
        ));
    }
    Ok(())
}

pub(super) fn remember(
    state: &mut Value,
    operation_id: &str,
    digest: &str,
    request_id: &str,
    now: u64,
) {
    if state.get("operations").is_none() {
        state["operations"] = json!([]);
    }
    let items = state["operations"]
        .as_array_mut()
        .expect("validated operation log");
    items.push(json!({
        "operation_id": operation_id,
        "digest": digest,
        "request_id": request_id,
        "created_at": now,
    }));
}
