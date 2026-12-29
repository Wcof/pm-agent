//! 工作台派单范围解析：显式项目范围与画布共用同一已解析项目根。
use super::super::workbench_dir;
use super::{Store, WorkbenchRequestsInput};
use crate::contracts::{StudioError, StudioResult};
use std::path::{Component, Path, PathBuf};

fn mismatch() -> StudioError {
    StudioError::new(
        "PROJECT_MISMATCH",
        "项目身份或派单原目录已变化",
        "重新核对项目和派单归属，不能沿用原授权",
    )
}

pub(super) fn validate_input(input: &WorkbenchRequestsInput) -> StudioResult<()> {
    let invalid = || {
        StudioError::new(
            "INVALID_INPUT",
            "派单范围或目标无效",
            "核对 scope、项目根、操作类型及项目内相对路径",
        )
    };
    if !matches!(
        input.scope.as_deref(),
        None | Some("personal" | "project" | "all")
    ) || (input.scope.as_deref() == Some("personal") && input.project_root.is_some())
        || input.status.as_deref().is_some_and(|s| {
            !matches!(s, "pending" | "claimed" | "done" | "rejected" | "cancelled")
        })
    {
        return Err(invalid());
    }
    if let Some(kind) = &input.kind {
        super::validate_kind(kind)?;
    }
    if let Some(id) = &input.expected_project_id {
        crate::contracts::validate_id(id)?;
        if input.project_root.is_none() || input.scope.as_deref() == Some("all") {
            return Err(invalid());
        }
    }
    if let Some(target) = &input.target {
        let fields = target.as_object().ok_or_else(invalid)?;
        for key in ["file", "directory"] {
            if let Some(value) = fields.get(key).filter(|v| !v.is_null()) {
                let path = value.as_str().ok_or_else(invalid)?;
                if path.is_empty()
                    || path.contains(['\0', '\\'])
                    || Path::new(path)
                        .components()
                        .any(|c| !matches!(c, Component::Normal(_)))
                {
                    return Err(invalid());
                }
            }
        }
        if fields.get("selectors").is_some_and(|v| {
            !v.is_null()
                && !v
                    .as_array()
                    .is_some_and(|s| s.iter().all(|x| x.is_string()))
        }) {
            return Err(invalid());
        }
    }
    Ok(())
}

/// 旧队列中的绝对路径只用于拒绝错配，不能作为读取目录。
pub(super) fn check_origin(root: Option<&Path>, item: &serde_json::Value) -> StudioResult<()> {
    match (&item["project_root"], root) {
        (serde_json::Value::Null, _) => Ok(()),
        (serde_json::Value::String(original), Some(root)) if Path::new(original) == root => Ok(()),
        _ => Err(mismatch()),
    }
}

/// 受管队列按首次受管写入时核实的项目编号绑定。已有工作区写锁时不能重入。
pub(super) fn check_binding(root: Option<&Path>, state: &serde_json::Value) -> StudioResult<()> {
    if let Some(bound) = state.get("project_id") {
        let config = crate::workspace::Workspace::configuration(root.ok_or_else(mismatch)?)?;
        if bound.as_str() != Some(config.id.as_str()) {
            return Err(mismatch());
        }
    }
    Ok(())
}

pub(super) fn is_initialized(root: &Path) -> bool {
    root.join(".pm-studio/project.json").is_file()
}

pub(super) fn normalize_root(root: &Path) -> PathBuf {
    root.canonicalize().unwrap_or_else(|_| root.to_path_buf())
}

/// 核对项目配置可解析、schema 受支持、data_root 合法；损坏配置不得当成项目或个人队列。
pub(super) fn validate_project_config(root: &Path, expected: Option<&str>) -> StudioResult<()> {
    let workspace = crate::workspace::Workspace::inspect(root)?;
    if expected.is_some_and(|id| id != workspace.config().id) {
        return Err(mismatch());
    }
    Ok(())
}

pub(super) fn checked_project_root(hint: &str, expected: Option<&str>) -> StudioResult<PathBuf> {
    let path = PathBuf::from(hint);
    if !path.is_absolute() || hint.contains('\0') {
        return Err(StudioError::new(
            "PATH_REJECTED",
            hint,
            "project_root 使用绝对路径",
        ));
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| StudioError::new("PATH_REJECTED", hint, "project_root 不存在或不可访问"))?;
    if !is_initialized(&canonical) {
        return Err(StudioError::new(
            "PATH_REJECTED",
            hint,
            "project_root 不是已初始化 PM Studio 的项目",
        ));
    }
    validate_project_config(&canonical, expected)?;
    Ok(canonical)
}

pub(super) fn select_store(root: &Path, input: &WorkbenchRequestsInput) -> StudioResult<Store> {
    let requested = input.scope.as_deref().unwrap_or("project");
    if let Some(hint) = input.project_root.as_deref() {
        return Ok(Store::Project(checked_project_root(
            hint,
            input.expected_project_id.as_deref(),
        )?));
    }
    if requested == "personal" {
        return Ok(Store::Personal(workbench_dir()?));
    }
    if requested == "all" {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "scope=all 只能用于 list",
            "改用 project 或 personal",
        ));
    }
    if requested != "project" {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "未知 scope",
            "scope 使用 project、personal 或 all",
        ));
    }
    let canonical = normalize_root(root);
    if is_initialized(&canonical) {
        validate_project_config(&canonical, None)?;
        return Ok(Store::Project(canonical));
    }
    if input.scope.is_some() {
        // 显式选择 project 时不得静默改投个人队列；只有旧调用的默认路径可以回退。
        return Err(StudioError::new(
            "PROJECT_NOT_INITIALIZED",
            "指定的项目根未初始化 PM Studio 项目",
            "核对 project_root 或先运行 project_open；不会改投个人队列",
        ));
    }
    Ok(Store::Personal(workbench_dir()?))
}

pub(super) fn canvas_project_root(store: &Store) -> StudioResult<&PathBuf> {
    match store {
        Store::Project(root) => Ok(root),
        Store::Personal(_) => Err(StudioError::new(
            "INVALID_INPUT",
            "canvas 派单属于项目范围，不能使用 personal",
            "传入已初始化的 project_root 或切换 scope=project",
        )),
    }
}
