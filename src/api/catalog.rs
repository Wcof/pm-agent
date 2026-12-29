use super::{
    examples::tool_examples,
    schema::{
        TOOL_SEARCH_CATEGORIES, compact_schema, raw_tools, restore_compact_schema_hints,
        tool_full_schema,
    },
    types::{ToolCallInput, ToolSearchInput},
};
use crate::contracts::{StudioError, StudioResult};
use rmcp::model::Tool;
use serde_json::{Value, json};
use std::sync::OnceLock;

pub(super) static TOOLS_CACHE: OnceLock<Vec<Tool>> = OnceLock::new();
static KNOWN_TOOL_NAMES: OnceLock<std::collections::HashSet<String>> = OnceLock::new();

#[cfg(test)]
pub(super) fn has_tools_cache() -> bool {
    TOOLS_CACHE.get().is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpProfile {
    Core,
    Full,
}

impl McpProfile {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "core" => Some(Self::Core),
            "full" => Some(Self::Full),
            _ => None,
        }
    }

    /// 默认 Core；只有显式 PM_STUDIO_MCP_PROFILE=full 才全量暴露。
    pub fn from_env() -> Self {
        std::env::var("PM_STUDIO_MCP_PROFILE")
            .ok()
            .as_deref()
            .and_then(Self::parse)
            .unwrap_or(Self::Core)
    }
}

/// 首屏直出的 10 个高频核心工具（顺序即 tools/list 顺序）。
pub const CORE_TOOL_NAMES: [&str; 10] = [
    "project_open",
    "change_impact",
    "method_search",
    "doc_read",
    "doc_edit",
    "design_snapshot",
    "design_read",
    "design_edit",
    "pm_tool_search",
    "pm_tool_call",
];

/// 退居隐藏兼容别名的 18 个历史工具名（`tools/call` 与 `pm_tool_call` 100% 继续受理）。
pub const DEPRECATED_ALIASES: [(&str, &str); 18] = [
    ("design_requests", "workbench_requests"),
    ("impact", "change_impact"),
    ("doc_compile_contract", "doc_edit"),
    ("changes_apply", "changes_prepare"),
    ("experience_apply", "experience_prepare"),
    ("workbench_todo_create", "workbench_todo"),
    ("workbench_todo_update", "workbench_todo"),
    ("workbench_message_add", "workbench_inbox"),
    ("workbench_notification_action", "workbench_inbox"),
    ("import_discover", "v1_import"),
    ("import_prepare", "v1_import"),
    ("workbench_plugins", "workbench_plugin_manage"),
    ("workbench_plugin_install", "workbench_plugin_manage"),
    ("workbench_plugin_set_enabled", "workbench_plugin_manage"),
    ("workbench_plugin_remove", "workbench_plugin_manage"),
    ("workbench_plugin_call", "workbench_plugin_use"),
    ("workbench_plugin_tools", "workbench_plugin_use"),
    ("workbench_plugin_skill_read", "workbench_plugin_use"),
];

pub fn deprecated_alias_target(name: &str) -> Option<&'static str> {
    DEPRECATED_ALIASES
        .iter()
        .find(|(alias, _)| *alias == name)
        .map(|(_, target)| *target)
}

/// 静态工具名查表：覆盖 42 个标准工具 + 18 个隐藏兼容别名（全部 54 个历史名 100% 受理）。
pub fn is_known_tool(name: &str) -> bool {
    if deprecated_alias_target(name).is_some() {
        return true;
    }
    KNOWN_TOOL_NAMES
        .get_or_init(|| {
            tools()
                .map(|tools| {
                    tools
                        .into_iter()
                        .map(|tool| tool.name.to_string())
                        .collect()
                })
                .unwrap_or_default()
        })
        .contains(name)
}

/// 返回与实际反序列化入口一致的 MCP schemas（紧凑展示，合法性不折损）。
pub fn tools() -> StudioResult<Vec<Tool>> {
    if let Some(cached) = TOOLS_CACHE.get() {
        return Ok(cached.clone());
    }
    let built = build_tools()?;
    Ok(TOOLS_CACHE.get_or_init(|| built).clone())
}

