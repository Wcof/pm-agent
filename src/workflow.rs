//! 任务契约、检查点和接续，宿主执行模型与工具动作。
use crate::{
    contracts::{ChangeSet, FileChange, StudioError, StudioResult, validate_id},
    knowledge::{self, Assessment},
    memory, workflow_autopilot,
    workspace::Workspace,
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Interaction {
    Discuss,
    Deliver,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Demo,
    Project,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Strategy {
    ModelFirst,
    SearchFirst,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeTier {
    UiLocal,
    ScopedChange,
    FullDelivery,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Running,
    WaitingInput,
    WaitingCapability,
    Failed,
    Completed,
    Cancelled,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Context,
    Knowledge,
    Synthesis,
    Delivery,
    Validation,
    Finish,
}
/// 明确任务目标和交付集合，三种选择分别保存。
#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskContract {
    pub goal: String,
    pub interaction: Interaction,
    pub scope: Scope,
    pub strategy: Strategy,
    pub artifacts: Vec<String>,
    pub acceptance: Vec<String>,
    pub authorization_basis: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub context_refs: Vec<String>,
    #[serde(default = "default_steps")]
    pub max_steps: u64,
    #[serde(
        default = "default_change_tier",
        skip_serializing_if = "is_full_delivery"
    )]
    pub change_tier: ChangeTier,
    #[serde(default, skip_serializing_if = "crate::contracts::is_false")]
    pub autopilot: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}
fn default_steps() -> u64 {
    64
}
fn default_change_tier() -> ChangeTier {
    ChangeTier::FullDelivery
}
fn is_full_delivery(tier: &ChangeTier) -> bool {
    *tier == ChangeTier::FullDelivery
}
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AcceptanceEvidence {
    pub criterion: String,
    pub evidence_refs: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActivityOutcome {
    Succeeded,
    Failed,
    Unavailable,
    Skipped,
}
/// 模型对外部工具使用的阶段声明；不冒充 Studio 的传输层观测。
#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolActivity {
    pub tool: String,
    pub outcome: ActivityOutcome,
    pub evidence_refs: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageResult {
    pub summary: String,
    pub source_refs: Vec<String>,
    pub evidence: Vec<String>,
    pub unresolved: Vec<String>,
    #[serde(default)]
    pub assessment: Option<Assessment>,
    #[serde(default)]
    pub acceptance: Vec<AcceptanceEvidence>,
    #[serde(default)]
    pub activities: Vec<ToolActivity>,
}
#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub schema_version: u32,
    pub id: String,
    pub contract: TaskContract,
    pub status: TaskStatus,
    pub stage: Stage,
    pub revision: u64,
    pub inputs: BTreeMap<String, String>,
    pub results: BTreeMap<String, StageResult>,
    pub history: Vec<StageResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contract_basis: Vec<serde_json::Value>,
}
pub(crate) fn completion_issues(workspace: &Workspace, task: &Task) -> Vec<String> {
    completion_checks(
        task,
        workflow_autopilot::DeliveryChecks::live(workspace),
        || validate_delivery(workspace, task),
    )
}
pub(crate) fn completion_issues_with_statuses(
    workspace: &Workspace,
    task: &Task,
    statuses: &BTreeMap<String, StudioResult<serde_json::Value>>,
) -> Vec<String> {
    let checks = workflow_autopilot::DeliveryChecks {
        workspace,
        statuses: Some(statuses),
    };
    completion_checks(task, checks, || {
        validate_delivery_with_statuses(workspace, task, statuses)
    })
}

