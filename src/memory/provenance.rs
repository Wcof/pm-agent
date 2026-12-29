//! 个人笔记不混入项目记录集合。采纳时只固化获准的摘录，实时条件单独复核。
use super::*;
use crate::workspace::personal::{self, Binding};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    Fixed,
    Live,
}

#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Adoption {
    pub candidate: String,
    pub expected_digest: String,
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub rationale: String,
    pub captured_at: String,
    pub policy: Policy,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Locator {
    relative: String,
    note: String,
}

pub(super) fn protected(record: &KnowledgeRecord) -> bool {
    record
        .source
        .as_ref()
        .is_some_and(|s| s.kind == SourceKind::PersonalExcerpt || s.locator.starts_with("pm-note:"))
}

fn candidate(binding: &Binding, relative: &str, content: String) -> ContextHit {
    let id = binding.note_id(relative);
    let path = format!("personal:{}", &id[9..]);
    ContextHit {
        id: id.clone(),
        path: path.clone(),
        digest: digest(content.as_bytes()),
        score: 0,
        record: KnowledgeRecord {
            schema_version: 1,
            id,
            title: "个人参考（未采纳）".into(),
            kind: RecordKind::Source,
            status: RecordStatus::Proposed,
            source_refs: vec![],
            relations: vec![],
            rationale: "只供参考，不能直接加入任务或产物".into(),
            revisit_when: None,
            source: Some(SourceMetadata {
                kind: SourceKind::PersonalExcerpt,
                locator: path,
                captured_at: "本次读取".into(),
                published_at: None,
                access_status: AccessStatus::Obtained,
            }),
            body: content,
            domain: None,
            assets: vec![],
            template: None,
            decision_card: None,
        },
    }
}

/// 查询无需项目写锁，失败保留项目结果，不暴露私有文件名或错误路径。
pub(super) fn search(
    root: &Path,
    terms: &BTreeSet<String>,
    max_hits: usize,
) -> (Vec<ContextHit>, Value) {
    let Ok(libraries) = personal::bindings(root) else {
        return (vec![], json!({"state":"unauthorized"}));
    };
    if libraries.is_empty() {
        return (vec![], json!({"state":"unbound"}));
    }
    let mut states = vec![];
    let mut hits = vec![];
    let mut remaining = 20_000;
    let mut bytes = 64 * 1024 * 1024u64;
    let mut total = 0;
    for binding in &libraries {
        if !binding.rights.read || !binding.rights.disclose {
            states.push("unauthorized");
            continue;
        }
        if !binding.current() {
            states.push("unavailable");
            continue;
        }
        let (names, mut partial) = personal::notes(binding, &mut remaining);
        let before = total;
        for name in names {
            if bytes == 0 {
                partial = true;
                break;
            }
            let Ok(content) = binding.read_with_budget(&name, &mut bytes) else {
                partial = true;
                continue;
            };
            let text = format!("{name} {content}").to_lowercase();
            let score = terms.iter().filter(|t| text.contains(t.as_str())).count();
            if score > 0 {
                total += 1;
                let mut item = candidate(binding, &name, content);
                item.score = score;
                hits.push(item);
                hits.sort_by(|a, b| b.score.cmp(&a.score).then(a.id.cmp(&b.id)));
                hits.truncate(max_hits);
            }
        }
        states.push(if partial {
            "partial"
        } else if total > before {
            "matched"
        } else {
            "empty"
        });
    }
    // 目录扫描期间可能刚好换库或撤权。授权代次一旦变化，整批私人结果作废。
    if !personal::bindings(root).is_ok_and(|now| {
        now.iter()
            .map(|b| &b.key)
            .eq(libraries.iter().map(|b| &b.key))
    }) {
        return (
            vec![],
            json!({"state":"unauthorized","recovery":"本机许可已变化，重新查询"}),
        );
    }
    if libraries
        .iter()
        .zip(&states)
        .any(|(b, s)| matches!(*s, "matched" | "empty" | "partial") && !b.current())
    {
        return (
            vec![],
            json!({"state":"unavailable","recovery":"核对目录后重新查询"}),
        );
    }
    let state = if states.contains(&"partial")
        || (states.len() > 1
            && states
                .iter()
                .any(|s| *s == "unavailable" || *s == "unauthorized")
            && !states.iter().all(|s| s == &states[0]))
    {
        "partial"
    } else if total > 0 {
        "matched"
    } else {
        states[0]
    };
    (
        hits,
        json!({"state":state,"total":total,"truncated":total>max_hits || state=="partial","scopes":states,"recovery":"缺失或未授权的范围需在本机核对。个人结果只供参考。"}),
    )
}

