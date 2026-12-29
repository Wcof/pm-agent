//! PM 入选范围和恢复复验。业务目录、任务与项目配置沿用 M1 的枚举和修订规则。
use super::*;
use crate::{
    memory,
    workspace::{self, ProjectConfig, Workspace},
};
use std::collections::BTreeSet;
use storage::archive::{self, Files, Version, invalid, valid_relative};

pub(super) const CONFIG: &str = ".pm-studio/project.json";
const RUNS: &str = ".pm-studio/runs/";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Project {
    id: String,
    data_root: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    pub project: Option<Project>,
    pub originals: BTreeSet<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Info {
    pub scope: Scope,
    pub name: String,
    pub product: Option<String>,
    pub revision: Option<String>,
}

pub(super) struct Capture {
    pub info: Info,
    pub files: Files,
}

fn rejected() -> StudioError {
    StudioError::new(
        "PROTECTION_PATH_REJECTED",
        "选定范围包含不支持、重复、重叠或敏感的路径",
        "使用项目根下的普通原件，单独处理私有配置和未迁移记录",
    )
}

fn safe_content(name: &str) -> bool {
    name.split('/').all(|part| {
        let lower = part.to_ascii_lowercase();
        !matches!(
            lower.as_str(),
            ".git"
                | ".ssh"
                | ".aws"
                | ".pm-studio"
                | ".codex"
                | ".claude"
                | ".agents"
                | ".npmrc"
                | ".netrc"
                | ".gnupg"
                | "id_rsa"
                | "id_ed25519"
        ) && !lower.starts_with(".env")
            && !lower.starts_with(".pm-studio-write-")
            && !matches!(
                lower.split('.').next(),
                Some(
                    "credentials"
                        | "secrets"
                        | "secret"
                        | "passwords"
                        | "token"
                        | "tokens"
                        | "auth"
                )
            )
            && !matches!(
                lower.rsplit('.').next(),
                Some("key" | "pem" | "p12" | "pfx" | "jks" | "kdbx" | "env")
            )
    })
}

fn original(name: &str) -> bool {
    valid_relative(name)
        && safe_content(name)
        && name
            .split('/')
            .all(|part| !part.starts_with('.') && !part.eq_ignore_ascii_case("node_modules"))
        && Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "md" | "markdown"
                        | "txt"
                        | "html"
                        | "htm"
                        | "css"
                        | "js"
                        | "mjs"
                        | "json"
                        | "csv"
                        | "tsv"
                        | "yaml"
                        | "yml"
                        | "xml"
                        | "svg"
                        | "png"
                        | "jpg"
                        | "jpeg"
                        | "webp"
                        | "avif"
                        | "gif"
                        | "ico"
                        | "woff"
                        | "woff2"
                        | "ttf"
                        | "otf"
                        | "pdf"
                        | "docx"
                        | "xlsx"
                        | "pptx"
                        | "fig"
                        | "mp4"
                        | "webm"
                )
            })
}

impl Project {
    fn from_config(config: &ProjectConfig) -> StudioResult<Self> {
        workspace::validate_config(config)?;
        if !config.personal_roots.is_empty()
            || !valid_relative(&config.data_root)
            || !safe_content(&config.data_root)
            || config
                .primary_prototype_dir
                .as_deref()
                .is_some_and(|v| !valid_relative(v) || !safe_content(v))
        {
            return Err(rejected());
        }
        Ok(Self {
            id: config.id.clone(),
            data_root: config.data_root.clone(),
        })
    }

    fn contains(&self, name: &str) -> bool {
        if name == CONFIG {
            return true;
        }
        if let Some(suffix) = name.strip_prefix(RUNS) {
            return safe_content(suffix);
        }
        let path = Path::new(name);
        let artifacts = Path::new(&self.data_root).join("artifacts");
        path.starts_with(&self.data_root)
            && name != self.data_root
            && safe_content(name)
            && !path
                .ancestors()
                .skip(1)
                .any(|dir| dir.starts_with(&artifacts) && workspace::is_artifact_cache(dir))
    }
}

impl Scope {
    pub fn select(root: &Path, files: Vec<String>) -> StudioResult<Self> {
        let count = files.len();
        let project = if storage::checked_path(root, CONFIG)?.try_exists()? {
            Some(Project::from_config(
                Workspace::open_readonly(root)?.config(),
            )?)
        } else {
            None
        };
        let scope = Self {
            project,
            originals: files.into_iter().collect(),
        };
        if scope.originals.len() != count {
            return Err(rejected());
        }
        scope.validate()?;
        Ok(scope)
    }

    pub fn validate(&self) -> StudioResult<()> {
        if self.originals.len() > 256
            || self.project.is_none() && self.originals.is_empty()
            || self.originals.iter().any(|n| {
                !original(n)
                    || self
                        .project
                        .as_ref()
                        .is_some_and(|p| Path::new(n).starts_with(&p.data_root))
            })
        {
            return Err(rejected());
        }
        Ok(())
    }

    /// 显式原件独立于项目修订。未初始化的授权不会因项目后来出现而自动扩大。
    fn revision(&self, files: &Files) -> StudioResult<Option<String>> {
        self.validate()?;
        if !self.originals.iter().all(|name| files.contains_key(name)) {
            return Err(invalid());
        }
        let Some(project) = &self.project else {
            if files.len() != self.originals.len() {
                return Err(invalid());
            }
            return Ok(None);
        };
        if !files.contains_key(CONFIG) {
            return Err(invalid());
        }
        let mut managed = Vec::new();
        let mut size = 0;
        for (name, entry) in files {
            if self.originals.contains(name) {
                continue;
            }
            if !project.contains(name) || entry.bytes > workspace::MAX_FILE_BYTES {
                return Err(rejected());
            }
            size += entry.bytes;
            workspace::check_collection_size(size)?;
            managed.push((name.clone(), entry.digest.clone()));
        }
        Ok(Some(workspace::revision_for(&managed)?))
    }
}

