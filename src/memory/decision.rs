//! v5.1 WP1：决策分级协议与决策卡数据（L1 自决并记录 / L2 推荐先行 / L3 阻塞停靠）。

use super::{KnowledgeRecord, RecordStatus, prepare_records_with_guards, records};
use crate::{
    contracts::{StudioError, StudioResult, digest},
    workspace::Workspace,
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum DecisionLevel {
    L1,
    L2,
    L3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DecisionCardStatus {
    Open,
    Logged,
    Answered,
    Superseded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionOption {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionImpactScope {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
}

impl DecisionImpactScope {
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty() && self.sections.is_empty() && self.rules.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionCard {
    pub level: DecisionLevel,
    pub question: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<DecisionOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rationale: String,
    #[serde(default, skip_serializing_if = "DecisionImpactScope::is_empty")]
    pub impact_scope: DecisionImpactScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proceeded_with: Option<String>,
    #[serde(default)]
    pub blocking: bool,
    pub status: DecisionCardStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<u64>,
    /// v5.2 R3：AI 已按人类答案返工（或恢复阻塞分支）后回写的时间戳（毫秒）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_at: Option<u64>,
    /// v5.2 R3：回写时说明改了哪些页面 / 章节 / 规则（≤500 字）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_note: Option<String>,
}

impl DecisionCard {
    /// L1 / L2 已作答且选择与 `proceeded_with` 不一致：人类改选，需按影响范围返工。
    /// v5.2 DSH-02：无选项 L1 的 `accept` 是「认可」而非改选，不得判为 diverged。
    pub fn diverged_from_proceeded(&self) -> bool {
        if self.status != DecisionCardStatus::Answered {
            return false;
        }
        let optionless_l1_accept = self.level == DecisionLevel::L1
            && self.options.is_empty()
            && self.answer.as_deref() == Some("accept");
        if optionless_l1_accept {
            return false;
        }
        matches!(self.level, DecisionLevel::L1 | DecisionLevel::L2)
            && self.answer.as_deref() != self.proceeded_with.as_deref()
    }

    /// v5.2 R3：人类已作答但 AI 尚未回写 applied_at 的卡需要本轮处理。
    pub fn needs_apply(&self) -> bool {
        self.status == DecisionCardStatus::Answered
            && self.applied_at.is_none()
            && (self.level == DecisionLevel::L3 || self.diverged_from_proceeded())
    }
}

fn invalid(id: &str, message: impl Into<String>) -> StudioError {
    StudioError::new(
        "INVALID_DECISION_CARD",
        format!("{id}：{}", message.into()),
        "按决策分级硬约束补齐 level / question / options / recommended / proceeded_with / blocking 与 status",
    )
}

fn answer_guard(id: &str, message: &str) -> StudioError {
    StudioError::new(
        "DECISION_ANSWER_REQUIRES_HUMAN",
        format!("{id}：{message}"),
        "人类作答只能来自工作台；AI 写卡时 status 不能是 answered，也不能写 answer / answer_note / answered_by / answered_at",
    )
}

/// 通用结构校验 + Agent 写路径防伪校验。`existing` 是磁盘上的旧记录（若有）。
pub(crate) fn validate_decision_card(
    record: &KnowledgeRecord,
    existing: Option<&KnowledgeRecord>,
    enforce_upsert_guards: bool,
) -> StudioResult<()> {
    let prev = existing.and_then(|item| item.decision_card.as_ref());
    let Some(card) = record.decision_card.as_ref() else {
        if enforce_upsert_guards
            && prev.is_some_and(|before| before.answered_by.as_deref() == Some("human"))
        {
            return Err(answer_guard(&record.id, "已由人类作答的决策卡不能整体删除"));
        }
        return Ok(());
    };
    let id = record.id.as_str();
    if card.question.trim().is_empty() || card.question.chars().count() > 500 {
        return Err(invalid(id, "question 必须非空且不超过 500 字符"));
    }
    if card.rationale.trim().is_empty() {
        return Err(invalid(id, "rationale 必须非空"));
    }
    let mut ids = BTreeSet::new();
    for option in &card.options {
        let option_id = option.id.trim();
        if option_id.is_empty()
            || option_id.chars().count() > 32
            || option_id == "custom"
            || !ids.insert(option_id.to_owned())
        {
            return Err(invalid(
                id,
                "option.id 必须非空、≤32 字符、不能是 custom，且选项内不重复",
            ));
        }
        if option.label.trim().is_empty() {
            return Err(invalid(id, "option.label 必须非空"));
        }
    }
    if let Some(recommended) = card.recommended.as_deref()
        && !ids.contains(recommended)
    {
        return Err(invalid(id, "recommended 必须命中 options 中某项 id"));
    }
    if let Some(proceeded) = card.proceeded_with.as_deref()
        && !(card.level == DecisionLevel::L1 && card.options.is_empty())
        && !ids.contains(proceeded)
    {
        return Err(invalid(id, "proceeded_with 必须命中 options 中某项 id"));
    }
    if card
        .applied_note
        .as_ref()
        .is_some_and(|note| note.chars().count() > 500)
    {
        return Err(invalid(id, "applied_note 最多 500 字"));
    }
    match card.level {
        DecisionLevel::L3 => {
            if !card.blocking {
                return Err(invalid(id, "L3 必须 blocking:true"));
            }
            if card.proceeded_with.is_some() {
                return Err(invalid(id, "L3 阻塞停靠时 proceeded_with 必须为 null"));
            }
            if card.options.len() < 2 {
                return Err(invalid(id, "L3 至少需要 2 个 options"));
            }
        }
        DecisionLevel::L2 => {
            if card.blocking {
                return Err(invalid(id, "L2 必须 blocking:false"));
            }
            if card.options.len() < 2 {
                return Err(invalid(id, "L2 至少需要 2 个 options"));
            }
            if card.recommended.is_none() {
                return Err(invalid(id, "L2 必须提供 recommended"));
            }
            if card.proceeded_with.is_none() {
                return Err(invalid(id, "L2 必须提供 proceeded_with"));
            }
        }
        DecisionLevel::L1 => {
            if card.blocking {
                return Err(invalid(id, "L1 必须 blocking:false"));
            }
        }
    }
    if enforce_upsert_guards {
        if let Some(before) = prev
            && before.answered_by.as_deref() == Some("human")
        {
            // v5.2 R3：允许在其余字段完全不变的前提下只补 applied_at / applied_note。
            let mut without_applied = card.clone();
            without_applied.applied_at = None;
            without_applied.applied_note = None;
            let mut prior = before.clone();
            prior.applied_at = None;
            prior.applied_note = None;
            let unchanged = without_applied == prior;
            let mut superseded = prior.clone();
            superseded.status = DecisionCardStatus::Superseded;
            if !unchanged && without_applied != superseded {
                return Err(answer_guard(
                    id,
                    "人类已作答的决策卡只能原样保留，或把 status 改为 superseded 且答案与问题不变",
                ));
            }
            return Ok(());
        }
        if card.applied_at.is_some() || card.applied_note.is_some() {
            return Err(invalid(
                id,
                "未作答的决策卡不能写 applied_at / applied_note",
            ));
        }
        if card.status == DecisionCardStatus::Answered
            || card.answer.is_some()
            || card.answer_note.is_some()
            || card.answered_by.is_some()
            || card.answered_at.is_some()
        {
            return Err(answer_guard(
                id,
                "AI 不能写 status=answered 或任何人类作答字段",
            ));
        }
        let allowed = match card.level {
            DecisionLevel::L1 => matches!(
                card.status,
                DecisionCardStatus::Logged | DecisionCardStatus::Superseded
            ),
            DecisionLevel::L2 | DecisionLevel::L3 => matches!(
                card.status,
                DecisionCardStatus::Open | DecisionCardStatus::Superseded
            ),
        };
        if !allowed {
            return Err(invalid(
                id,
                "L1 初始/更新状态只能是 logged 或 superseded；L2/L3 只能是 open 或 superseded",
            ));
        }
    }
    if card.status == DecisionCardStatus::Answered
        && (card
            .answer
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
            || card.answered_by.as_deref() != Some("human"))
    {
        return Err(invalid(
            id,
            "status=answered 时 answer 必须非空且 answered_by 必须是 human",
        ));
    }
    Ok(())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn with_human_note(original: &str, note: Option<&str>, fallback: &str) -> String {
    if let Some(note) = note {
        let line = format!("人工拍板：{note}");
        if original.contains(&line) {
            original.to_owned()
        } else if original.trim().is_empty() {
            line
        } else {
            format!("{}\n{line}", original.trim_end())
        }
    } else if original.trim().is_empty() {
        fallback.to_owned()
    } else {
        original.to_owned()
    }
}

fn apply_answer(updated: &mut KnowledgeRecord, answer: &str, note: Option<&str>, now: u64) {
    if let Some(card) = updated.decision_card.as_mut() {
        card.status = DecisionCardStatus::Answered;
        card.answer = Some(answer.to_owned());
        card.answer_note = note.map(str::to_owned);
        card.answered_by = Some("human".into());
        card.answered_at = Some(now);
        // v5.2 R3：人类改选后需要重新处理，旧的已处理标记清空。
        card.applied_at = None;
        card.applied_note = None;
    }
}

/// Studio 本地同源「调研拍板」：保持原签名 100% 兼容。`decision` 为 accept/supersede/reject 或 answer。
pub fn record_decide(
    root: &std::path::Path,
    id: &str,
    decision: &str,
    rationale: Option<&str>,
) -> StudioResult<serde_json::Value> {
    record_decide_with_answer(root, id, decision, None, rationale)
}

/// 扩展入口：`decision == "answer"` 为结构化人类作答；旧决策词保持原行为并同步回写 decision_card。
pub fn record_decide_with_answer(
    root: &std::path::Path,
    id: &str,
    decision: &str,
    answer: Option<&str>,
    rationale: Option<&str>,
) -> StudioResult<serde_json::Value> {
    record_decide_at_revision(root, id, decision, answer, rationale, None)
}

/// 将人类作答绑定到阅读时的项目修订，避免等待期间的变更被旧答案覆盖。
pub(crate) fn record_decide_at_revision(
    root: &std::path::Path,
    id: &str,
    decision: &str,
    answer: Option<&str>,
    rationale: Option<&str>,
    expected_revision: Option<&str>,
) -> StudioResult<serde_json::Value> {
    let workspace = Workspace::open(root)?;
    let revision = workspace.snapshot()?.revision;
    if expected_revision.is_some_and(|expected| expected != revision) {
        return Err(StudioError::new(
            "REVISION_CONFLICT",
            id,
            "待确认内容已变化，重新阅读后再作答",
        ));
    }
    let inventory = records(&workspace)?;
    let hit = inventory
        .get(id)
        .ok_or_else(|| StudioError::new("RECORD_NOT_FOUND", id, "刷新调研视图后重试"))?;
    let original = hit.record.clone();
    let note = rationale.map(str::trim).filter(|text| !text.is_empty());
    let picked = answer.map(str::trim).filter(|text| !text.is_empty());

    if let Some(card) = original.decision_card.as_ref()
        && card.status == DecisionCardStatus::Answered
        && card.answer_note.as_deref() == note
    {
        let choice = match decision {
            "answer" => picked,
            "accept" if card.options.is_empty() => picked.or(Some("accept")),
            "accept" => picked
                .or(card.recommended.as_deref())
                .or(card.proceeded_with.as_deref()),
            _ => None,
        };
        if choice.is_some() && choice == card.answer.as_deref() {
            return Ok(
                serde_json::json!({"id":id,"status":original.status,"rationale":original.rationale,
                "revision":workspace.snapshot()?.revision,"decision_card":card,"diverged_from_proceeded":card.diverged_from_proceeded(),"replayed":true}),
            );
        }
    }
    if decision == "answer" {
        let card = original.decision_card.clone().ok_or_else(|| {
            StudioError::new(
                "INVALID_INPUT",
                id,
                "这条记录没有结构化决策卡；使用 accept 或 supersede",
            )
        })?;
        let chosen = picked.ok_or_else(|| {
            StudioError::new(
                "INVALID_INPUT",
                id,
                "decision=answer 需要 answer 选项 id 或 custom",
            )
        })?;
        if chosen == "custom" {
            if note.is_none() {
                return Err(StudioError::new(
                    "INVALID_INPUT",
                    id,
                    "自定义方案必须填写 rationale",
                ));
            }
        } else if !card.options.iter().any(|option| option.id == chosen) {
            return Err(StudioError::new(
                "INVALID_INPUT",
                format!("{id}：answer 不在可选方案中"),
                "answer 使用该决策卡选项 id，或 custom 并写 rationale",
            ));
        }
        let mut updated = original.clone();
        let now = now_ms();
        apply_answer(&mut updated, chosen, note, now);
        updated.status = RecordStatus::Accepted;
        let subject = note.unwrap_or(chosen);
        updated.rationale = with_human_note(&original.rationale, Some(subject), "");
        let diverged = updated
            .decision_card
            .as_ref()
            .map(|card| card.diverged_from_proceeded());
        return commit_decided(&workspace, &updated, decision, chosen, diverged, revision);
    }

    let next_status = match decision {
        "accept" => RecordStatus::Accepted,
        "supersede" | "reject" => RecordStatus::Superseded,
        other => {
            return Err(StudioError::new(
                "INVALID_INPUT",
                format!("未知 record_decide 决定 {other}"),
                "decision 使用 accept、supersede、reject 或 answer",
            ));
        }
    };
    if matches!(decision, "supersede" | "reject") && picked.is_some() {
        return Err(StudioError::new(
            "INVALID_INPUT",
            id,
            "supersede / reject 不能带 answer，改用 decision=answer",
        ));
    }
    let mut updated = original.clone();
    updated.status = next_status;
    if let Some(card) = updated.decision_card.as_mut() {
        if decision == "accept" {
            let chosen = if card.options.is_empty() {
                picked
                    .map(str::to_owned)
                    .unwrap_or_else(|| "accept".to_owned())
            } else {
                let chosen = picked
                    .map(str::to_owned)
                    .or_else(|| card.recommended.clone())
                    .or_else(|| card.proceeded_with.clone())
                    .ok_or_else(|| StudioError::new("INVALID_INPUT", id, "请选择一个方案"))?;
                if !card.options.iter().any(|option| option.id == chosen) {
                    return Err(StudioError::new(
                        "INVALID_INPUT",
                        format!("{id}：answer 不在可选方案中"),
                        "answer 使用该决策卡选项 id，或 custom 并写 rationale",
                    ));
                }
                chosen
            };
            apply_answer(&mut updated, &chosen, note, now_ms());
        } else {
            card.status = DecisionCardStatus::Superseded;
        }
    }
    let fallback = if decision == "accept" {
        "工作台人工确认采纳为事实"
    } else {
        "工作台人工标记驳回/替代"
    };
    updated.rationale = with_human_note(&original.rationale, note, fallback);
    commit_decided(
        &workspace,
        &updated,
        decision,
        picked.unwrap_or(""),
        updated
            .decision_card
            .as_ref()
            .map(|c| c.diverged_from_proceeded()),
        revision,
    )
}

fn commit_decided(
    workspace: &Workspace,
    updated: &KnowledgeRecord,
    decision: &str,
    answer: &str,
    diverged: Option<bool>,
    revision: String,
) -> StudioResult<serde_json::Value> {
    let changes = prepare_records_with_guards(workspace, vec![updated.clone()], false)?;
    let operation_id = format!(
        "record-decide-{}",
        &digest(format!("{}:{decision}:{answer}:{revision}", updated.id).as_bytes())[..20]
    );
    let change = crate::contracts::ChangeSet {
        operation_id: operation_id.clone(),
        expected_revision: revision,
        reason: "工作台人工确认调研记录状态与 rationale".into(),
        changes,
    };
    workspace.prepare(&change)?;
    let receipt = workspace.commit(change)?;
    let status = match updated.status {
        RecordStatus::Accepted => "accepted",
        RecordStatus::Superseded => "superseded",
        RecordStatus::Proposed => "proposed",
    };
    let mut result = serde_json::json!({
        "id": updated.id,
        "status": status,
        "rationale": updated.rationale,
        "operation_id": operation_id,
        "revision": receipt.revision,
    });
    if let Some(card) = &updated.decision_card {
        result["decision_card"] = serde_json::to_value(card)?;
        result["diverged_from_proceeded"] = serde_json::json!(diverged.unwrap_or(false));
    }
    Ok(result)
}
