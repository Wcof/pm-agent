//! 本机项目关联与可重建的检索目录。索引仅用于排序和展示，任何写入都重新核对授权记录。
use super::*;
use std::collections::BTreeMap;
use storage::{
    archive::{invalid, is_hash, read_record},
    checked_path, identity, private_dir, write_atomic,
};

const MAX_PROJECTS: usize = 4096;
const MAX_METADATA: u64 = 2 * 1024 * 1024;
const MAX_INDEX: u64 = 8 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    pub schema_version: u32,
    pub directory: PathBuf,
    pub identity: String,
    pub archive: String,
    pub owner: String,
    pub scope: Scope,
    pub product: Option<String>,
    pub quota_bytes: u64,
    pub paused: bool,
    pub error: Option<String>,
    pub version: String,
    pub saved_ms: u64,
    pub revision: Option<String>,
}

impl Binding {
    pub fn location(&self) -> &'static str {
        match fs::symlink_metadata(&self.directory) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "missing",
            Err(_) => "unavailable",
            Ok(_) if identity(&self.directory).is_ok_and(|key| key == self.identity) => "connected",
            Ok(_) => "replaced",
        }
    }
    pub fn state(&self) -> &'static str {
        if self.paused {
            "paused"
        } else if self.error.is_some() {
            "failed"
        } else {
            "protected"
        }
    }
    pub fn report(&self) -> Value {
        json!({"archive":self.archive,"state":self.state(),"error":self.error,"revision":self.revision,
            "version":self.version,"saved_ms":self.saved_ms,"managed":self.scope.project.is_some(),
            "original_count":self.scope.originals.len(),"quota_bytes":self.quota_bytes,"product":self.product})
    }
    pub fn write(&self, archive: &Archive) -> StudioResult<()> {
        if self.archive != archive.id || self.owner != identity(&archive.dir)? {
            return Err(invalid());
        }
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > MAX_METADATA {
            return Err(invalid());
        }
        write_atomic(&checked_path(&archive.dir, "binding.json")?, &bytes)
    }
}

pub(super) fn binding(archive: &Archive) -> StudioResult<Option<Binding>> {
    let path = checked_path(&archive.dir, "binding.json")?;
    if !path.try_exists()? {
        return Ok(None);
    }
    let b: Binding =
        serde_json::from_slice(&read_record(&path, MAX_METADATA)?).map_err(|_| invalid())?;
    if b.schema_version != 1
        || b.archive != archive.id
        || b.owner != identity(&archive.dir)?
        || !is_hash(&b.identity)
        || !b.directory.is_absolute()
    {
        return Err(invalid());
    }
    b.scope.validate()?;
    Ok(Some(b))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    product: Option<String>,
    version: String,
    saved_ms: u64,
    managed: bool,
}

type Entries = BTreeMap<String, Entry>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    schema_version: u32,
    digest: String,
    entries: Entries,
}

pub(super) struct Registry {
    pub dir: PathBuf,
    archives: PathBuf,
}

pub(super) fn separated(root: &Path) -> StudioResult<()> {
    let home = crate::personal_home()?;
    if !home.is_absolute() || root.starts_with(&home) || home.starts_with(root) {
        return Err(StudioError::new(
            "PROTECTION_OVERLAP",
            "保护目录与工作副本必须分离",
            "使用项目外的独立本机目录",
        ));
    }
    Ok(())
}