/// 画布写锁独立于 M1。仅检查各画布的写入标记，避免读取编辑历史与请求正文。
fn check_canvas(root: &Path) -> StudioResult<()> {
    let dir = storage::checked_path(root, ".pm-studio/canvas")?;
    if dir.try_exists()? {
        for (index, entry) in fs::read_dir(&dir)?.enumerate() {
            let entry = entry?;
            if index >= 4096 || entry.file_type()?.is_symlink() {
                return Err(rejected());
            }
            if entry.file_type()?.is_dir() && entry.path().join("writing.lock").try_exists()? {
                return Err(StudioError::new(
                    "WORKSPACE_BUSY",
                    "画布正在写入",
                    "等待画布提交后保存",
                ));
            }
        }
    }
    Ok(())
}

impl Capture {
    pub fn read(root: &Path, scope: &Scope, product: Option<String>) -> StudioResult<Self> {
        scope.validate()?;
        check_canvas(root)?;
        let ws = scope
            .project
            .as_ref()
            .map(|_| Workspace::open_readonly(root))
            .transpose()?;
        let mut paths: Vec<_> = scope.originals.iter().cloned().collect();
        let name = if let Some(ws) = &ws {
            let project = Project::from_config(ws.config())?;
            if scope.project.as_ref() != Some(&project) {
                return Err(StudioError::new(
                    "PROTECTION_SCOPE_CHANGED",
                    "项目身份或业务目录已变化",
                    "核对配置与本机授权范围",
                ));
            }
            let managed = ws.managed_files()?;
            if managed.iter().any(|p| !project.contains(p)) {
                return Err(rejected());
            }
            if memory::local::handoff(ws)["requires_local_review"] != false {
                return Err(rejected());
            }
            paths.extend(managed);
            ws.config().name.clone()
        } else {
            root.file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(rejected)?
                .to_owned()
        };
        let files = archive::inspect(root, paths)?;
        let revision = scope.revision(&files)?;
        check_canvas(root)?;
        Ok(Self {
            info: Info {
                scope: scope.clone(),
                name,
                product,
                revision,
            },
            files,
        })
    }

    pub fn confirm(&self, root: &Path, identity: &str) -> StudioResult<()> {
        if storage::identity(root)? != identity {
            return Err(archive::changed());
        }
        let current = Self::read(root, &self.info.scope, self.info.product.clone())?;
        if current.info != self.info
            || current.files != self.files
            || storage::identity(root)? != identity
        {
            return Err(archive::changed());
        }
        Ok(())
    }

    pub fn describe(&self) -> Value {
        let mut unique = BTreeSet::new();
        let bytes: u64 = self.files.values().map(|b| b.bytes).sum();
        let unique_bytes: u64 = self
            .files
            .values()
            .filter(|b| unique.insert(&b.digest))
            .map(|b| b.bytes)
            .sum();
        json!({"files":self.files.len(),"bytes":bytes,"unique_bytes":unique_bytes,"managed":self.info.scope.project.is_some(),"revision":self.info.revision,
            "originals":self.info.scope.originals,"data_root":self.info.scope.project.as_ref().map(|p|&p.data_root)})
    }

    pub fn shrink(&self, id: &str, old: &Version<Info>) -> StudioResult<Option<String>> {
        let reduced = old.files.iter().any(|(path, previous)| {
            self.files.get(path).is_none_or(|current| {
                previous.bytes > 0 && (current.bytes == 0 || current.bytes * 4 < previous.bytes)
            })
        });
        Ok(if reduced {
            Some(digest(&serde_json::to_vec(&(id, &self.info, &self.files))?))
        } else {
            None
        })
    }
}

/// 清单可来自旧副本。恢复前按当前 PM 规则重验路径、配置和修订，不信任索引。
pub(super) fn validated(archive: &Archive, version: &str) -> StudioResult<Version<Info>> {
    let saved = archive.read::<Info>(version)?;
    let info = &saved.info;
    if info.scope.revision(&saved.files)? != info.revision {
        return Err(invalid());
    }
    if let Some(project) = &info.scope.project {
        let config: ProjectConfig = serde_json::from_slice(
            &archive.bytes(&saved.files[CONFIG], workspace::MAX_FILE_BYTES)?,
        )
        .map_err(|_| invalid())?;
        if &Project::from_config(&config)? != project || config.name != info.name {
            return Err(invalid());
        }
        for (path, blob) in &saved.files {
            if path.starts_with(&format!("{}/exports/", project.data_root))
                && path.ends_with(".json")
            {
                let value: Value =
                    serde_json::from_slice(&archive.bytes(blob, workspace::MAX_FILE_BYTES)?)
                        .map_err(|_| invalid())?;
                if !memory::local::shareable_export(&value) {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(saved)
}

pub(super) fn restore(archive: &Archive, saved: &Version<Info>, target: &Path) -> StudioResult<()> {
    let managed = saved.info.scope.project.as_ref();
    archive.restore(&saved.files, target, managed.map(|_| CONFIG))?;
    if let Some(project) = managed {
        workspace::create_business_dirs(target, &project.data_root)?;
        fs::create_dir_all(storage::checked_path(target, ".pm-studio/runs")?)?;
        let ws = Workspace::open_readonly(target)?;
        if Some(ws.snapshot()?.revision) != saved.info.revision
            || memory::local::handoff(&ws)["requires_local_review"] != false
        {
            return Err(invalid());
        }
    }
    if archive::inspect(target, saved.files.keys().cloned())? != saved.files {
        return Err(invalid());
    }
    Ok(())
}
