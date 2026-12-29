mod studio_worker;

use pm_studio::{
    api,
    contracts::{StudioError, StudioResult},
    observability::{self, DiagnosticsInput, Invocation},
};
use std::{io::Read, path::PathBuf};

#[tokio::main]
async fn main() {
    pm_studio::workspace::observe_commits(pm_studio::recovery::after_commit);
    let result = run().await;
    pm_studio::workbench::mcp_client::shutdown_all();
    if let Err(error) = result {
        eprintln!(
            "{}",
            serde_json::to_string(&error).unwrap_or_else(|_| error.to_string())
        );
        std::process::exit(1);
    }
}

async fn run() -> StudioResult<()> {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    let pretty = args.iter().any(|arg| arg == "--pretty");
    args.retain(|arg| arg != "--pretty");
    if args.is_empty() || args == ["--help"] {
        println!(
            "PM Studio\n\npm-studio [--root PATH] [--pretty] studio [PROJECT ...] [--no-open]\npm-studio [--root PATH] [--pretty] tools [--profile core|full]\npm-studio [--root PATH] [--pretty] call TOOL --input JSON|@FILE|-\npm-studio [--root PATH] [--pretty] workbench-data --input JSON|@FILE|-\npm-studio [--root PATH] [--pretty] workbench-action TOOL --input JSON|@FILE|-\npm-studio [--root PATH] canvas DIR [--no-open | --feedback]\npm-studio [--root PATH] serve [--human-review]\npm-studio [--root PATH] [--pretty] diagnostics [--task ID [--run ID]]\npm-studio [--root PATH] observe-hook --input -\npm-studio [--root PATH] studio-set-gate-mode --input JSON|@FILE|-\npm-studio [--root PATH] memory-local --input -\npm-studio [--root PATH] protect --input -\npm-studio [--root PATH] review-revision TASK RUN\npm-studio --version\n\n未指定 --root 时使用当前目录。默认输出紧凑 JSON（加 --pretty 格式化输出）。输入 - 从 stdin 读取。工具 schema 可通过 tools 查看。"
        );
        return Ok(());
    }
    if args == ["--version"] {
        println!("pm-studio {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let explicit_root = args.first().is_some_and(|arg| arg == "--root");
    let root = if explicit_root {
        if args.len() < 3 {
            return Err(usage());
        }
        let root = PathBuf::from(args.remove(1));
        args.remove(0);
        root
    } else {
        std::env::current_dir()?
    };
    match args.as_slice() {
        [command, task, run] if command == "review-revision" => {
            let revision = pm_studio::workflow_review::launch_revision(&root, task, run)?;
            println!(
                "{}",
                serde_json::json!({"revision":revision,"algorithm":"project-review-v2"})
            );
        }
        [command, flag, input] if command == "protect" && flag == "--input" && input == "-" => {
            let request = serde_json::from_str(&read_argument(input)?).map_err(|_| {
                StudioError::new(
                    "INVALID_INPUT",
                    "本机项目保护操作参数无效",
                    "核对操作名和字段，使用标准输入提交",
                )
            })?;
            println!(
                "{}",
                format_json(&pm_studio::recovery::run(&root, request)?, pretty)?
            );
        }
        [command, flag, input]
            if command == "memory-local" && flag == "--input" && input == "-" =>
        {
            let command = serde_json::from_str(&read_argument(input)?).map_err(|_| {
                StudioError::new(
                    "INVALID_INPUT",
                    "本机记忆操作参数无效",
                    "使用 authorize、revoke、preview 或 migrate",
                )
            })?;
            println!(
                "{}",
                format_json(&pm_studio::memory::local::run(&root, command)?, pretty)?
            );
        }
        [command, flags @ ..] if command == "studio" => {
            if flags.iter().any(|f| f.starts_with('-') && f != "--no-open") {
                return Err(usage());
            }
            return pm_studio::studio::launch(&root, flags, explicit_root);
        }
        [command] if command == "canvas-committed" => {
            pm_studio::recovery::after_commit(&root);
        }
        [command] if command == "studio-worker" => {
            return studio_worker::run();
        }
        [command] if command == "studio-assets" => {
            print!("{}", include_str!(concat!(env!("OUT_DIR"), "/studio.json")));
        }
        [command] if command == "studio-data" => {
            println!("{}", pm_studio::studio::project(&root)?);
        }
        [command] if command == "studio-project-summary" => {
            println!(
                "{}",
                format_json(&pm_studio::studio::project_summary(&root)?, pretty)?
            );
        }
        [command] if command == "studio-doc-diffs" => {
            println!(
                "{}",
                format_json(&pm_studio::studio::doc_diffs(&root)?, pretty)?
            );
        }
        [command] if command == "studio-docs-meta" => {
            println!(
                "{}",
                format_json(&pm_studio::studio::docs_meta(&root)?, pretty)?
            );
        }
        [command, flag, input] if command == "studio-review-cart" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            println!(
                "{}",
                format_json(
                    &pm_studio::workbench::review_cart::handle(&root, &arguments)?,
                    pretty
                )?
            );
        }
        [command, flag, input] if command == "workbench-data" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            println!(
                "{}",
                format_json(&api::execute(&root, "workbench_home", arguments)?, pretty)?
            );
        }
        [command, tool, flag, input] if command == "workbench-action" && flag == "--input" => {
            if !tool.starts_with("workbench_") {
                return Err(usage());
            }
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            println!(
                "{}",
                format_json(
                    &observability::execute(
                        &root,
                        tool,
                        arguments,
                        Invocation {
                            transport: "cli",
                            client: None,
                            request_id: None,
                        }
                    )?,
                    pretty
                )?
            );
        }
        [command, flag, input] if command == "studio-doc-read" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let input: pm_studio::doc::DocReadInput = serde_json::from_value(arguments)?;
            println!(
                "{}",
                format_json(&pm_studio::doc::doc_read(&root, &input)?, pretty)?
            );
        }
        [command, flag, input] if command == "studio-doc-scaffold" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let template = arguments["template"].as_str().ok_or_else(usage)?;
            println!(
                "{}",
                format_json(
                    &pm_studio::doc::doc_create_scaffold(&root, template)?,
                    pretty
                )?
            );
        }
        [command, flag, input] if command == "studio-set-gate-mode" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let input: pm_studio::workspace::GateModeInput = serde_json::from_value(arguments)?;
            let mut workspace = pm_studio::workspace::Workspace::open(&root)?;
            println!(
                "{}",
                format_json(&workspace.set_gate_mode(input.gate_mode)?, pretty)?
            );
        }
        [command, flag, input] if command == "doc-edit-ui" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let input: pm_studio::doc::DocEditInput = serde_json::from_value(arguments)?;
            println!(
                "{}",
                format_json(&pm_studio::doc::doc_edit_ui(&root, &input)?, pretty)?
            );
        }
        [command, flag, input] if command == "studio-doc-diff" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let path = arguments["path"].as_str().ok_or_else(usage)?;
            println!(
                "{}",
                format_json(&pm_studio::doc::studio_doc_diff(&root, path)?, pretty)?
            );
        }
        [command, flag, input] if command == "studio-doc-bundle" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let path = arguments["path"].as_str().ok_or_else(usage)?;
            println!(
                "{}",
                format_json(&pm_studio::doc::studio_doc_bundle(&root, path)?, pretty)?
            );
        }
        [command, flag, input] if command == "studio-doc-baseline-reset" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let path = arguments["path"].as_str().ok_or_else(usage)?;
            println!(
                "{}",
                format_json(
                    &pm_studio::doc::studio_doc_baseline_reset(&root, path)?,
                    pretty
                )?
            );
        }
        [command, flag, input] if command == "studio-record-decide" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let id = arguments["id"].as_str().ok_or_else(usage)?;
            let decision = arguments["decision"].as_str().ok_or_else(usage)?;
            let answer = arguments["answer"].as_str();
            let rationale = arguments["rationale"].as_str();
            println!(
                "{}",
                format_json(
                    &pm_studio::memory::record_decide_with_answer(
                        &root, id, decision, answer, rationale
                    )?,
                    pretty
                )?
            );
        }
        [command, flag, input] if command == "studio-source-asset-upload" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            println!(
                "{}",
                format_json(
                    &pm_studio::memory::studio_source_asset_upload(&root, &arguments)?,
                    pretty
                )?
            );
        }
        [command, flag, input] if command == "studio-source-asset-remove" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            println!(
                "{}",
                format_json(
                    &pm_studio::memory::studio_source_asset_remove(&root, &arguments)?,
                    pretty
                )?
            );
        }
        [command, flag, input] if command == "studio-artifact-signoff" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let input: pm_studio::delivery::signoff::SignoffInput =
                serde_json::from_value(arguments)?;
            println!(
                "{}",
                format_json(&pm_studio::delivery::signoff::apply(&root, &input)?, pretty)?
            );
        }
        [command, flag, input] if command == "studio-retro-record" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let title = arguments["title"].as_str().ok_or_else(usage)?;
            let body = arguments["body"].as_str().ok_or_else(usage)?;
            let target = arguments["target"].as_str();
            println!(
                "{}",
                format_json(
                    &pm_studio::memory::retro_record_linked(&root, title, body, target)?,
                    pretty
                )?
            );
        }
        [command, flag, input] if command == "studio-retro-state" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let id = arguments["id"].as_str().ok_or_else(usage)?;
            let action = arguments["action"].as_str().ok_or_else(usage)?;
            let reason = arguments["reason"].as_str().ok_or_else(usage)?;
            println!(
                "{}",
                format_json(
                    &pm_studio::memory::retro_transition(&root, id, action, reason)?,
                    pretty
                )?
            );
        }
        [command, flag, input] if command == "studio-retro-supersede" && flag == "--input" => {
            let arguments: serde_json::Value = serde_json::from_str(&read_argument(input)?)?;
            let old_id = arguments["old_id"].as_str().ok_or_else(usage)?;
            let title = arguments["title"].as_str().ok_or_else(usage)?;
            let body = arguments["body"].as_str().ok_or_else(usage)?;
            println!(
                "{}",
                format_json(
                    &pm_studio::memory::retro_supersede(
                        &root,
                        old_id,
                        title,
                        body,
                        arguments["target"].as_str(),
                    )?,
                    pretty
                )?
            );
        }
        [command, directory, flags @ ..] if command == "canvas" => {
            if flags.len() > 1
                || flags
                    .iter()
                    .any(|flag| !matches!(flag.as_str(), "--no-open" | "--feedback"))
            {
                return Err(usage());
            }
            return pm_studio::design::launch(&root, directory, flags);
        }
        [command, task_flag, task] if command == "diagnostics" && task_flag == "--task" => {
            println!(
                "{}",
                format_json(
                    &observability::diagnostics_for(
                        &root,
                        DiagnosticsInput {
                            task_id: Some(task.clone()),
                            run_id: None
                        }
                    )?,
                    pretty
                )?
            );
        }
        [command, task_flag, task, run_flag, run]
            if command == "diagnostics" && task_flag == "--task" && run_flag == "--run" =>
        {
            println!(
                "{}",
                format_json(
                    &observability::diagnostics_for(
                        &root,
                        DiagnosticsInput {
                            task_id: Some(task.clone()),
                            run_id: Some(run.clone())
                        }
                    )?,
                    pretty
                )?
            );
        }
        [command] if command == "diagnostics" => {
            println!(
                "{}",
                format_json(&observability::diagnostics(&root)?, pretty)?
            );
        }
        [command, flag, input]
            if command == "observe-hook" && flag == "--input" && input == "-" =>
        {
            let input = serde_json::from_str(&read_input(std::io::stdin())?)?;
            println!("{}", observability::observe_hook(&root, input)?);
        }
        [command] if command == "tools" => {
            println!("{}", format_json(&api::tools()?, pretty)?)
        }
        [command, flag, profile] if command == "tools" && flag == "--profile" => {
            let profile = api::McpProfile::parse(profile).ok_or_else(usage)?;
            println!("{}", format_json(&api::mcp_tools(profile)?, pretty)?)
        }
        [command, rest @ ..]
            if command == "serve" && (rest.is_empty() || rest == ["--human-review"]) =>
        {
            pm_studio::mcp::serve_configured(root, !rest.is_empty())
                .await
                .map_err(|error| {
                    StudioError::new(
                        "MCP_ERROR",
                        error.to_string(),
                        "检查 MCP 客户端握手与 stdio 配置",
                    )
                })?
        }
        [command, tool, flag, input] if command == "call" && flag == "--input" => {
            let content = read_argument(input)?;
            let arguments = serde_json::from_str(&content)?;
            println!(
                "{}",
                format_json(
                    &observability::execute(
                        &root,
                        tool,
                        arguments,
                        Invocation {
                            transport: "cli",
                            client: None,
                            request_id: None
                        }
                    )?,
                    pretty
                )?
            );
        }
        _ => return Err(usage()),
    }
    Ok(())
}

fn format_json<T: serde::Serialize + ?Sized>(value: &T, pretty: bool) -> StudioResult<String> {
    if pretty {
        Ok(serde_json::to_string_pretty(value)?)
    } else {
        Ok(serde_json::to_string(value)?)
    }
}

fn read_input(reader: impl Read) -> StudioResult<String> {
    let mut content = String::new();
    reader
        .take(8 * 1024 * 1024 + 1)
        .read_to_string(&mut content)?;
    if content.len() > 8 * 1024 * 1024 {
        return Err(StudioError::new("SIZE_LIMIT", "输入超过 8 MiB", "拆分请求"));
    }
    Ok(content)
}

fn read_argument(input: &str) -> StudioResult<String> {
    if let Some(path) = input.strip_prefix('@') {
        read_input(std::fs::File::open(path)?)
    } else if input == "-" {
        read_input(std::io::stdin())
    } else {
        Ok(input.to_owned())
    }
}

fn usage() -> StudioError {
    StudioError::new(
        "CLI_USAGE",
        "命令参数无效",
        "运行 pm-studio --help 查看用法",
    )
}
