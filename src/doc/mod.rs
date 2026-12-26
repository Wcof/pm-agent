//! Markdown 文档双读与原子编辑引擎（PRD / 功能清单 / 流程图 / 规则契约）。

mod contract;
mod diff;
mod edit;
mod features;
mod flows;
mod parse;
mod read;
pub mod review_report;
pub mod run_report;
mod scaffold;

pub use contract::{DocCompileContractInput, doc_compile_contract};
pub use diff::{studio_doc_baseline_reset, studio_doc_bundle, studio_doc_diff};
pub use edit::DocEditInput;
pub use features::{document_doc_type, feature_list_summary};
pub use flows::mermaid_block_count;
pub use parse::{
    board_bindings, document_template, template_prd_diagnostics,
    template_prd_diagnostics_with_extra,
};
pub use read::{DocReadInput, doc_read};
pub use scaffold::{doc_create_scaffold, doc_edit, doc_edit_ui};

use crate::{
    contracts::{StudioError, StudioResult, digest, validate_id},
    workspace::checked_path,
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_DOC_BYTES: u64 = 4 * 1024 * 1024;
const HISTORY_LIMIT: usize = 60;
const CHECKPOINT_LIMIT: usize = 20;
const MAX_BATCH: usize = 32;

use contract::{no_contract_sync, save_document};
use edit::{
    apply_single_edit, find_tables, history_entry, history_snapshot_baseline, parse_tables,
    rebase_anchor, require_anchor, require_section, touch_checkpoint,
};
use features::{doc_read_features, feature_matches_filter, parse_feature_tables};
use flows::{
    available_boards, board_bound_sections, contains_rule_token, doc_read_flows,
    explicit_board_bindings, global_section_slice, matched_rule_objects, normalize_board_token,
    own_end, requested_boards, rule_token_matches, section_by_anchor, section_json, section_text,
    slice_section_value, text_by_anchor,
};
use parse::{ParsedDoc, heading_parts, parse_doc, split_anchor};
use read::{read_comments, read_history};

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub(super) fn invalid(message: impl Into<String>, action: &str) -> StudioError {
    StudioError::new("INVALID_INPUT", message, action)
}

pub(super) fn norm(path: &str) -> String {
    path.replace('\\', "/")
}

pub(super) fn checked_doc(root: &Path, path: &str) -> StudioResult<PathBuf> {
    if path.is_empty() || path.len() > 2048 || path.contains('\0') {
        return Err(StudioError::new(
            "PATH_REJECTED",
            path,
            "使用工作区内相对 Markdown 路径",
        ));
    }
    let file = checked_path(root, &norm(path))?;
    if file
        .extension()
        .and_then(|ext| ext.to_str())
        .is_none_or(|ext| !ext.eq_ignore_ascii_case("md"))
    {
        return Err(StudioError::new(
            "PATH_REJECTED",
            path,
            "doc_read/doc_edit 只接受 .md 文件",
        ));
    }
    let metadata = fs::metadata(&file)?;
    if !metadata.is_file() || metadata.len() > MAX_DOC_BYTES {
        return Err(StudioError::new("SIZE_LIMIT", path, "单文件上限 2 MiB"));
    }
    Ok(file)
}

pub(super) fn read_doc_text(root: &Path, path: &str) -> StudioResult<(String, String)> {
    let file = checked_doc(root, path)?;
    let bytes = fs::read(&file)?;
    let text = String::from_utf8(bytes.clone())
        .map_err(|_| StudioError::new("INVALID_ENCODING", path, "PRD 必须是 UTF-8 文本"))?;
    Ok((text, digest(&bytes)))
}

pub(super) fn sidecar_path(path: &str) -> String {
    format!(".pm-studio/docs/{}", &digest(norm(path).as_bytes())[..20])
}

pub(crate) fn history_path(path: &str) -> String {
    format!("{}/history.json", sidecar_path(path))
}

pub(super) fn sidecar_dir(root: &Path, path: &str) -> StudioResult<PathBuf> {
    checked_path(root, &sidecar_path(path))
}

pub(super) fn load_sidecar_json(dir: &Path, name: &str, default: Value) -> StudioResult<Value> {
    let path = dir.join(name);
    if !path.is_file() {
        return Ok(default);
    }
    let bytes = fs::read(&path)?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(StudioError::new("SIZE_LIMIT", name, "侧车文件过大"));
    }
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) fn save_sidecar_json(dir: &Path, name: &str, value: &Value) -> StudioResult<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(name);
    let temporary = dir.join(format!(".doc-sidecar-{name}-{}", now_ms()));
    let bytes = serde_json::to_vec_pretty(value)?;
    fs::write(&temporary, &bytes)?;
    fs::rename(&temporary, &path)?;
    Ok(())
}
