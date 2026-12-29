//! 编译时打包的按需方法目录，与宿主报告的实际工具能力匹配。

use crate::contracts::{FileChange, StudioError, StudioResult, digest};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, OnceLock},
};

#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MethodDescriptor {
    pub id: String,
    pub version: String,
    pub module: String,
    pub description: String,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub capabilities: Vec<String>,
    pub source: String,
    pub body: String,
    pub references: Vec<MethodReference>,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MethodReference {
    pub id: String,
    pub description: String,
    pub content: String,
}

/// 12 个核心交付方法：检索同分或近分时优先排序，不删除任何已有方法。
pub const CORE_METHOD_IDS: [&str; 12] = [
    "prototype-plan",
    "spec-plan",
    "engineering-spec",
    "review-spec",
    "stories",
    "process-flow",
    "state-model",
    "information-architecture",
    "task-orchestration",
    "workspace-setup",
    "implementation-alignment",
    "delivery-risk-review",
];

pub fn method_tier(id: &str) -> &'static str {
    if CORE_METHOD_IDS.contains(&id) {
        "core"
    } else {
        "extended"
    }
}

// 仅缓存编译时打包的不可变方法，用户项目和检索内容不进进程缓存。
fn bundled() -> StudioResult<&'static [MethodDescriptor]> {
    static METHODS: LazyLock<StudioResult<Vec<MethodDescriptor>>> = LazyLock::new(|| {
        Ok(serde_json::from_str(include_str!(concat!(
            env!("OUT_DIR"),
            "/method-catalog.json"
        )))?)
    });
    METHODS.as_deref().map_err(Clone::clone)
}

/// 对外仍返回独立副本，检索和按需读取直接借用目录。
pub fn catalog() -> StudioResult<Vec<MethodDescriptor>> {
    Ok(bundled()?.to_vec())
}

// 保留完整的英文词、业务缩写和方法 ID。中文连续取 2 至 4 字，既匹配简称也保留短语。
fn terms(text: &str, mut emit: impl FnMut(&str)) {
    // A/B 这样的组合有业务含义，单独的 A 或 B 不作为搜索词。
    for token in text.split(|c: char| !c.is_ascii_alphabetic() && c != '/') {
        if matches!(token.as_bytes(), [b'a'..=b'z', b'/', b'a'..=b'z']) {
            emit(token);
        }
    }
    for word in text.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_')) {
        if word.len() >= 2 && word.bytes().any(|c| c.is_ascii_alphabetic()) {
            emit(word);
        }
    }
    for run in text.split(|c: char| c.is_ascii() || !c.is_alphanumeric()) {
        for (start, _) in run.char_indices() {
            for (end, ch) in run[start..].char_indices().skip(1).take(3) {
                emit(&run[start..start + end + ch.len_utf8()]);
            }
        }
    }
}

type Postings = HashMap<String, Vec<(usize, usize)>>;
const TITLE_WEIGHT: usize = 10;

