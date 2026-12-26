use super::*;
use crate::contracts::{StudioError, StudioResult};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeSet,
    env,
    fs::{self},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, SystemTime},
};

pub(super) fn manifest_to_entry(
    manifest: Manifest,
    source: &str,
    dir: Option<PathBuf>,
    enabled: bool,
) -> StudioResult<PluginEntry> {
    let Manifest {
        protocol,
        id,
        name,
        version,
        description,
        scope,
        runtime: runtime_manifest,
        capabilities: capability_values,
        tools: manifest_tools,
        pack,
        mcp: mcp_manifest,
        skills: manifest_skills,
        contributes: manifest_contributes,
    } = manifest;
    validate_plugin_id(&id)?;
    if protocol != 1 && protocol != LATEST_PROTOCOL_VERSION {
        return Err(StudioError::new(
            "PLUGIN_PROTOCOL_UNSUPPORTED",
            format!("{id} 使用协议版本 {protocol}"),
            "按 workbench_protocol 的 v1 / v2 清单编写插件",
        ));
    }
    let is_v2 = protocol == LATEST_PROTOCOL_VERSION;
    if !is_v2
        && (pack.is_some()
            || mcp_manifest.is_some()
            || !manifest_skills.is_empty()
            || manifest_contributes.is_some())
    {
        return Err(invalid(
            "protocol:1 插件仅允许 v1 字段",
            "升级为 protocol:2 后使用 mcp、skills 与 contributes",
        ));
    }
    if name.trim().is_empty() || name.len() > 200 || version.trim().is_empty() || version.len() > 80
    {
        return Err(invalid(
            "插件名称或版本无效",
            "使用非空的 name 和 version 字段",
        ));
    }
    if !matches!(scope.as_str(), "personal" | "project" | "both") {
        return Err(invalid(
            format!("未知插件作用域 {scope}"),
            "scope 使用 personal、project 或 both",
        ));
    }
    let allowed = ["todos", "notifications", "tasks", "metrics", "cards"];
    let mut capabilities = Map::new();
    let mut capability_names = Vec::new();
    for (key, value) in capability_values {
        if !allowed.contains(&key.as_str()) {
            return Err(invalid(
                format!("未知插件能力 {key}"),
                "capabilities 只支持 todos、notifications、tasks、metrics、cards",
            ));
        }
        match &value {
            Value::Bool(false) | Value::Null => continue,
            Value::Bool(true) | Value::Object(_) => {}
            _ => {
                return Err(invalid(
                    format!("插件能力 {key} 配置无效"),
                    "能力使用 true 或 { \"file\": \"相对路径\" }",
                ));
            }
        }
        capability_names.push(key.clone());
        capabilities.insert(key, value);
    }
    let mut tools = Vec::new();
    let mut seen_tools = BTreeSet::new();
    for tool in manifest_tools {
        if tool.name.trim().is_empty()
            || tool.name.len() > 100
            || !seen_tools.insert(tool.name.clone())
        {
            return Err(invalid(
                "插件工具名无效或重复",
                "tools[].name 使用唯一且非空的名称",
            ));
        }
        tools.push(json!({
            "name": tool.name,
            "description": tool.description,
            "input_schema": tool.input_schema.unwrap_or_else(|| json!({"type": "object"})),
        }));
    }

    let mut skills = Vec::new();
    if !manifest_skills.is_empty() {
        if manifest_skills.len() > 16 {
            return Err(invalid("skills 最多 16 项", "减少插件 skills 数量"));
        }
        let Some(root) = dir.as_ref() else {
            return Err(invalid("插件缺少目录", "重新安装插件"));
        };
        let mut seen_skill = BTreeSet::new();
        for skill in manifest_skills {
            crate::contracts::validate_id(&skill.id)?;
            if skill.title.chars().count() > 80 || skill.summary.chars().count() > 160 {
                return Err(invalid(
                    "skill title <= 80 且 summary <= 160 字符",
                    "精简 skill 的标题或摘要",
                ));
            }
            if skill.title.trim().is_empty() || !seen_skill.insert(skill.id.clone()) {
                return Err(invalid("skill id 重复或标题为空", "使用唯一 skill id"));
            }
            let path = plugin_checked_path(root, &skill.path)?;
            if path
                .extension()
                .and_then(|value| value.to_str())
                .is_none_or(|ext| !ext.eq_ignore_ascii_case("md"))
                || fs::metadata(&path)?.len() > 256 * 1024
            {
                return Err(invalid(
                    "skill 必须是插件目录内不超过 256 KiB 的 .md 文件",
                    "把 SKILL.md 放入插件目录的 skills 子目录",
                ));
            }
            skills.push(json!({
                "id": skill.id,
                "title": skill.title,
                "summary": skill.summary,
                "path": skill.path,
            }));
        }
    }

    let mut contributes_views = Vec::new();
    let mut contributes_commands = Vec::new();
    if let Some(contributes) = manifest_contributes {
        if contributes.views.len() > 8 || contributes.commands.len() > 16 {
            return Err(invalid(
                "contributes 超过上限（views 8 / commands 16）",
                "精简插件贡献",
            ));
        }
        let mut view_ids = BTreeSet::new();
        for view in contributes.views {
            crate::contracts::validate_id(&view.id)?;
            if !view_ids.insert(view.id.clone()) {
                return Err(invalid("contributes.views id 重复", "使用唯一视图 id"));
            }
            if view.title.trim().is_empty()
                || view.title.chars().count() > 80
                || !matches!(
                    view.slot.as_str(),
                    "home-card" | "project-tab" | "project-engine" | "sidebar-panel"
                )
            {
                return Err(invalid(
                    "view 的 title 或 slot 无效",
                    "slot 使用 home-card、project-tab、project-engine 或 sidebar-panel",
                ));
            }
            if let Some(builtin_id) = view.entry.strip_prefix("builtin:") {
                if source != "builtin" {
                    return Err(invalid(
                        "第三方插件不能使用 builtin: 视图",
                        "第三方视图 entry 使用插件目录内的 .html 相对路径",
                    ));
                }
                crate::contracts::validate_id(builtin_id)?;
            } else {
                let root = dir
                    .as_ref()
                    .ok_or_else(|| invalid("插件缺少目录", "重新安装插件"))?;
                let path = plugin_checked_path(root, &view.entry)?;
                if !path.is_file()
                    || path
                        .extension()
                        .and_then(|value| value.to_str())
                        .is_none_or(|ext| !ext.eq_ignore_ascii_case("html"))
                {
                    return Err(invalid(
                        "view entry 必须是插件目录内存在的 .html 文件",
                        "把视图页面放入插件目录并填写相对路径",
                    ));
                }
            }
            contributes_views.push(json!({
                "id": view.id,
                "title": view.title,
                "slot": view.slot,
                "entry": view.entry,
                "order": view.order.unwrap_or(100),
                "standalone": view.standalone.unwrap_or(false),
            }));
        }
        let mut command_ids = BTreeSet::new();
        for command in contributes.commands {
            crate::contracts::validate_id(&command.id)?;
            if !command_ids.insert(command.id.clone()) || command.title.chars().count() > 80 {
                return Err(invalid(
                    "contributes.commands id 重复或 title 过长",
                    "修正命令贡献",
                ));
            }
            let mut normalized = json!({
                "id": command.id,
                "title": command.title,
                "description": command.description,
            });
            if let Some(tool) = command.tool.as_deref() {
                if !seen_tools.contains(tool) {
                    return Err(invalid(
                        "command.tool 必须是本插件声明的工具",
                        "核对 tools 名称",
                    ));
                }
                normalized["tool"] = json!(tool);
            } else if let Some(kind) = command.dispatch_kind.as_deref() {
                let template = command.prompt_template.as_deref().unwrap_or("");
                if kind != "workbench"
                    || template.trim().is_empty()
                    || template.chars().count() > 4000
                {
                    return Err(invalid(
                        "dispatch_kind 仅支持 workbench，且 prompt_template 必填",
                        "补齐命令的 dispatch_kind 与 prompt_template",
                    ));
                }
                normalized["dispatch_kind"] = json!(kind);
                normalized["prompt_template"] = json!(template);
            } else {
                return Err(invalid(
                    "command 需要 tool 或 dispatch_kind + prompt_template",
                    "补齐命令绑定",
                ));
            }
            contributes_commands.push(normalized);
        }
    }

    let mcp_config = match mcp_manifest {
        Some(mcp) => {
            if runtime_manifest.kind != "mcp" {
                return Err(invalid(
                    "只有 runtime.kind=mcp 才能配置 mcp",
                    "调整 runtime.kind 或移除 mcp 字段",
                ));
            }
            if runtime_manifest.command.is_some() || !runtime_manifest.args.is_empty() {
                return Err(invalid(
                    "mcp 插件不能同时配置 runtime.command/args",
                    "mcp 配置放入 mcp 对象",
                ));
            }
            let timeout_ms = mcp.timeout_ms.unwrap_or(8000);
            if !(1000..=30000).contains(&timeout_ms) {
                return Err(invalid("mcp.timeout_ms 必须在 1000..=30000", "调整超时"));
            }
            match mcp.transport.as_str() {
                "stdio" => {
                    let command = mcp.command.unwrap_or_default();
                    if command.trim().is_empty()
                        || command.len() > 300
                        || mcp.args.len() > 32
                        || mcp.args.iter().any(|arg| arg.len() > 500)
                    {
                        return Err(invalid(
                            "mcp stdio 需要有效 command，args 最多 32 项且每项 <= 500 字符",
                            "修正 mcp.command 与 mcp.args",
                        ));
                    }
                    if mcp.url.is_some() {
                        return Err(invalid("mcp stdio 不能配置 url", "移除 url"));
                    }
                    if let Some(cwd) = mcp.cwd.as_deref() {
                        let root = dir
                            .as_ref()
                            .ok_or_else(|| invalid("插件缺少目录", "重新安装插件"))?;
                        let path = plugin_checked_path(root, cwd)?;
                        if !path.is_dir() {
                            return Err(invalid("mcp.cwd 必须是插件目录内的目录", "修正 cwd"));
                        }
                    }
                    Some(McpConfig {
                        transport: "stdio".into(),
                        command: Some(command),
                        args: mcp.args,
                        cwd: mcp.cwd,
                        url: None,
                        timeout_ms,
                    })
                }
                "http" => {
                    let url = mcp.url.unwrap_or_default();
                    if let Err(message) = mcp_client::validate_loopback_url(&url) {
                        return Err(invalid(message, "mcp.url 只允许 loopback http 地址"));
                    }
                    if mcp.command.is_some() || !mcp.args.is_empty() || mcp.cwd.is_some() {
                        return Err(invalid("mcp http 不能配置 command/args/cwd", "只填写 url"));
                    }
                    Some(McpConfig {
                        transport: "http".into(),
                        command: None,
                        args: Vec::new(),
                        cwd: None,
                        url: Some(url),
                        timeout_ms,
                    })
                }
                other => {
                    return Err(invalid(
                        format!("未知 mcp.transport {other}"),
                        "transport 使用 stdio 或 http",
                    ));
                }
            }
        }
        None => None,
    };

    let runtime = match runtime_manifest.kind.as_str() {
        "declarative" => {
            if runtime_manifest.command.is_some()
                || !runtime_manifest.args.is_empty()
                || mcp_config.is_some()
            {
                return Err(invalid(
                    "声明式插件不能配置 command 或 args",
                    "声明式插件只读取插件目录中的 JSON 数据",
                ));
            }
            Runtime::Declarative
        }
        "process" => {
            let command = runtime_manifest.command.unwrap_or_default();
            if command.trim().is_empty()
                || command.len() > 300
                || runtime_manifest.args.len() > 32
                || runtime_manifest.args.iter().any(|arg| arg.len() > 500)
                || mcp_config.is_some()
            {
                return Err(invalid(
                    "进程插件缺少有效 command 或参数过长",
                    "runtime.kind=process 需要 command 与可选 args",
                ));
            }
            Runtime::Process {
                command,
                args: runtime_manifest.args,
            }
        }
        "mcp" => {
            if mcp_config.is_none() {
                return Err(invalid(
                    "runtime.kind=mcp 必须提供 mcp 对象",
                    "在 plugin.json 中添加 mcp 配置",
                ));
            }
            Runtime::Declarative
        }
        "slot" => {
            if !is_v2
                || runtime_manifest.command.is_some()
                || !runtime_manifest.args.is_empty()
                || mcp_config.is_some()
            {
                return Err(invalid(
                    "slot 插件无需后台进程，不能配置 command/args/mcp",
                    "仅声明 contributes.views、skills 与可选静态数据",
                ));
            }
            Runtime::Declarative
        }
        other => {
            return Err(invalid(
                format!("未知插件运行方式 {other}"),
                "runtime.kind 使用 declarative、process、mcp 或 slot",
            ));
        }
    };
    if dir.is_none() && !matches!(runtime, Runtime::Builtin) {
        return Err(invalid("插件缺少目录", "重新安装插件"));
    }
    Ok(PluginEntry {
        id,
        name: name.trim().to_owned(),
        version: version.trim().to_owned(),
        description: description.trim().to_owned(),
        source: source.to_owned(),
        scope,
        protocol,
        pack: pack.unwrap_or_else(|| "community".into()),
        runtime_kind: runtime_manifest.kind.clone(),
        enabled,
        capabilities,
        capability_names,
        tools,
        skills,
        contributes: json!({"views": contributes_views, "commands": contributes_commands}),
        mcp: mcp_config,
        runtime,
        dir,
        error: None,
    })
}