fn completion_checks(
    task: &Task,
    checks: workflow_autopilot::DeliveryChecks<'_>,
    validate: impl FnOnce() -> StudioResult<()>,
) -> Vec<String> {
    if task.status != TaskStatus::Completed {
        return Vec::new();
    }
    [
        validate(),
        workflow_autopilot::finish_with_checks(checks, task),
    ]
    .into_iter()
    .filter_map(|result| result.err().map(|error| error.to_string()))
    .collect()
}
mod read;
pub(crate) use read::brief_context;
pub use read::{ListInput, ResumeInput, ResumeView, list, resume, resume_with_options};
mod context;
pub(crate) use context::source_basis;
pub use context::{checkpoint, revise, set_status};
use context::{next_action, start_context};
pub fn start(
    workspace: &Workspace,
    id: &str,
    contract: TaskContract,
    operation_id: &str,
) -> StudioResult<serde_json::Value> {
    validate_id(id)?;
    validate_contract(&contract)?;
    validate_scope(workspace, &contract)?;
    let path = format!(".pm-studio/runs/{id}.json");
    if workspace.files(".pm-studio/runs")?.contains(&path) {
        return Err(StudioError::new(
            "TASK_EXISTS",
            id,
            "使用 task_resume 继续，或新建关联任务",
        ));
    }
    ensure_run_available(workspace, id, &contract)?;
    let inventory = memory::records(workspace)?;
    let (context, hits) = start_context(workspace, &contract, &inventory)?;
    let inputs = context::task_inputs(&inventory, &hits)?;
    validate_parent(workspace, id, &contract)?;
    let new_product = crate::workflow_commitment::is_product(&contract);
    let stage = match contract.change_tier {
        _ if new_product => Stage::Knowledge,
        ChangeTier::UiLocal => Stage::Delivery,
        ChangeTier::ScopedChange if !inventory.is_empty() => Stage::Delivery,
        ChangeTier::ScopedChange | ChangeTier::FullDelivery => Stage::Knowledge,
    };
    let task = Task {
        schema_version: 1,
        id: id.into(),
        contract: contract.clone(),
        status: TaskStatus::Running,
        stage,
        revision: 1,
        inputs,
        results: BTreeMap::from([(
            "context".into(),
            StageResult {
                summary: "已检索内部知识".into(),
                source_refs: hits,
                evidence: Vec::new(),
                unresolved: Vec::new(),
                assessment: None,
                acceptance: Vec::new(),
                activities: Vec::new(),
            },
        )]),
        history: Vec::new(),
        contract_basis: vec![serde_json::json!({
            "kind": "initial", "new_product":new_product, "commission":crate::review_policy::commission(workspace,id,&contract,&inventory)?, "goal": contract.goal, "change_tier":contract.change_tier,
            "operation":operation_id, "features":crate::workflow_commitment::baseline(workspace)?, "baseline":crate::review_policy::baseline(workspace)?, "autopilot": contract.autopilot, "run_id": contract.run_id,
            "artifacts": contract.artifacts, "acceptance": contract.acceptance,
            "request_risk": crate::review_policy::request_risk(&contract, &inventory),
            "context_refs": contract.context_refs
        })],
    };
    save_task(workspace, &task, operation_id, "创建任务并检索内部知识")?;
    Ok(
        serde_json::json!({"task":task,"context":context,"next_action":next_action(&task,false),"project_revision":workspace.snapshot()?.revision}),
    )
}
/// 可先存已登记的试作，必需的研究、综合、修订和证据检查仍保留。
pub(crate) fn save_checkpoint(
    workspace: &Workspace,
    id: &str,
    expected_revision: u64,
    stage: Stage,
    result: StageResult,
    operation_id: &str,
) -> StudioResult<()> {
    let mut task = read_task(workspace, id)?;
    ensure_editable(&task, expected_revision)?;
    ensure_running(&task)?;
    let early = stage == Stage::Delivery
        && matches!(task.stage, Stage::Knowledge | Stage::Synthesis)
        && !task.results.contains_key("delivery")
        && task
            .contract
            .artifacts
            .iter()
            .any(|id| crate::delivery::read_manifest(workspace, id).is_ok());
    if !early {
        workflow_autopilot::check_stage(&task, stage)?;
    }
    if result.summary.trim().is_empty() {
        return Err(StudioError::new(
            "INVALID_RESULT",
            "阶段结果缺少结论",
            "提交实际执行结果",
        ));
    }
    let inventory = memory::records(workspace)?;
    if stage == Stage::Context {
        task.inputs = context::task_inputs(&inventory, &task.contract.context_refs)?;
    } else {
        ensure_current(workspace, &task, &inventory)?;
    }
    if result.activities.len() > 64 {
        return Err(StudioError::new(
            "SIZE_LIMIT",
            "阶段工具声明超过 64 项",
            "按阶段汇总同类工具使用",
        ));
    }
    for activity in &result.activities {
        if activity.tool.is_empty()
            || activity.tool.len() > 128
            || !activity
                .tool
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
            || activity.evidence_refs.len() > 64
        {
            return Err(StudioError::new(
                "INVALID_ACTIVITY",
                "工具声明格式无效",
                "仅保存工具标识及来源／产物 ID，不填写 URL 或凭据",
            ));
        }
        for reference in &activity.evidence_refs {
            if let Some(id) = reference.strip_prefix("artifact:") {
                if !task
                    .contract
                    .artifacts
                    .iter()
                    .any(|artifact| artifact == id)
                {
                    return Err(StudioError::new(
                        "INVALID_ACTIVITY",
                        reference,
                        "引用本任务的产物",
                    ));
                }
                crate::delivery::read_manifest(workspace, id)?;
            } else {
                let hit = inventory.get(reference).ok_or_else(|| {
                    StudioError::new("BROKEN_REFERENCE", reference, "先保存实际工具结果的来源")
                })?;
                task.inputs.insert(reference.clone(), hit.digest.clone());
            }
        }
    }
    for reference in &result.source_refs {
        let hit = inventory.get(reference).ok_or_else(|| {
            StudioError::new("BROKEN_REFERENCE", reference, "先记录来源再提交结果")
        })?;
        task.inputs.insert(reference.clone(), hit.digest.clone());
    }
    if stage == Stage::Knowledge && result.source_refs.is_empty() {
        return Err(StudioError::new(
            "SOURCE_REQUIRED",
            "知识展开需引用已记录的模型推断或外部来源",
            "通过知识变更记录实际材料",
        ));
    }
    if stage == Stage::Synthesis {
        let assessment = result.assessment.as_ref().ok_or_else(|| {
            StudioError::new(
                "ASSESSMENT_REQUIRED",
                "综合阶段需结构化研讨结果",
                "填写问题、领域结构、候选方案、来源和推荐",
            )
        })?;
        knowledge::validate(workspace, assessment.clone())?;
        for id in assessment
            .model_sources
            .iter()
            .chain(&assessment.external_sources)
            .chain(
                assessment
                    .research
                    .iter()
                    .flat_map(|research| &research.basis_refs),
            )
            .chain(assessment.research.iter().flat_map(|research| {
                research
                    .bundled_sources
                    .iter()
                    .map(|source| &source.source_ref)
            }))
        {
            let hit = inventory
                .get(id)
                .ok_or_else(|| StudioError::new("BROKEN_REFERENCE", id, "补齐来源"))?;
            task.inputs.insert(id.clone(), hit.digest.clone());
        }
    }
    for acceptance in &result.acceptance {
        if !task.contract.acceptance.contains(&acceptance.criterion)
            || acceptance.evidence_refs.is_empty()
        {
            return Err(StudioError::new(
                "INVALID_ACCEPTANCE",
                &acceptance.criterion,
                "验收结果需对应契约原文并附已登记证据",
            ));
        }
        for reference in &acceptance.evidence_refs {
            if let Some(artifact) = reference.strip_prefix("artifact:") {
                if !task.contract.artifacts.iter().any(|id| id == artifact) {
                    return Err(StudioError::new(
                        "INVALID_ACCEPTANCE",
                        reference,
                        "引用本任务要求的产物",
                    ));
                }
                crate::delivery::ensure_delivered(workspace, &[artifact.into()])?;
            } else {
                let hit = inventory.get(reference).ok_or_else(|| {
                    StudioError::new("BROKEN_REFERENCE", reference, "先记录实际验收证据")
                })?;
                task.inputs.insert(reference.clone(), hit.digest.clone());
            }
        }
    }
    if stage == Stage::Validation {
        validate_delivery(workspace, &task)?;
    }
    let direct = task.inputs.keys().cloned().collect::<Vec<_>>();
    task.inputs = context::task_inputs(&inventory, &direct)?;
    memory::provenance::ensure(workspace, &inventory, &task.inputs)?;
    task.results.insert(stage_name(stage).into(), result);
    task.stage = match stage {
        Stage::Context => Stage::Knowledge,
        Stage::Knowledge => Stage::Synthesis,
        Stage::Synthesis if task.results.contains_key("delivery") => Stage::Validation,
        Stage::Synthesis => {
            if task.contract.artifacts.is_empty() {
                Stage::Finish
            } else {
                Stage::Delivery
            }
        }
        Stage::Delivery if early => task.stage,
        Stage::Delivery => Stage::Validation,
        Stage::Validation | Stage::Finish => Stage::Finish,
    };
    task.status = TaskStatus::Running;
    task.revision += 1;
    save_task(workspace, &task, operation_id, "保存阶段检查点")
}
pub(crate) fn save_revision(
    workspace: &Workspace,
    id: &str,
    expected_revision: u64,
    contract: TaskContract,
    basis: Option<&str>,
    operation_id: &str,
) -> StudioResult<()> {
    validate_contract(&contract)?;
    validate_scope(workspace, &contract)?;
    let mut task = read_task(workspace, id)?;
    ensure_editable(&task, expected_revision)?;
    workflow_autopilot::ensure_identity_preserved(&task.contract, &contract)?;
    ensure_run_available(workspace, id, &contract)?;
    validate_parent(workspace, id, &contract)?;
    let inventory = memory::records(workspace)?;
    context::task_inputs(&inventory, &contract.context_refs)?;
    task.contract_basis.push(serde_json::json!({
        "kind": "revise", "revision": task.revision,
        "request_risk": crate::review_policy::request_risk(&contract, &inventory) || crate::review_policy::request_risk(&task.contract, &inventory),
        "basis": basis.unwrap_or(""),
        "previous": task.contract, "next": contract
    }));
    task.contract = contract;
    task.history
        .extend(std::mem::take(&mut task.results).into_values());
    task.inputs.clear();
    task.stage = Stage::Context;
    task.status = TaskStatus::Running;
    task.revision += 1;
    save_task(
        workspace,
        &task,
        operation_id,
        "更新任务范围并使阶段结果失效",
    )
}
/// 等待、失败和取消保存明确原因，恢复不会抹去已有结果。
pub(crate) fn save_status(
    workspace: &Workspace,
    id: &str,
    expected_revision: u64,
    status: TaskStatus,
    reason: String,
    operation_id: &str,
) -> StudioResult<()> {
    let mut task = read_task(workspace, id)?;
    if status == TaskStatus::Cancelled
        && task.revision >= task.contract.max_steps
        && task.revision == expected_revision
        && !matches!(task.status, TaskStatus::Completed | TaskStatus::Cancelled)
    {
        // 预算耗尽仍允许用户停止任务。
    } else {
        ensure_editable(&task, expected_revision)?;
    }
    if status == TaskStatus::Completed || reason.trim().is_empty() {
        return Err(StudioError::new(
            "INVALID_STATUS",
            "完成只能通过 task_finish，状态变化需理由",
            "提供等待、取消或失败原因",
        ));
    }
    task.status = status;
    task.history.push(StageResult {
        summary: reason,
        source_refs: Vec::new(),
        evidence: Vec::new(),
        unresolved: Vec::new(),
        assessment: None,
        acceptance: Vec::new(),
        activities: Vec::new(),
    });
    task.revision += 1;
    save_task(workspace, &task, operation_id, "更新任务运行状态")
}
/// 完成前核对输入修订、实际产物和验收记录，再生成可读接续摘要。
pub fn finish(
    workspace: &Workspace,
    id: &str,
    expected_revision: u64,
    operation_id: &str,
) -> StudioResult<serde_json::Value> {
    let mut task = read_task(workspace, id)?;
    ensure_editable(&task, expected_revision)?;
    ensure_running(&task)?;
    if task.stage != Stage::Finish {
        return Err(StudioError::new(
            "INCOMPLETE_TASK",
            "还有未完成阶段",
            "继续 task_resume 返回的步骤",
        ));
    }
    ensure_current(workspace, &task, &memory::records(workspace)?)?;
    validate_delivery(workspace, &task)?;
    if task
        .results
        .values()
        .any(|result| !result.unresolved.is_empty())
    {
        return Err(StudioError::new(
            "UNRESOLVED_TASK",
            id,
            "修订任务并解决阻塞项，或在契约中明确缩小范围",
        ));
    }
    for criterion in &task.contract.acceptance {
        if !task.results.values().any(|result| {
            result
                .acceptance
                .iter()
                .any(|evidence| &evidence.criterion == criterion)
        }) {
            return Err(StudioError::new(
                "ACCEPTANCE_INCOMPLETE",
                criterion,
                "提交逐条验收依据后完成",
            ));
        }
    }
    crate::workflow_autopilot::finish_gates(workspace, &task)?;
    task.status = TaskStatus::Completed;
    task.revision += 1;
    let summary = format!(
        "# {}\n\n任务 `{}` 已完成。\n\n## 本轮结果\n\n{}\n\n## 后续接续\n\n读取项目当前修订与知识，基于本任务建立关联增量。\n",
        task.contract.goal,
        task.id,
        task.results
            .values()
            .map(|result| format!("- {}", result.summary))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let changes = vec![
        FileChange {
            path: format!(".pm-studio/runs/{id}.json"),
            content: serde_json::to_string_pretty(&task)?,
            encoding: None,
            deleted: false,
        },
        FileChange {
            path: workspace.data_path(&format!("handoffs/{id}.md")),
            content: summary,
            encoding: None,
            deleted: false,
        },
    ];
    let receipt = workspace.commit(ChangeSet {
        operation_id: operation_id.into(),
        expected_revision: workspace.snapshot()?.revision,
        reason: "任务完成与接续摘要".into(),
        changes,
    })?;
    Ok(serde_json::json!({"task":task,"receipt":receipt}))
}
pub fn read_task(workspace: &Workspace, id: &str) -> StudioResult<Task> {
    validate_id(id)?;
    let task: Task = serde_json::from_str(&workspace.read(&format!(".pm-studio/runs/{id}.json"))?)?;
    if task.schema_version != 1 || task.id != id {
        return Err(StudioError::new("INVALID_TASK", id, "核对任务版本和 ID"));
    }
    Ok(task)
}
fn save_task(
    workspace: &Workspace,
    task: &Task,
    operation_id: &str,
    reason: &str,
) -> StudioResult<()> {
    workspace.commit(ChangeSet {
        operation_id: operation_id.into(),
        expected_revision: workspace.snapshot()?.revision,
        reason: reason.into(),
        changes: vec![FileChange {
            path: format!(".pm-studio/runs/{}.json", task.id),
            content: serde_json::to_string_pretty(task)?,
            encoding: None,
            deleted: false,
        }],
    })?;
    Ok(())
}

/// 创建和修订共用关联校验，旧任务链中已有的循环同样不能继续引用。
fn validate_parent(workspace: &Workspace, id: &str, contract: &TaskContract) -> StudioResult<()> {
    let mut seen = BTreeSet::from([id.to_owned()]);
    let mut parent = contract.parent_id.clone();
    while let Some(current) = parent {
        if !seen.insert(current.clone()) {
            return Err(StudioError::new(
                "INVALID_CONTRACT",
                current,
                "选择无循环关联的父任务",
            ));
        }
        parent = read_task(workspace, &current)?.contract.parent_id;
    }
    Ok(())
}

fn ensure_run_available(ws: &Workspace, id: &str, contract: &TaskContract) -> StudioResult<()> {
    let run = contract.run_id.as_deref().unwrap_or(id);
    for path in ws.files(".pm-studio/runs")? {
        if path.ends_with(".json")
            && let Ok(task) = serde_json::from_str::<Task>(&ws.read(&path)?)
            && task.id != id
            && workflow_autopilot::run_id_of(&task) == run
        {
            return Err(StudioError::new(
                "AUTOPILOT_RUN_CONFLICT",
                run,
                "同一 run_id 已关联另一个任务，继续原任务或使用独立运行身份",
            ));
        }
    }
    Ok(())
}

fn validate_contract(contract: &TaskContract) -> StudioResult<()> {
    if contract.goal.trim().is_empty()
        || contract.authorization_basis.trim().is_empty()
        || contract.acceptance.is_empty()
    {
        return Err(StudioError::new(
            "INVALID_CONTRACT",
            "目标、授权依据和验收条件不能为空",
            "根据用户要求填写任务契约",
        ));
    }
    if let Some(run) = &contract.run_id {
        validate_id(run)?;
    }
    for id in &contract.artifacts {
        validate_id(id)?;
    }
    if contract.max_steps < 4
        || contract.max_steps > 500
        || contract.acceptance.len() > 100
        || contract
            .acceptance
            .iter()
            .any(|item| item.trim().is_empty())
        || contract.goal.len() > 20_000
    {
        return Err(StudioError::new(
            "INVALID_CONTRACT",
            "任务预算或验收超限",
            "使用 4 至 500 步、1 至 100 条非空验收及有界目标",
        ));
    }
    if contract.interaction == Interaction::Deliver && contract.artifacts.is_empty() {
        return Err(StudioError::new(
            "INVALID_CONTRACT",
            "交付任务未指定产物",
            "列出本次需要的产物 ID",
        ));
    }
    for id in &contract.context_refs {
        validate_id(id)?;
    }
    if let Some(parent) = &contract.parent_id {
        validate_id(parent)?;
    }
    Ok(())
}

fn validate_scope(workspace: &Workspace, contract: &TaskContract) -> StudioResult<()> {
    let valid = matches!(
        (workspace.config().mode, contract.scope),
        (crate::workspace::ProjectMode::Demo, Scope::Demo)
            | (crate::workspace::ProjectMode::Project, Scope::Project)
    );
    if !valid {
        return Err(StudioError::new(
            "SCOPE_CONFLICT",
            "任务范围与工作区维护模式不一致",
            "独立 Demo 使用单独工作区，转长期先执行 project_promote",
        ));
    }
    Ok(())
}

fn ensure_editable(task: &Task, revision: u64) -> StudioResult<()> {
    if task.revision != revision {
        return Err(StudioError::new(
            "REVISION_CONFLICT",
            format!(
                "任务修订不一致：expected={revision}，current_task_revision={}",
                task.revision
            ),
            &format!(
                "当前最新 task_revision 为 {}，请核对冲突后直接带该值重试，无需重复调用 task_resume",
                task.revision
            ),
        ));
    }
    if matches!(task.status, TaskStatus::Completed | TaskStatus::Cancelled) {
        return Err(StudioError::new(
            "TASK_CLOSED",
            &task.id,
            "为新请求创建关联任务",
        ));
    }
    if task.revision >= task.contract.max_steps {
        return Err(StudioError::new(
            "BUDGET_EXHAUSTED",
            &task.id,
            "保存结果并创建范围更明确的关联任务",
        ));
    }
    Ok(())
}

fn ensure_running(task: &Task) -> StudioResult<()> {
    if task.status != TaskStatus::Running {
        return Err(StudioError::new(
            "TASK_WAITING",
            &task.id,
            "先解决等待条件并通过 task_status 恢复 running",
        ));
    }
    Ok(())
}

/// 同时检查旧版修订可能遗漏的显式上下文与已绑定的来源摘要。
pub(crate) fn invalidated_inputs<'a>(
    workspace: &Workspace,
    task: &'a Task,
    inventory: &BTreeMap<String, memory::ContextHit>,
) -> Vec<&'a String> {
    let gaps = memory::provenance::issues(workspace, inventory, task.inputs.keys());
    let mut stale: Vec<&String> = task
        .inputs
        .iter()
        .filter_map(|(id, expected)| {
            (!memory::current_input(inventory.get(id), expected) || gaps.contains_key(id))
                .then_some(id)
        })
        .collect();
    if task.stage != Stage::Context {
        stale.extend(
            task.contract
                .context_refs
                .iter()
                .filter(|id| !task.inputs.contains_key(*id)),
        );
        stale.sort();
        stale.dedup();
    }
    stale
}

