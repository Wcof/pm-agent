//! 本地操作只经本机 CLI 进入。浏览与共享项目不能发出授权、迁移或重放指令。
use super::*;
use crate::workspace::{MAX_FILE_BYTES, checked_path, personal};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum LocalCommand {
    Authorize {
        libraries: Vec<personal::Grant>,
    },
    Revoke,
    Preview,
    Migrate {
        operation_id: String,
        expected_revision: String,
    },
}

pub fn run(root: &Path, command: LocalCommand) -> StudioResult<Value> {
    match command {
        LocalCommand::Authorize { libraries } => personal::authorize(root, libraries),
        LocalCommand::Revoke => personal::authorize(root, vec![]),
        LocalCommand::Preview => inventory(&Workspace::open_readonly(root)?),
        LocalCommand::Migrate {
            operation_id,
            expected_revision,
        } => migrate(root, operation_id, expected_revision),
    }
}

/// 导出旧内容按原字节备份。共享回执只记录操作与可核对的摘要。
fn legacy_plans(ws: &Workspace) -> StudioResult<BTreeMap<String, &'static str>> {
    let mut paths = BTreeMap::new();
    for path in ws.files(&ws.data_path("exports"))? {
        if !path.ends_with(".json") {
            continue;
        }
        let plan: Value = serde_json::from_str(&ws.read(&path)?).map_err(|_| {
            StudioError::new("INVALID_EXPORT", "旧计划格式异常", "先在原机核对计划")
        })?;
        if plan["schema_version"] == 1
            && plan["target_root"].is_string()
            && plan["id"].as_str().is_some_and(|id| {
                validate_id(id).is_ok() && path == ws.data_path(&format!("exports/{id}.json"))
            })
            && plan["records"].is_array()
            && plan.as_object().is_some_and(|v| {
                v.keys().all(|k| {
                    matches!(
                        k.as_str(),
                        "schema_version"
                            | "id"
                            | "records"
                            | "target_root"
                            | "target_change"
                            | "receipt"
                            | "initialize_target"
                    )
                })
            })
        {
            let state = if plan["receipt"].is_object() {
                "previous_receipt"
            } else if !plan["target_change"].is_null() || !plan["receipt"].is_null() {
                "target_result_unknown"
            } else {
                "requires_new_authorization"
            };
            paths.insert(path, state);
        } else if !shareable_export(&plan) {
            return Err(StudioError::new(
                "SCHEMA_UNSUPPORTED",
                "无法识别导出记录",
                "保留原文件，使用兼容版本核实",
            ));
        }
    }
    Ok(paths)
}

pub(crate) fn shareable_export(plan: &Value) -> bool {
    experience::is_receipt(plan)
        || plan["kind"] == "quarantined-export"
            && plan["schema_version"] == 2
            && matches!(
                plan["state"].as_str(),
                Some("requires_new_authorization" | "previous_receipt" | "target_result_unknown")
            )
            && plan.as_object().is_some_and(|v| v.len() == 4)
            && plan["digest"]
                .as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
}

pub(crate) fn handoff(ws: &Workspace) -> Value {
    let legacy = legacy_plans(ws).map(|paths| paths.len()).ok();
    json!({"data_root":ws.config().data_root,"shared":[".pm-studio/project.json",".pm-studio/runs/",ws.config().data_root],
        "legacy_roots":ws.config().personal_roots.len(),"legacy_exports":legacy,
        "requires_local_review":!ws.config().personal_roots.is_empty()||legacy!=Some(0),
        "local_only":["私人授权和导出计划","未移交的派单与事务","宿主信任和独立评审回执","原机的上游目录绑定"],
        "next_action":"共享前检查历史与来源披露范围。移交后复核原文、上游来源与独立评审，缺凭据保留待核状态。"})
}

fn inventory(ws: &Workspace) -> StudioResult<Value> {
    let mut report = handoff(ws);
    let files = legacy_plans(ws)?;
    let mut states = BTreeMap::new();
    for state in files.values() {
        *states.entry(state).or_insert(0usize) += 1;
    }
    report["legacy_export_states"] = json!(states);
    let mut refs = BTreeMap::new();
    let mut affected = Vec::new();
    let mut total = 0;
    for area in [
        "knowledge",
        "sources",
        "decisions",
        "manifests",
        "handoffs",
        "artifacts",
        "tasks",
    ] {
        let mut count = 0;
        let dir = if area == "tasks" {
            ".pm-studio/runs".into()
        } else {
            ws.data_path(area)
        };
        for path in ws.files(&dir)? {
            if !path.ends_with(".md") && !path.ends_with(".json") {
                continue;
            }
            let text = ws.read(&path)?;
            if !text.contains("personal-") {
                continue;
            }
            count += 1;
            total += 1;
            if affected.len() < 100 {
                let ids: BTreeSet<_> = text
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
                    .filter(|word| word.starts_with("personal-") && validate_id(word).is_ok())
                    .take(32)
                    .collect();
                affected.push(json!({"path":path,"refs":ids,"state":"legacy_unverified"}));
            }
        }
        refs.insert(area, count);
    }
    report["references"] = json!({"items":affected,"truncated":total>affected.len(),"total":total,"next_action":"原机核对原件与旧版本，获准后采纳为项目来源。用新项目编号修订依赖并重新验收，保留原历史。"});
    report["requires_local_review"] = json!(total > 0 || report["requires_local_review"] == true);
    report["possible_legacy_references"] = json!(refs);
    report["revision"] = json!(ws.snapshot()?.revision);
    report["affected_files"] =
        json!(files.len() + usize::from(!ws.config().personal_roots.is_empty()));
    report["history"] = json!(
        "仅迁移旧配置和导出计划。旧任务、引用、历史、原稿与已有副本可能含私人资料，需另行核实。旧引用不可按序号或文件名重绑。"
    );
    Ok(report)
}