fn lookup(root: &Path, id: &str, share: bool) -> StudioResult<(Binding, String, String)> {
    validate_id(id)?;
    let mut remaining = 20_000;
    for binding in personal::bindings(root)? {
        if !binding.rights.read
            || !binding.rights.disclose
            || (share && !binding.rights.share)
            || !binding.current()
        {
            continue;
        }
        let (names, _) = personal::notes(&binding, &mut remaining);
        if let Some(relative) = names.into_iter().find(|name| binding.note_id(name) == id) {
            let body = binding.read_note(&relative)?;
            if !personal::bindings(root)?
                .iter()
                .any(|b| b.key == binding.key)
            {
                return Err(personal::denied());
            }
            return Ok((binding, relative, body));
        }
    }
    Err(personal::denied())
}

pub fn read(root: &Path, id: &str) -> StudioResult<Value> {
    let (binding, relative, body) = lookup(root, id, false)?;
    let mut hit = serde_json::to_value(candidate(&binding, &relative, body))?;
    hit["basis"] = json!({"state":"reference","scope":"personal","adopted":false});
    Ok(hit)
}

fn pointer(note: &str, version: &str) -> String {
    digest(format!("{note}:{version}").as_bytes())
}
fn file_name(token: &str) -> String {
    format!("source-{token}.json")
}

/// 遍历和取材在独占事务之前完成，提交前只复核指定原件。
pub(crate) struct Verified {
    pub record: KnowledgeRecord,
    binding: String,
    relative: String,
    version: String,
    note: String,
}
pub(crate) fn prepare(root: &Path, input: &Adoption) -> StudioResult<Verified> {
    validate_id(&input.id)?;
    if input.id.starts_with("personal-")
        || input.id.starts_with("retro-")
        || input.id.starts_with("source-version-")
        || input.excerpt.trim().is_empty()
        || input.title.trim().is_empty()
        || input.rationale.trim().is_empty()
        || input.captured_at.trim().is_empty()
    {
        return Err(StudioError::new(
            "INVALID_ADOPTION",
            "采纳信息缺失或编号保留",
            "提供独立项目编号、必要摘录、适用范围与时间",
        ));
    }
    let (binding, relative, content) = lookup(root, &input.candidate, true)?;
    let version = digest(content.as_bytes());
    if version != input.expected_digest || !content.contains(&input.excerpt) {
        return Err(drift());
    }
    let token = pointer(&input.candidate, &version);
    let policy = if input.policy == Policy::Live {
        "live"
    } else {
        "fixed"
    };
    let record = KnowledgeRecord {
        schema_version: 1,
        id: input.id.clone(),
        title: input.title.clone(),
        kind: RecordKind::Source,
        status: RecordStatus::Proposed,
        source_refs: vec![],
        relations: vec![],
        rationale: input.rationale.clone(),
        revisit_when: None,
        source: Some(SourceMetadata {
            kind: SourceKind::PersonalExcerpt,
            locator: format!("pm-note:{policy}:{token}:{version}"),
            captured_at: input.captured_at.clone(),
            published_at: None,
            access_status: AccessStatus::Obtained,
        }),
        body: input.excerpt.trim().into(),
        domain: None,
        assets: vec![],
        template: None,
        decision_card: None,
    };
    Ok(Verified {
        record,
        binding: binding.key,
        relative,
        version,
        note: input.candidate.clone(),
    })
}