pub(super) fn builtin(id: &str) -> PluginEntry {
    let (name, description, capabilities) = match id {
        "local-todos" => (
            "本地待办",
            "人的待办：快速记录、截止时间、优先级与完成状态。",
            vec!["todos", "metrics"],
        ),
        "local-inbox" => (
            "本地消息",
            "工作台本地消息与通知；第三方消息插件可替换或并行提供。",
            vec!["notifications", "metrics"],
        ),
        "pm-tasks" => (
            "PM Agent 任务",
            "PM Studio 原有任务：由 Agent 宿主执行、验收并保留阶段记录。",
            vec!["tasks", "notifications", "metrics"],
        ),
        "pm-documents" => (
            "PM 文档",
            "项目内 PRD 与知识文档，向工作台贡献文档指标与待复核通知。",
            vec!["notifications", "metrics"],
        ),
        "pm-prototypes" => (
            "PM 原型",
            "项目内原型与画布，向工作台贡献原型指标与待复核通知。",
            vec!["notifications", "metrics"],
        ),
        "pm-discovery" => (
            "PM 调研",
            "调研结论与设计取舍：已确认事实、外部实证与模型先验推断的决策卡。",
            vec!["notifications", "metrics"],
        ),
        "pm-verify" => (
            "PM 验收",
            "规则覆盖矩阵与复盘飞轮：串联 PRD 规则、原型自测与 M4 交付证据。",
            vec!["notifications", "metrics"],
        ),
        _ => ("未知插件", "", vec![]),
    };
    let views = match id {
        "pm-tasks" => json!([{
            "id": "tasks", "title": "引擎任务", "slot": "project-engine",
            "entry": "builtin:pm-tasks", "order": 90, "standalone": false
        }]),
        "pm-documents" => json!([{
            "id": "overview", "title": "概览", "slot": "project-tab",
            "entry": "builtin:pm-overview", "order": 5, "standalone": false
        }, {
            "id": "features", "title": "清单", "slot": "project-tab",
            "entry": "builtin:pm-features", "order": 14, "standalone": false
        }, {
            "id": "flows", "title": "流程", "slot": "project-tab",
            "entry": "builtin:pm-flows", "order": 17, "standalone": false
        }, {
            "id": "docs", "title": "文档", "slot": "project-tab",
            "entry": "builtin:pm-documents", "order": 20, "standalone": false
        }]),
        "pm-prototypes" => json!([{
            "id": "designs", "title": "原型", "slot": "project-tab",
            "entry": "builtin:pm-prototypes", "order": 30, "standalone": true
        }]),
        "pm-discovery" => json!([{
            "id": "discovery", "title": "调研", "slot": "project-tab",
            "entry": "builtin:pm-discovery", "order": 10, "standalone": false
        }]),
        "pm-verify" => json!([{
            "id": "verify", "title": "验收", "slot": "project-tab",
            "entry": "builtin:pm-verify", "order": 40, "standalone": false
        }]),
        _ => json!([]),
    };
    let mut caps = Map::new();
    for capability in &capabilities {
        caps.insert((*capability).to_owned(), Value::Bool(true));
    }
    PluginEntry {
        id: id.to_owned(),
        name: name.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        description: description.to_owned(),
        source: "builtin".to_owned(),
        scope: if id.starts_with("local-") {
            "personal"
        } else {
            "project"
        }
        .to_owned(),
        protocol: LATEST_PROTOCOL_VERSION,
        pack: "pm".to_owned(),
        runtime_kind: "builtin".to_owned(),
        enabled: true,
        capabilities: caps,
        capability_names: capabilities.into_iter().map(str::to_owned).collect(),
        tools: Vec::new(),
        skills: Vec::new(),
        contributes: json!({"views": views, "commands": []}),
        mcp: None,
        runtime: Runtime::Builtin,
        dir: None,
        error: None,
    }
}

