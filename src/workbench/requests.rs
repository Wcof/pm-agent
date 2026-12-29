//! 契约 B：统一工作台派单总线（项目级 + 个人级 requests.json）。
//!
//! 与 design_requests 的 canvas 队列透明桥接；本文件同时提供 doc_edit 复用的 PID 文件锁。

mod lease;
mod operations;
mod scope;
use super::workbench_dir;
use crate::{
    contracts::{StudioError, StudioResult, digest, validate_id},
    design::{self, DesignRequestsInput},
};
pub use lease::renew_doc_lease_by_run;
pub(crate) use lease::{guard_doc_edit, guard_doc_replacements};
use rmcp::schemars;
use scope::{
    canvas_project_root, checked_project_root, is_initialized, normalize_root, select_store,
    validate_project_config,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const REQUEST_LEASE_MS: u64 = 300_000;
const MAX_REQUESTS: usize = 200;
const MAX_QUEUE_BYTES: usize = 4 * 1024 * 1024;
const MAX_PROMPT_CHARS: usize = 4000;
const MAX_SNIPPET_BYTES: usize = 2048;
const LOCK_WAIT_MS: u64 = 2000;

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchRequestsInput {
    /// list | create | claim | renew | release | force_release | complete | reject | cancel
    #[serde(default)]
    pub action: Option<String>,
    /// 仅省略 scope 且未指定项目根时允许回退 personal。
    #[serde(default)]
    pub scope: Option<String>,
    /// workbench | project | doc | canvas
    #[serde(default)]
    pub kind: Option<String>,
    /// pending | claimed | done | rejected | cancelled
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    /// { file, anchor, digest, snippet, directory, board_id, selectors }
    #[serde(default)]
    pub target: Option<Value>,
    /// claim 的认领者名称
    #[serde(default)]
    pub actor: Option<String>,
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    /// 由插件桥接自动标注的来源插件
    #[serde(default)]
    pub source_plugin: Option<String>,
    /// 可选：首页向指定项目派单时显式给出项目根目录
    #[serde(default)]
    pub project_root: Option<String>,
    /// 受管调用必须与显式 project_root 一起使用，核对已选项目的配置编号。
    #[serde(default)]
    pub expected_project_id: Option<String>,
    /// 可选：仅 create 的幂等操作号；同号同内容返回原派单，同号异内容 OPERATION_CONFLICT
    #[serde(default)]
    pub operation_id: Option<String>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn clock() -> String {
    let ms = now_ms();
    let mut days = (ms / 86_400_000) as i64;
    days += 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    format!("{year:04}{month:02}{day:02}")
}

fn fresh_id(state: &Value) -> String {
    for attempt in 0..1000u32 {
        let seed = format!(
            "{}:{}:{}",
            now_ms(),
            state["requests"].as_array().map_or(0, Vec::len),
            attempt
        );
        let id = format!("req-{}-{}", clock(), &digest(seed.as_bytes())[..8]);
        if !state["requests"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["id"] == id))
            && !state["operations"]
                .as_array()
                .is_some_and(|ops| ops.iter().any(|op| op["request_id"] == id))
        {
            return id;
        }
    }
    format!("req-{}", now_ms())
}

/// 通用 PID 文件锁：create_new 抢锁，死 PID 立即回收，损坏文件 30 秒后回收。
pub(crate) struct FileLock {
    path: PathBuf,
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let result = unsafe { kill(pid as i32, 0) };
        if result == 0 {
            return true;
        }
        // ESRCH（3）表示进程不存在；其余（例如 EPERM）仍视为存活。
        std::io::Error::last_os_error().raw_os_error() != Some(3)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

pub(crate) fn acquire_lock(lock_path: &Path) -> StudioResult<FileLock> {
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let started = Instant::now();
    loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(lock_path)
        {
            Ok(mut file) => {
                let _ = file.write_all(
                    json!({"pid": std::process::id(), "created_at": now_ms()})
                        .to_string()
                        .as_bytes(),
                );
                let _ = file.sync_all();
                return Ok(FileLock {
                    path: lock_path.to_path_buf(),
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let content = fs::read_to_string(lock_path).unwrap_or_default();
                let pid = serde_json::from_str::<Value>(&content)
                    .ok()
                    .and_then(|value| value.get("pid").and_then(Value::as_u64))
                    .map(|pid| pid as u32);
                if let Some(pid) = pid {
                    if pid != std::process::id() && !pid_alive(pid) {
                        let _ = fs::remove_file(lock_path);
                        continue;
                    }
                } else {
                    let stale = fs::metadata(lock_path)
                        .and_then(|metadata| metadata.modified())
                        .ok()
                        .and_then(|modified| modified.elapsed().ok())
                        .is_some_and(|elapsed| elapsed > Duration::from_secs(30));
                    if stale {
                        let _ = fs::remove_file(lock_path);
                        continue;
                    }
                }
                if started.elapsed() >= Duration::from_millis(LOCK_WAIT_MS) {
                    return Err(StudioError::new(
                        "WORKSPACE_BUSY",
                        "工作台派单队列正在写入，请稍后重试",
                        "等待其他进程完成写入后重试",
                    ));
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

pub(super) enum Store {
    Project(PathBuf),
    Personal(PathBuf),
}

impl Store {
    fn file(&self) -> PathBuf {
        match self {
            Store::Project(root) => root.join(".pm-studio/workbench/requests.json"),
            Store::Personal(dir) => dir.join("requests.json"),
        }
    }
    fn lock(&self) -> PathBuf {
        let mut value = self.file();
        value.set_extension("lock");
        value
    }
    fn project(&self) -> Option<&Path> {
        match self {
            Store::Project(root) => Some(root),
            Store::Personal(_) => None,
        }
    }
}

fn load_state(file: &Path, project: Option<&Path>) -> StudioResult<Value> {
    if !file.is_file() {
        return Ok(json!({"schema_version": 1, "requests": []}));
    }
    let bytes = crate::storage::read_limit(file, MAX_QUEUE_BYTES as u64)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
        StudioError::new(
            "INVALID_INPUT",
            "requests.json 数据损坏",
            "从备份恢复派单文件",
        )
    })?;
    if value.get("requests").and_then(Value::as_array).is_none() {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "requests.json 缺少 requests 数组",
            "从备份恢复派单文件",
        ));
    }
    scope::check_binding(project, &value)?;
    if value.get("operations").is_some()
        || value["requests"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| r.get("operation_id").is_some()))
    {
        operations::check_log(&value)?;
    }
    Ok(value)
}

/// 只过滤展示副本，写入时仍保留异地历史及对应回执。
fn load_listing(store: &Store) -> StudioResult<Value> {
    let mut state = load_state(&store.file(), store.project())?;
    if let Some(rows) = state["requests"].as_array_mut() {
        rows.retain(|item| scope::check_origin(store.project(), item).is_ok());
    }
    Ok(state)
}

fn write_state(file: &Path, state: &Value) -> StudioResult<()> {
    let bytes = serde_json::to_vec_pretty(state)?;
    if bytes.len() > MAX_QUEUE_BYTES {
        return Err(StudioError::new(
            "SIZE_LIMIT",
            "派单队列将超过 4 MiB，原记录已保留",
            "缩小本次内容或核对历史记录后再处理",
        ));
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = file.with_file_name(format!(
        ".requests-write-{}",
        &digest(format!("{}:{}", std::process::id(), now_ms()).as_bytes())[..16]
    ));
    let result = (|| -> std::io::Result<()> {
        let mut handle = fs::File::create(&temporary)?;
        handle.write_all(&bytes)?;
        handle.sync_all()?;
        fs::rename(&temporary, file)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(Into::into)
}

fn status_of(item: &Value) -> &str {
    item.get("status").and_then(Value::as_str).unwrap_or("")
}

fn find_index(state: &Value, id: &str) -> Option<usize> {
    state["requests"].as_array().and_then(|items| {
        items
            .iter()
            .position(|item| item["id"].as_str() == Some(id))
    })
}

fn require_id(input: &WorkbenchRequestsInput) -> StudioResult<&str> {
    input
        .id
        .as_deref()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| StudioError::new("INVALID_INPUT", "缺少 id", "传入派单 id"))
}

fn require_run(input: &WorkbenchRequestsInput) -> StudioResult<&str> {
    input
        .run_id
        .as_deref()
        .filter(|id| validate_id(id).is_ok())
        .ok_or_else(|| StudioError::new("INVALID_INPUT", "缺少有效 run_id", "传入 run_id"))
}

fn validate_kind(kind: &str) -> StudioResult<()> {
    if matches!(kind, "workbench" | "project" | "doc" | "canvas") {
        Ok(())
    } else {
        Err(StudioError::new(
            "INVALID_INPUT",
            "未知派单 kind",
            "kind 使用 workbench、project、doc 或 canvas",
        ))
    }
}

fn truncate_utf8(mut text: String, max: usize) -> String {
    if text.len() <= max {
        return text;
    }
    let mut cut = max;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    text
}

fn clean_target(target: Option<Value>) -> Value {
    let Some(Value::Object(map)) = target else {
        return Value::Null;
    };
    let pick = |key: &str| map.get(key).cloned().unwrap_or(Value::Null);
    let snippet = map
        .get("snippet")
        .and_then(Value::as_str)
        .map(|text| Value::String(truncate_utf8(text.to_owned(), MAX_SNIPPET_BYTES)))
        .unwrap_or(Value::Null);
    let selectors = map
        .get("selectors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    json!({
        "file": pick("file"),
        "anchor": pick("anchor"),
        "digest": pick("digest"),
        "snippet": snippet,
        "directory": pick("directory"),
        "board_id": pick("board_id"),
        "selectors": selectors,
    })
}

fn new_request(
    state: &Value,
    _root: &Path,
    input: &WorkbenchRequestsInput,
    store: &Store,
) -> StudioResult<Value> {
    let prompt = input.prompt.as_deref().unwrap_or("").trim().to_owned();
    if prompt.is_empty() || prompt.chars().count() > MAX_PROMPT_CHARS {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "prompt 必填且不超过 4000 字符",
            "填写一句话派单目标",
        ));
    }
    let kind = input.kind.as_deref().unwrap_or("workbench");
    let now = now_ms();
    let id = fresh_id(state);
    let mut request = json!({
        "id": id,
        "kind": kind,
        "status": "pending",
        "prompt": prompt,
        "project_root": store.project(),
        "source_plugin": input.source_plugin,
        "target": clean_target(input.target.clone()),
        "created_by": "human",
        "created_at": now,
        "updated_at": now,
        "claimed_by": null,
        "run_id": null,
        "lease_expires_at": null,
        "group_id": null,
        "note": null,
        "reason": null,
    });
    if let Some(operation_id) = input.operation_id.as_deref() {
        request["operation_id"] = json!(operation_id);
    }
    Ok(request)
}

fn counts(state: &Value) -> Value {
    let mut pending = 0u64;
    let mut claimed = 0u64;
    let mut done = 0u64;
    let mut rejected = 0u64;
    let mut cancelled = 0u64;
    for item in state["requests"].as_array().into_iter().flatten() {
        match status_of(item) {
            "pending" => pending += 1,
            "claimed" => claimed += 1,
            "done" => done += 1,
            "rejected" => rejected += 1,
            "cancelled" => cancelled += 1,
            _ => {}
        }
    }
    json!({"pending": pending, "claimed": claimed, "done": done, "rejected": rejected, "cancelled": cancelled})
}

fn prune(state: &mut Value) -> StudioResult<()> {
    let items = state["requests"]
        .as_array_mut()
        .expect("load_state validates requests");
    while items.len() > MAX_REQUESTS {
        if let Some(index) = items
            .iter()
            .position(|item| matches!(status_of(item), "done" | "rejected" | "cancelled"))
        {
            items.remove(index);
        } else {
            return Err(StudioError::new(
                "SIZE_LIMIT",
                "活跃派单已达 200 条，不能继续创建",
                "先处理现有派单，保留原操作号",
            ));
        }
    }
    Ok(())
}

fn scoped_doc_section(root: &Path, file: &str, anchor: &str) -> Option<(String, String)> {
    let path = crate::workspace::checked_path(root, file).ok()?;
    let text = fs::read_to_string(path).ok()?;
    let digest = digest(text.as_bytes());
    let lines: Vec<&str> = text.lines().collect();
    let mut start = None;
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if !trimmed.starts_with('#') {
            continue;
        }
        if line.contains(&format!("[{anchor}]")) {
            start = Some(index);
            break;
        }
    }
    let start = start?;
    let level = lines[start].chars().take_while(|c| *c == '#').count();
    let mut end = lines.len();
    for (index, line) in lines.iter().enumerate().skip(start + 1) {
        let heading = line.trim_start();
        if heading.starts_with('#') {
            let next_level = heading.chars().take_while(|c| *c == '#').count();
            if next_level <= level {
                end = index;
                break;
            }
        }
    }
    Some((lines[start..end].join("\n"), digest))
}

fn claim_view(request: &Value, state: &Value) -> Value {
    let _ = state;
    request.clone()
}

const HANDOFF_MAX_BYTES: u64 = 1024 * 1024;
const HANDOFF_CONTENT_BYTES: usize = 16 * 1024;

/// 只认 `.pm-studio/handoffs/<name>.md` 这一个层级；任何符号链接、越界路径或超限文件都不内联。
fn inline_handoff_content(root: &Path, request: &Value) -> Option<(String, bool)> {
    let relative = request["target"]["file"].as_str()?;
    if relative.is_empty()
        || relative.contains('\\')
        || relative.contains('\0')
        || relative.starts_with('/')
    {
        return None;
    }
    let parts = relative.split('/').collect::<Vec<_>>();
    if parts.len() != 3 || parts[0] != ".pm-studio" || parts[1] != "handoffs" {
        return None;
    }
    let name = parts[2];
    if name.len() <= 3 || name == "." || name == ".." || !name.to_ascii_lowercase().ends_with(".md")
    {
        return None;
    }
    let target = crate::workspace::checked_path(root, relative).ok()?;
    let metadata = fs::symlink_metadata(&target).ok()?;
    if metadata.file_type().is_symlink()
        || !metadata.file_type().is_file()
        || metadata.len() > HANDOFF_MAX_BYTES
    {
        return None;
    }
    let canonical = target.canonicalize().ok()?;
    if !canonical.starts_with(root) {
        return None;
    }
    let bytes = fs::read(&target).ok()?;
    if bytes.len() > HANDOFF_MAX_BYTES as usize {
        return None;
    }
    let content = String::from_utf8(bytes).ok()?;
    let truncated = content.len() > HANDOFF_CONTENT_BYTES;
    let content = truncate_utf8(content, HANDOFF_CONTENT_BYTES);
    Some((content, truncated))
}

fn filter_requests(state: &Value, kind: Option<&str>, status: Option<&str>) -> Vec<Value> {
    state["requests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| kind.is_none_or(|kind| item["kind"].as_str() == Some(kind)))
        .filter(|item| status.is_none_or(|status| status_of(item) == status))
        .cloned()
        .collect()
}

fn annotate_scope(mut items: Vec<Value>, scope: &str) -> Vec<Value> {
    for item in &mut items {
        if let Some(object) = item.as_object_mut() {
            object.insert("scope".into(), Value::String(scope.into()));
        }
    }
    items
}

fn canvas_requests(root: &Path) -> Vec<Value> {
    let base = root.join(".pm-studio/canvas");
    let Ok(entries) = fs::read_dir(&base) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path().join("requests.json");
        let Ok(bytes) = fs::read(&path) else { continue };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        for item in value["requests"].as_array().into_iter().flatten() {
            let mut ours = item.clone();
            if let Some(object) = ours.as_object_mut() {
                object.insert("kind".into(), json!("canvas"));
                object.insert("scope".into(), json!("project"));
                object.insert("project_root".into(), json!(root.display().to_string()));
                object.insert(
                    "canvas_directory".into(),
                    json!(entry.file_name().to_string_lossy().to_string()),
                );
            }
            out.push(ours);
        }
    }
    out
}

fn canvas_bridge(root: &Path, input: &WorkbenchRequestsInput) -> StudioResult<Value> {
    let target = input.target.clone().unwrap_or(Value::Null);
    let mut directory = target
        .get("directory")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let action = match input.action.as_deref().unwrap_or("list") {
        "force_release" => "release",
        other => other,
    };
    if directory.is_none() && action == "claim" {
        let file = target
            .get("file")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                input
                    .id
                    .as_deref()
                    .and_then(|id| find_canvas_request_file(root, id))
            });
        directory = file
            .as_deref()
            .and_then(|file| locate_canvas_directory(root, file));
    }
    let directory = directory.ok_or_else(|| {
        StudioError::new(
            "INVALID_INPUT",
            "canvas 派单需要 target.directory",
            "传入目标原型目录的相对路径",
        )
    })?;
    let mut result = design::design_requests(
        root,
        DesignRequestsInput {
            directory: directory.clone(),
            action: Some(action.to_owned()),
            id: input.id.clone(),
            status: input.status.clone(),
            actor: input.actor.clone(),
            run_id: input.run_id.clone(),
            group_id: input.group_id.clone(),
            note: input.note.clone(),
            reason: input.reason.clone(),
            file: target
                .get("file")
                .and_then(Value::as_str)
                .map(str::to_owned),
            board_id: target
                .get("board_id")
                .and_then(Value::as_str)
                .map(str::to_owned),
            prompt: input.prompt.clone(),
            snippet: target
                .get("snippet")
                .and_then(Value::as_str)
                .map(str::to_owned),
            targets: target
                .get("selectors")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|selector| json!({"selector": selector}))
                        .collect()
                }),
        },
    )?;
    if action == "claim" {
        enrich_canvas_claim_context(root, &directory, &mut result)?;
    }
    Ok(result)
}