fn build_tools() -> StudioResult<Vec<Tool>> {
    raw_tools()?
        .into_iter()
        .map(|tool| {
            let mut input = Value::Object(tool.input_schema.as_ref().clone());
            compact_schema(&mut input);
            restore_compact_schema_hints(tool.name.as_ref(), &mut input);
            let object = input
                .as_object()
                .ok_or_else(|| {
                    StudioError::new("SCHEMA_ERROR", tool.name.as_ref(), "输入 schema 必须为对象")
                })?
                .clone();
            let description = compact_tool_description(tool.name.as_ref())
                .map(str::to_owned)
                .unwrap_or_else(|| tool.description.as_deref().unwrap_or("").to_owned());
            Ok(Tool::new(tool.name.to_string(), description, object))
        })
        .collect()
}

fn compact_tool_description(name: &str) -> Option<&'static str> {
    Some(match name {
        "project_open" => "打开项目",
        "change_impact" => "影响分析",
        "workbench_requests" => "工作台派单",
        "doc_read" => "读取文档",
        "doc_edit" => "编辑文档",
        "design_snapshot" => "画布概览",
        "design_read" => "读取画板元素",
        "design_edit" => "编辑画板",
        "pm_tool_search" => "检索工具与参数",
        "human_review" => "请人作答决策卡或签收产物",
        "pm_tool_call" => "按名称调用",
        _ => return None,
    })
}

/// 按 MCP 档位返回 tools/list：Core 只直出 10 个核心工具，Full 暴露全部 42 个标准工具。
/// tools/call 不受档位限制，仍原生受理全部 42 个标准工具 + 18 个历史兼容别名。
pub fn mcp_tools(profile: McpProfile) -> StudioResult<Vec<Tool>> {
    let all = tools()?;
    match profile {
        McpProfile::Full => Ok(all),
        McpProfile::Core => CORE_TOOL_NAMES
            .iter()
            .map(|name| {
                all.iter()
                    .find(|tool| tool.name.as_ref() == *name)
                    .cloned()
                    .ok_or_else(|| {
                        StudioError::new("SCHEMA_ERROR", *name, "核心工具缺少 schema 定义")
                    })
            })
            .collect(),
    }
}

/// 静态分类表：供 pm_tool_search 检索与 Core/Catalog 划分测试。
pub fn tool_category(name: &str) -> &'static str {
    if CORE_TOOL_NAMES.contains(&name) {
        return "core";
    }
    match name {
        "task_start" | "task_resume" | "task_list" | "task_checkpoint" | "task_revise"
        | "task_status" | "task_finish" | "artifact_register" | "artifact_check"
        | "artifact_status" | "alignment_check" | "human_review" => "delivery",
        "context_search" | "context_read" | "method_read" | "changes_prepare"
        | "knowledge_health" | "capability_match" | "experience_prepare" | "v1_import"
        | "project_promote" | "project_adopt_scan" => "knowledge",
        "design_generation" | "design_measure" => "design",
        "runtime_diagnostics"
        | "workbench_requests"
        | "workbench_home"
        | "workbench_plugin_manage"
        | "workbench_plugin_use"
        | "workbench_todo"
        | "workbench_inbox"
        | "workbench_protocol" => "workbench",
        _ => "unknown",
    }
}

pub fn tool_tier(name: &str) -> &'static str {
    if CORE_TOOL_NAMES.contains(&name) {
        "core"
    } else {
        "catalog"
    }
}

