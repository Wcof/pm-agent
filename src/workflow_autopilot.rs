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
    let haystack = [
        task.contract.goal.as_str(),
        &task.contract.artifacts.join(" "),
        &task.contract.acceptance.join(" "),
    ]
    .join(" ");
    let mut blocking = Vec::new();
    let mut unverified = Vec::new();
    for (id, hit) in &inventory {
        let Some(card) = &hit.record.decision_card else {
            continue;
        };
        if !card.needs_apply() {
            continue;
        }
        let related = task.contract.context_refs.iter().any(|item| item == id)
            || card
                .impact_scope
                .pages
                .iter()
                .chain(card.impact_scope.sections.iter())
                .chain(card.impact_scope.rules.iter())
                .any(|scope| !scope.is_empty() && haystack.contains(scope.as_str()));
        if related {
            blocking.push(id.clone());
        } else {
            unverified.push(id.clone());
        }
    }
    Ok((blocking, unverified))
}

/// v5.2 DSH-05c / P0-2：初始契约的承诺项被 task_revise 删去且无用户认可依据。
pub fn scope_removed_without_basis(workspace: &Workspace, task: &Task) -> Vec<String> {
    crate::workflow_commitment::scope_removed_without_basis(workspace, task)
}

/// v5.2 DSH-05c / P0-2：功能清单中本轮本期功能的承诺缺口。
pub fn commitment_gaps(workspace: &Workspace, task: &Task) -> Vec<String> {
    crate::workflow_commitment::commitment_gaps(workspace, task)
}

/// 自主交付收尾关卡。普通任务（autopilot=false）与旧任务保持原行为。
pub fn finish_gates(workspace: &Workspace, task: &Task) -> StudioResult<()> {
    if !task.contract.autopilot {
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
    issues.extend(crate::workflow_report::validate_references(
        workspace,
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
    let applied_gaps = crate::workflow_report::applied_answer_gaps(workspace, task);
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
            "初始契约的承诺项被 task_revise 删去，且没有带依据（basis）的 revise 记录；已承诺项不能静默移出本期",
        ));
    }
    let gaps = commitment_gaps(workspace, task);
    if !gaps.is_empty() {
        return Err(StudioError::new(
            "AUTOPILOT_COMMITMENT_UNVERIFIED",
            gaps.join("；"),
            "功能清单中的本期功能引用了不存在的页面；补齐实现或取得用户认可的范围变更依据",
        ));
    }
    // v5.2 DSH-06：06 起强制核对本轮有效评审与重大问题的作者处置。
    crate::workflow_review::gate(workspace, task, &report_text)?;
    Ok(())
}

/// 已完成任务的追加完成问题：与 task_resume 的 completion_issues 同一口径。
pub fn completion_issues(workspace: &Workspace, task: &Task) -> Vec<String> {
    if !task.contract.autopilot || task.status != TaskStatus::Completed {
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
        "state": crate::workflow_report::finishing_state(workspace, task),
        "report": report,
        "report_path": path,
        "pending_answers": blocking,
        "unverified_answers": unverified,
        "applied_answer_gaps": crate::workflow_report::applied_answer_gaps(workspace, task),
        "scope_removed_without_basis": scope_removed_without_basis(workspace, task),
        "commitment_gaps": commitment_gaps(workspace, task),
        "review": crate::workflow_review::view(workspace, task),
        "correction_states": crate::memory::correction_states(workspace),
    }))
}
