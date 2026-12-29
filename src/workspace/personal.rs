//! 个人库权限与待执行计划只由本机用户管理。共享项目不能声明授权。
use super::*;
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Rights {
    pub read: bool,
    pub disclose: bool,
    pub share: bool,
    pub export: bool,
    pub initialize: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub directory: PathBuf,
    pub rights: Rights,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Binding {
    pub directory: PathBuf,
    pub rights: Rights,
    pub key: String,
    identity: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    schema_version: u32,
    project: String,
    bindings: Vec<Binding>,
}

pub(crate) fn denied() -> StudioError {
    StudioError::new(
        "PERSONAL_NOT_AUTHORIZED",
        "本机没有对应授权，或原目录身份已变化",
        "由用户在项目外核对目录和授权范围",
    )
}

fn identity(path: &Path) -> StudioResult<String> {
    crate::storage::identity(path).map_err(|_| denied())
}

/// 只定位当前用户的私有根。没有授权记录时不得探测共享配置列出的旧目录。
pub(crate) fn store(root: &Path, create: bool) -> StudioResult<Option<PathBuf>> {
    let root = root.canonicalize().map_err(|_| denied())?;
    let home = crate::personal_home()?.join("memory");
    if !home.is_absolute()
        || home.starts_with(&root)
        || root.starts_with(&home)
        || home.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err(denied());
    }
    let mut parent = home.as_path();
    while !parent.try_exists().map_err(|_| denied())? {
        if !create {
            return Ok(None);
        }
        parent = parent.parent().ok_or_else(denied)?;
    }
    if parent.canonicalize().map_err(|_| denied())? != parent {
        return Err(denied());
    }
    crate::storage::private_dir(&home, create).map_err(|_| denied())?;
    let path = home.join(identity(&root)?);
    if !create && !path.try_exists().map_err(|_| denied())? {
        return Ok(None);
    }
    crate::storage::private_dir(&path, create).map_err(|_| denied())?;
    Ok(Some(path))
}

pub(crate) fn read_private<T: serde::de::DeserializeOwned>(
    dir: &Path,
    name: &str,
) -> StudioResult<Option<T>> {
    let path = checked_path(dir, name).map_err(|_| denied())?;
    if !path.try_exists().map_err(|_| denied())? {
        return Ok(None);
    }
    let bytes = read_limit(&path, MAX_TRANSACTION_BYTES).map_err(|_| denied())?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| denied())
}

pub(crate) fn save_private(dir: &Path, name: &str, value: &impl Serialize) -> StudioResult<()> {
    let path = checked_path(dir, name).map_err(|_| denied())?;
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() as u64 > MAX_TRANSACTION_BYTES {
        return Err(StudioError::new(
            "SIZE_LIMIT",
            "本机记录过大",
            "缩小分享范围",
        ));
    }
    write_atomic(&path, &bytes).map_err(|_| denied())
}

pub(crate) fn local_lock(dir: &Path) -> StudioResult<File> {
    let path = checked_path(dir, "registry.lock").map_err(|_| denied())?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|_| denied())?;
    try_lock_until(|| file.try_lock())?;
    Ok(file)
}

fn overlap(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}
fn independent(roots: &[PathBuf]) -> StudioResult<()> {
    if roots.len() > 16 || roots.iter().any(|p| !p.is_absolute()) {
        return Err(denied());
    }
    for (index, root) in roots.iter().enumerate() {
        if roots[..index].iter().any(|other| overlap(root, other)) {
            return Err(StudioError::new(
                "SCOPE_CONFLICT",
                "个人目录范围重叠",
                "选择互不重叠的目录",
            ));
        }
    }
    Ok(())
}

pub(crate) fn check_requested(root: &Path, paths: &[PathBuf]) -> StudioResult<()> {
    independent(paths)?;
    let granted = bindings(root)?;
    if paths.len() != granted.len()
        || !paths
            .iter()
            .zip(granted)
            .all(|(p, b)| b.directory == *p && b.current())
    {
        return Err(denied());
    }
    Ok(())
}

/// 仅从宿主本地命令调用。每次替换授权使旧导出计划失效。
pub fn authorize(root: &Path, grants: Vec<Grant>) -> StudioResult<Value> {
    let project = root.canonicalize().map_err(|_| denied())?;
    let directories: Vec<_> = grants.iter().map(|g| g.directory.clone()).collect();
    independent(&directories)?;
    let home = crate::personal_home()?;
    let generation = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| denied())?
        .as_nanos();
    let mut bound = Vec::new();
    for grant in grants {
        let dir = grant.directory;
        let rights = grant.rights;
        if overlap(&project, &dir)
            || overlap(&home.join("memory"), &dir)
            || overlap(&home.join("protection"), &dir)
            || (rights.initialize && !rights.export)
            || ((rights.disclose || rights.share) && !rights.read)
        {
            return Err(denied());
        }
        let identity = identity(&dir)?;
        let key = digest(format!("{identity}:{generation}").as_bytes());
        bound.push(Binding {
            directory: dir,
            rights,
            key,
            identity,
        });
    }
    let dir = store(&project, true)?.ok_or_else(denied)?;
    let _guard = local_lock(&dir)?;
    let registry = Registry {
        schema_version: 1,
        project: identity(&project)?,
        bindings: bound,
    };
    save_private(&dir, "bindings.json", &registry)?;
    Ok(json!({"authorized":registry.bindings.len(),"revoked":registry.bindings.is_empty()}))
}