/// 通用工具目录查书：空查询只返回分类统计与单行工具名清单（≤1.5 KB）。
pub fn tool_search(input: &ToolSearchInput) -> StudioResult<Value> {
    let category = input.category.as_deref().unwrap_or("all");
    if !TOOL_SEARCH_CATEGORIES.contains(&category) {
        return Err(StudioError::new(
            "INVALID_INPUT",
            format!("未知工具分类：{category}"),
            "category 使用 all、core、delivery、knowledge、design 或 workbench",
        ));
    }
    let all = tools()?;
    let mut counts = serde_json::Map::new();
    counts.insert("core".into(), json!(CORE_TOOL_NAMES.len()));
    for bucket in ["delivery", "knowledge", "design", "workbench"] {
        counts.insert(
            bucket.into(),
            json!(
                all.iter()
                    .filter(|tool| tool_category(tool.name.as_ref()) == bucket)
                    .count()
            ),
        );
    }
    if let Some(names) = input.names.as_ref() {
        if names.is_empty() || names.len() > 12 {
            return Err(StudioError::new(
                "INVALID_INPUT",
                "names 须为 1 至 12 个工具名",
                "传入精确工具名，例如 [\"task_start\",\"task_checkpoint\"]",
            ));
        }
        let mut unknown = Vec::new();
        let mut tools = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for name in names {
            if !seen.insert(name.as_str()) {
                continue;
            }
            let Some(tool) = all.iter().find(|tool| tool.name.as_ref() == name.as_str()) else {
                unknown.push(name.clone());
                continue;
            };
            let mut item = json!({
                "name": tool.name.as_ref(),
                "category": tool_category(tool.name.as_ref()),
                "tier": tool_tier(tool.name.as_ref()),
                "description": tool.description.as_deref().unwrap_or(""),
                "input_schema": tool_full_schema(tool.name.as_ref())?,
            });
            let examples = tool_examples(tool.name.as_ref());
            if !examples.is_empty() {
                item["examples"] = json!(examples);
            }
            tools.push(item);
        }
        if !unknown.is_empty() {
            return Err(StudioError::new(
                "INVALID_INPUT",
                format!("未知工具：{}", unknown.join(", ")),
                "names 使用 pm_tool_search 返回的精确工具名（最多 12 个）",
            ));
        }
        return Ok(json!({
            "profile":"core","total_tools":all.len(),"matched":tools.len(),
            "categories":counts,"tools":tools
        }));
    }
    let query = input.query.as_deref().unwrap_or("").trim().to_lowercase();
    let selected = |name: &str| category == "all" || tool_category(name) == category;
    if query.is_empty() && input.include_schema != Some(true) {
        let names = all
            .iter()
            .filter(|tool| selected(tool.name.as_ref()))
            .map(|tool| tool.name.to_string())
            .collect::<Vec<_>>();
        let mut payload = json!({
            "profile":"core","total_tools":all.len(),"matched":names.len(),
            "categories":counts,"names":names.join(" ")
        });
        if input.include_deprecated == Some(true) {
            payload["deprecated_aliases"] = json!(
                DEPRECATED_ALIASES
                    .iter()
                    .map(|(alias, target)| json!({"name": alias, "replaced_by": target}))
                    .collect::<Vec<_>>()
            );
        }
        let size = serde_json::to_vec(&payload)?.len();
        if size > 1500 && input.include_deprecated != Some(true) {
            return Err(StudioError::new(
                "SIZE_LIMIT",
                format!("空查询清单超过 1.5 KB：{size}"),
                "使用 category 过滤",
            ));
        }
        return Ok(payload);
    }
    let raw = raw_tools()?;
    let mut terms: Vec<String> = query.split_whitespace().map(str::to_owned).collect();
    for term in crate::memory::search_terms(&query) {
        if !terms.contains(&term) {
            terms.push(term);
        }
    }
    let mut scored = all
        .iter()
        .filter(|tool| selected(tool.name.as_ref()))
        .filter_map(|tool| {
            let full_desc = raw
                .iter()
                .find(|item| item.name == tool.name)
                .and_then(|item| item.description.as_deref())
                .unwrap_or(tool.description.as_deref().unwrap_or(""));
            let keywords = tool_search_keywords(tool.name.as_ref());
            let haystack = format!(
                "{} {} {} {}",
                tool.name.to_lowercase(),
                full_desc.to_lowercase(),
                keywords.to_lowercase(),
                tool_category(tool.name.as_ref())
            );
            let score = terms
                .iter()
                .filter(|term| haystack.contains(term.as_str()))
                .count();
            if score == 0 {
                None
            } else {
                Some((score, tool))
            }
        })
        .collect::<Vec<_>>();
    scored.sort_by(|(lscore, left), (rscore, right)| {
        let left_exact = left.name.as_ref().eq_ignore_ascii_case(&query);
        let right_exact = right.name.as_ref().eq_ignore_ascii_case(&query);
        right_exact
            .cmp(&left_exact)
            .then_with(|| rscore.cmp(lscore))
            .then_with(|| left.name.as_ref().cmp(right.name.as_ref()))
    });
    let mut matched = scored.into_iter().map(|(_, tool)| tool).collect::<Vec<_>>();
    let total = matched.len();
    let limit = input.limit.unwrap_or(12).min(54);
    let exact = matched
        .iter()
        .any(|tool| tool.name.as_ref().eq_ignore_ascii_case(&query));
    let with_schema = input.include_schema == Some(true) || exact || total <= 3;
    matched.truncate(limit);
    let tools = matched
        .iter()
        .map(|tool| -> StudioResult<Value> {
            let mut item = json!({
                "name": tool.name.as_ref(),
                "category": tool_category(tool.name.as_ref()),
                "tier": tool_tier(tool.name.as_ref()),
                "description": tool.description.as_deref().unwrap_or(""),
            });
            if with_schema {
                item["input_schema"] = tool_full_schema(tool.name.as_ref())?;
                let examples = tool_examples(tool.name.as_ref());
                if !examples.is_empty() {
                    item["examples"] = json!(examples);
                }
            }
            Ok(item)
        })
        .collect::<StudioResult<Vec<_>>>()?;
    Ok(json!({
        "profile":"core","total_tools":all.len(),"matched":total,
        "categories":counts,"tools":tools
    }))
}

