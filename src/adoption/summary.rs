//! v5.1 WP0-A：纳管契约到开局摘要的纯只读投影（阶段推断、漂移、下一步）。
use super::{AdoptionRecord, read_record, scan, skip_top_for};
use crate::workspace::Workspace;
use serde_json::{Value, json};
use std::{path::Path, path::PathBuf};

/// `project_open(initialize:null).summary.adoption` 与 Studio 概览共用的精简摘要。
pub fn summary_for_workspace(workspace: &Workspace) -> Option<Value> {
    let record = read_record(workspace.root())?;
    Some(summary_value(workspace.root(), &record, Some(workspace)))
}

/// Studio 项目快照用：无纳管契约的老项目返回 null，不改变既有结构。
pub fn studio_summary(root: &Path) -> Value {
    match read_record(root) {
        Some(record) => summary_value(root, &record, Workspace::open_readonly(root).ok().as_ref()),
        None => Value::Null,
    }
}

fn summary_value(root: &Path, record: &AdoptionRecord, workspace: Option<&Workspace>) -> Value {
    let source = PathBuf::from(&record.source_root);
    let source_exists = source.is_dir();
    let (source_drifted, changed, coverage) = if source_exists {
        let skip = skip_top_for(root, record.same_directory);
        let files = scan::collect_files(&source, 2000, &skip);
        let (_, fingerprints) = scan::compute_source_digest(&source, &files.files);
        let unreadable = files
            .files
            .iter()
            .any(|path| !fingerprints.contains_key(path));
        let opaque_large = fingerprints
            .values()
            .any(|fingerprint| fingerprint.starts_with("len:"));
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
        (
            (!files.truncated && !unreadable && !opaque_large && !record.summary.files_truncated)
                .then_some(changed > 0),
            changed,
            if unreadable {
                "unknown"
            } else if files.truncated || opaque_large || record.summary.files_truncated {
                "incomplete"
            } else {
                "complete"
            },
        )
    } else {
        (None, 0, "unknown")
    };
    let mut stage = if record.ingested_boards.is_empty() {
        "bound"
    } else {
        "baseline_ingested"
    };
    let scope = page_scope(workspace, record, source_drifted == Some(false));
    if workspace.is_some_and(|ws| has_reverse_docs(ws, record)) {
        stage = "reverse_drafted";
    }
    if !scope.is_empty() && scope.values().all(|v| v["verified"] == true) {
        stage = if scope.values().all(|v| v["signed"] == true) {
            "signed"
        } else {
            "verified"
        };
    }
    json!({
        "source_root": record.source_root,
        "detected_kind": record.detected_kind,
        "stage": stage, "pages":scope,
        "source_exists": source_exists,
        "source_drifted": source_drifted,
        "drift_coverage": coverage,
        "page_count": record.summary.page_count,
        "ingested_boards": record.ingested_boards.len(),
        "canvas_dir": record.canvas_dir,
        "external_dep_warnings": record.external_dep_warnings.len(),
        "external_dep_items": record.external_dep_warnings.iter().take(20).collect::<Vec<_>>(),
        "spa_risk": record.summary.spa_risk,
        "codegraph_available": record.codegraph_available,
        "next_action": next_action(record, stage, changed, coverage),
    })
}

fn page_scope(
    workspace: Option<&Workspace>,
    record: &AdoptionRecord,
    fresh: bool,
) -> std::collections::BTreeMap<String, Value> {
    let mut scope = std::collections::BTreeMap::new();
    let Some(dir) = record.canvas_dir.as_deref() else {
        return scope;
    };
    for board in &record.ingested_boards {
        scope.insert(
            format!("{dir}/{}", board.board_file),
            json!({"registered":false,"verified":false,"signed":false}),
        );
    }
    let Some(ws) = workspace else { return scope };
    for path in ws.files(&ws.data_path("manifests")).unwrap_or_default() {
        let Some(id) = path
            .rsplit('/')
            .next()
            .and_then(|p| p.strip_suffix(".json"))
        else {
            continue;
        };
        let Ok(m) = crate::delivery::read_manifest(ws, id) else {
            continue;
        };
        if m.kind != crate::delivery::ArtifactKind::Prototype {
            continue;
        }
        for page in std::iter::once(&m.path).chain(m.prototype_pages.values()) {
            if let Some(entry) = scope.get_mut(page) {
                let ok =
                    fresh && crate::delivery::status(ws, id).is_ok_and(|v| v["passed"] == true);
                let signed = ok
                    && crate::delivery::signoff::view(ws, &m).is_ok_and(|v| {
                        v["overall"]["decision"] == "approved" && v["overall"]["stale"] == false
                    });
                *entry = json!({"registered":true,"artifact":id,"verified":ok,"signed":signed});
            }
        }
    }
    scope
}

fn has_reverse_docs(ws: &Workspace, record: &AdoptionRecord) -> bool {
    let mut list = false;
    let mut flow = false;
    let mut prd = false;
    let Ok(paths) = ws.files(&ws.data_path("artifacts")) else {
        return false;
    };
    for path in paths {
        if !path.ends_with(".md")
            || ["/reviews/", "/deliveries/", "/.evidence/"]
                .iter()
                .any(|s| path.contains(s))
        {
            continue;
        }
        let Ok(text) = ws.read(&path) else { continue };
        list |= !crate::doc::feature_rows(&text).is_empty();
        flow |= crate::doc::has_process(&text);
        prd |= crate::doc::has_prd_rules(&text)
            && (record.ingested_boards.is_empty()
                || record
                    .ingested_boards
                    .iter()
                    .any(|b| text.contains(&b.board_file)));
    }
    list && flow && prd
}

fn next_action(record: &AdoptionRecord, stage: &str, changed: usize, coverage: &str) -> String {
    if stage == "signed" {
        return "当前导入页面已签收".into();
    }
    if stage == "verified" {
        return "当前导入页面已验证，待人工签收".into();
    }
    if coverage == "unknown" {
        return "上游源目录不可读或已丢失，当前变化范围未知；重新指定可读源目录后再定向复核".into();
    }
    if coverage == "incomplete" {
        return "上游扫描达到范围限制，部分来源未覆盖；缩小到本次目录后调用 check_drift 定向复核"
            .into();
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
