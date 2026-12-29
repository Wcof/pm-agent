//! 受管派单的运行归属。锁覆盖从租约检查到 M1 写回的整个区间。
use super::{FileLock, REQUEST_LEASE_MS, acquire_lock, load_state, now_ms, status_of, write_state};
use crate::contracts::{StudioError, StudioResult, validate_id};
use crate::workspace::checked_path;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

pub(super) fn owned(item: &Value, run_id: &str, now: u64) -> bool {
    status_of(item) == "claimed"
        && item["run_id"].as_str() == Some(run_id)
        && now < item["lease_expires_at"].as_u64().unwrap_or(0)
}

fn relinquished(item: &Value, run_id: &str) -> bool {
    item["previous_runs"]
        .as_array()
        .is_some_and(|runs| runs.iter().any(|id| id == run_id))
}

fn not_owned() -> StudioError {
    StudioError::new(
        "REQUEST_NOT_OWNED",
        "派单运行或目标不匹配，或租约已过期",
        "读取当前派单，交由有效认领者处理",
    )
}

/// 只在移交或释放时保存旧身份，防止失去归属的写回退化成普通编辑。
pub(super) fn transfer(item: &mut Value, next: Option<&str>) -> StudioResult<()> {
    if next.is_some_and(|id| relinquished(item, id)) {
        return Err(not_owned());
    }
    if let Some(old) = item["run_id"].as_str() {
        if Some(old) == next {
            return if owned(item, old, now_ms()) {
                Ok(())
            } else {
                Err(not_owned())
            };
        }
        let mut prior = item["previous_runs"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        prior.push(json!(old));
        item["previous_runs"] = Value::Array(prior);
    }
    item["run_id"] = json!(next);
    Ok(())
}

fn extend(item: &mut Value, now: u64) {
    item["lease_expires_at"] = json!(now + REQUEST_LEASE_MS);
    item["updated_at"] = json!(now);
}

pub(super) fn renew(
    state: &mut Value,
    run_id: &str,
    docs_only: bool,
    root: Option<&Path>,
) -> StudioResult<u64> {
    let now = now_ms();
    let mut count = 0;
    for item in state["requests"].as_array_mut().into_iter().flatten() {
        if (!docs_only || item["kind"] == "doc") && owned(item, run_id, now) {
            super::scope::check_origin(root, item)?;
            extend(item, now);
            count += 1;
        }
    }
    Ok(count)
}

/// 兼容现有显式文档续租入口。过期记录只能由另一运行重新认领。
pub fn renew_doc_lease_by_run(root: &Path, run_id: &str) -> StudioResult<u64> {
    let file = checked_path(root, ".pm-studio/workbench/requests.json")?;
    if !file.is_file() {
        return Ok(0);
    }
    let _lock = acquire_lock(&file.with_extension("lock"))?;
    let root = root.canonicalize()?;
    let mut state = load_state(&file, Some(&root))?;
    let count = renew(&mut state, run_id, true, Some(&root))?;
    if count > 0 {
        write_state(&file, &state)?;
    }
    Ok(count)
}

pub(crate) fn guard_doc_edit(
    root: &Path,
    input: &crate::doc::DocEditInput,
) -> StudioResult<Option<FileLock>> {
    let file = checked_path(root, ".pm-studio/workbench/requests.json")?;
    if !file.is_file() {
        return Ok(None);
    }
    let lock = acquire_lock(&file.with_extension("lock"))?;
    let mut state = load_state(&file, Some(root))?;
    let items = state["requests"]
        .as_array_mut()
        .expect("load_state validates requests");
    let run = input.run_id.as_deref();
    if let Some(id) = run {
        validate_id(id)?;
    }
    let managed = run.is_some_and(|id| {
        items
            .iter()
            .any(|item| item["kind"] == "doc" && (item["run_id"] == id || relinquished(item, id)))
    });
    let anchors = if input.action == "batch" {
        input
            .ops
            .iter()
            .flatten()
            .map(|op| op["anchor"].as_str())
            .collect::<Vec<_>>()
    } else {
        vec![input.anchor.as_deref()]
    };
    let path = input.path.replace('\\', "/");
    let now = now_ms();
    let mut changed = false;
    for anchor in anchors {
        let mut allowed = false;
        let mut reserved = false;
        let mut cancelled = false;
        for item in items.iter_mut() {
            if item["kind"] != "doc"
                || item["target"]["file"].as_str().map(Path::new) != Some(Path::new(&path))
            {
                continue;
            }
            let target = item["target"]["anchor"].as_str().filter(|v| !v.is_empty());
            if target.is_some() && anchor.is_some() && target != anchor {
                continue;
            }
            reserved |= status_of(item) == "claimed";
            if let Some(id) = run {
                cancelled |= status_of(item) == "cancelled" && item["run_id"] == id;
                if owned(item, id, now) && (target.is_none() || target == anchor) {
                    super::scope::check_origin(Some(root), item)?;
                    extend(item, now);
                    allowed = true;
                    changed = true;
                }
            }
        }
        if !allowed && (reserved || managed) {
            return Err(if cancelled {
                StudioError::new("REQUEST_CANCELLED", &input.path, "已取消的派单不能写回")
            } else {
                not_owned()
            });
        }
    }
    if changed {
        write_state(&file, &state)?;
    }
    Ok(Some(lock))
}

/// 整份覆盖无法验证章节和人工补丁。预览、直接提交与延迟应用均需重新检查。
/// 与画布同用目录摘要定位队列，按固定顺序一次持有各相关派单锁至提交结束。
pub(crate) fn guard_doc_replacements(
    root: &Path,
    changes: &[crate::contracts::FileChange],
    run_id: Option<&str>,
) -> StudioResult<Vec<FileLock>> {
    let mut queues = BTreeMap::<String, BTreeSet<PathBuf>>::new();
    for change in changes {
        let path: PathBuf = Path::new(&change.path).components().collect();
        let extension = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if extension == "md" {
            queues
                .entry(".pm-studio/workbench/requests.json".into())
                .or_default()
                .insert(path);
        } else if matches!(extension.as_str(), "html" | "htm")
            && let (Some(dir), Some(name)) = (path.parent(), path.file_name())
        {
            let key = crate::contracts::digest(dir.to_string_lossy().as_bytes());
            queues
                .entry(format!(".pm-studio/canvas/{}/requests.json", &key[..20]))
                .or_default()
                .insert(name.into());
        }
    }
    let mut locks = Vec::new();
    for (queue, paths) in queues {
        let file = checked_path(root, &queue)?;
        if !file.is_file() {
            continue;
        }
        locks.push(acquire_lock(&file.with_extension("lock"))?);
        let state = load_state(&file, Some(root))?;
        for item in state["requests"].as_array().into_iter().flatten() {
            let target = if queue.starts_with(".pm-studio/canvas/") {
                item["file"].as_str()
            } else if item["kind"] == "doc" {
                item["target"]["file"].as_str()
            } else {
                None
            };
            if !target.is_some_and(|name| paths.contains(Path::new(name))) {
                continue;
            }
            if status_of(item) == "claimed"
                || run_id.is_some_and(|id| item["run_id"] == id || relinquished(item, id))
            {
                return Err(StudioError::new(
                    if status_of(item) == "cancelled" && item["run_id"].as_str() == run_id {
                        "REQUEST_CANCELLED"
                    } else {
                        "REQUEST_NOT_OWNED"
                    },
                    "受管派单原稿禁止整份覆盖",
                    "认领后用 doc_edit 或 design_edit、run_id 和当前版本修改目标",
                ));
            }
        }
    }
    Ok(locks)
}
