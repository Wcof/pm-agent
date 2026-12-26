use super::{
    aliases::{
        execute_workbench_inbox, execute_workbench_plugin_manage, execute_workbench_plugin_use,
        execute_workbench_todo, resolve_deprecated_alias,
    },
    catalog::{is_known_tool, tool_search},
    summary::project_open_summary,
    types::{IdInput, Mutation, Request, RunTrace, ToolCallInput, trace_context},
};
use crate::{
    capabilities,
    contracts::{ChangeSet, StudioError, StudioResult, digest},
    delivery, memory, workflow,
    workspace::Workspace,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;

/// v5.2 DSH-01：sources/ 只开放 capture-snapshot 的受控输出文件类型。
fn snapshot_source_artifact(path: &str, sources_prefix: &str) -> bool {
    let Some(rel) = path.strip_prefix(sources_prefix) else {
        return false;
    };
    let parts: Vec<&str> = rel.split('/').collect();
    let Some(name) = parts.last() else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "tokens.json" | "capture-manifest.json" => true,
        _ if lower.ends_with(".png") => {
            parts.len() >= 2 && parts[parts.len() - 2] == "screenshots" && name.len() > 4
        }
        _ if lower.ends_with(".html") => {
            parts.len() >= 2 && parts[parts.len() - 2] == "pages" && name.len() > 5
        }
        _ => false,
    }
}

