//! v5.1 WP0-A：存量项目只读纳管契约、统一分发与摘要投影。
//!
//! 源目录 100% 只读；只有 `bind` / `ingest_html` 获取工作区独占写锁后
//! 才落盘 `.pm-studio/adoption.json` 与画布基线。
pub mod html;
pub mod ingest;
pub mod scan;
pub mod source;
pub mod summary;

use crate::{
    contracts::{StudioError, StudioResult},
    workspace::{Workspace, checked_path},
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) const ADOPTION_FILE: &str = ".pm-studio/adoption.json";

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectAdoptScanInput {
    /// scan（默认，纯只读）| bind（绑定源目录写 .pm-studio/adoption.json）| ingest_html（HTML 0-Token 无损收编到画布）| check_drift（对比上游变化）
    #[serde(default)]
    pub action: Option<String>,
    /// 项目内相对子目录（兼容旧参数；与 source_root 二选一）
    #[serde(default)]
    pub path: Option<String>,
    /// 外部只读源目录绝对路径（支持跨目录纳管，仅只读访问，拒绝 / 与主目录根）
    #[serde(default)]
    pub source_root: Option<String>,
    /// auto | html_prototype | source | axure | pm-docs
    #[serde(default)]
    pub mode: Option<String>,
    /// ingest_html 的目标画布相对路径（默认 <data_root>/artifacts/prototype）
    #[serde(default)]
    pub target_dir: Option<String>,
    /// ingest_html 当目标画布非空时是否允许覆盖（默认 false，Fail-Closed）
    #[serde(default)]
    pub overwrite: Option<bool>,
    #[serde(default)]
    pub max_pages: Option<usize>,
    #[serde(default)]
    pub max_files: Option<usize>,
    /// check_drift 的可选定向复核文件。省略时按纳管扫描范围比较。
    #[serde(default)]
    pub files: Option<Vec<String>>,
}

fn default_schema_version() -> u32 {
    1
}

