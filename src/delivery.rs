//! 产物登记、引用影响和完成验证，检查始终绑定真实文件摘要。
pub mod alignment;
pub mod prototype;
pub mod signoff;
pub mod verification;

use crate::{
    contracts::{ChangeSet, FileChange, StudioError, StudioResult, digest, validate_id},
    memory,
    workspace::Workspace,
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    Document,
    Prototype,
    Implementation,
}

#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArtifactManifest {
    pub schema_version: u32,
    pub id: String,
    pub kind: ArtifactKind,
    pub path: String,
    pub input_digests: BTreeMap<String, String>,
    pub artifact_digest: String,
    #[serde(default)]
    pub verification_digest: String,
    #[serde(default)]
    pub file_digests: BTreeMap<String, String>,
    #[serde(default)]
    pub prototype_pages: BTreeMap<String, String>,
    pub required_checks: Vec<String>,
    pub reports: Vec<CheckReport>,
    #[serde(default)]
    pub prototype_plan: Option<prototype::PrototypePlan>,
    #[serde(default)]
    pub verification_cases: Vec<verification::VerificationCase>,
    #[serde(default)]
    pub business_rules: Vec<verification::BusinessRule>,
    /// 文档及对应原型共享的完整规则定义文件；旧记录可读但须补齐后重验。
    #[serde(default)]
    pub rule_contract: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckReport {
    pub target_digest: String,
    pub executor: String,
    pub check: String,
    pub status: CheckStatus,
    /// 首项为 ExecutionEvidence JSON（schema_version、target_digest、executor、check、results）。
    /// results 逐项保存 case_id、actual 和 evidence；预期值取自登记的 verification_cases。
    pub evidence: Vec<String>,
    pub limitations: Vec<String>,
    #[serde(default)]
    pub evidence_digests: BTreeMap<String, String>,
    /// 仅开发期 preflight 才会为 true；正式 artifact_check 必须拒收。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preview: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Passed,
    Failed,
    Unavailable,
}

/// 登记指定文件，使用当前知识摘要，避免生成后猜测来源修订。
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RegisterInput {
    pub id: String,
    #[serde(default)]
    pub refresh_digests: bool,
    #[serde(default)]
    pub kind: Option<ArtifactKind>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub inputs: Option<Vec<String>>,
    #[serde(default)]
    pub input_digests: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub checks: Option<Vec<String>>,
    #[serde(default)]
    pub prototype_plan: Option<prototype::PrototypePlan>,
    #[serde(default)]
    pub supporting_files: Option<Vec<String>>,
    #[serde(default)]
    pub prototype_pages: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub verification_cases: Option<Vec<verification::VerificationCase>>,
    /// refresh_digests:true 时按 id 增量增改单条用例（与全量 verification_cases 互斥）。
    #[serde(default)]
    pub upsert_verification_cases: Option<Vec<verification::VerificationCase>>,
    /// refresh_digests:true 时按 id 删除废弃用例（与全量 verification_cases 互斥）。
    #[serde(default)]
    pub remove_verification_case_ids: Option<Vec<String>>,
    #[serde(default)]
    pub business_rules: Option<Vec<verification::BusinessRule>>,
    #[serde(default)]
    pub rule_contract: Option<String>,
}

/// WP4 门禁 1：显式 template 的标准 PRD 必须为每个原型画板留下 pm:board 绑定注释。
pub fn prd_template_diagnostics(
    workspace: &Workspace,
    path: &str,
) -> StudioResult<Vec<serde_json::Value>> {
    prd_template_diagnostics_for(workspace, &workspace.read(path)?, None)
}

pub fn prd_template_diagnostics_with_extra(
    workspace: &Workspace,
    path: &str,
    extra: &ArtifactManifest,
) -> StudioResult<Vec<serde_json::Value>> {
    prd_template_diagnostics_for(workspace, &workspace.read(path)?, Some(extra))
}

