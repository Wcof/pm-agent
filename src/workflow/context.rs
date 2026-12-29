//! 任务接续与兼容入口。来源、选择及版本分别保存，资料中的文字不作为授权。
use super::*;
use serde_json::{Value, json};

// Rust 调用方保留完整接续结果。CLI 与 MCP 只请求写入回执，无需构建随后丢弃的视图。
pub fn checkpoint(
    workspace: &Workspace,
    id: &str,
    expected_revision: u64,
    stage: Stage,
    result: StageResult,
    operation_id: &str,
) -> StudioResult<Value> {
    save_checkpoint(
        workspace,
        id,
        expected_revision,
        stage,
        result,
        operation_id,
    )?;
    resume(workspace, id)
}

pub fn revise(
    workspace: &Workspace,
    id: &str,
    expected_revision: u64,
    contract: TaskContract,
    basis: Option<&str>,
    operation_id: &str,
) -> StudioResult<Value> {
    save_revision(
        workspace,
        id,
        expected_revision,
        contract,
        basis,
        operation_id,
    )?;
    resume(workspace, id)
}

pub fn set_status(
    workspace: &Workspace,
    id: &str,
    expected_revision: u64,
    status: TaskStatus,
    reason: String,
    operation_id: &str,
) -> StudioResult<Value> {
    save_status(
        workspace,
        id,
        expected_revision,
        status,
        reason,
        operation_id,
    )?;
    resume(workspace, id)
}

// 保留正式输入的全量摘要做失效校验。检索仅从主动引用出发，不能把传递来源
// 当成点名查询，否则换会话后会引入同一份会议材料里的无关决定。
pub(super) fn retrieval_seeds(
    task: &Task,
    inventory: &BTreeMap<String, memory::ContextHit>,
) -> Vec<String> {
    let mut seeds: BTreeSet<_> = task.contract.context_refs.iter().collect();
    for result in task.results.values() {
        seeds.extend(&result.source_refs);
        seeds.extend(
            result
                .acceptance
                .iter()
                .flat_map(|a| &a.evidence_refs)
                .chain(result.activities.iter().flat_map(|a| &a.evidence_refs))
                .filter(|id| task.inputs.contains_key(*id)),
        );
    }
    // 旧任务和综合材料可能仅留有输入摘要。保留所有非派生的入口，不重写任务。
    let inherited: BTreeSet<_> = task
        .inputs
        .keys()
        .filter_map(|id| inventory.get(id))
        .flat_map(|hit| hit.record.dependencies())
        .collect();
    seeds.extend(task.inputs.keys().filter(|id| !inherited.contains(id)));
    seeds.into_iter().cloned().collect()
}

// 仅识别模板中的独立功能编号。排除项、例子也可能点名，不能推断为已承诺。
fn feature_ids(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
        .filter_map(|word| {
            let number = word.trim_end_matches('.').strip_prefix(['F', 'f'])?;
            number
                .split('.')
                .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                .then(|| format!("F{number}"))
        })
}

#[derive(Serialize, Default)]
struct SourceTrace {
    feature_ids_to_review: Vec<String>,
    rule_links: Vec<Value>,
}

/// 只读导航。没有直接关联时，仍保留来源，供宿主逐条核对未编号的约束。
#[derive(Serialize, Default)]
pub(super) struct RequestTrace<'a> {
    sources: BTreeMap<&'a str, SourceTrace>,
    #[serde(skip)]
    decisions: BTreeMap<&'a str, BTreeSet<&'a str>>,
    truncated: bool,
}

impl<'a> RequestTrace<'a> {
    pub(super) fn new(
        contract: &'a TaskContract,
        records: &'a BTreeMap<String, memory::ContextHit>,
    ) -> Self {
        let mut trace = Self::default();
        if contract.context_refs.is_empty() {
            return trace;
        }
        let hidden = memory::retrieval::historical(records, &memory::invalidated(records));
        let named = std::iter::once(&contract.goal)
            .chain(&contract.acceptance)
            .flat_map(|line| feature_ids(line))
            .collect::<BTreeSet<_>>();
        for id in &contract.context_refs {
            if hidden.contains(id) {
                continue;
            }
            for source in memory::retrieval::request_refs(records, id) {
                let Some(hit) = records.get(source) else {
                    continue;
                };
                if hidden.contains(source)
                    || hit.record.kind != memory::RecordKind::Source
                    || !hit.record.source.as_ref().is_some_and(|s| {
                        s.kind == memory::SourceKind::UserStatement
                            && s.access_status == memory::AccessStatus::Obtained
                    })
                {
                    continue;
                }
                if !trace.sources.contains_key(source.as_str()) {
                    if trace.sources.len() == 20 {
                        trace.truncated = true;
                        continue;
                    }
                    trace.add_source(source, &hit.record.body, &named);
                }
                if source != id {
                    trace.decisions.entry(id).or_default().insert(source);
                }
            }
        }
        trace
    }

