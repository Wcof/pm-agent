//! 任务发现与接续的只读投影。完整校验共用同一领域实现，不保存摘要副本。
use super::*;
use serde_json::{Value, json};

/// 完整视图兼容既有调用，摘要用于跨会话按需补读。
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ResumeView {
    #[default]
    Full,
    Brief,
}

/// 来源正文预算独立于契约与诊断，不能用截断结果替代原件。
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResumeInput {
    pub id: String,
    #[serde(default)]
    pub view: ResumeView,
    #[schemars(range(min = 256, max = 20000))]
    pub context_budget: Option<usize>,
}

/// 按任务身份稳定排序，分页前先应用状态筛选。
#[derive(Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    pub status: Option<TaskStatus>,
    #[schemars(range(min = 1, max = 100))]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: usize,
}

/// 查询任务索引并显式报告未能读取的记录，不展开历史和阶段正文。
pub fn list(workspace: &Workspace, input: &ListInput) -> StudioResult<Value> {
    let limit = input.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "每页数量无效",
            "limit 使用 1 至 100",
        ));
    }
    let mut tasks = Vec::new();
    let mut issues = Vec::new();
    let mut issue_count = 0;
    for path in workspace.files(".pm-studio/runs")? {
        let Some(id) = path
            .strip_prefix(".pm-studio/runs/")
            .and_then(|s| s.strip_suffix(".json"))
        else {
            continue;
        };
        match read_task(workspace, id) {
            Ok(task) if input.status.is_none_or(|status| task.status == status) => {
                tasks.push(json!({"id":task.id,"goal":task.contract.goal,"status":task.status,"stage":task.stage,"revision":task.revision}));
            }
            Ok(_) => {}
            Err(error) => {
                issue_count += 1;
                if issues.len() < 8 {
                    issues.push(json!({"path":path,"code":error.code}));
                }
            }
        }
    }
    tasks.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let total = tasks.len();
    let end = input.offset.saturating_add(limit).min(total);
    let next = (end < total).then_some(end);
    Ok(json!({
        "tasks":tasks.into_iter().skip(input.offset).take(limit).collect::<Vec<_>>(),
        "total":total,"offset":input.offset,"limit":limit,"next_offset":next,"truncated":next.is_some(),
        "read_issues":{"total":issue_count,"truncated":issue_count>issues.len(),"items":issues},
        "project_revision":workspace.snapshot()?.revision
    }))
}

/// 每次接续返回当前任务及失效依据，宿主根据材料继续执行。
pub fn resume(workspace: &Workspace, id: &str) -> StudioResult<serde_json::Value> {
    resume_with_options(
        workspace,
        &ResumeInput {
            id: id.into(),
            view: ResumeView::Full,
            context_budget: None,
        },
    )
}

