use crate::contracts::{StudioError, StudioResult, digest};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self},
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// 工作台核心：个人工作台首页、内置/外部插件、人的待办、通知、派单与变更篮。
pub mod mcp_client;
pub mod requests;
pub mod review_cart;

mod home;
mod notifications;
mod plugins;
mod protocol;
mod todos;
mod types;

pub use home::home;
pub use notifications::{message_add, notification_action};
pub use protocol::{plugin_call, plugin_skill_read, plugin_tools, protocol};
pub use todos::{
    install_plugin, plugins, remove_plugin, set_plugin_enabled, todo_create, todo_update,
};
pub use types::{
    WorkbenchEmpty, WorkbenchHomeInput, WorkbenchMessageAddInput, WorkbenchNotificationActionInput,
    WorkbenchPluginCallInput, WorkbenchPluginInstallInput, WorkbenchPluginRemoveInput,
    WorkbenchPluginSkillReadInput, WorkbenchPluginToggleInput, WorkbenchPluginToolsInput,
    WorkbenchTodoCreateInput, WorkbenchTodoUpdateInput,
};

use notifications::{
    apply_notification_state, collect_plugin_snapshot, dedupe_by_key, load_notification_state,
    local_inbox_path, local_todos_path, sort_notifications, sort_tasks, sort_todos, sum_field,
};
use plugins::{
    builtin_plugins, declarative_todos_path, load_disabled, load_plugins, manifest_to_entry,
    plugin_snapshot, process_call, save_disabled,
};
use todos::find_plugin;
use types::{Manifest, McpConfig, PluginEntry, Runtime, plugin_checked_path, validate_plugin_id};

use crate::studio;
use std::sync::atomic::{AtomicU64, Ordering};

const PROTOCOL_VERSION: u32 = 1;
const LATEST_PROTOCOL_VERSION: u32 = 2;
const MAX_PLUGIN_FILES: usize = 100;
const MAX_PLUGIN_BYTES: u64 = 2 * 1024 * 1024;
const MAX_DATA_BYTES: u64 = 4 * 1024 * 1024;
const MAX_HOME_ITEMS: usize = 200;
const PROCESS_TIMEOUT: Duration = Duration::from_secs(3);

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub(super) fn next_id(prefix: &str) -> String {
    let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{seq}", now_ms())
}

pub(super) fn invalid(message: impl Into<String>, action: &str) -> StudioError {
    StudioError::new("INVALID_INPUT", message, action)
}

/// 个人工作台根目录。沿用现有 PM_STUDIO_HOME，便于安装、测试和多个 profile 隔离。
pub fn personal_home() -> StudioResult<PathBuf> {
    if let Some(value) = env::var_os("PM_STUDIO_HOME")
        && !value.is_empty()
    {
        return Ok(PathBuf::from(value));
    }
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            StudioError::new(
                "HOME_UNAVAILABLE",
                "找不到当前用户目录",
                "设置 HOME 或 PM_STUDIO_HOME 后重试",
            )
        })?;
    Ok(PathBuf::from(home).join(".pm-studio"))
}

pub(super) fn workbench_dir() -> StudioResult<PathBuf> {
    Ok(personal_home()?.join("workbench"))
}

pub(super) fn plugins_dir(workbench: &Path) -> PathBuf {
    workbench.join("plugins")
}

pub(super) fn safe_relative(path: &str) -> StudioResult<PathBuf> {
    if path.is_empty() || path.len() > 200 || path.contains(['\\', ':']) || path.starts_with('/') {
        return Err(StudioError::new(
            "PATH_REJECTED",
            path,
            "插件文件使用插件目录内的相对路径",
        ));
    }
    let mut output = PathBuf::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(StudioError::new(
                "PATH_REJECTED",
                path,
                "插件路径不能包含空段或上级目录",
            ));
        }
        output.push(part);
    }
    Ok(output)
}

pub(super) fn read_bounded(path: &Path, limit: u64) -> StudioResult<Vec<u8>> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(StudioError::new(
            "SIZE_LIMIT",
            path.display().to_string(),
            "减小工作台文件或插件数据大小",
        ));
    }
    Ok(fs::read(path)?)
}

