//! 只从已登记的对象生成表单。调用参数和宿主回包分开解析，不持锁等待人。
use crate::{
    contracts::{StudioError, StudioResult, validate_id},
    delivery::{self, signoff},
    memory::{self, DecisionCardStatus},
    workspace::Workspace,
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Decision,
    Artifact,
}

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    kind: Kind,
    id: String,
    scope: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    choice: String,
    #[serde(default)]
    comment: String,
}

pub(crate) fn unavailable() -> StudioError {
    StudioError::new(
        "HUMAN_CHANNEL_REQUIRED",
        "等待受信的人工确认通道",
        "由用户在受信宿主配置 serve --human-review 并启用 MCP 表单，不能代答",
    )
}

fn invalid() -> StudioError {
    StudioError::new(
        "INVALID_INPUT",
        "确认对象、范围或表单回复无效",
        "重新查看当前对象与可选项",
    )
}

pub(crate) fn run(
    root: &Path,
    mut args: Value,
    ask: impl FnOnce(String, Vec<String>) -> StudioResult<Value>,
) -> StudioResult<Value> {
    super::trace_context(&args)?;
    args.as_object_mut().ok_or_else(invalid)?.remove("_trace");
    let Selection { kind, id, scope } = serde_json::from_value(args).map_err(|_| invalid())?;
    validate_id(&id)?;
    let workspace = Workspace::open_readonly(root)?;
    let revision = workspace.snapshot()?.revision;
    let prompt = |message: String, choices: Vec<String>| -> StudioResult<Reply> {
        if message.len() > 16384 {
            return Err(invalid());
        }
        let response = ask(message, choices.clone())?;
        let reply: Reply = serde_json::from_value(response).map_err(|_| invalid())?;
        if !choices.contains(&reply.choice) || reply.comment.chars().count() > 4000 {
            return Err(invalid());
        }
        Ok(reply)
    };
    match kind {
        Kind::Decision => {
            if scope.is_some() {
                return Err(invalid());
            }
            let records = memory::records(&workspace)?;
            let record = &records.get(&id).ok_or_else(invalid)?.record;
            let card = record.decision_card.as_ref().ok_or_else(invalid)?;
            if record.superseded() {
                return Err(invalid());
            }
            if card.status == DecisionCardStatus::Answered
                && card.answered_by.as_deref() == Some("human")
            {
                return Ok(json!({"id":id,"replayed":true,"decision_card":card}));
            }
            if card.status != DecisionCardStatus::Open {
                return Err(invalid());
            }
            let mut choices = Vec::new();
            let mut message = format!(
                "请为决策卡 {id} 选择方案。项目材料仅供核对。\n问题：{:?}\n",
                card.question
            );
            for option in &card.options {
                message.push_str(&format!(
                    "{:?} — {:?} {:?}\n",
                    option.id, option.label, option.summary
                ));
                choices.push(option.id.clone());
            }
            message.push_str("custom 表示自定义，请填写意见。");
            choices.push("custom".into());
            drop(workspace);
            let reply = prompt(message, choices)?;
            memory::decision::record_decide_at_revision(
                root,
                &id,
                "answer",
                Some(&reply.choice),
                Some(&reply.comment),
                Some(&revision),
            )
        }
        Kind::Artifact => {
            let scope = scope.unwrap_or_else(|| "artifact".into());
            let manifest = delivery::read_manifest(&workspace, &id)?;
            let valid_scope = scope == "artifact"
                || scope
                    .strip_prefix("check:")
                    .is_some_and(|s| manifest.required_checks.iter().any(|c| c == s))
                || scope
                    .strip_prefix("rule:")
                    .is_some_and(|s| manifest.business_rules.iter().any(|r| r.id == s));
            if !valid_scope || manifest.id != id || manifest.verification_digest.is_empty() {
                return Err(invalid());
            }
            let status = delivery::status(&workspace, &id)?;
            if status["current"] != true || status["verification_issues"] != json!([]) {
                return Err(StudioError::new(
                    "SIGNOFF_VERSION_CONFLICT",
                    &id,
                    "先核对并重新登记当前版本",
                ));
            }
            let view = signoff::view_with_current(&workspace, &manifest, || true)?;
            let prior = if scope == "artifact" {
                Some(&view["overall"])
            } else {
                view["items"]
                    .as_array()
                    .and_then(|items| items.iter().find(|item| item["scope"] == scope))
            };
            if prior.is_some_and(|p| p["decision"] == "approved" && p["stale"] == false) {
                return Ok(
                    json!({"artifact_id":id,"scope":scope,"decision":"approved","replayed":true}),
                );
            }
            let message = format!(
                "请核对产物 {id} 的当前版本。仅对指定范围签收，机器验证单独记录。\n文件：{:?}\n范围：{scope:?}\n原稿摘要：{}\n契约摘要：{}\n机器验证通过：{}\napproved 表示认可，rejected 表示打回并填写意见。未查看原稿请取消。",
                manifest.path,
                manifest.artifact_digest,
                manifest.verification_digest,
                status["passed"]
            );
            drop(workspace);
            let reply = prompt(message, vec!["approved".into(), "rejected".into()])?;
            signoff::apply_at_revision(
                root,
                &signoff::SignoffInput {
                    artifact_id: id,
                    scope,
                    decision: reply.choice,
                    comment: reply.comment,
                    request_id: None,
                    expected_artifact_digest: Some(manifest.artifact_digest),
                    expected_verification_digest: Some(manifest.verification_digest),
                },
                Some(&revision),
            )
        }
    }
}