fn index(methods: &[MethodDescriptor]) -> Postings {
    let mut postings = Postings::new();
    for (i, method) in methods.iter().enumerate() {
        // 只读来源说明中的业务词，历史调度和参考正文不参与打分。
        let vocabulary = method
            .references
            .iter()
            .find(|r| r.id == "v1-source.md")
            .and_then(|r| {
                r.content
                    .lines()
                    .find_map(|line| line.strip_prefix("description: "))
            })
            .and_then(|line| line.split_once("mentions "))
            .map_or("", |(_, words)| words)
            .to_lowercase();
        let description = format!(
            "{} {} {}",
            method.description,
            method.inputs.join(" "),
            method.outputs.join(" ")
        )
        .to_lowercase();
        let mut weights = HashMap::new();
        let mut add = |term: &str, weight: usize| {
            let entry = weights.entry(term.to_owned()).or_insert(0);
            *entry = weight.max(*entry);
        };
        add(&method.id, 2);
        terms(&description, |term| add(term, 2));
        if let Some((title, _)) = description.split_once('。') {
            terms(title, |term| add(term, TITLE_WEIGHT));
        }
        for phrase in vocabulary.split('、') {
            let phrase = phrase.trim().trim_end_matches('.');
            terms(phrase, |term| {
                let weight = match term {
                    // 历史上下文格式名属于公共输入，不能盖过实际业务目标。
                    "pmcontext" => 1,
                    _ if term != phrase => 3,
                    // 完整缩写优先于复合名称中的单词，如 PRD 和 AI PRD。
                    _ if term.is_ascii() => 12,
                    _ => 7,
                };
                add(term, weight);
            });
        }
        for (term, weight) in weights {
            let specificity = if term.is_ascii() {
                2
            } else {
                term.chars().count() - 1
            };
            postings
                .entry(term)
                .or_default()
                .push((i, weight * specificity));
        }
    }
    // 按覆盖方法的数量降权。只依赖目录，重复输入或多次提及同一概念不会刷高得分。
    for entries in postings.values_mut() {
        let rarity = 1 + (methods.len() / entries.len()).ilog2() as usize;
        for (_, weight) in entries {
            *weight *= rarity;
        }
    }
    postings
}

/// 查询目标与输入，返回摘要而不注入全部方法正文。
pub fn search(query: &str, limit: usize) -> StudioResult<serde_json::Value> {
    search_with_steps(query, limit, false)
}

// 仅在句首明确指出已有材料时分开计分。保留背景命中，后半句缺少
// 业务对象时仍能借助原材料选法。点名方法的优先级由完整查询决定。
fn request_parts(query: &str) -> (&str, &str) {
    let query = query.trim();
    if let Some((source, request)) = query.split_once(['，', ',', '。', '；', ';', '\n'])
        && !request.trim().is_empty()
        && ["根据", "基于", "参考", "按照", "已有", "已经有", "手上有"]
            .iter()
            .any(|prefix| source.starts_with(prefix))
    {
        return (request, source);
    }
    (query, "")
}

pub(crate) fn search_with_steps(
    query: &str,
    limit: usize,
    include_steps: bool,
) -> StudioResult<serde_json::Value> {
    if query.trim().is_empty() || !(1..=52).contains(&limit) {
        return Err(StudioError::new(
            "INVALID_INPUT",
            "方法查询或数量无效",
            "提供任务目的和 1 至 52 条限制",
        ));
    }
    let methods = bundled()?;
    static INDEX: OnceLock<Postings> = OnceLock::new();
    let index = INDEX.get_or_init(|| index(methods));
    let query = query.to_lowercase();
    let mut scores = vec![0; methods.len()];
    let mut matched = HashSet::new();
    let (request, source) = request_parts(&query);
    // 先算目标，重复出现在材料里的同一个词只计一次。材料中的产出名
    // 不享受标题级加权，避免背景中的长标题压过实际要做的短任务。
    for (text, divisor) in [(request, 1), (source, TITLE_WEIGHT)] {
        terms(text, |term| {
            if let Some((key, entries)) = index.get_key_value(term)
                && matched.insert(key.as_str())
            {
                for &(i, weight) in entries {
                    scores[i] += weight.div_ceil(divisor);
                }
            }
        });
    }
    // 显式点名始终排在自然语言候选前，保留核心层级和 ID 的稳定同分顺序。
    let bonus = 1 + scores.iter().max().copied().unwrap_or_default();
    let mut matches = methods
        .iter()
        .zip(scores)
        .filter_map(|(method, score)| {
            let named = matched.contains(method.id.as_str())
                || method
                    .inputs
                    .iter()
                    .any(|id| id.starts_with("pm-") && matched.contains(id.as_str()));
            let score = score + usize::from(named) * bonus;
            (score > 0).then_some((score, method))
        })
        .collect::<Vec<_>>();
    matches.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| {
                let left_core = CORE_METHOD_IDS.contains(&left.1.id.as_str());
                let right_core = CORE_METHOD_IDS.contains(&right.1.id.as_str());
                right_core.cmp(&left_core)
            })
            .then_with(|| left.1.id.cmp(&right.1.id))
    });
    let total = matches.len();
    matches.truncate(limit);
    let mut results = Vec::with_capacity(matches.len());
    for (score, method) in matches {
        let mut summary = serde_json::json!({
            "id":method.id,"version":method.version,"module":method.module,
            "tier":method_tier(&method.id),"description":method.description,
            "inputs":method.inputs,"outputs":method.outputs,"capabilities":method.capabilities,"score":score
        });
        if include_steps && results.is_empty() {
            summary["steps"] = read_sliced(
                &method.id,
                Some(&method.version),
                None,
                Some("section"),
                Some("业务步骤"),
                None,
                Some(2400),
            )?;
        }
        results.push(summary);
    }
    Ok(serde_json::json!({"methods":results,"total":total}))
}

