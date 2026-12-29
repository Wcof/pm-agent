//! 评审变更篮（Review Cart）的 PID 带锁存储、原子写与交接单打包。
//! 仅记录 PM 的意图引用，不进 artifacts、不改 M4 验收状态、不触发业务修订。

use crate::contracts::{StudioError, StudioResult};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const VALID_KINDS: &[&str] = &[
    "prd_comment",
    "decision_choice",
    "prototype_note",
    "verify_reject",
    "feature_note",
    "flow_note",
];

const GROUPS: &[(&str, &str)] = &[
    ("decisions", "已拍板决策"),
    ("prd", "PRD 改动与批注"),
    ("prototype", "原型标注"),
    ("feature", "功能清单意见"),
    ("flow", "业务流程意见"),
    ("verify", "验收修改意见"),
    ("research", "待补研问题"),
];

const MAX_CART_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ITEM_BYTES: usize = 128 * 1024;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn short_nonce() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("{:08x}", nanos ^ std::process::id())
}

fn cart_path(root: &Path) -> PathBuf {
    root.join(".pm-studio").join("review-cart.json")
}

fn lock_path(root: &Path) -> PathBuf {
    root.join(".pm-studio").join("review-cart.lock")
}

fn invalid(msg: impl Into<String>, action: &str) -> StudioError {
    StudioError::new("INVALID_INPUT", msg, action)
}

struct CartLock {
    path: PathBuf,
}

impl Drop for CartLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        if pid == 0 {
            return false;
        }
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

fn acquire_lock(root: &Path) -> StudioResult<CartLock> {
    let lock = lock_path(root);
    if let Some(parent) = lock.parent() {
        fs::create_dir_all(parent)?;
    }
    for attempt in 0..80 {
        match OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(mut file) => {
                let _ = writeln!(file, "{}", std::process::id());
                let _ = file.sync_all();
                return Ok(CartLock { path: lock });
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = fs::read_to_string(&lock)
                    .ok()
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .is_some_and(|owner| owner != std::process::id() && !pid_alive(owner));
                let age_stale = fs::metadata(&lock)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| SystemTime::now().duration_since(t).ok())
                    .is_some_and(|age| age > Duration::from_secs(30));
                if stale || age_stale {
                    let _ = fs::remove_file(&lock);
                    continue;
                }
                if attempt >= 79 {
                    return Err(StudioError::new(
                        "LOCK_BUSY",
                        "评审变更篮正在被其他进程写入",
                        "稍后重试",
                    ));
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(error) => return Err(error.into()),
        }
    }
    Err(StudioError::new(
        "LOCK_BUSY",
        "无法取得评审变更篮锁",
        "稍后重试",
    ))
}

fn empty_cart() -> Value {
    json!({"schema_version": 1, "updated_at": 0, "items": []})
}

fn load_cart(root: &Path) -> StudioResult<Value> {
    let file = cart_path(root);
    if !file.exists() {
        return Ok(empty_cart());
    }
    let meta = fs::symlink_metadata(&file)?;
    if !meta.file_type().is_file() || meta.len() > MAX_CART_BYTES {
        return Err(invalid(
            "评审变更篮文件无效",
            "检查 .pm-studio/review-cart.json",
        ));
    }
    let value: Value = serde_json::from_slice(&fs::read(&file)?)?;
    if value["schema_version"] != 1 || !value["items"].is_array() {
        return Err(invalid(
            "评审变更篮格式不兼容",
            "修复或清空 review-cart.json",
        ));
    }
    Ok(value)
}

fn save_cart(root: &Path, state: &mut Value) -> StudioResult<()> {
    let file = cart_path(root);
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    state["updated_at"] = json!(now_ms());
    let temp = file.with_extension(format!("json.{}.tmp", short_nonce()));
    let bytes = serde_json::to_vec(state)?;
    let mut handle = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    handle.write_all(&bytes)?;
    handle.sync_all()?;
    drop(handle);
    if let Err(error) = fs::rename(&temp, &file) {
        let _ = fs::remove_file(&temp);
        return Err(error.into());
    }
    Ok(())
}