fn find_canvas_request_file(root: &Path, id: &str) -> Option<String> {
    let base = root.join(".pm-studio/canvas");
    let entries = fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let Ok(bytes) = fs::read(entry.path().join("requests.json")) else {
            continue;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        if let Some(item) = value["requests"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| item["id"].as_str() == Some(id))
            && let Some(file) = item["file"].as_str()
        {
            return Some(file.to_owned());
        }
    }
    None
}

fn locate_canvas_directory(root: &Path, file: &str) -> Option<String> {
    if file.is_empty() || file.contains('\\') || file.contains('\0') {
        return None;
    }
    let canonical = root.canonicalize().ok()?;
    let workspace = crate::workspace::Workspace::open_readonly(root).ok()?;
    let artifacts = workspace.data_path("artifacts");
    if let Ok(path) = crate::workspace::checked_path(&canonical, &format!("{artifacts}/{file}"))
        && path.is_file()
        && let Some(parent) = Path::new(&format!("{artifacts}/{file}")).parent()
    {
        return Some(parent.to_string_lossy().to_string());
    }
    let files = workspace.files(&artifacts).ok()?;
    for path in files {
        if path.rsplit('/').next() == Some(file) {
            return path
                .rsplit_once('/')
                .map(|(directory, _)| directory.to_owned());
        }
    }
    None
}

