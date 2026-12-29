//! 项目保护的本机入口。由宿主明确选择目录和文件，工作区及画布只能触发已有授权的保存。
mod registry;
mod scope;

use crate::{
    contracts::{StudioError, StudioResult, digest},
    storage,
};
use registry::{Binding, Registry, separated};
use scope::{Capture, Info, Scope};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use storage::{
    archive::{Archive, invalid},
    identity, lock_dir,
};

const DEFAULT_QUOTA: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Preview {
        #[serde(default)]
        files: Vec<String>,
        product: Option<String>,
    },
    Enable {
        #[serde(default)]
        files: Vec<String>,
        product: Option<String>,
        quota_bytes: Option<u64>,
        confirm_reduction: Option<String>,
    },
    Save {
        confirm_reduction: Option<String>,
    },
    Status {},
    Pause {},
    List {
        #[serde(default)]
        query: String,
        limit: Option<usize>,
        #[serde(default)]
        offset: usize,
    },
    History {
        archive: String,
        limit: Option<usize>,
        #[serde(default)]
        offset: usize,
    },
    Verify {
        archive: String,
        version: String,
    },
    Restore {
        archive: String,
        version: String,
        destination: PathBuf,
    },
    Relink {
        archive: String,
        version: String,
    },
    Rebuild {},
    PurgePreview {
        archive: String,
    },
    Purge {
        archive: String,
        confirmation: String,
    },
}

fn bad_input() -> StudioError {
    StudioError::new(
        "INVALID_INPUT",
        "本机项目保护参数无效",
        "检查操作、范围、分页上限和确认信息",
    )
}
fn unauthorized() -> StudioError {
    StudioError::new(
        "PROTECTION_NOT_AUTHORIZED",
        "当前位置没有有效的项目保护授权",
        "由用户在本机核对保护范围和目录身份后明确开启或重新关联",
    )
}
fn sanitize(e: StudioError) -> StudioError {
    match e.code.as_str() {
        "PATH_REJECTED" | "PROTECTION_PATH_REJECTED" => StudioError::new(
            "PROTECTION_PATH_REJECTED",
            "保护范围含敏感路径、链接、特殊文件或旧私有记录",
            "核对入选文件和旧项目迁移状态",
        ),
        "IO_ERROR" => StudioError::new(
            "IO_ERROR",
            "无法读取或写入选定文件",
            "检查原件是否缺少、目录权限和磁盘可用空间，再重新保存或校验",
        ),
        "INVALID_INPUT" => bad_input(),
        "SIZE_LIMIT" => StudioError::new(
            "SIZE_LIMIT",
            "项目或单项超过限制",
            "检查业务目录和单文件大小，按需单独保护原件",
        ),
        _ => e,
    }
}

fn project_root(root: &Path) -> StudioResult<PathBuf> {
    let root = root.canonicalize()?;
    separated(&root)?;
    identity(&root)?;
    Ok(root)
}

/// 仅投影现有保护记录。未启用的项目保留原摘要结构，打开时不读取原件或版本历史。
pub(crate) fn with_summary(mut summary: Value, root: &Path, revision: &str) -> Value {
    let result = (|| -> StudioResult<Option<Value>> {
        let Some(registry) = Registry::open(false)? else {
            return Ok(None);
        };
        let Some((_, b)) = registry.current(root)? else {
            return Ok(None);
        };
        let current = b.revision.as_deref() == Some(revision);
        let state = if b.state() == "protected" && !current {
            "partial"
        } else {
            b.state()
        };
        Ok(Some(
            json!({"state":state,"managed":b.scope.project.is_some(),"last_saved_ms":b.saved_ms,
            "matches_revision":current,"original_count":b.scope.originals.len(),"error":b.error,"checked":"last_save"}),
        ))
    })();
    if let Some(protection) = result.unwrap_or_else(|_| Some(json!({"state":"unknown"}))) {
        summary["protection"] = protection;
    }
    summary
}

