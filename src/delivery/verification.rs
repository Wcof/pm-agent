//! 登记预期值，解析宿主的逐项观察并推导结果；不把宿主声明当独立执行证明。
use super::{ArtifactKind, ArtifactManifest, CheckReport, CheckStatus, prototype::PrototypePlan};
use crate::{
    contracts::{StudioError, StudioResult, digest, validate_id},
    workspace::Workspace,
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerificationCase {
    pub id: String,
    pub check: String,
    pub procedure: String,
    pub expected: serde_json::Value,
    pub covers: Vec<String>,
    #[serde(default)]
    pub assertions: Vec<Assertion>,
    /// 随包浏览器执行器读取的 UI 操作；其他宿主也须产生相同观察协议。
    #[serde(default)]
    pub steps: Vec<BrowserStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Assertion {
    pub id: String,
    pub pointer: String,
    pub operator: Comparison,
    pub operand: Operand,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    Equal,
    NotEqual,
    Contains,
    AtLeast,
    AtMost,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operand {
    Literal { value: serde_json::Value },
    Observation { pointer: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum BrowserStep {
    Open {
        page: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fixed_time_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timezone_id: Option<String>,
    },
    Click {
        selector: String,
    },
    Fill {
        selector: String,
        value: String,
    },
    Select {
        selector: String,
        value: String,
    },
    Check {
        selector: String,
    },
    Press {
        selector: String,
        key: String,
    },
    WaitFor {
        selector: String,
    },
    Reload,
    /// 仅推进本地模拟时钟，不伪装成真实服务等待。
    AdvanceTime {
        milliseconds: u64,
    },
    Observe {
        id: String,
        selector: String,
        storage_key: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        screenshot: Option<bool>,
    },
    Download {
        id: String,
        selector: String,
    },
    RequestExample {
        id: String,
        selector: String,
        language: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BusinessRule {
    pub id: String,
    pub source_refs: Vec<String>,
    pub decision: String,
    pub status: RuleStatus,
    pub actor: String,
    pub precondition: String,
    pub effect: String,
    pub failure: String,
    pub success_case: String,
    pub failure_case: Option<String>,
    /// 只读展示等确实没有拒绝路径时说明边界，不得用于略过权限和非法状态。
    pub no_failure_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RuleStatus {
    Decided,
    Assumed,
    Unresolved,
}

/// 原始观察独立于报告；摘要和用例绑定，错误参与整体判定。
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationLog {
    pub schema_version: u32,
    pub target_digest: String,
    pub verification_digest: String,
    pub executor: String,
    pub case_id: String,
    pub observations: serde_json::Value,
    pub errors: Vec<String>,
    pub attachments: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutObservation {
    page: String,
    viewport: String,
    width: u32,
    height: u32,
    document_width: u32,
    screenshot: String,
}

/// 审阅者记录实际画面；核心只核对覆盖、来源与附件，不能证明审美判断。
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct VisualReview {
    page: String,
    state: String,
    viewport: String,
    screenshot: String,
    design_ref: String,
    observation: String,
    blockers: Vec<String>,
}

/// 对计算证据摘要的同一份字节逐行解码，避免只凭文件头认定截图有效。
fn verify_screenshot(bytes: &[u8], path: &str, expected: Option<(u32, u32)>) -> StudioResult<()> {
    let malformed = |error: png::DecodingError| {
        invalid(format!("{path} 不是可完整解码的 PNG 截图（{error:?}）"))
    };
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().map_err(malformed)?;
    let size = reader.info().size();
    if let Some((width, height)) = expected
        && (width, height) != size
    {
        return Err(invalid(format!(
            "{path} 的截图与登记视口尺寸不符：字段 screenshot={path}，expected={}x{}，actual={}x{}",
            width, height, size.0, size.1
        )));
    }
    if u64::from(size.0) * u64::from(size.1) > 7680 * 4320 {
        return Err(invalid(format!(
            "{path} 超过单张截图像素上限：actual={}x{}，最大=7680x4320",
            size.0, size.1
        )));
    }
    while reader.next_row().map_err(malformed)?.is_some() {}
    reader.finish().map_err(malformed)
}

/// 布局由数值和实际截图核验，范围只来自已登记的目标视口。
fn verify_layout(
    screenshots: &mut BTreeMap<String, Option<(u32, u32)>>,
    page_shots: &mut Vec<(String, String, String)>,
    plan: &PrototypePlan,
    log: &ObservationLog,
) -> StudioResult<bool> {
    let layout: Vec<LayoutObservation> = serde_json::from_value(log.observations["layout"].clone())
        .map_err(|error| invalid(format!(
            "case_id={} 的布局检查缺少 observations.layout 数组（逐页逐目标视口的原始测量）：{error}",
            log.case_id
        )))?;
    let expected = plan
        .pages
        .iter()
        .flat_map(|page| {
            plan.viewports
                .iter()
                .map(move |viewport| (&page.id, &viewport.id))
        })
        .collect::<BTreeSet<_>>();
    let actual = layout
        .iter()
        .map(|row| (&row.page, &row.viewport))
        .collect::<BTreeSet<_>>();
    if actual != expected || layout.len() != expected.len() {
        return Err(invalid(format!(
            "case_id={} 布局测量缺少页面／目标视口或包含重复项：expected={expected:?}，actual={actual:?}，rows={}，expected_rows={}",
            log.case_id,
            layout.len(),
            expected.len()
        )));
    }
    let mut passed = true;
    for row in layout {
        let viewport = plan
            .viewports
            .iter()
            .find(|v| v.id == row.viewport)
            .ok_or_else(|| {
                invalid(format!(
                    "case_id={} 布局测量 viewport={} 未登记，expected 之一={:?}",
                    log.case_id,
                    row.viewport,
                    plan.viewports
                        .iter()
                        .map(|v| v.id.as_str())
                        .collect::<Vec<_>>()
                ))
            })?;
        if row.width != viewport.width
            || row.height != viewport.height
            || !log.attachments.contains(&row.screenshot)
        {
            return Err(invalid(format!(
                "case_id={} page={} viewport={} 布局测量不符：字段 width expected={} actual={}；字段 height expected={} actual={}；字段 screenshot={} bound={}（log.attachments 中{}）",
                log.case_id,
                row.page,
                row.viewport,
                viewport.width,
                row.width,
                viewport.height,
                row.height,
                row.screenshot,
                if log.attachments.contains(&row.screenshot) {
                    "是"
                } else {
                    "否"
                },
                if log.attachments.contains(&row.screenshot) {
                    "存在"
                } else {
                    "缺失"
                }
            )));
        }
        let dimensions = Some((row.width, row.height));
        if screenshots
            .insert(row.screenshot.clone(), dimensions)
            .is_some_and(|previous| previous != dimensions)
        {
            return Err(invalid(format!(
                "case_id={} 同一布局截图 {} 对应不同尺寸：expected={:?} actual={:?}",
                log.case_id,
                row.screenshot,
                screenshots.get(&row.screenshot),
                dimensions
            )));
        }
        page_shots.push((
            row.page.clone(),
            row.viewport.clone(),
            row.screenshot.clone(),
        ));
        passed &= row.document_width >= row.width && row.document_width <= row.width + 1;
    }
    Ok(passed)
}

/// 多页原型禁跨页抄同一张截图：同页同视口可复用，但不同页引用同一文件或全部哈希相同即作弊。
fn validate_page_screenshot_distinctness(
    workspace: &Workspace,
    plan: &PrototypePlan,
    page_shots: &[(String, String, String)],
) -> StudioResult<()> {
    if plan.pages.len() < 2 || page_shots.is_empty() {
        return Ok(());
    }
    let duplicate = || {
        StudioError::new(
            "DUPLICATE_PAGE_SCREENSHOTS",
            "多页原型的逐页截图完全相同",
            "为每个页面逐页拍摄真实、可区分的画面，不能复制同一张截图充数",
        )
    };
    let mut owner = BTreeMap::new();
    for (page, _, shot) in page_shots {
        if let Some(previous) = owner.insert(shot.as_str(), page.as_str())
            && previous != page.as_str()
        {
            return Err(duplicate());
        }
    }
    for viewport in &plan.viewports {
        let mut by_page: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for (page, vp, shot) in page_shots {
            if vp == &viewport.id {
                by_page
                    .entry(page.as_str())
                    .or_default()
                    .insert(digest(&workspace.read_bytes(shot)?));
            }
        }
        if by_page.len() >= 2 {
            let first = by_page.values().next().unwrap();
            if first.len() == 1 && by_page.values().all(|hashes| hashes == first) {
                return Err(duplicate());
            }
        }
    }
    Ok(())
}

/// 同页同视口声明多个状态时，不能把同一张截图（同路径或同字节哈希）当作每个状态的实际观察。
fn validate_state_screenshot_distinctness(
    workspace: &Workspace,
    grouped: &BTreeMap<(String, String), Vec<(String, String)>>,
) -> StudioResult<()> {
    for ((page, viewport), rows) in grouped {
        let states = rows
            .iter()
            .map(|(state, _)| state.as_str())
            .collect::<BTreeSet<_>>();
        if states.len() < 2 {
            continue;
        }
        let paths = rows
            .iter()
            .map(|(_, shot)| shot.as_str())
            .collect::<BTreeSet<_>>();
        let mut hashes = BTreeSet::new();
        for shot in &paths {
            hashes.insert(digest(&workspace.read_bytes(shot)?));
        }
        if paths.len() == 1 || hashes.len() == 1 {
            return Err(StudioError::new(
                "DUPLICATE_STATE_SCREENSHOTS",
                format!(
                    "页面 {} ({}) 的 {} 个状态全部复用同一张截图",
                    page,
                    viewport,
                    states.len()
                ),
                "为同一页面的不同状态先执行实际交互切换再分别截图，或只登记确实有独立视觉呈现的状态",
            ));
        }
    }
    Ok(())
}

fn normalized_visual_observation(
    page: &str,
    state: &str,
    viewport: &str,
    observation: &str,
) -> String {
    observation
        .replace(page, "")
        .replace(state, "")
        .replace(viewport, "")
        .to_lowercase()
        .chars()
        .filter(|character| {
            !character.is_whitespace()
                && !character.is_ascii_punctuation()
                && !matches!(
                    character,
                    '，' | '。'
                        | '、'
                        | '；'
                        | '：'
                        | '！'
                        | '？'
                        | '（'
                        | '）'
                        | '“'
                        | '”'
                        | '‘'
                        | '’'
                        | '《'
                        | '》'
                        | '—'
                        | '…'
                        | '·'
                )
        })
        .collect()
}

fn validate_visual_review_boilerplate(
    observations: &[(String, String, String, String)],
) -> StudioResult<()> {
    if observations.len() < 3 {
        return Ok(());
    }
    let mut counts = BTreeMap::<String, usize>::new();
    for (page, state, viewport, observation) in observations {
        *counts
            .entry(normalized_visual_observation(
                page,
                state,
                viewport,
                observation,
            ))
            .or_default() += 1;
    }
    let unique = counts.len();
    let max = counts.values().copied().max().unwrap_or(0);
    if unique == 1 || max * 100 > observations.len() * 80 {
        return Err(StudioError::new(
            "BOILERPLATE_VISUAL_REVIEW",
            "visual_reviews 逐页观察文案高度模板化重复",
            "请针对每个页面/状态的实际截图写出具体的视觉布局、信息密度、组件对齐与可读性观察，不得复制套话",
        ));
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExecutionEvidence {
    pub schema_version: u32,
    pub target_digest: String,
    pub verification_digest: String,
    pub executor: String,
    pub check: String,
    pub results: Vec<CaseResult>,
}

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CaseResult {
    pub case_id: String,
    /// null 表示未执行，不能作为成功值。
    pub actual: serde_json::Value,
    pub evidence: Vec<String>,
}

fn invalid(detail: impl Into<String>) -> StudioError {
    StudioError::new(
        "INVALID_EVIDENCE",
        detail,
        "按登记的 verification_cases 逐项提交实际值与证据（报告与截图须位于 pm/artifacts/.evidence/<id>/）；传 artifact_status(verbose:true) 可核对完整契约与指针",
    )
}

pub fn validate_manifest(manifest: &ArtifactManifest) -> StudioResult<()> {
    if manifest.schema_version != 3 {
        return Err(StudioError::new(
            "VERIFICATION_UPGRADE_REQUIRED",
            &manifest.id,
            "保留旧记录，补齐业务规则、目标视口、可复算断言和独立观察后重新登记和验证",
        ));
    }
    if manifest.verification_digest != contract_digest(manifest)? {
        return Err(invalid(
            "验收契约已改变，必须重新登记并执行，不能复用旧观察",
        ));
    }
    let required = match manifest.kind {
        ArtifactKind::Document => vec!["content", "business_review"],
        ArtifactKind::Prototype => vec![
            "content",
            "browser_interaction",
            "business_content",
            "accessibility",
            "visual",
            "layout",
        ],
        ArtifactKind::Implementation => vec!["content", "runtime_test"],
    };
    if required
        .iter()
        .any(|check| !manifest.required_checks.iter().any(|value| value == check))
    {
        return Err(invalid("缺少该类产物的必需检查"));
    }
    if manifest.kind == ArtifactKind::Prototype {
        let plan = manifest
            .prototype_plan
            .as_ref()
            .ok_or_else(|| invalid("缺少原型计划"))?;
        super::prototype::validate_plan(plan, &manifest.input_digests)?;
    }
    validate_rules(manifest)?;
    validate_cases(
        &manifest.required_checks,
        &manifest.verification_cases,
        manifest.prototype_plan.as_ref(),
    )
}

/// Bind observations to expectations, rules, scope and their source revisions as well as artifact bytes.
pub fn contract_digest(manifest: &ArtifactManifest) -> StudioResult<String> {
    Ok(digest(&serde_json::to_vec(&(
        &manifest.kind,
        &manifest.path,
        &manifest.rule_contract,
        &manifest.prototype_pages,
        &manifest.required_checks,
        &manifest.verification_cases,
        &manifest.business_rules,
        &manifest.prototype_plan,
        &manifest.input_digests,
    ))?))
}

pub fn validate_cases(
    checks: &[String],
    cases: &[VerificationCase],
    plan: Option<&PrototypePlan>,
) -> StudioResult<()> {
    if cases.is_empty() || cases.len() > 1000 {
        return Err(invalid("需要 1 至 1000 条预先登记的验收用例"));
    }
    let mut ids = BTreeSet::new();
    for case in cases {
        validate_id(&case.id)?;
        if !ids.insert(&case.id)
            || case.check == "content"
            || !checks.contains(&case.check)
            || case.procedure.trim().is_empty()
            || case.expected.is_null()
            || case
                .expected
                .as_str()
                .is_some_and(|text| text.trim().is_empty())
        {
            return Err(invalid(format!(
                "{} 用例重复、未绑定检查或缺少步骤和预期值",
                case.id
            )));
        }
        let mut expected = serde_json::Map::new();
        for assertion in &case.assertions {
            validate_id(&assertion.id)?;
            if !assertion.pointer.starts_with('/')
                || expected.insert(assertion.id.clone(), true.into()).is_some()
                || matches!(&assertion.operand, Operand::Observation { pointer } if !pointer.starts_with('/') || pointer == &assertion.pointer)
            {
                return Err(invalid(format!("{} 断言重复或观察路径非法", case.id)));
            }
        }
        if expected.is_empty() || case.expected != serde_json::Value::Object(expected) {
            return Err(invalid(format!(
                "{} 需要预先登记断言，expected 必须逐项要求 true",
                case.id
            )));
        }
        if matches!(
            case.check.as_str(),
            "browser_interaction" | "business_review" | "business_content"
        ) && !case
            .assertions
            .iter()
            .any(|assertion| match &assertion.operand {
                Operand::Literal { value } => concrete_value(value),
                Operand::Observation { pointer } => pointer != &assertion.pointer,
            })
        {
            return Err(invalid(format!(
                "{} 只有布尔结论或自比较，缺少可核对的业务值",
                case.id
            )));
        }
        let mut fixed_clock = false;
        for (index, step) in case.steps.iter().enumerate() {
            match step {
                BrowserStep::Open {
                    fixed_time_ms,
                    timezone_id,
                    ..
                } => {
                    if (index > 0 && (fixed_time_ms.is_some() || timezone_id.is_some()))
                        || fixed_time_ms.is_some_and(|t| t.unsigned_abs() > 8_640_000_000_000_000)
                        || timezone_id.as_ref().is_some_and(|tz| tz.trim().is_empty())
                    {
                        return Err(invalid("仅首个 open 可指定有效时钟与时区"));
                    }
                    fixed_clock |= fixed_time_ms.is_some();
                }
                BrowserStep::AdvanceTime { .. } if fixed_clock => {
                    return Err(invalid("固定时钟不能与 advance_time 混用"));
                }
                _ => {}
            }
        }
        if case.check == "browser_interaction" {
            if !matches!(case.steps.first(), Some(BrowserStep::Open { .. })) {
                return Err(invalid(format!("{} 缺少从 open 开始的可执行步骤", case.id)));
            }
            let mut observations = BTreeSet::new();
            for step in &case.steps {
                match step {
                    BrowserStep::Observe { id, .. }
                    | BrowserStep::Download { id, .. }
                    | BrowserStep::RequestExample { id, .. } => {
                        validate_id(id)?;
                        if id.starts_with('_') || !observations.insert(id.as_str()) {
                            return Err(invalid("观察 ID 重复或使用保留前缀"));
                        }
                    }
                    BrowserStep::AdvanceTime { milliseconds }
                        if *milliseconds == 0 || *milliseconds > 31_536_000_000 =>
                    {
                        return Err(invalid("推进时间须为 1 毫秒至 365 天"));
                    }
                    _ => {}
                }
            }
            for assertion in &case.assertions {
                let mut pointers = vec![assertion.pointer.as_str()];
                if let Operand::Observation { pointer } = &assertion.operand {
                    pointers.push(pointer);
                }
                if pointers
                    .iter()
                    .any(|pointer| !observations.contains(pointer.split('/').nth(1).unwrap_or("")))
                {
                    return Err(invalid(format!("{} 断言没有对应的采集步骤", case.id)));
                }
            }
        }
    }
    for check in checks.iter().filter(|check| check.as_str() != "content") {
        if !cases.iter().any(|case| &case.check == check) {
            return Err(invalid(format!("{check} 缺少验收用例")));
        }
    }
    if let Some(plan) = plan {
        for journey in &plan.journeys {
            require_coverage(
                cases,
                "browser_interaction",
                &format!("journey:{}", journey.id),
            )?;
        }
        for page in &plan.pages {
            for check in ["business_content", "accessibility", "visual"] {
                require_coverage(cases, check, &format!("page:{}", page.id))?;
            }
        }
    }
    Ok(())
}

/// 具体业务观察须含字符串或数值，布尔结论本身不能作为行为证据。
fn concrete_value(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(text) => !text.trim().is_empty(),
        serde_json::Value::Number(_) => true,
        serde_json::Value::Array(values) => values.iter().any(concrete_value),
        serde_json::Value::Object(values) => values.values().any(concrete_value),
        _ => false,
    }
}

/// 规则清单独立于用例绑定，文档和原型必须采用同一完整定义。
pub fn verify_rule_contract(
    workspace: &Workspace,
    manifest: &ArtifactManifest,
) -> StudioResult<()> {
    if manifest.kind == ArtifactKind::Implementation {
        return Ok(());
    }
    let path = manifest
        .rule_contract
        .as_ref()
        .ok_or_else(|| invalid("缺少共享 rule_contract，旧产物须重新登记验证"))?;
    if !path.starts_with(&workspace.data_path("artifacts/"))
        || !manifest.file_digests.contains_key(path)
    {
        return Err(invalid("rule_contract 必须是已登记的 artifacts 文件"));
    }
    let definitions: Vec<serde_json::Value> = serde_json::from_slice(&workspace.read_bytes(path)?)
        .map_err(|_| invalid("rule_contract 必须为完整规则定义的 JSON 数组"))?;
    let mut expected = BTreeMap::new();
    for rule in &manifest.business_rules {
        let mut value = serde_json::to_value(rule)?;
        if let Some(fields) = value.as_object_mut() {
            for key in ["success_case", "failure_case", "no_failure_reason"] {
                fields.remove(key);
            }
        }
        expected.insert(rule.id.clone(), value);
    }
    let mut actual = BTreeMap::new();
    for value in definitions {
        let id = value["id"]
            .as_str()
            .ok_or_else(|| invalid("规则定义缺少 ID"))?
            .to_owned();
        if actual.insert(id, value).is_some() {
            return Err(invalid("规则定义 ID 重复"));
        }
    }
    if actual != expected {
        return Err(invalid(
            "登记规则与 rule_contract 的完整 ID 集合或定义不一致",
        ));
    }
    Ok(())
}

/// 规则连接需求来源与实际正反用例；正文语义是否充分仍需业务审查。
pub fn validate_rules(manifest: &ArtifactManifest) -> StudioResult<()> {
    if manifest.kind != ArtifactKind::Implementation && manifest.business_rules.is_empty() {
        return Err(invalid("文档与原型必须登记本次承诺的业务规则"));
    }
    let check = if manifest.kind == ArtifactKind::Prototype {
        "browser_interaction"
    } else {
        "business_review"
    };
    let mut ids = BTreeSet::new();
    for rule in &manifest.business_rules {
        validate_id(&rule.id)?;
        let covered = |id: &str| {
            manifest.verification_cases.iter().any(|case| {
                case.id == id
                    && case.check == check
                    && case.covers.contains(&format!("rule:{}", rule.id))
            })
        };
        if !ids.insert(&rule.id)
            || rule.source_refs.is_empty()
            || rule
                .source_refs
                .iter()
                .any(|id| !manifest.input_digests.contains_key(id))
            || [
                &rule.decision,
                &rule.actor,
                &rule.precondition,
                &rule.effect,
                &rule.failure,
            ]
            .iter()
            .any(|s| s.trim().is_empty())
            || !covered(&rule.success_case)
            || match &rule.failure_case {
                Some(id) => {
                    id == &rule.success_case || !covered(id) || rule.no_failure_reason.is_some()
                }
                None => rule
                    .no_failure_reason
                    .as_ref()
                    .is_none_or(|s| s.trim().is_empty()),
            }
        {
            return Err(invalid(format!(
                "{} 业务规则缺少来源、确定行为或关联的正反用例",
                rule.id
            )));
        }
        if rule.status == RuleStatus::Unresolved {
            return Err(invalid(format!(
                "{} 关键业务决定未确定，不能声明交付完成",
                rule.id
            )));
        }
    }
    Ok(())
}

/// 只从原始观察求值；缺失路径与类型不符都是失败，不按真值转换。
pub fn evaluate_assertions(
    case: &VerificationCase,
    observations: &serde_json::Value,
) -> serde_json::Value {
    let values = case
        .assertions
        .iter()
        .map(|assertion| {
            let left = observations.pointer(&assertion.pointer);
            let right = match &assertion.operand {
                Operand::Literal { value } => Some(value),
                Operand::Observation { pointer } => observations.pointer(pointer),
            };
            let passed = match (left, right) {
                (Some(left), Some(right)) => match assertion.operator {
                    Comparison::Equal => left == right,
                    Comparison::NotEqual => !left.is_null() && !right.is_null() && left != right,
                    Comparison::Contains => match (left, right) {
                        (serde_json::Value::String(left), serde_json::Value::String(right)) => {
                            left.contains(right)
                        }
                        (serde_json::Value::Array(left), right) => left.contains(right),
                        _ => false,
                    },
                    Comparison::AtLeast => left
                        .as_f64()
                        .zip(right.as_f64())
                        .is_some_and(|(a, b)| a >= b),
                    Comparison::AtMost => left
                        .as_f64()
                        .zip(right.as_f64())
                        .is_some_and(|(a, b)| a <= b),
                },
                _ => false,
            };
            (assertion.id.clone(), serde_json::Value::Bool(passed))
        })
        .collect();
    serde_json::Value::Object(values)
}

fn require_coverage(cases: &[VerificationCase], check: &str, target: &str) -> StudioResult<()> {
    if !cases
        .iter()
        .any(|case| case.check == check && case.covers.iter().any(|value| value == target))
    {
        return Err(invalid(format!("{check} 未覆盖 {target}")));
    }
    Ok(())
}

/// evidence 首项是唯一结构化执行报告；其余为日志、截图或下载文件。
pub fn verify_report(
    workspace: &Workspace,
    manifest: &ArtifactManifest,
    report: &CheckReport,
) -> StudioResult<BTreeMap<String, String>> {
    let path = report
        .evidence
        .first()
        .ok_or_else(|| invalid("缺少结构化执行报告"))?;
    let bytes = workspace.read_bytes(path)?;
    let execution: ExecutionEvidence = serde_json::from_slice(&bytes)
        .map_err(|_| invalid(format!("{path} 不是受支持的逐项执行报告")))?;
    let mut identity_mismatches = Vec::new();
    if execution.schema_version != 2 {
        identity_mismatches.push(format!(
            "execution.schema_version expected=2 actual={}",
            execution.schema_version
        ));
    }
    if execution.target_digest != manifest.artifact_digest {
        identity_mismatches.push(format!(
            "execution.target_digest expected={} actual={}",
            manifest.artifact_digest, execution.target_digest
        ));
    }
    if execution.verification_digest != manifest.verification_digest {
        identity_mismatches.push(format!(
            "execution.verification_digest expected={} actual={}",
            manifest.verification_digest, execution.verification_digest
        ));
    }
    if report.target_digest != manifest.artifact_digest {
        identity_mismatches.push(format!(
            "report.target_digest expected={} actual={}",
            manifest.artifact_digest, report.target_digest
        ));
    }
    if execution.check != report.check {
        identity_mismatches.push(format!(
            "execution.check expected={} actual={}",
            report.check, execution.check
        ));
    }
    if execution.executor != report.executor {
        identity_mismatches.push(format!(
            "execution.executor expected={} actual={}",
            report.executor, execution.executor
        ));
    }
    if report.executor.trim().is_empty() {
        identity_mismatches.push("report.executor expected=非空 actual=空".into());
    }
    if !identity_mismatches.is_empty() {
        return Err(invalid(format!(
            "执行报告身份／摘要不匹配：{}",
            identity_mismatches.join("；")
        )));
    }
    let cases = manifest
        .verification_cases
        .iter()
        .filter(|case| case.check == report.check)
        .map(|case| (case.id.as_str(), case))
        .collect::<BTreeMap<_, _>>();
    if cases.is_empty() || execution.results.len() != cases.len() {
        let actual_ids = execution
            .results
            .iter()
            .map(|result| result.case_id.as_str())
            .collect::<Vec<_>>();
        let expected_ids = cases.keys().copied().collect::<Vec<_>>();
        let missing = expected_ids
            .iter()
            .filter(|id| !actual_ids.contains(id))
            .copied()
            .collect::<Vec<_>>();
        let unexpected = actual_ids
            .iter()
            .filter(|id| !cases.contains_key(**id))
            .copied()
            .collect::<Vec<_>>();
        return Err(invalid(format!(
            "执行报告必须覆盖 check={} 的全部用例：expected case_id={expected_ids:?}，actual case_id={actual_ids:?}，missing={missing:?}，unexpected={unexpected:?}",
            report.check
        )));
    }
    let mut seen = BTreeSet::new();
    let mut failed = false;
    let mut unavailable = false;
    let mut assertion_failures: Vec<String> = Vec::new();
    let mut visual_coverage = BTreeSet::new();
    let mut screenshots = BTreeMap::new();
    let mut page_shots: Vec<(String, String, String)> = Vec::new();
    let mut visual_state_shots: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();
    let mut visual_observations: Vec<(String, String, String, String)> = Vec::new();
    let mut paths = report.evidence.iter().cloned().collect::<BTreeSet<_>>();
    for result in &execution.results {
        let case = cases.get(result.case_id.as_str()).ok_or_else(|| {
            invalid(format!(
                "case_id={} 未在 verification_cases 中登记，expected case_id 之一={:?}",
                result.case_id,
                cases.keys().copied().collect::<Vec<_>>()
            ))
        })?;
        if !seen.insert(&result.case_id) || result.evidence.is_empty() {
            return Err(invalid(format!(
                "case_id={} 的逐项结果重复或缺少实际证据：字段 results[case_id].evidence 必须非空且每个 case_id 只出现一次",
                result.case_id
            )));
        }
        let observation_path = &result.evidence[0];
        if observation_path == path {
            return Err(invalid(format!(
                "case_id={} 执行报告不能引用自身充当原始观察：字段 evidence[0]={} 与 report.evidence[0] 相同",
                result.case_id, observation_path
            )));
        }
        let log: ObservationLog = serde_json::from_slice(&workspace.read_bytes(observation_path)?)
            .map_err(|error| {
                invalid(format!(
                    "case_id={} 的 {observation_path} 缺少独立结构化观察：字段 observations 必须存在且满足 ObservationLog schema（{error}）",
                    result.case_id
                ))
            })?;
        if log.schema_version != 1
            || log.target_digest != manifest.artifact_digest
            || log.verification_digest != manifest.verification_digest
            || log.executor != execution.executor
            || log.case_id != case.id
            || log
                .attachments
                .iter()
                .any(|p| p == path || p == observation_path)
        {
            let mut mismatches = Vec::new();
            if log.schema_version != 1 {
                mismatches.push(format!(
                    "log.schema_version expected=1 actual={}",
                    log.schema_version
                ));
            }
            if log.target_digest != manifest.artifact_digest {
                mismatches.push(format!(
                    "log.target_digest expected={} actual={}",
                    manifest.artifact_digest, log.target_digest
                ));
            }
            if log.verification_digest != manifest.verification_digest {
                mismatches.push(format!(
                    "log.verification_digest expected={} actual={}",
                    manifest.verification_digest, log.verification_digest
                ));
            }
            if log.executor != execution.executor {
                mismatches.push(format!(
                    "log.executor expected={} actual={}",
                    execution.executor, log.executor
                ));
            }
            if log.case_id != case.id {
                mismatches.push(format!(
                    "log.case_id expected={} actual={}",
                    case.id, log.case_id
                ));
            }
            if log
                .attachments
                .iter()
                .any(|value| value == path || value == observation_path)
            {
                mismatches.push("log.attachments 引用了 report 或 observation 自身".into());
            }
            return Err(invalid(format!(
                "case_id={} 原始观察身份、摘要不符或证据自引用：{}",
                result.case_id,
                mismatches.join("；")
            )));
        }
        let actual = if log.observations.is_null() {
            serde_json::Value::Null
        } else {
            evaluate_assertions(case, &log.observations)
        };
        if result.actual != actual {
            return Err(invalid(format!(
                "case_id={} 的 result.actual 与原始观察重算结果不一致：expected={} actual={}",
                case.id, actual, result.actual
            )));
        }
        if let (Some(values), Some(expected)) = (actual.as_object(), case.expected.as_object()) {
            for assertion in &case.assertions {
                let got = values
                    .get(&assertion.id)
                    .and_then(serde_json::Value::as_bool);
                let wanted = expected
                    .get(&assertion.id)
                    .and_then(serde_json::Value::as_bool);
                if got != wanted || got == Some(false) {
                    assertion_failures.push(format!(
                        "case_id={} assertion_id={} pointer={} operator={:?} expected={} actual={} observation_value={}",
                        case.id,
                        assertion.id,
                        assertion.pointer,
                        assertion.operator,
                        expected
                            .get(&assertion.id)
                            .cloned()
                            .unwrap_or(serde_json::Value::Null),
                        values
                            .get(&assertion.id)
                            .cloned()
                            .unwrap_or(serde_json::Value::Null),
                        log.observations
                            .pointer(&assertion.pointer)
                            .cloned()
                            .unwrap_or(serde_json::Value::Null)
                    ));
                }
            }
        }
        unavailable |= actual.is_null();
        failed |= !log.errors.is_empty() || (!actual.is_null() && actual != case.expected);
        if !actual.is_null() {
            if matches!(
                report.check.as_str(),
                "browser_interaction" | "business_review" | "business_content"
            ) && !case.assertions.iter().any(|assertion| {
                log.observations
                    .pointer(&assertion.pointer)
                    .is_some_and(concrete_value)
            }) {
                failed = true;
            }
            if report.check == "browser_interaction"
                && log.observations["_execution"] != serde_json::to_value(&case.steps)?
            {
                failed = true;
            }
            if report.check == "browser_interaction" {
                let advances = case
                    .steps
                    .iter()
                    .filter_map(|step| match step {
                        BrowserStep::AdvanceTime { milliseconds } => Some(*milliseconds),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                if !advances.is_empty() {
                    let clock = log.observations["_clock"].as_array();
                    if clock.is_none_or(|rows| rows.len() != advances.len()) {
                        failed = true;
                    }
                    for (row, milliseconds) in clock.into_iter().flatten().zip(advances) {
                        let elapsed = row["after"]
                            .as_u64()
                            .zip(row["before"].as_u64())
                            .and_then(|(after, before)| after.checked_sub(before));
                        if row["milliseconds"] != milliseconds
                            || elapsed.is_none_or(|value| value < milliseconds)
                        {
                            failed = true;
                        }
                    }
                }
            }
            if report.check == "business_review" {
                let citations = log.observations["citations"].as_array();
                if citations.is_none_or(Vec::is_empty)
                    || log.observations["rationale"]
                        .as_str()
                        .is_none_or(|text| text.trim().is_empty())
                {
                    failed = true;
                }
                for citation in citations.into_iter().flatten() {
                    let (Some(path), Some(quote)) =
                        (citation["path"].as_str(), citation["quote"].as_str())
                    else {
                        failed = true;
                        continue;
                    };
                    if !manifest.file_digests.contains_key(path)
                        || quote.trim().is_empty()
                        || !workspace.read(path)?.contains(quote)
                    {
                        failed = true;
                    }
                }
            }
            if report.check == "visual" {
                let plan = manifest
                    .prototype_plan
                    .as_ref()
                    .ok_or_else(|| invalid("视觉检查缺少原型计划"))?;
                let reviews: Vec<VisualReview> =
                    serde_json::from_value(log.observations["visual_reviews"].clone())
                        .map_err(|error| {
                            invalid(format!(
                                "case_id={} 视觉检查需要 observations.visual_reviews 的逐页／状态／视口实际画面观察（{error}）",
                                log.case_id
                            ))
                        })?;
                if reviews.is_empty() {
                    return Err(invalid(format!(
                        "case_id={} 视觉用例缺少实际画面观察：字段 observations.visual_reviews 为空",
                        log.case_id
                    )));
                }
                for row in &reviews {
                    let mut reasons = Vec::new();
                    if !case.covers.contains(&format!("page:{}", row.page)) {
                        reasons.push(format!("covers 缺少 page:{}", row.page));
                    }
                    if !plan
                        .pages
                        .iter()
                        .any(|page| page.id == row.page && page.states.contains(&row.state))
                    {
                        reasons.push(format!("page={} state={} 未登记", row.page, row.state));
                    }
                    if !plan
                        .viewports
                        .iter()
                        .any(|viewport| viewport.id == row.viewport)
                    {
                        reasons.push(format!("viewport={} 未登记", row.viewport));
                    }
                    if !plan.design_refs.contains(&row.design_ref) {
                        reasons.push(format!("design_ref={} 不在 design_refs", row.design_ref));
                    }
                    if row.observation.trim().is_empty() {
                        reasons.push("observation 为空".into());
                    }
                    if !log.attachments.contains(&row.screenshot) {
                        reasons.push(format!("attachments 未绑定 screenshot={}", row.screenshot));
                    }
                    if !reasons.is_empty() {
                        return Err(invalid(format!(
                            "case_id={} page={} state={} viewport={} 的 visual_reviews 不符：{}",
                            log.case_id,
                            row.page,
                            row.state,
                            row.viewport,
                            reasons.join("；")
                        )));
                    }
                    let viewport = plan
                        .viewports
                        .iter()
                        .find(|v| v.id == row.viewport)
                        .ok_or_else(|| {
                            invalid(format!(
                                "case_id={} 未知视觉视口={}",
                                log.case_id, row.viewport
                            ))
                        })?;
                    let dimensions = Some((viewport.width, viewport.height));
                    if screenshots
                        .insert(row.screenshot.clone(), dimensions)
                        .is_some_and(|previous| previous != dimensions)
                    {
                        return Err(invalid(format!(
                            "case_id={} 同一视觉截图 {} 不能对应不同尺寸：previous={:?} actual={:?}",
                            log.case_id,
                            row.screenshot,
                            screenshots.get(&row.screenshot),
                            dimensions
                        )));
                    }
                    visual_coverage.insert((
                        row.page.clone(),
                        row.state.clone(),
                        row.viewport.clone(),
                    ));
                    page_shots.push((
                        row.page.clone(),
                        row.viewport.clone(),
                        row.screenshot.clone(),
                    ));
                    visual_state_shots
                        .entry((row.page.clone(), row.viewport.clone()))
                        .or_default()
                        .push((row.state.clone(), row.screenshot.clone()));
                    visual_observations.push((
                        row.page.clone(),
                        row.state.clone(),
                        row.viewport.clone(),
                        row.observation.clone(),
                    ));
                    failed |= !row.blockers.is_empty();
                }
            }
        }
        if report.check == "layout" && !actual.is_null() {
            let plan = manifest
                .prototype_plan
                .as_ref()
                .ok_or_else(|| invalid("布局检查缺少原型计划"))?;
            failed |= !verify_layout(&mut screenshots, &mut page_shots, plan, &log)?;
        }
        paths.extend(log.attachments);
        paths.extend(result.evidence.iter().cloned());
    }
    if matches!(report.check.as_str(), "layout" | "visual") && !unavailable {
        let plan = manifest
            .prototype_plan
            .as_ref()
            .ok_or_else(|| invalid("页面截图去重缺少原型计划"))?;
        validate_page_screenshot_distinctness(workspace, plan, &page_shots)?;
    }
    if report.check == "visual" && !unavailable {
        validate_state_screenshot_distinctness(workspace, &visual_state_shots)?;
        validate_visual_review_boilerplate(&visual_observations)?;
        let plan = manifest
            .prototype_plan
            .as_ref()
            .ok_or_else(|| invalid("视觉检查缺少原型计划"))?;
        let expected = plan
            .pages
            .iter()
            .flat_map(|page| {
                page.states.iter().flat_map(move |state| {
                    plan.viewports
                        .iter()
                        .map(move |viewport| (page.id.clone(), state.clone(), viewport.id.clone()))
                })
            })
            .collect::<BTreeSet<_>>();
        if visual_coverage != expected {
            return Err(invalid("视觉观察未覆盖全部页面／已登记状态／目标视口"));
        }
    }
    let derived = if failed {
        CheckStatus::Failed
    } else if unavailable {
        CheckStatus::Unavailable
    } else {
        CheckStatus::Passed
    };
    if report.status != derived {
        let detail = if assertion_failures.is_empty() {
            format!(
                "声明结果与逐项实际值推导结果冲突：report.status={:?}，derived={:?}；检查 log.errors、缺失 observations 字段或视觉／布局截图绑定",
                report.status, derived
            )
        } else {
            format!(
                "声明结果与逐项实际值推导结果冲突：report.status={:?}，derived={:?}；断言未通过：{}",
                report.status,
                derived,
                assertion_failures.join("；")
            )
        };
        return Err(invalid(detail));
    }
    if paths.len() > 200 {
        return Err(invalid("单次报告最多 200 个证据文件"));
    }
    let mut digests = BTreeMap::new();
    let mut total_bytes = 0;
    for path in paths {
        let bytes = workspace.read_bytes(&path)?;
        total_bytes += bytes.len();
        if bytes.is_empty() || total_bytes > 64 * 1024 * 1024 {
            return Err(invalid("证据不能为空，总大小不得超过 64 MiB"));
        }
        if let Some(expected) = screenshots.get(&path) {
            verify_screenshot(&bytes, &path, *expected)?;
        }
        digests.insert(path, digest(&bytes));
    }
    Ok(digests)
}