pub(crate) fn bindings(root: &Path) -> StudioResult<Vec<Binding>> {
    let Some(dir) = store(root, false)? else {
        return Ok(vec![]);
    };
    let Some(registry) = read_private::<Registry>(&dir, "bindings.json")? else {
        return Ok(vec![]);
    };
    if registry.schema_version != 1
        || registry.project != identity(&root.canonicalize().map_err(|_| denied())?)?
        || registry.bindings.len() > 16
    {
        return Err(denied());
    }
    Ok(registry.bindings)
}

impl Binding {
    pub fn current(&self) -> bool {
        identity(&self.directory).is_ok_and(|id| id == self.identity)
    }
    pub fn note_id(&self, relative: &str) -> String {
        format!(
            "personal-{}",
            &digest(format!("{}:{relative}", self.identity).as_bytes())[..32]
        )
    }
    pub fn read_note(&self, relative: &str) -> StudioResult<String> {
        let mut remaining = MAX_FILE_BYTES;
        self.read_with_budget(relative, &mut remaining)
    }

    pub fn read_with_budget(&self, relative: &str, remaining: &mut u64) -> StudioResult<String> {
        if !self.rights.read || !self.current() || !allowed(relative) {
            return Err(denied());
        }
        let file = checked_path(&self.directory, relative).map_err(|_| denied())?;
        let metadata = file.metadata().map_err(|_| denied())?;
        if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES || metadata.len() > *remaining {
            return Err(denied());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if metadata.nlink() != 1 {
                return Err(denied());
            }
        }
        // 打开前计入预算，损坏、非 UTF-8 或读取中变化的文件也占用额度。
        *remaining -= metadata.len();
        let bytes = read_limit(&file, metadata.len()).map_err(|_| denied())?;
        if bytes.len() as u64 != metadata.len() || !self.current() {
            return Err(denied());
        }
        String::from_utf8(bytes).map_err(|_| denied())
    }
}

fn allowed(relative: &str) -> bool {
    relative.ends_with(".md")
        && !relative.contains('\\')
        && relative
            .split('/')
            .all(|s| !s.is_empty() && !s.starts_with('.') && s != "node_modules")
}

/// 按需枚举，只返回普通 Markdown。跳过隐藏目录，任何不可核路径均报告部分结果。
pub(crate) fn notes(binding: &Binding, remaining: &mut usize) -> (Vec<String>, bool) {
    let mut pending = vec![PathBuf::new()];
    let mut output = Vec::new();
    let mut partial = false;
    while let Some(dir) = pending.pop() {
        if !binding.current()
            || (!dir.as_os_str().is_empty()
                && dir
                    .to_str()
                    .is_none_or(|name| checked_path(&binding.directory, name).is_err()))
        {
            partial = true;
            continue;
        }
        let Ok(entries) = fs::read_dir(binding.directory.join(&dir)) else {
            partial = true;
            continue;
        };
        for entry in entries {
            if *remaining == 0 {
                return (output, true);
            }
            *remaining -= 1;
            let Ok(entry) = entry else {
                partial = true;
                continue;
            };
            let relative = dir.join(entry.file_name());
            if entry.file_name().to_string_lossy().starts_with('.')
                || entry.file_name() == "node_modules"
            {
                continue;
            }
            let Some(name) = relative.to_str() else {
                partial = true;
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                partial = true;
                continue;
            };
            if checked_path(&binding.directory, name).is_err() || relative.components().count() > 64
            {
                partial = true;
                continue;
            }
            if kind.is_dir() {
                pending.push(relative);
            } else if kind.is_file() && allowed(name) {
                output.push(name.to_owned());
            }
        }
    }
    output.sort();
    (output, partial)
}

// 老项目切换门禁或转正仍保留本地配置值。恢复时从原配置重组，事务只写摘要和非私有字段。
impl Journal {
    pub(super) fn protect_config(&mut self) -> StudioResult<()> {
        for change in &mut self.request.changes {
            if change.path != ".pm-studio/project.json" {
                continue;
            }
            let mut config: ProjectConfig = serde_json::from_slice(&change.bytes()?)?;
            if !config.personal_roots.is_empty() {
                self.legacy_config_digest = Some(digest(&serde_json::to_vec_pretty(&config)?));
                config.personal_roots.clear();
                change.content = serde_json::to_string_pretty(&config)?;
                change.encoding = None;
            }
        }
        Ok(())
    }

    pub(super) fn restore_config(&mut self, current: &ProjectConfig) -> StudioResult<()> {
        let Some(expected) = &self.legacy_config_digest else {
            return Ok(());
        };
        let conflict = || {
            StudioError::new(
                "RECOVERY_CONFLICT",
                "项目原配置已变化",
                "请在原机核对配置后恢复事务",
            )
        };
        let change = self
            .request
            .changes
            .iter_mut()
            .find(|c| c.path == ".pm-studio/project.json")
            .ok_or_else(conflict)?;
        let mut config: ProjectConfig = serde_json::from_slice(&change.bytes()?)?;
        config.personal_roots.clone_from(&current.personal_roots);
        change.content = serde_json::to_string_pretty(&config)?;
        if &digest(&change.bytes()?) != expected {
            return Err(conflict());
        }
        Ok(())
    }
}