/// M1 已提交或 M7 已写入的结果不受保护失败影响。若私有记录也不可写，仍发出脱敏提示。
pub fn after_commit(root: &Path) {
    if let Err(error) = automatic(root) {
        eprintln!(
            "PM Studio 项目修改已保存，保护未完成（{}），请检查本机保护状态。",
            error.code
        );
    }
}
fn automatic(root: &Path) -> StudioResult<()> {
    let Some(registry) = Registry::open(false)? else {
        return Ok(());
    };
    let root = project_root(root)?;
    if registry.current(&root)?.is_none_or(|(_, b)| b.paused) {
        return Ok(());
    }
    let _guard = lock_dir(&registry.dir, true)?;
    if let Some((archive, mut b)) = registry.current(&root)?
        && !b.paused
    {
        save(&registry, &archive, &mut b, None)?;
    }
    Ok(())
}

pub fn run(root: &Path, command: Command) -> StudioResult<Value> {
    execute(root, command).map_err(sanitize)
}

fn execute(root: &Path, cmd: Command) -> StudioResult<Value> {
    use Command::*;
    let create = matches!(cmd, Enable { .. });
    let write = matches!(
        cmd,
        Enable { .. } | Pause {} | Save { .. } | Relink { .. } | Rebuild {} | Purge { .. }
    );
    let root = if matches!(
        cmd,
        Preview { .. } | Enable { .. } | Pause {} | Save { .. } | Relink { .. } | Status {}
    ) {
        project_root(root)?
    } else {
        root.to_owned()
    };
    if let Preview { files, product } = cmd {
        let scope = Scope::select(&root, files)?;
        let current = Registry::open(false)?
            .map(|r| r.current(&root))
            .transpose()?
            .flatten();
        let product = product.or_else(|| current.as_ref()?.1.product.clone());
        let capture = Capture::read(&root, &scope, product)?;
        let mut report = capture.describe();
        report["product"] = json!(capture.info.product);
        if let Some((a, _)) = current {
            let latest = a.versions()?.into_iter().next().ok_or_else(invalid)?;
            report["confirm_reduction"] =
                json!(capture.shrink(&latest, &scope::validated(&a, &latest)?)?);
        }
        return Ok(report);
    }
    let Some(registry) = Registry::open(create)? else {
        return match cmd {
            Status {} => Ok(json!({"state":"unprotected"})),
            List { .. } => {
                Ok(json!({"projects":[],"total":0,"truncated":false,"needs_rebuild":false}))
            }
            _ => Err(unauthorized()),
        };
    };
    let _guard = lock_dir(&registry.dir, write)?;
    match cmd {
        Preview { .. } => unreachable!(),
        Enable {
            files,
            product,
            quota_bytes,
            confirm_reduction,
        } => {
            let scope = Scope::select(&root, files)?;
            let key = identity(&root)?;
            let existing = registry.current(&root)?;
            let product = product.or_else(|| existing.as_ref()?.1.product.clone());
            if product.as_ref().is_some_and(|p| {
                p.trim().is_empty() || p.len() > 256 || p.chars().any(char::is_control)
            }) || quota_bytes == Some(0)
            {
                return Err(bad_input());
            }
            let quota = quota_bytes
                .or_else(|| Some(existing.as_ref()?.1.quota_bytes))
                .unwrap_or(DEFAULT_QUOTA);
            let capture = Capture::read(&root, &scope, product.clone())?;
            let archive = if let Some((a, b)) = existing {
                if b.scope.project.is_some() && b.scope.project != scope.project {
                    return Err(unauthorized());
                }
                a
            } else {
                if capture.describe()["unique_bytes"]
                    .as_u64()
                    .is_some_and(|n| n >= quota)
                {
                    return Err(capacity());
                }
                registry.create(&key)?
            };
            let mut b = Binding {
                schema_version: 1,
                identity: key,
                directory: root,
                archive: archive.id.clone(),
                owner: identity(&archive.dir)?,
                scope,
                product,
                quota_bytes: quota,
                paused: false,
                error: None,
                version: String::new(),
                saved_ms: 0,
                revision: None,
            };
            publish(
                &registry,
                &archive,
                &mut b,
                capture,
                confirm_reduction.as_deref(),
            )
        }
        Status {} => {
            let Some((archive, b)) = registry.current(&root)? else {
                return Ok(json!({"state":"unprotected"}));
            };
            let mut report = b.report();
            if !b.paused {
                match check_current(&archive, &b) {
                    Ok((matches, reduction)) => {
                        report["matches"] = json!(matches);
                        if !matches && b.error.is_none() {
                            report["state"] = json!("partial");
                        }
                        report["confirm_reduction"] = json!(reduction);
                    }
                    Err(e) => {
                        report["state"] = json!("failed");
                        report["error"] = json!(sanitize(e).code);
                    }
                }
            }
            Ok(report)
        }
        Save { confirm_reduction } => {
            let (a, mut b) = registry.current(&root)?.ok_or_else(unauthorized)?;
            if b.paused {
                return Err(unauthorized());
            }
            save(&registry, &a, &mut b, confirm_reduction.as_deref())
        }
        Pause {} => {
            let (a, mut b) = registry.current(&root)?.ok_or_else(unauthorized)?;
            b.paused = true;
            b.write(&a)?;
            Ok(b.report())
        }
        List {
            query,
            limit,
            offset,
        } => registry.list(&query, offset, limit.unwrap_or(20)),
        History {
            archive,
            offset,
            limit,
        } => history(&registry.archive(&archive)?, offset, limit.unwrap_or(20)),
        Verify { archive, version } => {
            let a = registry.archive(&archive)?;
            let saved = scope::validated(&a, &version)?;
            a.verify(&saved.files)?;
            Ok(
                json!({"archive":archive,"version":version,"verified":true,"revision":saved.info.revision,"files":saved.files.len()}),
            )
        }
        Restore {
            archive,
            version,
            destination,
        } => {
            separated(&destination)?;
            let a = registry.archive(&archive)?;
            let saved = scope::validated(&a, &version)?;
            scope::restore(&a, &saved, &destination)?;
            Ok(
                json!({"archive":archive,"version":version,"verified":true,"files":saved.files.len(),"revision":saved.info.revision,"managed":saved.info.scope.project.is_some(),"linked":false,
                "next_action":"在新目录重新接入宿主。原机私人权限、上游关联、实时依据、独立评审及人工签收按需复核。"}),
            )
        }
        Relink { archive, version } => relink(&registry, &root, &archive, &version),
        Rebuild {} => registry.rebuild(),
        PurgePreview { archive } => registry.purge(&registry.archive(&archive)?, None),
        Purge {
            archive,
            confirmation,
        } => registry.purge(&registry.archive(&archive)?, Some(&confirmation)),
    }
}