fn item_group(item: &Value) -> &'static str {
    let kind = item["kind"].as_str().unwrap_or("");
    if kind == "decision_choice" {
        for key in ["action", "choice", "mode", "decision", "research"] {
            if item[key].as_str() == Some("research") || item[key].as_bool() == Some(true) {
                return "research";
            }
        }
        return "decisions";
    }
    match kind {
        "prd_comment" | "prd_diff" => "prd",
        "prototype_note" => "prototype",
        "feature_note" => "feature",
        "flow_note" => "flow",
        "verify_reject" => "verify",
        _ => "other",
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
}

fn default_title(kind: &str) -> &'static str {
    match kind {
        "decision_choice" => "已拍板决策",
        "prd_comment" => "PRD 批注",
        "prototype_note" => "原型标注",
        "feature_note" => "功能清单意见",
        "flow_note" => "业务流程意见",
        "verify_reject" => "验收修改意见",
        _ => "评审意见",
    }
}

fn normalize_item(input: &Value) -> StudioResult<Value> {
    let raw = input.get("item").filter(|v| v.is_object()).unwrap_or(input);
    let kind = raw
        .get("kind")
        .or_else(|| input.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if !VALID_KINDS.contains(&kind) {
        return Err(invalid("未知的变更篮类别", "检查 kind 字段"));
    }
    let mut map = Map::new();
    if let Some(obj) = raw.as_object() {
        for (k, v) in obj {
            if !matches!(k.as_str(), "item" | "key" | "kind" | "id" | "docs") && !v.is_null() {
                map.insert(k.clone(), v.clone());
            }
        }
    }
    let id = raw
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| valid_id(s))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("rc-{}-{}", now_ms(), short_nonce()));
    let title_raw = raw
        .get("title")
        .or_else(|| raw.get("label"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_title(kind));
    let summary_raw = ["summary", "text", "comment", "note"]
        .iter()
        .find_map(|k| raw.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .unwrap_or("");
    let title: String = title_raw.chars().take(200).collect();
    let summary: String = summary_raw.chars().take(2000).collect();
    let created_at = raw
        .get("created_at")
        .cloned()
        .unwrap_or_else(|| json!(now_ms()));
    map.insert("id".into(), json!(id));
    map.insert("kind".into(), json!(kind));
    map.insert("title".into(), json!(title));
    map.insert("summary".into(), json!(summary));
    map.entry("created_at").or_insert(created_at);
    let item = Value::Object(map);
    if serde_json::to_vec(&item)?.len() > MAX_ITEM_BYTES {
        return Err(invalid("变更篮条目过大", "精简条目内容"));
    }
    Ok(item)
}

fn build_view(root: &Path, state: &Value, docs: &[Value]) -> Value {
    let mut all = Vec::new();
    let mut doc_titles = std::collections::BTreeMap::new();
    for doc in docs {
        if let Some(p) = doc["path"].as_str() {
            doc_titles.insert(p, doc["title"].as_str().unwrap_or(""));
        }
    }
    if let Ok(diffs_val) = crate::studio::doc_diffs(root)
        && let Some(diffs) = diffs_val["diffs"].as_array()
    {
        for diff in diffs {
            if diff["has_diff"].as_bool() != Some(true) {
                continue;
            }
            let path = diff["path"].as_str().unwrap_or("");
            let changed = diff["changed_sections"].as_array().map_or(0, Vec::len);
            let added = diff["added_lines"].as_u64().unwrap_or(0);
            let removed = diff["removed_lines"].as_u64().unwrap_or(0);
            let title = doc_titles
                .get(path)
                .copied()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    Path::new(path)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(path)
                });
            let anchor = diff["changed_sections"][0]["anchor"].as_str().unwrap_or("");
            all.push(json!({
                "id": format!("prd_diff:{path}"),
                "kind": "prd_diff",
                "synthetic": true,
                "title": title,
                "summary": format!("{changed} 个章节待同步 · +{added} −{removed} 行"),
                "doc_path": path,
                "anchor": anchor,
                "diff": diff,
                "created_at": 0,
            }));
        }
    }
    let stored_items = state["items"].as_array().cloned().unwrap_or_default();
    let stored_count = stored_items.len();
    all.extend(stored_items);
    let groups: Vec<Value> = GROUPS
        .iter()
        .map(|(key, label)| {
            let items: Vec<Value> = all
                .iter()
                .filter(|item| item_group(item) == *key)
                .cloned()
                .collect();
            json!({"key": key, "label": label, "items": items})
        })
        .collect();
    json!({
        "schema_version": 1,
        "updated_at": state["updated_at"].as_u64().unwrap_or(0),
        "items": all,
        "stored_count": stored_count,
        "count": all.len(),
        "groups": groups,
    })
}