/// 读取确切版本，返回完整方法与摘要以便任务复现。
pub fn read(
    id: &str,
    version: Option<&str>,
    reference: Option<&str>,
) -> StudioResult<serde_json::Value> {
    let method = bundled()?
        .iter()
        .find(|method| method.id == id)
        .ok_or_else(|| {
            StudioError::new("METHOD_NOT_FOUND", id, "使用 method_search 查询可用方法")
        })?;
    if version.is_some_and(|version| version != method.version) {
        return Err(StudioError::new(
            "METHOD_VERSION_UNAVAILABLE",
            id,
            "使用当前目录版本或安装所需发布版本",
        ));
    }
    if let Some(reference) = reference {
        let item = method
            .references
            .iter()
            .find(|item| item.id == reference)
            .ok_or_else(|| {
                StudioError::new("REFERENCE_NOT_FOUND", reference, "先读取方法的参考目录")
            })?;
        return Ok(
            serde_json::json!({"method_id":method.id,"version":method.version,"reference":item.id,"description":item.description,"content":item.content,"digest":digest(item.content.as_bytes())}),
        );
    }
    let mut value = serde_json::to_value(method)?;
    value["references"] = serde_json::json!(method.references.iter().map(|item|serde_json::json!({"id":item.id,"description":item.description,"digest":digest(item.content.as_bytes())})).collect::<Vec<_>>());
    Ok(serde_json::json!({"digest":digest(method.body.as_bytes()),"method":value}))
}

#[derive(Debug, Clone)]
struct OutlineEntry {
    level: usize,
    title: String,
    line_start: usize,
    line_end: usize,
    char_count: usize,
}

fn markdown_outline(text: &str) -> Vec<OutlineEntry> {
    let lines = text.split('\n').collect::<Vec<_>>();
    let mut headings = Vec::<(usize, String, usize)>::new();
    let mut fenced = false;
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if !(1..=6).contains(&hashes)
            || !trimmed
                .as_bytes()
                .get(hashes)
                .is_some_and(u8::is_ascii_whitespace)
        {
            continue;
        }
        let title = trimmed[hashes..].trim().trim_end_matches('#').trim();
        if !title.is_empty() {
            headings.push((hashes, title.to_owned(), index));
        }
    }
    let mut entries = Vec::new();
    for (position, (level, title, index)) in headings.iter().enumerate() {
        let end = headings
            .iter()
            .skip(position + 1)
            .find(|(next, _, _)| *next <= *level)
            .map(|(_, _, next_index)| *next_index)
            .unwrap_or(lines.len());
        let content = lines[*index..end].join("\n");
        entries.push(OutlineEntry {
            level: *level,
            title: title.clone(),
            line_start: index + 1,
            line_end: end,
            char_count: content.chars().count(),
        });
    }
    entries
}

