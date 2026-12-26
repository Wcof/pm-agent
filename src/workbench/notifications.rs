use super::*;
use crate::contracts::{StudioError, StudioResult};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

pub(super) fn apply_notification_state(mut item: Value, state: &Value) -> Option<Value> {
    let key = item.get("key")?.as_str()?.to_owned();
    let saved = state.get(&key);
    let read = saved
        .and_then(|value| value.get("read"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let archived = saved
        .and_then(|value| value.get("archived"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if archived {
        return None;
    }
    if let Some(object) = item.as_object_mut() {
        object.insert("read".into(), Value::Bool(read));
        object.insert("archived".into(), Value::Bool(false));
    }
    Some(item)
}

pub(super) fn notification_state_path(workbench: &Path) -> PathBuf {
    workbench.join("notification-state.json")
}

pub(super) fn load_notification_state(workbench: &Path) -> StudioResult<Value> {
    let value = load_json_or_default(
        &notification_state_path(workbench),
        json!({"schema_version": 1, "items": {}}),
    )?;
    Ok(value.get("items").cloned().unwrap_or_else(|| json!({})))
}

pub(super) fn save_notification_state(workbench: &Path, items: &Value) -> StudioResult<()> {
    write_json(
        &notification_state_path(workbench),
        &json!({"schema_version": 1, "items": items}),
    )
}

pub(super) fn local_todos_path(workbench: &Path) -> PathBuf {
    workbench.join("local-todos.json")
}

pub(super) fn local_inbox_path(workbench: &Path) -> PathBuf {
    workbench.join("local-inbox.json")
}

pub(super) fn sum_field(items: &[Value], field: &str) -> u64 {
    items
        .iter()
        .filter_map(|item| item.get(field).and_then(Value::as_u64))
        .sum()
}

pub(super) fn sort_todos(items: &mut [Value]) {
    items.sort_by(|a, b| {
        let open_a = a.get("status").and_then(Value::as_str) != Some("done");
        let open_b = b.get("status").and_then(Value::as_str) != Some("done");
        open_b.cmp(&open_a).then_with(|| {
            b.get("updated_at")
                .and_then(Value::as_u64)
                .cmp(&a.get("updated_at").and_then(Value::as_u64))
        })
    });
}

pub(super) fn sort_notifications(items: &mut [Value]) {
    items.sort_by(|a, b| {
        let unread_a = !a.get("read").and_then(Value::as_bool).unwrap_or(false);
        let unread_b = !b.get("read").and_then(Value::as_bool).unwrap_or(false);
        unread_b.cmp(&unread_a).then_with(|| {
            b.get("time")
                .and_then(Value::as_u64)
                .cmp(&a.get("time").and_then(Value::as_u64))
        })
    });
}

pub(super) fn sort_tasks(items: &mut [Value]) {
    items.sort_by(|a, b| {
        let action_a = a
            .get("needs_action")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let action_b = b
            .get("needs_action")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        action_b.cmp(&action_a).then_with(|| {
            b.get("updated")
                .and_then(Value::as_u64)
                .cmp(&a.get("updated").and_then(Value::as_u64))
        })
    });
}

pub(super) fn dedupe_by_key(items: Vec<Value>) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    items
        .into_iter()
        .filter(|item| {
            item.get("key")
                .and_then(Value::as_str)
                .map(|key| seen.insert(key.to_owned()))
                .unwrap_or(true)
        })
        .collect()
}

pub(super) fn collect_plugin_snapshot(
    plugin: &PluginEntry,
    notifications: &mut Vec<Value>,
    todos: &mut Vec<Value>,
    tasks: &mut Vec<Value>,
    metrics: &mut Vec<Value>,
    custom_cards: &mut Vec<Value>,
    warnings: &mut Vec<String>,
) {
    match plugin_snapshot(plugin) {
        Ok(snapshot) => {
            let add = |key: &str,
                       target: &mut Vec<Value>,
                       normalizer: fn(&Value, &str, usize) -> Option<Value>,
                       warnings: &mut Vec<String>| {
                if !plugin.supports(key) {
                    return;
                }
                let items = snapshot
                    .get(key)
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                for (index, item) in items.iter().enumerate() {
                    match normalizer(item, &plugin.id, index) {
                        Some(value) => target.push(value),
                        None => warnings.push(format!(
                            "插件 {} 的 {key} 第 {} 项无效，已跳过",
                            plugin.id,
                            index + 1
                        )),
                    }
                }
            };
            add("todos", todos, normalize_todo, warnings);
            add(
                "notifications",
                notifications,
                normalize_notification,
                warnings,
            );
            add("tasks", tasks, normalize_external_task, warnings);
            add("metrics", metrics, normalize_metric, warnings);
            if plugin.supports("cards")
                && let Some(cards) = snapshot.get("cards")
            {
                custom_cards.extend(normalize_custom_cards(cards, &plugin.id));
            }
        }
        Err(error) => warnings.push(format!("插件 {} 读取失败：{error}", plugin.id)),
    }
}

pub fn notification_action(input: &WorkbenchNotificationActionInput) -> StudioResult<Value> {
    let action = input.action.as_str();
    if !matches!(action, "read" | "unread" | "archive" | "unarchive") {
        return Err(invalid(
            "通知操作无效",
            "action 使用 read、unread、archive 或 unarchive",
        ));
    }
    let workbench = workbench_dir()?;
    let mut state = load_notification_state(&workbench)?;
    let entry = state
        .as_object_mut()
        .ok_or_else(|| invalid("通知状态文件无效", "检查 notification-state.json"))?
        .entry(input.id.clone())
        .or_insert_with(|| json!({"read": false, "archived": false}));
    if let Some(object) = entry.as_object_mut() {
        match action {
            "read" => {
                object.insert("read".into(), Value::Bool(true));
            }
            "unread" => {
                object.insert("read".into(), Value::Bool(false));
            }
            "archive" => {
                object.insert("archived".into(), Value::Bool(true));
            }
            "unarchive" => {
                object.insert("archived".into(), Value::Bool(false));
            }
            _ => {}
        }
    }
    save_notification_state(&workbench, &state)?;
    Ok(
        json!({"id": input.id, "action": action, "state": state.get(&input.id).cloned().unwrap_or(Value::Null)}),
    )
}

pub fn message_add(input: &WorkbenchMessageAddInput) -> StudioResult<Value> {
    let workbench = workbench_dir()?;
    let plugins = load_plugins(&workbench)?;
    if !plugins
        .iter()
        .any(|plugin| plugin.id == "local-inbox" && plugin.enabled)
    {
        return Err(StudioError::new(
            "PLUGIN_DISABLED",
            "local-inbox",
            "先启用本地消息插件",
        ));
    }
    let title = input.title.trim();
    if title.is_empty() || title.len() > 500 {
        return Err(invalid("消息标题不能为空且不超过 500 字", "填写消息标题"));
    }
    let item = json!({
        "id": next_id("msg"),
        "title": title,
        "summary": input.summary.trim(),
        "kind": input.kind.clone().unwrap_or_else(|| "message".into()),
        "severity": input.severity.clone().unwrap_or_else(|| "info".into()),
        "source": input.source.clone().unwrap_or_else(|| "本地消息".into()),
        "link": input.link.clone(),
        "time": now_ms(),
    });
    let path = local_inbox_path(&workbench);
    let mut items = load_items_file(&path)?;
    items.push(clean_item(item.clone()));
    save_items_file(&path, &items)?;
    normalize_notification(&item, "local-inbox", 0)
        .ok_or_else(|| invalid("消息格式无效", "检查消息标题"))
}
