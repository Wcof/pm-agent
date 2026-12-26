use super::types::{
    WorkbenchInboxInput, WorkbenchPluginManageInput, WorkbenchPluginUseInput, WorkbenchTodoInput,
};
use crate::contracts::{StudioError, StudioResult};
use serde_json::{Value, json};

pub(super) fn resolve_deprecated_alias(
    name: &str,
    mut arguments: Value,
) -> StudioResult<(String, Value)> {
    let Some(object) = arguments.as_object_mut() else {
        return Ok((name.to_owned(), arguments));
    };
    match name {
        "impact" => {
            if let Some(changed) = object.remove("changed") {
                object.insert("changed_files".into(), changed);
            }
            Ok(("change_impact".into(), arguments))
        }
        "doc_compile_contract" => {
            object.insert("action".into(), json!("compile_contract"));
            Ok(("doc_edit".into(), arguments))
        }
        "changes_apply" => {
            let apply_id = object
                .remove("input")
                .and_then(|v| v.get("id").cloned())
                .ok_or_else(|| {
                    StudioError::new(
                        "INVALID_INPUT",
                        "changes_apply 需要 input.id",
                        "传入 {\"operation_id\":...,\"expected_revision\":...,\"input\":{\"id\":\"<prepared_id>\"}}",
                    )
                })?;
            object.insert("apply_id".into(), apply_id);
            Ok(("changes_prepare".into(), arguments))
        }
        "workbench_todo_create" => {
            object.insert("action".into(), json!("create"));
            Ok(("workbench_todo".into(), arguments))
        }
        "workbench_todo_update" => {
            object.insert("action".into(), json!("update"));
            Ok(("workbench_todo".into(), arguments))
        }
        "workbench_message_add" => {
            object.insert("action".into(), json!("add"));
            Ok(("workbench_inbox".into(), arguments))
        }
        "workbench_notification_action" => Ok(("workbench_inbox".into(), arguments)),
        "import_discover" => {
            object.insert("action".into(), json!("discover"));
            Ok(("v1_import".into(), arguments))
        }
        "import_prepare" => {
            object.insert("action".into(), json!("prepare"));
            Ok(("v1_import".into(), arguments))
        }
        "workbench_plugins" => {
            object.insert("action".into(), json!("list"));
            Ok(("workbench_plugin_manage".into(), arguments))
        }
        "workbench_plugin_install" => {
            object.insert("action".into(), json!("install"));
            Ok(("workbench_plugin_manage".into(), arguments))
        }
        "workbench_plugin_set_enabled" => {
            object.insert("action".into(), json!("set_enabled"));
            Ok(("workbench_plugin_manage".into(), arguments))
        }
        "workbench_plugin_remove" => {
            object.insert("action".into(), json!("remove"));
            Ok(("workbench_plugin_manage".into(), arguments))
        }
        "workbench_plugin_call" => {
            object.insert("action".into(), json!("call"));
            Ok(("workbench_plugin_use".into(), arguments))
        }
        "workbench_plugin_tools" => {
            object.insert("action".into(), json!("tools"));
            Ok(("workbench_plugin_use".into(), arguments))
        }
        "workbench_plugin_skill_read" => {
            object.insert("action".into(), json!("skill_read"));
            Ok(("workbench_plugin_use".into(), arguments))
        }
        _ => Ok((name.to_owned(), arguments)),
    }
}

pub(super) fn execute_workbench_plugin_manage(
    input: &WorkbenchPluginManageInput,
) -> StudioResult<Value> {
    match input.action.as_str() {
        "list" => crate::workbench::plugins(),
        "install" => {
            let source = input.source.clone().ok_or_else(|| {
                StudioError::new(
                    "INVALID_INPUT",
                    "install 需要 source",
                    "传入插件目录绝对路径",
                )
            })?;
            crate::workbench::install_plugin(&crate::workbench::WorkbenchPluginInstallInput {
                source,
            })
        }
        "set_enabled" => {
            let id = input.id.clone().ok_or_else(|| {
                StudioError::new("INVALID_INPUT", "set_enabled 需要 id", "传入插件 ID")
            })?;
            let enabled = input.enabled.ok_or_else(|| {
                StudioError::new(
                    "INVALID_INPUT",
                    "set_enabled 需要 enabled",
                    "传入 true 或 false",
                )
            })?;
            crate::workbench::set_plugin_enabled(&crate::workbench::WorkbenchPluginToggleInput {
                id,
                enabled,
            })
        }
        "remove" => {
            let id = input.id.clone().ok_or_else(|| {
                StudioError::new("INVALID_INPUT", "remove 需要 id", "传入插件 ID")
            })?;
            crate::workbench::remove_plugin(&crate::workbench::WorkbenchPluginRemoveInput { id })
        }
        other => Err(StudioError::new(
            "INVALID_INPUT",
            format!("未知 workbench_plugin_manage action：{other}"),
            "action 使用 list、install、set_enabled 或 remove",
        )),
    }
}