pub(super) fn write_atomic(path: &Path, content: &[u8]) -> StudioResult<()> {
    let parent = path.parent().ok_or_else(|| {
        StudioError::new(
            "PATH_REJECTED",
            path.display().to_string(),
            "提供有效父目录",
        )
    })?;
    fs::create_dir_all(parent)?;
    let name = path
        .file_name()
        .ok_or_else(|| StudioError::new("PATH_REJECTED", "文件名为空", "使用普通文件名"))?
        .to_string_lossy();
    let temporary = parent.join(format!(".workbench-write-{name}-{}", next_id("tmp")));
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(content)?;
        file.sync_all()?;
        fs::rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(Into::into)
}

pub(super) fn write_json(path: &Path, value: &Value) -> StudioResult<()> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    write_atomic(path, &bytes)
}

pub(super) fn read_json(path: &Path, limit: u64) -> StudioResult<Value> {
    let bytes = read_bounded(path, limit)?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) fn load_json_or_default(path: &Path, default: Value) -> StudioResult<Value> {
    if !path.exists() {
        return Ok(default);
    }
    read_json(path, MAX_DATA_BYTES)
}

pub(super) fn extract_items(value: &Value) -> Vec<Value> {
    if let Some(array) = value.as_array() {
        return array.clone();
    }
    value
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

pub(super) fn clean_item(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        for key in ["plugin", "key", "read", "archived"] {
            object.remove(key);
        }
    }
    value
}

pub(super) fn load_items_file(path: &Path) -> StudioResult<Vec<Value>> {
    let value = load_json_or_default(path, json!({"schema_version": 1, "items": []}))?;
    Ok(extract_items(&value))
}

pub(super) fn save_items_file(path: &Path, items: &[Value]) -> StudioResult<()> {
    write_json(
        path,
        &json!({"schema_version": 1, "items": items.iter().map(|v| clean_item(v.clone())).collect::<Vec<_>>()}),
    )
}

pub(super) fn item_id(value: &Value, index: usize) -> String {
    value
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty() && id.len() <= 120)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let bytes = serde_json::to_vec(value).unwrap_or_default();
            format!("item-{}-{}", &digest(&bytes)[..12], index)
        })
}

pub(super) fn text_field(value: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .unwrap_or_default()
        .trim()
        .to_owned()
}

pub(super) fn normalize_todo(value: &Value, plugin: &str, index: usize) -> Option<Value> {
    let title = text_field(value, &["title", "content", "text"]);
    if title.is_empty() || title.len() > 500 {
        return None;
    }
    let id = item_id(value, index);
    let raw_status = text_field(value, &["status"]);
    let status = match raw_status.as_str() {
        "done" | "completed" | "complete" => "done",
        "snoozed" | "snooze" | "later" => "snoozed",
        _ => "open",
    };
    let priority = match text_field(value, &["priority"]).as_str() {
        "high" | "p1" | "urgent" => "high",
        "low" | "p3" => "low",
        _ => "normal",
    };
    let notes = text_field(value, &["notes", "note", "description"]);
    let due = value
        .get("due")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 80)
        .map(str::to_owned);
    let source_ref = value
        .get("source_ref")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let created_at = value
        .get("created_at")
        .and_then(Value::as_u64)
        .unwrap_or_else(now_ms);
    let updated_at = value
        .get("updated_at")
        .and_then(Value::as_u64)
        .unwrap_or(created_at);
    let completed_at = value
        .get("completed_at")
        .and_then(Value::as_u64)
        .or_else(|| (status == "done").then_some(updated_at));
    Some(json!({
        "id": id,
        "key": format!("{plugin}:{id}"),
        "plugin": plugin,
        "title": title,
        "notes": notes,
        "status": status,
        "due": due,
        "priority": priority,
        "source_ref": source_ref,
        "created_at": created_at,
        "updated_at": updated_at,
        "completed_at": completed_at,
        "human": true,
    }))
}

