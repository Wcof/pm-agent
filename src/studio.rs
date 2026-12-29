//! 可视化应用层。聚合项目内已保存的事实，任务声明和当前验收分开返回。
use crate::{
    contracts::{StudioError, StudioResult},
    delivery, memory, observability, workflow,
    workspace::{ArtifactDigests, Workspace, checked_path},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Command,
};

pub fn launch(root: &Path, flags: &[String], explicit: bool) -> StudioResult<()> {
    let exe = std::env::current_exe()?;
    let candidates = [
        std::env::var_os("PERSONS_STUDIO_DIR").map(std::path::PathBuf::from),
        exe.parent().map(|p| p.join("persons-studio")),
        Some(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../PersonsStudio")),
        Some(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../PMStudio")),
    ];
    let launcher = candidates
        .into_iter()
        .flatten()
        .map(|dir| dir.join("bin/persons-studio.mjs"))
        .find(|p| p.is_file())
        .ok_or_else(|| {
            StudioError::new(
                "PERSONS_STUDIO_NOT_FOUND",
                "工作台 UI（Persons Studio）已拆分为独立仓库",
                "请安装并启动 Persons Studio，或设置 PERSONS_STUDIO_DIR 指向其目录（仓库：https://github.com/Wcof/PersonsStudio）",
            )
        })?;
    let mut cmd = Command::new("node");
    cmd.arg(launcher).env("PM_AGENT_BIN", &exe);
    if explicit
        || (flags.iter().all(|s| s == "--no-open")
            && root.join(".pm-studio/project.json").is_file())
    {
        cmd.arg(root);
    }
    cmd.args(flags);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(cmd.exec().into())
    }
    #[cfg(not(unix))]
    if cmd.status()?.success() {
        Ok(())
    } else {
        Err(StudioError::new(
            "STUDIO_FAILED",
            "无法启动 Persons Studio 工作台",
            "检查 Node.js 与 PERSONS_STUDIO_DIR 配置",
        ))
    }
}

fn modified(ws: &Workspace, file: &str) -> StudioResult<u64> {
    Ok(checked_path(ws.root(), file)?
        .metadata()?
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64)
}

fn stored_ids(ws: &Workspace, folder: &str) -> StudioResult<Vec<String>> {
    let prefix = format!("{folder}/");
    Ok(ws
        .files(folder)?
        .iter()
        .filter_map(|p| {
            p.replace(std::path::MAIN_SEPARATOR, "/")
                .strip_prefix(&prefix)?
                .strip_suffix(".json")
                .map(str::to_owned)
        })
        .collect())
}

fn bounded_text(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_owned()
    } else {
        text.chars().take(limit).collect::<String>() + "…"
    }
}

/// 只有 Studio 自带执行器算机器实测；其他执行者（含 AI 自评）一律待人工复核。
fn trust_tier(executor: &str) -> &'static str {
    match executor {
        "pm-studio" | "pm-studio-browser" => "machine",
        _ => "ai_self_review",
    }
}