impl Registry {
    pub fn open(create: bool) -> StudioResult<Option<Self>> {
        let dir = crate::personal_home()?.join("protection");
        if !create && !dir.try_exists()? {
            return Ok(None);
        }
        private_dir(&dir, create)?;
        let archives = checked_path(&dir, "archives")?;
        private_dir(&archives, create)?;
        if create {
            private_dir(&checked_path(&dir, "links")?, true)?;
        }
        Ok(Some(Self { dir, archives }))
    }
    pub fn archive(&self, id: &str) -> StudioResult<Archive> {
        Archive::open(&self.archives, id, false)
    }
    pub fn create(&self, key: &str) -> StudioResult<Archive> {
        if self.ids()?.len() >= MAX_PROJECTS {
            return Err(invalid());
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| invalid())?
            .as_nanos();
        let id = digest(format!("{key}-{now}-{}", std::process::id()).as_bytes());
        Archive::open(&self.archives, &id, true)
    }
    fn pointer(&self, key: &str) -> StudioResult<PathBuf> {
        if !is_hash(key) {
            return Err(invalid());
        }
        checked_path(&self.dir, &format!("links/{key}"))
    }
    pub fn current(&self, root: &Path) -> StudioResult<Option<(Archive, Binding)>> {
        let key = identity(root)?;
        let path = self.pointer(&key)?;
        if !path.try_exists()? {
            return Ok(None);
        }
        private_dir(path.parent().ok_or_else(invalid)?, false)?;
        let id = read_record(&path, 64)?;
        let archive = self.archive(std::str::from_utf8(&id).map_err(|_| invalid())?)?;
        let grant = binding(&archive)?.ok_or_else(invalid)?;
        if grant.identity != key || grant.directory != root {
            return Err(unauthorized());
        }
        Ok(Some((archive, grant)))
    }
    pub fn associate(
        &self,
        archive: &Archive,
        grant: &Binding,
        old_key: Option<&str>,
    ) -> StudioResult<()> {
        let path = self.pointer(&grant.identity)?;
        private_dir(path.parent().ok_or_else(invalid)?, true)?;
        if grant.location() != "connected" {
            return Err(unauthorized());
        }
        if path.try_exists()? && read_record(&path, 64)? != archive.id.as_bytes() {
            return Err(unauthorized());
        }
        grant.write(archive)?;
        // 索引指针最后发布。中断时不会留下指向缺失授权的新入口。
        write_atomic(&path, archive.id.as_bytes())?;
        if let Some(previous) = old_key.filter(|s| **s != grant.identity) {
            self.unlink(previous, &archive.id)?;
        }
        Ok(())
    }
    fn unlink(&self, key: &str, id: &str) -> StudioResult<()> {
        let path = self.pointer(key)?;
        if path.try_exists()? && read_record(&path, 64)? == id.as_bytes() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
    fn ids(&self) -> StudioResult<Vec<String>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.archives)? {
            let entry = entry?;
            let name = entry.file_name().into_string().map_err(|_| invalid())?;
            if !is_hash(&name) || !entry.file_type()?.is_dir() || ids.len() >= MAX_PROJECTS {
                return Err(invalid());
            }
            ids.push(name);
        }
        Ok(ids)
    }
    fn index(&self) -> StudioResult<Entries> {
        let path = checked_path(&self.dir, "index.json")?;
        let index: Index =
            serde_json::from_slice(&read_record(&path, MAX_INDEX)?).map_err(|_| invalid())?;
        if index.schema_version != 1
            || index.entries.len() > MAX_PROJECTS
            || index.entries.keys().any(|id| !is_hash(id))
            || digest(&serde_json::to_vec(&index.entries)?) != index.digest
        {
            return Err(invalid());
        }
        Ok(index.entries)
    }
    fn write_index(&self, entries: Entries) -> StudioResult<()> {
        let value = Index {
            schema_version: 1,
            digest: digest(&serde_json::to_vec(&entries)?),
            entries,
        };
        let bytes = serde_json::to_vec(&value)?;
        if bytes.len() as u64 > MAX_INDEX {
            return Err(invalid());
        }
        write_atomic(&checked_path(&self.dir, "index.json")?, &bytes)
    }
    fn entry(archive: &Archive) -> StudioResult<Entry> {
        let version = archive.versions()?.into_iter().next().ok_or_else(invalid)?;
        let saved = scope::validated(archive, &version)?;
        Ok(Entry {
            name: saved.info.name,
            product: saved.info.product,
            version,
            saved_ms: saved.saved_ms,
            managed: saved.info.scope.project.is_some(),
        })
    }
    fn scan(&self) -> StudioResult<(Entries, Vec<String>)> {
        let mut entries = Entries::new();
        let mut incomplete = Vec::new();
        for id in self.ids()? {
            match self.archive(&id).and_then(|a| Self::entry(&a)) {
                Ok(entry) => {
                    entries.insert(id, entry);
                }
                Err(_) => incomplete.push(id),
            }
        }
        Ok((entries, incomplete))
    }
    pub fn refresh(&self, archive: &Archive) -> StudioResult<()> {
        let mut entries = match self.index() {
            Ok(v) => v,
            Err(_) => self.scan()?.0,
        };
        entries.insert(archive.id.clone(), Self::entry(archive)?);
        self.write_index(entries)
    }
    pub fn rebuild(&self) -> StudioResult<Value> {
        let (entries, incomplete) = self.scan()?;
        let count = entries.len();
        self.write_index(entries)?;
        Ok(json!({"projects":count,"incomplete":incomplete,"permissions_changed":false}))
    }
    pub fn list(&self, query: &str, offset: usize, limit: usize) -> StudioResult<Value> {
        if query.len() > 256 || !(1..=100).contains(&limit) {
            return Err(bad_input());
        }
        let (entries, stale, incomplete) = match self.index() {
            Ok(entries) => (entries, false, Vec::new()),
            Err(_) => {
                let (entries, bad) = self.scan()?;
                (entries, true, bad)
            }
        };
        let q = query.trim().to_lowercase();
        let mut matches = Vec::new();
        for (id, e) in entries {
            let name = e.name.to_lowercase();
            let product = e.product.as_deref().unwrap_or("").to_lowercase();
            let score = if q.is_empty() {
                0
            } else if id == q || name == q {
                4
            } else if product == q || id.starts_with(&q) || name.starts_with(&q) {
                3
            } else if name.contains(&q) || product.contains(&q) {
                2
            } else if q
                .split_whitespace()
                .all(|word| name.contains(word) || product.contains(word))
            {
                1
            } else {
                continue;
            };
            matches.push((score, id, e));
        }
        matches.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.2.saved_ms.cmp(&a.2.saved_ms))
                .then_with(|| a.1.cmp(&b.1))
        });
        let total = matches.len();
        let mut projects = Vec::new();
        for (_, id, e) in matches.into_iter().skip(offset).take(limit) {
            let grant = self.archive(&id).and_then(|a| binding(&a));
            let (location, state) = match grant {
                Ok(Some(b)) => (b.location(), b.state()),
                Ok(None) => ("unlinked", "unprotected"),
                Err(_) => ("unavailable", "failed"),
            };
            projects.push(json!({"archive":id,"name":e.name,"product":e.product,"version":e.version,"saved_ms":e.saved_ms,
                "managed":e.managed,"location":location,"last_state":state,"source":"local_archive","use_as":"locator_only"}));
        }
        let next = offset.saturating_add(projects.len());
        Ok(
            json!({"projects":projects,"total":total,"truncated":next<total,"next_offset":(next<total).then_some(next),"needs_rebuild":stale,"incomplete":incomplete}),
        )
    }

    /// 永久清除只触及所选档案。拒绝不认识的文件、链接和确认后出现的任何范围变化。
    pub fn purge(&self, archive: &Archive, confirmation: Option<&str>) -> StudioResult<Value> {
        let access = binding(archive)?;
        for entry in fs::read_dir(&archive.dir)? {
            if !matches!(
                entry?.file_name().to_str(),
                Some("binding.json" | "objects" | "versions")
            ) {
                return Err(invalid());
            }
        }
        let contents = archive.inventory()?;
        let versions = archive.versions()?;
        let bytes: u64 = contents
            .values()
            .try_fold(0u64, |a, n| a.checked_add(*n))
            .ok_or_else(invalid)?;
        let objects = contents
            .keys()
            .filter(|n| n.starts_with("objects/"))
            .count();
        let token = digest(&serde_json::to_vec(&(
            "permanent-v1",
            identity(&archive.dir)?,
            &archive.id,
            &access,
            &contents,
        ))?);
        let Some(confirm) = confirmation else {
            return Ok(
                json!({"archive":archive.id,"versions":versions.len(),"objects":objects,"bytes":bytes,"confirmation":token,
                "impact":"永久清除此项目的全部保护版本、对象和本机关联，保留工作副本与其他项目"}),
            );
        };
        if confirm != token {
            return Err(StudioError::new(
                "CONFIRMATION_REQUIRED",
                "清除范围未确认或已变化",
                "重新预览，单独确认当前档案及全部历史",
            ));
        }
        let mut index = match self.index() {
            Ok(v) => v,
            Err(_) => self.scan()?.0,
        };
        index.remove(&archive.id);
        if let Some(b) = &access {
            self.unlink(&b.identity, &archive.id)?;
        }
        for (name, size) in contents {
            let file = checked_path(&archive.dir, &name)?;
            if fs::symlink_metadata(&file)?.len() != size {
                return Err(invalid());
            }
            fs::remove_file(file)?;
        }
        if access.is_some() {
            fs::remove_file(checked_path(&archive.dir, "binding.json")?)?;
        }
        for name in ["objects", "versions"] {
            fs::remove_dir(checked_path(&archive.dir, name)?)?;
        }
        fs::remove_dir(&archive.dir)?;
        self.write_index(index)?;
        Ok(
            json!({"archive":archive.id,"purged":true,"versions":versions.len(),"objects":objects,"bytes":bytes}),
        )
    }
}
