use super::*;
use crate::contracts::StudioResult;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

// ─────────────────────────── 轻量快照基线与精准 Diff ───────────────────────────

pub(super) fn read_sync_baseline(dir: &Path) -> Option<Value> {
    let value = load_sidecar_json(dir, "sync-baseline.json", Value::Null).ok()?;
    (value["schema_version"] == 1 && value["text"].is_string() && value["digest"].is_string())
        .then_some(value)
}

pub(super) fn write_sync_baseline(
    dir: &Path,
    text: &str,
    file_digest: &str,
) -> StudioResult<Value> {
    let baseline = json!({
        "schema_version": 1,
        "captured_at": now_ms(),
        "digest": file_digest,
        "text": text,
    });
    save_sidecar_json(dir, "sync-baseline.json", &baseline)?;
    Ok(baseline)
}

pub(super) fn line_change_counts(before: &str, after: &str) -> (usize, usize) {
    let left: Vec<&str> = before.lines().collect();
    let right: Vec<&str> = after.lines().collect();
    if left.len().saturating_mul(right.len()) <= 16_000_000 {
        let mut previous = vec![0usize; right.len() + 1];
        for a in &left {
            let mut current = vec![0usize; right.len() + 1];
            for (index, b) in right.iter().enumerate() {
                current[index + 1] = if a == b {
                    previous[index] + 1
                } else {
                    current[index].max(previous[index + 1])
                };
            }
            previous = current;
        }
        let common = previous[right.len()];
        return (left.len() - common, right.len() - common);
    }
    let mut counts: BTreeMap<&str, i32> = BTreeMap::new();
    for line in &left {
        *counts.entry(line).or_default() += 1;
    }
    let mut common = 0usize;
    for line in &right {
        if let Some(count) = counts.get_mut(line)
            && *count > 0
        {
            *count -= 1;
            common += 1;
        }
    }
    (left.len() - common, right.len() - common)
}

pub(super) fn section_digest_map(doc: &ParsedDoc) -> BTreeMap<String, (String, String)> {
    let mut map = BTreeMap::new();
    for (index, section) in doc.sections.iter().enumerate() {
        let mut key = if section.anchor.is_empty() {
            format!("section-{index}")
        } else {
            section.anchor.clone()
        };
        if map.contains_key(&key) {
            key = format!("{key}-{index}");
        }
        map.insert(
            key,
            (
                section.title.clone(),
                doc.lines[section.start..section.end].join("\n"),
            ),
        );
    }
    map
}

pub fn studio_doc_diff(root: &Path, path: &str) -> StudioResult<Value> {
    let root = root.canonicalize()?;
    let (text, file_digest) = read_doc_text(&root, path)?;
    let dir = sidecar_dir(&root, path)?;
    let baseline = match read_sync_baseline(&dir) {
        Some(value) => value,
        None => {
            write_sync_baseline(&dir, &text, &file_digest)?;
            return Ok(json!({
                "path": norm(path), "changed_sections": [], "added_lines": 0, "removed_lines": 0,
                "has_diff": false, "baseline_created": true, "file_digest": file_digest,
            }));
        }
    };
    if baseline["digest"].as_str() == Some(file_digest.as_str()) {
        return Ok(json!({
            "path": norm(path), "changed_sections": [], "added_lines": 0, "removed_lines": 0,
            "has_diff": false, "file_digest": file_digest,
        }));
    }
    let old_text = baseline["text"].as_str().unwrap_or("");
    let old_doc = parse_doc(old_text);
    let new_doc = parse_doc(&text);
    let old_sections = section_digest_map(&old_doc);
    let new_sections = section_digest_map(&new_doc);
    let mut changed_sections = Vec::new();
    for (anchor, (title, after)) in &new_sections {
        let before = old_sections
            .get(anchor)
            .map(|(_, content)| content.as_str())
            .unwrap_or("");
        if before != after {
            changed_sections.push(json!({
                "anchor": anchor,
                "title": title,
                "hunks": [{"before": before, "after": after}],
            }));
        }
    }
    for (anchor, (title, before)) in &old_sections {
        if !new_sections.contains_key(anchor) {
            changed_sections.push(json!({
                "anchor": anchor,
                "title": title,
                "hunks": [{"before": before, "after": ""}],
            }));
        }
    }
    let (removed_lines, added_lines) = line_change_counts(old_text, &text);
    Ok(json!({
        "path": norm(path),
        "changed_sections": changed_sections,
        "added_lines": added_lines,
        "removed_lines": removed_lines,
        "has_diff": !changed_sections.is_empty() || added_lines > 0 || removed_lines > 0,
        "file_digest": file_digest,
    }))
}

/// Studio 内部 UI 单次聚合读取：一次子进程往返拿到 PRD 页面所需的全部只读数据。
/// 不新增共享 MCP 工具；任何 mode 的返回结构仍与独立 doc_read 命令一致。
pub fn studio_doc_bundle(root: &Path, path: &str) -> StudioResult<Value> {
    let root = root.canonicalize()?;
    let read = |mode: &str, anchors: Option<Vec<String>>| {
        doc_read(
            &root,
            &DocReadInput {
                path: path.to_owned(),
                mode: Some(mode.to_owned()),
                anchors,
                anchor: None,
                line_range: None,
                board: None,
                boards: None,
                rule_ids: None,
                include_global: None,
                ..Default::default()
            },
        )
    };
    let outline = read("outline", None)?;
    let file_digest = outline["file_digest"].clone();
    let anchors: Vec<String> = outline["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|section| section["anchor"].as_str().map(str::to_owned))
        .filter(|anchor| !anchor.is_empty())
        .collect();
    let mut sections = Vec::new();
    for chunk in anchors.chunks(16) {
        let mut got = read("section", Some(chunk.to_vec()))?;
        sections.extend(
            got["sections"]
                .as_array_mut()
                .map(std::mem::take)
                .unwrap_or_default(),
        );
    }
    let contract = read("contract", None)?;
    let comments = read("comments", None)?;
    let history = read("history", None)?;
    let diff = studio_doc_diff(&root, path)?;
    Ok(json!({
        "path": norm(path),
        "file_digest": file_digest,
        "outline": outline,
        "sections": sections,
        "contract": contract,
        "comments": comments,
        "history": history,
        "diff": diff,
    }))
}

pub fn studio_doc_baseline_reset(root: &Path, path: &str) -> StudioResult<Value> {
    let root = root.canonicalize()?;
    let (text, file_digest) = read_doc_text(&root, path)?;
    let dir = sidecar_dir(&root, path)?;
    let baseline = write_sync_baseline(&dir, &text, &file_digest)?;
    Ok(json!({
        "reset": true,
        "path": norm(path),
        "digest": file_digest,
        "captured_at": baseline["captured_at"].clone(),
        "has_diff": false,
    }))
}