fn default_stage() -> String {
    "bound".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AdoptionSummary {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub frameworks: Vec<String>,
    #[serde(default)]
    pub ui_libraries: Vec<String>,
    #[serde(default)]
    pub page_count: usize,
    #[serde(default)]
    pub token_count: usize,
    #[serde(default)]
    pub doc_count: usize,
    #[serde(default)]
    pub backend_clue_count: usize,
    #[serde(default)]
    pub external_dep_count: usize,
    #[serde(default)]
    pub spa_risk: bool,
    #[serde(default)]
    pub files_scanned: usize,
    #[serde(default)]
    pub files_truncated: bool,
    #[serde(default)]
    pub screenshot_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct IngestedBoard {
    pub board_file: String,
    pub source_file: String,
    pub source_sha256: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub external_dep_count: usize,
    /// 最近一次收编该画板的 M1 事务操作 ID（v5.2 R1）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub operation_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct ExternalDepWarning {
    pub file: String,
    #[serde(default)]
    pub line: usize,
    pub kind: String,
    pub url: String,
}

/// `.pm-studio/adoption.json` 版本化机器纳管契约（含本机绝对路径，不入用户 Git）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdoptionRecord {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub source_root: String,
    #[serde(default)]
    pub same_directory: bool,
    #[serde(default)]
    pub detected_kind: String,
    #[serde(default = "default_stage")]
    pub stage: String,
    #[serde(default)]
    pub bound_at: String,
    #[serde(default)]
    pub last_scanned_at: String,
    #[serde(default)]
    pub source_digest: String,
    #[serde(default)]
    pub codegraph_available: bool,
    #[serde(default)]
    pub summary: AdoptionSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_dir: Option<String>,
    #[serde(default)]
    pub ingested_boards: Vec<IngestedBoard>,
    #[serde(default)]
    pub external_dep_warnings: Vec<ExternalDepWarning>,
    #[serde(default)]
    pub file_fingerprints: BTreeMap<String, String>,
}

impl AdoptionRecord {
    pub(crate) fn new(
        source_root: &str,
        same_directory: bool,
        outcome: &scan::ScanOutcome,
        now: &str,
    ) -> Self {
        Self {
            schema_version: 1,
            source_root: source_root.to_string(),
            same_directory,
            detected_kind: outcome.detected_kind.clone(),
            stage: "bound".into(),
            bound_at: now.to_string(),
            last_scanned_at: now.to_string(),
            source_digest: outcome.source_digest.clone(),
            codegraph_available: outcome.codegraph_available,
            summary: outcome.summary.clone(),
            canvas_dir: None,
            ingested_boards: Vec::new(),
            external_dep_warnings: outcome.external_dep_warnings.clone(),
            file_fingerprints: outcome.file_fingerprints.clone(),
        }
    }
}

pub(crate) fn read_record(root: &Path) -> Option<AdoptionRecord> {
    let file = checked_path(root, ADOPTION_FILE).ok()?;
    let metadata = fs::symlink_metadata(&file).ok()?;
    if !metadata.file_type().is_file() {
        return None;
    }
    serde_json::from_str(&fs::read_to_string(file).ok()?).ok()
}

/// 同目录临时文件 + rename 原子更新；调用方必须已持有工作区独占锁。
pub(crate) fn write_record(root: &Path, record: &AdoptionRecord) -> StudioResult<()> {
    let directory = checked_path(root, ".pm-studio")?;
    fs::create_dir_all(&directory)?;
    let file = checked_path(root, ADOPTION_FILE)?;
    let temporary = directory.join(format!(".adoption-{}.tmp", std::process::id()));
    fs::write(&temporary, serde_json::to_vec_pretty(record)?)?;
    fs::rename(&temporary, &file)?;
    Ok(())
}

/// UTC ISO-8601 秒级时间戳，避免引入额外依赖。
pub(crate) fn utc_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (hour, minute, second) = (rest / 3600, (rest % 3600) / 60, rest % 60);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// 外部源目录必须是绝对路径的已存在目录；拒绝文件系统根、主目录根与 NUL。
fn resolve_external_source(source: &str) -> StudioResult<PathBuf> {
    if source.contains('\0') {
        return Err(StudioError::new(
            "PATH_REJECTED",
            source,
            "源目录路径不能包含 NUL",
        ));
    }
    let raw = Path::new(source);
    if !raw.is_absolute() {
        return Err(StudioError::new(
            "PATH_REJECTED",
            source,
            "source_root 必须是绝对路径",
        ));
    }
    let canonical = raw
        .canonicalize()
        .map_err(|_| StudioError::new("PATH_REJECTED", source, "外部源目录不存在或不可读"))?;
    if !canonical.is_dir() {
        return Err(StudioError::new(
            "PATH_REJECTED",
            source,
            "source_root 必须指向目录",
        ));
    }
    if canonical.parent().is_none() {
        return Err(StudioError::new(
            "PATH_REJECTED",
            source,
            "拒绝把文件系统根作为源目录",
        ));
    }
    if let Some(home) = std::env::var_os("HOME")
        && let Ok(home) = PathBuf::from(home).canonicalize()
        && canonical == home
    {
        return Err(StudioError::new(
            "PATH_REJECTED",
            source,
            "拒绝把用户主目录根作为源目录",
        ));
    }
    Ok(canonical)
}

/// 统一解析源目录：`source_root` 与 `path` 二选一；都空时读已有纳管契约，否则退回项目根。
pub(crate) fn resolve_source_root(
    workspace_root: &Path,
    input: &ProjectAdoptScanInput,
) -> StudioResult<(PathBuf, bool)> {
    let workspace = workspace_root.canonicalize()?;
    let explicit = input
        .source_root
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let relative = input
        .path
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != ".");
    if explicit.is_some() && relative.is_some() {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "source_root 与 path 只能二选一",
            "选择外部只读源目录，或项目内相对子目录",
        ));
    }
    let target = if let Some(source) = explicit {
        resolve_external_source(source)?
    } else if let Some(relative) = relative {
        checked_path(&workspace, relative)?.canonicalize()?
    } else if let Some(record) = read_record(&workspace) {
        resolve_external_source(&record.source_root)?
    } else {
        workspace.clone()
    };
    if !target.is_dir() {
        return Err(StudioError::new(
            "PATH_REJECTED",
            input.path.clone().unwrap_or_default(),
            "只扫描已存在的目录",
        ));
    }
    let same_directory = target == workspace;
    Ok((target, same_directory))
}

