use super::*;
use crate::contracts::{StudioError, StudioResult, digest};
use serde_json::{Value, json};
use std::{
    fs::{self},
    path::Path,
};

pub fn plugin_call(input: &WorkbenchPluginCallInput) -> StudioResult<Value> {
    let workbench = workbench_dir()?;
    let plugin = find_plugin(&workbench, &input.plugin)?;
    if !plugin.enabled {
        return Err(StudioError::new(
            "PLUGIN_DISABLED",
            input.plugin.clone(),
            "先启用插件",
        ));
    }
    let input_value = Value::Object(input.input.clone().unwrap_or_default());
    if plugin.mcp.is_some() {
        let target = mcp_target(&plugin)?;
        let listed = mcp_client::list_tools(&target, false).map_err(|message| {
            StudioError::new("PLUGIN_TOOL_FAILED", message, "检查 MCP 插件实现")
        })?;
        let exists = listed["tools"].as_array().is_some_and(|tools| {
            tools
                .iter()
                .any(|tool| tool.get("name").and_then(Value::as_str) == Some(input.tool.as_str()))
        });
        if !exists {
            return Err(StudioError::new(
                "PLUGIN_TOOL_NOT_FOUND",
                input.tool.clone(),
                "先用 workbench_plugin_tools 查看插件工具",
            ));
        }
        return mcp_client::call_tool(&target, &input.tool, input_value).map_err(|message| {
            StudioError::new("PLUGIN_TOOL_FAILED", message, "检查 MCP 插件实现与输入")
        });
    }
    if !plugin
        .tools
        .iter()
        .any(|tool| tool.get("name").and_then(Value::as_str) == Some(input.tool.as_str()))
    {
        return Err(StudioError::new(
            "PLUGIN_TOOL_NOT_FOUND",
            input.tool.clone(),
            "先用 workbench_plugins 查看插件声明的工具",
        ));
    }
    if !matches!(plugin.runtime, Runtime::Process { .. }) {
        return Err(invalid(
            "只有进程插件或 MCP 插件可以提供工具调用",
            "使用声明式数据文件或改为 process / mcp 运行时",
        ));
    }
    process_call(
        &plugin,
        "tool",
        json!({"name": input.tool, "input": input_value}),
    )
    .map_err(|message| StudioError::new("PLUGIN_TOOL_FAILED", message, "检查插件工具实现与输入"))
}

pub(super) fn mcp_target(plugin: &PluginEntry) -> StudioResult<mcp_client::McpTarget> {
    let mcp = plugin.mcp.as_ref().ok_or_else(|| {
        StudioError::new("PLUGIN_INVALID", plugin.id.clone(), "插件没有 mcp 配置")
    })?;
    let dir = plugin
        .dir
        .clone()
        .ok_or_else(|| StudioError::new("PLUGIN_INVALID", plugin.id.clone(), "插件缺少目录"))?;
    Ok(mcp_client::McpTarget {
        plugin_id: plugin.id.clone(),
        dir,
        transport: mcp.transport.clone(),
        command: mcp.command.clone(),
        args: mcp.args.clone(),
        cwd: mcp.cwd.clone(),
        url: mcp.url.clone(),
        timeout_ms: mcp.timeout_ms,
    })
}

/// 懒启动并返回指定 v2 MCP / v1 进程插件的工具列表。
pub fn plugin_tools(input: &WorkbenchPluginToolsInput) -> StudioResult<Value> {
    let workbench = workbench_dir()?;
    let plugin = find_plugin(&workbench, &input.plugin)?;
    if !plugin.enabled {
        return Err(StudioError::new(
            "PLUGIN_DISABLED",
            input.plugin.clone(),
            "先启用插件",
        ));
    }
    if plugin.mcp.is_some() {
        let target = mcp_target(&plugin)?;
        let value =
            mcp_client::list_tools(&target, input.refresh.unwrap_or(false)).map_err(|message| {
                StudioError::new("PLUGIN_TOOL_FAILED", message, "检查 MCP 插件实现")
            })?;
        return Ok(json!({
            "plugin": plugin.id,
            "protocol": plugin.protocol,
            "source": "mcp",
            "cached": value["cached"],
            "tools": value["tools"],
        }));
    }
    Ok(json!({
        "plugin": plugin.id,
        "protocol": plugin.protocol,
        "source": plugin.runtime_kind,
        "cached": true,
        "tools": plugin.tools,
    }))
}

