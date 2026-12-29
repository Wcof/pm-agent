//! v4.2 WP5：Studio 本地人工验收签收（human_signoff）。
//!
//! 这是人在本地工作台里的决定，不是 MCP 工具，也不改变 M4 机器验证状态；
//! 它使用独立 `pm/signoffs/<artifact_id>.json` 文件，并绑定签名时的产物摘要。

use crate::{
    contracts::{ChangeSet, FileChange, StudioError, StudioResult, digest, validate_id},
    delivery::ArtifactManifest,
    workspace::Workspace,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignoffInput {
    pub artifact_id: String,
    /// artifact | check:<name> | rule:<id>
    pub scope: String,
    /// approved | rejected
    pub decision: String,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub request_id: Option<String>,
    /// 阅读该产物时看到的登记摘要；缺一不可，不能用提交时的 manifest 补填。
    #[serde(default, alias = "artifact_digest")]
    pub expected_artifact_digest: Option<String>,
    #[serde(default, alias = "verification_digest")]
    pub expected_verification_digest: Option<String>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn signoff_path(workspace: &Workspace, artifact_id: &str) -> String {
    workspace.data_path(&format!("signoffs/{artifact_id}.json"))
}

fn validate_scope(scope: &str) -> StudioResult<()> {
    let valid = scope == "artifact"
        || (scope.starts_with("check:") && scope.len() > "check:".len())
        || (scope.starts_with("rule:") && scope.len() > "rule:".len());
    if !valid || scope.len() > 200 {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "scope 必须是 artifact、check:<name> 或 rule:<id>",
            "使用 artifact | check:visual | check:business_review | rule:R01 等合法签收范围",
        ));
    }
    Ok(())
}

fn ensure_record(mut value: Value, artifact_id: &str) -> Value {
    if !value.is_object() {
        value = json!({});
    }
    let object = value.as_object_mut().expect("object");
    object.entry("schema_version").or_insert_with(|| json!(1));
    object
        .entry("artifact_id")
        .or_insert_with(|| json!(artifact_id));
    object.entry("artifact_digest").or_insert_with(|| json!(""));
    object
        .entry("verification_digest")
        .or_insert_with(|| json!(""));
    object.entry("overall").or_insert(Value::Null);
    object.entry("items").or_insert_with(|| json!([]));
    object.entry("history").or_insert_with(|| json!([]));
    value
}

/// 本地 UI 专用写入：同 scope 覆盖为最新决定，完整历史留在 history。
pub fn apply(root: &std::path::Path, input: &SignoffInput) -> StudioResult<Value> {
    apply_at_revision(root, input, None)
}

/// 独立宿主的人类签收与本地 UI 共用事务，并核对阅读时的项目修订。
pub(crate) fn apply_at_revision(
    root: &std::path::Path,
    input: &SignoffInput,
    expected_revision: Option<&str>,
) -> StudioResult<Value> {
    validate_id(&input.artifact_id)?;
    validate_scope(&input.scope)?;
    if !matches!(input.decision.as_str(), "approved" | "rejected") {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "decision 必须是 approved 或 rejected",
            "通过填 approved，打回填 rejected",
        ));
    }
    let comment = input.comment.trim();
    if input.decision == "rejected" && comment.is_empty() {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "打回修改必须填写验收意见",
            "写明具体打回原因后再提交，便于自动生成针对性的修复派单",
        ));
    }

    let workspace = Workspace::open(root)?;
    // v5.2 DSH 03 补正：在任何读取/证据校验前取得的修订就是提交修订。若阅读后
    // 有并发写入，Workspace::commit 的 expected_revision 校验会拒绝旧请求，不能
    // 在底部重新取一个新 revision 把旧内容重交。
    let revision = workspace.snapshot()?.revision;
    if expected_revision.is_some_and(|expected| expected != revision) {
        return Err(StudioError::new(
            "REVISION_CONFLICT",
            &input.artifact_id,
            "待签收内容已变化，重新阅读后再签收",
        ));
    }
    let manifest = crate::delivery::read_manifest(&workspace, &input.artifact_id)?;
    let expected_artifact = input
        .expected_artifact_digest
        .as_deref()
        .map(str::trim)
        .ok_or_else(|| {
            StudioError::new(
                "SIGNOFF_VERSION_REQUIRED",
                input.artifact_id.clone(),
                "签收请求需带阅读时的产物与验证契约摘要；刷新验收页后重新核对再签收",
            )
        })?;
    let expected_verification = input
        .expected_verification_digest
        .as_deref()
        .map(str::trim)
        .ok_or_else(|| {
            StudioError::new(
                "SIGNOFF_VERSION_REQUIRED",
                input.artifact_id.clone(),
                "签收请求需带阅读时的产物与验证契约摘要；刷新验收页后重新核对再签收",
            )
        })?;
    if expected_artifact != manifest.artifact_digest
        || expected_verification != manifest.verification_digest
    {
        return Err(StudioError::new(
            "SIGNOFF_VERSION_CONFLICT",
            input.artifact_id.clone(),
            "你看到的版本已更新；刷新验收页对比变化后再签收，旧请求不能签新版本",
        ));
    }
    // 有验收契约的当前登记必须与磁盘和输入一致；无 verification_cases 的旧/合成登记
    // 只做摘要比对（旧项目和最小夹具不被追溯阻断）。
    if !manifest.verification_digest.is_empty() {
        let current = crate::delivery::status(&workspace, &input.artifact_id)?;
        let verification_issues = current["verification_issues"]
            .as_array()
            .is_some_and(|issues| !issues.is_empty());
        if current["current"].as_bool() != Some(true) || verification_issues {
            return Err(StudioError::new(
                "SIGNOFF_VERSION_CONFLICT",
                input.artifact_id.clone(),
                "登记后的原稿、来源或验收证据已变化；刷新验收页对比变化并重新登记后再签收",
            ));
        }
    }
    let path = signoff_path(&workspace, &input.artifact_id);
    let existing = if workspace.exists(&path)? {
        serde_json::from_str(&workspace.read(&path)?).unwrap_or_else(|_| json!({}))
    } else {
        json!({})
    };
    let mut record = ensure_record(existing, &input.artifact_id);
    let at = now_ms();
    let entry = json!({
        "scope": input.scope,
        "decision": input.decision,
        "comment": comment,
        "request_id": input.request_id,
        "at": at,
        "registration":manifest.registration,
        "artifact_digest": manifest.artifact_digest,
        "verification_digest": manifest.verification_digest,
    });
    if input.scope == "artifact" {
        record["overall"] = entry.clone();
    } else {
        let items = record["items"].as_array_mut().expect("items array");
        items.retain(|item| item["scope"].as_str() != Some(input.scope.as_str()));
        items.push(entry.clone());
    }
    if let Some(history) = record["history"].as_array_mut() {
        history.push(entry);
        if history.len() > 500 {
            let overflow = history.len() - 500;
            history.drain(0..overflow);
        }
    }
    record["schema_version"] = json!(1);
    record["artifact_id"] = json!(input.artifact_id);
    record["artifact_digest"] = json!(manifest.artifact_digest);
    record["verification_digest"] = json!(manifest.verification_digest);
    record["updated_at"] = json!(at);

    let content = serde_json::to_string_pretty(&record)? + "\n";
    let change = ChangeSet {
        operation_id: format!(
            "artifact-signoff-{}",
            &digest(
                format!(
                    "{}:{}:{}:{revision}",
                    input.artifact_id, input.scope, input.decision
                )
                .as_bytes()
            )[..20]
        ),
        expected_revision: revision,
        reason: "Studio 本地人工验收签收".into(),
        changes: vec![FileChange {
            path,
            content,
            encoding: None,
            deleted: false,
        }],
    };
    workspace.prepare(&change)?;
    let receipt = workspace.commit(change)?;
    Ok(json!({
        "artifact_id": input.artifact_id,
        "scope": input.scope,
        "decision": input.decision,
        "revision": receipt.revision,
    }))
}

