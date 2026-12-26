//! Markdown 知识、来源和决定的语义校验、检索与健康检查。

pub mod correction;
pub mod decision;
pub mod experience;

pub use correction::{
    attach_linked_corrections, correction_states, linked_corrections, retro_record,
    retro_record_linked, retro_state_label, retro_supersede, retro_transition,
};
pub use decision::{
    DecisionCard, DecisionCardStatus, DecisionImpactScope, DecisionLevel, DecisionOption,
    record_decide, record_decide_with_answer,
};

use crate::{
    contracts::{
        ChangeSet, FileChange, StudioError, StudioResult, digest, encode_base64, validate_id,
    },
    workspace::Workspace,
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    Source,
    Requirement,
    Constraint,
    Concept,
    Observation,
    Assumption,
    Decision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecordStatus {
    Proposed,
    Accepted,
    Superseded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecordDomain {
    Business,
    Ui,
}

#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceMetadata {
    pub kind: SourceKind,
    pub locator: String,
    pub captured_at: String,
    pub published_at: Option<String>,
    pub access_status: AccessStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    UserStatement,
    ProjectDocument,
    ExternalObservation,
    ModelInference,
    ImplementationEvidence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AccessStatus {
    Obtained,
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Relation {
    pub kind: RelationKind,
    pub target: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RelationKind {
    References,
    DerivedFrom,
    DependsOn,
    Supersedes,
    Contradicts,
}

/// 记录正文独立于元数据，普通编辑器修改后会进入新的项目修订。
#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KnowledgeRecord {
    pub schema_version: u32,
    pub id: String,
    pub title: String,
    pub kind: RecordKind,
    pub status: RecordStatus,
    pub source_refs: Vec<String>,
    pub relations: Vec<Relation>,
    pub rationale: String,
    pub revisit_when: Option<String>,
    pub source: Option<SourceMetadata>,
    pub body: String,
    /// 业务调研或 UI / 样式参考。历史记录缺省时由 B 面启发式归类。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<RecordDomain>,
    /// 仅允许 pm/sources/assets/<record_id>/<file> 的参考图相对路径，最多 6 张。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<String>,
    /// 显式声明的轻量结构模板；未声明时只做宽容提醒，绝不阻断自由记录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// 可选结构化决策卡元数据（v5.1 WP1）；老记录缺省为 None，完全兼容。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_card: Option<decision::DecisionCard>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextHit {
    pub id: String,
    pub path: String,
    pub digest: String,
    pub score: usize,
    pub record: KnowledgeRecord,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextBundle {
    pub hits: Vec<ContextHit>,
    pub total: usize,
    pub truncated: bool,
    pub revision: String,
}

/// 把知识格式转换成普通 YAML frontmatter 与 Markdown 正文。
pub fn serialize_record(record: &KnowledgeRecord) -> StudioResult<String> {
    let mut metadata = serde_json::to_value(record)?;
    metadata
        .as_object_mut()
        .ok_or_else(|| StudioError::new("INVALID_RECORD", "记录元数据无效", "修正记录结构"))?
        .remove("body");
    let yaml = serde_yaml_ng::to_string(&metadata)
        .map_err(|error| StudioError::new("INVALID_RECORD", error.to_string(), "修正元数据"))?;
    Ok(format!("---\n{yaml}---\n{}\n", record.body.trim()))
}

/// 解析完整记录，对格式错误给出明确定位。
pub fn parse_record(content: &str, path: &str) -> StudioResult<KnowledgeRecord> {
    let rest = content
        .strip_prefix("---\n")
        .ok_or_else(|| StudioError::new("INVALID_RECORD", path, "补齐 YAML frontmatter"))?;
    let (header, body) = rest
        .split_once("\n---\n")
        .ok_or_else(|| StudioError::new("INVALID_RECORD", path, "补齐元数据结束分隔行"))?;
    let mut metadata: serde_json::Value = serde_yaml_ng::from_str(header).map_err(|error| {
        StudioError::new(
            "INVALID_RECORD",
            format!("{path}: {error}"),
            "修正 YAML 元数据",
        )
    })?;
    metadata
        .as_object_mut()
        .ok_or_else(|| StudioError::new("INVALID_RECORD", path, "元数据必须是映射"))?
        .insert("body".into(), body.trim().into());
    let record: KnowledgeRecord = serde_json::from_value(metadata)?;
    validate_id(&record.id)?;
    if record.schema_version != 1 {
        return Err(StudioError::new(
            "SCHEMA_UNSUPPORTED",
            path,
            "使用支持该记录版本的程序",
        ));
    }
    Ok(record)
}

/// 读取项目的完整记录集，重复身份会被拒绝。
pub fn records(workspace: &Workspace) -> StudioResult<BTreeMap<String, ContextHit>> {
    let mut records = BTreeMap::new();
    for folder in ["knowledge", "decisions", "sources"] {
        for path in workspace.files(&workspace.data_path(folder))? {
            if !path.ends_with(".md") {
                continue;
            }
            let content = workspace.read(&path)?;
            let record = parse_record(&content, &path)?;
            let id = record.id.clone();
            if records
                .insert(
                    id.clone(),
                    ContextHit {
                        id: id.clone(),
                        path,
                        digest: digest(content.as_bytes()),
                        score: 0,
                        record,
                    },
                )
                .is_some()
            {
                return Err(StudioError::new(
                    "DUPLICATE_ID",
                    id,
                    "为每条记录保留唯一 ID",
                ));
            }
        }
    }
    for (path, content) in workspace.personal_files()? {
        let id = format!("personal-{}", &digest(path.as_bytes())[..20]);
        let record = KnowledgeRecord {
            schema_version: 1,
            id: id.clone(),
            title: path.clone(),
            kind: RecordKind::Source,
            status: RecordStatus::Proposed,
            source_refs: Vec::new(),
            relations: Vec::new(),
            rationale: String::new(),
            revisit_when: None,
            source: Some(SourceMetadata {
                kind: SourceKind::ProjectDocument,
                locator: path.clone(),
                captured_at: "本次文件读取".into(),
                published_at: None,
                access_status: AccessStatus::Obtained,
            }),
            body: content.clone(),
            domain: None,
            assets: Vec::new(),
            template: None,
            decision_card: None,
        };
        if records
            .insert(
                id.clone(),
                ContextHit {
                    id: id.clone(),
                    path,
                    digest: digest(content.as_bytes()),
                    score: 0,
                    record,
                },
            )
            .is_some()
        {
            return Err(StudioError::new(
                "DUPLICATE_ID",
                id,
                "个人库 ID 前缀由系统保留",
            ));
        }
    }
    Ok(records)
}

/// 汇总直接来源和传递依赖摘要，任务与产物共用同一依赖边界。
pub fn dependency_digests(
    inventory: &BTreeMap<String, ContextHit>,
    references: &[String],
) -> StudioResult<BTreeMap<String, String>> {
    let mut digests = BTreeMap::new();
    let mut pending = references.to_vec();
    while let Some(id) = pending.pop() {
        if digests.contains_key(&id) {
            continue;
        }
        let hit = inventory.get(&id).ok_or_else(|| {
            StudioError::new("BROKEN_REFERENCE", &id, "补齐所引用的来源和依赖记录")
        })?;
        digests.insert(id, hit.digest.clone());
        pending.extend(hit.record.source_refs.clone());
        pending.extend(
            hit.record
                .relations
                .iter()
                .filter(|relation| {
                    matches!(
                        relation.kind,
                        RelationKind::DependsOn | RelationKind::DerivedFrom
                    )
                })
                .map(|relation| relation.target.clone()),
        );
    }
    Ok(digests)
}

/// 按标题、内容、ID 与中文双字片段召回，优先返回有效决定。
pub fn retrieve(
    workspace: &Workspace,
    query: &str,
    limit: usize,
    budget: usize,
) -> StudioResult<ContextBundle> {
    if query.trim().is_empty() || !(1..=100).contains(&limit) || !(256..=200_000).contains(&budget)
    {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "查询、数量或预算无效",
            "使用非空查询、1 至 100 条和 256 至 200000 字符预算",
        ));
    }
    let terms = search_terms(query);
    let mut hits: Vec<ContextHit> = records(workspace)?
        .into_values()
        .filter_map(|mut hit| {
            let content =
                format!("{} {} {}", hit.id, hit.record.title, hit.record.body).to_lowercase();
            hit.score = terms
                .iter()
                .filter(|term| content.contains(term.as_str()))
                .count();
            if hit.score == 0 {
                None
            } else {
                if hit.record.status == RecordStatus::Accepted {
                    hit.score += 2;
                }
                Some(hit)
            }
        })
        .collect();
    hits.sort_by(|left, right| {
        left.path
            .starts_with("personal:")
            .cmp(&right.path.starts_with("personal:"))
            .then(
                left.record
                    .status
                    .eq(&RecordStatus::Superseded)
                    .cmp(&right.record.status.eq(&RecordStatus::Superseded)),
            )
            .then(right.score.cmp(&left.score))
            .then(left.id.cmp(&right.id))
    });
    let total = hits.len();
    hits.truncate(limit);
    let mut remaining = budget;
    let mut truncated = total > limit;
    for hit in &mut hits {
        let body: String = hit.record.body.chars().take(remaining).collect();
        truncated |= body.chars().count() < hit.record.body.chars().count();
        remaining -= body.chars().count();
        hit.record.body = body;
    }
    Ok(ContextBundle {
        hits,
        total,
        truncated,
        revision: workspace.snapshot()?.revision,
    })
}

/// 知识变更在写入前核对引用与决定依据，并维护替代记录的状态。
pub fn prepare_records(
    workspace: &Workspace,
    proposed: Vec<KnowledgeRecord>,
) -> StudioResult<Vec<FileChange>> {
    prepare_records_with_guards(workspace, proposed, true)
}

fn validate_record_assets(record: &KnowledgeRecord, assets_root: &str) -> StudioResult<()> {
    if record.assets.len() > 6 {
        return Err(StudioError::new(
            "INVALID_ASSET",
            &record.id,
            "单条调研记录最多关联 6 张参考图",
        ));
    }
    let prefix = format!("{assets_root}/{}/", record.id);
    for asset in &record.assets {
        let name = asset.strip_prefix(&prefix).unwrap_or("");
        let lower = name.to_ascii_lowercase();
        let extension_ok = [".png", ".jpg", ".jpeg", ".webp"]
            .iter()
            .any(|extension| lower.ends_with(extension));
        let safe_name = !name.is_empty()
            && !name.starts_with('.')
            && !name.contains('/')
            && !name.contains('\\')
            && !name.contains('\0')
            && name != ".."
            && !name.contains("..");
        if !extension_ok || !safe_name {
            return Err(StudioError::new(
                "INVALID_ASSET",
                asset,
                "参考图仅允许 pm/sources/assets/<record_id>/<file> 下的 PNG/JPG/WebP 相对路径，禁止 SVG 与路径穿越",
            ));
        }
    }
    Ok(())
}

/// 未声明 template 的历史记录保持宽容写入；仅在返回体附上结构提醒，不阻断。
pub fn record_structure_warnings(records: &[KnowledgeRecord]) -> Vec<String> {
    records
        .iter()
        .filter(|record| record.template.is_none())
        .map(|record| {
            format!(
                "{}：未声明 template，按自由记录宽容写入；可按需使用 research-external / decision-card 轻量骨架",
                record.id
            )
        })
        .collect()
}

fn template_section(body: &str, names: &[&str]) -> Option<String> {
    let lines: Vec<&str> = body.lines().collect();
    let mut index = 0;
    while index < lines.len() {
        let trimmed = lines[index].trim_start();
        let level = trimmed
            .chars()
            .take_while(|character| *character == '#')
            .count();
        if level > 0 && level <= 6 && trimmed[level..].starts_with(' ') {
            let title = trimmed[level..].trim();
            if names.iter().any(|name| title.contains(name)) {
                let mut text = String::new();
                index += 1;
                while index < lines.len() {
                    let next = lines[index].trim_start();
                    let next_level = next
                        .chars()
                        .take_while(|character| *character == '#')
                        .count();
                    if next_level > 0
                        && next_level <= 6
                        && next_level <= level
                        && next[next_level..].starts_with(' ')
                    {
                        break;
                    }
                    text.push_str(lines[index]);
                    text.push('\n');
                    index += 1;
                }
                return Some(text.trim().to_owned());
            }
        }
        index += 1;
    }
    None
}

/// WP4 门禁 3/4：仅对显式声明 template 的调研/推断卡做 Fail-Closed；自由记录不进入这里。
fn validate_record_template(record: &KnowledgeRecord) -> StudioResult<()> {
    let Some(template) = record
        .template
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(());
    };
    match template {
        "research-external"
            if record
                .source
                .as_ref()
                .is_some_and(|source| source.kind == SourceKind::ExternalObservation) =>
        {
            let subject = template_section(&record.body, &["调研对象"]).unwrap_or_default();
            let conclusions = template_section(&record.body, &["核心结论"]).unwrap_or_default();
            let approach = template_section(&record.body, &["本次做法"]).unwrap_or_default();
            let original = template_section(&record.body, &["原始依据"]).unwrap_or_default();
            let missing: Vec<&str> = [
                ("调研对象", subject.as_str()),
                ("核心结论", conclusions.as_str()),
                ("本次做法", approach.as_str()),
                ("原始依据", original.as_str()),
            ]
            .iter()
            .filter_map(|(name, text)| text.trim().is_empty().then_some(*name))
            .collect();
            if !missing.is_empty() {
                return Err(StudioError::new(
                    "TEMPLATE_STRUCTURE_INVALID",
                    format!(
                        "{}：research-external 缺少 {}",
                        record.id,
                        missing.join(" / ")
                    ),
                    "按 research-external 骨架补齐 调研对象、核心结论、本次做法、原始依据；L3 原始 URL/引文只放原始依据",
                ));
            }
            let visible = format!("{subject}\n{conclusions}");
            let lower = visible.to_ascii_lowercase();
            if lower.contains("web_fetch")
                || lower.contains("http 200")
                || lower.contains("https://")
                || lower.contains("http://")
            {
                return Err(StudioError::new(
                    "TEMPLATE_STRUCTURE_INVALID",
                    format!(
                        "{}：调研对象 / 核心结论 不得裸露 web_fetch、HTTP 200 或 https:// 抓取流水",
                        record.id
                    ),
                    "把抓取流水、URL 与引文收进 原始依据；调研对象 / 核心结论只写面向人的结论",
                ));
            }
        }
        "decision-card"
            if record.decision_card.is_none()
                && record
                    .source
                    .as_ref()
                    .is_some_and(|source| source.kind == SourceKind::ModelInference)
                && record.status == RecordStatus::Proposed =>
        {
            let count = record
                .body
                .lines()
                .filter(|line| {
                    let trimmed = line.trim_start();
                    let candidate = trimmed
                        .strip_prefix("- ")
                        .or_else(|| trimmed.strip_prefix("* "))
                        .or_else(|| trimmed.strip_prefix("+ "))
                        .unwrap_or(trimmed);
                    candidate.starts_with("方案") && candidate.chars().count() > 4
                })
                .count();
            if count < 2 {
                return Err(StudioError::new(
                    "TEMPLATE_STRUCTURE_INVALID",
                    format!(
                        "{}：decision-card 待拍板推断至少需要 2 个 - 方案 ... 可选方案",
                        record.id
                    ),
                    "按 decision-card 骨架补齐可选方案（方案 A / 方案 B），让 B 面可以直接渲染选择题",
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

fn prepare_records_with_guards(
    workspace: &Workspace,
    proposed: Vec<KnowledgeRecord>,
    enforce_upsert_guards: bool,
) -> StudioResult<Vec<FileChange>> {
    let mut inventory = records(workspace)?;
    let ids: BTreeSet<String> = proposed.iter().map(|record| record.id.clone()).collect();
    if ids.len() != proposed.len() {
        return Err(StudioError::new(
            "DUPLICATE_ID",
            "同一变更中 ID 重复",
            "合并同一记录的修改",
        ));
    }
    // v5.2 DSH-04：同一外部/非决策来源定位只能对应一条稳定记录（按 source.kind + locator），
    // 不能靠另起 record.id 重复入库；重读须复用原 id，内容更新时保留旧版依据。
    // 仅结构化模型推断决策卡（decision_card + ModelInference）按业务问题/id 为独立身份处理，
    // 避免附加 decision_card 后绕过真实外部来源治理。
    let is_locator_dedup_target = |record: &KnowledgeRecord| {
        !(record.decision_card.is_some()
            && record
                .source
                .as_ref()
                .is_some_and(|source| source.kind == SourceKind::ModelInference))
            && record
                .source
                .as_ref()
                .is_some_and(|source| source.access_status == AccessStatus::Obtained)
    };
    let mut locator_entries: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();
    for (id, hit) in &inventory {
        if is_locator_dedup_target(&hit.record)
            && let Some(source) = &hit.record.source
        {
            locator_entries
                .entry((
                    format!("{:?}", source.kind),
                    source.locator.trim().to_owned(),
                ))
                .or_default()
                .push((id.clone(), hit.record.body.clone()));
        }
    }
    let mut proposed_extra = Vec::new();
    let mut changes = BTreeMap::new();
    let proposed_by_id: BTreeMap<String, KnowledgeRecord> = proposed
        .iter()
        .map(|record| (record.id.clone(), record.clone()))
        .collect();
    for record in proposed {
        validate_id(&record.id)?;
        if let Some(source) = record.source.as_ref()
            && source.access_status == AccessStatus::Obtained
        {
            if is_locator_dedup_target(&record) {
                let key = (
                    format!("{:?}", source.kind),
                    source.locator.trim().to_owned(),
                );
                let unchanged_existing = inventory.get(&record.id).is_some_and(|prev| {
                    prev.record.body == record.body
                        && prev
                            .record
                            .source
                            .as_ref()
                            .map(|s| (s.kind, s.locator.trim()))
                            == Some((source.kind, source.locator.trim()))
                });
                if !unchanged_existing
                    && let Some(owners) = locator_entries.get(&key)
                    && owners.iter().any(|(owner_id, owner_body)| {
                        owner_id != &record.id && owner_body == &record.body
                    })
                {
                    return Err(StudioError::new(
                        "DUPLICATE_SOURCE_LOCATOR",
                        source.locator.clone(),
                        "同一来源定位与内容已存在；重读不重复入库，内容更新须保留旧版依据",
                    ));
                }
                let entries = locator_entries.entry(key).or_default();
                if let Some(slot) = entries.iter_mut().find(|(id, _)| id == &record.id) {
                    slot.1 = record.body.clone();
                } else {
                    entries.push((record.id.clone(), record.body.clone()));
                }
            }
            if let Some(previous) = inventory.get(&record.id)
                && previous.record.kind == RecordKind::Source
                && previous.record.body != record.body
            {
                let archive_id = format!(
                    "source-version-{}",
                    &digest(format!("{}\n{}", record.id, previous.record.body).as_bytes())[..12]
                );
                if !inventory.contains_key(&archive_id) {
                    let mut archive = previous.record.clone();
                    archive.id = archive_id.clone();
                    archive.title = format!("历史依据：{}", previous.record.title);
                    archive.kind = RecordKind::Source;
                    archive.status = RecordStatus::Accepted;
                    archive.source_refs = vec![record.id.clone()];
                    archive.relations = vec![
                        Relation {
                            kind: RelationKind::DerivedFrom,
                            target: record.id.clone(),
                        },
                        Relation {
                            kind: RelationKind::References,
                            target: record.id.clone(),
                        },
                    ];
                    proposed_extra.push(archive);
                }
            }
        }
        validate_record_assets(&record, &workspace.data_path("sources/assets"))?;
        validate_record_template(&record)?;
        decision::validate_decision_card(
            &record,
            inventory.get(&record.id).map(|hit| &hit.record),
            enforce_upsert_guards,
        )?;
        if record.id.starts_with("personal-") {
            return Err(StudioError::new(
                "READ_ONLY_SCOPE",
                &record.id,
                "个人材料先作为来源引用，需要沉淀时使用独立知识库变更",
            ));
        }
        if record.schema_version != 1
            || record.title.trim().is_empty()
            || record.body.trim().is_empty()
        {
            return Err(StudioError::new(
                "INVALID_RECORD",
                &record.id,
                "补齐版本、标题和正文",
            ));
        }
        if enforce_upsert_guards {
            if record
                .source
                .as_ref()
                .is_some_and(|source| source.kind == SourceKind::ModelInference)
                && record.status == RecordStatus::Accepted
                && !inventory.get(&record.id).is_some_and(|existing| {
                    existing.record.status == RecordStatus::Accepted
                        && existing.record.body == record.body
                })
            {
                return Err(StudioError::new(
                    "INFERENCE_REQUIRES_HUMAN_APPROVAL",
                    &record.id,
                    "模型先验推断写入时必须为 proposed，等待用户在工作台确认采纳，或基于用户明确原话另建已采纳决定",
                ));
            }
            if let Some(source) = record.source.as_ref()
                && source.kind == SourceKind::ExternalObservation
                && source.access_status == AccessStatus::Obtained
            {
                let locator = source.locator.trim();
                let bytes = locator.as_bytes();
                let windows_absolute = bytes.len() >= 3
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && bytes[2] == b'\\';
                let local_path =
                    locator.starts_with('/') || locator.starts_with("~/") || windows_absolute;
                let self_reported = locator.contains("用户会话")
                    || locator.contains("提示词")
                    || locator.contains("本会话");
                if local_path || self_reported {
                    return Err(StudioError::new(
                        "INVALID_EXTERNAL_LOCATOR",
                        format!("{}: {}", record.id, source.locator),
                        "本地仓库资料请使用 project_document，用户原话请使用 user_statement；external_observation 须记录真实外部 URL、公开标准或竞品来源，无外网时请将 access_status 设为 unavailable",
                    ));
                }
            }
        }
        if record.kind == RecordKind::Source && record.source.is_none() {
            return Err(StudioError::new(
                "SOURCE_REQUIRED",
                &record.id,
                "填写来源类型、定位、日期与获取状态",
            ));
        }
        if record.kind != RecordKind::Source && record.source_refs.is_empty() {
            return Err(StudioError::new(
                "SOURCE_REQUIRED",
                &record.id,
                "关联用户声明、项目文档或模型推断来源",
            ));
        }
        if record.kind == RecordKind::Decision
            && record.status == RecordStatus::Accepted
            && record.rationale.trim().is_empty()
        {
            return Err(StudioError::new(
                "DECISION_BASIS_REQUIRED",
                &record.id,
                "填写采纳依据及授权来源",
            ));
        }
        if let Some(existing) = inventory.get(&record.id) {
            if existing.record.kind == RecordKind::Decision
                && existing.record.status == RecordStatus::Accepted
                && serde_json::to_value(&existing.record)? != serde_json::to_value(&record)?
            {
                return Err(StudioError::new(
                    "DECISION_IMMUTABLE",
                    &record.id,
                    "已采纳决定的变化创建新记录并使用 supersedes 关联旧决定",
                ));
            }
            if existing.record.status == RecordStatus::Superseded
                && record.status != RecordStatus::Superseded
            {
                return Err(StudioError::new(
                    "INVALID_STATUS",
                    &record.id,
                    "已替代决定保留历史，新取舍创建新决定",
                ));
            }
        } else if record.status == RecordStatus::Superseded {
            return Err(StudioError::new(
                "INVALID_STATUS",
                &record.id,
                "新记录使用 proposed 或 accepted",
            ));
        }
        let mut has_decision_basis = false;
        for reference in &record.source_refs {
            let target = proposed_by_id
                .get(reference)
                .or_else(|| inventory.get(reference).map(|hit| &hit.record));
            if let Some(target) = target
                && let Some(source) = &target.source
            {
                if source.access_status != AccessStatus::Obtained {
                    return Err(StudioError::new(
                        "UNVERIFIED_SOURCE",
                        reference,
                        "未获得的材料只能记录为访问限制",
                    ));
                }
                has_decision_basis |= matches!(
                    source.kind,
                    SourceKind::UserStatement | SourceKind::ProjectDocument
                );
            }
        }
        if record.kind == RecordKind::Decision
            && record.status == RecordStatus::Accepted
            && !has_decision_basis
        {
            return Err(StudioError::new(
                "DECISION_BASIS_REQUIRED",
                &record.id,
                "已采纳决定需引用用户指令或项目规则来源",
            ));
        }
        for reference in record
            .source_refs
            .iter()
            .chain(record.relations.iter().map(|relation| &relation.target))
        {
            if reference == &record.id
                || (!ids.contains(reference) && !inventory.contains_key(reference))
            {
                return Err(StudioError::new(
                    "BROKEN_REFERENCE",
                    reference,
                    "补齐被引用记录或修正 ID",
                ));
            }
        }
        if let Some(source) = &record.source
            && (source.locator.trim().is_empty() || source.captured_at.trim().is_empty())
        {
            return Err(StudioError::new(
                "INVALID_SOURCE",
                &record.id,
                "填写实际来源定位与获取日期",
            ));
        }
        for relation in &record.relations {
            if relation.kind == RelationKind::Supersedes {
                if ids.contains(&relation.target) {
                    return Err(StudioError::new(
                        "INVALID_SUPERSESSION",
                        &relation.target,
                        "先保存原决定，再在后续变更中替代",
                    ));
                }
                let previous = inventory.get_mut(&relation.target).ok_or_else(|| {
                    StudioError::new("BROKEN_REFERENCE", &relation.target, "补齐原决定")
                })?;
                if previous.record.kind != RecordKind::Decision
                    || record.kind != RecordKind::Decision
                    || record.status != RecordStatus::Accepted
                    || previous.record.status != RecordStatus::Accepted
                {
                    return Err(StudioError::new(
                        "INVALID_SUPERSESSION",
                        &relation.target,
                        "用已采纳的新决定替代当前已采纳决定",
                    ));
                }
                previous.record.status = RecordStatus::Superseded;
                changes.insert(previous.path.clone(), serialize_record(&previous.record)?);
            }
        }
        let folder = match record.kind {
            RecordKind::Source => "sources",
            RecordKind::Decision => "decisions",
            _ => "knowledge",
        };
        let path = workspace.data_path(&format!("{folder}/{}.md", record.id));
        if let Some(existing) = inventory.get(&record.id)
            && existing.path != path
        {
            return Err(StudioError::new(
                "RECORD_KIND_CONFLICT",
                record.id,
                "保留记录类别或创建新 ID",
            ));
        }
        changes.insert(path, serialize_record(&record)?);
    }
    for archive in proposed_extra {
        let path = workspace.data_path(&format!("sources/{}.md", archive.id));
        changes.insert(path, serialize_record(&archive)?);
    }
    Ok(changes
        .into_iter()
        .map(|(path, content)| FileChange {
            path,
            content,
            encoding: None,
            deleted: false,
        })
        .collect())
}

/// 健康检查报告错误定位，真实不可读状态不会转换为空知识库。
pub fn health(workspace: &Workspace) -> StudioResult<serde_json::Value> {
    let mut malformed = Vec::new();
    for folder in ["knowledge", "decisions", "sources"] {
        for path in workspace.files(&workspace.data_path(folder))? {
            if !path.ends_with(".md") {
                continue;
            }
            let parsed = workspace
                .read(&path)
                .and_then(|content| parse_record(&content, &path));
            if let Err(error) = parsed {
                malformed.push(serde_json::json!({"path":path,"error":error}));
            }
        }
    }
    if !malformed.is_empty() {
        return Ok(
            serde_json::json!({"status":"invalid","findings":malformed,"next_action":"修复列出的记录后重新检查关系"}),
        );
    }
    let inventory = records(workspace)?;
    let mut findings = Vec::new();
    for hit in inventory.values() {
        for reference in hit
            .record
            .source_refs
            .iter()
            .chain(hit.record.relations.iter().map(|relation| &relation.target))
        {
            match inventory.get(reference) {
                None => findings.push(serde_json::json!({"code":"BROKEN_REFERENCE","record":hit.id,"target":reference})),
                Some(target) if target.record.status == RecordStatus::Superseded => findings.push(serde_json::json!({"code":"SUPERSEDED_REFERENCE","record":hit.id,"target":reference})),
                Some(_) => {},
            }
        }
        if hit.record.source_refs.is_empty() && hit.record.kind != RecordKind::Source {
            findings.push(serde_json::json!({"code":"SOURCE_REQUIRED","record":hit.id}));
        }
        if hit
            .record
            .relations
            .iter()
            .any(|relation| relation.kind == RelationKind::Contradicts)
        {
            findings.push(serde_json::json!({"code":"CONTRADICTION_REVIEW","record":hit.id}));
        }
    }
    Ok(
        serde_json::json!({"record_count":inventory.len(),"findings":findings,"revision":workspace.snapshot()?.revision}),
    )
}

/// 中文使用连续双字召回，英文使用单词，规则固定且可解释。
pub fn search_terms(query: &str) -> BTreeSet<String> {
    let mut terms = BTreeSet::new();
    for token in query.to_lowercase().split(|character: char| {
        !character.is_alphanumeric() && character != '-' && character != '_'
    }) {
        if token.is_empty() {
            continue;
        }
        terms.insert(token.to_string());
        let chars: Vec<char> = token.chars().collect();
        if chars.iter().any(|character| !character.is_ascii()) {
            for pair in chars.windows(2) {
                terms.insert(pair.iter().collect());
            }
        }
    }
    terms
}

fn raster_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some("png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

fn sanitize_asset_stem(filename: &str) -> String {
    let stem = filename
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(filename);
    let cleaned: String = stem
        .chars()
        .take(48)
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '-'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('-');
    if cleaned.is_empty() {
        "reference".into()
    } else {
        cleaned.into()
    }
}

/// Studio 内部 UI：调研参考图上传走 M1 Workspace 事务（图片 + 记录 frontmatter 原子提交）。
pub fn studio_source_asset_upload(
    root: &std::path::Path,
    input: &serde_json::Value,
) -> StudioResult<serde_json::Value> {
    let record_id = input["record_id"]
        .as_str()
        .or_else(|| input["id"].as_str())
        .ok_or_else(|| StudioError::new("INVALID_INPUT", "缺少 record_id", "指定调研记录"))?;
    validate_id(record_id)?;
    let filename = input["filename"]
        .as_str()
        .or_else(|| input["name"].as_str())
        .ok_or_else(|| {
            StudioError::new("INVALID_ASSET", "缺少文件名", "选择 PNG/JPG/WebP 参考图")
        })?;
    let data = input["data"]
        .as_str()
        .or_else(|| input["data_base64"].as_str())
        .ok_or_else(|| StudioError::new("INVALID_ASSET", "缺少图片内容", "重新选择图片上传"))?;
    if filename.is_empty()
        || filename.len() > 255
        || filename.starts_with('.')
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains('\0')
        || filename.to_ascii_lowercase().ends_with(".svg")
    {
        return Err(StudioError::new(
            "INVALID_ASSET",
            format!("{filename}：文件名无效，禁止路径与 SVG"),
            "参考图文件名不得含路径或 SVG，仅支持 PNG/JPG/WebP",
        ));
    }
    let extension = filename
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp") {
        return Err(StudioError::new(
            "INVALID_ASSET",
            format!("{filename}：仅支持 PNG/JPG/WebP（禁止 SVG）"),
            "参考图仅支持 PNG/JPG/WebP（禁止 SVG）",
        ));
    }
    let raw_data = data.split_once(',').map(|(_, value)| value).unwrap_or(data);
    let bytes = FileChange {
        path: "pm/sources/assets".into(),
        content: raw_data.to_owned(),
        encoding: Some("base64".into()),
        deleted: false,
    }
    .bytes()?;
    if bytes.is_empty() || bytes.len() > 4 * 1024 * 1024 {
        return Err(StudioError::new(
            "INVALID_ASSET",
            format!("{filename}：单张参考图不得超过 4 MiB"),
            "单张参考图不得超过 4 MiB",
        ));
    }
    let kind = raster_kind(&bytes).ok_or_else(|| {
        StudioError::new(
            "INVALID_ASSET",
            format!("{filename}：文件头不是 PNG/JPG/WebP 光栅图"),
            "文件头不是 PNG/JPG/WebP 光栅图",
        )
    })?;
    let extension_ok = match kind {
        "jpg" => extension == "jpg" || extension == "jpeg",
        other => extension == other,
    };
    if !extension_ok {
        return Err(StudioError::new(
            "INVALID_ASSET",
            format!("{filename}：扩展名与图片文件头不一致"),
            "扩展名与图片文件头不一致",
        ));
    }
    let workspace = Workspace::open(root)?;
    let inventory = records(&workspace)?;
    let hit = inventory
        .get(record_id)
        .ok_or_else(|| StudioError::new("RECORD_NOT_FOUND", record_id, "刷新调研视图后重试"))?;
    let stem = sanitize_asset_stem(filename);
    let assets_root = workspace.data_path("sources/assets");
    let asset_path = format!(
        "{assets_root}/{record_id}/{stem}-{}.{}",
        &digest(&bytes)[..12],
        if kind == "jpg" && extension == "jpeg" {
            "jpeg"
        } else {
            kind
        }
    );
    let mut updated = hit.record.clone();
    if updated.assets.iter().any(|asset| asset == &asset_path) {
        return Ok(serde_json::json!({
            "record_id": record_id,
            "asset": asset_path,
            "assets": updated.assets,
            "revision": workspace.snapshot()?.revision,
            "unchanged": true,
        }));
    }
    if updated.assets.len() >= 6 {
        return Err(StudioError::new(
            "ASSET_LIMIT",
            record_id,
            "单条调研记录最多关联 6 张参考图",
        ));
    }
    updated.assets.push(asset_path.clone());
    validate_record_assets(&updated, &assets_root)?;
    let record_content = serialize_record(&updated)?;
    let operation_id = format!(
        "source-asset-upload-{}",
        &digest(format!("{record_id}:{asset_path}:{}", digest(&bytes)).as_bytes())[..20]
    );
    let change = ChangeSet {
        operation_id: operation_id.clone(),
        expected_revision: workspace.snapshot()?.revision,
        reason: "工作台调研参考图上传（M1 事务）".into(),
        changes: vec![
            FileChange {
                path: hit.path.clone(),
                content: record_content,
                encoding: None,
                deleted: false,
            },
            FileChange {
                path: asset_path.clone(),
                content: encode_base64(&bytes),
                encoding: Some("base64".into()),
                deleted: false,
            },
        ],
    };
    workspace.prepare(&change)?;
    let receipt = workspace.commit(change)?;
    Ok(serde_json::json!({
        "record_id": record_id,
        "asset": asset_path,
        "assets": updated.assets,
        "revision": receipt.revision,
        "operation_id": operation_id,
    }))
}

/// Studio 内部 UI：删除调研参考图也走同一 M1 Workspace 事务，同步移除 frontmatter 引用。
pub fn studio_source_asset_remove(
    root: &std::path::Path,
    input: &serde_json::Value,
) -> StudioResult<serde_json::Value> {
    let record_id = input["record_id"]
        .as_str()
        .or_else(|| input["id"].as_str())
        .ok_or_else(|| StudioError::new("INVALID_INPUT", "缺少 record_id", "指定调研记录"))?;
    let asset = input["asset"]
        .as_str()
        .or_else(|| input["path"].as_str())
        .ok_or_else(|| StudioError::new("INVALID_INPUT", "缺少参考图路径", "指定要移除的参考图"))?;
    validate_id(record_id)?;
    let workspace = Workspace::open(root)?;
    let inventory = records(&workspace)?;
    let hit = inventory
        .get(record_id)
        .ok_or_else(|| StudioError::new("RECORD_NOT_FOUND", record_id, "刷新调研视图后重试"))?;
    if !hit.record.assets.iter().any(|item| item == asset) {
        return Err(StudioError::new(
            "ASSET_NOT_FOUND",
            asset,
            "刷新调研视图后重试",
        ));
    }
    let assets_root = workspace.data_path("sources/assets");
    let prefix = format!("{assets_root}/{record_id}/");
    let name = asset.strip_prefix(&prefix).unwrap_or("");
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(StudioError::new("INVALID_ASSET", asset, "参考图路径无效"));
    }
    let mut updated = hit.record.clone();
    updated.assets.retain(|item| item != asset);
    validate_record_assets(&updated, &assets_root)?;
    let operation_id = format!(
        "source-asset-remove-{}",
        &digest(format!("{record_id}:{asset}").as_bytes())[..20]
    );
    let change = ChangeSet {
        operation_id: operation_id.clone(),
        expected_revision: workspace.snapshot()?.revision,
        reason: "工作台调研参考图删除（M1 事务）".into(),
        changes: vec![
            FileChange {
                path: hit.path.clone(),
                content: serialize_record(&updated)?,
                encoding: None,
                deleted: false,
            },
            FileChange {
                path: asset.to_owned(),
                content: String::new(),
                encoding: None,
                deleted: true,
            },
        ],
    };
    workspace.prepare(&change)?;
    let receipt = workspace.commit(change)?;
    Ok(serde_json::json!({
        "record_id": record_id,
        "asset": asset,
        "assets": updated.assets,
        "revision": receipt.revision,
        "operation_id": operation_id,
    }))
}