/// 从各报告首份 ExecutionEvidence 只读解析逐条用例结果；解析失败静默降级，不阻塞项目打开。
fn case_results(ws: &Workspace, manifest: &delivery::ArtifactManifest) -> Vec<Value> {
    let expected: std::collections::BTreeMap<&str, &Value> = manifest
        .verification_cases
        .iter()
        .map(|case| (case.id.as_str(), &case.expected))
        .collect();
    let mut output = Vec::new();
    for report in &manifest.reports {
        let tier = trust_tier(&report.executor);
        let Some(evidence_path) = report.evidence.first() else {
            continue;
        };
        let Ok(bytes) = ws.read_bytes(evidence_path) else {
            continue;
        };
        let Ok(execution) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        let Some(items) = execution.get("results").and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            let Some(case_id) = item.get("case_id").and_then(Value::as_str) else {
                continue;
            };
            let actual = item.get("actual").cloned().unwrap_or(Value::Null);
            let passed = expected
                .get(case_id)
                .is_some_and(|expected| **expected == actual);
            let mut quotes: Vec<String> = Vec::new();
            let mut screenshots: Vec<String> = Vec::new();
            if let Some(observation_path) = item
                .get("evidence")
                .and_then(Value::as_array)
                .and_then(|items| items.first())
                .and_then(Value::as_str)
                && let Ok(observation_bytes) = ws.read_bytes(observation_path)
                && let Ok(observation) = serde_json::from_slice::<Value>(&observation_bytes)
            {
                if let Some(citations) = observation
                    .pointer("/observations/citations")
                    .and_then(Value::as_array)
                {
                    for citation in citations {
                        if let Some(quote) = citation.get("quote").and_then(Value::as_str) {
                            quotes.push(bounded_text(quote.trim(), 200));
                        }
                    }
                }
                if let Some(attachments) = observation.get("attachments").and_then(Value::as_array)
                {
                    for attachment in attachments {
                        if let Some(path) = attachment.as_str()
                            && path.to_ascii_lowercase().ends_with(".png")
                        {
                            screenshots.push(path.to_owned());
                        }
                    }
                }
            }
            let summary = match &actual {
                Value::Null => "未执行".to_owned(),
                Value::String(text) => bounded_text(text, 200),
                other => bounded_text(&other.to_string(), 200),
            };
            output.push(json!({
                "case_id": case_id,
                "check": report.check,
                "passed": passed,
                "executor": report.executor,
                "trust_tier": tier,
                "summary": summary,
                "quotes": quotes.into_iter().take(8).collect::<Vec<_>>(),
                "screenshots": screenshots.into_iter().take(12).collect::<Vec<_>>(),
            }));
        }
    }
    output
}

type Inventory = StudioResult<BTreeMap<String, memory::ContextHit>>;

fn artifact(
    ws: &Workspace,
    id: &str,
    records: &Inventory,
    home: Option<&mut BTreeMap<String, StudioResult<Value>>>,
    digests: Option<&ArtifactDigests<'_>>,
) -> StudioResult<Value> {
    let m = delivery::read_manifest(ws, id)?;
    if m.id != id || !m.path.starts_with(&ws.data_path("artifacts/")) {
        return Err(StudioError::new(
            "INVALID_ARTIFACT",
            id,
            "核对登记文件的标识与路径",
        ));
    }
    if let Some(statuses) = home {
        let status = match records {
            Ok(inventory) => delivery::status_with_manifest(ws, id, false, &m, inventory, digests),
            Err(error) => Err(error.clone()),
        };
        let progress = delivery::progress_from_result(ws, id, &status);
        let current = status.as_ref().is_ok_and(|v| v["current"] == true);
        statuses.insert(id.to_owned(), status);
        delivery::signoff::view_with_current(ws, &m, || current)?;
        return Ok(json!({"id":id,"path":m.path,"kind":m.kind,"progress":progress}));
    }
    let progress = delivery::progress(ws, id);
    let mut screenshot_paths: Vec<(usize, String, String)> = m
        .reports
        .iter()
        .enumerate()
        .flat_map(|(index, report)| {
            report
                .evidence_digests
                .iter()
                .filter(|(path, _)| {
                    path.ends_with(".png") && path.starts_with(&ws.data_path("artifacts/"))
                })
                .map(move |(path, digest)| (index, path.clone(), digest.clone()))
        })
        .collect();
    // 4.5：新报告写在后面；先取最新报告，并让 .evidence 的实拍图优先，防旧报告占满窗口。
    screenshot_paths.sort_by(|(left_index, left, _), (right_index, right, _)| {
        let left_evidence = left.contains("/.evidence/");
        let right_evidence = right.contains("/.evidence/");
        right_evidence
            .cmp(&left_evidence)
            .then_with(|| right_index.cmp(left_index))
            .then_with(|| left.cmp(right))
    });
    let mut seen = BTreeSet::new();
    let screenshots: Vec<_> = screenshot_paths
        .into_iter()
        .filter_map(|(_, path, digest)| seen.insert(path.clone()).then_some((path, digest)))
        .take(128)
        .collect();
    let reports: Vec<_> = m
        .reports
        .iter()
        .map(|r| {
            json!({
                "check": r.check, "status": r.status,
                "evidence": r.evidence, "executor": r.executor,
                "limitations": r.limitations,
                "evidence_digests": r.evidence_digests,
                "trust_tier": trust_tier(&r.executor)
            })
        })
        .collect();
    let cases: Vec<_> = m
        .verification_cases
        .iter()
        .map(|case| {
            json!({
                "id": case.id,
                "check": case.check,
                "procedure": case.procedure,
                "covers": case.covers,
                "expected": case.expected,
                "steps": case.steps,
                "step_count": case.steps.len()
            })
        })
        .collect();
    let case_results = case_results(ws, &m);
    let human_signoff = delivery::signoff::view(ws, &m)?;
    Ok(json!({
        "id":id,
        "path": m.path,
        "kind": m.kind,
        "artifact_digest": m.artifact_digest,
        "verification_digest": m.verification_digest,
        "inputs": m.input_digests.keys().collect::<Vec<_>>(),
        "required": m.required_checks,
        "reports": reports,
        "plan": m.prototype_plan,
        "pages": m.prototype_pages,
        "rules": m.business_rules,
        "rule_contract": m.rule_contract,
        "cases": cases,
        "case_results": case_results,
        "screenshots": screenshots,
        "progress": progress,
        "human_signoff": human_signoff
    }))
}