/// 读取项目配置里的 data_root（缺省 pm），只用于同目录自循环排除。
pub(crate) fn data_root_of(root: &Path) -> String {
    let file = root.join(".pm-studio/project.json");
    fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value["data_root"].as_str().map(str::to_string))
        .filter(|value| !value.is_empty() && !value.contains('/'))
        .unwrap_or_else(|| "pm".into())
}

pub(crate) fn skip_top_for(root: &Path, same_directory: bool) -> Vec<String> {
    if !same_directory {
        return Vec::new();
    }
    vec![data_root_of(root), ".pm-studio".into(), ".agents".into()]
}

/// 统一分发入口：scan 纯只读；check_drift 共享只读锁；bind / ingest_html 独占写锁。
pub fn handle(root: &Path, input: &ProjectAdoptScanInput) -> StudioResult<Value> {
    let action = input.action.as_deref().unwrap_or("scan");
    match action {
        "scan" => scan::scan_project(root, input),
        "bind" => bind(root, input),
        "ingest_html" => {
            let mut workspace = Workspace::open(root)?;
            ingest::ingest_html(&mut workspace, input)
        }
        "check_drift" => {
            let workspace = Workspace::open_readonly(root)?;
            check_drift(&workspace, input)
        }
        other => Err(StudioError::new(
            "INVALID_INPUT",
            other,
            "action 使用 scan / bind / ingest_html / check_drift",
        )),
    }
}

/// bind：获取独占写锁，绑定源目录并写入 adoption.json（保留已有收编进度）。
fn bind(root: &Path, input: &ProjectAdoptScanInput) -> StudioResult<Value> {
    let workspace = Workspace::open(root)?;
    let ws_root = workspace.root();
    let (source, same_directory) = resolve_source_root(ws_root, input)?;
    let outcome = scan::scan_target(&source, same_directory, ws_root, input)?;
    let source_text = source.to_string_lossy().to_string();
    let previous = read_record(ws_root).filter(|record| record.source_root == source_text);
    let now = utc_now();
    let mut record = AdoptionRecord::new(&source_text, same_directory, &outcome, &now);
    if let Some(previous) = previous {
        // 顶层返回本次扫描结果，已收编画布的对账基线只在收编成功后推进。
        if previous.stage == "baseline_ingested" || !previous.ingested_boards.is_empty() {
            record.source_digest = previous.source_digest;
            record.file_fingerprints = previous.file_fingerprints;
            record.summary = previous.summary;
            record.external_dep_warnings = previous.external_dep_warnings;
        }
        record.stage = previous.stage;
        record.bound_at = previous.bound_at;
        record.canvas_dir = previous.canvas_dir;
        record.ingested_boards = previous.ingested_boards;
    }
    write_record(ws_root, &record)?;
    let mut value = outcome.value;
    value["action"] = json!("bind");
    value["adoption"] = serde_json::to_value(&record)?;
    Ok(value)
}

