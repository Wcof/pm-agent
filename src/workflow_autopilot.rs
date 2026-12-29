//! v5.2 DSH-05c：自主交付 task_finish 的领域收尾关卡。
//!
//! task_finish、task_resume 的 completion_issues、hook.mjs --task 与 B 面读取
//! 同一份领域结论：完成之后仍会重新核对（任务置完成后证据或报告改变同样退回）。

use crate::{
    contracts::{StudioError, StudioResult},
    memory,
    workflow::{Task, TaskStatus},
    workspace::Workspace,
};

pub(crate) fn check_stage(task: &Task, stage: crate::workflow::Stage) -> StudioResult<()> {
    use crate::workflow::{Stage, stage_name};
    if stage != task.stage || stage == Stage::Finish {
        let current = stage_name(task.stage);
        let allowed = current;
        let after = match task.stage {
            Stage::Context => "knowledge",
            Stage::Knowledge => "synthesis",
            Stage::Synthesis if task.contract.artifacts.is_empty() => "finish",
            Stage::Synthesis => "delivery",
            Stage::Delivery => "validation",
            Stage::Validation | Stage::Finish => "finish",
        };
        return Err(StudioError::new(
            "STAGE_CONFLICT",
            format!(
                "阶段与当前任务不一致：current_stage={current}，allowed_next_stages=[{allowed}]，submitted_stage={}；当前阶段检查点通过后的下一阶段={after}",
                stage_name(stage)
            ),
            &format!(
                "重新读取 task_resume 后提交 current_stage={current}（allowed_next_stages=[{allowed}]）；当前阶段检查点通过后的下一阶段={after}"
            ),
        ));
    }
    Ok(())
}

/// 本轮 run id：显式声明优先；旧数据没有 run_id 时退回 task id（兼容）。
pub fn run_id_of(task: &Task) -> &str {
    task.contract.run_id.as_deref().unwrap_or(task.id.as_str())
}

/// P0-1：自主任务的 autopilot 标记与 run_id 一经确立不可通过 task_revise 关闭或改换。
/// 恢复、修改、完成与评审都必须回到同一任务和同一运行归属。
pub fn ensure_identity_preserved(
    previous: &crate::workflow::TaskContract,
    next: &crate::workflow::TaskContract,
) -> StudioResult<()> {
    if previous.run_id.is_some() && previous.run_id != next.run_id {
        return Err(StudioError::new(
            "AUTOPILOT_IDENTITY_IMMUTABLE",
            "run_id",
            "保留本轮运行身份",
        ));
    }
    if !previous.autopilot {
        return Ok(());
    }
    if !next.autopilot || next.run_id.as_deref() != previous.run_id.as_deref() {
        return Err(StudioError::new(
            "AUTOPILOT_IDENTITY_IMMUTABLE",
            format!(
                "{}: {}",
                previous.run_id.as_deref().unwrap_or(""),
                next.run_id.as_deref().unwrap_or("")
            ),
            "自主任务不能通过 task_revise 关闭 autopilot 或修改 run_id；新需求请用 parent_id 建立关联任务并声明新的 run_id",
        ));
    }
    Ok(())
}

/// 初始契约与当前契约身份一致（防止历史已改写的数据绕过完成判断）。
fn ensure_basis_identity(task: &Task) -> StudioResult<()> {
    let Some(initial) = task.contract_basis.first() else {
        return Ok(());
    };
    let initial_autopilot = initial
        .get("autopilot")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let initial_run = initial.get("run_id").and_then(|v| v.as_str());
    if initial_autopilot
        && (!task.contract.autopilot || task.contract.run_id.as_deref() != initial_run)
    {
        return Err(StudioError::new(
            "AUTOPILOT_IDENTITY_IMMUTABLE",
            &task.id,
            "任务初始身份与当前契约不一致；不能通过修改或恢复切换本轮归属",
        ));
    }
    Ok(())
}

/// 与 `task` 明确相关的未处理人类答案卡。
/// 关系只取明确引用：`context_refs`、`impact_scope` 与本轮产物/验收文本的对照。
/// 无法判定关系的卡单列为待核实（`unverified`），不以全局计数阻断本轮。
pub fn pending_answer_scope(
    workspace: &Workspace,
    task: &Task,
) -> StudioResult<(Vec<String>, Vec<String>)> {
    let inventory = memory::records(workspace)?;
    let mut blocking = Vec::new();
    let mut unverified = Vec::new();
    for (id, hit) in &inventory {
        let Some(card) = &hit.record.decision_card else {
            continue;
        };
        if !card.needs_apply() {
            continue;
        }
        let related = crate::review_policy::related(task, id, card);
        if related {
            blocking.push(id.clone());
        } else {
            unverified.push(id.clone());
        }
    }
    Ok((blocking, unverified))
}

