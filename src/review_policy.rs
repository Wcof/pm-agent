//! 整改 R4：按风险决定评审 B（新产品 / 重大需求 / 跨模块变更才需要独立评审）。
//!
//! 该结论从任务契约与变更影响可复算：快捷路径与正式任务共用同一判定；不能靠把
//! 业务变化写成"文案优化"跳过。判断是程序能核的那部分，语义影响仍由作者与评审者负责。

use crate::workflow::{ChangeTier, Task};
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct ReviewPolicy {
    pub required: bool,
    pub reasons: Vec<String>,
    pub signals: Vec<String>,
}

impl ReviewPolicy {
    pub(crate) fn status(&self, ws: &Workspace, task: &Task) -> StudioResult<Value> {
        let mut result = self.to_value();
        if self.required {
            let run = crate::workflow_autopilot::run_id_of(task);
            let file = crate::doc::run_report::run_report_path(ws, run);
            let report = if ws.exists(&file)? {
                ws.read(&file)?
            } else {
                String::new()
            };
            result["state"] = json!(match crate::workflow_review::gate(ws, task, &report) {
                Ok(()) => "verified",
                Err(e) if e.code == "AUTOPILOT_REVIEW_MISSING" => return Ok(result),
                Err(e) if e.message.contains("业务版本已变化") => "stale",
                Err(e)
                    if matches!(
                        e.code.as_str(),
                        "AUTOPILOT_REVIEW_ESCALATED" | "AUTOPILOT_REVIEW_ROUND_LIMIT"
                    ) =>
                    "escalated",
                Err(_) => "failed",
            });
        }
        Ok(result)
    }
    pub fn to_value(&self) -> Value {
        json!({
            "required": self.required,
            "reasons": self.reasons,
            "signals": self.signals,
            "state": if self.reasons.iter().any(|r|r.contains("待核实")) {"unknown"} else if self.required {"pending_review"} else {"exempt"},
            "exempt_reason": if self.required { None } else { self.reasons.first().map(String::as_str) },
        })
    }
}

/// 契约文本里出现这些业务对象/规则词时，即使被标成普通局部修改也按应审处理。
const SUBSTANTIVE_TERMS: &[&str] = &[
    "新建",
    "新产品",
    "跨模块",
    "扣款",
    "余额",
    "到账",
    "角色",
    "返还",
    "撤单",
    "金额",
    "价格",
    "退款",
    "退货",
    "期限",
    "天数",
    "权限",
    "授权",
    "审批",
    "积分",
    "库存",
    "支付",
    "费率",
    "规则",
    "状态流转",
    "承诺",
    "合同",
    "禁止",
    "允许",
    "不可",
    "可以",
    "必须",
    "仅限",
    "无权",
    "启用",
    "停用",
    "禁用",
    "受理",
    "拒绝",
    "不能",
    "不得",
    "无需",
    "免除",
];

fn signal_terms(text: &str) -> Vec<String> {
    SUBSTANTIVE_TERMS
        .iter()
        .filter(|term| text.contains(**term))
        .map(|term| (*term).to_owned())
        .collect()
}

pub fn assess_text(tier: ChangeTier, text: &str) -> ReviewPolicy {
    let mut signals = signal_terms(text);
    if text.chars().any(|c| c.is_ascii_digit())
        && ["天", "元", "折", "%", "小时", "次", "¥"]
            .iter()
            .any(|u| text.contains(u))
    {
        signals.push("业务数值".into());
    }
    let (mut required, mut reasons) = match tier {
        ChangeTier::FullDelivery => (true, vec!["full_delivery：新产品或重大需求".to_string()]),
        ChangeTier::ScopedChange => (true, vec!["scoped_change：跨模块或关联变更".to_string()]),
        ChangeTier::UiLocal => (false, Vec::new()),
    };
    let visual = [
        "配色",
        "主色",
        "背景色",
        "颜色",
        "错别字",
        "错字",
        "标点",
        "字号",
        "字色",
        "间距",
    ]
    .iter()
    .any(|x| text.contains(x));
    if visual && signals.is_empty() && tier != ChangeTier::FullDelivery {
        required = false;
        reasons.clear();
    }
    if !visual && !required && signals.is_empty() {
        required = true;
        reasons.push("局部边界不明，待核实".into());
    }
    if !required && !signals.is_empty() {
        required = true;
        reasons.push(format!(
            "局部标记命中业务规则变化信号：{}",
            signals.join("、")
        ));
    }
    if !required {
        reasons.push("普通局部修改：未命中新产品、重大需求或跨模块变更".into());
    }
    ReviewPolicy {
        required,
        reasons,
        signals,
    }
}

