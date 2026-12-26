use super::*;
use crate::contracts::{StudioError, StudioResult};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    fs::{self},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub(super) enum Runtime {
    Builtin,
    Declarative,
    Process { command: String, args: Vec<String> },
}

#[derive(Debug, Clone)]
pub(super) struct McpConfig {
    pub(super) transport: String,
    pub(super) command: Option<String>,
    pub(super) args: Vec<String>,
    pub(super) cwd: Option<String>,
    pub(super) url: Option<String>,
    pub(super) timeout_ms: u64,
}

#[derive(Debug, Clone)]
pub(super) struct PluginEntry {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) version: String,
    pub(super) description: String,
    pub(super) source: String,
    pub(super) scope: String,
    pub(super) protocol: u32,
    pub(super) pack: String,
    pub(super) runtime_kind: String,
    pub(super) enabled: bool,
    pub(super) capabilities: Map<String, Value>,
    pub(super) capability_names: Vec<String>,
    pub(super) tools: Vec<Value>,
    pub(super) skills: Vec<Value>,
    pub(super) contributes: Value,
    pub(super) mcp: Option<McpConfig>,
    pub(super) runtime: Runtime,
    pub(super) dir: Option<PathBuf>,
    pub(super) error: Option<String>,
}

impl PluginEntry {
    pub(super) fn info(&self) -> Value {
        let local_process = matches!(self.runtime_kind.as_str(), "process" | "mcp");
        let (permission, permission_label) = match local_process {
            false => ("readonly-sandbox-view", "只读/沙箱视图"),
            true => ("local-process-host-privilege", "本地进程 · 宿主同权限"),
        };
        json!({
            "id": self.id,
            "name": self.name,
            "version": self.version,
            "description": self.description,
            "source": self.source,
            "scope": self.scope,
            "protocol": self.protocol,
            "pack": self.pack,
            "enabled": self.enabled,
            "capabilities": self.capability_names,
            "tools": self.tools,
            "skills": self.skills,
            "skill_count": self.skills.len(),
            "contributes": self.contributes,
            "permission": permission,
            "permission_label": permission_label,
            "runtime_kind": self.runtime_kind,
            "mcp": self.mcp.as_ref().map(|mcp| json!({
                "transport": mcp.transport,
                "lazy": true,
                "status": "lazy",
                "timeout_ms": mcp.timeout_ms,
            })),
            "error": self.error,
            "path": self.dir.as_ref().map(|dir| dir.display().to_string()),
        })
    }
    pub(super) fn supports(&self, capability: &str) -> bool {
        self.capabilities.contains_key(capability)
    }
    pub(super) fn capability_file(&self, capability: &str) -> StudioResult<String> {
        let default = match capability {
            "todos" => "todos.json",
            "notifications" => "messages.json",
            "tasks" => "tasks.json",
            "metrics" => "metrics.json",
            "cards" => "cards.json",
            _ => {
                return Err(invalid(
                    format!("未知插件能力 {capability}"),
                    "核对插件清单",
                ));
            }
        };
        match self.capabilities.get(capability) {
            Some(Value::Object(object)) => object
                .get("file")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| Some(default.to_owned()))
                .ok_or_else(|| invalid("插件能力配置无效", "使用 file 指定插件目录内的数据文件")),
            _ => Ok(default.to_owned()),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub(super) protocol: u32,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) version: String,
    #[serde(default)]
    pub(super) description: String,
    #[serde(default = "default_scope")]
    pub(super) scope: String,
    #[serde(default)]
    pub(super) runtime: ManifestRuntime,
    #[serde(default)]
    pub(super) capabilities: Map<String, Value>,
    #[serde(default)]
    pub(super) tools: Vec<ManifestTool>,
    #[serde(default)]
    pub(super) pack: Option<String>,
    #[serde(default)]
    pub(super) mcp: Option<ManifestMcp>,
    #[serde(default)]
    pub(super) skills: Vec<ManifestSkill>,
    #[serde(default)]
    pub(super) contributes: Option<ManifestContributes>,
}