pub(crate) fn prd_template_diagnostics_for(
    workspace: &Workspace,
    text: &str,
    extra: Option<&ArtifactManifest>,
) -> StudioResult<Vec<serde_json::Value>> {
    let Some(template) = crate::doc::document_template(text) else {
        return Ok(Vec::new());
    };
    if !matches!(template.as_str(), "prd-feature" | "prd-full") {
        return Ok(Vec::new());
    }
    let mut bindings = BTreeSet::new();
    for value in crate::doc::board_bindings(text) {
        let normalized = value.trim_start_matches("./").to_ascii_lowercase();
        if let Some(base) = normalized.rsplit('/').next() {
            bindings.insert(base.to_owned());
        }
        bindings.insert(normalized);
    }
    let mut missing = BTreeSet::new();
    let mut prototypes = Vec::new();
    for file in workspace.files(&workspace.data_path("manifests"))? {
        if !file.ends_with(".json") {
            continue;
        }
        let id = file
            .rsplit('/')
            .next()
            .unwrap_or("")
            .trim_end_matches(".json");
        let Ok(manifest) = read_manifest(workspace, id) else {
            continue;
        };
        if manifest.kind == ArtifactKind::Prototype {
            prototypes.push(manifest);
        }
    }
    if let Some(extra) = extra
        && extra.kind == ArtifactKind::Prototype
    {
        prototypes.retain(|manifest| manifest.id != extra.id);
        prototypes.push(extra.clone());
    }
    for manifest in prototypes {
        if manifest.prototype_pages.is_empty() {
            if let Some(plan) = manifest.prototype_plan.as_ref() {
                for page in &plan.pages {
                    let candidate = format!("{}.html", page.id.to_ascii_lowercase());
                    if !bindings.contains(&candidate) {
                        missing.insert(candidate);
                    }
                }
            }
            continue;
        }
        for (page, page_path) in &manifest.prototype_pages {
            let canonical = page_path.rsplit('/').next().unwrap_or(page_path);
            let normalized = page_path.trim_start_matches("./").to_ascii_lowercase();
            let alias = format!("{}.html", page.to_ascii_lowercase());
            let matched = bindings.contains(&normalized)
                || bindings.contains(&canonical.to_ascii_lowercase())
                || bindings.contains(&alias);
            if !matched {
                missing.insert(canonical.to_owned());
            }
        }
    }
    Ok(missing
        .into_iter()
        .map(|file| {
            serde_json::json!({
                "code": "PRD_BOARD_UNBOUND",
                "severity": "error",
                "file": file,
                "message": format!("PRD 模板要求每个原型画板在正文显式绑定：缺少 <!-- pm:board={file} -->"),
                "next_action": format!("在对应页面章节加入 <!-- pm:board={file} --> 后重新登记")
            })
        })
        .collect())
}

fn template_gate_fatal(diagnostics: &[serde_json::Value]) -> bool {
    diagnostics.iter().any(|diagnostic| {
        matches!(
            diagnostic["code"].as_str(),
            Some(
                "DUPLICATE_RULE_ID"
                    | "MISSING_RULE_FIELD"
                    | "INVALID_RULE_STATUS"
                    | "PRD_BOARD_UNBOUND"
            )
        )
    })
}

fn validate_template_prd(
    workspace: &Workspace,
    path: &str,
    extra: Option<&ArtifactManifest>,
) -> StudioResult<()> {
    let text = workspace.read(path)?;
    let Some(template) = crate::doc::document_template(&text) else {
        return Ok(());
    };
    if !matches!(template.as_str(), "prd-feature" | "prd-full" | "prd-logic") {
        return Ok(());
    }
    let diagnostics = match extra {
        Some(manifest) => {
            crate::doc::template_prd_diagnostics_with_extra(workspace, path, manifest)?
        }
        None => crate::doc::template_prd_diagnostics(workspace, path)?,
    };
    if template_gate_fatal(&diagnostics) {
        let messages = diagnostics
            .iter()
            .filter(|diagnostic| {
                matches!(
                    diagnostic["code"].as_str(),
                    Some(
                        "DUPLICATE_RULE_ID"
                            | "MISSING_RULE_FIELD"
                            | "INVALID_RULE_STATUS"
                            | "PRD_BOARD_UNBOUND"
                    )
                )
            })
            .filter_map(|diagnostic| diagnostic["message"].as_str())
            .collect::<Vec<_>>()
            .join("；");
        return Err(StudioError::new(
            "TEMPLATE_STRUCTURE_INVALID",
            format!("{path}（{template}）：{messages}"),
            "按随包轻量骨架补齐 PRD 规则字段与 pm:board 画板绑定后重新登记；未声明 template 的旧文档继续宽容",
        ));
    }
    Ok(())
}

fn validate_existing_template_prds(
    workspace: &Workspace,
    extra: Option<&ArtifactManifest>,
) -> StudioResult<()> {
    for file in workspace.files(&workspace.data_path("manifests"))? {
        if !file.ends_with(".json") {
            continue;
        }
        let id = file
            .rsplit('/')
            .next()
            .unwrap_or("")
            .trim_end_matches(".json");
        let Ok(manifest) = read_manifest(workspace, id) else {
            continue;
        };
        if manifest.kind == ArtifactKind::Document {
            validate_template_prd(workspace, &manifest.path, extra)?;
        }
    }
    Ok(())
}

