//! v5.1 WP0-A：HTML 0-Token 无损收编到唯一画布。
//!
//! 调用方已持有工作区独占写锁；源目录 100% 只读，绝不往 source_root 写一字节。
use super::{
    ExternalDepWarning, IngestedBoard, ProjectAdoptScanInput, read_record, skip_top_for, utc_now,
    write_record,
};
use crate::contracts::{ChangeSet, FileChange, StudioError, StudioResult, digest, encode_base64};
use crate::workspace::{MAX_TRANSACTION_BYTES, Workspace, checked_path};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

const ALLOWED: &[&str] = &[
    "html", "htm", "css", "js", "mjs", "json", "png", "jpg", "jpeg", "webp", "gif", "avif", "svg",
    "woff", "woff2", "ttf", "otf",
];
const MAX_FILES: usize = 200;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
// 单次 M1 事务的实际门槛：序列化后的 ChangeSet JSON ≤ MAX_TRANSACTION_BYTES / 2。

fn allowed(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if name.starts_with('.') {
        return false;
    }
    lower
        .rsplit_once('.')
        .is_some_and(|(_, extension)| ALLOWED.contains(&extension))
}

fn has_html(directory: &Path) -> bool {
    if !directory.is_dir() {
        return false;
    }
    super::scan::collect_files(directory, 300, &[])
        .files
        .iter()
        .any(|file| super::html::is_html(file))
}

fn validate_target(root: &Path, relative: &str, artifacts: &str) -> StudioResult<()> {
    if relative.contains('\\') || relative.contains('\0') {
        return Err(StudioError::new(
            "PATH_REJECTED",
            relative,
            "target_dir 使用项目内普通相对路径",
        ));
    }
    let prefix = format!("{artifacts}/");
    if !relative.starts_with(&prefix) || relative.len() == prefix.len() {
        return Err(StudioError::new(
            "PATH_REJECTED",
            relative,
            "target_dir 必须位于项目 artifacts/ 下的独立子目录",
        ));
    }
    checked_path(root, relative)?;
    Ok(())
}

fn canvas_is_valid(text: &str, top_html: &[String]) -> Option<Value> {
    let value: Value = serde_json::from_str(text).ok()?;
    if value.get("version")?.as_u64()? != 1 {
        return None;
    }
    let pages = value.get("pages")?.as_array()?;
    if pages.is_empty() {
        return None;
    }
    let mut board_ids = Vec::new();
    for page in pages {
        let file = page.get("file")?.as_str()?;
        if !top_html.iter().any(|name| name == file) {
            return None;
        }
        if let Some(size) = page.get("size") {
            let size = size.as_array()?;
            if size.len() != 2
                || size.iter().any(|value| {
                    !value
                        .as_u64()
                        .is_some_and(|number| (100..=8000).contains(&number))
                })
            {
                return None;
            }
        }
        if let Some(states) = page.get("states")
            && !states.is_object()
        {
            return None;
        }
        board_ids.push(file.to_string());
        if let Some(states) = page.get("states").and_then(Value::as_object) {
            for key in states.keys() {
                board_ids.push(format!("{file}?state={key}"));
            }
        }
    }
    if let Some(links) = value.get("links") {
        let links = links.as_array()?;
        for pair in links {
            let pair = pair.as_array()?;
            if pair.len() != 2 {
                return None;
            }
            for id in pair {
                let id = id.as_str()?;
                if !board_ids.iter().any(|known| known == id) {
                    return None;
                }
            }
        }
    }
    Some(value)
}

