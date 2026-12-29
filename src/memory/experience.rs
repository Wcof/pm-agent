//! 个人经验沉淀采用两个独立工作区提交，项目记录保留可重试的状态。

use crate::{
    contracts::{
        ChangeSet, CommitReceipt, FileChange, StudioError, StudioResult, digest, validate_id,
    },
    memory::{
        self, AccessStatus, KnowledgeRecord, RecordKind, RecordStatus, SourceKind, SourceMetadata,
    },
    workspace::{
        GateMode, ProjectConfig, ProjectMode, Workspace,
        personal::{self, Binding},
    },
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExperienceInput {
    pub id: String,
    pub personal_root: usize,
    pub source_refs: Vec<String>,
    pub title: String,
    pub body: String,
    pub authorization_ref: String,
    pub captured_at: String,
    pub initialize_target: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportPlan {
    schema_version: u32,
    id: String,
    binding: String,
    token: String,
    inputs: BTreeMap<String, String>,
    target_revision: Option<String>,
    initialize_target: bool,
    records: Vec<KnowledgeRecord>,
    target_change: Option<ChangeSet>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SharedExport {
    schema_version: u32,
    kind: String,
    id: String,
    token: String,
    receipt: Option<SharedReceipt>,
}

// 不复制目标路径、文件清单、定位、授权和变更内容。
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SharedReceipt {
    operation_id: String,
    revision: String,
}

pub(super) fn is_receipt(value: &Value) -> bool {
    let valid_digest = |v: &str| v.len() == 64 && v.bytes().all(|c| c.is_ascii_hexdigit());
    serde_json::from_value::<SharedExport>(value.clone()).is_ok_and(|r| {
        r.schema_version == 2
            && r.kind == "experience"
            && validate_id(&r.id).is_ok()
            && valid_digest(&r.token)
            && r.receipt.is_none_or(|receipt| {
                valid_digest(&receipt.revision)
                    && receipt.operation_id == format!("export-{}", &r.token[..24])
            })
    })
}

fn destination(binding: &Binding, initialize: bool) -> StudioResult<()> {
    if !binding.rights.export || (initialize && !binding.rights.initialize) || !binding.current() {
        return Err(personal::denied());
    }
    Ok(())
}
fn target_error(e: StudioError) -> StudioError {
    StudioError::new(
        &e.code,
        "目标库未能完成本次操作",
        "在本机核对目标身份、版本、冲突与授权后重试",
    )
}
fn private_name(token: &str) -> String {
    format!("export-{token}.json")
}
fn shared_path(ws: &Workspace, id: &str) -> String {
    ws.data_path(&format!("exports/{id}.json"))
}

pub fn prepare(
    workspace: &Workspace,
    input: ExperienceInput,
    operation: &str,
) -> StudioResult<Value> {
    validate_id(&input.id)?;
    if input.source_refs.is_empty()
        || input.body.trim().is_empty()
        || input.title.trim().is_empty()
        || input.captured_at.trim().is_empty()
    {
        return Err(StudioError::new(
            "INVALID_EXPERIENCE",
            &input.id,
            "提供经验正文、来源与日期",
        ));
    }
    let dir = personal::store(workspace.root(), false)?.ok_or_else(personal::denied)?;
    let _lease = personal::local_lock(&dir)?;
    let bindings = personal::bindings(workspace.root())?;
    let binding = bindings
        .get(input.personal_root)
        .ok_or_else(personal::denied)?;
    destination(binding, input.initialize_target)?;
    let inventory = memory::records(workspace)?;
    if !inventory
        .get(&input.authorization_ref)
        .is_some_and(|hit| memory::authorization_basis(&hit.record))
    {
        return Err(StudioError::new(
            "DECISION_BASIS_REQUIRED",
            &input.authorization_ref,
            "关联用户沉淀意图或已配置项目规则",
        ));
    }
    let mut ids = input.source_refs.clone();
    ids.push(input.authorization_ref.clone());
    let inputs = memory::dependency_digests(&inventory, &ids)?;
    memory::provenance::ensure(workspace, &inventory, &inputs)?;
    for id in inputs.keys() {
        let hit = &inventory[id];
        if hit.record.status == RecordStatus::Superseded
            || id.starts_with("source-version-")
            || hit
                .record
                .source
                .as_ref()
                .is_some_and(|source| source.access_status != AccessStatus::Obtained)
        {
            return Err(StudioError::new(
                "UNVERIFIED_SOURCE",
                id,
                "只使用可分享、可核实的现行依据",
            ));
        }
    }
    // 先核对项目授权和来源，再接触指定目标。读取目标状态不应恢复尚未完成的写入。
    let target_revision = if configured(binding)? {
        Some(
            Workspace::open_readonly(&binding.directory)
                .and_then(|ws| ws.snapshot())
                .map_err(target_error)?
                .revision,
        )
    } else {
        None
    };
    let token = digest(&serde_json::to_vec(&(
        operation,
        &binding.key,
        &inputs,
        &input,
        &target_revision,
    ))?);
    let mut records = Vec::new();
    let mut source_refs = Vec::new();
    for id in input.source_refs {
        let hit = inventory
            .get(&id)
            .ok_or_else(|| StudioError::new("BROKEN_REFERENCE", &id, "读取现有知识记录"))?;
        let source_id = format!(
            "snapshot-{}",
            &digest(format!("{}:{}:{}", workspace.config().id, id, hit.digest).as_bytes())[..24]
        );
        source_refs.push(source_id.clone());
        records.push(KnowledgeRecord {
            schema_version: 1,
            id: source_id,
            title: hit.record.title.clone(),
            kind: RecordKind::Source,
            status: RecordStatus::Proposed,
            source_refs: vec![],
            relations: vec![],
            rationale: "项目知识的来源快照".into(),
            revisit_when: None,
            source: Some(SourceMetadata {
                kind: SourceKind::ProjectDocument,
                locator: format!("project:{}#{}@{}", workspace.config().id, id, hit.digest),
                captured_at: input.captured_at.clone(),
                published_at: None,
                access_status: AccessStatus::Obtained,
            }),
            body: memory::serialize_record(&hit.record)?,
            domain: None,
            assets: Vec::new(),
            template: None,
            decision_card: None,
        });
    }
    records.push(KnowledgeRecord {
        schema_version: 1,
        id: input.id.clone(),
        title: input.title,
        kind: RecordKind::Concept,
        status: RecordStatus::Proposed,
        source_refs,
        relations: vec![],
        rationale: format!("依据 {} 沉淀", input.authorization_ref),
        revisit_when: None,
        source: None,
        body: input.body,
        domain: None,
        assets: Vec::new(),
        template: None,
        decision_card: None,
    });
    let path = workspace.data_path(&format!("exports/{}.json", input.id));
    if workspace.exists(&path)? {
        return Err(StudioError::new(
            "EXPORT_EXISTS",
            input.id,
            "使用 experience_apply 继续已有沉淀，新的经验使用新 ID",
        ));
    }
    let plan = ExportPlan {
        schema_version: 2,
        id: input.id.clone(),
        binding: binding.key.clone(),
        inputs,
        token: token.clone(),
        target_revision,
        initialize_target: input.initialize_target,
        records,
        target_change: None,
    };
    personal::save_private(&dir, &private_name(&token), &plan)?;
    let shared = SharedExport {
        schema_version: 2,
        kind: "experience".into(),
        token,
        id: input.id,
        receipt: None,
    };
    save_plan(workspace, &shared, operation)?;
    Ok(serde_json::to_value(shared)?)
}

/// 共享回执不携带许可。本机计划、目标身份、来源授权和操作号同时匹配才可执行。
pub fn apply(root: &Path, id: &str) -> StudioResult<Value> {
    validate_id(id)?;
    let ws = Workspace::open(root)?;
    let value: Value =
        serde_json::from_str(&ws.read(&shared_path(&ws, id))?).map_err(|_| invalid())?;
    if !is_receipt(&value) || value["id"] != id {
        return Err(invalid());
    }
    let mut shared: SharedExport = serde_json::from_value(value)?;
    if shared.receipt.is_some() {
        return Ok(serde_json::to_value(shared)?);
    }
    validate_id(&shared.token)?;
    let dir = personal::store(ws.root(), false)?.ok_or_else(personal::denied)?;
    let _lease = personal::local_lock(&dir)?;
    let mut plan = personal::read_private::<ExportPlan>(&dir, &private_name(&shared.token))?
        .ok_or_else(invalid)?;
    if plan.id != id || plan.schema_version != 2 || plan.token != shared.token {
        return Err(invalid());
    }
    let binding = personal::bindings(ws.root())?
        .into_iter()
        .find(|b| b.key == plan.binding)
        .ok_or_else(personal::denied)?;
    destination(&binding, plan.initialize_target)?;
    validate_inputs(&ws, &plan)?;
    let receipt = submit(&ws, &binding, &dir, &mut plan).map_err(target_error)?;
    shared.receipt = Some(SharedReceipt {
        operation_id: receipt.operation_id,
        revision: receipt.revision,
    });
    save_plan(
        &ws,
        &shared,
        &format!("export-done-{}", &digest(id.as_bytes())[..24]),
    )?;
    Ok(serde_json::to_value(shared)?)
}
fn invalid() -> StudioError {
    StudioError::new(
        "INVALID_EXPORT",
        "没有可核实的本机计划",
        "旧计划先预览并重新授权，原机核对来源后重新准备",
    )
}
fn validate_inputs(ws: &Workspace, plan: &ExportPlan) -> StudioResult<()> {
    let inventory = memory::records(ws)?;
    if plan
        .inputs
        .iter()
        .any(|(id, digest)| inventory.get(id).is_none_or(|h| h.digest != *digest))
    {
        return Err(StudioError::new(
            "SOURCE_CHANGED",
            "分享依据或来源已变化",
            "核对新版本与授权后重新准备",
        ));
    }
    memory::provenance::ensure(ws, &inventory, &plan.inputs)
}
fn configured(binding: &Binding) -> StudioResult<bool> {
    crate::workspace::checked_path(&binding.directory, ".pm-studio/project.json")
        .map_err(|_| personal::denied())?
        .try_exists()
        .map_err(|_| personal::denied())
}
fn submit(
    ws: &Workspace,
    binding: &Binding,
    dir: &Path,
    plan: &mut ExportPlan,
) -> StudioResult<CommitReceipt> {
    let planned_id = format!("personal-{}", &binding.key[..16]);
    if !configured(binding)? {
        if !plan.initialize_target || plan.target_revision.is_some() || plan.target_change.is_some()
        {
            return Err(StudioError::new(
                "PROJECT_NOT_INITIALIZED",
                "目标尚未初始化",
                "核实目标授权",
            ));
        }
        Workspace::initialize(
            &binding.directory,
            ProjectConfig {
                schema_version: 1,
                id: planned_id.clone(),
                name: "个人产品知识库".into(),
                mode: ProjectMode::Project,
                data_root: "pm-studio".into(),
                personal_roots: vec![],
                gate_mode: GateMode::Fast,
                primary_prototype_dir: None,
            },
        )?;
    }
    if plan.target_revision.is_none()
        && plan.initialize_target
        && Workspace::open_readonly(&binding.directory)
            .is_ok_and(|target| target.config().id != planned_id)
    {
        return Err(StudioError::new(
            "REVISION_CONFLICT",
            "准备后目标已由其他操作初始化",
            "检查目标项目并重新准备",
        ));
    }
    let target = Workspace::open(&binding.directory)?;
    if plan.target_change.is_none() {
        let revision = target.snapshot()?.revision;
        if plan
            .target_revision
            .as_ref()
            .is_some_and(|r| *r != revision)
        {
            return Err(StudioError::new(
                "REVISION_CONFLICT",
                "目标版本已变化",
                "重新准备",
            ));
        }
        let inventory = memory::records(&target)?;
        let mut pending = Vec::new();
        for record in &plan.records {
            if let Some(existing) = inventory.get(&record.id) {
                if record.kind != RecordKind::Source
                    || existing.record.kind != RecordKind::Source
                    || record.body != existing.record.body
                    || record.source.as_ref().map(|source| &source.locator)
                        != existing
                            .record
                            .source
                            .as_ref()
                            .map(|source| &source.locator)
                {
                    return Err(StudioError::new(
                        "EXPORT_TARGET_CONFLICT",
                        &record.id,
                        "保留目标库内容，为新经验选择不同 ID 后重新准备",
                    ));
                }
            } else {
                pending.push(record.clone());
            }
        }
        let changes = memory::prepare_records(&target, pending)?;
        plan.target_change = Some(ChangeSet {
            operation_id: format!("export-{}", &plan.token[..24]),
            expected_revision: revision,
            reason: "沉淀已选择的个人经验与来源快照".into(),
            changes,
        });
        personal::save_private(dir, &private_name(&plan.token), plan)?;
    }
    destination(binding, plan.initialize_target)?;
    validate_inputs(ws, plan)?;
    target.commit(plan.target_change.clone().ok_or_else(invalid)?)
}

fn save_plan(workspace: &Workspace, plan: &SharedExport, operation: &str) -> StudioResult<()> {
    workspace.commit(ChangeSet {
        operation_id: operation.into(),
        expected_revision: workspace.snapshot()?.revision,
        reason: "保存个人经验沉淀进度".into(),
        changes: vec![FileChange {
            path: workspace.data_path(&format!("exports/{}.json", plan.id)),
            content: serde_json::to_string_pretty(plan)?,
            encoding: None,
            deleted: false,
        }],
    })?;
    Ok(())
}