/// 渐进披露：按需读取指定插件的 SKILL.md 或同目录 references/ 参考文件。
pub fn plugin_skill_read(input: &WorkbenchPluginSkillReadInput) -> StudioResult<Value> {
    let workbench = workbench_dir()?;
    let plugin = find_plugin(&workbench, &input.plugin)?;
    if !plugin.enabled {
        return Err(StudioError::new(
            "PLUGIN_DISABLED",
            input.plugin.clone(),
            "先启用插件",
        ));
    }
    let skill = plugin
        .skills
        .iter()
        .find(|skill| skill.get("id").and_then(Value::as_str) == Some(input.skill.as_str()))
        .cloned()
        .ok_or_else(|| {
            StudioError::new(
                "SKILL_NOT_FOUND",
                input.skill.clone(),
                "先用 workbench_plugins 查看该插件声明的 skill 摘要",
            )
        })?;
    let dir = plugin
        .dir
        .clone()
        .ok_or_else(|| StudioError::new("PLUGIN_INVALID", plugin.id.clone(), "插件缺少目录"))?;
    let skill_path = skill.get("path").and_then(Value::as_str).unwrap_or("");
    let (relative, reference) = match input.reference.as_deref() {
        None => (skill_path.to_owned(), None),
        Some(reference) => {
            let parent = Path::new(skill_path).parent().unwrap_or(Path::new(""));
            let combined = if parent.as_os_str().is_empty() {
                format!("references/{reference}")
            } else {
                format!(
                    "{}/references/{reference}",
                    parent.to_string_lossy().replace('\\', "/")
                )
            };
            (combined, Some(reference.to_owned()))
        }
    };
    let file = plugin_checked_path(&dir, &relative)?;
    if !file.is_file() || fs::metadata(&file)?.len() > 256 * 1024 {
        return Err(StudioError::new(
            "SIZE_LIMIT",
            relative,
            "skill 参考文件必须是不超过 256 KiB 的普通文件",
        ));
    }
    let bytes = fs::read(&file)?;
    let content = String::from_utf8(bytes.clone()).map_err(|_| {
        StudioError::new(
            "INVALID_ENCODING",
            relative.clone(),
            "skill 文件必须是 UTF-8 文本",
        )
    })?;
    Ok(json!({
        "plugin": plugin.id,
        "skill": skill,
        "reference": reference,
        "path": relative,
        "content": content,
        "bytes": bytes.len(),
        "digest": digest(&bytes),
    }))
}