pub fn register(
    workspace: &Workspace,
    mut request: RegisterInput,
    operation_id: &str,
) -> StudioResult<serde_json::Value> {
    let id_owned = request.id.clone();
    let id = id_owned.as_str();
    validate_id(id)?;
    let existing = if request.refresh_digests {
        Some(read_manifest(workspace, id)?)
    } else {
        None
    };
    let has_case_updates = request.upsert_verification_cases.is_some()
        || request.remove_verification_case_ids.is_some();
    if has_case_updates && !request.refresh_digests {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "增量验证用例仅支持 refresh_digests:true",
            "传入 refresh_digests:true，或使用全量 verification_cases 首次登记",
        ));
    }
    if has_case_updates && request.verification_cases.is_some() {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "verification_cases 全量字段不能与增量用例字段同时传入",
            "二选一：只传全量 verification_cases，或只传 upsert_verification_cases / remove_verification_case_ids",
        ));
    }
    let required = |field: &str| {
        StudioError::new(
            "INVALID_INPUT",
            format!("artifact_register 缺少必填字段 {field}"),
            "补齐字段，或使用 refresh_digests:true 继承已有登记",
        )
    };
    let kind = request
        .kind
        .or_else(|| existing.as_ref().map(|manifest| manifest.kind))
        .ok_or_else(|| required("kind"))?;
    let path = request
        .path
        .or_else(|| existing.as_ref().map(|manifest| manifest.path.clone()))
        .ok_or_else(|| required("path"))?;
    let inputs = request
        .inputs
        .or_else(|| {
            existing
                .as_ref()
                .map(|manifest| manifest.input_digests.keys().cloned().collect())
        })
        .ok_or_else(|| required("inputs"))?;
    let generation_inputs = request
        .input_digests
        .or_else(|| {
            existing
                .as_ref()
                .map(|manifest| manifest.input_digests.clone())
        })
        .ok_or_else(|| required("input_digests"))?;
    let mut checks = request
        .checks
        .or_else(|| {
            existing
                .as_ref()
                .map(|manifest| manifest.required_checks.clone())
        })
        .ok_or_else(|| required("checks"))?;
    let prototype_plan = request.prototype_plan.or_else(|| {
        existing
            .as_ref()
            .and_then(|manifest| manifest.prototype_plan.clone())
    });
    let mut supporting_files = request.supporting_files.unwrap_or_default();
    if let Some(manifest) = &existing {
        for path in manifest.file_digests.keys() {
            if workspace.exists(path)? && !supporting_files.contains(path) {
                supporting_files.push(path.clone());
            }
        }
    }
    let prototype_pages = request.prototype_pages.unwrap_or_else(|| {
        existing
            .as_ref()
            .map(|manifest| manifest.prototype_pages.clone())
            .unwrap_or_default()
    });
    let mut verification_cases = request.verification_cases.take().unwrap_or_else(|| {
        existing
            .as_ref()
            .map(|manifest| manifest.verification_cases.clone())
            .unwrap_or_default()
    });
    if let Some(upserts) = request.upsert_verification_cases.take() {
        for case in upserts {
            if let Some(slot) = verification_cases
                .iter_mut()
                .find(|existing_case| existing_case.id == case.id)
            {
                *slot = case;
            } else {
                verification_cases.push(case);
            }
        }
    }
    if let Some(removes) = request.remove_verification_case_ids.take() {
        for case_id in removes {
            verification_cases.retain(|case| case.id != case_id);
        }
    }
    let business_rules = request.business_rules.unwrap_or_else(|| {
        existing
            .as_ref()
            .map(|manifest| manifest.business_rules.clone())
            .unwrap_or_default()
    });
    let rule_contract = request.rule_contract.or_else(|| {
        existing
            .as_ref()
            .and_then(|manifest| manifest.rule_contract.clone())
    });
    if !path.starts_with(&workspace.data_path("artifacts/")) {
        return Err(StudioError::new(
            "PATH_REJECTED",
            path,
            "将交付文件放入项目 artifacts 目录",
        ));
    }
    let content = workspace.read(&path)?;
    if content.trim().is_empty() || inputs.is_empty() {
        return Err(StudioError::new(
            "INVALID_ARTIFACT",
            "产物内容与知识引用不能为空",
            "生成业务内容并关联输入记录",
        ));
    }
    let inventory = memory::records(workspace)?;
    let input_digests = memory::dependency_digests(&inventory, &inputs)?;
    for (reference, expected) in &input_digests {
        if generation_inputs.get(reference) != Some(expected) {
            return Err(StudioError::new(
                "STALE_GENERATION",
                reference,
                "提供生成时实际使用的完整输入摘要，变化后重新生成",
            ));
        }
        if inventory[reference].record.status == memory::RecordStatus::Superseded {
            return Err(StudioError::new(
                "STALE_INPUT",
                reference,
                "使用当前有效决定重新生成产物",
            ));
        }
    }
    checks.push("content".into());
    if kind == ArtifactKind::Document {
        checks.push("business_review".into());
    }
    if kind == ArtifactKind::Prototype {
        let plan = prototype_plan.as_ref().ok_or_else(|| {
            StudioError::new(
                "CONTENT_PLAN_REQUIRED",
                id,
                "先制定本次页面的业务内容与设计计划",
            )
        })?;
        prototype::validate_plan(plan, &input_digests)?;
        if !prototype_pages.is_empty()
            && prototype_pages.keys().collect::<BTreeSet<_>>()
                != plan
                    .pages
                    .iter()
                    .map(|page| &page.id)
                    .collect::<BTreeSet<_>>()
        {
            return Err(StudioError::new(
                "INVALID_CONTENT_PLAN",
                id,
                "prototype_pages 必须逐项对应页面计划",
            ));
        }
        prototype::validate_presentation(workspace, plan, &path, &prototype_pages)?;
        checks.extend([
            "browser_interaction".into(),
            "accessibility".into(),
            "business_content".into(),
            "visual".into(),
            "layout".into(),
        ]);
    }
    if kind != ArtifactKind::Prototype && (!prototype_pages.is_empty() || prototype_plan.is_some())
    {
        return Err(StudioError::new(
            "INVALID_ARTIFACT",
            id,
            "原型计划和页面映射仅用于 prototype",
        ));
    }
    if kind == ArtifactKind::Implementation {
        checks.push("runtime_test".into());
    }
    checks.sort();
    checks.dedup();
    verification::validate_cases(&checks, &verification_cases, prototype_plan.as_ref())?;
    let paths = std::iter::once(path.clone())
        .chain(rule_contract.iter().cloned())
        .chain(supporting_files)
        .chain(prototype_pages.values().cloned())
        .collect::<BTreeSet<_>>();
    let files = collect_file_digests(workspace, kind, &path, paths)?;
    if files.values().any(String::is_empty) {
        return Err(StudioError::new(
            "INVALID_ARTIFACT",
            id,
            "补齐产物引用的文件后登记",
        ));
    }
    let mut manifest = ArtifactManifest {
        schema_version: 3,
        id: id.into(),
        kind,
        path,
        input_digests,
        artifact_digest: artifact_digest(&files)?,
        verification_digest: String::new(),
        file_digests: files,
        prototype_pages,
        required_checks: checks,
        reports: existing
            .as_ref()
            .map(|manifest| manifest.reports.clone())
            .unwrap_or_default(),
        prototype_plan,
        verification_cases,
        business_rules,
        rule_contract,
    };
    verification::validate_rules(&manifest)?;
    verification::verify_rule_contract(workspace, &manifest)?;
    if manifest.kind == ArtifactKind::Document {
        validate_template_prd(workspace, &manifest.path, None)?;
    } else if manifest.kind == ArtifactKind::Prototype {
        validate_existing_template_prds(workspace, Some(&manifest))?;
    }
    manifest.verification_digest = verification::contract_digest(&manifest)?;
    save_manifest(workspace, &manifest, operation_id, "登记产物与生成基线")?;
    let mut result = serde_json::to_value(manifest)?;
    crate::canvas_diag::attach(workspace, &mut result)?;
    if kind == ArtifactKind::Document && crate::doc::document_template(&content).is_none() {
        result["structure_warnings"] = serde_json::json!([
            "未声明 template：按自由文档宽容登记，仅提示不阻断；可按需使用 prd-feature / prd-full / prd-logic 轻量骨架"
        ]);
    }
    Ok(result)
}

