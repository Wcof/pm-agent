//! 按内容保存文件。一个 Archive 对应一份可独立校验、恢复和移除的历史。
//! 调用方持有所属存储的写锁，传入范围和领域元数据。本层不解析业务原稿。
use super::{atomic_file, checked_path, private_dir, read_limit, write_atomic};
use crate::contracts::{StudioError, StudioResult, digest};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_BLOB: u64 = 256 * 1024 * 1024;
const MAX_SET: u64 = 512 * 1024 * 1024;
const MAX_FILES: usize = 40_256;
const MAX_VERSIONS: usize = 4096;
const MAX_OBJECTS: usize = 100_000;
const MAX_MANIFEST: u64 = 16 * 1024 * 1024;
pub(crate) type Files = BTreeMap<String, Blob>;

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Blob {
    pub bytes: u64,
    pub digest: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Version<T> {
    schema_version: u32,
    archive: String,
    sequence: u32,
    pub saved_ms: u64,
    pub info: T,
    pub files: Files,
}

pub(crate) struct Archive {
    pub id: String,
    pub dir: PathBuf,
}

pub(crate) fn invalid() -> StudioError {
    StudioError::new(
        "ARCHIVE_INVALID",
        "保护记录不完整或内容校验失败",
        "核对存储权限、版本清单与对象，尝试其他已校验版本",
    )
}
fn limit() -> StudioError {
    StudioError::new(
        "PROTECTION_LIMIT",
        "选定文件、容量或版本数量超出保护上限",
        "缩小范围或另行留存，原版本仍保留",
    )
}
pub(crate) fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}

pub(crate) fn valid_relative(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 4096
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && name.split('/').count() <= 66
        && name
            .split('/')
            .all(|p| !matches!(p, "" | "." | "..") && p.len() <= 255)
}

fn single_file(meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return false;
        }
    }
    meta.is_file()
}

pub(crate) fn read_record(path: &Path, max: u64) -> StudioResult<Vec<u8>> {
    if !single_file(&fs::symlink_metadata(path)?) || path.canonicalize()? != path {
        return Err(invalid());
    }
    read_limit(path, max).map_err(|_| invalid())
}

/// 读前、读后检查路径与打开的句柄。边复制边计算，限制读入量，避免把整个原型放进内存。
fn stream(path: &Path, mut output: impl Write) -> StudioResult<Blob> {
    let before = fs::symlink_metadata(path)?;
    if !single_file(&before) || path.canonicalize()? != path {
        return Err(StudioError::new(
            "PROTECTION_PATH_REJECTED",
            "保护范围含链接或特殊文件",
            "仅使用真实根下的普通文件",
        ));
    }
    if before.len() > MAX_BLOB {
        return Err(limit());
    }
    let same = |m: &fs::Metadata| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if before.dev() != m.dev()
                || before.ino() != m.ino()
                || before.ctime() != m.ctime()
                || before.ctime_nsec() != m.ctime_nsec()
            {
                return false;
            }
        }
        single_file(m) && m.len() == before.len() && m.modified().ok() == before.modified().ok()
    };
    let mut input = File::open(path)?;
    if !same(&input.metadata()?) {
        return Err(changed());
    }
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut bytes = 0u64;
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > before.len() {
            return Err(changed());
        }
        hasher.update(&buffer[..n]);
        output.write_all(&buffer[..n])?;
    }
    if bytes != before.len()
        || !same(&input.metadata()?)
        || !same(&fs::symlink_metadata(path)?)
        || path.canonicalize()? != path
    {
        return Err(changed());
    }
    Ok(Blob {
        bytes,
        digest: format!("{:x}", hasher.finalize()),
    })
}

pub(crate) fn changed() -> StudioError {
    StudioError::new(
        "PROTECTION_CHANGED",
        "保护期间文件或目录身份发生变化",
        "等待写入结束，重新核对当前范围并保存",
    )
}

pub(crate) fn inspect(root: &Path, paths: impl IntoIterator<Item = String>) -> StudioResult<Files> {
    let mut files = Files::new();
    let mut total = 0u64;
    for name in paths {
        if !valid_relative(&name) || files.contains_key(&name) {
            return Err(invalid());
        }
        let path = checked_path(root, &name)?;
        let size = fs::symlink_metadata(&path)?.len();
        if files.len() >= MAX_FILES || size > MAX_SET - total {
            return Err(limit());
        }
        let entry = stream(&path, std::io::sink())?;
        if size != entry.bytes {
            return Err(changed());
        }
        total += size;
        files.insert(name, entry);
    }
    Ok(files)
}

