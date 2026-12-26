use super::*;
use crate::contracts::{StudioError, StudioResult};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self},
    path::{Path, PathBuf},
};

pub fn plugins() -> StudioResult<Value> {
    let workbench = workbench_dir()?;
    let plugins = load_plugins(&workbench)?;
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "protocol": PROTOCOL_VERSION,
        "plugins": plugins.iter().map(PluginEntry::info).collect::<Vec<_>>(),
    }))
}

pub(super) fn copy_plugin_tree(source: &Path, dest: &Path) -> StudioResult<()> {
    let mut count = 0usize;
    let mut bytes = 0u64;
    fn walk(
        source: &Path,
        dest: &Path,
        relative: &Path,
        count: &mut usize,
        bytes: &mut u64,
    ) -> StudioResult<()> {
        let entries = fs::read_dir(source)?;
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name == ".git" || name == "node_modules" || name == ".DS_Store" {
                continue;
            }
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                return Err(StudioError::new(
                    "PATH_REJECTED",
                    entry.path().display().to_string(),
                    "插件目录不能包含符号链接",
                ));
            }
            let path = entry.path();
            let target = dest.join(relative).join(name.as_ref());
            if file_type.is_dir() {
                fs::create_dir_all(&target)?;
                walk(&path, dest, &relative.join(name.as_ref()), count, bytes)?;
            } else if file_type.is_file() {
                *count += 1;
                if *count > MAX_PLUGIN_FILES {
                    return Err(StudioError::new(
                        "SIZE_LIMIT",
                        "插件文件数量超过 100",
                        "减少插件目录中的文件",
                    ));
                }
                let size = entry.metadata()?.len();
                *bytes += size;
                if *bytes > MAX_PLUGIN_BYTES {
                    return Err(StudioError::new(
                        "SIZE_LIMIT",
                        "插件大小超过 2 MiB",
                        "减少插件目录中的文件",
                    ));
                }
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(&path, &target)?;
            }
        }
        Ok(())
    }
    walk(source, dest, Path::new(""), &mut count, &mut bytes)
}

pub(super) fn validate_manifest_dir(dir: &Path) -> StudioResult<PluginEntry> {
    let manifest_path = dir.join("plugin.json");
    if !manifest_path.is_file() {
        return Err(invalid(
            "插件目录缺少 plugin.json",
            "在插件根目录提供 plugin.json",
        ));
    }
    let manifest: Manifest =
        serde_json::from_slice(&read_bounded(&manifest_path, MAX_DATA_BYTES)?)?;
    manifest_to_entry(manifest, "declarative", Some(dir.to_path_buf()), true)
}