/// 边界先解析所有类型和未知字段，再打开工作区产生副作用。
pub fn execute(root: &Path, name: &str, mut arguments: Value) -> StudioResult<Value> {
    if serde_json::to_vec(&arguments)?.len() > 8 * 1024 * 1024 {
        return Err(StudioError::new("SIZE_LIMIT", "请求超过 8 MiB", "拆分输入"));
    }
    let trace = trace_context(&arguments)?;
    if let Some(object) = arguments.as_object_mut() {
        object.remove("_trace");
    }
    if name == "experience_apply" {
        let input: IdInput = serde_json::from_value(arguments).map_err(|error| {
            StudioError::new(
                "INVALID_INPUT",
                error.to_string(),
                "传入 {\"id\": \"<prepared_id>\"}",
            )
        })?;
        return memory::experience::apply(root, &input.id);
    }
    if name == "design_requests" {
        let input: crate::design::DesignRequestsInput =
            serde_json::from_value(arguments).map_err(|error| {
                StudioError::new(
                    "INVALID_INPUT",
                    error.to_string(),
                    "核对 design_requests 参数或改用 workbench_requests(kind:\"canvas\")",
                )
            })?;
        return crate::design::design_requests(root, input);
    }
    let (name, arguments) = resolve_deprecated_alias(name, arguments)?;
    let name = name.as_str();
    let request: Request = serde_json::from_value(json!({"tool":name,"arguments":arguments}))
        .map_err(|error| {
            let valid_tool = is_known_tool(name);
            if valid_tool {
                StudioError::new(
                    "INVALID_INPUT",
                    error.to_string(),
                    &format!(
                        "核对参数类型与枚举值，或调 pm_tool_search(names:[\"{name}\"], include_schema:true) 获取完整 Schema 与 JSON 示例"
                    ),
                )
            } else {
                error.into()
            }
        })?;
    match &request {
        Request::WorkbenchHome(input) => {
            return crate::workbench::home(root, input);
        }
        Request::WorkbenchPluginManage(input) => {
            return execute_workbench_plugin_manage(input);
        }
        Request::WorkbenchPluginUse(input) => {
            return execute_workbench_plugin_use(input);
        }
        Request::WorkbenchRequests(input) => {
            return crate::workbench::requests::handle(root, input);
        }
        Request::DocRead(input) => return crate::doc::doc_read(root, input),
        Request::DocEdit(input) => return crate::doc::doc_edit(root, input),
        Request::WorkbenchTodo(input) => {
            return execute_workbench_todo(input);
        }
        Request::WorkbenchInbox(input) => {
            return execute_workbench_inbox(input);
        }
        Request::WorkbenchProtocol(_) => return Ok(crate::workbench::protocol()),
        Request::ProjectAdoptScan(input) => return crate::adoption::handle(root, input),
        _ => {}
    }
    if let Request::RuntimeDiagnostics(input) = request {
        return crate::observability::diagnostics_for(root, input);
    }
    if let Request::PmToolSearch(input) = &request {
        return tool_search(input);
    }
    if let Request::PmToolCall(input) = &request {
        return dispatch_tool_call(root, input, trace.as_ref());
    }
    if let Some(trace) = trace.as_ref() {
        let target = arguments
            .pointer("/input/id")
            .or_else(|| arguments.get("id"))
            .and_then(Value::as_str);
        if name.starts_with("task_") && name != "task_list" && target != Some(&trace.task_id) {
            return Err(StudioError::new(
                "INVALID_TRACE",
                "任务关联与调用目标不一致",
                "使用当前调用的 task_id",
            ));
        }
        if name != "task_start" {
            let workspace = Workspace::open_readonly(root)?;
            let task = workflow::read_task(&workspace, &trace.task_id)?;
            if name.starts_with("artifact_")
                && !task
                    .contract
                    .artifacts
                    .iter()
                    .any(|id| Some(id.as_str()) == target)
            {
                return Err(StudioError::new(
                    "INVALID_TRACE",
                    "产物不属于关联任务",
                    "核对 task_id 与任务交付集合",
                ));
            }
        }
    }
    if let Request::TaskStart(input) = &request
        && input.input.contract.autopilot
    {
        let Some(trace) = trace.as_ref() else {
            return Err(StudioError::new(
                "AUTOPILOT_IDENTITY_REQUIRED",
                input.input.id.clone(),
                "自主交付 task_start 必须显式带 _trace.task_id 与 _trace.run_id",
            ));
        };
        let Some(run_id) = input.input.contract.run_id.as_deref() else {
            return Err(StudioError::new(
                "AUTOPILOT_IDENTITY_REQUIRED",
                input.input.id.clone(),
                "自主交付合同必须写明 run_id，不能靠自由文本或 full_delivery 推断归属",
            ));
        };
        if trace.task_id != input.input.id || trace.run_id != run_id {
            return Err(StudioError::new(
                "INVALID_TRACE",
                input.input.id.clone(),
                "task_id 与 run_id 必须同时等于 _trace 的显式身份",
            ));
        }
        if let Ok(workspace) = Workspace::open_readonly(root) {
            for path in workspace.files(".pm-studio/runs").unwrap_or_default() {
                if let Ok(text) = workspace.read(&path)
                    && let Ok(task) = serde_json::from_str::<workflow::Task>(&text)
                    && task.id != input.input.id
                    && task.contract.run_id.as_deref() == Some(run_id)
                {
                    return Err(StudioError::new(
                        "AUTOPILOT_RUN_CONFLICT",
                        run_id,
                        "同一 run_id 已关联另一个任务；本轮不能重复开张或改变归属",
                    ));
                }
            }
        }
    }
    match request {
        Request::DesignSnapshot(input) => return crate::design::snapshot(root, input),
        Request::DesignRead(input) => {
            return crate::design::interact(root, serde_json::to_value(input)?, false);
        }
        Request::DesignEdit(input) => {
            return crate::design::interact(root, serde_json::to_value(input)?, true);
        }
        Request::DesignGeneration(input) => return crate::design::generation(root, input),
        Request::DesignMeasure(input) => return crate::design::measure(root, input),
        Request::MethodSearch(input) => return capabilities::search(&input.query, input.limit),
        Request::MethodRead(input) => {
            return capabilities::read_sliced(
                &input.id,
                input.version.as_deref(),
                input.reference.as_deref(),
                input.mode.as_deref(),
                input.heading.as_deref(),
                input.line_range.as_deref(),
                input.max_chars,
            );
        }
        Request::CapabilityMatch(input) => {
            return capabilities::match_tools(input.needs, input.available, input.setup_plans);
        }
        Request::ProjectOpen(input) => {
            return match input.initialize {
                Some(config) => Ok(serde_json::to_value(Workspace::initialize(root, config)?)?),
                None => {
                    let workspace = Workspace::open_readonly(root)?;
                    let mut snapshot = serde_json::to_value(workspace.snapshot()?)?;
                    snapshot["summary"] = project_open_summary(&workspace)?;
                    Ok(snapshot)
                }
            };
        }
        _ => {}
    }
    // 纯读接口共享读锁：并发检索和浏览互不阻塞；写接口仍走独占写锁。
    let readonly = matches!(
        &request,
        Request::AlignmentCheck(_)
            | Request::ContextSearch(_)
            | Request::ContextRead(_)
            | Request::TaskList(_)
            | Request::TaskResume(_)
            | Request::ArtifactStatus(_)
            | Request::ChangeImpact(_)
    );
    let mut workspace = if readonly {
        Workspace::open_readonly(root)?
    } else {
        Workspace::open(root)?
    };
    match request {
        Request::AlignmentCheck(input) => delivery::alignment::check(&workspace, input),
        Request::ExperiencePrepare(input) => {
            mutate(&mut workspace, name, input, memory::experience::prepare)
        }
        Request::V1Import(input) => match input.action.as_str() {
            "discover" => crate::workspace::migration::discovery::discover(
                &workspace,
                crate::workspace::migration::discovery::DiscoverInput {
                    rules_file: input.rules_file,
                    artifact_root: input.artifact_root,
                },
            ),
            "prepare" => {
                let operation_id = input.operation_id.ok_or_else(|| {
                    StudioError::new(
                        "INVALID_INPUT",
                        "prepare 需要 operation_id",
                        "补充 operation_id",
                    )
                })?;
                let expected_revision = input.expected_revision.ok_or_else(|| {
                    StudioError::new(
                        "INVALID_INPUT",
                        "prepare 需要 expected_revision",
                        "补充 expected_revision",
                    )
                })?;
                let paths = input.paths.ok_or_else(|| {
                    StudioError::new(
                        "INVALID_INPUT",
                        "prepare 需要 paths",
                        "补充待导入文件路径数组",
                    )
                })?;
                let captured_at = input.captured_at.ok_or_else(|| {
                    StudioError::new("INVALID_INPUT", "prepare 需要 captured_at", "补充导入日期")
                })?;
                crate::workspace::migration::prepare(
                    &workspace,
                    crate::workspace::migration::ImportInput {
                        operation_id,
                        expected_revision,
                        paths,
                        captured_at,
                    },
                )
            }
            other => Err(StudioError::new(
                "INVALID_INPUT",
                format!("未知 v1_import action：{other}"),
                "action 使用 discover 或 prepare",
            )),
        },
        Request::ProjectPromote(input) => mutate(
            &mut workspace,
            name,
            input,
            crate::workspace::migration::promote,
        ),
        Request::ContextSearch(input) => Ok(serde_json::to_value(memory::retrieve(
            &workspace,
            &input.query,
            input.limit,
            input.budget,
        )?)?),
        Request::ContextRead(input) => {
            let hit = memory::records(&workspace)?
                .remove(&input.id)
                .ok_or_else(|| {
                    StudioError::new(
                        "RECORD_NOT_FOUND",
                        input.id,
                        "先用 context_search 查询可用记录",
                    )
                })?;
            Ok(serde_json::to_value(hit)?)
        }
        Request::TaskResume(input) => workflow::resume(&workspace, &input.id),
        Request::TaskList(_) => {
            let mut tasks = Vec::new();
            for path in workspace.files(".pm-studio/runs")? {
                if path.ends_with(".json")
                    && let Ok(text) = workspace.read(&path)
                    && let Ok(task) = serde_json::from_str::<workflow::Task>(&text)
                {
                    tasks.push(json!({"id":task.id,"goal":task.contract.goal,"status":task.status,"stage":task.stage,"revision":task.revision}));
                }
            }
            Ok(json!({"tasks":tasks}))
        }
        Request::TaskStart(input) => mutate(
            &mut workspace,
            name,
            input,
            |workspace, input, operation| {
                workflow::start(workspace, &input.id, input.contract, operation)
            },
        ),
        Request::TaskCheckpoint(input) => mutate(
            &mut workspace,
            name,
            input,
            |workspace, input, operation| {
                workflow::checkpoint(
                    workspace,
                    &input.id,
                    input.task_revision,
                    input.stage,
                    input.result,
                    operation,
                )
            },
        ),
        Request::TaskRevise(input) => mutate(
            &mut workspace,
            name,
            input,
            |workspace, input, operation| {
                workflow::revise(
                    workspace,
                    &input.id,
                    input.task_revision,
                    input.contract,
                    input.basis.as_deref(),
                    operation,
                )
            },
        ),
        Request::TaskStatus(input) => mutate(
            &mut workspace,
            name,
            input,
            |workspace, input, operation| {
                workflow::set_status(
                    workspace,
                    &input.id,
                    input.task_revision,
                    input.status,
                    input.reason,
                    operation,
                )
            },
        ),
        Request::TaskFinish(input) => mutate(
            &mut workspace,
            name,
            input,
            |workspace, input, operation| {
                workflow::finish(workspace, &input.id, input.task_revision, operation)
            },
        ),
        Request::ChangesPrepare(input) => {
            if let Some(apply_id) = input.apply_id {
                return mutate(
                    &mut workspace,
                    "changes_apply",
                    Mutation {
                        operation_id: input.operation_id,
                        expected_revision: input.expected_revision,
                        input: IdInput { id: apply_id },
                    },
                    |workspace, input, operation| {
                        crate::contracts::validate_id(&input.id)?;
                        let mut change: ChangeSet = serde_json::from_str(
                            &workspace.read(&format!(".pm-studio/prepared/{}.json", input.id))?,
                        )?;
                        change.operation_id = operation.into();
                        Ok(serde_json::to_value(workspace.commit(change)?)?)
                    },
                );
            }
            let structure_warnings = memory::record_structure_warnings(&input.records);
            let auto_apply = input.auto_apply.unwrap_or(false);
            let mut changes = memory::prepare_records(&workspace, input.records)?;
            for artifact in input.artifacts {
                // v5.2 R2：capture-snapshot 的 sources 快照与画布产物共用 M1 事务入口。
                let artifacts_prefix = workspace.data_path("artifacts/");
                let sources_prefix = workspace.data_path("sources/");
                // v5.2 DSH-05b：交付摘要固定在 <data>/artifacts/deliveries/<run_id>.md。
                let deliveries_prefix = workspace.data_path("artifacts/deliveries/");
                let in_deliveries =
                    artifact.path.starts_with(&deliveries_prefix) && artifact.path.ends_with(".md");
                if in_deliveries {
                    let stem = artifact
                        .path
                        .rsplit('/')
                        .next()
                        .unwrap_or_default()
                        .trim_end_matches(".md");
                    let issues = crate::doc::run_report::validate_run_report_for(
                        &artifact.content,
                        stem,
                        None,
                    );
                    if !issues.is_empty() {
                        return Err(StudioError::new(
                            "AUTOPILOT_REPORT_INVALID",
                            format!("{}：{}", artifact.path, issues.join("；")),
                            "交付报告须使用显式 template: run-report、六节标准结构，且 run_id 与文件名一致",
                        ));
                    }
                }
                // v5.2 DSH-06：评审原件在 artifacts/reviews/<run_id>-r<n>.md，历史原件不可覆盖。
                let in_reviews = artifact
                    .path
                    .starts_with(&workspace.data_path("artifacts/reviews/"))
                    && artifact.path.ends_with(".md");
                if in_reviews {
                    crate::workflow_review::guard_artifact_change(&workspace, &artifact)?;
                }
                if !artifact.path.starts_with(&artifacts_prefix)
                    && !snapshot_source_artifact(&artifact.path, &sources_prefix)
                {
                    return Err(StudioError::new(
                        "PATH_REJECTED",
                        artifact.path,
                        "公开文件变更仅接受 artifacts/ 目录产物（含 artifacts/deliveries/ 下合法 run-report）或 sources/ 下快照文件（screenshots/*.png、pages/*.html、tokens.json、capture-manifest.json）",
                    ));
                }
                changes.push(artifact);
            }
            let change = ChangeSet {
                operation_id: input.operation_id,
                expected_revision: input.expected_revision,
                reason: input.reason,
                changes,
            };
            if auto_apply {
                let receipt = workspace.commit(change)?;
                let revision = receipt.revision.clone();
                return Ok(json!({
                    "applied": true,
                    "receipt": serde_json::to_value(&receipt)?,
                    "revision": revision,
                    "structure_warnings": structure_warnings,
                }));
            }
            let mut prepared = workspace.prepare(&change)?;
            if let Some(object) = prepared.as_object_mut() {
                object.insert(
                    "structure_warnings".into(),
                    serde_json::to_value(structure_warnings)?,
                );
            }
            Ok(prepared)
        }
        Request::ArtifactRegister(input) => mutate(&mut workspace, name, input, delivery::register),
        Request::ArtifactCheck(input) => mutate(
            &mut workspace,
            name,
            input,
            |workspace, input, operation| {
                delivery::check(workspace, &input.id, input.reports, operation)
            },
        ),
        Request::ArtifactStatus(input) => {
            delivery::status_with_options(&workspace, &input.id, input.verbose)
        }
        Request::ChangeImpact(input) => crate::change_impact::analyze(&workspace, &input),
        Request::KnowledgeHealth(_) => memory::health(&workspace),
        _ => Err(StudioError::new(
            "UNKNOWN_TOOL",
            name,
            "使用 tools 查看支持接口",
        )),
    }
}