fn compact_outline(entries: &[OutlineEntry]) -> (Vec<serde_json::Value>, bool) {
    let all = entries
        .iter()
        .map(|entry| {
            serde_json::json!([
                entry.level,
                entry.title,
                entry.line_start,
                entry.line_end,
                entry.char_count
            ])
        })
        .collect::<Vec<_>>();
    if serde_json::to_vec(&all).map_or(usize::MAX, |bytes| bytes.len()) <= 1_050 {
        return (all, false);
    }
    let primary = entries
        .iter()
        .filter(|entry| entry.level <= 2)
        .map(|entry| {
            serde_json::json!([
                entry.level,
                entry.title,
                entry.line_start,
                entry.line_end,
                entry.char_count
            ])
        })
        .collect::<Vec<_>>();
    (primary, true)
}

fn take_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn select_outline_section(
    entries: &[OutlineEntry],
    text: &str,
    heading: Option<&str>,
    line_range: Option<&[u64]>,
) -> StudioResult<(usize, usize, Option<String>)> {
    if let Some(heading) = heading.map(str::trim).filter(|value| !value.is_empty()) {
        let needle = heading.to_lowercase();
        let mut best = None;
        for entry in entries {
            let title = entry.title.to_lowercase();
            let score = if title == needle {
                1000
            } else if title.starts_with(&needle) || needle.starts_with(&title) {
                800
            } else if title.contains(&needle) || needle.contains(&title) {
                600
            } else {
                0
            };
            if score > 0
                && best
                    .as_ref()
                    .is_none_or(|(score_now, _)| score > *score_now)
            {
                best = Some((score, entry));
            }
        }
        let Some((_, entry)) = best else {
            return Err(StudioError::new(
                "HEADING_NOT_FOUND",
                heading,
                "先调用 method_read(mode:\"outline\") 查看可选的 level/title/line_start",
            ));
        };
        return Ok((entry.line_start, entry.line_end, Some(entry.title.clone())));
    }
    if let Some(range) = line_range {
        if range.len() != 2 || range[0] == 0 || range[1] < range[0] {
            return Err(StudioError::new(
                "INVALID_INPUT",
                "line_range 需要 [start, end] 两个 1-based 行号",
                "传入合法区间，例如 [98, 178]",
            ));
        }
        let total_lines = text.split('\n').count();
        if range[1] as usize > total_lines {
            return Err(StudioError::new(
                "INVALID_INPUT",
                format!("line_range 超出总行数 {total_lines}"),
                "先调用 method_read(mode:\"outline\") 查看 line_start/line_end",
            ));
        }
        return Ok((range[0] as usize, range[1] as usize, None));
    }
    Err(StudioError::new(
        "INVALID_INPUT",
        "mode=section 需要 heading 或 line_range",
        "先调用 method_read(mode:\"outline\") 查看标题，再传入 heading 或 line_range",
    ))
}

