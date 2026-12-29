use crate::{
    capabilities::{self, HostCapability},
    contracts::{FileChange, StudioResult, validate_id},
    delivery::{self, CheckReport},
    memory::{self, KnowledgeRecord},
    workflow::{Stage, StageResult, TaskContract, TaskStatus},
    workspace::ProjectConfig,
};
use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

/// 单次执行的声明关联；不替代任务身份、修订或授权。
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunTrace {
    pub task_id: String,
    pub run_id: String,
}

/// 统一校验工具参数中的观测信封，未知字段和非法 ID 在业务执行前拒绝。
pub fn trace_context(arguments: &Value) -> StudioResult<Option<RunTrace>> {
    let Some(value) = arguments.get("_trace") else {
        return Ok(None);
    };
    let trace: RunTrace = serde_json::from_value(value.clone())?;
    validate_id(&trace.task_id)?;
    validate_id(&trace.run_id)?;
    Ok(Some(trace))
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenInput {
    pub initialize: Option<ProjectConfig>,
    #[schemars(length(min = 1, max = 512))]
    pub query: Option<String>,
    #[schemars(range(min = 256, max = 20000))]
    pub context_budget: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchInput {
    pub query: String,
    pub limit: usize,
    pub budget: usize,
    #[serde(default)]
    pub include_personal: bool,
    #[serde(default)]
    pub include_history: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContextReadInput {
    pub id: String,
    #[serde(default)]
    pub check_original: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IdInput {
    pub id: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MethodSearch {
    pub query: String,
    pub limit: usize,
    #[serde(default, skip_serializing_if = "crate::contracts::is_false")]
    pub include_steps: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MethodRead {
    pub id: String,
    pub version: Option<String>,
    pub reference: Option<String>,
    /// full | outline | section（默认 full）。
    #[serde(default)]
    pub mode: Option<String>,
    /// mode=section 时按标题模糊/前缀取节。
    #[serde(default)]
    pub heading: Option<String>,
    /// mode=section 时按 [start, end] 的 1-based 行号取节。
    #[serde(default)]
    pub line_range: Option<Vec<u64>>,
    /// 显式截断上限（按 Unicode 字符计）；超大全文默认安全截断至 12,000 字符。
    #[serde(default)]
    pub max_chars: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Mutation<T> {
    pub operation_id: String,
    pub expected_revision: String,
    pub input: T,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartInput {
    pub id: String,
    pub contract: TaskContract,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckpointInput {
    pub id: String,
    pub task_revision: u64,
    pub stage: Stage,
    pub result: StageResult,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviseInput {
    pub id: String,
    pub task_revision: u64,
    pub contract: TaskContract,
    /// v5.2 DSH-05c：范围变更依据（用户认可的原话/决定）；缺省视为未提供依据。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusInput {
    pub id: String,
    pub task_revision: u64,
    pub status: TaskStatus,
    pub reason: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FinishInput {
    pub id: String,
    pub task_revision: u64,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangesInput {
    pub operation_id: String,
    pub expected_revision: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub records: Vec<KnowledgeRecord>,
    /// 新知识编号到单层业务模块名的映射。
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub modules: std::collections::BTreeMap<String, String>,
    /// 只允许独立、已获分享授权的摘录，须显式 auto_apply。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adoption: Option<memory::provenance::Adoption>,
    #[serde(default)]
    pub artifacts: Vec<FileChange>,
    /// true 时直接走 M1 事务原子提交，不残留 prepared 文件；默认 false 保持两步兼容。
    #[serde(default)]
    pub auto_apply: Option<bool>,
    /// 可选：传入已准备操作 ID 时直接提交该预览（兼容旧 changes_apply 工具）。
    #[serde(default)]
    pub apply_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckInput {
    pub id: String,
    pub reports: Vec<CheckReport>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArtifactStatusInput {
    pub id: String,
    #[serde(default)]
    pub verbose: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImpactInput {
    pub changed: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilityInput {
    pub needs: Vec<String>,
    pub available: Vec<HostCapability>,
    #[serde(default)]
    pub setup_plans: Vec<capabilities::SetupPlan>,
}

/// 搜索完整工具目录：按工具名、中文描述或分类关键词匹配。
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolSearchInput {
    /// 一次批量查书的工具名（最多 12 个；命中即返回完整 Schema 与 examples）。
    #[serde(default)]
    pub names: Option<Vec<String>>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub include_schema: Option<bool>,
    /// true 时一并列出已退居隐藏别名的 18 个历史兼容工具名。
    #[serde(default)]
    pub include_deprecated: Option<bool>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// 合并后的个人待办操作：action 为 create | update。
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchTodoInput {
    /// create | update
    pub action: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub plugin: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub due: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub source_ref: Option<String>,
}

/// 合并后的工作台收件箱操作：action 为 add | read | unread | archive | unarchive。
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchInboxInput {
    /// add | read | unread | archive | unarchive
    pub action: String,
    /// 通知操作时的 key（plugin:id）。
    #[serde(default)]
    pub id: Option<String>,
    /// 新增消息标题。
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub link: Option<String>,
}

/// 合并后的 V1 导入入口：action 为 discover | prepare。
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct V1ImportInput {
    /// discover | prepare
    pub action: String,
    #[serde(default)]
    pub rules_file: Option<String>,
    #[serde(default)]
    pub artifact_root: Option<String>,
    #[serde(default)]
    pub operation_id: Option<String>,
    #[serde(default)]
    pub expected_revision: Option<String>,
    #[serde(default)]
    pub paths: Option<Vec<String>>,
    #[serde(default)]
    pub captured_at: Option<String>,
}

/// 合并后的工作台插件管理：action 为 list | install | set_enabled | remove。
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPluginManageInput {
    /// list | install | set_enabled | remove
    pub action: String,
    /// action=install 时的本地插件目录绝对路径。
    #[serde(default)]
    pub source: Option<String>,
    /// action=set_enabled/remove 时的插件 ID。
    #[serde(default)]
    pub id: Option<String>,
    /// action=set_enabled 时的目标状态。
    #[serde(default)]
    pub enabled: Option<bool>,
}

/// 合并后的工作台插件使用：action 为 call | tools | skill_read。
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPluginUseInput {
    /// call | tools | skill_read
    pub action: String,
    /// 插件 ID。
    pub plugin: String,
    /// action=call 时的工具名。
    #[serde(default)]
    pub tool: Option<String>,
    /// action=call 时的参数对象。
    #[serde(default)]
    pub input: Option<serde_json::Map<String, Value>>,
    /// action=tools 时 true 刷新缓存。
    #[serde(default)]
    pub refresh: Option<bool>,
    /// action=skill_read 时的 skill ID。
    #[serde(default)]
    pub skill: Option<String>,
    /// action=skill_read 时的参考文件相对路径。
    #[serde(default)]
    pub reference: Option<String>,
}

/// 目录按名调用入口：name 为目标共享工具名，arguments 为原工具参数。
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolCallInput {
    pub name: String,
    #[serde(default)]
    pub arguments: Option<Value>,
}

/// Schema 与分发从同一个请求枚举生成（42 个标准工具），避免两份接口定义漂移。
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "tool",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Request {
    /// 只读设计概览（画板、连线、资源、指纹、未处理反馈）。
    DesignSnapshot(crate::design::DesignInput),
    /// 只读查询 HTML 原稿元素树、选择器、样式与主题变量。
    DesignRead(crate::design::DesignReadInput),
    /// 原子编辑画板与元素（支持最多 32 步 batch 事务）。
    DesignEdit(crate::design::DesignEditInput),
    /// 报告多 Agent 绘制状态（begin/update/end/cancel）。
    DesignGeneration(crate::design::GenerationInput),
    /// Playwright 实测原型视口、溢出、几何与版式问题。
    DesignMeasure(crate::design::DesignMeasureInput),
    /// 只读核对项目、任务与单次执行的运行诊断探针。
    RuntimeDiagnostics(crate::observability::DiagnosticsInput),
    /// 校验规格条款对应的代码位置与测试报告。
    AlignmentCheck(delivery::alignment::AlignmentInput),
    /// 为个人知识库准备经验沉淀计划。
    ExperiencePrepare(Mutation<memory::experience::ExperienceInput>),
    /// 发现或准备 V1 材料导入（action: discover | prepare）。
    V1Import(V1ImportInput),
    /// 核对意图与假设，将 Demo 工作区转为持续项目。
    ProjectPromote(Mutation<crate::workspace::migration::PromoteInput>),
    /// 打开本地工作区（首次传 initialize，已有项目传 null）。
    ProjectOpen(OpenInput),
    /// 按业务关系查项目知识，可选历史或已授权个人参考。
    ContextSearch(SearchInput),
    /// 按稳定 ID 读取完整知识与来源。
    ContextRead(ContextReadInput),
    /// 按需求找产品方法，include_steps 可附首选方法的业务步骤。
    MethodSearch(MethodSearch),
    /// 读取指定方法及固定版本材料。
    MethodRead(MethodRead),
    /// 创建任务并检索内部知识，随后 task_resume。
    TaskStart(Mutation<StartInput>),
    /// 接续任务，view=brief 按需展开历史；context_budget 限制来源正文字符数。
    TaskResume(crate::workflow::ResumeInput),
    /// 按状态分页查任务，默认 50 项，按 next_offset 继续读取。
    TaskList(crate::workflow::ListInput),
    /// 保存当前阶段真实结果与综合结构。
    TaskCheckpoint(Mutation<CheckpointInput>),
    /// 修订目标或范围并使旧阶段失效。
    TaskRevise(Mutation<ReviseInput>),
    /// 更新等待、失败、取消或恢复状态。
    TaskStatus(Mutation<StatusInput>),
    /// 所有阶段、验收与产物检查通过后完成任务。
    TaskFinish(Mutation<FinishInput>),
    /// 准备或直接应用知识与产物变更（传 apply_id 提交已有预览）。
    ChangesPrepare(ChangesInput),
    /// 为产物登记来源摘要与必跑检查。
    ArtifactRegister(Mutation<delivery::RegisterInput>),
    /// 校验文件并保存实际执行证据。
    ArtifactCheck(Mutation<CheckInput>),
    /// 查询产物状态与缺失检查（默认摘要，verbose=true 全量）。
    ArtifactStatus(ArtifactStatusInput),
    /// 只读分析目标页面、PRD 章节、规则、上下游页、用例与变更文件影响。
    ChangeImpact(crate::change_impact::ChangeImpactInput),
    /// 检查知识格式、断链、替代与冲突。
    KnowledgeHealth(Empty),
    /// 匹配当前可用工具与缺失能力。
    CapabilityMatch(CapabilityInput),
    /// 读取工作台首页：消息、待办、任务、指标与插件。
    WorkbenchHome(crate::workbench::WorkbenchHomeInput),
    /// 管理工作台插件（action: list | install | set_enabled | remove）。
    WorkbenchPluginManage(WorkbenchPluginManageInput),
    /// 调用工作台插件能力（action: call | tools | skill_read）。
    WorkbenchPluginUse(WorkbenchPluginUseInput),
    /// 统一工作台派单队列操作（list/create/claim/complete 等）。
    WorkbenchRequests(crate::workbench::requests::WorkbenchRequestsInput),
    /// 有界切片读取 PRD：outline/section/contract/comments/history。
    DocRead(crate::doc::DocReadInput),
    /// 原子编辑 PRD：章节/规则/表格/批注/撤销/锁护栏/编译规则契约。
    DocEdit(Box<crate::doc::DocEditInput>),
    /// 个人待办操作（action: create | update）。
    WorkbenchTodo(WorkbenchTodoInput),
    /// 工作台收件箱操作（action: add | read | unread | archive | unarchive）。
    WorkbenchInbox(WorkbenchInboxInput),
    /// 读取工作台插件协议与快速接入说明。
    WorkbenchProtocol(crate::workbench::WorkbenchEmpty),
    /// 只读扫描存量项目结构地图（零写入、不执行脚本）。
    ProjectAdoptScan(crate::adoption::ProjectAdoptScanInput),
    /// 按工具名、中文描述或分类搜索完整工具目录（默认只直出 10 个核心工具，其余按需查书）。
    PmToolSearch(ToolSearchInput),
    /// 按名调用目录中的任意共享工具（arguments 为原工具参数，可自动透传 _trace）。
    PmToolCall(ToolCallInput),
    /// 通过受信 MCP 表单请人作答或签收。只指定对象与范围，禁止代答。
    HumanReview(super::review::Selection),
}

/// 派单写入沿用调用信封，不允许通过嵌套参数改换身份。
pub(super) fn bind_edit_run(name: &str, args: &mut Value, trace: &RunTrace) -> StudioResult<()> {
    let target = match name {
        "doc_edit" => Some(args),
        "design_edit" => args.get_mut("change"),
        _ => None,
    };
    if let Some(fields) = target.and_then(Value::as_object_mut) {
        if fields
            .get("run_id")
            .is_some_and(|v| !v.is_null() && v != &trace.run_id)
        {
            return Err(crate::contracts::StudioError::new(
                "INVALID_TRACE",
                &trace.run_id,
                "编辑与调用必须使用同一运行身份",
            ));
        }
        fields.insert("run_id".into(), Value::String(trace.run_id.clone()));
    }
    Ok(())
}
