use super::*;
use crate::contracts::{StudioResult, digest};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    env,
    fs::{self},
    path::{Path, PathBuf},
};

pub(super) fn project_key(root: &Path) -> String {
    digest(root.to_string_lossy().as_bytes())[..24].to_owned()
}

pub(super) fn discover_projects(root: &Path, explicit: &[String], home: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut seen = BTreeSet::new();
    let mut add = |path: PathBuf| {
        if paths.len() >= 30 {
            return;
        }
        if let Ok(canonical) = path.canonicalize()
            && canonical.join(".pm-studio/project.json").is_file()
            && seen.insert(canonical.clone())
        {
            paths.push(canonical);
        }
    };
    if !explicit.is_empty() {
        for path in explicit {
            if path.len() > 4096 || path.contains('\0') {
                continue;
            }
            let candidate = PathBuf::from(path);
            let candidate = if candidate.is_absolute() {
                candidate
            } else {
                root.join(candidate)
            };
            add(candidate);
        }
    } else {
        add(root.to_path_buf());
        let recent = home.join("recent.json");
        if recent.is_file()
            && let Ok(value) = read_json(&recent, 128 * 1024)
            && let Some(items) = value.get("paths").and_then(Value::as_array)
        {
            for item in items {
                if let Some(path) = item.as_str() {
                    add(PathBuf::from(path));
                }
            }
        }
    }
    paths
}

pub(super) struct ProjectView {
    pub(super) root: PathBuf,
    pub(super) key: String,
    pub(super) data: Value,
}

pub(super) fn read_projects(roots: &[PathBuf], warnings: &mut Vec<String>) -> Vec<ProjectView> {
    let mut projects = Vec::new();
    for root in roots {
        match studio::home_project(root) {
            Ok(data) => projects.push(ProjectView {
                key: project_key(root),
                root: root.clone(),
                data,
            }),
            Err(error) => warnings.push(format!(
                "项目 {} 暂时无法读取（{}）",
                root.display(),
                error.code
            )),
        }
    }
    projects
}

pub(super) fn task_title(goal: &str) -> String {
    let goal = goal.trim();
    let lead = goal.split(['：', '。', '；', '\n']).next().unwrap_or(goal);
    let chosen = if lead.chars().count() >= 6 && lead.len() < goal.len() {
        lead
    } else {
        goal
    };
    if chosen.chars().count() > 80 {
        format!("{}…", chosen.chars().take(80).collect::<String>())
    } else {
        chosen.to_owned()
    }
}