/// 无任务的文档查询仅解释当前章节最近一次受控改动，不推导整轮完成。
pub(crate) fn document_diff(ws: &Workspace, path: &str, anchor: &str) -> ReviewPolicy {
    let unknown = || assess_text(ChangeTier::UiLocal, "");
    let Some(history) = ws
        .read(&crate::doc::history_path(path))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
    else {
        return unknown();
    };
    let Some(edit) = history["entries"].as_array().and_then(|v| v.last()) else {
        return unknown();
    };
    let (Some(old), Some(new)) = (edit["before"].as_str(), edit["after"].as_str()) else {
        return unknown();
    };
    if edit["undone"] != false
        || edit["anchors"] != json!([anchor])
        || ws.read(path).as_deref().ok() != Some(new)
        || edit["after_digest"] != digest(new.as_bytes())
        || edit["before_digest"] != digest(old.as_bytes())
    {
        return unknown();
    }
    let (a, b) = (facts(old), facts(new));
    if ["numbers", "rules", "markup"]
        .iter()
        .any(|k| a[*k] != b[*k])
    {
        return assess_text(ChangeTier::ScopedChange, "文档数值或规则变化");
    }
    let mut diff = old.chars().zip(new.chars()).filter(|(l, r)| l != r);
    if old.chars().count() == new.chars().count()
        && diff.next().is_some_and(|(l, r)| {
            [l, r].iter().all(|c| {
                c.is_alphabetic()
                    && !"不无是否免非可须能禁准退增减高低前后内外开关一二三四五六七八九十百千万零两"
                        .contains(*c)
            })
        })
        && diff.next().is_none()
    {
        return assess_text(
            ChangeTier::UiLocal,
            edit["summary"].as_str().unwrap_or_default(),
        );
    }
    unknown()
}

pub fn assess(task: &Task) -> ReviewPolicy {
    let text = format!(
        "{} {} {}",
        task.contract.goal,
        task.contract.acceptance.join(" "),
        task.contract.context_refs.join(" ")
    );
    assess_text(task.contract.change_tier, &text)
}

use crate::{
    contracts::{StudioResult, digest},
    workspace::Workspace,
};
use std::collections::BTreeMap;

// 只移除可由实际 HTML 属性逐项印证的纯色声明。脚本、文案和业务数值逐字保留。
fn without_paint(text: &str) -> String {
    if !text.contains(" style=") || !text.contains('#') {
        return text.to_owned();
    }
    let color = |style: &str| {
        let Some((key, value)) = style.trim_end_matches(';').split_once(':') else {
            return false;
        };
        matches!(key, "color" | "background-color" | "border-color")
            && value.trim().strip_prefix('#').is_some_and(|hex| {
                matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|c| c.is_ascii_hexdigit())
            })
    };
    let doc = scraper::Html::parse_document(text);
    let mut expected = BTreeMap::new();
    for el in doc.select(&scraper::Selector::parse("[style]").expect("static selector")) {
        if let Some(style) = el.attr("style").filter(|s| color(s)) {
            *expected.entry(style).or_insert(0usize) += 1;
        }
    }
    if expected.is_empty() {
        return text.to_owned();
    }
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((prefix, tail)) = rest.split_once(" style=") {
        result.push_str(prefix);
        if let Some(quote @ ('\'' | '"')) = tail.chars().next()
            && let Some((style, end)) = tail[1..].split_once(quote)
            && let Some(count) = expected.get_mut(style)
        {
            if *count == 0 {
                return text.to_owned();
            }
            *count -= 1;
            rest = end;
        } else {
            result.push_str(" style=");
            rest = tail;
        }
    }
    if expected.values().any(|n| *n > 0) {
        return text.to_owned();
    }
    result.push_str(rest);
    result
}

/// 无任务时只能核实同一已登记文件的这一处差异，不能从最后一次操作推断整轮风险。
pub(crate) fn page_diff(
    ws: &Workspace,
    path: &str,
    manifests: &[(String, Value)],
) -> Option<ReviewPolicy> {
    let (dir, file) = path.rsplit_once('/')?;
    let history_path = format!(
        ".pm-studio/canvas/{}/workspace.json",
        &digest(dir.as_bytes())[..20]
    );
    let state: Value = serde_json::from_str(&ws.read(&history_path).ok()?).ok()?;
    let edit = state["history"].as_array()?.last()?;
    let (before, after) = (edit["before"].as_str()?, edit["after"].as_str()?);
    if edit["file"] != file
        || edit["undone"] != false
        || before == after
        || ws.read(path).ok()? != after
    {
        return None;
    }
    let mut bound = false;
    let original = digest(before.as_bytes());
    for (_, manifest) in manifests {
        let Some(files) = manifest["file_digests"]
            .as_object()
            .filter(|m| m.contains_key(path))
        else {
            continue;
        };
        if files[path] != original
            || files.iter().any(|(other, sha)| {
                other != path && !ws.read_bytes(other).is_ok_and(|b| digest(&b) == *sha)
            })
        {
            return None;
        }
        bound = true;
    }
    if !bound {
        return None;
    }
    Some(if without_paint(before) == without_paint(after) {
        assess_text(ChangeTier::UiLocal, "单页配色")
    } else {
        assess_text(ChangeTier::ScopedChange, "页面原稿变化")
    })
}