fn ensure_current(
    workspace: &Workspace,
    task: &Task,
    inventory: &BTreeMap<String, memory::ContextHit>,
) -> StudioResult<()> {
    if let Some(id) = invalidated_inputs(workspace, task, inventory)
        .into_iter()
        .next()
    {
        return Err(StudioError::new(
            "STALE_INPUT",
            id,
            "通过 task_revise 重新核对变化后的知识",
        ));
    }
    Ok(())
}

pub(crate) fn stage_name(stage: Stage) -> &'static str {
    match stage {
        Stage::Context => "context",
        Stage::Knowledge => "knowledge",
        Stage::Synthesis => "synthesis",
        Stage::Delivery => "delivery",
        Stage::Validation => "validation",
        Stage::Finish => "finish",
    }
}

/// 验证、完成和历史接续使用相同的当前文件、用例覆盖和研究依据。
fn validate_delivery(workspace: &Workspace, task: &Task) -> StudioResult<()> {
    crate::delivery::ensure_delivered(workspace, &task.contract.artifacts)?;
    validate_delivery_requirements(workspace, task)
}

/// resume() 已计算并复用每份产物状态，完成检查不再重复哈希。
fn validate_delivery_with_statuses(
    workspace: &Workspace,
    task: &Task,
    statuses: &BTreeMap<String, StudioResult<serde_json::Value>>,
) -> StudioResult<()> {
    crate::delivery::ensure_delivered_with_statuses(workspace, &task.contract.artifacts, statuses)?;
    validate_delivery_requirements(workspace, task)
}

