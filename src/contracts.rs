//! 跨模块的稳定标识、修订、错误与文件变更契约。

use rmcp::schemars;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub type StudioResult<T> = Result<T, StudioError>;

/// 可序列化的领域错误，CLI 与 MCP 使用相同结构。
#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
pub struct StudioError {
    pub code: String,
    pub message: String,
    pub affected_refs: Vec<String>,
    pub retryable: bool,
    pub next_action: String,
}

impl StudioError {
    /// 构造带恢复提示的错误，保留具体对象供宿主处理。
    pub fn new(code: &str, message: impl Into<String>, next_action: &str) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            affected_refs: Vec::new(),
            retryable: matches!(code, "REVISION_CONFLICT" | "WORKSPACE_BUSY"),
            next_action: next_action.into(),
        }
    }
}

impl std::fmt::Display for StudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for StudioError {}
impl From<std::io::Error> for StudioError {
    fn from(error: std::io::Error) -> Self {
        Self::new(
            "IO_ERROR",
            error.to_string(),
            "检查文件路径、权限与可用空间后重试",
        )
    }
}
impl From<serde_json::Error> for StudioError {
    fn from(error: serde_json::Error) -> Self {
        Self::new("INVALID_INPUT", error.to_string(), "按工具 schema 修正输入")
    }
}

/// 对原始字节计算内容摘要，所有修订和验证共用该算法。
pub fn digest(content: &[u8]) -> String {
    format!("{:x}", Sha256::digest(content))
}

/// ID 仅用于记录身份，禁止通过 ID 拼接任意路径。
pub fn validate_id(id: &str) -> StudioResult<()> {
    if id.is_empty()
        || id.len() > 100
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err(StudioError::new(
            "INVALID_ID",
            id,
            "使用 1 至 100 位英文、数字、短横线或下划线",
        ));
    }
    Ok(())
}

/// 用户可审阅的单文件变更，只允许相对当前工作区的受管理路径。
#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileChange {
    pub path: String,
    pub content: String,
    /// 可选二进制编码：省略表示 UTF-8 文本；`base64` / `hex` 用于参考图等二进制文件。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// 事务删除标记；为 true 时 content 必须为空，提交时删除目标文件。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

impl FileChange {
    pub fn bytes(&self) -> StudioResult<Vec<u8>> {
        match self.encoding.as_deref() {
            None => Ok(self.content.as_bytes().to_vec()),
            Some("hex") => {
                let content = self.content.trim();
                if !content.len().is_multiple_of(2) {
                    return Err(StudioError::new(
                        "INVALID_ENCODING",
                        &self.path,
                        "十六进制文件内容长度必须为偶数",
                    ));
                }
                let mut bytes = Vec::with_capacity(content.len() / 2);
                for index in (0..content.len()).step_by(2) {
                    let byte =
                        u8::from_str_radix(&content[index..index + 2], 16).map_err(|_| {
                            StudioError::new(
                                "INVALID_ENCODING",
                                &self.path,
                                "文件内容不是合法的十六进制",
                            )
                        })?;
                    bytes.push(byte);
                }
                Ok(bytes)
            }
            Some("base64") => decode_base64(&self.content).ok_or_else(|| {
                StudioError::new("INVALID_ENCODING", &self.path, "文件内容不是合法的 base64")
            }),
            Some(other) => Err(StudioError::new(
                "INVALID_ENCODING",
                other,
                "FileChange.encoding 仅支持 base64 或 hex；省略表示文本",
            )),
        }
    }
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if cleaned.is_empty() || !cleaned.len().is_multiple_of(4) {
        return None;
    }
    let mut bytes = Vec::with_capacity(cleaned.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u8;
    for byte in cleaned {
        if byte == b'=' {
            break;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
            buffer &= (1u32 << bits).saturating_sub(1);
        }
    }
    Some(bytes)
}

pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        output.push(TABLE[(first >> 2) as usize] as char);
        output.push(TABLE[(((first & 3) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            output.push(TABLE[(((second & 15) << 2) | (third >> 6)) as usize] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(TABLE[(third & 63) as usize] as char);
        } else {
            output.push('=');
        }
    }
    output
}

/// 一组变更绑定读取修订和操作 ID，用于冲突检测与幂等提交。
#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeSet {
    pub operation_id: String,
    pub expected_revision: String,
    pub reason: String,
    pub changes: Vec<FileChange>,
}

/// 提交回执在重复操作时原样返回。
#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
pub struct CommitReceipt {
    pub operation_id: String,
    pub revision: String,
    pub paths: Vec<String>,
}

// v5.2 DSH-05a：serde 默认的布尔值不序列化辅助（TaskContract.autopilot）。
pub(crate) fn is_false(value: &bool) -> bool {
    !*value
}