/// 确定性检查真实文件，宿主报告需提供执行者、摘要和证据。
pub fn check(
    workspace: &Workspace,
    id: &str,
    reports: Vec<CheckReport>,
    operation_id: &str,
) -> StudioResult<serde_json::Value> {
    if reports.iter().any(|report| report.preview) {
        return Err(StudioError::new(
            "PREVIEW_REPORT_REJECTED",
            "preview 报告只用于开发期自测，不能冒充 artifact_check 正式验收证据",
            "去掉 --preview 重新运行 verify-browser，并提交正式报告",
        ));
    }
    let mut manifest = read_manifest(workspace, id)?;
    verification::validate_manifest(&manifest)?;
    verification::verify_rule_contract(workspace, &manifest)?;
    validate_existing_template_prds(workspace, None)?;
    let content = workspace.read(&manifest.path)?;
    let paths = std::iter::once(manifest.path.clone())
        .chain(manifest.file_digests.keys().cloned())
        .collect();
    let current_files = collect_file_digests(workspace, manifest.kind, &manifest.path, paths)?;
    let current = artifact_digest(&current_files)?;
    if current != manifest.artifact_digest {
        return Err(StudioError::new(
            "STALE_ARTIFACT",
            id,
            "重新登记已修改的产物并执行检查",
        ));
    }
    for report in &reports {
        let mut reasons = Vec::new();
        if report.target_digest != current {
            reasons.push(format!(
                "report.target_digest expected={} actual={}",
                current, report.target_digest
            ));
        }
        if report.executor.trim().is_empty() {
            reasons.push("report.executor expected=非空 actual=空".into());
        }
        if report.check == "content" {
            reasons.push("report.check=content 由系统生成，不接受手填".into());
        }
        if !manifest.required_checks.contains(&report.check) {
            reasons.push(format!(
                "report.check={} 未登记，required_checks={:?}",
                report.check, manifest.required_checks
            ));
        }
        if report.status == CheckStatus::Passed && report.evidence.is_empty() {
            reasons.push("report.status=passed 但 evidence 为空（字段 report.evidence）".into());
        }
        if !reasons.is_empty() {
            return Err(StudioError::new(
                "INVALID_EVIDENCE",
                format!(
                    "report check={} 基础字段不符：{}",
                    report.check,
                    reasons.join("；")
                ),
                &format!(
                    "修正缺失字段并确保报告与截图位于 pm/artifacts/.evidence/{id}/，示例：{{\"check\":\"{}\",\"target_digest\":\"{}\",\"executor\":\"playwright\",\"status\":\"passed\",\"evidence\":[\"pm/artifacts/.evidence/{id}/{}.json\"]}}",
                    report.check, manifest.artifact_digest, report.check
                ),
            ));
        }
    }
    for mut report in reports {
        report.evidence_digests = verification::verify_report(workspace, &manifest, &report)?;
        manifest.reports.retain(|old| old.check != report.check);
        manifest.reports.push(report);
    }
    let mut findings = if manifest.kind == ArtifactKind::Prototype {
        let plan = manifest
            .prototype_plan
            .as_ref()
            .ok_or_else(|| StudioError::new("CONTENT_PLAN_REQUIRED", id, "重新登记原型内容计划"))?;
        if manifest.prototype_pages.is_empty() {
            prototype::inspect(&content, plan)?
        } else {
            let mut findings = Vec::new();
            for page in &plan.pages {
                let page_path = manifest.prototype_pages.get(&page.id).ok_or_else(|| {
                    StudioError::new("INVALID_CONTENT_PLAN", &page.id, "重新登记完整页面映射")
                })?;
                let page_plan = prototype::PrototypePlan {
                    pages: vec![page.clone()],
                    ..plan.clone()
                };
                findings.extend(prototype::inspect(&workspace.read(page_path)?, &page_plan)?);
            }
            findings
        }
    } else {
        Vec::new()
    };
    if manifest.kind == ArtifactKind::Prototype {
        for path in manifest
            .file_digests
            .keys()
            .filter(|path| path.ends_with(".html"))
        {
            findings.extend(prototype::inspect_links(
                &workspace.read(path)?,
                path,
                &manifest.file_digests,
            )?);
        }
    }
    let content_ok = !content.trim().is_empty() && findings.is_empty();
    manifest.reports.retain(|old| old.check != "content");
    manifest.reports.push(CheckReport {
        target_digest: current.clone(),
        executor: "pm-studio".into(),
        check: "content".into(),
        status: if content_ok {
            CheckStatus::Passed
        } else {
            CheckStatus::Failed
        },
        evidence: current_files.keys().cloned().collect(),
        limitations: findings
            .into_iter()
            .chain(["结构检查覆盖计划页面、业务文案与追溯，交互、视觉与可访问性由宿主执行".into()])
            .collect(),
        evidence_digests: current_files,
        preview: false,
    });
    save_manifest(workspace, &manifest, operation_id, "保存实际产物检查")?;
    status(workspace, id)
}