fn migrate(root: &Path, operation_id: String, expected_revision: String) -> StudioResult<Value> {
    validate_id(&operation_id)?;
    let mut ws = Workspace::open(root)?;
    let fingerprint = digest(&serde_json::to_vec(&(
        "memory-migration-v2",
        &operation_id,
        &expected_revision,
    ))?);
    if let Some(receipt) = ws.begin_operation(&operation_id, fingerprint, &expected_revision)? {
        return Ok(json!(receipt));
    }
    let plans = legacy_plans(&ws)?;
    let mut originals = BTreeMap::new();
    let mut changes = Vec::new();
    if !ws.config().personal_roots.is_empty() {
        let path = ".pm-studio/project.json";
        let mut config = ws.config().clone();
        config.personal_roots.clear();
        originals.insert(path.to_owned(), ws.read(path)?);
        changes.push(FileChange {
            path: path.into(),
            content: serde_json::to_string_pretty(&config)?,
            encoding: None,
            deleted: false,
        });
    }
    for (path, state) in plans {
        let original = ws.read(&path)?;
        let snapshot = digest(original.as_bytes());
        originals.insert(path.clone(), original);
        changes.push(FileChange {
            path,
            content: json!({"kind":"quarantined-export","schema_version":2,"digest":snapshot,"state":state}).to_string(),
            encoding:None,
            deleted:false,
        });
    }
    if changes.is_empty() {
        return Ok(json!({"changed":false,"revision":expected_revision}));
    }
    let dir = personal::store(ws.root(), true)?.ok_or_else(personal::denied)?;
    let name = format!("migration-{operation_id}.json");
    let backup = json!({"schema_version":1,"files":originals,"revision":expected_revision});
    match personal::read_private::<Value>(&dir, &name)? {
        Some(existing) if existing != backup => {
            return Err(StudioError::new(
                "OPERATION_CONFLICT",
                operation_id,
                "重新预览后使用新的操作号",
            ));
        }
        Some(_) => (),
        None => personal::save_private(&dir, &name, &backup)?,
    }
    Ok(json!(ws.commit(ChangeSet {
        operation_id,
        expected_revision,
        changes,
        reason: "迁移个人配置并隔离历史导出计划".into()
    })?))
}

/// 保持原路径的就地更新。分组只用于首次创建项目知识，不接受任意路径。
pub(crate) fn grouped(
    ws: &Workspace,
    records: Vec<KnowledgeRecord>,
    mut groups: BTreeMap<String, String>,
) -> StudioResult<Vec<FileChange>> {
    let mut changes = prepare_records(ws, records)?;
    if groups.is_empty() {
        return Ok(changes);
    }
    let inventory = super::records(ws)?;
    for change in &mut changes {
        let Some(relative) = change.path.strip_prefix(&ws.data_path("knowledge/")) else {
            continue;
        };
        let record = parse_record(&change.content, relative)?;
        let Some(group) = groups.remove(&record.id) else {
            continue;
        };
        if inventory.contains_key(&record.id)
            || group.is_empty()
            || group.len() > 100
            || !group
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err(StudioError::new(
                "INVALID_MODULE",
                record.id,
                "只在新知识上指定一层中文、英文、数字、连字符或下划线模块名",
            ));
        }
        let path = ws.data_path(&format!("knowledge/{group}/{}.md", record.id));
        if checked_path(ws.root(), &path)?.try_exists()?
            || change.content.len() as u64 > MAX_FILE_BYTES
        {
            return Err(StudioError::new(
                "RECORD_PATH_CONFLICT",
                record.id,
                "选择未占用的模块位置并核对容量",
            ));
        }
        change.path = path;
    }
    if !groups.is_empty() {
        return Err(StudioError::new(
            "INVALID_MODULE",
            "分组中有不存在或非知识类型的编号",
            "只为新增知识指定模块",
        ));
    }
    Ok(changes)
}