// 独立样式表只忽略明确颜色属性中的十六进制值，保留选择器、内容和 URL。
fn css_facts(text: &str) -> Value {
    let mut normalized = String::new();
    let mut tail = text;
    while let Some((before, after)) = tail.split_once('#') {
        normalized.push_str(before);
        normalized.push('#');
        let n = after.bytes().take_while(u8::is_ascii_hexdigit).count();
        let property = before.rsplit(['{', ';']).next().unwrap_or_default().trim();
        tail = if matches!(property, "color:" | "background-color:" | "border-color:")
            && matches!(n, 3 | 4 | 6 | 8)
            && after[n..].trim_start().starts_with([';', '}'])
        {
            &after[n..]
        } else {
            after
        };
    }
    normalized.push_str(tail);
    facts(&normalized)
}

fn facts(normalized: &str) -> Value {
    let numbers = normalized
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    let keywords = SUBSTANTIVE_TERMS
        .iter()
        .map(|w| normalized.matches(w).count())
        .collect::<Vec<_>>();
    // A spelling edit may change prose, never a handler, tag or inline script.
    let markup = normalized
        .split('<')
        .skip(1)
        .map(|part| {
            if part
                .get(..6)
                .is_some_and(|head| head.eq_ignore_ascii_case("script"))
            {
                part
            } else {
                part.split('>').next().unwrap_or_default()
            }
        })
        .collect::<Vec<_>>();
    json!({"body":digest(normalized.as_bytes()), "numbers":digest(numbers.as_bytes()),"rules":keywords,
        "markup":digest(markup.join("<").as_bytes())})
}

pub(crate) fn baseline(ws: &Workspace) -> StudioResult<BTreeMap<String, Value>> {
    let mut snapshot = BTreeMap::new();
    for path in ws.files(&ws.data_path("artifacts"))? {
        if [".evidence", "reviews", "deliveries"]
            .iter()
            .any(|dir| path.starts_with(&ws.data_path(&format!("artifacts/{dir}/"))))
        {
            continue;
        }
        if [".html", ".md", ".js", ".mjs", ".css", ".rules.json"]
            .iter()
            .any(|end| path.ends_with(end))
        {
            let text = ws.read(&path)?;
            let value = if path.ends_with(".html") {
                facts(&without_paint(&text))
            } else if path.ends_with(".css") {
                css_facts(&text)
            } else {
                facts(&text)
            };
            snapshot.insert(path, value);
        }
    }
    Ok(snapshot)
}

impl ReviewPolicy {
    fn require(&mut self, reason: String) {
        if !self.required {
            self.reasons.clear();
        }
        self.required = true;
        if !self.reasons.contains(&reason) {
            self.reasons.push(reason);
        }
    }
}

fn modifying(intent: &str) -> bool {
    [
        "新建",
        "新产品",
        "从零",
        "跨模块",
        "调整金额",
        "增减",
        "修改",
        "改为",
        "变更",
        "新增",
        "取消",
        "删除",
        "返还",
        "退还",
        "撤单",
        "授权",
        "权限",
        "审批",
        "扣款",
        "重大",
        "上线",
    ]
    .iter()
    .any(|word| intent.contains(word))
}

type Inventory = BTreeMap<String, crate::memory::ContextHit>;

// 只用于增加评审要求，决定引用的材料不构成转录免审凭据。展示截断不影响核验。
pub(crate) fn request_risk(c: &crate::workflow::TaskContract, inventory: &Inventory) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    let mut changes = false;
    let mut business = false;
    for id in &c.context_refs {
        for source in crate::memory::retrieval::request_refs(inventory, id) {
            if !seen.insert(source) {
                continue;
            }
            let Some(hit) = inventory.get(source) else {
                continue;
            };
            if hit.record.kind == crate::memory::RecordKind::Source
                && hit.record.source.as_ref().is_some_and(|s| {
                    s.kind == crate::memory::SourceKind::UserStatement
                        && s.access_status == crate::memory::AccessStatus::Obtained
                })
                && !crate::memory::retrieval::history(&hit.record)
            {
                changes |= modifying(&hit.record.body);
                business |= !signal_terms(&hit.record.body).is_empty();
                if changes && business {
                    return true;
                }
            }
        }
    }
    false
}