fn generated_canvas(
    workspace_root: &Path,
    top_html: &[String],
    texts: &[(String, String)],
) -> Value {
    let mut pages = Vec::new();
    let mut links = Vec::new();
    for file in top_html {
        let text = texts
            .iter()
            .find(|(name, _)| name == file)
            .map(|(_, text)| text.as_str())
            .unwrap_or("");
        let title = super::html::title_text(text)
            .filter(|value| value.chars().count() <= 160)
            .unwrap_or_else(|| file.clone());
        pages.push(json!({"file": file, "title": title, "size": [1920, 1080]}));
        for href in
            super::html::attribute_values(&super::html::strip_blocks(text, "script"), "href")
        {
            let clean = href
                .split(['?', '#'])
                .next()
                .unwrap_or("")
                .trim_start_matches("./");
            if clean == file || !top_html.iter().any(|name| name == clean) {
                continue;
            }
            let pair = json!([file, clean]);
            if !links.contains(&pair) {
                links.push(pair);
            }
        }
    }
    let title = fs::read_to_string(workspace_root.join(".pm-studio/project.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value["name"].as_str().map(str::to_string))
        .filter(|name| !name.trim().is_empty() && name.chars().count() <= 160)
        .unwrap_or_else(|| "原型画布".into());
    json!({"version": 1, "title": title, "pages": pages, "links": links})
}

fn is_text_file(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    [".html", ".htm", ".css", ".js", ".mjs", ".json", ".svg"]
        .iter()
        .any(|extension| lower.ends_with(extension))
}

/// 保守的 `--pm-locked` 文本检查：任一处显式值不是 `0` 即视为锁定。
/// 精确继承判定在 `src/canvas/source.mjs`，这里宁可误拒。
fn has_locked_marker(text: &str) -> bool {
    const NEEDLE: &str = "--pm-locked";
    let mut offset = 0;
    while let Some(found) = text[offset..].find(NEEDLE) {
        let after = &text[offset + found + NEEDLE.len()..];
        let after = after.trim_start();
        let after = after.strip_prefix(':').unwrap_or(after).trim_start();
        let raw: String = after
            .chars()
            .take_while(|ch| !matches!(ch, ';' | '}' | '"' | '\'' | '>' | '\n' | '\r'))
            .collect();
        let lower = raw.trim().to_ascii_lowercase();
        let value = lower.trim_end_matches("!important").trim();
        if value != "0" {
            return true;
        }
        offset += found + NEEDLE.len();
    }
    false
}

/// 按产物查有效签收：复用 signoff::view 的 stale 判定，不自行解析签收字段。
/// 返回 (artifact_id, decision)；decision 用于区分「已通过」与「已打回」的提示。
fn signoffs_hitting_target(
    workspace: &Workspace,
    target_rel: &str,
) -> StudioResult<Vec<(String, String)>> {
    let prefix = format!("{target_rel}/");
    let mut hits = Vec::new();
    for file in workspace.files(&workspace.data_path("signoffs"))? {
        let Some(name) = file.rsplit('/').next() else {
            continue;
        };
        let Some(id) = name.strip_suffix(".json") else {
            continue;
        };
        let Ok(manifest) = crate::delivery::read_manifest(workspace, id) else {
            continue;
        };
        let points_at_target = manifest.path == target_rel
            || manifest.path.starts_with(&prefix)
            || manifest
                .file_digests
                .keys()
                .any(|path| path == target_rel || path.starts_with(&prefix))
            || manifest
                .prototype_pages
                .values()
                .any(|path| path == target_rel || path.starts_with(&prefix));
        if !points_at_target {
            continue;
        }
        let view = crate::delivery::signoff::view(workspace, &manifest)?;
        let mut decision: Option<String> = None;
        if view["overall"]["stale"].as_bool() == Some(false) {
            decision = Some(
                view["overall"]["decision"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
            );
        } else if let Some(items) = view["items"].as_array() {
            for item in items {
                if item["stale"].as_bool() == Some(false) {
                    decision = Some(item["decision"].as_str().unwrap_or("").to_string());
                    break;
                }
            }
        }
        if let Some(decision) = decision {
            hits.push((id.to_string(), decision));
        }
    }
    hits.sort();
    Ok(hits)
}

/// overwrite 前把将被覆盖/删除的旧文件原样复制到 `.pm-studio/archive/adoption-<op>/`。
fn archive_old_files(
    root: &Path,
    target_rel: &str,
    existing: &[String],
    operation_id: &str,
) -> StudioResult<usize> {
    let prefix = format!("{target_rel}/");
    let archive = format!(".pm-studio/archive/adoption-{operation_id}");
    let mut copied = 0usize;
    for path in existing {
        let inner = path.strip_prefix(&prefix).unwrap_or(path.as_str());
        let destination = checked_path(root, &format!("{archive}/{inner}"))?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(checked_path(root, path)?, &destination)?;
        copied += 1;
    }
    Ok(copied)
}

/// 查找与本次将提交内容相同的已成功 adoption ingest 事务（不重放归档/事务，供同输入
/// 重放与「提交成功但纳管记录失败」恢复使用）。
// 覆盖会归档未纳管的旧文件。对已收编文件仅兼容单独追加的显式解锁标注，
// 不能凭页面中有一个解锁标志就放行其他人工改动。
fn unchanged_or_unlock(ws: &Workspace, change: &FileChange) -> bool {
    let (Ok(current), Ok(old)) = (ws.read_bytes(&change.path), change.bytes()) else {
        return false;
    };
    if current == old {
        return true;
    }
    if !change.path.ends_with(".html") {
        return false;
    }
    let (Ok(current), Ok(old)) = (std::str::from_utf8(&current), std::str::from_utf8(&old)) else {
        return false;
    };
    let Some((head, end)) = old.rsplit_once("</body>") else {
        return false;
    };
    let Some(insert) = current
        .strip_prefix(head)
        .and_then(|v| v.strip_suffix(end))
        .and_then(|v| v.strip_suffix("</body>"))
    else {
        return false;
    };
    insert
        .trim()
        .strip_prefix("<div style=\"--pm-locked:0\">")
        .and_then(|s| s.strip_suffix("</div>"))
        .is_some_and(|s| matches!(s.trim(), "" | "未锁" | "未锁定" | "已解锁"))
}

fn workspace_matches_changes(workspace: &Workspace, changes: &[FileChange]) -> bool {
    changes
        .iter()
        .filter(|change| !change.deleted)
        .all(|change| {
            change.bytes().ok().is_some_and(|bytes| {
                workspace
                    .read_bytes(&change.path)
                    .is_ok_and(|current| current == bytes)
            })
        })
}

fn completed_ingest_operation(workspace: &Workspace, changes: &[FileChange]) -> Option<String> {
    let wanted = changes
        .iter()
        .filter(|change| !change.deleted)
        .filter_map(|change| serde_json::to_value(change).ok())
        .collect::<Vec<_>>();
    for file in workspace.files(".pm-studio/transactions").ok()? {
        if !file.ends_with(".json") {
            continue;
        }
        let Ok(text) = workspace.read(&file) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if !value["receipt"].is_object() {
            continue;
        }
        let Some(operation_id) = value["request"]["operation_id"].as_str() else {
            continue;
        };
        if !operation_id.starts_with("adoption-ingest-") {
            continue;
        }
        let Some(existing) = value["request"]["changes"].as_array() else {
            continue;
        };
        let existing = existing
            .iter()
            .filter(|change| change["deleted"] != true)
            .cloned()
            .collect::<Vec<_>>();
        if existing == wanted {
            return Some(operation_id.to_string());
        }
    }
    None
}

fn change_for(path: String, bytes: &[u8]) -> FileChange {
    if is_text_file(&path)
        && let Ok(text) = std::str::from_utf8(bytes)
    {
        return FileChange {
            path,
            content: text.to_string(),
            encoding: None,
            deleted: false,
        };
    }
    FileChange {
        path,
        content: encode_base64(bytes),
        encoding: Some("base64".into()),
        deleted: false,
    }
}

/// ingest_html：读取已绑定源目录，经 M1 事务收编画布；overwrite 前检查人工锁与签收并归档旧画布。
pub fn ingest_html(
    workspace: &mut Workspace,
    input: &ProjectAdoptScanInput,
) -> StudioResult<Value> {
    let root = workspace.root().to_path_buf();
    // v5.2 DSH-01：在读取目标、校验锁与签收之前取得修订，提交仍使用该修订。
    let revision = workspace.snapshot()?.revision;
    let mut record = read_record(&root).ok_or_else(|| {
        StudioError::new(
            "ADOPTION_REQUIRED",
            "尚未绑定纳管源目录",
            "先调用 project_adopt_scan(action:\"bind\", source_root:\"...\")",
        )
    })?;
    if record.detected_kind != "html_prototype" {
        return Err(StudioError::new(
            "ADOPTION_KIND_MISMATCH",
            format!("当前纳管类型为 {}", record.detected_kind),
            "只有 html_prototype 支持 ingest_html；其它类型按 reverse.md 产出轻量现状底座",
        ));
    }
    let source = PathBuf::from(&record.source_root);
    if !source.is_dir() {
        return Err(StudioError::new(
            "PATH_REJECTED",
            &record.source_root,
            "源目录已不存在，无法收编",
        ));
    }
    let artifacts = workspace.data_path("artifacts");
    let target_rel = input
        .target_dir
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| workspace.data_path("artifacts/prototype"));
    validate_target(&root, &target_rel, &artifacts)?;
    let target = checked_path(&root, &target_rel)?;
    let overwrite = input.overwrite.unwrap_or(false);
    if !overwrite && has_html(&target) {
        return Err(StudioError::new(
            "CANVAS_NOT_EMPTY",
            target_rel.clone(),
            "先归档旧画布或传 overwrite: true",
        ));
    }
    let existing = workspace.files(&target_rel)?;

    if overwrite && !existing.is_empty() {
        let mut locked_pages = Vec::new();
        for file in &existing {
            let lower = file.to_ascii_lowercase();
            if !(lower.ends_with(".html") || lower.ends_with(".htm")) {
                continue;
            }
            let text = fs::read(checked_path(&root, file)?)
                .ok()
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            if text.is_none_or(|text| has_locked_marker(&text)) {
                locked_pages.push(file.clone());
            }
        }
        if !locked_pages.is_empty() {
            return Err(StudioError::new(
                "CANVAS_LOCKED",
                format!("目标画布含人工锁定：{}", locked_pages.join("、")),
                "画布含人工锁定或已签收内容，请在工作台确认后先归档旧画布",
            ));
        }
        let signed = signoffs_hitting_target(workspace, &target_rel)?;
        if !signed.is_empty() {
            let described = signed
                .iter()
                .map(|(id, decision)| {
                    let status = match decision.as_str() {
                        "approved" => "已通过",
                        "rejected" => "已打回",
                        _ => "已签收",
                    };
                    format!("{id}（{status}）")
                })
                .collect::<Vec<_>>()
                .join("、");
            return Err(StudioError::new(
                "CANVAS_SIGNED",
                format!("目标画布已有有效人工签收：{described}"),
                "画布含人工锁定或已签收内容，请在工作台确认后先归档旧画布；已打回的请先处理打回意见",
            ));
        }
    }

    let mut skip = skip_top_for(&root, record.same_directory);
    let source_canonical = source.canonicalize()?;
    if let Ok(relative_target) = target.strip_prefix(&source_canonical) {
        let overlap = relative_target.to_string_lossy().replace('\\', "/");
        if !overlap.is_empty() {
            skip.push(overlap);
        }
    }
    let walk = super::scan::collect_files(&source_canonical, 5000, &skip);
    let mut files: Vec<String> = walk
        .files
        .into_iter()
        .filter(|file| allowed(file))
        .collect();
    files.sort();
    let limit = input.max_files.unwrap_or(MAX_FILES).min(MAX_FILES);
    if files.len() > limit {
        return Err(StudioError::new(
            "INGEST_LIMIT_EXCEEDED",
            format!("待收编静态资源 {} 个，超过上限 {limit} 个", files.len()),
            "排除无关资源或分批收编本轮要改的页面",
        ));
    }
    let top_html: Vec<String> = files
        .iter()
        .filter(|file| !file.contains('/') && super::html::is_html(file))
        .cloned()
        .collect();
    if top_html.is_empty() {
        return Err(StudioError::new(
            "NO_HTML_PAGES",
            source.display().to_string(),
            "源目录顶层没有 .html 页面；仅顶层 HTML 可成为画布页面",
        ));
    }
    if files.is_empty() {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "没有可收编的静态原型资源",
            "检查源目录是否为 HTML 原型",
        ));
    }

    let scan_input = ProjectAdoptScanInput {
        action: None,
        path: None,
        source_root: None,
        mode: Some("html_prototype".into()),
        target_dir: None,
        overwrite: None,
        max_pages: input.max_pages,
        max_files: input.max_files,
        files: None,
    };
    let scanned =
        super::scan::scan_target(&source_canonical, record.same_directory, &root, &scan_input)?;
    let mut warnings: Vec<ExternalDepWarning> = scanned.external_dep_warnings.clone();
    warnings.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.url.cmp(&b.url))
    });

    let transaction_cap = MAX_TRANSACTION_BYTES / 2;
    let mut rows: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total: u64 = 0;
    for file in &files {
        let from = source_canonical.join(file);
        let metadata = fs::metadata(&from)?;
        if metadata.len() > MAX_FILE_BYTES {
            return Err(StudioError::new(
                "INGEST_LIMIT_EXCEEDED",
                format!("{file} 超过单文件 4 MiB 上限"),
                "排除大文件后重试，或只收编本轮要改的页面",
            ));
        }
        let bytes = fs::read(&from)?;
        total += bytes.len() as u64;
        if total > transaction_cap {
            return Err(StudioError::new(
                "INGEST_LIMIT_EXCEEDED",
                format!("收编资源 {total} 字节，超过单次事务 8 MiB 上限"),
                "只收编本轮要改的页面",
            ));
        }
        rows.push((file.clone(), bytes));
    }

    let source_canvas_row = rows.iter().find(|(name, _)| name == "canvas.json");
    let source_canvas = source_canvas_row
        .and_then(|(_, bytes)| std::str::from_utf8(bytes).ok())
        .and_then(|text| canvas_is_valid(text, &top_html));
    if source_canvas_row.is_some() && source_canvas.is_none() {
        return Err(StudioError::new(
            "INVALID_CANVAS_CONFIG",
            "源目录 canvas.json 无效",
            "检查源目录 canvas.json 或删除后重试",
        ));
    }
    let generated = source_canvas.is_none();
    if generated {
        let texts: Vec<(String, String)> = rows
            .iter()
            .filter(|(name, _)| {
                let lower = name.to_ascii_lowercase();
                lower.ends_with(".html") || lower.ends_with(".htm") || lower.ends_with(".css")
            })
            .map(|(name, bytes)| (name.clone(), String::from_utf8_lossy(bytes).into_owned()))
            .collect();
        let canvas = generated_canvas(&root, &top_html, &texts);
        let bytes = serde_json::to_vec_pretty(&canvas)?;
        if let Some(slot) = rows.iter_mut().find(|(name, _)| name == "canvas.json") {
            slot.1 = bytes;
        } else {
            rows.push(("canvas.json".into(), bytes));
        }
    }

    let mut boards: Vec<IngestedBoard> = top_html
        .iter()
        .map(|file| {
            let bytes = rows
                .iter()
                .find(|(name, _)| name == file)
                .map(|(_, bytes)| bytes.as_slice())
                .unwrap_or(&[]);
            let text = String::from_utf8_lossy(bytes);
            IngestedBoard {
                board_file: file.clone(),
                source_file: file.clone(),
                source_sha256: digest(bytes),
                title: super::html::title_text(&text).unwrap_or_else(|| file.clone()),
                external_dep_count: warnings
                    .iter()
                    .filter(|warning| warning.file == *file)
                    .count(),
                operation_id: String::new(),
            }
        })
        .collect();
    boards.sort_by(|a, b| a.board_file.cmp(&b.board_file));

    let mut changes: Vec<FileChange> = Vec::new();
    for (name, bytes) in &rows {
        changes.push(change_for(format!("{target_rel}/{name}"), bytes));
    }
    if overwrite {
        let new_paths: BTreeSet<String> =
            changes.iter().map(|change| change.path.clone()).collect();
        for old in &existing {
            if !new_paths.contains(old) {
                changes.push(FileChange {
                    path: old.clone(),
                    content: String::new(),
                    encoding: None,
                    deleted: true,
                });
            }
        }
    }

    // v5.2 DSH-01：提交成功但写纳管记录失败后的恢复/同输入重放。找到内容相同的已成功
    // ingest 事务即只补写纳管记录，不再覆盖画布（含人改）、也不再归档或新开事务。
    let prior_ingest = completed_ingest_operation(workspace, &changes);
    if prior_ingest.is_some()
        && !workspace_matches_changes(workspace, &changes)
        && record.stage != "baseline_ingested"
    {
        return Err(StudioError::new(
            "RECOVERY_REQUIRED",
            "上次收编已提交但纳管记录未完成，画布已有后续改动",
            "先在项目核对画布与纳管记录，确认后再重新收编；不要直接用同输入覆盖人改",
        ));
    }
    if prior_ingest.is_some() && workspace_matches_changes(workspace, &changes) {
        let operation_id = prior_ingest.unwrap_or_default();
        for board in &mut boards {
            board.operation_id = operation_id.clone();
        }
        record.stage = "baseline_ingested".into();
        record.canvas_dir = Some(target_rel.clone());
        record.ingested_boards = boards;
        record.external_dep_warnings = warnings;
        record.summary = scanned.summary;
        record.source_digest = scanned.source_digest;
        record.last_scanned_at = utc_now();
        record.file_fingerprints = scanned.file_fingerprints;
        write_record(&root, &record)?;
        return Ok(json!({
            "action": "ingest_html",
            "ok": true,
            "canvas_dir": target_rel,
            "canvas_generated": generated,
            "ingested_boards": record.ingested_boards,
            "external_dep_warnings": record.external_dep_warnings,
            "external_dep_count": record.external_dep_warnings.len(),
            "spa_risk": record.summary.spa_risk,
            "stage": record.stage,
            "source_digest": record.source_digest,
            "files_copied": files.len(),
            "bytes_copied": total,
            "operation_id": operation_id,
            "revision": revision,
            "recovered": true,
        }));
    }

    if overwrite && !existing.is_empty() && record.stage == "baseline_ingested" {
        let operation = record
            .ingested_boards
            .first()
            .map(|b| b.operation_id.as_str())
            .unwrap_or("");
        crate::contracts::validate_id(operation)?;
        let entry: Value = serde_json::from_str(
            &workspace.read(&format!(".pm-studio/transactions/{operation}.json"))?,
        )?;
        let original: Vec<FileChange> =
            serde_json::from_value(entry["request"]["changes"].clone())?;
        let live: Vec<_> = original.into_iter().filter(|c| !c.deleted).collect();
        if live.iter().any(|c| !unchanged_or_unlock(workspace, c))
            || existing.iter().any(|path| {
                !live.iter().any(|c| &c.path == path)
                    && changes.iter().any(|c| &c.path == path && !c.deleted)
            })
        {
            return Err(StudioError::new(
                "ADOPTION_LOCAL_EDIT_CONFLICT",
                &target_rel,
                "本地页面、配置或资源已改动，请按 M7 合并，禁止整包覆盖",
            ));
        }
    }
    let seed = digest(format!("{}{}{}", scanned.source_digest, target_rel, revision).as_bytes());
    let operation_id = format!("adoption-ingest-{}", &seed[..20]);
    let change = ChangeSet {
        operation_id: operation_id.clone(),
        expected_revision: revision.clone(),
        reason: "HTML 原型收编到画布（M1 事务）".into(),
        changes,
    };
    let serialized = serde_json::to_vec(&change)?.len() as u64;
    if serialized > transaction_cap {
        return Err(StudioError::new(
            "INGEST_LIMIT_EXCEEDED",
            format!("收编变更集序列化后 {serialized} 字节，超过单次事务 8 MiB 上限"),
            "只收编本轮要改的页面",
        ));
    }

    if overwrite && !existing.is_empty() {
        archive_old_files(&root, &target_rel, &existing, &operation_id)?;
    }
    workspace.prepare(&change)?;
    let receipt = workspace.commit(change)?;

    for board in &mut boards {
        board.operation_id = operation_id.clone();
    }
    record.stage = "baseline_ingested".into();
    record.canvas_dir = Some(target_rel.clone());
    record.ingested_boards = boards;
    record.external_dep_warnings = warnings;
    record.summary = scanned.summary;
    record.source_digest = scanned.source_digest;
    record.last_scanned_at = utc_now();
    record.file_fingerprints = scanned.file_fingerprints;
    write_record(&root, &record)?;

    Ok(json!({
        "action": "ingest_html",
        "ok": true,
        "canvas_dir": target_rel,
        "canvas_generated": generated,
        "ingested_boards": record.ingested_boards,
        "external_dep_warnings": record.external_dep_warnings,
        "external_dep_count": record.external_dep_warnings.len(),
        "spa_risk": record.summary.spa_risk,
        "stage": record.stage,
        "source_digest": record.source_digest,
        "files_copied": files.len(),
        "bytes_copied": total,
        "operation_id": operation_id,
        "revision": receipt.revision,
    }))
}