/// v5.2 DSH-05c / P0-2：历次契约的承诺项被 task_revise 删去且无用户认可依据。
pub fn scope_removed_without_basis(workspace: &Workspace, task: &Task) -> Vec<String> {
    crate::workflow_commitment::scope_removed_without_basis(workspace, task)
}

/// v5.2 DSH-05c / P0-2：功能清单中本轮本期功能的承诺缺口。
pub fn commitment_gaps(workspace: &Workspace, task: &Task) -> Vec<String> {
    crate::workflow_commitment::commitment_gaps(workspace, task)
}

/// 首页在同一次持锁读取中已逐项核验。只复用产物状态，每个任务的归属、
/// 承诺和轮次仍分别判断。写入、接续和独立入口始终实时读取。
#[derive(Clone, Copy)]
pub(crate) struct DeliveryChecks<'a> {
    pub workspace: &'a Workspace,
    pub statuses: Option<&'a std::collections::BTreeMap<String, StudioResult<serde_json::Value>>>,
}

impl<'a> DeliveryChecks<'a> {
    pub fn live(workspace: &'a Workspace) -> Self {
        Self {
            workspace,
            statuses: None,
        }
    }

    pub fn status(self, id: &str) -> StudioResult<std::borrow::Cow<'a, serde_json::Value>> {
        use std::borrow::Cow;
        match self.statuses.and_then(|items| items.get(id)) {
            Some(result) => result.as_ref().map(Cow::Borrowed).map_err(Clone::clone),
            None => crate::delivery::status(self.workspace, id).map(Cow::Owned),
        }
    }

    pub fn passed(self, id: &str) -> bool {
        self.status(id).is_ok_and(|v| v["passed"] == true)
    }
}

/// 两条交付路径共用承诺与评审判断。自主交付另核报告。
pub fn finish_gates(workspace: &Workspace, task: &Task) -> StudioResult<()> {
    finish_with_checks(DeliveryChecks::live(workspace), task)
}