fn mutate<T: Serialize>(
    workspace: &mut Workspace,
    tool: &str,
    request: Mutation<T>,
    operation: impl FnOnce(&Workspace, T, &str) -> StudioResult<Value>,
) -> StudioResult<Value> {
    let fingerprint = digest(&serde_json::to_vec(
        &json!({"tool":tool,"request":request}),
    )?);
    if let Some(receipt) = workspace.begin_operation(
        &request.operation_id,
        fingerprint,
        &request.expected_revision,
    )? {
        return Ok(serde_json::to_value(receipt)?);
    }
    operation(workspace, request.input, &request.operation_id)?;
    Ok(serde_json::to_value(
        workspace.receipt(&request.operation_id)?,
    )?)
}

/// pm_tool_call 直接走 api::execute 时的分发；真实观测由 observability::execute 边界统一记账。
fn dispatch_tool_call(
    root: &Path,
    input: &ToolCallInput,
    trace: Option<&RunTrace>,
) -> StudioResult<Value> {
    if input.name == "pm_tool_call" {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "pm_tool_call 不能递归调用自身",
            "直接传入目标工具名",
        ));
    }
    if !is_known_tool(input.name.as_str()) {
        return Err(StudioError::new(
            "INVALID_INPUT",
            format!("未知工具：{}", input.name),
            "先用 pm_tool_search 查找可用工具名",
        ));
    }
    let mut arguments = input.arguments.clone().unwrap_or_else(|| json!({}));
    if !arguments.is_object() {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "arguments 必须是 JSON 对象",
            "传入目标工具的参数对象",
        ));
    }
    if let Some(trace) = trace
        && arguments.get("_trace").is_none()
        && let Some(object) = arguments.as_object_mut()
    {
        object.insert("_trace".into(), serde_json::to_value(trace)?);
    }
    execute(root, &input.name, arguments)
}