fn location_line(item: &Value) -> String {
    let mut bits = Vec::new();
    for field in [
        "doc_path", "file", "path", "anchor", "selector", "board", "page", "rule_id", "ref",
        "target",
    ] {
        let val = &item[field];
        if val.is_null() {
            continue;
        }
        let s = match val {
            Value::String(s) if !s.is_empty() => s.clone(),
            Value::String(_) => continue,
            other => other.to_string(),
        };
        bits.push(format!("{field}: {s}"));
    }
    if bits.is_empty() {
        "未绑定具体位置".into()
    } else {
        bits.join(" · ")
    }
}

fn render_handoff(items: &[Value]) -> String {
    let mut lines = vec![
        "# PM Studio 评审变更篮交接单".to_owned(),
        String::new(),
        format!(
            "共 {} 项。以下按 A 面定位索引组织，请逐项落实并回写处理结果。",
            items.len()
        ),
        String::new(),
    ];
    for (group, label) in GROUPS {
        let own: Vec<&Value> = items
            .iter()
            .filter(|item| item_group(item) == *group)
            .collect();
        if own.is_empty() {
            continue;
        }
        lines.push(format!("## {label}"));
        lines.push(String::new());
        for item in own {
            let kind = item["kind"].as_str().unwrap_or("");
            let title = item["title"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(kind);
            lines.push(format!("### {title}"));
            lines.push(format!("- 类别：{kind}"));
            if let Some(summary) = item["summary"].as_str().filter(|s| !s.is_empty()) {
                lines.push(format!("- 说明：{summary}"));
            }
            lines.push(format!("- 定位：{}", location_line(item)));
            if kind == "prd_diff" && item["diff"].is_object() {
                let diff = &item["diff"];
                lines.push(format!(
                    "- 文件：{}",
                    item["doc_path"].as_str().unwrap_or("")
                ));
                lines.push(format!(
                    "- 变更统计：+{} −{} 行",
                    diff["added_lines"].as_u64().unwrap_or(0),
                    diff["removed_lines"].as_u64().unwrap_or(0)
                ));
                for section in diff["changed_sections"].as_array().into_iter().flatten() {
                    lines.push(format!(
                        "#### 章节 {} · {}",
                        section["anchor"].as_str().unwrap_or("（无锚点）"),
                        section["title"].as_str().unwrap_or("")
                    ));
                    for hunk in section["hunks"].as_array().into_iter().flatten() {
                        lines.push("```diff".into());
                        for l in hunk["before"].as_str().unwrap_or("").split('\n') {
                            lines.push(format!("- {l}"));
                        }
                        for l in hunk["after"].as_str().unwrap_or("").split('\n') {
                            lines.push(format!("+ {l}"));
                        }
                        lines.push("```".into());
                    }
                }
            } else {
                if let Some(rationale) = item["rationale"].as_str().filter(|s| !s.is_empty()) {
                    lines.push(format!("- 理由：{rationale}"));
                }
                if !item["tags"].is_null() {
                    let tags = match &item["tags"] {
                        Value::Array(arr) => arr
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("、"),
                        other => other.to_string(),
                    };
                    if !tags.is_empty() {
                        lines.push(format!("- 标签：{tags}"));
                    }
                }
                if let Some(comment) = item["comment"].as_str().filter(|s| !s.is_empty()) {
                    lines.push(format!("- 补充：{comment}"));
                }
                if !item["detail"].is_null() {
                    lines.push("```json".into());
                    lines.push(serde_json::to_string_pretty(&item["detail"]).unwrap_or_default());
                    lines.push("```".into());
                }
            }
            lines.push(String::new());
        }
    }
    lines.join("\n")
}

/// 统一 CLI / worker 入口：`action` 支持 `read` | `add` | `remove` | `clear` | `pack`。
pub fn handle(root: &Path, input: &Value) -> StudioResult<Value> {
    let action = input["action"].as_str().unwrap_or("read");
    let docs = input["docs"].as_array().cloned().unwrap_or_default();
    match action {
        "read" => {
            let state = load_cart(root)?;
            Ok(build_view(root, &state, &docs))
        }
        "add" => {
            let _lock = acquire_lock(root)?;
            let mut state = load_cart(root)?;
            let item = normalize_item(input)?;
            let id = item["id"].as_str().unwrap_or("").to_owned();
            let items = state["items"].as_array_mut().unwrap();
            items.retain(|existing| existing["id"].as_str() != Some(&id));
            items.push(item);
            save_cart(root, &mut state)?;
            Ok(build_view(root, &state, &docs))
        }
        "remove" => {
            let _lock = acquire_lock(root)?;
            let mut state = load_cart(root)?;
            let id = input["id"].as_str().unwrap_or("");
            if id.is_empty() {
                return Err(invalid("缺少要移除的条目 ID", "传入 id"));
            }
            let items = state["items"].as_array_mut().unwrap();
            items.retain(|existing| existing["id"].as_str() != Some(id));
            save_cart(root, &mut state)?;
            Ok(build_view(root, &state, &docs))
        }
        "clear" => {
            let _lock = acquire_lock(root)?;
            let mut state = load_cart(root)?;
            if let Some(ids) = input["ids"].as_array() {
                let drop_set: BTreeSet<&str> = ids.iter().filter_map(Value::as_str).collect();
                let items = state["items"].as_array_mut().unwrap();
                items.retain(|existing| {
                    existing["id"]
                        .as_str()
                        .is_none_or(|id| !drop_set.contains(id))
                });
            } else {
                state["items"] = json!([]);
            }
            save_cart(root, &mut state)?;
            Ok(build_view(root, &state, &docs))
        }
        "pack" => {
            let _lock = acquire_lock(root)?;
            let mut state = load_cart(root)?;
            let view = build_view(root, &state, &docs);
            let id_filter: Option<BTreeSet<&str>> = input["ids"]
                .as_array()
                .map(|arr| arr.iter().filter_map(Value::as_str).collect());
            let selected: Vec<Value> = view["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|item| {
                    id_filter
                        .as_ref()
                        .is_none_or(|set| item["id"].as_str().is_some_and(|id| set.contains(id)))
                })
                .cloned()
                .collect();
            if selected.is_empty() {
                return Err(invalid(
                    "变更篮是空的，请先勾选要打包的条目",
                    "添加条目后打包",
                ));
            }
            let handoff_id = format!("handoff-{}-{}", now_ms(), short_nonce());
            let handoff_rel = format!(".pm-studio/handoffs/{handoff_id}.md");
            let handoff_abs = root.join(&handoff_rel);
            if let Some(parent) = handoff_abs.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&handoff_abs, render_handoff(&selected))?;
            let summary = format!("评审变更篮 {} 项 · {handoff_rel}", selected.len());
            let req_input = crate::workbench::requests::WorkbenchRequestsInput {
                action: Some("create".into()),
                scope: Some("project".into()),
                kind: Some("workbench".into()),
                status: None,
                id: None,
                prompt: Some(format!(
                    "PM Studio 评审变更篮已打包（{} 项）。请先读取 {handoff_rel} 的完整变更单，再按 A 面定位逐项处理并回写结果。",
                    selected.len()
                )),
                target: Some(json!({"file": handoff_rel, "snippet": summary})),
                actor: None,
                run_id: None,
                group_id: None,
                note: None,
                reason: None,
                source_plugin: Some("pm-workbench".into()),
                project_root: Some(root.to_string_lossy().into_owned()),
                expected_project_id: None,
                operation_id: None,
            };
            let request_result = crate::workbench::requests::handle(root, &req_input)?;
            let request = if request_result["request"].is_object() {
                request_result["request"].clone()
            } else {
                request_result
            };
            let mut doc_paths = BTreeSet::new();
            for item in &selected {
                if let Some(p) = item["doc_path"].as_str().filter(|s| !s.is_empty()) {
                    doc_paths.insert(p.to_owned());
                }
                if let Some(p) = item["path"].as_str().filter(|s| s.ends_with(".md")) {
                    doc_paths.insert(p.to_owned());
                }
            }
            for doc_path in doc_paths {
                let _ = crate::doc::studio_doc_baseline_reset(root, &doc_path);
            }
            let packed_ids: BTreeSet<String> = selected
                .iter()
                .filter(|item| item["synthetic"].as_bool() != Some(true))
                .filter_map(|item| item["id"].as_str().map(str::to_owned))
                .collect();
            state["items"].as_array_mut().unwrap().retain(|item| {
                item["id"]
                    .as_str()
                    .is_none_or(|id| !packed_ids.contains(id))
            });
            save_cart(root, &mut state)?;
            Ok(json!({
                "request": request,
                "handoff_file": handoff_rel,
            }))
        }
        other => Err(invalid(
            format!("未知 review-cart action：{other}"),
            "使用 read、add、remove、clear 或 pack",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn review_cart_concurrent_adds_and_pack_hold_lock() {
        let dir = tempfile::tempdir().unwrap();
        let _ = crate::workspace::Workspace::initialize(
            dir.path(),
            crate::workspace::ProjectConfig {
                schema_version: 1,
                id: "cart-test".into(),
                name: "cart-test".into(),
                mode: crate::workspace::ProjectMode::Project,
                data_root: "pm".into(),
                personal_roots: Vec::new(),
                gate_mode: crate::workspace::GateMode::Fast,
                primary_prototype_dir: None,
            },
        )
        .unwrap();
        let root = Arc::new(dir.path().to_path_buf());
        let mut handles = Vec::new();
        for i in 0..8 {
            let r = Arc::clone(&root);
            handles.push(thread::spawn(move || {
                handle(
                    &r,
                    &json!({
                        "action": "add",
                        "kind": "prd_comment",
                        "id": format!("item-{i}"),
                        "title": format!("意见 {i}"),
                        "summary": format!("说明 {i}"),
                        "doc_path": "pm/artifacts/prd.md",
                    }),
                )
                .unwrap();
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let view = handle(&root, &json!({"action": "read"})).unwrap();
        assert_eq!(view["stored_count"], 8);
        let packed = handle(&root, &json!({"action": "pack"})).unwrap();
        let handoff_rel = packed["handoff_file"].as_str().unwrap();
        assert!(handoff_rel.starts_with(".pm-studio/handoffs/handoff-"));
        let md = fs::read_to_string(root.join(handoff_rel)).unwrap();
        assert!(md.contains("意见 0") && md.contains("意见 7"));
        let after = handle(&root, &json!({"action": "read"})).unwrap();
        assert_eq!(after["stored_count"], 0);
        assert!(!lock_path(&root).exists());
    }
}