/// 当前状态通过输入和内容摘要推导，旧报告无法验证新文件。默认返回紧凑摘要态。
pub fn status(workspace: &Workspace, id: &str) -> StudioResult<serde_json::Value> {
    status_with_options(workspace, id, false)
}

/// 当 verbose=true 时返回全量 manifest（含 verification_cases 与 reports/evidence_digests）。
pub fn status_with_options(
    workspace: &Workspace,
    id: &str,
    verbose: bool,
) -> StudioResult<serde_json::Value> {
    let manifest = read_manifest(workspace, id)?;
    let inventory = memory::records(workspace)?;
    status_with_manifest(workspace, id, verbose, &manifest, &inventory)
}

/// resume 已读取全量知识目录，复用同一份 inventory 避免逐产物重复扫描。
pub(crate) fn status_with_inventory(
    workspace: &Workspace,
    id: &str,
    inventory: &BTreeMap<String, memory::ContextHit>,
) -> StudioResult<serde_json::Value> {
    let manifest = read_manifest(workspace, id)?;
    status_with_manifest(workspace, id, false, &manifest, inventory)
}

fn status_with_manifest(
    workspace: &Workspace,
    id: &str,
    verbose: bool,
    manifest: &ArtifactManifest,
    inventory: &BTreeMap<String, memory::ContextHit>,
) -> StudioResult<serde_json::Value> {
    let mut stale = manifest
        .input_digests
        .iter()
        .filter_map(|(id, expected)| {
            if inventory.get(id).is_some_and(|hit| &hit.digest == expected) {
                None
            } else {
                Some(id.clone())
            }
        })
        .collect::<Vec<_>>();
    let paths = std::iter::once(manifest.path.clone())
        .chain(manifest.file_digests.keys().cloned())
        .collect();
    let files = collect_file_digests(workspace, manifest.kind, &manifest.path, paths)?;
    let current = artifact_digest(&files)?;
    let mut verification_issues = Vec::new();
    if let Err(error) = verification::validate_manifest(manifest) {
        verification_issues.push(error.to_string());
    }
    if let Err(error) = verification::verify_rule_contract(workspace, manifest) {
        verification_issues.push(error.to_string());
    }
    let mut invalid_reports = BTreeSet::new();
    for path in files.keys() {
        if !manifest.file_digests.contains_key(path) {
            stale.push(path.clone());
        }
    }
    for (path, expected) in &manifest.file_digests {
        if files.get(path) != Some(expected) {
            stale.push(path.clone());
        }
    }
    if current != manifest.artifact_digest {
        stale.push(manifest.path.clone());
    }
    for report in &manifest.reports {
        if report.check != "content" {
            match verification::verify_report(workspace, manifest, report) {
                Ok(digests) if digests == report.evidence_digests => {}
                _ => {
                    invalid_reports.insert(report.check.clone());
                }
            }
        }
        for (path, expected) in &report.evidence_digests {
            if !workspace.exists(path)? || &digest(&workspace.read_bytes(path)?) != expected {
                stale.push(path.clone());
            }
        }
    }
    stale.sort();
    stale.dedup();
    let missing: Vec<String> = manifest
        .required_checks
        .iter()
        .filter(|required| {
            !manifest.reports.iter().any(|report| {
                &report.check == *required
                    && report.status == CheckStatus::Passed
                    && report.target_digest == current
                    && !invalid_reports.contains(&report.check)
            })
        })
        .cloned()
        .collect();
    let passed = stale.is_empty() && missing.is_empty() && verification_issues.is_empty();
    if verbose {
        return Ok(serde_json::json!({
            "id": id,
            "current": stale.is_empty(),
            "stale_inputs": stale,
            "missing_or_failed_checks": missing,
            "verification_issues": verification_issues,
            "passed": passed,
            "manifest": manifest
        }));
    }
    let report_summary: Vec<serde_json::Value> = manifest
        .reports
        .iter()
        .map(|report| {
            serde_json::json!({
                "check": report.check,
                "status": report.status,
                "executor": report.executor,
                "evidence_count": report.evidence_digests.len(),
            })
        })
        .collect();
    let compact_plan = manifest.prototype_plan.as_ref().map(|plan| {
        let pages: Vec<serde_json::Value> = plan
            .pages
            .iter()
            .map(|page| {
                serde_json::json!({
                    "id": page.id,
                    "primary_job": page.primary_job,
                })
            })
            .collect();
        serde_json::json!({ "pages": pages })
    });
    let mut compact_manifest = serde_json::json!({
        "id": manifest.id,
        "kind": manifest.kind,
        "path": manifest.path,
        "schema_version": manifest.schema_version,
        "artifact_digest": manifest.artifact_digest,
        "verification_digest": manifest.verification_digest,
        "required_checks": manifest.required_checks,
        "rule_contract": manifest.rule_contract,
        "prototype_pages": manifest.prototype_pages,
        "business_rule_count": manifest.business_rules.len(),
        "verification_case_count": manifest.verification_cases.len(),
        "report_summary": report_summary,
    });
    if let Some(plan) = compact_plan {
        compact_manifest["prototype_plan"] = plan;
    }
    Ok(serde_json::json!({
        "id": id,
        "current": stale.is_empty(),
        "stale_inputs": stale,
        "missing_or_failed_checks": missing,
        "verification_issues": verification_issues,
        "passed": passed,
        "manifest": compact_manifest,
        "hint": "传 verbose: true 查看完整 verification_cases 与 reports 明细"
    }))
}