fn sliced_content_response(
    metadata: serde_json::Value,
    content: &str,
    mode: &str,
    heading: Option<&str>,
    line_range: Option<&[u64]>,
    max_chars: Option<usize>,
) -> StudioResult<serde_json::Value> {
    let entries = markdown_outline(content);
    let total_chars = content.chars().count();
    let mut response = metadata;
    response["mode"] = serde_json::json!(mode);
    response["total_chars"] = serde_json::json!(total_chars);
    match mode {
        "outline" => {
            let (outline, truncated) = compact_outline(&entries);
            if let Some(object) = response.as_object_mut() {
                object.remove("description");
            }
            response["outline_columns"] =
                serde_json::json!(["level", "title", "line_start", "line_end", "char_count"]);
            response["outline"] = serde_json::json!(outline);
            response["outline_total"] = serde_json::json!(entries.len());
            response["outline_truncated"] = serde_json::json!(truncated);
            Ok(response)
        }
        "section" => {
            let (start, end, matched_heading) =
                select_outline_section(&entries, content, heading, line_range)?;
            let lines = content.split('\n').collect::<Vec<_>>();
            let section_text = lines[start - 1..end].join("\n");
            let section_chars = section_text.chars().count();
            let limit = max_chars.unwrap_or(section_chars);
            if limit == 0 {
                return Err(StudioError::new(
                    "INVALID_INPUT",
                    "max_chars 必须大于 0",
                    "传入 1 以上的字符上限",
                ));
            }
            response["heading"] = serde_json::json!(matched_heading);
            response["line_start"] = serde_json::json!(start);
            response["line_end"] = serde_json::json!(end);
            response["char_count"] = serde_json::json!(section_chars);
            response["content"] = serde_json::json!(take_chars(&section_text, limit));
            response["truncated"] = serde_json::json!(section_chars > limit);
            Ok(response)
        }
        "full" => {
            let explicit = max_chars;
            if explicit == Some(0) {
                return Err(StudioError::new(
                    "INVALID_INPUT",
                    "max_chars 必须大于 0",
                    "传入 1 以上的字符上限",
                ));
            }
            let default_limit = if total_chars > 16_000 {
                12_000
            } else {
                total_chars
            };
            let limit = explicit.unwrap_or(default_limit);
            let truncated = total_chars > limit;
            response["content"] = serde_json::json!(take_chars(content, limit));
            response["truncated"] = serde_json::json!(truncated);
            if truncated {
                let (outline, outline_truncated) = compact_outline(&entries);
                response["outline_columns"] =
                    serde_json::json!(["level", "title", "line_start", "line_end", "char_count"]);
                response["outline"] = serde_json::json!(outline);
                response["outline_total"] = serde_json::json!(entries.len());
                response["outline_truncated"] = serde_json::json!(outline_truncated);
                response["hint"] = serde_json::json!(
                    "先看 outline 的 level/title/line_start/line_end，再调 method_read(mode:\"section\", heading 或 line_range) 按需取节；确需全文可显式传大 max_chars。"
                );
            }
            Ok(response)
        }
        other => Err(StudioError::new(
            "INVALID_INPUT",
            format!("未知 method_read mode：{other}"),
            "mode 使用 full、outline 或 section",
        )),
    }
}