fn individual(ws: &Workspace, task: &Task, inventory: &Inventory) -> StudioResult<ReviewPolicy> {
    let mut policy = assess(task);
    let c = &task.contract;
    let research = task
        .results
        .get("synthesis")
        .and_then(|r| r.assessment.as_ref())
        .and_then(|a| a.research.as_ref());
    let mut seen = std::collections::BTreeSet::new();
    let requested = c
        .context_refs
        .iter()
        .chain(research.into_iter().flat_map(|r| &r.basis_refs))
        .filter(|id| seen.insert(*id))
        .filter_map(|id| inventory.get(id))
        .filter(|h| {
            h.record
                .source
                .as_ref()
                .is_some_and(|s| s.kind == crate::memory::SourceKind::UserStatement)
        })
        .map(|h| h.record.body.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let intent = format!("{} {} {}", c.goal, c.acceptance.join(" "), requested);
    let risk = task
        .contract_basis
        .iter()
        .any(|entry| entry["request_risk"] == true)
        || request_risk(c, inventory);
    let modifying = risk || modifying(&intent);
    let manifests = c
        .artifacts
        .iter()
        .filter_map(|id| crate::delivery::read_manifest(ws, id).ok())
        .collect::<Vec<_>>();
    // 有界的原始资料整理不改变业务。须有用户材料、综合依据及单一文档，不凭层级猜测。
    let bounded =
        research.is_some_and(|r| matches!(r.mode, crate::knowledge::ResearchMode::BoundedChange));
    let transcription = !c.autopilot
        && !modifying
        && !requested.is_empty()
        && bounded
        && c.artifacts.len() == 1
        && manifests.len() == 1
        && manifests[0].kind == crate::delivery::ArtifactKind::Document
        && !crate::workflow_commitment::new_product(task);
    if transcription {
        policy = ReviewPolicy {
            required: false,
            reasons: vec!["已提供材料的单份文档整理".into()],
            signals: vec![],
        };
    }
    if risk || (modifying && !signal_terms(&intent).is_empty()) {
        policy.require("原始委托涉及关键业务变更".into());
    }
    if crate::workflow_commitment::new_product(task) {
        policy.require("新产品".into());
    }
    let Some(initial) = task.contract_basis.first() else {
        return Ok(policy);
    };
    for entry in task.contract_basis.iter().skip(1) {
        if let Some(previous) = entry.get("previous") {
            let c: crate::workflow::TaskContract = serde_json::from_value(previous.clone())?;
            if assess_text(
                c.change_tier,
                &format!("{} {}", c.goal, c.acceptance.join(" ")),
            )
            .required
            {
                policy.require("本次委托修订前已命中评审条件".into());
            }
        }
    }
    if let Some(before) = initial["baseline"].as_object() {
        let now = baseline(ws)?;
        if !c.autopilot
            && !modifying
            && c.artifacts.len() == 1
            && manifests.len() == 1
            && manifests[0].kind == crate::delivery::ArtifactKind::Prototype
            && before.contains_key(&manifests[0].path)
            && before.iter().all(|(path, v)| now.get(path) == Some(v))
            && now.keys().all(|k| before.contains_key(k))
        {
            policy = ReviewPolicy {
                required: false,
                reasons: vec!["既有原型仅登记复核，业务原稿无变更".into()],
                signals: vec![],
            };
        }
        let in_scope = |path: &str| {
            manifests.is_empty()
                || manifests.len() != c.artifacts.len()
                || manifests.iter().any(|m| {
                    m.path == path
                        || m.file_digests.contains_key(path)
                        || m.rule_contract.as_deref() == Some(path)
                        || m.prototype_pages.values().any(|p| p == path)
                })
                || path
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| intent.contains(name))
        };
        for (path, old) in before {
            if !in_scope(path) {
                continue;
            }
            match now.get(path) {
                None => policy.require(format!("移除原稿 {path}")),
                Some(new) if old != new => {
                    if old["numbers"] != new["numbers"]
                        || old["rules"] != new["rules"]
                        || (old.get("markup").is_some() && old["markup"] != new["markup"])
                        || path.ends_with(".rules.json")
                        || path.ends_with(".js")
                        || path.ends_with(".mjs")
                        || path.ends_with(".css")
                    {
                        policy.require(format!("原稿数值、规则或逻辑变化 {path}"));
                    } else if !["错字", "错别字", "标点"]
                        .iter()
                        .any(|s| task.contract.goal.contains(s))
                    {
                        policy.require(format!("原稿差异待核实 {path}"));
                    }
                }
                _ => {}
            }
        }
        for path in now.keys().filter(|path| !before.contains_key(*path)) {
            // 有界转录可新建当前文档，不能顺带引入用户材料中没有的数值。
            if transcription
                && manifests[0].path == *path
                && path.ends_with(".md")
                && now[path]["numbers"] == facts(&requested)["numbers"]
            {
                continue;
            }
            if in_scope(path)
                && (path.ends_with(".html")
                    || path.ends_with(".md")
                    || path.ends_with(".css")
                    || path.ends_with(".js")
                    || path.ends_with(".rules.json")
                    || path.ends_with(".mjs"))
            {
                policy.require(format!("新增页面或逻辑 {path}"));
            }
        }
    }
    Ok(policy)
}