/// 两种视图执行相同的来源、评审与交付校验，只调整返回的正文与历史范围。
pub fn resume_with_options(workspace: &Workspace, input: &ResumeInput) -> StudioResult<Value> {
    let brief = input.view == ResumeView::Brief;
    let budget = input
        .context_budget
        .unwrap_or(if brief { 2000 } else { 20000 });
    if !(256..=20000).contains(&budget) {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "来源正文预算无效",
            "context_budget 使用 256 至 20000 个 Unicode 字符",
        ));
    }
    let task = read_task(workspace, &input.id)?;
    let inventory = memory::records(workspace)?;
    let stale = invalidated_inputs(workspace, &task, &inventory);
    let context = memory::retrieval::from_records(
        workspace,
        &inventory,
        &task.contract.goal,
        20,
        budget,
        &context::retrieval_seeds(&task, &inventory),
        false,
    )?;
    let mut request_trace = context::RequestTrace::new(&task.contract, &inventory);
    let mut delivery_status = BTreeMap::new();
    let mut checked_status = BTreeMap::new();
    let mut unverified = Vec::new();
    let mut rule_consumers = BTreeMap::<String, Vec<&str>>::new();
    for artifact in &task.contract.artifacts {
        let result = crate::delivery::status_with_inventory(workspace, artifact, &inventory)
            .map(|(status, rules)| request_trace.link(artifact, status, rules));
        let progress = crate::delivery::progress_from_result(workspace, artifact, &result);
        if progress["state"] != "verified" {
            unverified.push(artifact);
        }
        if let Some(path) = progress["rule_contract"].as_str() {
            rule_consumers
                .entry(path.to_owned())
                .or_default()
                .push(artifact);
        }
        delivery_status.insert(artifact, progress);
        checked_status.insert(artifact.clone(), result);
    }
    let completion_issues = completion_issues_with_statuses(workspace, &task, &checked_status);
    let policy = crate::review_policy::with_records(workspace, &task, &inventory)?
        .status(workspace, &task)?;
    let state = crate::workflow_report::state_with_policy(workspace, &task, &policy);
    let context = if brief {
        brief_context(context)
    } else {
        serde_json::to_value(context)?
    };
    let task_view = if brief {
        json!({"schema_version":task.schema_version,"id":task.id,"contract":task.contract,"status":task.status,"stage":task.stage,"revision":task.revision})
    } else {
        serde_json::to_value(&task)?
    };
    let mut response = serde_json::json!({
        "context":context,"original_issues":memory::provenance::issues(workspace,&inventory,task.inputs.keys()),
        "unresolved":task.results.values().flat_map(|result|&result.unresolved).collect::<BTreeSet<_>>(),
        "task":task_view, "invalidated_inputs":stale, "completion_issues":completion_issues,
        "delivery_status":delivery_status, "basis":context::basis(&task,&inventory),
        "request_trace":request_trace,
        "state":state,"execution":"unknown",
        "status_reason":matches!(task.status, TaskStatus::WaitingInput | TaskStatus::WaitingCapability | TaskStatus::Failed | TaskStatus::Cancelled)
            .then(|| task.history.last().map(|event| &event.summary)).flatten(),
        "review":crate::workflow_review::view(workspace,&task),
        "whole_delivery": task.contract.interaction == Interaction::Deliver && task.status==TaskStatus::Completed && completion_issues.is_empty() && stale.is_empty() && unverified.is_empty(),
        "unverified_artifacts":unverified, "rule_consumers":rule_consumers,
        "next_action":next_action(&task, !stale.is_empty() || !completion_issues.is_empty()),
        "review_policy":policy,
        "autopilot":workflow_autopilot::project_view(workspace, &task,&policy,&state),
        "project_revision":workspace.snapshot()?.revision
    });
    if brief {
        response["view"] = json!("brief");
        response["details"] = json!({
            "tool":"task_resume","arguments":{"id":task.id,"view":"full"},
            "omitted":{"history":task.history.len(),"contract_basis":task.contract_basis.len(),"inputs":task.inputs.len(),"stage_results":task.results.len()}
        });
        response["progress"] = json!(task.results.iter().map(|(stage,result)| {
            (stage,json!({"summary":result.summary.chars().take(400).collect::<String>(),
                "summary_truncated":result.summary.chars().count()>400,
                "source_refs":result.source_refs,"evidence":result.evidence,"acceptance":result.acceptance}))
        }).collect::<BTreeMap<_,_>>());
    }
    Ok(response)
}

pub(crate) fn brief_context(bundle: memory::ContextBundle) -> Value {
    let records = bundle.hits.into_iter().map(|hit| {
        let partial = bundle.navigation["records"][&hit.id]["partial"] == true;
        json!({"id":hit.id,"path":hit.path,"digest":hit.digest,"kind":hit.record.kind,"status":hit.record.status,
            "title":hit.record.title.chars().take(120).collect::<String>(),
            "title_truncated":hit.record.title.chars().count()>120,
            "excerpt":hit.record.body,"partial":partial,
            "read":{"tool":"context_read","arguments":{"id":hit.id}}})
    }).collect::<Vec<_>>();
    json!({"records":records,"total":bundle.total,"truncated":bundle.truncated,"revision":bundle.revision,"navigation":bundle.navigation})
}