fn capacity() -> StudioError {
    StudioError::new(
        "PROTECTION_CAPACITY",
        "当前额度不足以保留保护内容",
        "核对项目额度与磁盘可用空间",
    )
}

fn check_current(a: &Archive, b: &Binding) -> StudioResult<(bool, Option<String>)> {
    let saved = scope::validated(a, &b.version)?;
    a.verify(&saved.files)?;
    let current = Capture::read(&b.directory, &b.scope, b.product.clone())?;
    let reduction = current.shrink(&b.version, &saved)?;
    Ok((
        current.info == saved.info && current.files == saved.files,
        reduction,
    ))
}

fn save(
    registry: &Registry,
    a: &Archive,
    b: &mut Binding,
    confirm: Option<&str>,
) -> StudioResult<Value> {
    let result = Capture::read(&b.directory, &b.scope, b.product.clone())
        .and_then(|capture| publish(registry, a, b, capture, confirm));
    if let Err(ref e) = result {
        b.error = Some(sanitize(e.clone()).code);
        let _ = b.write(a);
    }
    result
}

fn publish(
    registry: &Registry,
    a: &Archive,
    b: &mut Binding,
    capture: Capture,
    confirmation: Option<&str>,
) -> StudioResult<Value> {
    let mut version = None;
    if let Some(id) = a.versions()?.into_iter().next() {
        let old = scope::validated(a, &id)?;
        let reduction = capture.shrink(&id, &old)?;
        if reduction.as_deref() != confirmation {
            return Err(StudioError::new(
                "PROTECTION_REDUCTION",
                "文件缺失、范围减少或内容大幅缩减，保留上一完整版本",
                "核对 status 或 preview。确需保留缩减版时提供本次 confirm_reduction",
            ));
        }
        if old.info == capture.info && old.files == capture.files {
            a.verify(&old.files)?;
            capture.confirm(&b.directory, &b.identity)?;
            version = Some(id);
        }
    }
    let created = version.is_none();
    let version = match version {
        Some(id) => id,
        None => a.append(
            &b.directory,
            &capture.files,
            &capture.info,
            b.quota_bytes,
            || capture.confirm(&b.directory, &b.identity),
        )?,
    };
    let saved = a.read::<Info>(&version)?;
    b.version = version;
    b.saved_ms = saved.saved_ms;
    b.revision = saved.info.revision;
    b.error = None;
    registry.associate(a, b, None)?;
    let mut report = b.report();
    report["created"] = json!(created);
    report["files"] = json!(saved.files.len());
    report["needs_rebuild"] = json!(registry.refresh(a).is_err());
    Ok(report)
}