fn drift() -> StudioError {
    StudioError::new(
        "SOURCE_CHANGED",
        "所选内容与读取版本不一致",
        "重读原件并核对摘录",
    )
}
impl Verified {
    pub(crate) fn changes(&self, ws: &Workspace) -> StudioResult<Vec<FileChange>> {
        if let Some(existing) = records(ws)?.get(&self.record.id) {
            if !protected(&existing.record)
                || existing.record.kind != RecordKind::Source
                || existing.record.status != RecordStatus::Proposed
                || existing.record.decision_card.is_some()
            {
                return Err(StudioError::new(
                    "RECORD_PATH_CONFLICT",
                    &self.record.id,
                    "使用独立的项目来源编号",
                ));
            }
            let previous = existing
                .record
                .source
                .as_ref()
                .ok_or_else(personal::denied)?;
            let mut parts = previous.locator.split(':');
            let (Some("pm-note"), Some(policy), Some(token), Some(version), None) = (
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
            ) else {
                return Err(personal::denied());
            };
            if pointer(&self.note, version) != token
                || self
                    .record
                    .source
                    .as_ref()
                    .is_none_or(|src| src.locator.split(':').nth(1) != Some(policy))
            {
                return Err(StudioError::new(
                    "SOURCE_IDENTITY_CHANGED",
                    &self.record.id,
                    "其他原件或不同复核要求请另存新编号",
                ));
            }
        }
        prepare_records_with_guards(ws, vec![self.record.clone()], false)
    }
    pub(crate) fn confirm(&self, ws: &Workspace) -> StudioResult<std::fs::File> {
        let dir = personal::store(ws.root(), false)?.ok_or_else(personal::denied)?;
        let _lock = personal::local_lock(&dir)?;
        let binding = personal::bindings(ws.root())?
            .into_iter()
            .find(|b| {
                b.key == self.binding
                    && b.rights.share
                    && b.rights.disclose
                    && b.note_id(&self.relative) == self.note
            })
            .ok_or_else(personal::denied)?;
        if digest(binding.read_note(&self.relative)?.as_bytes()) != self.version {
            return Err(drift());
        }
        let token = pointer(&self.note, &self.version);
        personal::save_private(
            &dir,
            &file_name(&token),
            &Locator {
                relative: self.relative.clone(),
                note: self.note.clone(),
            },
        )?;
        Ok(_lock)
    }
}

fn check(root: &Path, token: &str, version: &str) -> StudioResult<&'static str> {
    validate_id(token)?;
    let dir = personal::store(root, false)?.ok_or_else(personal::denied)?;
    let locator =
        personal::read_private::<Locator>(&dir, &file_name(token))?.ok_or_else(personal::denied)?;
    if pointer(&locator.note, version) != token {
        return Err(personal::denied());
    }
    for binding in personal::bindings(root)? {
        if binding.rights.read && binding.note_id(&locator.relative) == locator.note {
            let content = binding.read_note(&locator.relative)?;
            return Ok(if digest(content.as_bytes()) == version {
                "verified"
            } else {
                "changed"
            });
        }
    }
    Err(personal::denied())
}

pub(crate) fn status(
    ws: &Workspace,
    hit: &ContextHit,
    include_fixed: bool,
) -> Option<&'static str> {
    let source = hit.record.source.as_ref()?;
    if !protected(&hit.record) {
        return None;
    }
    let mut parts = source.locator.split(':');
    let (Some("pm-note"), Some(policy), Some(token), Some(version), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return Some("pending");
    };
    if policy == "fixed" && !include_fixed {
        return None;
    }
    if !matches!(policy, "live" | "fixed") {
        return Some("pending");
    }
    Some(check(ws.root(), token, version).unwrap_or("pending"))
}

pub(crate) fn issues<'a>(
    ws: &Workspace,
    records: &BTreeMap<String, ContextHit>,
    ids: impl Iterator<Item = &'a String>,
) -> BTreeMap<String, &'static str> {
    ids.filter_map(|id| {
        let state = if id.starts_with("personal-") {
            "legacy_unverified"
        } else {
            status(ws, records.get(id)?, false)?
        };
        (state != "verified").then(|| (id.clone(), state))
    })
    .collect()
}

pub(crate) fn ensure(
    ws: &Workspace,
    records: &BTreeMap<String, ContextHit>,
    inputs: &BTreeMap<String, String>,
) -> StudioResult<()> {
    let gaps = issues(ws, records, inputs.keys());
    if gaps.is_empty() {
        Ok(())
    } else {
        Err(StudioError::new(
            "SOURCE_RECHECK_REQUIRED",
            json!(gaps).to_string(),
            "重新核实相关原件与版本，其他分支可继续",
        ))
    }
}