pub(crate) fn validate_files(files: &Files) -> StudioResult<()> {
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(invalid());
    }
    let mut total = 0;
    for (name, object) in files {
        if !valid_relative(name) || !is_hash(&object.digest) || object.bytes > MAX_BLOB {
            return Err(invalid());
        }
        total += object.bytes;
        if total > MAX_SET
            || Path::new(name)
                .ancestors()
                .skip(1)
                .any(|p| p.to_str().is_some_and(|s| files.contains_key(s)))
        {
            return Err(invalid());
        }
    }
    Ok(())
}

impl Archive {
    pub fn open(parent: &Path, id: &str, create: bool) -> StudioResult<Self> {
        if !is_hash(id) {
            return Err(invalid());
        }
        let dir = checked_path(parent, id)?;
        if create && dir.try_exists()? {
            return Err(invalid());
        }
        private_dir(&dir, create)?;
        for sub in ["objects", "versions"] {
            private_dir(&checked_path(&dir, sub)?, create)?;
        }
        if create {
            File::open(&dir)?.sync_all()?;
            File::open(parent)?.sync_all()?;
        }
        Ok(Self { id: id.into(), dir })
    }

    fn object(&self, entry: &Blob) -> StudioResult<PathBuf> {
        if !is_hash(&entry.digest) {
            return Err(invalid());
        }
        checked_path(&self.dir, &format!("objects/{}", entry.digest))
    }