pub(super) fn normalize_notification(value: &Value, plugin: &str, index: usize) -> Option<Value> {
    let title = text_field(value, &["title", "subject", "text"]);
    if title.is_empty() || title.len() > 500 {
        return None;
    }
    let id = item_id(value, index);
    let summary = text_field(value, &["summary", "body", "description"]);
    let kind = {
        let kind = text_field(value, &["kind", "type"]);
        if kind.is_empty() {
            "message".to_owned()
        } else {
            kind
        }
    };
    let severity = {
        let severity = text_field(value, &["severity", "level"]);
        if severity.is_empty() {
            "info".to_owned()
        } else {
            severity
        }
    };
    let mut source = text_field(value, &["source", "project_name"]);
    if source.is_empty() {
        source = plugin.to_owned();
    }
    let link = value.get("link").and_then(Value::as_str).map(str::to_owned);
    let route = value.get("route").filter(|v| v.is_object()).cloned();
    let time = value
        .get("time")
        .or_else(|| value.get("created_at"))
        .and_then(Value::as_u64)
        .unwrap_or_else(now_ms);
    Some(json!({
        "id": id,
        "key": format!("{plugin}:{id}"),
        "plugin": plugin,
        "title": title,
        "summary": summary,
        "kind": kind,
        "severity": severity,
        "source": source,
        "link": link,
        "route": route,
        "time": time,
        "read": false,
        "archived": false,
    }))
}

pub(super) fn normalize_external_task(value: &Value, plugin: &str, index: usize) -> Option<Value> {
    let title = text_field(value, &["title", "goal", "name"]);
    if title.is_empty() || title.len() > 500 {
        return None;
    }
    let id = item_id(value, index);
    let status = {
        let status = text_field(value, &["status"]);
        if status.is_empty() {
            "running".to_owned()
        } else {
            status
        }
    };
    let needs_action = value
        .get("needs_action")
        .and_then(Value::as_bool)
        .unwrap_or(matches!(
            status.as_str(),
            "waiting_input" | "waiting_capability" | "blocked" | "failed"
        ));
    Some(json!({
        "id": id,
        "key": format!("{plugin}:{id}"),
        "plugin": plugin,
        "title": title,
        "goal": text_field(value, &["goal", "title"]),
        "status": status,
        "stage": text_field(value, &["stage"]),
        "project": text_field(value, &["project"]),
        "project_name": text_field(value, &["project_name"]),
        "next_action": text_field(value, &["next_action", "summary"]),
        "updated": value.get("updated").and_then(Value::as_u64).unwrap_or_else(now_ms),
        "needs_action": needs_action,
        "agent": true,
        "route": value.get("route").filter(|v| v.is_object()).cloned(),
    }))
}

pub(super) fn normalize_metric(value: &Value, plugin: &str, index: usize) -> Option<Value> {
    let key = {
        let key = text_field(value, &["key", "id", "name"]);
        if key.is_empty() {
            format!("metric-{index}")
        } else {
            key
        }
    };
    let label = {
        let label = text_field(value, &["label", "title"]);
        if label.is_empty() { key.clone() } else { label }
    };
    let raw = value.get("value").cloned().unwrap_or(Value::Null);
    if raw.is_null() || raw.is_array() || raw.is_object() {
        return None;
    }
    Some(json!({
        "key": format!("{plugin}:{key}"),
        "plugin": plugin,
        "label": label,
        "value": raw,
        "unit": text_field(value, &["unit"]),
        "detail": text_field(value, &["detail", "description"]),
        "tone": text_field(value, &["tone"]),
        "link": value.get("link").cloned().unwrap_or(Value::Null),
    }))
}

pub(super) fn normalize_custom_cards(value: &Value, plugin: &str) -> Vec<Value> {
    let cards = if let Some(array) = value.as_array() {
        array.clone()
    } else {
        value
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    cards
        .into_iter()
        .filter_map(|card| {
            let title = text_field(&card, &["title", "label"]);
            if title.is_empty() {
                return None;
            }
            let id = {
                let id = text_field(&card, &["id"]);
                if id.is_empty() {
                    format!("card-{}", &digest(title.as_bytes())[..8])
                } else {
                    id
                }
            };
            let items = card
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|item| {
                    let title = text_field(&item, &["title", "label", "text"]);
                    (!title.is_empty()).then(|| {
                        json!({
                            "title": title,
                            "summary": text_field(&item, &["summary", "description"]),
                            "badge": text_field(&item, &["badge", "status"]),
                            "link": item.get("link").cloned().unwrap_or(Value::Null),
                        })
                    })
                })
                .collect::<Vec<_>>();
            Some(json!({
                "id": format!("{plugin}:{id}"),
                "plugin": plugin,
                "title": title,
                "kind": "list",
                "items": items,
            }))
        })
        .collect()
}