pub(crate) fn related(task: &Task, id: &str, card: &crate::memory::decision::DecisionCard) -> bool {
    let text = format!(
        "{} {} {}",
        task.contract.goal,
        task.contract.artifacts.join(" "),
        task.contract.acceptance.join(" ")
    );
    let scope = &card.impact_scope;
    task.contract.context_refs.iter().any(|v| v == id)
        || scope
            .pages
            .iter()
            .chain(&scope.sections)
            .chain(&scope.rules)
            .any(|s| !s.is_empty() && text.contains(s))
}

/// 已有委托用父任务或同一明确的请求和目标关联。完成后的独立新需求不共用轮次。
pub(crate) fn commission(
    ws: &Workspace,
    id: &str,
    c: &crate::workflow::TaskContract,
    records: &Inventory,
) -> StudioResult<String> {
    let mut prior = Vec::new();
    if let Some(parent) = &c.parent_id {
        prior.push(crate::workflow::read_task(ws, parent)?);
    } else if !c.context_refs.is_empty() {
        let request = |id: &String| {
            records
                .get(id)
                .and_then(|h| h.record.source.as_ref())
                .is_some_and(|s| s.kind == crate::memory::SourceKind::UserStatement)
        };
        for path in ws.files(".pm-studio/runs")? {
            if let Some(other) = path
                .rsplit('/')
                .next()
                .and_then(|p| p.strip_suffix(".json"))
                && let Ok(t) = crate::workflow::read_task(ws, other)
                && t.contract.interaction == c.interaction
                && ((t.contract.goal == c.goal
                    && t.contract.context_refs == c.context_refs
                    && t.contract.artifacts.iter().any(|a| c.artifacts.contains(a)))
                    || (c.interaction == crate::workflow::Interaction::Deliver
                        && t.status != crate::workflow::TaskStatus::Completed
                        && t.contract
                            .context_refs
                            .iter()
                            .any(|id| c.context_refs.contains(id) && request(id))))
            {
                prior.push(t);
            }
        }
    }
    for t in prior {
        if c.parent_id.is_some()
            || t.status != crate::workflow::TaskStatus::Completed
            || t.contract.goal == c.goal
        {
            return Ok(commission_id(&t).to_owned());
        }
    }
    Ok(id.to_owned())
}
fn commission_id(task: &Task) -> &str {
    task.contract_basis
        .first()
        .and_then(|b| b["commission"].as_str())
        .unwrap_or(&task.id)
}
pub(crate) fn siblings(ws: &Workspace, task: &Task) -> StudioResult<Vec<Task>> {
    let mut tasks = Vec::new();
    for path in ws.files(".pm-studio/runs")? {
        if let Some(id) = path
            .rsplit('/')
            .next()
            .and_then(|p| p.strip_suffix(".json"))
            && id != task.id
            && let Ok(t) = crate::workflow::read_task(ws, id)
            && commission_id(&t) == commission_id(task)
        {
            tasks.push(t);
        }
    }
    Ok(tasks)
}

pub(crate) fn for_task(ws: &Workspace, task: &Task) -> StudioResult<ReviewPolicy> {
    with_records(ws, task, &crate::memory::records(ws)?)
}

pub(crate) fn with_records(
    ws: &Workspace,
    task: &Task,
    inventory: &Inventory,
) -> StudioResult<ReviewPolicy> {
    let mut policy = individual(ws, task, inventory)?;
    for linked in siblings(ws, task)? {
        let related = individual(ws, &linked, inventory)?;
        if related.required {
            policy.require(format!(
                "同一委托 {}：{}",
                linked.id,
                related.reasons.join("、")
            ));
        }
    }
    Ok(policy)
}