/// 不走项目安装的可执行文件，不将浏览记为模型调用。仅向本机界面投影当前项目的记录。
fn confirm_revision(ws: &Workspace, revision: &str) -> StudioResult<()> {
    if ws.snapshot()?.revision != revision {
        return Err(StudioError::new(
            "REVISION_CONFLICT",
            "读取期间原稿有变化",
            "请刷新后重试",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    Home,
    Project,
    Card,
}

pub fn project(root: &Path) -> StudioResult<Value> {
    read_project(root, View::Project)
}

pub(crate) fn home_project(root: &Path) -> StudioResult<Value> {
    read_project(root, View::Home)
}

pub fn project_summary(root: &Path) -> StudioResult<Value> {
    read_project(root, View::Card)
}

fn read_project(root: &Path, view: View) -> StudioResult<Value> {
    let ws = Workspace::inspect(root)?;
    let config = ws.config();
    let (revision, digests) = ws.read_revision(view == View::Home)?;
    let mut warnings = Vec::new();
    let records = memory::records(&ws);
    if let Err(e) = &records {
        warnings.push(format!(
            "知识记录读取失败（{}），请核对记录格式和引用。",
            e.code
        ));
    }
    let mut ids: BTreeSet<_> = stored_ids(&ws, &ws.data_path("manifests"))?
        .into_iter()
        .collect();
    let mut runs = vec![];
    for id in stored_ids(&ws, ".pm-studio/runs")? {
        match workflow::read_task(&ws, &id) {
            Ok(task) => {
                ids.extend(task.contract.artifacts.iter().cloned());
                runs.push((task, modified(&ws, &format!(".pm-studio/runs/{id}.json"))?));
            }
            Err(e) => warnings.push(format!("无法读取任务 {id}（{}）", e.code)),
        }
    }
    // 首页的验收、签收与任务复核只在本次读取内共享结果，返回前再次核对内容修订。
    let mut statuses = (view == View::Home).then(BTreeMap::new);
    let artifacts: Vec<_> = ids
        .iter()
        .map(|id| {
            artifact(&ws, id, &records, statuses.as_mut(), digests.as_ref()).unwrap_or_else(|e| {
                let state = if e.code == "ARTIFACT_UNREGISTERED" {
                    "unregistered"
                } else {
                    "unreadable"
                };
                json!({"id":id,"progress":{"state":state,"error_code":e.code}})
            })
        })
        .collect();
    let mut tasks = vec![];
    for (task, date) in runs {
        let invalid = records
            .as_ref()
            .ok()
            .map(|r| workflow::invalidated_inputs(&ws, &task, r));
        let issues = match &statuses {
            Some(checked) => workflow::completion_issues_with_statuses(&ws, &task, checked),
            None => workflow::completion_issues(&ws, &task),
        };
        let mut item = json!({
            "id":task.id,"updated":date,"contract":task.contract,"status":task.status,
            "stage":task.stage,"revision":task.revision,"stale":invalid,"issues":issues
        });
        if view == View::Project {
            item["inputs"] = json!(task.inputs.keys().collect::<Vec<_>>());
            item["results"] = json!(task.results);
            item["history"] = json!(task.history);
        } else if view == View::Home
            && let Some(last) = task.history.last()
        {
            item["history"] = json!([{"summary":last.summary}]);
        }
        tasks.push(item);
    }
    tasks.sort_by_key(|t| std::cmp::Reverse(t["updated"].as_u64()));
    let mut events = vec![];
    let mut activity = 0u64;
    if view != View::Home {
        match observability::diagnostics(ws.root()) {
            Ok(d) => {
                if d["malformed_lines"] != 0 {
                    warnings.push("部分执行记录损坏，已跳过。".into());
                }
                for e in d["timeline"].as_array().into_iter().flatten().rev() {
                    if view == View::Card {
                        if e["purpose"] == "usage" {
                            activity = activity.max(e["timestamp_ms"].as_u64().unwrap_or(0));
                        }
                        continue;
                    }
                    if e["outcome"] == "started" {
                        continue;
                    }
                    events.push(json!({
                        "time":e["timestamp_ms"],
                        "tool": e["tool"],
                        "event": e["event"],
                        "outcome": e["outcome"],
                        "host": e["host"],
                        "transport": e["transport"],
                        "purpose": e["purpose"],
                        "duration": e["duration_ms"],
                        "task": e["task_id"],
                        "run": e["run_id"],
                        "error": e["error_code"]
                    }));
                }
            }
            Err(e) => warnings.push(format!("运行记录不可用（{}）", e.code)),
        }
    }
    if view == View::Card {
        let docs = document_entries(&ws)?;
        let updated = activity.max(docs.first().map_or(0, |(_, time)| *time)).max(
            tasks
                .first()
                .and_then(|task| task["updated"].as_u64())
                .unwrap_or(0),
        );
        confirm_revision(&ws, &revision)?;
        let summary = json!({
            "status_data": {"tasks": tasks, "warnings": warnings, "artifacts": artifacts},
            "updated": updated, "cover_candidates": cover_candidates(&artifacts), "dataRoot": config.data_root,
        });
        return Ok(crate::recovery::with_summary(summary, ws.root(), &revision));
    }
    let mut docs = vec![];
    let (paths, directories) = project_files(&ws)?;
    for path in paths {
        // 首页仍按原上限读取并检查 UTF-8，省去正文解析、序列化和副本。
        let body = ws.read(&path)?;
        if view == View::Home {
            docs.push(json!({"updated":modified(&ws,&path)?}));
            continue;
        }
        let title = body
            .lines()
            .find_map(|line| line.strip_prefix("# "))
            .unwrap_or_else(|| path.rsplit('/').next().unwrap_or(&path));
        let doc_type = crate::doc::document_doc_type(&body).unwrap_or_else(|| {
            let lower = path.to_ascii_lowercase();
            if lower.contains("prd") {
                "prd".to_owned()
            } else if lower.contains("flow") {
                "business-flow".to_owned()
            } else if lower.contains("feature") {
                "feature-list".to_owned()
            } else {
                "document".to_owned()
            }
        });
        let flow_count = crate::doc::mermaid_block_count(&body);
        docs.push(json!({
            "title":title, "path":path, "body":body, "updated":modified(&ws,&path)?,
            "docType":doc_type, "flowCount":flow_count
        }));
    }
    docs.sort_by_key(|d| std::cmp::Reverse(d["updated"].as_u64()));
    if view == View::Home {
        confirm_revision(&ws, &revision)?;
        return Ok(json!({
            "name":config.name,"id":config.id,"mode":config.mode,"revision":revision,
            "tasks":tasks,"docs":docs,"directories":directories,"artifacts":artifacts
        }));
    }
    let local: Vec<_> = records
        .iter()
        .flat_map(|r| r.values())
        .filter(|h| !h.id.starts_with("personal-"))
        .map(|h| json!({"path":h.path,"record":h.record}))
        .collect();
    confirm_revision(&ws, &revision)?;
    let primary_prototype_dir = crate::canvas_diag::primary_prototype_dir(
        &ws,
        &directories.iter().cloned().collect::<Vec<_>>(),
    )?;
    let summary = json!({
        "version":env!("CARGO_PKG_VERSION"),
        "name": config.name,
        "id": config.id,
        "mode": config.mode,
        "gateMode": config.gate_mode,
        "dataRoot": config.data_root,
        "adoption": crate::adoption::studio_summary(ws.root()),
        "primary_prototype_dir": primary_prototype_dir,
        "revision": revision,
        "tasks": tasks,
        "records": local,
        "artifacts": artifacts,
        "docs": docs,
        "directories": directories,
        "events": events,
        "warnings": warnings
    });
    Ok(crate::recovery::with_summary(summary, ws.root(), &revision))
}

fn project_files(ws: &Workspace) -> StudioResult<(Vec<String>, BTreeSet<String>)> {
    let mut paths = Vec::new();
    let mut directories = BTreeSet::new();
    let base = ws.data_path("artifacts");
    for path in ws.files(&base)? {
        let path = path.replace(std::path::MAIN_SEPARATOR, "/");
        if path
            .split('/')
            .any(|s| s.starts_with('.') || s == "node_modules")
        {
            continue;
        }
        let ext = Path::new(&path)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "md" | "txt" => paths.push(path),
            "html" | "htm" => {
                if let Some((dir, _)) = path.rsplit_once('/') {
                    directories.insert(dir.to_string());
                }
            }
            _ => (),
        }
    }
    Ok((paths, directories))
}

fn document_entries(ws: &Workspace) -> StudioResult<Vec<(String, u64)>> {
    let mut docs = Vec::new();
    for path in project_files(ws)?.0 {
        let updated = modified(ws, &path).unwrap_or(0);
        docs.push((path, updated));
    }
    docs.sort_by_key(|(_, updated)| std::cmp::Reverse(*updated));
    Ok(docs)
}

fn cover_candidates(artifacts: &[Value]) -> Vec<Value> {
    let mut candidates = Vec::new();
    for artifact in artifacts {
        if artifact["kind"] != "prototype" {
            continue;
        }
        if let Some(screenshots) = artifact["screenshots"].as_array() {
            candidates.extend(screenshots.iter().cloned());
        }
    }
    candidates.truncate(12);
    candidates
}

/// 一次返回全部文档的 Diff 列表，供评审变更篮与概览共用。
pub fn doc_diffs(root: &Path) -> StudioResult<Value> {
    let ws = Workspace::inspect(root)?;
    let mut diffs = Vec::new();
    for (path, _) in document_entries(&ws)? {
        if let Ok(diff) = crate::doc::studio_doc_diff(root, &path) {
            diffs.push(diff);
        }
    }
    Ok(json!({"diffs": diffs}))
}

/// 一次读完所有文档的规则契约与 Mermaid 清单。
pub fn docs_meta(root: &Path) -> StudioResult<Value> {
    let ws = Workspace::inspect(root)?;
    let mut contracts = serde_json::Map::new();
    let mut flows = serde_json::Map::new();
    for (path, _) in document_entries(&ws)? {
        let contract_input: crate::doc::DocReadInput =
            serde_json::from_value(json!({"path": path, "mode": "contract"}))?;
        if let Ok(value) = crate::doc::doc_read(root, &contract_input) {
            contracts.insert(path.clone(), value);
        }
        let flow_input: crate::doc::DocReadInput =
            serde_json::from_value(json!({"path": path, "mode": "flows"}))?;
        if let Ok(value) = crate::doc::doc_read(root, &flow_input) {
            flows.insert(path.clone(), value);
        }
    }
    Ok(json!({"contracts": contracts, "flows": flows}))
}