/// 主文件与声明的源码、资源、页面快照共享一个验证基线，缺失文件留下失效标记。
fn collect_file_digests(
    workspace: &Workspace,
    kind: ArtifactKind,
    entry: &str,
    mut paths: BTreeSet<String>,
) -> StudioResult<BTreeMap<String, String>> {
    if kind == ArtifactKind::Prototype {
        crate::design::extend_files(workspace, entry, &mut paths)?;
    }
    if paths.is_empty() || paths.len() > 200 {
        return Err(StudioError::new(
            "SIZE_LIMIT",
            "产物文件集合必须包含 1 至 200 个路径",
            "按独立交付物拆分",
        ));
    }
    let mut files = BTreeMap::new();
    let mut bytes = 0;
    for path in &paths {
        let fingerprint = if workspace.exists(path)? {
            let content = workspace.read_bytes(path)?;
            bytes += content.len();
            if bytes > 64 * 1024 * 1024 {
                return Err(StudioError::new(
                    "SIZE_LIMIT",
                    "产物文件集合超过 64 MiB",
                    "按独立交付物拆分",
                ));
            }
            digest(&content)
        } else {
            String::new()
        };
        files.insert(path.clone(), fingerprint);
    }
    Ok(files)
}

/// 单文件继续使用其内容摘要，多文件使用有序路径与内容摘要集合。
fn artifact_digest(files: &BTreeMap<String, String>) -> StudioResult<String> {
    if files.len() == 1 {
        Ok(files.values().next().cloned().unwrap_or_default())
    } else {
        Ok(digest(&serde_json::to_vec(files)?))
    }
}