    fn add_source(&mut self, id: &'a str, body: &str, named: &BTreeSet<String>) {
        let entry = self.sources.entry(id).or_default();
        for feature in feature_ids(body) {
            if named.contains(&feature) || entry.feature_ids_to_review.contains(&feature) {
                continue;
            }
            if entry.feature_ids_to_review.len() == 16 || feature.len() > 128 {
                self.truncated = true;
                break;
            }
            entry.feature_ids_to_review.push(feature);
        }
    }

    // 只展示登记中的正反例和整件产物实测状态，单条用例的执行结果须另查报告。
    pub(super) fn link(
        &mut self,
        artifact: &str,
        status: Value,
        rules: Vec<crate::delivery::verification::BusinessRule>,
    ) -> Value {
        let state = if status["current"] != true {
            "stale"
        } else if status["passed"] == true {
            "verified"
        } else {
            "pending"
        };
        for rule in rules {
            for id in rule.source_refs.iter().collect::<BTreeSet<_>>() {
                let direct = std::iter::once(id.as_str());
                let indirect = self
                    .decisions
                    .get(id.as_str())
                    .into_iter()
                    .flatten()
                    .copied();
                for source in direct.chain(indirect) {
                    let Some(entry) = self.sources.get_mut(source) else {
                        continue;
                    };
                    if entry.rule_links.len() == 16 {
                        self.truncated = true;
                        continue;
                    }
                    let mut link = json!({"artifact_id":artifact, "rule_id":rule.id,
                    "success_case":rule.success_case,"failure_case":rule.failure_case,"artifact_state":state});
                    if source != id {
                        link["via_decision"] = json!(id);
                    }
                    entry.rule_links.push(link);
                }
            }
        }
        status
    }
}

pub(crate) fn source_basis(hit: &memory::ContextHit, stale: bool) -> Value {
    use memory::{AccessStatus, RecordKind, SourceKind};
    let r = &hit.record;
    let card = r.decision_card.as_ref();
    let state = if r.superseded() {
        "superseded"
    } else if stale {
        "stale"
    } else if memory::retrieval::history(r) {
        "history"
    } else if card.is_some_and(|c| {
        c.status == memory::decision::DecisionCardStatus::Answered
            && c.answered_by.as_deref() == Some("human")
            && c.answer.is_some()
    }) {
        "confirmed"
    } else if let Some(source) = &r.source {
        if source.access_status != AccessStatus::Obtained {
            "unknown"
        } else if source.kind == SourceKind::ModelInference {
            "inferred"
        } else {
            "observed"
        }
    } else {
        match r.kind {
            RecordKind::Assumption => "inferred",
            RecordKind::Observation => "observed",
            _ => "unknown",
        }
    };
    json!({"state":state,"digest":hit.digest,"path":hit.path,"source":r.source,"relations":r.relations,"refs":r.source_refs,"scope":card.map(|c|&c.impact_scope),"answer":card.and_then(|c|c.answer.as_ref()),"answer_note":card.and_then(|c|c.answer_note.as_ref())})
}

pub(super) fn basis(
    task: &Task,
    records: &BTreeMap<String, memory::ContextHit>,
) -> BTreeMap<String, Value> {
    let stale = memory::invalidated(records);
    records
        .iter()
        .filter(|(id, h)| {
            task.inputs.contains_key(*id)
                || task.contract.context_refs.contains(*id)
                || h.record
                    .decision_card
                    .as_ref()
                    .is_some_and(|card| crate::review_policy::related(task, id, card))
        })
        .map(|(id, h)| (id.clone(), source_basis(h, stale.contains(id.as_str()))))
        .collect()
}

/// 检索历史不受影响。新建、修订与阶段回写不得把旧决定重新绑定成有效输入。
pub(super) fn task_inputs(
    inventory: &BTreeMap<String, memory::ContextHit>,
    references: &[String],
) -> StudioResult<BTreeMap<String, String>> {
    let inputs = memory::dependency_digests(inventory, references)?;
    if let Some(id) = inputs.keys().find(|id| inventory[*id].record.superseded()) {
        return Err(StudioError::new(
            "STALE_INPUT",
            id,
            "用 context_search 查询旧编号，核实现行决定并更新引用及其衍生依据",
        ));
    }
    Ok(inputs)
}

pub(crate) fn start_context(
    workspace: &Workspace,
    contract: &TaskContract,
    inventory: &BTreeMap<String, memory::ContextHit>,
) -> StudioResult<(memory::ContextBundle, Vec<String>)> {
    let context = memory::retrieval::from_records(
        workspace,
        inventory,
        &contract.goal,
        20,
        20000,
        &contract.context_refs,
        false,
    )?;
    // 检索与阅读都不构成依赖。阶段实际采用的来源由 checkpoint 另行登记。
    let mut hits = contract.context_refs.clone();
    hits.sort();
    hits.dedup();
    Ok((context, hits))
}

