//! PM Studio 的本地领域实现，CLI 和 MCP 共享这些入口。
pub mod adoption;
pub mod api;
pub(crate) mod canvas_diag;
pub mod capabilities;
pub mod change_impact;
pub mod contracts;
pub mod delivery;
pub mod design;
pub mod doc;
pub mod knowledge;
pub mod mcp;
pub mod memory;
pub mod observability;
pub mod recovery;
pub mod review_policy;
mod storage;
pub mod studio;
pub mod workbench;
pub mod workflow;
pub mod workflow_autopilot;
pub mod workflow_commitment;
pub mod workflow_report;
pub mod workflow_review;
pub mod workspace;

use contracts::{StudioError, StudioResult};
use std::{env, path::PathBuf};

/// 本机用户目录。沿用现有 PM_STUDIO_HOME，便于安装、测试和多个 profile 隔离。
pub fn personal_home() -> StudioResult<PathBuf> {
    if let Some(value) = env::var_os("PM_STUDIO_HOME")
        && !value.is_empty()
    {
        return Ok(PathBuf::from(value));
    }
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            StudioError::new(
                "HOME_UNAVAILABLE",
                "找不到当前用户目录",
                "设置 HOME 或 PM_STUDIO_HOME 后重试",
            )
        })?;
    Ok(PathBuf::from(home).join(".pm-studio"))
}