pub(super) fn builtin_plugins() -> Vec<PluginEntry> {
    [
        "local-todos",
        "local-inbox",
        "pm-tasks",
        "pm-documents",
        "pm-prototypes",
        "pm-discovery",
        "pm-verify",
    ]
    .into_iter()
    .map(builtin)
    .collect()
}

pub(super) fn preferences_path(workbench: &Path) -> PathBuf {
    workbench.join("preferences.json")
}

pub(super) fn load_disabled(workbench: &Path) -> StudioResult<BTreeSet<String>> {
    let value = load_json_or_default(
        &preferences_path(workbench),
        json!({"schema_version": 1, "disabled": []}),
    )?;
    let mut disabled = BTreeSet::new();
    if let Some(items) = value.get("disabled").and_then(Value::as_array) {
        for item in items {
            if let Some(id) = item.as_str() {
                disabled.insert(id.to_owned());
            }
        }
    }
    Ok(disabled)
}

pub(super) fn save_disabled(workbench: &Path, disabled: &BTreeSet<String>) -> StudioResult<()> {
    write_json(
        &preferences_path(workbench),
        &json!({"schema_version": 1, "disabled": disabled.iter().collect::<Vec<_>>()}),
    )
}

pub(super) fn load_plugins(workbench: &Path) -> StudioResult<Vec<PluginEntry>> {
    let disabled = load_disabled(workbench)?;
    let mut plugins = builtin_plugins();
    for plugin in &mut plugins {
        plugin.enabled = !disabled.contains(&plugin.id);
    }
    let dir = plugins_dir(workbench);
    if dir.is_dir() {
        let mut entries = fs::read_dir(&dir)?
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .collect::<Vec<_>>();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let manifest_path = path.join("plugin.json");
            if !manifest_path.is_file() {
                continue;
            }
            match fs::read(&manifest_path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).ok())
                .map(|manifest| {
                    let enabled = !disabled.contains(&manifest.id);
                    manifest_to_entry(manifest, "declarative", Some(path.clone()), enabled)
                }) {
                Some(Ok(mut plugin)) => {
                    plugin.source = plugin.runtime_kind.clone();
                    plugins.push(plugin);
                }
                Some(Err(error)) => plugins.push(PluginEntry {
                    id: name.clone(),
                    name: name.clone(),
                    version: "0".into(),
                    description: String::new(),
                    source: "invalid".into(),
                    scope: "personal".into(),
                    protocol: PROTOCOL_VERSION,
                    pack: "invalid".into(),
                    runtime_kind: "invalid".into(),
                    enabled: false,
                    capabilities: Map::new(),
                    capability_names: Vec::new(),
                    tools: Vec::new(),
                    skills: Vec::new(),
                    contributes: json!({"views": [], "commands": []}),
                    mcp: None,
                    runtime: Runtime::Declarative,
                    dir: Some(path),
                    error: Some(error.message),
                }),
                None => plugins.push(PluginEntry {
                    id: name.clone(),
                    name: name.clone(),
                    version: "0".into(),
                    description: String::new(),
                    source: "invalid".into(),
                    scope: "personal".into(),
                    protocol: PROTOCOL_VERSION,
                    pack: "invalid".into(),
                    runtime_kind: "invalid".into(),
                    enabled: false,
                    capabilities: Map::new(),
                    capability_names: Vec::new(),
                    tools: Vec::new(),
                    skills: Vec::new(),
                    contributes: json!({"views": [], "commands": []}),
                    mcp: None,
                    runtime: Runtime::Declarative,
                    dir: Some(path),
                    error: Some("plugin.json 无法解析".into()),
                }),
            }
        }
    }
    Ok(plugins)
}

