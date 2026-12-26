//! 单项目唯一画布的诊断：多 `canvas.json` 目录只提示，不破坏既有项目可读性。
use crate::{contracts::StudioResult, workspace::Workspace};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;

fn is_ignored(path: &str) -> bool {
    path.split('/')
        .any(|part| part == ".cache" || part == "node_modules")
}

/// 直接位于 data_root/artifacts 下、包含 canvas.json 的目录（按字典序）。
pub(crate) fn canvas_dirs(workspace: &Workspace) -> StudioResult<Vec<String>> {
    let base = workspace.data_path("artifacts");
    let prefix = format!("{base}/");
    let mut dirs = BTreeSet::new();
    for path in workspace.files(&base)? {
        let normal = path.replace('\\', "/");
        if is_ignored(&normal) {
            continue;
        }
        let Some(rest) = normal.strip_prefix(&prefix) else {
            continue;
        };
        if let Some(directory) = rest.strip_suffix("/canvas.json") {
            dirs.insert(format!("{base}/{directory}"));
        }
    }
    Ok(dirs.into_iter().collect())
}

pub(crate) fn multiple_canvas_warning(dirs: &[String]) -> String {
    format!(
        "MULTIPLE_CANVAS_DIRS: 检测到 {} 个含 canvas.json 的画布目录：{}。每个项目只保留一个正式画布目录：请将旧画布归档到 .pm-studio/archive/<name>-<timestamp>/，或并入唯一画布目录的 canvas.json group 后重新 artifact_register；禁止在 artifacts/ 下新建第二个含 canvas.json 的平行目录。",
        dirs.len(),
        dirs.join("、")
    )
}

pub(crate) fn multiple_canvas_warnings(workspace: &Workspace) -> StudioResult<Vec<String>> {
    let dirs = canvas_dirs(workspace)?;
    if dirs.len() < 2 {
        return Ok(Vec::new());
    }
    Ok(vec![multiple_canvas_warning(&dirs)])
}

/// 在任意已经具有 warnings/design_warnings 的结果上追加多条画布诊断（仅当多目录时）。
pub(crate) fn attach(workspace: &Workspace, value: &mut Value) -> StudioResult<()> {
    let warnings = multiple_canvas_warnings(workspace)?;
    if warnings.is_empty() {
        return Ok(());
    }
    if let Some(existing) = value.get_mut("warnings").and_then(Value::as_array_mut) {
        existing.extend(warnings.iter().cloned().map(Value::String));
    } else {
        value["warnings"] = json!(warnings);
    }
    if let Some(existing) = value
        .get_mut("design_warnings")
        .and_then(Value::as_array_mut)
    {
        for warning in &warnings {
            existing.push(json!({"code": "MULTIPLE_CANVAS_DIRS", "message": warning}));
        }
    }
    Ok(())
}

/// 把 attach 包成单行可用的 Value→Value 形式，供 design.rs 的小入口调用。
pub(crate) fn attach_root(mut value: Value, root: &Path) -> StudioResult<Value> {
    let Ok(workspace) = Workspace::inspect(root) else {
        return Ok(value);
    };
    attach(&workspace, &mut value)?;
    Ok(value)
}

/// 主画布目录：配置值 → 与已登记 prototype manifest 匹配的目录 → 字典序第一。
pub(crate) fn primary_prototype_dir(
    workspace: &Workspace,
    dirs: &[String],
) -> StudioResult<Option<String>> {
    if let Some(configured) = workspace.config().primary_prototype_dir.as_deref() {
        let normalized = configured.trim().trim_end_matches('/');
        if let Some(hit) = dirs.iter().find(|item| item.as_str() == normalized) {
            return Ok(Some(hit.clone()));
        }
    }
    let mut matched = BTreeSet::new();
    for file in workspace.files(&workspace.data_path("manifests"))? {
        if !file.ends_with(".json") {
            continue;
        }
        let Ok(text) = workspace.read(&file) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if manifest["kind"] != "prototype" {
            continue;
        }
        let mut candidates: Vec<&str> = manifest["path"].as_str().into_iter().collect();
        if let Some(pages) = manifest["prototype_pages"].as_object() {
            candidates.extend(pages.values().filter_map(Value::as_str));
        }
        for candidate in candidates {
            if let Some((directory, _)) = candidate.rsplit_once('/')
                && let Some(hit) = dirs.iter().find(|item| item.as_str() == directory)
            {
                matched.insert(hit.clone());
            }
        }
    }
    if let Some(hit) = matched.into_iter().next() {
        return Ok(Some(hit));
    }
    Ok(dirs.first().cloned())
}