pub(super) fn request_task(
    item: &Value,
    project_key: Option<&str>,
    project_name: &str,
    project_root: Option<&str>,
    scope: &str,
) -> Option<Value> {
    let status = item["status"].as_str().unwrap_or("");
    if !matches!(status, "pending" | "claimed") || item["kind"].as_str() == Some("canvas") {
        return None;
    }
    let id = item["id"].as_str()?;
    let prompt = item["prompt"].as_str().unwrap_or("工作台派单");
    let title_value: String = prompt.chars().take(80).collect();
    let created = item["created_at"].as_u64().unwrap_or(0);
    let target = &item["target"];
    let next_action = [
        target["file"].as_str(),
        target["anchor"].as_str(),
        target["board_id"].as_str(),
        target["directory"].as_str(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let key = match project_key {
        Some(key) => format!("pm-tasks:request:{key}:{id}"),
        None => format!("pm-tasks:personal:{id}"),
    };
    let route = project_key.map(|key| json!({"project": key, "page": "workbench", "id": id}));
    Some(json!({
        "id": id,
        "key": key,
        "plugin": "pm-tasks",
        "title": format!("派单：{}", title_value),
        "goal": prompt,
        "status": status,
        "stage": "workbench",
        "project": project_key,
        "project_name": project_name,
        "project_root": project_root,
        "next_action": next_action,
        "updated": created,
        "needs_action": status == "pending",
        "agent": true,
        "workbench_request": {
            "id": id,
            "kind": item["kind"],
            "status": status,
            "lease_expires_at": item["lease_expires_at"],
            "scope": scope,
            "project_root": project_root,
            "target": item["target"],
            "created_at": created,
        },
        "route": route,
    }))
}

pub(super) fn project_contributions(
    project: &ProjectView,
    enabled: &BTreeSet<String>,
    notifications: &mut Vec<Value>,
    tasks: &mut Vec<Value>,
) -> Value {
    let data = &project.data;
    let name = data
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("未命名项目");
    let project_id = data.get("id").and_then(Value::as_str).unwrap_or("");
    let mode = data.get("mode").and_then(Value::as_str).unwrap_or("");
    let revision = data.get("revision").and_then(Value::as_str).unwrap_or("");
    let task_items = data
        .get("tasks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let docs = data
        .get("docs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let artifacts = data
        .get("artifacts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let directories = data
        .get("directories")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut updated = 0u64;
    let mut active_tasks = 0usize;
    let mut needs_action = 0usize;
    let mut waiting_input = 0usize;
    let mut blocked = 0usize;
    let mut failed = 0usize;
    let mut completed = 0usize;
    let mut pending_doc_artifacts = 0usize;
    let mut pending_prototype_artifacts = 0usize;

    for task in &task_items {
        let id = task.get("id").and_then(Value::as_str).unwrap_or("");
        let contract = task.get("contract").cloned().unwrap_or_else(|| json!({}));
        let goal = contract
            .get("goal")
            .and_then(Value::as_str)
            .unwrap_or("未命名任务");
        let status = task
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("running");
        let stage = task.get("stage").and_then(Value::as_str).unwrap_or("");
        let task_updated = task.get("updated").and_then(Value::as_u64).unwrap_or(0);
        updated = updated.max(task_updated);
        let stale = task
            .get("stale")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let issues = task
            .get("issues")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let history = task
            .get("history")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let next_action = history
            .last()
            .and_then(|item| item.get("summary"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let review = status == "completed" && (stale > 0 || issues > 0);
        let action = matches!(status, "waiting_input" | "waiting_capability" | "failed") || review;
        if status == "running" || action {
            active_tasks += 1;
        }
        if action {
            needs_action += 1;
        }
        match status {
            "waiting_input" => waiting_input += 1,
            "waiting_capability" | "blocked" => blocked += 1,
            "failed" => failed += 1,
            "completed" => completed += 1,
            _ => {}
        }
        let route = json!({
            "project": project.key,
            "page": "task",
            "id": id,
        });
        if enabled.contains("pm-tasks") {
            let title = task_title(goal);
            tasks.push(json!({
                "id": id,
                "key": format!("pm-tasks:{project_key}:{id}", project_key = project.key),
                "plugin": "pm-tasks",
                "title": title,
                "goal": goal,
                "status": status,
                "stage": stage,
                "project": project.key,
                "project_name": name,
                "project_root": project.root.display().to_string(),
                "next_action": next_action,
                "updated": task_updated,
                "needs_action": action,
                "agent": true,
                "route": route,
            }));
            if action {
                let (kind_title, severity, tag) = if review {
                    ("任务待复核", "warning", "review")
                } else {
                    match status {
                        "waiting_input" => ("任务等待输入", "warning", "waiting_input"),
                        "waiting_capability" => ("任务缺少能力", "warning", "waiting_capability"),
                        "failed" => ("任务失败", "error", "failed"),
                        _ => ("任务需要处理", "warning", "action"),
                    }
                };
                let id_key = format!("task-{}-{id}-{tag}", project.key);
                notifications.push(json!({
                    "id": id_key,
                    "key": format!("pm-tasks:{id_key}"),
                    "plugin": "pm-tasks",
                    "title": format!("{kind_title}：{}", task_title(goal)),
                    "summary": if next_action.is_empty() { goal } else { next_action.as_str() },
                    "kind": "task",
                    "severity": severity,
                    "source": name,
                    "link": null,
                    "route": route,
                    "time": task_updated,
                    "read": false,
                    "archived": false,
                }));
            }
        }
    }

    // pm-tasks 内置插件贡献：pending / claimed 的画布指令作为 Agent 任务（停用 pm-tasks 即隐藏）。
    if enabled.contains("pm-tasks") {
        for directory in &directories {
            let Some(directory) = directory.as_str() else {
                continue;
            };
            let path = project.root.join(format!(
                ".pm-studio/canvas/{}/requests.json",
                &crate::contracts::digest(directory.as_bytes())[..20]
            ));
            let Ok(bytes) = fs::read(&path) else { continue };
            let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            for request in value["requests"].as_array().into_iter().flatten() {
                let status = request["status"].as_str().unwrap_or("");
                if !matches!(status, "pending" | "claimed") {
                    continue;
                }
                let id = request["id"].as_str().unwrap_or("");
                let prompt = request["prompt"].as_str().unwrap_or("画布指令");
                let title: String = prompt.chars().take(80).collect();
                let created = request["created_at"].as_u64().unwrap_or(0);
                updated = updated.max(created);
                tasks.push(json!({
                    "id": id,
                    "key": format!("pm-tasks:canvas:{}:{}", project.key, id),
                    "plugin": "pm-tasks",
                    "title": format!("画布指令：{}", title),
                    "goal": prompt,
                    "status": status,
                    "stage": "canvas",
                    "project": project.key,
                    "project_name": name,
                    "project_root": project.root.display().to_string(),
                    "next_action": request["file"].as_str().unwrap_or(""),
                    "updated": created,
                    "needs_action": status == "pending",
                    "agent": true,
                    "canvas_request": {
                        "id": id,
                        "file": request["file"],
                        "board_id": request["board_id"],
                        "targets": request["targets"],
                        "snippet": request["snippet"],
                        "lease_expires_at": request["lease_expires_at"],
                    },
                    "route": {"project": project.key, "page": "prototype", "id": id},
                }));
            }
        }
        for request in crate::workbench::requests::read_project_requests(&project.root) {
            if let Some(task) = request_task(
                &request,
                Some(project.key.as_str()),
                name,
                Some(project.root.display().to_string().as_str()),
                "project",
            ) {
                updated = updated.max(task["updated"].as_u64().unwrap_or(0));
                tasks.push(task);
            }
        }
    }

    for doc in &docs {
        updated = updated.max(doc.get("updated").and_then(Value::as_u64).unwrap_or(0));
    }

    for artifact in &artifacts {
        let id = artifact.get("id").and_then(Value::as_str).unwrap_or("");
        let path = artifact.get("path").and_then(Value::as_str).unwrap_or("");
        let kind = artifact.get("kind").and_then(Value::as_str).unwrap_or("");
        let progress = artifact
            .get("progress")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let state = progress
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("pending");
        if matches!(state, "pending" | "unreadable") {
            let (plugin, label) = match kind {
                "document" => {
                    pending_doc_artifacts += 1;
                    ("pm-documents", "文档待复核")
                }
                "prototype" => {
                    pending_prototype_artifacts += 1;
                    ("pm-prototypes", "原型待复核")
                }
                _ => ("pm-tasks", "产物待复核"),
            };
            if enabled.contains(plugin) {
                let checks = progress
                    .get("missing_or_failed_checks")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("、")
                    })
                    .unwrap_or_default();
                let summary = if checks.is_empty() {
                    path.to_owned()
                } else {
                    format!("{path} · {checks}")
                };
                let id_key = format!("artifact-{}-{id}-{state}", project.key);
                notifications.push(json!({
                    "id": id_key,
                    "key": format!("{plugin}:{id_key}"),
                    "plugin": plugin,
                    "title": format!("{label}：{}", if path.is_empty() { id } else { path }),
                    "summary": summary,
                    "kind": "review",
                    "severity": if state == "unreadable" { "error" } else { "warning" },
                    "source": name,
                    "link": null,
                    "route": {
                        "project": project.key,
                        "page": "review",
                        "id": id,
                    },
                    "time": updated,
                    "read": false,
                    "archived": false,
                }));
            }
        }
    }

    let pending_review = artifacts
        .iter()
        .filter(|artifact| {
            matches!(
                artifact
                    .get("progress")
                    .and_then(|value| value.get("state"))
                    .and_then(Value::as_str),
                Some("pending" | "unreadable")
            )
        })
        .count();
    let prototypes = directories.len().max(
        artifacts
            .iter()
            .filter(|artifact| artifact.get("kind").and_then(Value::as_str) == Some("prototype"))
            .count(),
    );
    json!({
        "key": project.key,
        "root": project.root.display().to_string(),
        "name": name,
        "id": project_id,
        "mode": mode,
        "revision": revision,
        "tasks": task_items.len(),
        "active_tasks": active_tasks,
        "needs_action": needs_action,
        "waiting_input": waiting_input,
        "blocked": blocked,
        "failed": failed,
        "completed": completed,
        "docs": docs.len(),
        "artifacts": artifacts.len(),
        "prototypes": prototypes,
        "pending_docs": pending_doc_artifacts,
        "pending_prototypes": pending_prototype_artifacts,
        "pending_review": pending_review,
        "updated": updated,
    })
}

pub fn home(root: &Path, input: &WorkbenchHomeInput) -> StudioResult<Value> {
    let home_dir = personal_home()?;
    let workbench = workbench_dir()?;
    let plugins = load_plugins(&workbench)?;
    let enabled = plugins
        .iter()
        .filter(|plugin| plugin.enabled)
        .map(|plugin| plugin.id.clone())
        .collect::<BTreeSet<_>>();
    let state = load_notification_state(&workbench)?;
    let mut warnings = Vec::new();
    let mut notifications = Vec::new();
    let mut todos = Vec::new();
    let mut tasks = Vec::new();
    let mut metrics = Vec::new();
    let mut custom_cards = Vec::new();
    let roots = discover_projects(root, &input.projects, &home_dir);
    let projects = read_projects(&roots, &mut warnings);
    let mut project_summaries = Vec::new();
    for project in &projects {
        project_summaries.push(project_contributions(
            project,
            &enabled,
            &mut notifications,
            &mut tasks,
        ));
    }
    if enabled.contains("pm-tasks") {
        for request in crate::workbench::requests::read_personal_requests() {
            if let Some(task) = request_task(&request, None, "个人派单", None, "personal") {
                tasks.push(task);
            }
        }
    }
    if enabled.contains("pm-tasks") {
        let active_projects = project_summaries
            .iter()
            .filter(|project| {
                project
                    .get("active_tasks")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    > 0
                    || project
                        .get("needs_action")
                        .and_then(Value::as_u64)
                        .unwrap_or(0)
                        > 0
            })
            .count();
        metrics.push(json!({
            "key": "pm-tasks:projects_active",
            "plugin": "pm-tasks",
            "label": "活跃项目",
            "value": active_projects,
            "unit": "个",
            "detail": format!("共 {} 个项目", project_summaries.len()),
            "tone": "",
            "link": null,
        }));
        let active = sum_field(&project_summaries, "active_tasks");
        let needs_action = sum_field(&project_summaries, "needs_action");
        metrics.push(json!({
            "key": "pm-tasks:agent_tasks_active",
            "plugin": "pm-tasks",
            "label": "活跃 Agent 任务",
            "value": active,
            "unit": "项",
            "detail": format!("待我处理 {needs_action} 项"),
            "tone": "",
            "link": null,
        }));
        metrics.push(json!({
            "key": "pm-tasks:agent_tasks_needs_action",
            "plugin": "pm-tasks",
            "label": "待我处理的 Agent 任务",
            "value": needs_action,
            "unit": "项",
            "detail": format!(
                "等待输入 {} · 受阻 {} · 失败 {}",
                sum_field(&project_summaries, "waiting_input"),
                sum_field(&project_summaries, "blocked"),
                sum_field(&project_summaries, "failed")
            ),
            "tone": if needs_action > 0 { "warning" } else { "" },
            "link": null,
        }));
    }
    if enabled.contains("pm-documents") {
        let pending = sum_field(&project_summaries, "pending_docs");
        metrics.push(json!({
            "key": "pm-documents:documents",
            "plugin": "pm-documents",
            "label": "项目文档",
            "value": sum_field(&project_summaries, "docs"),
            "unit": "份",
            "detail": format!("共 {} 个项目", project_summaries.len()),
            "tone": "",
            "link": null,
        }));
        if pending > 0 {
            metrics.push(json!({
                "key": "pm-documents:pending_review",
                "plugin": "pm-documents",
                "label": "待复核文档",
                "value": pending,
                "unit": "项",
                "detail": "按当前项目汇总",
                "tone": "warning",
                "link": null,
            }));
        }
    }
    if enabled.contains("pm-prototypes") {
        let pending = sum_field(&project_summaries, "pending_prototypes");
        metrics.push(json!({
            "key": "pm-prototypes:prototypes",
            "plugin": "pm-prototypes",
            "label": "项目原型",
            "value": sum_field(&project_summaries, "prototypes"),
            "unit": "套",
            "detail": format!("共 {} 个项目", project_summaries.len()),
            "tone": "",
            "link": null,
        }));
        if pending > 0 {
            metrics.push(json!({
                "key": "pm-prototypes:pending_review",
                "plugin": "pm-prototypes",
                "label": "待复核原型",
                "value": pending,
                "unit": "项",
                "detail": "按当前项目汇总",
                "tone": "warning",
                "link": null,
            }));
        }
    }
    if enabled.contains("local-todos") {
        let items = load_items_file(&local_todos_path(&workbench))?;
        for (index, item) in items.iter().enumerate() {
            if let Some(todo) = normalize_todo(item, "local-todos", index) {
                todos.push(todo);
            }
        }
        let open = todos
            .iter()
            .filter(|todo| todo.get("status").and_then(Value::as_str) != Some("done"))
            .count();
        let done = todos.len().saturating_sub(open);
        metrics.push(json!({
            "key": "local-todos:open",
            "plugin": "local-todos",
            "label": "未完成待办",
            "value": open,
            "unit": "项",
            "detail": "由你完成，不属于 Agent 任务",
            "tone": if open > 0 { "warning" } else { "" },
            "link": null,
        }));
        metrics.push(json!({
            "key": "local-todos:done",
            "plugin": "local-todos",
            "label": "已完成待办",
            "value": done,
            "unit": "项",
            "detail": "本地待办记录",
            "tone": "",
            "link": null,
        }));
    }
    if enabled.contains("local-inbox") {
        let items = load_items_file(&local_inbox_path(&workbench))?;
        for (index, item) in items.iter().enumerate() {
            if let Some(notification) = normalize_notification(item, "local-inbox", index) {
                notifications.push(notification);
            }
        }
    }
    for plugin in &plugins {
        if !plugin.enabled || matches!(plugin.runtime, Runtime::Builtin) {
            continue;
        }
        if plugin.supports("todos") && !enabled.contains(&plugin.id) {
            continue;
        }
        collect_plugin_snapshot(
            plugin,
            &mut notifications,
            &mut todos,
            &mut tasks,
            &mut metrics,
            &mut custom_cards,
            &mut warnings,
        );
    }
    notifications = notifications
        .into_iter()
        .filter_map(|item| apply_notification_state(item, &state))
        .collect();
    notifications = dedupe_by_key(notifications);
    sort_notifications(&mut notifications);
    notifications.truncate(MAX_HOME_ITEMS);
    todos = dedupe_by_key(todos);
    sort_todos(&mut todos);
    todos.truncate(MAX_HOME_ITEMS);
    tasks = dedupe_by_key(tasks);
    sort_tasks(&mut tasks);
    tasks.truncate(MAX_HOME_ITEMS);
    if enabled.contains("local-inbox") {
        let unread = notifications
            .iter()
            .filter(|item| {
                item.get("plugin").and_then(Value::as_str) == Some("local-inbox")
                    && !item.get("read").and_then(Value::as_bool).unwrap_or(false)
            })
            .count();
        metrics.push(json!({
            "key": "local-inbox:unread",
            "plugin": "local-inbox",
            "label": "未读本地消息",
            "value": unread,
            "unit": "条",
            "detail": "本地消息插件",
            "tone": if unread > 0 { "warning" } else { "" },
            "link": null,
        }));
    }
    project_summaries.sort_by(|a, b| {
        b.get("updated")
            .and_then(Value::as_u64)
            .cmp(&a.get("updated").and_then(Value::as_u64))
    });
    let unread = notifications
        .iter()
        .filter(|item| !item.get("read").and_then(Value::as_bool).unwrap_or(false))
        .count();
    let todos_open = todos
        .iter()
        .filter(|item| item.get("status").and_then(Value::as_str) != Some("done"))
        .count();
    let tasks_action = tasks
        .iter()
        .filter(|item| {
            item.get("needs_action")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .count();
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "protocol": PROTOCOL_VERSION,
        "generated_at": now_ms(),
        "scope": "personal",
        "plugins": plugins.iter().map(PluginEntry::info).collect::<Vec<_>>(),
        "projects": project_summaries,
        "notifications": notifications,
        "todos": todos,
        "tasks": tasks,
        "metrics": metrics,
        "custom_cards": custom_cards,
        "counts": {
            "notifications_unread": unread,
            "todos_open": todos_open,
            "tasks_action": tasks_action,
            "projects": project_summaries.len(),
        },
        "warnings": warnings,
    }))
}