fn relink(registry: &Registry, root: &Path, id: &str, version: &str) -> StudioResult<Value> {
    let archive = registry.archive(id)?;
    if registry.current(root)?.is_some() || archive.versions()?.first().is_none_or(|v| v != version)
    {
        return Err(unauthorized());
    }
    let saved = scope::validated(&archive, version)?;
    let mut b = registry::binding(&archive)?.ok_or_else(unauthorized)?;
    if !matches!(b.location(), "missing" | "replaced")
        || b.version != version
        || b.scope != saved.info.scope
    {
        return Err(unauthorized());
    }
    let key = identity(root)?;
    let capture = Capture::read(root, &b.scope, b.product.clone())?;
    if capture.files != saved.files {
        return Err(storage::archive::changed());
    }
    archive.verify(&saved.files)?;
    capture.confirm(root, &key)?;
    let old = std::mem::replace(&mut b.identity, key);
    b.directory = root.to_owned();
    b.error = None;
    registry.associate(&archive, &b, Some(&old))?;
    Ok(b.report())
}

fn history(a: &Archive, offset: usize, limit: usize) -> StudioResult<Value> {
    if !(1..=100).contains(&limit) {
        return Err(bad_input());
    }
    let ids = a.versions()?;
    let total = ids.len();
    let mut versions = Vec::new();
    for id in ids.into_iter().skip(offset).take(limit) {
        let row = match a.read::<Info>(&id) {
            Ok(v) => {
                json!({"version":id,"name":v.info.name,"product":v.info.product,"revision":v.info.revision,"managed":v.info.scope.project.is_some(),
                "files":v.files.len(),"bytes":v.files.values().map(|x|x.bytes).sum::<u64>(),"saved_ms":v.saved_ms,"manifest_valid":true})
            }
            Err(_) => json!({"version":id,"manifest_valid":false}),
        };
        versions.push(row);
    }
    let next = offset.saturating_add(versions.len());
    Ok(
        json!({"archive":a.id,"versions":versions,"total":total,"truncated":next<total,"next_offset":(next<total).then_some(next)}),
    )
}