    /// 已发布的清单以递增序号排序，不依赖系统时钟。未完成的临时文件不算版本。
    pub fn versions(&self) -> StudioResult<Vec<String>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(checked_path(&self.dir, "versions")?)? {
            let entry = entry?;
            let name = entry.file_name().into_string().map_err(|_| invalid())?;
            if name.starts_with(".pm-studio-write-") {
                continue;
            }
            let id = name.strip_suffix(".json").ok_or_else(invalid)?;
            version_hash(id)?;
            if ids.len() >= MAX_VERSIONS || !entry.file_type()?.is_file() {
                return Err(invalid());
            }
            ids.push(id.to_owned());
        }
        ids.sort_unstable_by(|a, b| b.cmp(a));
        if ids.windows(2).any(|pair| pair[0][..8] == pair[1][..8]) {
            return Err(invalid());
        }
        Ok(ids)
    }

    pub fn read<T: DeserializeOwned>(&self, id: &str) -> StudioResult<Version<T>> {
        let expected = version_hash(id)?;
        let path = checked_path(&self.dir, &format!("versions/{id}.json"))?;
        let bytes = read_record(&path, MAX_MANIFEST).map_err(|_| invalid())?;
        if digest(&bytes) != expected {
            return Err(invalid());
        }
        let value: Version<T> = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if value.schema_version != 1
            || value.archive != self.id
            || value.sequence == 0
            || id[..8].parse::<u32>() != Ok(value.sequence)
        {
            return Err(invalid());
        }
        validate_files(&value.files)?;
        Ok(value)
    }

    pub fn bytes(&self, entry: &Blob, limit: u64) -> StudioResult<Vec<u8>> {
        let bytes = read_record(&self.object(entry)?, limit).map_err(|_| invalid())?;
        if bytes.len() as u64 != entry.bytes || digest(&bytes) != entry.digest {
            return Err(invalid());
        }
        Ok(bytes)
    }

    pub fn verify(&self, files: &Files) -> StudioResult<()> {
        validate_files(files)?;
        let mut seen = BTreeSet::new();
        for object in files.values() {
            if seen.insert((&object.digest, object.bytes))
                && stream(&self.object(object)?, std::io::sink()).map_err(|_| invalid())? != *object
            {
                return Err(invalid());
            }
        }
        Ok(())
    }

    /// 统计真实占用。中断后尚未被清单引用的对象也占额度，不因重启重复分配。
    pub fn inventory(&self) -> StudioResult<BTreeMap<String, u64>> {
        let mut sizes = BTreeMap::new();
        for area in ["objects", "versions"] {
            for entry in fs::read_dir(checked_path(&self.dir, area)?)? {
                let entry = entry?;
                let name = entry.file_name().into_string().map_err(|_| invalid())?;
                if !name.starts_with(".pm-studio-write-")
                    && (if area == "objects" {
                        !is_hash(&name)
                    } else {
                        name.strip_suffix(".json")
                            .is_none_or(|v| version_hash(v).is_err())
                    })
                {
                    return Err(invalid());
                }
                let meta = fs::symlink_metadata(entry.path())?;
                if !single_file(&meta) || sizes.len() >= MAX_OBJECTS + MAX_VERSIONS {
                    return Err(invalid());
                }
                sizes.insert(format!("{area}/{name}"), meta.len());
            }
        }
        Ok(sizes)
    }

    /// 只写缺少的对象。清单是提交点，调用方在发布前重新确认业务选择与当前内容。
    pub fn append<T: Serialize>(
        &self,
        root: &Path,
        files: &Files,
        info: &T,
        quota: u64,
        confirm: impl FnOnce() -> StudioResult<()>,
    ) -> StudioResult<String> {
        validate_files(files)?;
        let previous = self.versions()?;
        if previous.len() >= MAX_VERSIONS {
            return Err(limit());
        }
        let number = match previous.first() {
            Some(id) => id[..8].parse::<u32>().map_err(|_| invalid())? + 1,
            None => 1,
        };
        let saved_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| invalid())?
            .as_millis() as u64;
        let manifest = serde_json::to_vec(&Version {
            schema_version: 1,
            archive: self.id.clone(),
            sequence: number,
            saved_ms,
            info,
            files: files.clone(),
        })?;
        if manifest.len() as u64 > MAX_MANIFEST || number > 99_999_999 {
            return Err(limit());
        }
        let id = format!("{number:08}-{}", digest(&manifest));
        let destination = checked_path(&self.dir, &format!("versions/{id}.json"))?;
        let sizes = self.inventory()?;
        let mut need = sizes
            .values()
            .fold(manifest.len() as u64, |sum, n| sum.saturating_add(*n));
        let mut added = BTreeMap::new();
        for (name, object) in files {
            if !sizes.contains_key(&format!("objects/{}", object.digest))
                && added.insert(&object.digest, (name, object)).is_none()
            {
                need = need.saturating_add(object.bytes);
            }
        }
        if need > quota || sizes.len() + added.len() + 1 > MAX_OBJECTS + MAX_VERSIONS {
            return Err(StudioError::new(
                "PROTECTION_CAPACITY",
                "保护空间不足，未发布新版本",
                "保留历史，核对可用空间与本项目额度后重试",
            ));
        }
        for (name, expected) in added.into_values() {
            let path = self.object(expected)?;
            if path.try_exists()? {
                return Err(invalid());
            }
            atomic_file(&path, |out| {
                if stream(&checked_path(root, name)?, out)? != *expected {
                    return Err(changed());
                }
                Ok(())
            })?;
        }
        self.verify(files)?;
        confirm()?;
        if destination.try_exists()? {
            return Err(invalid());
        }
        write_atomic(&destination, &manifest)?;
        if read_record(&destination, MAX_MANIFEST)? != manifest {
            return Err(invalid());
        }
        Ok(id)
    }

    /// 目标必须整体新建。先校验所有对象，逐个以独占方式创建并复读，最后发布调用方指定的入口。
    pub fn restore(&self, files: &Files, target: &Path, last: Option<&str>) -> StudioResult<()> {
        if fs::symlink_metadata(target).is_ok() {
            return Err(StudioError::new(
                "DESTINATION_EXISTS",
                "恢复目标已存在",
                "选择尚不存在的新目录，保留现有文件",
            ));
        }
        let parent = target.parent().ok_or_else(invalid)?;
        if !target.is_absolute()
            || parent.canonicalize()? != parent
            || target.file_name().is_none()
            || last.is_some_and(|p| !files.contains_key(p))
        {
            return Err(invalid());
        }
        self.verify(files)?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(target)?;
        let mut ordered = files.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|(name, _)| Some(name.as_str()) == last);
        let mut dirs = BTreeSet::new();
        for (name, entry) in ordered {
            let path = checked_path(target, name)?;
            let dir = path.parent().ok_or_else(invalid)?;
            builder.recursive(true).create(dir)?;
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(checked_path(target, name)?)?;
            if stream(&self.object(entry)?, &mut file)? != *entry {
                return Err(invalid());
            }
            file.sync_all()?;
            if stream(&path, std::io::sink())? != *entry {
                return Err(invalid());
            }
            dirs.extend(
                dir.ancestors()
                    .take_while(|p| p.starts_with(target))
                    .map(Path::to_owned),
            );
        }
        for dir in dirs.iter().rev() {
            File::open(dir)?.sync_all()?;
        }
        File::open(parent)?.sync_all()?;
        Ok(())
    }
}

fn version_hash(id: &str) -> StudioResult<&str> {
    let (order, hash) = id.split_once('-').ok_or_else(invalid)?;
    if order.len() != 8 || !order.bytes().all(|c| c.is_ascii_digit()) || !is_hash(hash) {
        return Err(invalid());
    }
    Ok(hash)
}