pub(super) fn execute_workbench_plugin_use(input: &WorkbenchPluginUseInput) -> StudioResult<Value> {
    match input.action.as_str() {
        "call" => {
            let tool = input.tool.clone().ok_or_else(|| {
                StudioError::new("INVALID_INPUT", "call 需要 tool", "传入插件工具名")
            })?;
            crate::workbench::plugin_call(&crate::workbench::WorkbenchPluginCallInput {
                plugin: input.plugin.clone(),
                tool,
                input: input.input.clone(),
            })
        }
        "tools" => crate::workbench::plugin_tools(&crate::workbench::WorkbenchPluginToolsInput {
            plugin: input.plugin.clone(),
            refresh: input.refresh,
        }),
        "skill_read" => {
            let skill = input.skill.clone().ok_or_else(|| {
                StudioError::new("INVALID_INPUT", "skill_read 需要 skill", "传入 skill ID")
            })?;
            crate::workbench::plugin_skill_read(&crate::workbench::WorkbenchPluginSkillReadInput {
                plugin: input.plugin.clone(),
                skill,
                reference: input.reference.clone(),
            })
        }
        other => Err(StudioError::new(
            "INVALID_INPUT",
            format!("未知 workbench_plugin_use action：{other}"),
            "action 使用 call、tools 或 skill_read",
        )),
    }
}

pub(super) fn execute_workbench_todo(input: &WorkbenchTodoInput) -> StudioResult<Value> {
    match input.action.as_str() {
        "create" => {
            let title = input.title.clone().ok_or_else(|| {
                StudioError::new("INVALID_INPUT", "create 需要 title", "传入待办标题")
            })?;
            crate::workbench::todo_create(&crate::workbench::WorkbenchTodoCreateInput {
                title,
                notes: input.notes.clone(),
                due: input.due.clone(),
                priority: input.priority.clone(),
                source_ref: input.source_ref.clone(),
                plugin: input.plugin.clone(),
            })
        }
        "update" => {
            let id = input.id.clone().ok_or_else(|| {
                StudioError::new("INVALID_INPUT", "update 需要 id", "传入待办 ID")
            })?;
            crate::workbench::todo_update(&crate::workbench::WorkbenchTodoUpdateInput {
                id,
                plugin: input.plugin.clone(),
                title: input.title.clone(),
                notes: input.notes.clone(),
                status: input.status.clone(),
                due: input.due.clone(),
                priority: input.priority.clone(),
            })
        }
        other => Err(StudioError::new(
            "INVALID_INPUT",
            format!("未知 workbench_todo action：{other}"),
            "action 使用 create 或 update",
        )),
    }
}

pub(super) fn execute_workbench_inbox(input: &WorkbenchInboxInput) -> StudioResult<Value> {
    match input.action.as_str() {
        "add" => {
            let title = input.title.clone().ok_or_else(|| {
                StudioError::new("INVALID_INPUT", "add 需要 title", "传入消息标题")
            })?;
            crate::workbench::message_add(&crate::workbench::WorkbenchMessageAddInput {
                title,
                summary: input.summary.clone().unwrap_or_default(),
                kind: input.kind.clone(),
                severity: input.severity.clone(),
                source: input.source.clone(),
                link: input.link.clone(),
            })
        }
        "read" | "unread" | "archive" | "unarchive" => {
            let id = input.id.clone().ok_or_else(|| {
                StudioError::new(
                    "INVALID_INPUT",
                    "通知操作需要 id",
                    "传入通知 key（plugin:id）",
                )
            })?;
            crate::workbench::notification_action(
                &crate::workbench::WorkbenchNotificationActionInput {
                    id,
                    action: input.action.clone(),
                },
            )
        }
        other => Err(StudioError::new(
            "INVALID_INPUT",
            format!("未知 workbench_inbox action：{other}"),
            "action 使用 add、read、unread、archive 或 unarchive",
        )),
    }
}