pub(super) fn next_action(task: &Task, stale: bool) -> serde_json::Value {
    let terminal = matches!(task.status, TaskStatus::Completed | TaskStatus::Cancelled);
    let stage = if stale && !terminal {
        Stage::Context
    } else {
        task.stage
    };
    let instruction = match stage {
        Stage::Context => "检索内部知识，读取当前决定和原始资料，再提交上下文检查点。",
        Stage::Knowledge => match task.contract.strategy {
            Strategy::ModelFirst => {
                "先展开角色、实体、流程、状态与异常，再实际研究相似产品；视觉借鉴须查看界面。新设计读取 prototype-plan 的 design-reuse.md，自主选择主体系和真实资产。model_first 只改变顺序；网络不可用时用 bundled 记录确切来源、摘要和限制。"
            }
            Strategy::SearchFirst => {
                "从内部知识缺口生成检索问题，实际获取外部资料与相关界面，再补全领域结构。新设计读取 prototype-plan 的 design-reuse.md，比较任务适用性与真实资产。记录实际来源和失败；网络不可用时用 bundled 继续不依赖实时事实的设计。"
            }
        },
        Stage::Synthesis => {
            if task.contract.interaction == Interaction::Discuss {
                "给出已展开的业务结构、建议和理由，与用户讨论项目差异，记录决定与未决问题。"
            } else {
                "在任务授权内自主综合，保存默认假设、研究观察与采用取舍；设计任务还记录主体系和实际资产。提交本阶段后再批量制作，不能绕过 Studio 记录宣称交付。"
            }
        }
        Stage::Delivery => {
            "对照用户原话和 delivery_status 核实全部交付。原型统一使用内置画布，按 prototype-plan 的 canvas.md 核对单页、总览和交互，接续时用 design_snapshot 查看待处理反馈。原型先用代表数据检验首屏能否支持核心决定，复用已选组件与 Token，观察并修正后扩展。登记产物与输入摘要，独立推进未阻塞项。"
        }
        Stage::Validation => {
            "按 verification_cases 核对实际结果与证据，原型执行完整旅程、跨页状态及异常；visual_reviews 绑定截图、页面状态、视口和设计依据，记录具体观察与未解决问题。画布和 HTML 分别复审，几何检查不代替视觉。"
        }
        Stage::Finish => "调用 task_finish 核对完成条件并保存接续摘要。",
    };
    let methods = match stage {
        Stage::Context => vec!["context-intake"],
        Stage::Knowledge => vec!["knowledge-expansion", "market-research"],
        Stage::Synthesis => vec!["assumption-review"],
        Stage::Delivery => vec!["spec-plan", "prototype-plan"],
        Stage::Validation => vec!["spec-plan", "prototype-plan", "implementation-alignment"],
        Stage::Finish => vec!["handoff"],
    };
    let condition = match task.status {
        TaskStatus::Cancelled => "任务已取消。继续工作时用 parent_id 创建关联任务。",
        TaskStatus::Completed if stale => {
            "历史任务已完成，当前依据或交付验证已失效。核对 invalidated_inputs 与 completion_issues，使用 parent_id 创建关联任务并重新验证。"
        }
        TaskStatus::Completed => "任务已完成。新需求使用 parent_id 创建关联任务。",
        _ if task.revision >= task.contract.max_steps => {
            "步数预算已用尽，可通过 task_status 取消或创建关联任务。"
        }
        _ if stale => "先调用 task_revise，重新建立上下文。",
        TaskStatus::Running => "提交当前阶段的真实结果。",
        _ => "解决等待或失败原因后，通过 task_status 恢复 running。",
    };
    let active =
        task.status == TaskStatus::Running && !stale && task.revision < task.contract.max_steps;
    serde_json::json!({
        "stage":stage,"instruction":if active { instruction } else { condition },
        "strategy":task.contract.strategy,"scope":task.contract.scope,"stale":stale,
        "task_revision":task.revision,"inputs":task.inputs,"methods":if terminal { vec![] } else { methods },
        "capabilities":match (active,stage) {
            (true,Stage::Knowledge) => vec!["search"], (true,Stage::Validation) => vec!["browser","code"], _ => vec![]
        },
        "resume_condition":condition,"terminal":terminal,
        "result_schema":{"summary":"实际结果","source_refs":"已记录来源 ID","assessment":"synthesis 阶段必须填写结构化综合结果","acceptance":"逐条契约验收及 evidence_refs","evidence":"实际执行证据","unresolved":"仍未解决的阻塞问题"}
    })
}
