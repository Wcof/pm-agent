//! v5.1 WP0-A：纳管契约到开局摘要的纯只读投影（阶段推断、漂移、下一步）。
use super::{AdoptionRecord, data_root_of, read_record, scan, skip_top_for};
use crate::workspace::Workspace;
use serde_json::{Value, json};
use std::{fs, path::Path, path::PathBuf};

/// `project_open(initialize:null).summary.adoption` 与 Studio 概览共用的精简摘要。
pub fn summary_for_workspace(workspace: &Workspace) -> Option<Value> {
    let record = read_record(workspace.root())?;
    Some(summary_value(workspace.root(), &record))
}

/// Studio 项目快照用：无纳管契约的老项目返回 null，不改变既有结构。
pub fn studio_summary(root: &Path) -> Value {
    match read_record(root) {
        Some(record) => summary_value(root, &record),
        None => Value::Null,
    }
}

fn summary_value(root: &Path, record: &AdoptionRecord) -> Value {
    let source = PathBuf::from(&record.source_root);
    let source_exists = source.is_dir();
    let (source_drifted, changed) = if source_exists {
        let skip = skip_top_for(root, record.same_directory);
        let files = scan::collect_files(&source, 2000, &skip);
        let (_, fingerprints) = scan::compute_source_digest(&source, &files.files);
        let mut changed = 0usize;
        for (path, fingerprint) in &fingerprints {
            match record.file_fingerprints.get(path) {
                Some(old) if old == fingerprint => {}
                _ => changed += 1,
            }
        }
        for path in record.file_fingerprints.keys() {
            if !fingerprints.contains_key(path) {
                changed += 1;
            }
        }
        (changed > 0, changed)
    } else {
        (false, 0)
    };
    let stage = effective_stage(root, &record.stage);
    json!({
        "source_root": record.source_root,
        "detected_kind": record.detected_kind,
        "stage": stage,
        "source_exists": source_exists,
        "source_drifted": source_drifted,
        "page_count": record.summary.page_count,
        "ingested_boards": record.ingested_boards.len(),
        "canvas_dir": record.canvas_dir,
        "external_dep_warnings": record.external_dep_warnings.len(),
        "external_dep_items": record.external_dep_warnings.iter().take(20).collect::<Vec<_>>(),
        "spa_risk": record.summary.spa_risk,
        "codegraph_available": record.codegraph_available,
        "next_action": next_action(record, &stage, changed),
    })
}

fn effective_stage(root: &Path, base: &str) -> String {
    if base == "verified" || has_approved_signoff(root) {
        return "verified".into();
    }
    if has_reverse_docs(root) {
        return "reverse_drafted".into();
    }
    base.to_string()
}

fn has_approved_signoff(root: &Path) -> bool {
    let directory = root.join(data_root_of(root)).join("signoffs");
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            return false;
        }
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_some_and(|value| value["overall"]["decision"] == "approved")
    })
}

fn has_reverse_docs(root: &Path) -> bool {
    fn visit(directory: &Path, depth: usize) -> bool {
        if depth > 6 {
            return false;
        }
        let Ok(entries) = fs::read_dir(directory) else {
            return false;
        };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && visit(&entry.path(), depth + 1) {
                return true;
            }
            let lower = name.to_ascii_lowercase();
            if kind.is_file()
                && lower.ends_with(".md")
                && (lower.contains("prd") || lower.contains("feature-list"))
            {
                return true;
            }
        }
        false
    }
    visit(&root.join(data_root_of(root)).join("artifacts"), 0)
}

fn next_action(record: &AdoptionRecord, stage: &str, changed: usize) -> String {
    if stage == "verified" {
        return "已完成验收；后续需求按增量方式处理".into();
    }
    if changed > 0 {
        return format!(
            "上游源目录有 {changed} 个文件变动，先调用 project_adopt_scan(action:\"check_drift\") 只做增量刷新"
        );
    }
    if stage == "reverse_drafted" {
        return "现状档案已生成：核对缺口决策卡并完成验收".into();
    }
    match record.detected_kind.as_str() {
        "html_prototype" => {
            let count = record.external_dep_warnings.len();
            if count > 0 {
                format!(
                    "清理 {count} 处外链 CDN，再基于画布基线反推 feature-list / business-flow / 现状 PRD 与缺口决策卡"
                )
            } else {
                "基于画布基线反推 feature-list / business-flow / 现状 PRD 与缺口决策卡".into()
            }
        }
        "source" => "结合代码索引与后端线索产出产品现状地图、设计 Token 基线与缺口决策卡".into(),
        "axure" => "读取 Axure 页面树与控件语义，产出产品现状地图与缺口决策卡".into(),
        "pm-docs" => "把历史文档转换为带出处的产品现状地图、设计 Token 基线与缺口决策卡".into(),
        _ => "先确认源目录类型，再产出产品现状地图与缺口决策卡".into(),
    }
}