fn tool_search_keywords(name: &str) -> &'static str {
    match name {
        "project_open" => "打开工作区 初始化 项目概览",
        "change_impact" => "影响范围 影响分析 变更分级 规则 上下游",
        "workbench_requests" => "派单队列 变更篮 认领 完成 驳回 画布指令",
        "doc_read" => "读取 PRD 大纲 章节 切片 规则 批注 历史 功能 流程",
        "doc_edit" => "编辑 PRD 改稿 规则契约 编译规则 批注 撤销 锁",
        "design_snapshot" => "设计概览 画板 连线 资源 指纹",
        "design_read" => "画板 元素树 选择器 样式 主题变量 原稿",
        "design_edit" => "编辑画板 元素 修改 撤销 分组 布局",
        "design_generation" => "多Agent 绘制状态 实时光标",
        "design_measure" => "原型测量 版式检查 溢出 视口 几何 实测",
        "workbench_todo" => "个人待办 创建待办 更新待办 完成待办",
        "workbench_inbox" => "通知 消息 已读 未读 归档 收件箱",
        "workbench_plugin_manage" => "插件管理 插件列表 安装插件 启用 禁用 移除 插件安装",
        "workbench_plugin_use" => "调用插件 插件工具 技能文档 skill_read",
        "v1_import" => "V1 导入 发现 迁移 旧材料",
        "artifact_register" => "产物登记 用例 摘要 规则绑定",
        "artifact_check" => "产物验收 检查报告 证据 实测",
        "artifact_status" => "产物状态 验收状态 缺失检查",
        "task_finish" => "任务完成 封板 门禁 结束",
        "context_search" => "项目记忆 知识检索 查询候选 模块 纠正 个人资料 历史 业务关联",
        "context_read" => "读取记忆 原文复核 依据 摘录 版本",
        "knowledge_health" => "知识健康 断链 交接 冲突 迁移",
        "changes_prepare" => "变更准备 应用变更 原子提交 保存记忆 模块 采纳摘录",
        "experience_prepare" => "经验沉淀 跨库 个人知识库",
        _ => "",
    }
}

/// 解包 pm_tool_call：返回真实工具名与透传后的参数。非法输入一律 INVALID_INPUT。
pub fn resolve_tool_call(arguments: &Value) -> StudioResult<(String, Value)> {
    let mut payload = arguments.clone();
    let outer_trace = payload
        .as_object_mut()
        .and_then(|object| object.remove("_trace"));
    let input: ToolCallInput = serde_json::from_value(payload)?;
    if input.name == "pm_tool_call" {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "pm_tool_call 不能递归调用自身",
            "直接传入目标工具名",
        ));
    }
    if !is_known_tool(input.name.as_str()) {
        return Err(StudioError::new(
            "INVALID_INPUT",
            format!("未知工具：{}", input.name),
            "先用 pm_tool_search 查找可用工具名",
        ));
    }
    let mut inner = input.arguments.unwrap_or_else(|| json!({}));
    if !inner.is_object() {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "arguments 必须是 JSON 对象",
            "传入目标工具的参数对象",
        ));
    }
    if let Some(trace) = outer_trace
        && inner.get("_trace").is_none()
        && let Some(object) = inner.as_object_mut()
    {
        object.insert("_trace".into(), trace);
    }
    Ok((input.name, inner))
}
