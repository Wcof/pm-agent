use super::*;
use crate::contracts::FileChange;

/// v5.2 DSH-01：sources/ 只开放 capture-snapshot 的受控输出文件类型。
fn snapshot_source_artifact(path: &str, sources_prefix: &str) -> bool {
    let Some(rel) = path.strip_prefix(sources_prefix) else {
        return false;
    };
    let parts: Vec<&str> = rel.split('/').collect();
    let Some(name) = parts.last() else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "tokens.json" | "capture-manifest.json" => true,
        _ if lower.ends_with(".png") => {
            parts.len() >= 2 && parts[parts.len() - 2] == "screenshots" && name.len() > 4
        }
        _ if lower.ends_with(".html") => {
            parts.len() >= 2 && parts[parts.len() - 2] == "pages" && name.len() > 5
        }
        _ => false,
    }
}

pub(super) fn validate(workspace: &Workspace, artifact: &FileChange) -> StudioResult<()> {
    // v5.2 R2：capture-snapshot 的 sources 快照与画布产物共用 M1 事务入口。
    let artifacts_prefix = workspace.data_path("artifacts/");
    let sources_prefix = workspace.data_path("sources/");
    // v5.2 DSH-05b：交付摘要固定在 <data>/artifacts/deliveries/<run_id>.md。
    let deliveries_prefix = workspace.data_path("artifacts/deliveries/");
    let in_deliveries =
        artifact.path.starts_with(&deliveries_prefix) && artifact.path.ends_with(".md");
    if in_deliveries {
        let stem = artifact
            .path
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .trim_end_matches(".md");
        let issues = crate::doc::run_report::validate_run_report_for(&artifact.content, stem, None);
        if !issues.is_empty() {
            return Err(StudioError::new(
                "AUTOPILOT_REPORT_INVALID",
                format!("{}：{}", &artifact.path, issues.join("；")),
                "交付报告须使用显式 template: run-report、六节标准结构，且 run_id 与文件名一致",
            ));
        }
    }
    // v5.2 DSH-06：评审原件在 artifacts/reviews/<run_id>-r<n>.md，历史原件不可覆盖。
    let in_reviews = artifact
        .path
        .starts_with(&workspace.data_path("artifacts/reviews/"));
    if in_reviews {
        crate::workflow_review::guard_artifact_change(workspace, artifact)?;
    }
    if !artifact.path.starts_with(&artifacts_prefix)
        && !snapshot_source_artifact(&artifact.path, &sources_prefix)
    {
        return Err(StudioError::new(
            "PATH_REJECTED",
            &artifact.path,
            "公开文件变更仅接受 artifacts/ 目录产物（含 artifacts/deliveries/ 下合法 run-report）或 sources/ 下快照文件（screenshots/*.png、pages/*.html、tokens.json、capture-manifest.json）",
        ));
    }
    Ok(())
}