fn validate_delivery_requirements(workspace: &Workspace, task: &Task) -> StudioResult<()> {
    crate::delivery::ensure_acceptance(
        workspace,
        &task.contract.artifacts,
        &task.contract.acceptance,
    )?;
    if task.contract.change_tier != ChangeTier::FullDelivery
        && !crate::workflow_commitment::new_product(task)
    {
        return Ok(());
    }
    let assessment = task
        .results
        .get("synthesis")
        .and_then(|result| result.assessment.clone())
        .ok_or_else(|| {
            StudioError::new(
                "RESEARCH_REQUIRED",
                &task.id,
                "修订任务，补齐综合阶段的研究依据",
            )
        })?;
    knowledge::validate(workspace, assessment.clone())?;
    if crate::workflow_commitment::new_product(task)
        && assessment
            .research
            .as_ref()
            .is_none_or(|r| matches!(r.mode, knowledge::ResearchMode::BoundedChange))
    {
        return Err(StudioError::new(
            "RESEARCH_REQUIRED",
            &task.id,
            "新产品需实际研究或合法离线依据",
        ));
    }
    if let Some(research) = &assessment.research
        && matches!(
            research.mode,
            knowledge::ResearchMode::Conducted
                | knowledge::ResearchMode::Reused
                | knowledge::ResearchMode::Bundled
        )
    {
        for id in &task.contract.artifacts {
            let manifest = crate::delivery::read_manifest(workspace, id)?;
            if let Some(plan) = &manifest.prototype_plan
                && !plan.design_refs.iter().any(|reference| {
                    research
                        .comparisons
                        .iter()
                        .any(|comparison| &comparison.source_ref == reference)
                })
            {
                return Err(StudioError::new(
                    "RESEARCH_NOT_APPLIED",
                    id,
                    "原型 design_refs 必须关联本任务实际研究的来源，并在 design_basis 说明适用取舍",
                ));
            }
        }
    }
    Ok(())
}