/// check_drift：只读对比上游变化，精准列出变更文件。
fn check_drift(workspace: &Workspace, input: &ProjectAdoptScanInput) -> StudioResult<Value> {
    let record = read_record(workspace.root());
    let source = match resolve_source_root(workspace.root(), input) {
        Ok((source, _)) => source,
        Err(error) => {
            if let Some(record) = &record
                && input.source_root.is_none()
                && !Path::new(&record.source_root).is_dir()
            {
                return Ok(json!({
                    "action": "check_drift",
                    "source_root": record.source_root,
                    "source_exists": false,
                    "source_drifted": null,
                    "coverage": "unknown",
                    "unknown": ["source_root_missing"],
                    "changed": [],
                    "added": [],
                    "removed": [],
                    "source_digest": record.source_digest,
                    "stored_digest": record.source_digest,
                }));
            }
            return Err(error);
        }
    };
    let same_directory = record
        .as_ref()
        .map(|record| record.same_directory)
        .unwrap_or(false);
    let skip = skip_top_for(workspace.root(), same_directory);
    let mut files = if input.files.is_some() {
        scan::Walk::default()
    } else {
        scan::collect_files(&source, 2000, &skip)
    };
    let mut missing = Vec::new();
    let requested = if let Some(requested) = input.files.as_deref() {
        if requested.is_empty() || requested.len() > 128 {
            return Err(StudioError::new(
                "INVALID_INPUT",
                "定向复核文件数量不正确",
                "传 1 至 128 个源文件",
            ));
        }
        let mut normalized = std::collections::BTreeSet::new();
        for file in requested {
            let candidate = file.trim().replace('\\', "/");
            if candidate.is_empty()
                || candidate.starts_with('/')
                || candidate
                    .split('/')
                    .any(|part| part == ".." || part.is_empty())
            {
                return Err(StudioError::new(
                    "PATH_REJECTED",
                    file,
                    "files 只能列源目录内的普通相对文件路径",
                ));
            }
            normalized.insert(candidate);
        }
        for name in &normalized {
            let path = checked_path(&source, name)?;
            if path.is_file() {
                files.files.push(name.clone());
            } else if !record
                .as_ref()
                .is_some_and(|r| r.file_fingerprints.contains_key(name))
            {
                missing.push(name.clone());
            }
        }
        // 对明确点名的文件，目录扫描的全局上限不应扩大成未知范围。
        files.truncated = false;
        Some(normalized)
    } else {
        None
    };
    let (digest, fingerprints) = scan::compute_source_digest(&source, &files.files);
    let mut unreadable = files
        .files
        .iter()
        .filter(|path| !fingerprints.contains_key(*path))
        .cloned()
        .collect::<Vec<_>>();
    unreadable.extend(missing);
    let opaque_large = fingerprints
        .iter()
        .filter(|(_, fingerprint)| fingerprint.starts_with("len:"))
        .map(|(path, _)| format!("large_file_content_not_hashed:{path}"))
        .collect::<Vec<_>>();
    let mut stored = record
        .as_ref()
        .map(|record| record.file_fingerprints.clone())
        .unwrap_or_default();
    if let Some(requested) = &requested {
        stored.retain(|path, _| requested.contains(path));
    }
    let mut changed = Vec::new();
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for (path, fingerprint) in &fingerprints {
        match stored.get(path) {
            Some(old) if old != fingerprint => changed.push(path.clone()),
            None if record
                .as_ref()
                .is_some_and(|r| r.summary.files_truncated || r.summary.files_scanned > 2000) =>
            {
                unreadable.push(format!("no_baseline:{path}"))
            }
            None if record.is_some() => added.push(path.clone()),
            None => {}
            _ => {}
        }
    }
    for path in stored.keys() {
        if !files.truncated && !unreadable.contains(path) && !fingerprints.contains_key(path) {
            removed.push(path.clone());
        }
    }
    let drifted = !changed.is_empty() || !added.is_empty() || !removed.is_empty();
    if requested.is_none()
        && record
            .as_ref()
            .is_some_and(|r| r.summary.files_truncated || r.summary.files_scanned > 2000)
    {
        files.truncated = true;
    }
    let coverage = if !unreadable.is_empty() {
        "unknown"
    } else if files.truncated || !opaque_large.is_empty() {
        "incomplete"
    } else {
        "complete"
    };
    let unknown = if !unreadable.is_empty() {
        unreadable
    } else if files.truncated {
        vec!["scan_truncated_or_depth_limited".into()]
    } else if !opaque_large.is_empty() {
        opaque_large
    } else {
        Vec::new()
    };
    Ok(json!({
        "action": "check_drift",
        "source_root": source.to_string_lossy(),
        "source_exists": true,
        "source_drifted": if coverage == "complete" { json!(drifted) } else { Value::Null },
        "coverage": coverage,
        "unknown": unknown,
        "changed": changed,
        "added": added,
        "removed": removed,
        "source_digest": digest,
        "stored_digest": record.as_ref().map(|record| record.source_digest.clone()),
        "files_compared": fingerprints.len(),
        "files_truncated": files.truncated,
        "adoption": record.is_some(),
    }))
}

pub use summary::{studio_summary, summary_for_workspace};