pub fn install_plugin(input: &WorkbenchPluginInstallInput) -> StudioResult<Value> {
    let source = PathBuf::from(input.source.trim());
    if !source.is_absolute() || input.source.contains('\0') {
        return Err(invalid(
            "插件来源必须是绝对目录路径",
            "把插件文件写入本地目录后传入绝对路径",
        ));
    }
    let source = source.canonicalize()?;
    if !source.is_dir() {
        return Err(invalid("插件来源不是目录", "传入包含 plugin.json 的目录"));
    }
    let candidate = validate_manifest_dir(&source)?;
    let workbench = workbench_dir()?;
    let plugins = plugins_dir(&workbench);
    fs::create_dir_all(&plugins)?;
    let dest = plugins.join(&candidate.id);
    if dest.exists() {
        return Err(StudioError::new(
            "PLUGIN_EXISTS",
            candidate.id,
            "先移除同名插件或修改插件 id 后重试",
        ));
    }
    let staging = plugins.join(format!(".staging-{}", next_id("plugin")));
    fs::create_dir_all(&staging)?;
    let result = (|| -> StudioResult<Value> {
        copy_plugin_tree(&source, &staging)?;
        let mut installed = validate_manifest_dir(&staging)?;
        installed.enabled = !load_disabled(&workbench)?.contains(&installed.id);
        installed.source = installed.runtime_kind.clone();
        if matches!(installed.runtime, Runtime::Declarative)
            && installed.mcp.is_none()
            && installed.runtime_kind != "slot"
        {
            plugin_snapshot(&installed).map_err(|error| {
                StudioError::new(
                    "PLUGIN_INVALID",
                    error,
                    "修正声明式插件的数据文件后重新安装",
                )
            })?;
        }
        fs::rename(&staging, &dest)?;
        installed.dir = Some(dest.clone());
        Ok(json!({
            "installed": true,
            "plugin": installed.info(),
            "source": source.display().to_string(),
        }))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

pub fn set_plugin_enabled(input: &WorkbenchPluginToggleInput) -> StudioResult<Value> {
    let workbench = workbench_dir()?;
    let plugins = load_plugins(&workbench)?;
    if !plugins.iter().any(|plugin| plugin.id == input.id) {
        return Err(StudioError::new(
            "PLUGIN_NOT_FOUND",
            input.id.clone(),
            "先用 workbench_plugins 查看可用插件",
        ));
    }
    let mut disabled = load_disabled(&workbench)?;
    if input.enabled {
        disabled.remove(&input.id);
    } else {
        disabled.insert(input.id.clone());
    }
    save_disabled(&workbench, &disabled)?;
    if !input.enabled {
        mcp_client::evict_plugin(&input.id);
    }
    Ok(json!({"id": input.id, "enabled": input.enabled}))
}

pub fn remove_plugin(input: &WorkbenchPluginRemoveInput) -> StudioResult<Value> {
    validate_plugin_id(&input.id)?;
    if builtin_plugins().iter().any(|plugin| plugin.id == input.id) {
        return Err(StudioError::new(
            "BUILTIN_PLUGIN",
            input.id.clone(),
            "内置插件只能禁用，不能移除",
        ));
    }
    let workbench = workbench_dir()?;
    let dir = plugins_dir(&workbench).join(&input.id);
    if !dir.is_dir() {
        return Err(StudioError::new(
            "PLUGIN_NOT_FOUND",
            input.id.clone(),
            "先用 workbench_plugins 查看已安装插件",
        ));
    }
    fs::remove_dir_all(&dir)?;
    mcp_client::evict_plugin(&input.id);
    let mut disabled = load_disabled(&workbench)?;
    disabled.remove(&input.id);
    save_disabled(&workbench, &disabled)?;
    Ok(json!({"id": input.id, "removed": true}))
}

pub(super) fn find_plugin(workbench: &Path, id: &str) -> StudioResult<PluginEntry> {
    load_plugins(workbench)?
        .into_iter()
        .find(|plugin| plugin.id == id)
        .ok_or_else(|| {
            StudioError::new(
                "PLUGIN_NOT_FOUND",
                id,
                "先用 workbench_plugins 查看可用插件",
            )
        })
}

pub(super) fn primary_todo_plugin(
    plugins: &[PluginEntry],
    requested: Option<&str>,
) -> StudioResult<PluginEntry> {
    if let Some(id) = requested {
        let plugin = plugins
            .iter()
            .find(|plugin| plugin.id == id)
            .cloned()
            .ok_or_else(|| {
                StudioError::new(
                    "PLUGIN_NOT_FOUND",
                    id,
                    "先用 workbench_plugins 查看待办插件",
                )
            })?;
        if !plugin.enabled || !plugin.supports("todos") {
            return Err(invalid(
                format!("插件 {} 未启用或未提供待办能力", id),
                "选择已启用的 todos 插件",
            ));
        }
        return Ok(plugin);
    }
    plugins
        .iter()
        .find(|plugin| plugin.id == "local-todos" && plugin.enabled && plugin.supports("todos"))
        .or_else(|| {
            plugins
                .iter()
                .find(|plugin| plugin.enabled && plugin.supports("todos"))
        })
        .cloned()
        .ok_or_else(|| {
            StudioError::new(
                "NO_TODO_PLUGIN",
                "没有可用的待办插件",
                "启用 local-todos 或安装第三方待办插件",
            )
        })
}

pub(super) fn apply_todo_changes(
    item: &mut Value,
    title: Option<&str>,
    notes: Option<&str>,
    status: Option<&str>,
    due: Option<&str>,
    priority: Option<&str>,
) -> StudioResult<()> {
    let object = item
        .as_object_mut()
        .ok_or_else(|| invalid("待办记录格式无效", "重新读取待办后重试"))?;
    if let Some(title) = title {
        let title = title.trim();
        if title.is_empty() || title.len() > 500 {
            return Err(invalid("待办标题不能为空且不超过 500 字", "修改标题后重试"));
        }
        object.insert("title".into(), Value::String(title.to_owned()));
    }
    if let Some(notes) = notes {
        if notes.len() > 4000 {
            return Err(invalid("待办备注过长", "缩短备注到 4000 字内"));
        }
        object.insert("notes".into(), Value::String(notes.to_owned()));
    }
    if let Some(status) = status {
        let status = match status {
            "open" | "done" | "snoozed" => status,
            _ => return Err(invalid("待办状态无效", "status 使用 open、done 或 snoozed")),
        };
        object.insert("status".into(), Value::String(status.to_owned()));
        if status == "done" {
            object.insert("completed_at".into(), json!(now_ms()));
        } else {
            object.insert("completed_at".into(), Value::Null);
        }
    }
    if let Some(due) = due {
        if due.len() > 80 {
            return Err(invalid("截止时间过长", "使用 ISO 日期或简短文本"));
        }
        object.insert(
            "due".into(),
            if due.trim().is_empty() {
                Value::Null
            } else {
                Value::String(due.trim().to_owned())
            },
        );
    }
    if let Some(priority) = priority {
        let priority = match priority {
            "low" | "normal" | "high" => priority,
            _ => return Err(invalid("优先级无效", "priority 使用 low、normal 或 high")),
        };
        object.insert("priority".into(), Value::String(priority.to_owned()));
    }
    object.insert("updated_at".into(), json!(now_ms()));
    Ok(())
}

pub fn todo_create(input: &WorkbenchTodoCreateInput) -> StudioResult<Value> {
    let workbench = workbench_dir()?;
    let plugins = load_plugins(&workbench)?;
    let plugin = primary_todo_plugin(&plugins, input.plugin.as_deref())?;
    let title = input.title.trim();
    if title.is_empty() || title.len() > 500 {
        return Err(invalid("待办标题不能为空且不超过 500 字", "填写待办标题"));
    }
    let id = next_id("todo");
    let now = now_ms();
    let mut item = json!({
        "id": id,
        "title": title,
        "notes": input.notes.clone().unwrap_or_default(),
        "status": "open",
        "due": input.due.clone().filter(|value| !value.trim().is_empty()),
        "priority": input.priority.clone().unwrap_or_else(|| "normal".into()),
        "source_ref": input.source_ref.clone(),
        "created_at": now,
        "updated_at": now,
        "completed_at": null,
    });
    if item["priority"] != "low" && item["priority"] != "normal" && item["priority"] != "high" {
        item["priority"] = json!("normal");
    }
    if item["due"].as_str().is_some_and(|value| value.len() > 80) {
        return Err(invalid("截止时间过长", "使用 ISO 日期或简短文本"));
    }
    match &plugin.runtime {
        Runtime::Builtin | Runtime::Declarative => {
            let path = if plugin.runtime_is_builtin() {
                local_todos_path(&workbench)
            } else {
                declarative_todos_path(&plugin).map_err(|message| {
                    StudioError::new("PLUGIN_INVALID", message, "核对插件清单与数据文件")
                })?
            };
            let mut items = load_items_file(&path)?;
            items.push(clean_item(item.clone()));
            save_items_file(&path, &items)?;
        }
        Runtime::Process { .. } => {
            let result = process_call(
                &plugin,
                "action",
                json!({
                    "capability": "todo",
                    "action": "create",
                    "input": clean_item(item.clone()),
                }),
            )
            .map_err(|message| {
                StudioError::new("PLUGIN_ACTION_FAILED", message, "检查插件实现与协议")
            })?;
            if result.is_object() {
                item = result;
            } else if !result.is_null() {
                return Err(StudioError::new(
                    "PLUGIN_ACTION_FAILED",
                    "待办插件 action 必须返回待办对象",
                    "按 workbench_protocol 修正插件",
                ));
            }
        }
    }
    normalize_todo(&item, &plugin.id, 0)
        .ok_or_else(|| invalid("插件返回的待办无效", "核对插件返回的 id 与 title"))
}

impl PluginEntry {
    fn runtime_is_builtin(&self) -> bool {
        matches!(self.runtime, Runtime::Builtin)
    }
}

pub fn todo_update(input: &WorkbenchTodoUpdateInput) -> StudioResult<Value> {
    let workbench = workbench_dir()?;
    let plugins = load_plugins(&workbench)?;
    let plugin = if let Some(id) = input.plugin.as_deref() {
        primary_todo_plugin(&plugins, Some(id))?
    } else {
        let mut matches = Vec::new();
        for candidate in plugins
            .iter()
            .filter(|plugin| plugin.enabled && plugin.supports("todos"))
        {
            let exists =
                match &candidate.runtime {
                    Runtime::Builtin => {
                        let path = if candidate.id == "local-todos" {
                            local_todos_path(&workbench)
                        } else {
                            continue;
                        };
                        load_items_file(&path)?
                            .iter()
                            .any(|item| item.get("id").and_then(Value::as_str) == Some(&input.id))
                    }
                    Runtime::Declarative => {
                        let path = declarative_todos_path(candidate).map_err(|message| {
                            StudioError::new("PLUGIN_INVALID", message, "核对插件清单与数据文件")
                        })?;
                        load_items_file(&path)?
                            .iter()
                            .any(|item| item.get("id").and_then(Value::as_str) == Some(&input.id))
                    }
                    Runtime::Process { .. } => match plugin_snapshot(candidate) {
                        Ok(snapshot) => snapshot
                            .get("todos")
                            .and_then(Value::as_array)
                            .is_some_and(|items| {
                                items.iter().any(|item| {
                                    item.get("id").and_then(Value::as_str) == Some(&input.id)
                                })
                            }),
                        Err(_) => false,
                    },
                };
            if exists {
                matches.push(candidate.clone());
            }
        }
        match matches.len() {
            0 => {
                return Err(StudioError::new(
                    "TODO_NOT_FOUND",
                    input.id.clone(),
                    "先用 workbench_home 查看待办与所属插件",
                ));
            }
            1 => matches.remove(0),
            _ => {
                return Err(invalid(
                    format!("待办 {} 存在于多个插件中，请指定 plugin", input.id),
                    "传入 plugin 字段选择待办插件",
                ));
            }
        }
    };
    match &plugin.runtime {
        Runtime::Builtin | Runtime::Declarative => {
            let path = if plugin.runtime_is_builtin() {
                local_todos_path(&workbench)
            } else {
                declarative_todos_path(&plugin).map_err(|message| {
                    StudioError::new("PLUGIN_INVALID", message, "核对插件清单与数据文件")
                })?
            };
            let mut items = load_items_file(&path)?;
            let item = items
                .iter_mut()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(&input.id))
                .ok_or_else(|| {
                    StudioError::new(
                        "TODO_NOT_FOUND",
                        input.id.clone(),
                        "先用 workbench_home 查看待办",
                    )
                })?;
            apply_todo_changes(
                item,
                input.title.as_deref(),
                input.notes.as_deref(),
                input.status.as_deref(),
                input.due.as_deref(),
                input.priority.as_deref(),
            )?;
            let saved = clean_item(item.clone());
            save_items_file(&path, &items)?;
            normalize_todo(&saved, &plugin.id, 0)
                .ok_or_else(|| invalid("更新后的待办无效", "核对待办标题"))
        }
        Runtime::Process { .. } => {
            let result = process_call(
                &plugin,
                "action",
                json!({
                    "capability": "todo",
                    "action": "update",
                    "input": {
                        "id": input.id,
                        "title": input.title,
                        "notes": input.notes,
                        "status": input.status,
                        "due": input.due,
                        "priority": input.priority,
                    },
                }),
            )
            .map_err(|message| {
                StudioError::new("PLUGIN_ACTION_FAILED", message, "检查插件实现与协议")
            })?;
            normalize_todo(&result, &plugin.id, 0).ok_or_else(|| {
                StudioError::new(
                    "PLUGIN_ACTION_FAILED",
                    "待办插件 action 必须返回更新后的待办对象",
                    "按 workbench_protocol 修正插件",
                )
            })
        }
    }
}
