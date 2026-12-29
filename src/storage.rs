//! 本地文件边界。上层决定根目录、授权与入选文件，本层不解释业务记录。
pub(crate) mod archive;

use crate::contracts::{StudioError, StudioResult, digest};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

/// 拒绝绝对路径、父目录、符号链接与特殊文件，保护授权根目录。
pub fn checked_path(root: &Path, relative: &str) -> StudioResult<PathBuf> {
    let path = Path::new(relative);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(StudioError::new(
            "PATH_REJECTED",
            relative,
            "使用当前工作区内的普通相对路径",
        ));
    }
    let mut target = root.to_path_buf();
    for part in path.components() {
        target.push(part);
        match fs::symlink_metadata(&target) {
            Ok(metadata)
                if metadata.file_type().is_symlink()
                    || !(metadata.is_dir() || metadata.is_file()) =>
            {
                return Err(StudioError::new(
                    "PATH_REJECTED",
                    target.display().to_string(),
                    "使用工作区内的常规文件或目录",
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(target)
}

pub(crate) fn read_limit(path: &Path, limit: u64) -> StudioResult<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(StudioError::new(
            "SIZE_LIMIT",
            path.display().to_string(),
            "拆分超限文件或变更集",
        ));
    }
    Ok(bytes)
}

const LOCK_RETRY_STEP: Duration = Duration::from_millis(25);
const LOCK_RETRY_LIMIT: Duration = Duration::from_millis(2000);

/// 短暂争抢最多等 2000 毫秒（25 毫秒一步），仍占用则准确返回 WORKSPACE_BUSY。
pub(crate) fn try_lock_until(
    mut attempt: impl FnMut() -> std::result::Result<(), std::fs::TryLockError>,
) -> StudioResult<()> {
    let deadline = Instant::now() + LOCK_RETRY_LIMIT;
    loop {
        match attempt() {
            Ok(()) => return Ok(()),
            Err(error) => {
                let would_block = matches!(error, std::fs::TryLockError::WouldBlock);
                if !would_block || Instant::now() >= deadline {
                    return Err(StudioError::new(
                        "WORKSPACE_BUSY",
                        error.to_string(),
                        "等待当前写入结束后重试",
                    ));
                }
                std::thread::sleep(LOCK_RETRY_STEP);
            }
        }
    }
}

fn invalid_directory() -> StudioError {
    StudioError::new(
        "PRIVATE_DIRECTORY_INVALID",
        "本机存储位置或权限不符合要求",
        "选择独立、无链接、仅当前用户可访问的私有目录",
    )
}

/// 用私有目录本身作锁，读操作不需要创建锁文件。
pub(crate) fn lock_dir(dir: &Path, write: bool) -> StudioResult<File> {
    let file = File::open(dir)?;
    if write {
        try_lock_until(|| file.try_lock())?;
    } else {
        try_lock_until(|| file.try_lock_shared())?;
    }
    Ok(file)
}

/// 使用实际目录与文件系统身份。同名目录被替换或整份项目被移动均需重新授权。
pub(crate) fn identity(path: &Path) -> StudioResult<String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| invalid_directory())?;
    if !metadata.is_dir()
        || !path.is_absolute()
        || path.canonicalize().map_err(|_| invalid_directory())? != path
    {
        return Err(invalid_directory());
    }
    #[cfg(unix)]
    let marker = {
        use std::os::unix::fs::MetadataExt;
        format!("{}:{}:{}", metadata.dev(), metadata.ino(), metadata.uid())
    };
    #[cfg(not(unix))]
    let marker = format!("{:?}", metadata.created().map_err(|_| invalid_directory())?);
    Ok(digest(&serde_json::to_vec(&(
        path,
        marker,
        metadata.created().ok(),
    ))?))
}

pub(crate) fn private_dir(path: &Path, create: bool) -> StudioResult<()> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(invalid_directory());
    }
    if create {
        let mut existing = path;
        while !existing.try_exists()? {
            existing = existing.parent().ok_or_else(invalid_directory)?;
        }
        if existing.canonicalize()? != existing {
            return Err(invalid_directory());
        }
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .recursive(true)
            .create(path)
            .map_err(|_| invalid_directory())?;
    }
    identity(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let mode = fs::metadata(path).map_err(|_| invalid_directory())?.mode();
        if mode & 0o077 != 0 {
            return Err(invalid_directory());
        }
    }
    Ok(())
}

/// 流式生成，临时文件与目标在同一目录。失败只清理本次新建的临时文件。
pub(crate) fn atomic_file(
    path: &Path,
    write: impl FnOnce(&mut File) -> StudioResult<()>,
) -> StudioResult<()> {
    let parent = path.parent().ok_or_else(invalid_directory)?;
    fs::create_dir_all(parent)?;
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = parent.join(format!(
        ".pm-studio-write-{}-{stamp}-{seq}",
        std::process::id()
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        use std::os::unix::fs::PermissionsExt;
        if parent.metadata()?.permissions().mode() & 0o077 == 0 {
            options.mode(0o600);
        }
    }
    let mut file = options.open(&temporary)?;
    let result = (|| {
        write(&mut file)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub(crate) fn write_atomic(path: &Path, content: &[u8]) -> StudioResult<()> {
    atomic_file(path, |file| Ok(file.write_all(content)?))
}