pub(super) fn default_scope() -> String {
    "personal".into()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestRuntime {
    #[serde(default = "default_runtime_kind")]
    pub(super) kind: String,
    pub(super) command: Option<String>,
    #[serde(default)]
    pub(super) args: Vec<String>,
}

impl Default for ManifestRuntime {
    fn default() -> Self {
        Self {
            kind: default_runtime_kind(),
            command: None,
            args: Vec::new(),
        }
    }
}

pub(super) fn default_runtime_kind() -> String {
    "declarative".into()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestTool {
    pub(super) name: String,
    pub(super) description: String,
    #[serde(default)]
    pub(super) input_schema: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestMcp {
    pub(super) transport: String,
    #[serde(default)]
    pub(super) command: Option<String>,
    #[serde(default)]
    pub(super) args: Vec<String>,
    #[serde(default)]
    pub(super) cwd: Option<String>,
    #[serde(default)]
    pub(super) url: Option<String>,
    #[serde(default)]
    pub(super) timeout_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestSkill {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) summary: String,
    pub(super) path: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestContributes {
    #[serde(default)]
    pub(super) views: Vec<ManifestView>,
    #[serde(default)]
    pub(super) commands: Vec<ManifestCommand>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestView {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) slot: String,
    pub(super) entry: String,
    #[serde(default)]
    pub(super) order: Option<i64>,
    #[serde(default)]
    pub(super) standalone: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestCommand {
    pub(super) id: String,
    pub(super) title: String,
    #[serde(default)]
    pub(super) description: String,
    #[serde(default)]
    pub(super) tool: Option<String>,
    #[serde(default)]
    pub(super) dispatch_kind: Option<String>,
    #[serde(default)]
    pub(super) prompt_template: Option<String>,
}

pub(super) fn validate_plugin_id(id: &str) -> StudioResult<()> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || id.starts_with('-')
        || id.ends_with('-')
    {
        return Err(invalid(
            format!("插件标识 {id:?} 无效"),
            "使用 1 至 64 位小写字母、数字或短横线",
        ));
    }
    Ok(())
}

pub(super) fn plugin_checked_path(dir: &Path, relative: &str) -> StudioResult<PathBuf> {
    let rel = safe_relative(relative)?;
    let candidate = dir.join(rel);
    let metadata = fs::symlink_metadata(&candidate).map_err(|_| {
        invalid(
            format!("插件文件不存在：{relative}"),
            "核对插件目录内的相对路径",
        )
    })?;
    if metadata.file_type().is_symlink() {
        return Err(StudioError::new(
            "PATH_REJECTED",
            relative,
            "插件文件不能是符号链接",
        ));
    }
    let root = dir.canonicalize()?;
    let target = candidate.canonicalize()?;
    if !target.starts_with(&root) {
        return Err(StudioError::new(
            "PATH_REJECTED",
            relative,
            "插件文件必须位于插件目录内",
        ));
    }
    Ok(target)
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchHomeInput {
    /// 可选的项目根目录列表；省略时使用当前项目与最近项目。
    #[serde(default)]
    pub projects: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchEmpty {}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPluginInstallInput {
    /// 包含 plugin.json 的本地插件目录绝对路径。
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPluginToggleInput {
    pub id: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPluginRemoveInput {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPluginCallInput {
    pub plugin: String,
    pub tool: String,
    /// 传给插件工具的参数对象。
    #[serde(default)]
    pub input: Option<Map<String, Value>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchTodoCreateInput {
    pub title: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub due: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub source_ref: Option<String>,
    /// 可选：指定待办插件；省略时优先 local-todos。
    #[serde(default)]
    pub plugin: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchTodoUpdateInput {
    pub id: String,
    /// 待办所属插件；同一 id 存在于多个插件时必填。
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
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchNotificationActionInput {
    /// 首页通知的 key（plugin:id）。
    pub id: String,
    /// read | unread | archive | unarchive
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchMessageAddInput {
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub link: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPluginToolsInput {
    /// 插件 id。
    pub plugin: String,
    /// true 时刷新内存中的 tools/list 缓存。
    #[serde(default)]
    pub refresh: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPluginSkillReadInput {
    /// 插件 id。
    pub plugin: String,
    /// skills 数组中的 id。
    pub skill: String,
    /// 可选：读取同目录 references/<safe_relative> 参考文件。
    #[serde(default)]
    pub reference: Option<String>,
}