fn mark_stale(mut entry: Value, manifest: &ArtifactManifest, changed: bool) -> Value {
    if entry.is_object() {
        let current_verification = manifest.verification_digest.as_str();
        let artifact_stale =
            changed || entry["artifact_digest"].as_str() != Some(manifest.artifact_digest.as_str());
        let registration_stale = entry["registration"].as_str() != manifest.registration.as_deref();
        let verification_stale = entry["verification_digest"]
            .as_str()
            .is_some_and(|value| !value.is_empty() && value != current_verification);
        let stale = artifact_stale || verification_stale || registration_stale;
        entry["stale"] = json!(stale);
        let mut reasons = Vec::new();
        if registration_stale {
            reasons.push("registration");
        }
        if artifact_stale {
            reasons.push("artifact_digest");
        }
        if verification_stale {
            reasons.push("verification_digest");
        }
        entry["stale_reasons"] = json!(reasons);
    }
    entry
}

/// 供 `studio.rs artifact()` 附加：缺失返回空结构；每项按自身签名时摘要判 stale。
pub fn view(workspace: &Workspace, manifest: &ArtifactManifest) -> StudioResult<Value> {
    view_with_current(workspace, manifest, || {
        crate::delivery::status(workspace, &manifest.id).is_ok_and(|v| v["current"] == true)
    })
}

/// 仅供只读投影复用本次读取的验收结果。签收写入仍独立检查当前版本。
pub(crate) fn view_with_current(
    workspace: &Workspace,
    manifest: &ArtifactManifest,
    current: impl FnOnce() -> bool,
) -> StudioResult<Value> {
    let path = signoff_path(workspace, &manifest.id);
    if !workspace.exists(&path)? {
        return Ok(json!({
            "schema_version": 1,
            "exists": false,
            "stale": false,
            "overall": null,
            "items": [],
            "history": []
        }));
    }
    let stored: Value = serde_json::from_str(&workspace.read(&path)?)?;
    let changed = !manifest.verification_digest.is_empty() && !current();
    let overall = match stored.get("overall") {
        Some(value) if !value.is_null() => mark_stale(value.clone(), manifest, changed),
        _ => Value::Null,
    };
    let mut stale = overall
        .get("stale")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let items: Vec<Value> = stored["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|entry| {
            let marked = mark_stale(entry, manifest, changed);
            stale |= marked["stale"].as_bool().unwrap_or(false);
            marked
        })
        .collect();
    let history: Vec<Value> = stored["history"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|entry| mark_stale(entry, manifest, changed))
        .collect();
    let stale_reason = if stale {
        Some(
            if overall["stale"].as_bool() == Some(true) || items.iter().any(|i| i["stale"] == true)
            {
                "签名时的产物或验证契约与当前登记不一致，请刷新对比后重新签收"
            } else {
                "签收时的摘要与当前登记不一致"
            },
        )
    } else {
        None
    };
    Ok(json!({
        "schema_version": 1,
        "exists": true,
        "artifact_id": manifest.id,
        "artifact_digest": stored["artifact_digest"],
        "verification_digest": stored["verification_digest"],
        "updated_at": stored["updated_at"],
        "stale": stale,
        "stale_reason": stale_reason,
        "overall": overall,
        "items": items,
        "history": history,
    }))
}