/// method_read 的切片入口；默认 full 超过 16,000 字符时安全截断至 12,000 字符。
/// 无论是否截断，digest 始终基于完整原始正文计算，bundled 校验不破。
pub fn read_sliced(
    id: &str,
    version: Option<&str>,
    reference: Option<&str>,
    mode: Option<&str>,
    heading: Option<&str>,
    line_range: Option<&[u64]>,
    max_chars: Option<usize>,
) -> StudioResult<serde_json::Value> {
    let mode_name = mode.unwrap_or("full");
    if !matches!(mode_name, "full" | "outline" | "section") {
        return Err(StudioError::new(
            "INVALID_INPUT",
            format!("未知 method_read mode：{mode_name}"),
            "mode 使用 full、outline 或 section",
        ));
    }
    let method = bundled()?
        .iter()
        .find(|method| method.id == id)
        .ok_or_else(|| {
            StudioError::new("METHOD_NOT_FOUND", id, "使用 method_search 查询可用方法")
        })?;
    if version.is_some_and(|version| version != method.version) {
        return Err(StudioError::new(
            "METHOD_VERSION_UNAVAILABLE",
            id,
            "使用当前目录版本或安装所需发布版本",
        ));
    }
    if let Some(reference) = reference {
        let item = method
            .references
            .iter()
            .find(|item| item.id == reference)
            .ok_or_else(|| {
                StudioError::new("REFERENCE_NOT_FOUND", reference, "先读取方法的参考目录")
            })?;
        if mode_name == "full" && max_chars.is_none() && item.content.chars().count() <= 16_000 {
            return Ok(serde_json::json!({
                "method_id": method.id,
                "version": method.version,
                "reference": item.id,
                "description": item.description,
                "content": item.content,
                "digest": digest(item.content.as_bytes()),
            }));
        }
        let metadata = serde_json::json!({
            "method_id": method.id,
            "version": method.version,
            "reference": item.id,
            "description": item.description,
            "digest": digest(item.content.as_bytes()),
        });
        return sliced_content_response(
            metadata,
            &item.content,
            mode_name,
            heading,
            line_range,
            max_chars,
        );
    }
    if mode_name == "full" && max_chars.is_none() && method.body.chars().count() <= 16_000 {
        return read(id, version, None);
    }
    let metadata = serde_json::json!({
        "method_id": method.id,
        "version": method.version,
        "digest": digest(method.body.as_bytes()),
        "description": method.description,
    });
    sliced_content_response(
        metadata,
        &method.body,
        mode_name,
        heading,
        line_range,
        max_chars,
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostCapability {
    pub category: String,
    pub tool_name: String,
    pub available: bool,
    pub limitations: Vec<String>,
}

/// 宿主核验候选后提交具体接入方案，核心仅验证和展示方案。
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetupPlan {
    pub category: String,
    pub package: String,
    pub version: String,
    pub official_source: String,
    pub checked_at: String,
    pub source_evidence: String,
    pub working_directory: String,
    pub install: SetupCommand,
    pub configuration_changes: Vec<FileChange>,
    pub verify: SetupCommand,
    pub expected_result: String,
    pub permissions: Vec<String>,
    pub authorization_basis: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetupCommand {
    pub program: String,
    pub args: Vec<String>,
}

/// 可用性来自宿主快照，安装方案须由宿主按实际权限执行并重新验证。
pub fn match_tools(
    needs: Vec<String>,
    available: Vec<HostCapability>,
    setup_plans: Vec<SetupPlan>,
) -> StudioResult<serde_json::Value> {
    if needs.is_empty() || needs.len() > 32 || available.len() > 200 || setup_plans.len() > 32 {
        return Err(StudioError::new(
            "INVALID_CAPABILITY",
            "能力数量无效",
            "使用 1 至 32 项需求及最多 200 项工具",
        ));
    }
    let mut categories = std::collections::BTreeSet::new();
    for plan in &setup_plans {
        if !needs.contains(&plan.category)
            || !categories.insert(&plan.category)
            || [
                &plan.package,
                &plan.version,
                &plan.checked_at,
                &plan.source_evidence,
                &plan.expected_result,
                &plan.authorization_basis,
                &plan.install.program,
                &plan.verify.program,
            ]
            .iter()
            .any(|value| value.trim().is_empty())
            || !plan.official_source.starts_with("https://")
            || plan.official_source.len() <= 8
            || plan.permissions.is_empty()
        {
            return Err(StudioError::new(
                "INVALID_SETUP_PLAN",
                &plan.category,
                "提供唯一能力、固定版本、官方来源核验、权限依据及实际安装验证命令",
            ));
        }
        for path in std::iter::once(&plan.working_directory)
            .chain(plan.configuration_changes.iter().map(|change| &change.path))
        {
            if path.is_empty()
                || std::path::Path::new(path)
                    .components()
                    .any(|part| !matches!(part, std::path::Component::Normal(_)))
            {
                return Err(StudioError::new(
                    "PATH_REJECTED",
                    path,
                    "安装目录和配置使用项目内相对路径",
                ));
            }
        }
    }
    if needs.iter().any(|need| need.trim().is_empty())
        || available
            .iter()
            .any(|item| item.category.trim().is_empty() || item.tool_name.trim().is_empty())
    {
        return Err(StudioError::new(
            "INVALID_CAPABILITY",
            "能力或工具名称为空",
            "提供实际类别及工具名称",
        ));
    }
    let matches = needs
        .into_iter()
        .map(|need| {
            let tools = available
                .iter()
                .filter(|item| item.category == need && item.available)
                .collect::<Vec<_>>();
            let plan = setup_plans.iter().find(|plan| plan.category == need);
            let status = if !tools.is_empty() {
                "available"
            } else if plan.is_some() {
                "planned"
            } else {
                "discovery_required"
            };
            serde_json::json!({"category":need,"status":status,"tools":tools,"setup_plan":plan})
        })
        .collect::<Vec<_>>();
    Ok(
        serde_json::json!({"capabilities":matches,"execution":"宿主核对实际权限后执行具体计划，验证成功后重新提交能力快照。来源核验内容由宿主提供，核心只检查结构。"}),
    )
}
