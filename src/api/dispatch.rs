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

mod artifacts;
mod context;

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
    let (name, mut arguments) = resolve_deprecated_alias(name, arguments)?;
    if let Some(trace) = &trace {
        super::types::bind_edit_run(&name, &mut arguments, trace)?;
    }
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
        Request::HumanReview(_) => return Err(super::review::unavailable()),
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
            if task
                .contract
                .run_id
                .as_ref()
                .is_some_and(|run| run != &trace.run_id)
            {
                return Err(StudioError::new(
                    "INVALID_TRACE",
                    &trace.run_id,
                    "使用任务原始运行身份",
                ));
            }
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
    }
    match request {
        Request::ChangesPrepare(input) if input.adoption.is_some() => {
            return context::adopt(root, input);
        }
        Request::DocEdit(input) => return crate::doc::doc_edit(root, &input),
        Request::DesignSnapshot(input) => return crate::design::snapshot(root, input),
        Request::DesignRead(input) => {
            return crate::design::interact(root, serde_json::to_value(input)?, false);
        }
        Request::DesignEdit(input) => {
            let result = crate::design::interact(root, serde_json::to_value(input)?, true)?;
            if result["affected"]["files"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
            {
                crate::recovery::after_commit(root);
            }
            return Ok(result);
        }
        Request::DesignGeneration(input) => {
            let finished = matches!(input.phase, crate::design::GenerationPhase::End);
            let result = crate::design::generation(root, input)?;
            if finished {
                crate::recovery::after_commit(root);
            }
            return Ok(result);
        }
        Request::DesignMeasure(input) => return crate::design::measure(root, input),
        Request::MethodSearch(input) => {
            return capabilities::search_with_steps(&input.query, input.limit, input.include_steps);
        }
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
        Request::ProjectOpen(input) => return project_open_summary(root, input),
        _ => {}
    }
    // 纯读接口共享读锁：并发检索和浏览互不阻塞；写接口仍走独占写锁。
    let readonly = matches!(
        &request,
        Request::AlignmentCheck(_)
            | Request::ContextSearch(_)
            | Request::ContextRead(_)
            | Request::KnowledgeHealth(_)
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
        Request::ContextSearch(input) => context::search(workspace, input),
        Request::ContextRead(input) => context::read(workspace, input),
        Request::TaskResume(input) => workflow::resume_with_options(&workspace, &input),
        Request::TaskList(input) => workflow::list(&workspace, &input),
        Request::TaskStart(input) => {
            let id = input.input.id.clone();
            let mut reply = mutate(&mut workspace, name, input, |ws, args, op| {
                workflow::start(ws, &args.id, args.contract, op)
            })?;
            let current = workflow::resume(&workspace, &id)?;
            for key in [
                "task",
                "context",
                "original_issues",
                "request_trace",
                "next_action",
                "project_revision",
                "state",
                "basis",
                "review_policy",
                "whole_delivery",
            ] {
                reply[key] = current[key].clone();
            }
            Ok(reply)
        }
        Request::TaskCheckpoint(input) => mutate(
            &mut workspace,
            name,
            input,
            |workspace, input, operation| {
                workflow::save_checkpoint(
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
                workflow::save_revision(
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
                workflow::save_status(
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
            if input.apply_id.is_some() && !input.modules.is_empty() {
                return Err(StudioError::new(
                    "INVALID_MODULE",
                    "提交已有预览不能指定模块",
                    "准备记录时指定分组",
                ));
            }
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
                        let _lease = crate::workbench::requests::guard_doc_replacements(
                            workspace.root(),
                            &change.changes,
                            trace.as_ref().map(|t| t.run_id.as_str()),
                        )?;
                        change.operation_id = operation.into();
                        Ok(serde_json::to_value(workspace.commit(change)?)?)
                    },
                );
            }
            let structure_warnings = memory::record_structure_warnings(&input.records);
            let auto_apply = input.auto_apply.unwrap_or(false);
            let mut changes = memory::local::grouped(&workspace, input.records, input.modules)?;
            for artifact in input.artifacts {
                artifacts::validate(&workspace, &artifact)?;
                changes.push(artifact);
            }
            let change = ChangeSet {
                operation_id: input.operation_id,
                expected_revision: input.expected_revision,
                reason: input.reason,
                changes,
            };
            let _lease = crate::workbench::requests::guard_doc_replacements(
                workspace.root(),
                &change.changes,
                trace.as_ref().map(|t| t.run_id.as_str()),
            )?;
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
            let mut status = delivery::status_with_options(&workspace, &input.id, input.verbose)?;
            status["result_scope"] = json!("artifact");
            status["whole_delivery"] = json!("unverified");
            if let Some(trace) = &trace {
                let task = workflow::read_task(&workspace, &trace.task_id)?;
                status["review_policy"] =
                    crate::review_policy::for_task(&workspace, &task)?.status(&workspace, &task)?;
            }
            Ok(status)
        }
        Request::ChangeImpact(input) => {
            let mut result = crate::change_impact::analyze(&workspace, &input)?;
            if let Some(trace) = &trace {
                let task = workflow::read_task(&workspace, &trace.task_id)?;
                let policy = crate::review_policy::for_task(&workspace, &task)?;
                if policy.required
                    || result["review_policy"]["state"] == "unknown"
                        && result["change_tier"] == "ui_local"
                {
                    result["review_required"] = json!(policy.required);
                    result["review_policy"] = policy.status(&workspace, &task)?;
                }
            }
            Ok(result)
        }
        Request::KnowledgeHealth(_) => memory::health(&workspace),
        _ => Err(StudioError::new(
            "UNKNOWN_TOOL",
            name,
            "使用 tools 查看支持接口",
        )),
    }
}

fn mutate<T: Serialize, R>(
    workspace: &mut Workspace,
    tool: &str,
    request: Mutation<T>,
    operation: impl FnOnce(&Workspace, T, &str) -> StudioResult<R>,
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
    if let Some(outer) = trace
        && let Some(inner) = trace_context(&arguments)?
        && (outer.task_id != inner.task_id || outer.run_id != inner.run_id)
    {
        return Err(StudioError::new(
            "INVALID_TRACE",
            &inner.run_id,
            "嵌套工具与外层调用身份不一致",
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