pub fn protocol() -> Value {
    json!({
        "protocol": PROTOCOL_VERSION,
        "request_features": {
            "expected_project_id": {"requires":"project_root", "scope":"project"},
            "operation_id": {"action":"create", "kinds":["workbench","project","doc"], "replay":true, "pruned_id":"request_id"}
        },
        "plugin_protocol": LATEST_PROTOCOL_VERSION,
        "protocol_versions": [1, 2],
        "summary": "PM Studio 4.0 工作台插件协议（protocol 1 全量兼容，protocol 2 增补 MCP 懒启动、Skill 渐进披露、contributes 与沙箱视图）。核心只提供首页、插件宿主和协议；插件贡献消息、待办、Agent 任务、指标、卡片与 AI 工具。",
        "principles": [
            "待办（todos）是人的行动，由人完成；Agent 任务（tasks）由 Agent 宿主执行和验收，不能在待办里勾选完成。",
            "每个插件拥有自己的数据；声明式插件把 JSON 数据放在插件目录内，进程插件通过 stdio JSON-RPC 返回快照。",
            "插件之间不直接依赖；跨插件引用使用 plugin:id 稳定键。",
            "核心只保存通知的已读/归档展示状态，不复制插件内容。"
        ],
        "manifest": {
            "file": "plugin.json",
            "fields": {
                "protocol": "必须为 1",
                "id": "1-64 位小写字母、数字或短横线，全局唯一",
                "name": "显示名称",
                "version": "插件版本",
                "description": "可选说明",
                "scope": "personal | project | both，默认 personal",
                "runtime": {
                    "declarative": "默认。读取插件目录内的 JSON 数据文件，不执行代码。",
                    "process": "{ \"kind\": \"process\", \"command\": \"node\", \"args\": [\"index.mjs\"] }，通过 stdio JSON-RPC 提供 snapshot/action/tool。"
                },
                "capabilities": {
                    "todos": "true 或 { \"file\": \"todos.json\" }",
                    "notifications": "true 或 { \"file\": \"messages.json\" }",
                    "tasks": "true 或 { \"file\": \"tasks.json\" }",
                    "metrics": "true 或 { \"file\": \"metrics.json\" }",
                    "cards": "true 或 { \"file\": \"cards.json\" }"
                },
                "tools": "可选：[{ \"name\": \"...\", \"description\": \"...\", \"input_schema\": { ... } }]，由 workbench_plugin_call 调用"
            },
            "example": {
                "protocol": 1,
                "id": "acme-todos",
                "name": "Acme 待办",
                "version": "1.0.0",
                "description": "从本地 JSON 文件读取待办",
                "scope": "personal",
                "runtime": { "kind": "declarative" },
                "capabilities": {
                    "todos": true,
                    "metrics": true
                }
            }
        },
        "manifest_v2": {
            "file": "plugin.json",
            "fields": {
                "protocol": "1 | 2；2 向下兼容全部 v1 字段，新增 pack、mcp、skills、contributes、runtime.kind=mcp|slot",
                "runtime.kind": "declarative | process | mcp | slot",
                "mcp": "{ transport: stdio|http, command, args, cwd, url, timeout_ms }（仅 runtime.kind=mcp）",
                "skills": "最多 16 项 { id, title, summary, path }，summary <= 160 字符，只返回摘要数组，正文用 workbench_plugin_skill_read 按需读取",
                "contributes.views": "最多 8 项 { id, title, slot: home-card|project-tab|project-engine|sidebar-panel, entry, order, standalone }；第三方 entry 为插件目录内 .html 相对路径",
                "contributes.commands": "最多 16 项 { id, title, description, tool | dispatch_kind+prompt_template }"
            },
            "example": {
                "protocol": 2,
                "id": "acme-research-mcp",
                "name": "Acme 调研连接器",
                "version": "1.0.0",
                "scope": "both",
                "pack": "community",
                "runtime": { "kind": "mcp" },
                "mcp": { "transport": "stdio", "command": "node", "args": ["server.mjs"], "timeout_ms": 8000 },
                "skills": [{ "id": "research-guide", "title": "资料检索方法", "summary": "说明何时调用检索工具以及如何输出带出处的摘要", "path": "skills/research-guide/SKILL.md" }],
                "contributes": {
                    "views": [{ "id": "main", "title": "资料检索", "slot": "home-card", "entry": "ui/index.html", "order": 50, "standalone": false }],
                    "commands": [{ "id": "quick-search", "title": "快速检索本地资料", "description": "向宿主 Agent 派发一次资料检索请求", "dispatch_kind": "workbench", "prompt_template": "请使用 acme-research-mcp 检索关于 {{input}} 的资料并汇总出处" }]
                }
            }
        },
        "mcp_protocol": {
            "transport": "stdio JSON-RPC 2.0 换行分隔；initialize → notifications/initialized → tools/list / tools/call",
            "http": "仅 http://127.0.0.1|localhost:<port>/...；拒绝非回环、HTTPS、userinfo 与控制字符；响应 2 MiB 上限",
            "pool": "stdio 常驻连接池最多 8 个进程、120 秒空闲回收、LRU 淘汰；禁用或移除插件立即销毁",
            "lazy": "workbench_home 与 workbench_plugins 绝不启动 MCP 进程；workbench_plugin_tools 首次调用才启动"
        },
        "permissions": {
            "declarative": "只读/沙箱视图",
            "slot": "只读/沙箱视图",
            "process": "本地进程 · 宿主同权限",
            "mcp": "本地进程 · 宿主同权限"
        },
        "web_view_bridge": {
            "protocol": "pm-studio-plugin-v2",
            "channel": "挂载时生成一次性 channel_token，经 URL fragment #pm_channel=<token> 注入",
            "check": "event.source === iframe.contentWindow && msg.protocol === 'pm-studio-plugin-v2' && msg.channel === channelToken",
            "actions": ["getContext", "dispatchRequest", "callPluginTool", "navigate", "notify", "resize"],
            "sandbox": "allow-scripts allow-forms；绝不授予 allow-same-origin；connect-src 'none'"
        },
        "declarative_data": {
            "todos.json": {
                "items": [
                    {
                        "id": "optional-stable-id",
                        "title": "标题（必填）",
                        "notes": "可选备注",
                        "status": "open | done | snoozed",
                        "due": "2026-12-20",
                        "priority": "low | normal | high",
                        "source_ref": "可选来源引用"
                    }
                ]
            },
            "messages.json": {
                "items": [
                    {
                        "id": "optional-stable-id",
                        "title": "标题（必填）",
                        "summary": "摘要",
                        "kind": "message | system | task | review",
                        "severity": "info | warning | error",
                        "source": "来源名称",
                        "time": 1760000000000u64,
                        "link": "可选文本链接",
                        "route": { "project": "project-key", "page": "task", "id": "task-id" }
                    }
                ]
            },
            "tasks.json": {
                "items": [
                    {
                        "id": "optional-stable-id",
                        "title": "Agent 任务标题",
                        "goal": "目标",
                        "status": "running | waiting_input | waiting_capability | failed | completed",
                        "stage": "阶段",
                        "project": "project-key",
                        "project_name": "项目名称",
                        "next_action": "下一步",
                        "updated": 1760000000000u64,
                        "needs_action": true
                    }
                ]
            },
            "metrics.json": {
                "items": [
                    { "key": "open", "label": "未完成", "value": 3, "unit": "项", "detail": "说明" }
                ]
            },
            "cards.json": {
                "items": [
                    {
                        "id": "reading",
                        "title": "阅读清单",
                        "items": [
                            { "title": "条目", "summary": "摘要", "badge": "新", "link": "..." }
                        ]
                    }
                ]
            }
        },
        "process_protocol": {
            "transport": "每行一个 JSON-RPC 2.0 对象，stdin 写入请求后关闭，stdout 返回一行结果；3 秒超时。",
            "methods": {
                "snapshot": {
                    "params": {},
                    "result": "{ todos?: [], notifications?: [], tasks?: [], metrics?: [], cards?: [] }"
                },
                "action": {
                    "params": {
                        "capability": "todo",
                        "action": "create | update",
                        "input": { "id": "更新时必填", "title": "...", "status": "open|done|snoozed", "due": "...", "priority": "low|normal|high" }
                    },
                    "result": "创建或更新后的待办对象"
                },
                "tool": {
                    "params": { "name": "manifest 中声明的工具名", "input": {} },
                    "result": "任意 JSON 结果"
                }
            },
            "example": {
                "request": { "jsonrpc": "2.0", "id": 1, "method": "snapshot", "params": {} },
                "response": { "jsonrpc": "2.0", "id": 1, "result": { "todos": [], "metrics": [] } }
            }
        },
        "tools": {
            "workbench_home": "读取工作台首页：消息通知、人的待办、Agent 任务、指标、项目概览与插件状态。",
            "workbench_plugins": "列出内置与已安装插件、能力、工具和错误。",
            "workbench_plugin_install": "安装本地插件目录（绝对路径）；复制到个人工作台插件目录并校验清单。",
            "workbench_plugin_set_enabled": "启用或禁用插件。",
            "workbench_plugin_remove": "移除第三方插件。",
            "workbench_plugin_call": "调用进程插件声明的工具。",
            "workbench_plugin_tools": "懒启动并返回指定 v2 MCP / v1 进程插件的工具列表。",
            "workbench_plugin_skill_read": "按需读取指定插件的 SKILL.md 或 references 参考文件。",
            "workbench_requests": "统一工作台派单总线：list/create/claim/renew/release/force_release/complete/reject/cancel。",
            "doc_read": "有界切片读取 Markdown PRD：outline/section/contract/comments/history。",
            "doc_edit": "原子编辑 Markdown PRD：章节/规则/表格/批注/批量/隔离撤销/锁护栏/自动 rebase。",
            "doc_compile_contract": "单源 Markdown 确定性投影 M4 rule_contract JSON 与校验诊断。",
            "workbench_todo_create": "创建人的待办；默认使用 local-todos，也可指定待办插件。",
            "workbench_todo_update": "更新或完成人的待办；不能修改 Agent 任务状态。",
            "workbench_notification_action": "标记通知已读/未读/归档/取消归档。",
            "workbench_message_add": "向本地消息插件添加一条消息。",
            "workbench_protocol": "读取本协议、清单示例与数据格式。"
        },
        "ai_quickstart": [
            "1. 读取 workbench_protocol 与 workbench_home。",
            "2. 在本地目录写 plugin.json 与可选数据文件或 index.mjs。",
            "3. 调用 workbench_plugin_install（绝对目录路径），经用户确认后插件出现在工作台首页。",
            "4. 通过 workbench_plugins 发现能力与工具；用 workbench_plugin_call 调用进程插件工具。",
            "5. 人用 workbench_todo_*；Agent 任务只读展示并通过任务模块处理。"
        ]
    })
}