fn enrich_canvas_claim_context(
    root: &Path,
    directory: &str,
    result: &mut Value,
) -> StudioResult<()> {
    let file = result["request"]["file"].as_str().unwrap_or("").to_owned();
    let relative = format!("{}/{}", directory.trim_end_matches('/'), file);
    let path = crate::workspace::checked_path(root, &relative)?;
    let metadata = fs::symlink_metadata(&path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > 16 * 1024 * 1024
    {
        return Err(StudioError::new(
            "PATH_REJECTED",
            file,
            "canvas 目标必须是项目内的普通 HTML 文件",
        ));
    }
    let bytes = fs::read(&path)?;
    let current_file_hash = digest(&bytes);
    let text = String::from_utf8_lossy(&bytes);
    let record_hash = result["request"]["file_hash"].as_str().unwrap_or("");
    let mut stale = record_hash != current_file_hash;
    if result["resolved_targets"]
        .as_array()
        .is_some_and(|targets| targets.iter().any(|target| target["ok"] != true))
    {
        stale = true;
    }
    if let Some(snippet) = result["request"]["snippet"].as_str()
        && !snippet.is_empty()
        && !text.contains(snippet)
    {
        stale = true;
    }
    result["current_file_hash"] = json!(current_file_hash);
    result["stale"] = json!(stale);
    let context = json!({
        "file": file,
        "current_file_hash": current_file_hash,
        "targets": result["request"]["targets"],
        "resolved_targets": result["resolved_targets"],
        "subtree": result.get("subtree").cloned().unwrap_or(json!([])),
    });
    let mut context_text = serde_json::to_string(&context)?;
    if context_text.len() > 4096 {
        context_text = truncate_utf8(context_text, 4096);
    }
    result["target_context"] = json!(context_text);
    Ok(())
}

/// 统一工作台派单总线的唯一入口。
pub fn handle(root: &Path, input: &WorkbenchRequestsInput) -> StudioResult<Value> {
    let action = input.action.as_deref().unwrap_or("list");
    if ![
        "list",
        "create",
        "claim",
        "renew",
        "release",
        "force_release",
        "complete",
        "reject",
        "cancel",
        "renewByRun",
    ]
    .contains(&action)
    {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "不支持的 workbench_requests 操作",
            "使用 list / create / claim / renew / release / force_release / complete / reject / cancel",
        ));
    }
    if input
        .run_id
        .as_deref()
        .is_some_and(|id| validate_id(id).is_err())
    {
        return Err(StudioError::new(
            "INVALID_ID",
            "run_id 不合法",
            "使用 1 至 100 位英文、数字、短横线或下划线",
        ));
    }
    if let Some(group_id) = input.group_id.as_deref() {
        validate_id(group_id)?;
    }
    scope::validate_input(input)?;
    operations::validate(input)?;

    if input.scope.as_deref() == Some("all") && action != "list" {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "scope=all 只能用于 list",
            "改用 project 或 personal 后写入",
        ));
    }

    let mut stores = Vec::new();
    if input.scope.as_deref() == Some("all") {
        let canonical = match input.project_root.as_deref() {
            Some(hint) => checked_project_root(hint, None)?,
            None => normalize_root(root),
        };
        let has_project = input.project_root.is_some() || is_initialized(&canonical);
        if has_project {
            if input.project_root.is_none() {
                validate_project_config(&canonical, None)?;
            }
            stores.push(Store::Project(canonical.clone()));
        }
        stores.push(Store::Personal(workbench_dir()?));
        let mut all = Vec::new();
        for store in &stores {
            let state = load_listing(store)?;
            let scope = match store {
                Store::Project(_) => "project",
                Store::Personal(_) => "personal",
            };
            all.extend(annotate_scope(
                filter_requests(&state, input.kind.as_deref(), input.status.as_deref()),
                scope,
            ));
        }
        if has_project && (input.kind.is_none() || input.kind.as_deref() == Some("canvas")) {
            let mut canvas = canvas_requests(&canonical);
            canvas.retain(|item| {
                input
                    .status
                    .as_deref()
                    .is_none_or(|status| status_of(item) == status)
            });
            all.extend(canvas);
        }
        all.sort_by_key(|item| std::cmp::Reverse(item["created_at"].as_u64().unwrap_or(0)));
        return Ok(json!({"requests": all, "scope": "all"}));
    }

    let store = select_store(root, input)?;
    if input.kind.as_deref() == Some("canvas") && action != "list" {
        return canvas_bridge(canvas_project_root(&store)?, input);
    }
    let file = store.file();
    let lock = acquire_lock(&store.lock())?;
    let mut state = if action == "list" {
        load_listing(&store)?
    } else {
        load_state(&file, store.project())?
    };
    if let Some(expected) = &input.expected_project_id
        && action != "list"
    {
        state["project_id"] = json!(expected);
        scope::check_binding(store.project(), &state)?;
    }
    if !matches!(action, "claim" | "create" | "list" | "renewByRun") {
        let id = require_id(input)?;
        if let Some(index) = find_index(&state, id) {
            scope::check_origin(store.project(), &state["requests"][index])?;
        }
    }
    let result = (|| -> StudioResult<Value> {
        match action {
            "list" => {
                let mut items =
                    filter_requests(&state, input.kind.as_deref(), input.status.as_deref());
                items = annotate_scope(
                    items,
                    match store {
                        Store::Project(_) => "project",
                        Store::Personal(_) => "personal",
                    },
                );
                if let Store::Project(project_root) = &store
                    && (input.kind.is_none() || input.kind.as_deref() == Some("canvas"))
                {
                    let mut canvas = canvas_requests(project_root);
                    canvas.retain(|item| {
                        input
                            .status
                            .as_deref()
                            .is_none_or(|status| status_of(item) == status)
                    });
                    items.extend(canvas);
                }
                items.sort_by_key(|item| {
                    std::cmp::Reverse(item["created_at"].as_u64().unwrap_or(0))
                });
                Ok(json!({"requests": items, "counts": counts(&state)}))
            }
            "create" => {
                let operation = input
                    .operation_id
                    .as_deref()
                    .map(|id| (id, operations::fingerprint(input)));
                if let Some((id, fingerprint)) = &operation {
                    if let Some(replayed) = operations::replay(&state, id, fingerprint)? {
                        scope::check_origin(store.project(), &replayed["request"])?;
                        return Ok(replayed);
                    }
                    operations::ensure_capacity(&state, id)?;
                }
                let request = new_request(&state, root, input, &store)?;
                state["requests"]
                    .as_array_mut()
                    .unwrap()
                    .push(request.clone());
                prune(&mut state)?;
                if let Some((id, fingerprint)) = &operation {
                    operations::remember(
                        &mut state,
                        id,
                        fingerprint,
                        request["id"].as_str().unwrap_or(""),
                        now_ms(),
                    );
                    write_state(&file, &state)?;
                    return Ok(json!({"request": request, "replayed": false}));
                }
                write_state(&file, &state)?;
                Ok(json!({"request": request}))
            }
            "claim" => {
                let id = require_id(input)?;
                let actor = input
                    .actor
                    .as_deref()
                    .map(str::trim)
                    .filter(|a| !a.is_empty())
                    .ok_or_else(|| {
                        StudioError::new("INVALID_INPUT", "claim 必填 actor", "传入认领者名称")
                    })?;
                let run_id = require_run(input)?;
                let index = find_index(&state, id).ok_or_else(|| {
                    StudioError::new("REQUEST_NOT_FOUND", id, "先 list 查看可用派单")
                })?;
                let now = now_ms();
                let item = &mut state["requests"][index];
                let status = status_of(item).to_owned();
                if status == "cancelled" {
                    return Err(StudioError::new("REQUEST_CANCELLED", id, "派单已被取消"));
                }
                if !matches!(status.as_str(), "pending" | "claimed") {
                    return Err(StudioError::new(
                        "REQUEST_ALREADY_CLAIMED",
                        "该派单已经结束，不能认领",
                        "list 查看 pending 派单",
                    ));
                }
                let lease = item["lease_expires_at"].as_u64().unwrap_or(0);
                let expired = status == "claimed" && now >= lease;
                if status == "claimed" && !expired && item["run_id"].as_str() != Some(run_id) {
                    return Err(StudioError::new(
                        "REQUEST_ALREADY_CLAIMED",
                        "该派单已被其他 Agent 认领",
                        "等待租约到期或联系认领者释放",
                    ));
                }
                scope::check_origin(store.project(), item)?;
                lease::transfer(item, Some(run_id))?;
                item["status"] = json!("claimed");
                item["claimed_by"] = json!(actor.chars().take(80).collect::<String>());
                item["actor"] = json!(actor.chars().take(80).collect::<String>());
                item["lease_expires_at"] = json!(now + REQUEST_LEASE_MS);
                item["updated_at"] = json!(now);
                state["requests"][index] = item.clone();
                write_state(&file, &state)?;
                let request = state["requests"][index].clone();
                let mut out = json!({"request": claim_view(&request, &state)});
                let Store::Project(base) = &store else {
                    return Ok(out);
                };
                if request["kind"].as_str() == Some("doc") {
                    let file_rel = request["target"]["file"].as_str().unwrap_or("");
                    let anchor = request["target"]["anchor"].as_str().unwrap_or("");
                    if !file_rel.is_empty() && !anchor.is_empty() {
                        match scoped_doc_section(base, file_rel, anchor) {
                            Some((content, current_digest)) => {
                                let stale = request["target"]["digest"]
                                    .as_str()
                                    .is_some_and(|digest| digest != current_digest);
                                out["current_digest"] = json!(current_digest);
                                out["stale"] = json!(stale);
                                out["scoped_content"] = json!(content);
                            }
                            None => {
                                out["current_digest"] = Value::Null;
                                out["stale"] = json!(true);
                                out["scoped_content"] = Value::Null;
                            }
                        }
                    }
                }
                if let Some((content, truncated)) = inline_handoff_content(base, &request) {
                    out["handoff_content"] = json!(content);
                    out["handoff_truncated"] = json!(truncated);
                }
                Ok(out)
            }
            "renew" => {
                let id = require_id(input)?;
                let run_id = require_run(input)?;
                let index = find_index(&state, id).ok_or_else(|| {
                    StudioError::new("REQUEST_NOT_FOUND", id, "先 list 查看可用派单")
                })?;
                let now = now_ms();
                let item = &mut state["requests"][index];
                let status = status_of(item).to_owned();
                if status == "cancelled" {
                    return Err(StudioError::new("REQUEST_CANCELLED", id, "派单已被取消"));
                }
                if !lease::owned(item, run_id, now) {
                    return Err(StudioError::new(
                        "REQUEST_NOT_OWNED",
                        "只有当前认领者可以续租",
                        "核对 id 与 run_id",
                    ));
                }
                item["lease_expires_at"] = json!(now + REQUEST_LEASE_MS);
                item["updated_at"] = json!(now);
                let request = item.clone();
                write_state(&file, &state)?;
                Ok(json!({"request": request, "lease_expires_at": request["lease_expires_at"]}))
            }
            "renewByRun" => {
                let run_id = require_run(input)?;
                let count = lease::renew(&mut state, run_id, false, store.project())?;
                if count > 0 {
                    write_state(&file, &state)?;
                }
                Ok(json!({"renewed": count}))
            }
            "release" | "force_release" => {
                let id = require_id(input)?;
                let index = find_index(&state, id).ok_or_else(|| {
                    StudioError::new("REQUEST_NOT_FOUND", id, "先 list 查看可用派单")
                })?;
                let item = &mut state["requests"][index];
                let status = status_of(item).to_owned();
                if matches!(status.as_str(), "done" | "rejected" | "cancelled") {
                    return Err(StudioError::new(
                        "REQUEST_ALREADY_FINISHED",
                        "终态派单不能释放",
                        "刷新列表查看最新状态",
                    ));
                }
                if action == "release" && status == "claimed" {
                    let run_id = input
                        .run_id
                        .as_deref()
                        .filter(|id| validate_id(id).is_ok())
                        .ok_or_else(|| {
                            StudioError::new(
                                "INVALID_INPUT",
                                "release 需要 run_id",
                                "传入认领时的 run_id",
                            )
                        })?;
                    if !lease::owned(item, run_id, now_ms()) {
                        return Err(StudioError::new(
                            "REQUEST_NOT_OWNED",
                            "只有当前认领者可以释放",
                            "使用 force_release 或正确的 run_id",
                        ));
                    }
                }
                item["status"] = json!("pending");
                item["claimed_by"] = Value::Null;
                lease::transfer(item, None)?;
                item["lease_expires_at"] = Value::Null;
                item["updated_at"] = json!(now_ms());
                let request = item.clone();
                write_state(&file, &state)?;
                Ok(json!({"request": request}))
            }
            "complete" | "reject" => {
                let id = require_id(input)?;
                let run_id = require_run(input)?;
                let index = find_index(&state, id).ok_or_else(|| {
                    StudioError::new("REQUEST_NOT_FOUND", id, "先 list 查看可用派单")
                })?;
                let item = &mut state["requests"][index];
                let status = status_of(item).to_owned();
                if status == "cancelled" {
                    return Err(StudioError::new(
                        "REQUEST_CANCELLED",
                        "派单已被取消",
                        "不能完成已取消的派单",
                    ));
                }
                if !lease::owned(item, run_id, now_ms()) {
                    return Err(StudioError::new(
                        "REQUEST_NOT_OWNED",
                        "只有当前认领者可以完成或拒绝该派单",
                        "核对 id 与 run_id",
                    ));
                }
                let now = now_ms();
                item["status"] = json!(if action == "complete" {
                    "done"
                } else {
                    "rejected"
                });
                if let Some(group) = input.group_id.as_deref() {
                    item["group_id"] = json!(group);
                }
                if action == "complete" {
                    item["note"] = json!(
                        input
                            .note
                            .as_deref()
                            .map(|text| text.chars().take(2000).collect::<String>())
                    );
                } else {
                    item["reason"] = json!(
                        input
                            .reason
                            .as_deref()
                            .or(input.note.as_deref())
                            .map(|text| text.chars().take(2000).collect::<String>())
                    );
                }
                item["lease_expires_at"] = Value::Null;
                item["updated_at"] = json!(now);
                let request = item.clone();
                write_state(&file, &state)?;
                Ok(json!({"request": request}))
            }
            "cancel" => {
                let id = require_id(input)?;
                let index = find_index(&state, id).ok_or_else(|| {
                    StudioError::new("REQUEST_NOT_FOUND", id, "先 list 查看可用派单")
                })?;
                let item = &mut state["requests"][index];
                let status = status_of(item).to_owned();
                if !matches!(status.as_str(), "pending" | "claimed") {
                    return Err(StudioError::new(
                        "REQUEST_ALREADY_FINISHED",
                        "派单已经结束，不能取消",
                        "刷新列表查看最新状态",
                    ));
                }
                item["status"] = json!("cancelled");
                item["reason"] = json!(
                    input
                        .reason
                        .as_deref()
                        .or(input.note.as_deref())
                        .map(|text| text.chars().take(2000).collect::<String>())
                );
                item["lease_expires_at"] = Value::Null;
                item["updated_at"] = json!(now_ms());
                let request = item.clone();
                write_state(&file, &state)?;
                Ok(json!({"request": request}))
            }
            _ => unreachable!(),
        }
    })();
    drop(lock);
    result
}

/// 首页聚合不取锁、不写入。无法核对的队列沿用不可读时的隐藏行为。
fn home_requests(store: Store) -> Vec<Value> {
    let Ok(mut state) = load_listing(&store) else {
        return Vec::new();
    };
    match state["requests"].take() {
        Value::Array(rows) => rows,
        _ => Vec::new(),
    }
}

pub fn read_project_requests(root: &Path) -> Vec<Value> {
    home_requests(Store::Project(normalize_root(root)))
}

pub fn read_personal_requests() -> Vec<Value> {
    let Ok(dir) = workbench_dir() else {
        return Vec::new();
    };
    home_requests(Store::Personal(dir))
}
