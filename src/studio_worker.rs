//! 常驻 Studio 工作进程（stdio 行分隔 JSON-RPC 2.0）。
//! 复用单进程与 OnceLock 缓存，承接工作台全部 studio-* / doc-edit-ui / workbench-* 请求。

use pm_studio::{
    api,
    contracts::{StudioError, StudioResult},
    observability::{self, Invocation},
};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
};

const WORKER_THREADS: usize = 4;

fn dispatch(method: &str, params: &Value) -> StudioResult<Value> {
    let root = params["root"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let input = params
        .get("input")
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    let missing = || StudioError::new("INVALID_INPUT", "缺少必填字段", "核对请求参数");
    match method {
        "studio-data" => pm_studio::studio::project(&root),
        "studio-project-summary" => pm_studio::studio::project_summary(&root),
        "studio-doc-diffs" => pm_studio::studio::doc_diffs(&root),
        "studio-docs-meta" => pm_studio::studio::docs_meta(&root),
        "studio-review-cart" => pm_studio::workbench::review_cart::handle(&root, &input),
        "workbench-data" => api::execute(&root, "workbench_home", input),
        "workbench-action" => {
            let tool = params["tool"].as_str().ok_or_else(missing)?;
            if !tool.starts_with("workbench_") {
                return Err(StudioError::new(
                    "INVALID_INPUT",
                    format!("非法工作台工具：{tool}"),
                    "仅允许 workbench_* 工具",
                ));
            }
            observability::execute(
                &root,
                tool,
                input,
                Invocation {
                    transport: "cli",
                    client: Some("studio-worker".to_owned()),
                    request_id: None,
                },
            )
        }
        "studio-doc-read" => {
            let req: pm_studio::doc::DocReadInput = serde_json::from_value(input)?;
            pm_studio::doc::doc_read(&root, &req)
        }
        "studio-doc-scaffold" => {
            let template = input["template"].as_str().ok_or_else(missing)?;
            pm_studio::doc::doc_create_scaffold(&root, template)
        }
        "studio-set-gate-mode" => {
            let req: pm_studio::workspace::GateModeInput = serde_json::from_value(input)?;
            let mut workspace = pm_studio::workspace::Workspace::open(&root)?;
            Ok(serde_json::to_value(
                workspace.set_gate_mode(req.gate_mode)?,
            )?)
        }
        "doc-edit-ui" => {
            let req: pm_studio::doc::DocEditInput = serde_json::from_value(input)?;
            pm_studio::doc::doc_edit_ui(&root, &req)
        }
        "studio-doc-diff" => {
            let path = input["path"].as_str().ok_or_else(missing)?;
            pm_studio::doc::studio_doc_diff(&root, path)
        }
        "studio-doc-bundle" => {
            let path = input["path"].as_str().ok_or_else(missing)?;
            pm_studio::doc::studio_doc_bundle(&root, path)
        }
        "studio-doc-baseline-reset" => {
            let path = input["path"].as_str().ok_or_else(missing)?;
            pm_studio::doc::studio_doc_baseline_reset(&root, path)
        }
        "studio-record-decide" => {
            let id = input["id"].as_str().ok_or_else(missing)?;
            let decision = input["decision"].as_str().ok_or_else(missing)?;
            let answer = input["answer"].as_str();
            let rationale = input["rationale"].as_str();
            pm_studio::memory::record_decide_with_answer(&root, id, decision, answer, rationale)
        }
        "studio-source-asset-upload" => {
            pm_studio::memory::studio_source_asset_upload(&root, &input)
        }
        "studio-source-asset-remove" => {
            pm_studio::memory::studio_source_asset_remove(&root, &input)
        }
        "studio-artifact-signoff" => {
            let req: pm_studio::delivery::signoff::SignoffInput = serde_json::from_value(input)?;
            pm_studio::delivery::signoff::apply(&root, &req)
        }
        "studio-retro-record" => {
            let title = input["title"].as_str().ok_or_else(missing)?;
            let body = input["body"].as_str().ok_or_else(missing)?;
            pm_studio::memory::retro_record_linked(&root, title, body, input["target"].as_str())
        }
        "studio-retro-state" => {
            let id = input["id"].as_str().ok_or_else(missing)?;
            let action = input["action"].as_str().ok_or_else(missing)?;
            let reason = input["reason"].as_str().ok_or_else(missing)?;
            pm_studio::memory::retro_transition(&root, id, action, reason)
        }
        "studio-retro-supersede" => {
            let old_id = input["old_id"].as_str().ok_or_else(missing)?;
            let title = input["title"].as_str().ok_or_else(missing)?;
            let body = input["body"].as_str().ok_or_else(missing)?;
            pm_studio::memory::retro_supersede(&root, old_id, title, body, input["target"].as_str())
        }
        "ping" => Ok(json!({"ok": true})),
        other => Err(StudioError::new(
            "UNKNOWN_METHOD",
            format!("未知 studio-worker 方法：{other}"),
            "核对调用方法名",
        )),
    }
}

fn write_reply(stdout: &Arc<Mutex<io::Stdout>>, reply: &Value) {
    if let Ok(mut out) = stdout.lock()
        && let Ok(line) = serde_json::to_string(reply)
    {
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}

pub fn run() -> StudioResult<()> {
    let stdout = Arc::new(Mutex::new(io::stdout()));
    let (tx, rx) = mpsc::channel::<String>();
    let rx = Arc::new(Mutex::new(rx));
    let mut workers = Vec::with_capacity(WORKER_THREADS);
    for _ in 0..WORKER_THREADS {
        let rx = Arc::clone(&rx);
        let stdout = Arc::clone(&stdout);
        workers.push(thread::spawn(move || {
            loop {
                let line = match rx.lock() {
                    Ok(guard) => match guard.recv() {
                        Ok(line) => line,
                        Err(_) => break,
                    },
                    Err(_) => break,
                };
                let parsed: Value = match serde_json::from_str(&line) {
                    Ok(v) => v,
                    Err(e) => {
                        write_reply(
                            &stdout,
                            &json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":e.to_string()}}),
                        );
                        continue;
                    }
                };
                let id = parsed.get("id").cloned().unwrap_or(Value::Null);
                let method = parsed["method"].as_str().unwrap_or("");
                let params = parsed.get("params").unwrap_or(&Value::Null);
                let reply = match dispatch(method, params) {
                    Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
                    Err(err) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32000,
                            "message": err.message,
                            "data": {"code": err.code, "message": err.message, "next_action": err.next_action},
                        }
                    }),
                };
                write_reply(&stdout, &reply);
            }
        }));
    }
    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if tx.send(line).is_err() {
            break;
        }
    }
    drop(tx);
    for handle in workers {
        let _ = handle.join();
    }
    Ok(())
}