/// 求依赖闭包，返回需要重新生成或复核的记录及产物。
pub fn impact(workspace: &Workspace, changed: Vec<String>) -> StudioResult<serde_json::Value> {
    let inventory = memory::records(workspace)?;
    let mut affected: BTreeSet<String> = changed.into_iter().collect();
    loop {
        let size = affected.len();
        for hit in inventory.values() {
            if hit
                .record
                .source_refs
                .iter()
                .any(|id| affected.contains(id))
                || hit.record.relations.iter().any(|relation| {
                    matches!(
                        relation.kind,
                        memory::RelationKind::DependsOn | memory::RelationKind::DerivedFrom
                    ) && affected.contains(&relation.target)
                })
            {
                affected.insert(hit.id.clone());
            }
        }
        if size == affected.len() {
            break;
        }
    }
    let mut artifacts = Vec::new();
    for path in workspace.files(&workspace.data_path("manifests"))? {
        if !path.ends_with(".json") {
            continue;
        }
        let manifest: ArtifactManifest = serde_json::from_str(&workspace.read(&path)?)?;
        if manifest
            .input_digests
            .keys()
            .any(|id| affected.contains(id))
        {
            artifacts.push(manifest.id);
        }
    }
    Ok(
        serde_json::json!({"records":affected,"artifacts":artifacts,"limitation":"依赖完整性取决于真实引用登记，语义遗漏需业务审阅"}),
    )
}

/// 完成门禁经公开状态接口检查，任何失败或缺失都保留未完成。
pub fn ensure_delivered(workspace: &Workspace, ids: &[String]) -> StudioResult<()> {
    delivery_manifests(workspace, ids)?;
    for id in ids {
        if status(workspace, id)?["passed"] != true {
            return Err(StudioError::new(
                "DELIVERY_INCOMPLETE",
                id,
                "查看 artifact_check 状态，修复失效内容或补齐实际检查",
            ));
        }
    }
    Ok(())
}

fn delivery_manifests(
    workspace: &Workspace,
    ids: &[String],
) -> StudioResult<Vec<ArtifactManifest>> {
    let manifests = ids
        .iter()
        .map(|id| read_manifest(workspace, id))
        .collect::<StudioResult<Vec<_>>>()?;
    let document_contracts = manifests
        .iter()
        .filter(|manifest| manifest.kind == ArtifactKind::Document)
        .map(|manifest| &manifest.rule_contract)
        .collect::<BTreeSet<_>>();
    for manifest in &manifests {
        if manifest.kind == ArtifactKind::Prototype
            && !document_contracts.is_empty()
            && !document_contracts.contains(&manifest.rule_contract)
        {
            return Err(StudioError::new(
                "RULE_CONTRACT_MISMATCH",
                &manifest.id,
                "同一任务的原型须沿用对应文档的 rule_contract，不能独立缩减或改写规则",
            ));
        }
    }
    Ok(manifests)
}