pub(super) fn process_call(
    plugin: &PluginEntry,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let (command, args) = match &plugin.runtime {
        Runtime::Process { command, args } => (command, args),
        _ => return Err("插件不是进程插件".into()),
    };
    let dir = plugin
        .dir
        .as_ref()
        .ok_or_else(|| "插件缺少目录".to_owned())?;
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let line = serde_json::to_string(&request).map_err(|error| error.to_string())?;
    let mut child = Command::new(command)
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("无法启动插件 {}：{error}", plugin.id))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(line.as_bytes())
            .and_then(|_| stdin.write_all(b"\n"))
            .map_err(|error| format!("写入插件失败：{error}"))?;
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_thread = thread::spawn(move || {
        let mut output = Vec::new();
        if let Some(mut stream) = stdout {
            let _ = stream.read_to_end(&mut output);
        }
        output
    });
    let stderr_thread = thread::spawn(move || {
        let mut output = Vec::new();
        if let Some(mut stream) = stderr {
            let _ = stream.read_to_end(&mut output);
        }
        output
    });
    let started = SystemTime::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed().unwrap_or_default() > PROCESS_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("插件 {} 响应超过 3 秒", plugin.id));
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(format!("等待插件失败：{error}")),
        }
    };
    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    if !status.success() {
        return Err(format!(
            "插件 {} 退出失败：{}",
            plugin.id,
            String::from_utf8_lossy(&stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&stdout);
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .ok_or_else(|| format!("插件 {} 没有返回 JSON-RPC 结果", plugin.id))?;
    let response: Value =
        serde_json::from_str(line).map_err(|error| format!("插件返回不是 JSON：{error}"))?;
    if let Some(error) = response.get("error") {
        return Err(format!("插件返回错误：{error}"));
    }
    Ok(response.get("result").cloned().unwrap_or(Value::Null))
}

pub(super) fn declarative_value(plugin: &PluginEntry, capability: &str) -> Result<Value, String> {
    let dir = plugin
        .dir
        .as_ref()
        .ok_or_else(|| "插件缺少目录".to_owned())?;
    let file = plugin
        .capability_file(capability)
        .map_err(|error| error.message)?;
    let relative = safe_relative(&file).map_err(|error| error.message)?;
    let path = dir.join(relative);
    if !path.exists() {
        return Ok(json!({"items": []}));
    }
    read_json(&path, MAX_DATA_BYTES).map_err(|error| error.message)
}

pub(super) fn declarative_todos_path(plugin: &PluginEntry) -> Result<PathBuf, String> {
    let dir = plugin
        .dir
        .as_ref()
        .ok_or_else(|| "插件缺少目录".to_owned())?;
    let file = plugin
        .capability_file("todos")
        .map_err(|error| error.message)?;
    Ok(dir.join(safe_relative(&file).map_err(|error| error.message)?))
}

pub(super) fn process_snapshot(plugin: &PluginEntry) -> Result<Value, String> {
    process_call(plugin, "snapshot", json!({}))
}

pub(super) fn plugin_snapshot(plugin: &PluginEntry) -> Result<Value, String> {
    match &plugin.runtime {
        Runtime::Declarative => {
            let mut snapshot = Map::new();
            if plugin.supports("todos") {
                let value = declarative_value(plugin, "todos")?;
                snapshot.insert("todos".into(), Value::Array(extract_items(&value)));
            }
            if plugin.supports("notifications") {
                let value = declarative_value(plugin, "notifications")?;
                snapshot.insert("notifications".into(), Value::Array(extract_items(&value)));
            }
            if plugin.supports("tasks") {
                let value = declarative_value(plugin, "tasks")?;
                snapshot.insert("tasks".into(), Value::Array(extract_items(&value)));
            }
            if plugin.supports("metrics") {
                let value = declarative_value(plugin, "metrics")?;
                snapshot.insert("metrics".into(), Value::Array(extract_items(&value)));
            }
            if plugin.supports("cards") {
                let value = declarative_value(plugin, "cards")?;
                snapshot.insert("cards".into(), value);
            }
            Ok(Value::Object(snapshot))
        }
        Runtime::Process { .. } => {
            let value = process_snapshot(plugin)?;
            if !value.is_object() {
                return Err("插件 snapshot 必须返回对象".into());
            }
            Ok(value)
        }
        Runtime::Builtin => Ok(json!({})),
    }
}