pub(crate) fn finish_with_checks(checks: DeliveryChecks<'_>, task: &Task) -> StudioResult<()> {
    let workspace = checks.workspace;
    let policy = crate::review_policy::for_task(workspace, task)?;
    if crate::workflow_report::blocking_decision(workspace, task)? {
        return Err(StudioError::new(
            "DECISION_PENDING",
            &task.id,
            "只继续不受阻塞决定影响的分支",
        ));
    }
    if !task.contract.autopilot {
        if task.contract.interaction == crate::workflow::Interaction::Deliver {
            let mut gaps = crate::workflow_commitment::gaps_with_checks(checks, task);
            gaps.extend(scope_removed_without_basis(workspace, task));
            if !gaps.is_empty() {
                return Err(StudioError::new(
                    "AUTOPILOT_COMMITMENT_UNVERIFIED",
                    gaps.join("；"),
                    "核对原承诺与已答决定",
                ));
            }
            if policy.required {
                let path = crate::doc::run_report::run_report_path(workspace, run_id_of(task));
                let report = if workspace.exists(&path)? {
                    workspace.read(&path)?
                } else {
                    String::new()
                };
                crate::workflow_review::gate_with_checks(checks, task, &report)?;
            }
        }
        return Ok(());
    }
    ensure_basis_identity(task)?;
    let Some(run_id) = task.contract.run_id.as_deref() else {
        return Err(StudioError::new(
            "AUTOPILOT_IDENTITY_REQUIRED",
            &task.id,
            "自主交付合同必须写明 run_id，不能从全局最近任务推断归属",
        ));
    };
    let path = crate::doc::run_report::run_report_path(workspace, run_id);
    if !workspace.exists(&path)? {
        return Err(StudioError::new(
            "AUTOPILOT_REPORT_MISSING",
            path.clone(),
            "自主交付收尾必须先在数据根 artifacts/deliveries/<run_id>.md 写 run-report（template: run-report）",
        ));
    }
    let report_text = workspace.read(&path)?;
    let mut issues =
        crate::doc::run_report::validate_run_report_for(&report_text, run_id, Some(&task.id));
    issues.extend(crate::workflow_report::references_with_checks(
        checks,
        task,
        &report_text,
    ));
    if !issues.is_empty() {
        return Err(StudioError::new(
            "AUTOPILOT_REPORT_INVALID",
            issues.join("；"),
            "按 run-report 六节模板补齐本轮结论、交付物清单、待你拍板、不确定清单、评审结论、自检结果，并写明本轮 run_id/task_id",
        ));
    }
    let (blocking, _unverified) = pending_answer_scope(workspace, task)?;
    if !blocking.is_empty() {
        return Err(StudioError::new(
            "AUTOPILOT_ANSWERS_UNAPPLIED",
            blocking.join("、"),
            "本轮相关已答卡尚未回写 applied_at / applied_note；按 change_impact 返工并复验后再 task_finish",
        ));
    }
    let applied_gaps = crate::workflow_report::answers_with_checks(checks, task);
    if !applied_gaps.is_empty() {
        return Err(StudioError::new(
            "AUTOPILOT_ANSWERS_UNAPPLIED",
            applied_gaps.join("；"),
            "applied_at 只是声明；在 applied_note 中给出当前通过复验的 artifact:<id> 或 case:<id> 依据",
        ));
    }
    let removed = scope_removed_without_basis(workspace, task);
    if !removed.is_empty() {
        return Err(StudioError::new(
            "AUTOPILOT_SCOPE_SHRUNK",
            removed.join("、"),
            "恢复缺失的验收承诺，或用 basis 引用明确同意该项变更的人类决定",
        ));
    }
    let gaps = crate::workflow_commitment::gaps_with_checks(checks, task);
    if !gaps.is_empty() {
        return Err(StudioError::new(
            "AUTOPILOT_COMMITMENT_UNVERIFIED",
            gaps.join("；"),
            "功能清单中的本期功能引用了不存在的页面；补齐实现或取得用户认可的范围变更依据",
        ));
    }
    // R4 / 评审 B：只有新产品、重大需求或跨模块变更才要求独立评审；
    // 普通局部修改不免除报告、承诺、复验与人工签收等其余门禁。

    if policy.required {
        crate::workflow_review::gate_with_checks(checks, task, &report_text)?;
    }
    Ok(())
}

/// 已完成任务的追加完成问题：与 task_resume 的 completion_issues 同一口径。
pub fn completion_issues(workspace: &Workspace, task: &Task) -> Vec<String> {
    if task.status != TaskStatus::Completed {
        return Vec::new();
    }
    finish_gates(workspace, task)
        .err()
        .map(|error| error.to_string())
        .into_iter()
        .collect()
}

/// task_resume 的可读自主交付视图：报告状态与本轮相关/待核实答案卡。
pub fn resume_view(workspace: &Workspace, task: &Task) -> Option<serde_json::Value> {
    let policy = crate::review_policy::for_task(workspace, task)
        .ok()?
        .status(workspace, task)
        .ok()?;
    let state = crate::workflow_report::state_with_policy(workspace, task, &policy);
    project_view(workspace, task, &policy, &state)
}

pub(crate) fn project_view(
    workspace: &Workspace,
    task: &Task,
    policy: &serde_json::Value,
    state: &str,
) -> Option<serde_json::Value> {
    if !task.contract.autopilot {
        return None;
    }
    let run_id = run_id_of(task);
    let path = crate::doc::run_report::run_report_path(workspace, run_id);
    let report = if !workspace.exists(&path).unwrap_or(false) {
        "missing"
    } else {
        match workspace.read(&path) {
            Ok(text)
                if crate::doc::run_report::validate_run_report_for(
                    &text,
                    run_id,
                    Some(&task.id),
                )
                .is_empty() =>
            {
                "ok"
            }
            _ => "invalid",
        }
    };
    let (blocking, unverified) = pending_answer_scope(workspace, task).unwrap_or_default();
    Some(serde_json::json!({
        "run_id": run_id,
        "state":state,
        "report": report,
        "report_path": path,
        "pending_answers": blocking,
        "unverified_answers": unverified,
        "applied_answer_gaps": crate::workflow_report::applied_answer_gaps(workspace, task),
        "scope_removed_without_basis": scope_removed_without_basis(workspace, task),
        "commitment_gaps": commitment_gaps(workspace, task),
        "review": crate::workflow_review::view(workspace, task),
        "review_policy": policy,
        "correction_states": crate::memory::correction_states(workspace),
    }))
}