/// `resume` 已为每个产物计算一次完整状态，完成门禁复用同一结果避免重复哈希。
pub(crate) fn ensure_delivered_with_statuses(
    workspace: &Workspace,
    ids: &[String],
    statuses: &BTreeMap<String, StudioResult<serde_json::Value>>,
) -> StudioResult<()> {
    delivery_manifests(workspace, ids)?;
    for id in ids {
        match statuses.get(id) {
            Some(Ok(status)) if status["passed"] == true => {}
            Some(Err(error)) => return Err(error.clone()),
            _ => {
                return Err(StudioError::new(
                    "DELIVERY_INCOMPLETE",
                    id,
                    "查看 artifact_check 状态，修复失效内容或补齐实际检查",
                ));
            }
        }
    }
    Ok(())
}

/// 复用 `delivery::status` 的原始结果生成紧凑状态，供 task_resume 一次计算。
pub(crate) fn progress_from_result(
    workspace: &Workspace,
    _id: &str,
    result: &StudioResult<serde_json::Value>,
) -> serde_json::Value {
    match result {
        Ok(result) => {
            let mut progress = serde_json::json!({
                "state": if result["passed"] == true { "verified" } else { "pending" },
                "path":result["manifest"]["path"], "kind":result["manifest"]["kind"],
                "rule_contract":result["manifest"]["rule_contract"],
                "missing_or_failed_checks":result["missing_or_failed_checks"],
                "stale_inputs":result["stale_inputs"], "verification_issues":result["verification_issues"]
            });
            if result["manifest"]["kind"] == "prototype"
                && let Some(path) = result["manifest"]["path"].as_str()
                && let Some(directory) = crate::design::prototype_directory(workspace, path)
            {
                progress["design_snapshot"] = serde_json::json!({"directory":directory});
            }
            progress
        }
        Err(error) => match error.code.as_str() {
            "ARTIFACT_UNREGISTERED" => serde_json::json!({"state":"unregistered"}),
            _ => serde_json::json!({"state":"unreadable","error_code":error.code}),
        },
    }
}

/// 接续只返回逐项结论，某个清单损坏时仍能接续其余部分。
pub(crate) fn progress(workspace: &Workspace, id: &str) -> serde_json::Value {
    progress_from_result(workspace, id, &status(workspace, id))
}

/// 任务的每条交付承诺必须对应实际运行的用例，避免只以来源存在完成验收。
pub fn ensure_acceptance(
    workspace: &Workspace,
    ids: &[String],
    criteria: &[String],
) -> StudioResult<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut coverage = BTreeSet::new();
    for id in ids {
        for case in read_manifest(workspace, id)?.verification_cases {
            coverage.extend(case.covers);
        }
    }
    for criterion in criteria {
        if !coverage.contains(&format!("acceptance:{criterion}")) {
            return Err(StudioError::new(
                "ACCEPTANCE_UNTESTED",
                criterion,
                "为契约验收登记实际用例，covers 使用 acceptance: 后接契约原文",
            ));
        }
    }
    Ok(())
}

pub fn read_manifest(workspace: &Workspace, id: &str) -> StudioResult<ArtifactManifest> {
    validate_id(id)?;
    let path = workspace.data_path(&format!("manifests/{id}.json"));
    if !workspace.exists(&path)? {
        return Err(StudioError::new(
            "ARTIFACT_UNREGISTERED",
            id,
            "尚未登记此产物。用 task_resume 核对契约和交付状态，取得真实文件后再用 artifact_register 登记。",
        ));
    }
    Ok(serde_json::from_str(&workspace.read(&path)?)?)
}

fn save_manifest(
    workspace: &Workspace,
    manifest: &ArtifactManifest,
    operation_id: &str,
    reason: &str,
) -> StudioResult<()> {
    workspace.commit(ChangeSet {
        operation_id: operation_id.into(),
        expected_revision: workspace.snapshot()?.revision,
        reason: reason.into(),
        changes: vec![FileChange {
            path: workspace.data_path(&format!("manifests/{}.json", manifest.id)),
            content: serde_json::to_string_pretty(manifest)?,
            encoding: None,
            deleted: false,
        }],
    })?;
    Ok(())
}
