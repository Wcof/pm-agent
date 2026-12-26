//! v5.1 WP0-A：4 类只读扫描（HTML 原型 / 源码工程 / Axure / PM 文档）、
//! 外链体检、后端线索与确定性源指纹。不执行被扫描项目的任何脚本。
use super::html::{attribute_values, is_html, scan_html_prototype, strip_blocks, title_text};
use super::source::{is_package_json, page_route_from_file, scan_source};
use super::{AdoptionSummary, ExternalDepWarning, ProjectAdoptScanInput, skip_top_for};
use crate::contracts::{StudioError, StudioResult};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};

const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".cache",
    ".pm-studio",
    ".tmp",
    ".agents",
    "coverage",
    "vendor",
];

pub(crate) struct Walk {
    pub files: Vec<String>,
    limit: usize,
    pub truncated: bool,
    skip_top: Vec<String>,
}

impl Walk {
    fn visit(&mut self, base: &Path, dir: &Path, depth: usize) {
        if self.files.len() >= self.limit || depth > 16 {
            self.truncated = true;
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut items: Vec<_> = entries.filter_map(Result::ok).collect();
        items.sort_by_key(|entry| entry.file_name());
        for entry in items {
            if self.files.len() >= self.limit {
                self.truncated = true;
                return;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if kind.is_dir() {
                if name.starts_with('.')
                    || SKIP_DIRS.contains(&name.as_str())
                    || (depth == 0 && self.skip_top.contains(&name))
                    || name.starts_with(".pm-studio-write-")
                {
                    continue;
                }
                self.visit(base, &entry.path(), depth + 1);
            } else if kind.is_file()
                && let Ok(relative) = entry.path().strip_prefix(base)
            {
                self.files
                    .push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}

pub(crate) fn collect_files(target: &Path, limit: usize, skip_top: &[String]) -> Walk {
    let mut walk = Walk {
        files: Vec::new(),
        limit,
        truncated: false,
        skip_top: skip_top.to_vec(),
    };
    walk.visit(target, target, 0);
    walk.files.sort();
    walk.files.dedup();
    walk
}

pub(crate) fn is_image(name: &str) -> bool {
    [".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg"]
        .iter()
        .any(|extension| name.to_ascii_lowercase().ends_with(extension))
}

pub(crate) fn is_doc(name: &str) -> bool {
    [".md", ".txt"]
        .iter()
        .any(|extension| name.to_ascii_lowercase().ends_with(extension))
}

pub(crate) fn is_binary_doc(name: &str) -> bool {
    [".docx", ".pdf", ".xlsx"]
        .iter()
        .any(|extension| name.to_ascii_lowercase().ends_with(extension))
}

pub(crate) fn read_text(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if metadata.len() > 2 * 1024 * 1024 {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn has_source_entry(files: &[String]) -> bool {
    files.iter().any(|file| {
        let lower = file.to_ascii_lowercase();
        is_package_json(file)
            || lower.starts_with("src/router")
            || lower.starts_with("src/routes")
            || lower.contains("/src/router")
            || lower.contains("/src/routes")
            || (lower.ends_with(".vue")
                || lower.ends_with(".tsx")
                || lower.ends_with(".jsx")
                || lower.ends_with(".ts")
                || lower.ends_with(".js"))
                && page_route_from_file(file).is_some()
    })
}

fn detect_kind(files: &[String]) -> &'static str {
    if files
        .iter()
        .any(|file| file.ends_with("data/document.js") || file.contains("resources/scripts/axure/"))
    {
        return "axure";
    }
    if has_source_entry(files) {
        return "source";
    }
    if files.iter().any(|file| is_html(file)) {
        return "html_prototype";
    }
    if files
        .iter()
        .any(|file| is_doc(file) || is_image(file) || is_binary_doc(file))
    {
        return "pm-docs";
    }
    "unknown"
}

fn flatten_axure(node: &Value, depth: usize, parent: &str, out: &mut Vec<Value>) {
    let name = node["pageName"]
        .as_str()
        .or_else(|| node["name"].as_str())
        .unwrap_or("");
    let file = node["page"]["url"]
        .as_str()
        .or_else(|| node["url"].as_str())
        .or_else(|| node["file"].as_str())
        .unwrap_or("");
    if !name.is_empty() || !file.is_empty() {
        out.push(json!({"name": name, "file": file, "level": depth, "parent": parent}));
    }
    if let Some(children) = node["children"].as_array() {
        for child in children {
            flatten_axure(child, depth + 1, name, out);
        }
    }
}

fn find_root_nodes(value: &Value) -> Option<&Vec<Value>> {
    match value {
        Value::Object(object) => {
            if let Some(array) = object.get("rootNodes").and_then(Value::as_array) {
                return Some(array);
            }
            for child in object.values() {
                if let Some(found) = find_root_nodes(child) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => items.iter().find_map(find_root_nodes),
        _ => None,
    }
}

fn scan_axure(root: &Path, files: &[String], page_limit: usize) -> (Vec<Value>, String) {
    let mut pages = Vec::new();
    if let Some(file) = files.iter().find(|file| file.ends_with("data/document.js"))
        && let Some(text) = read_text(&root.join(file))
        && let (Some(start), Some(end)) = (text.find('{'), text.rfind('}'))
        && let Ok(value) = serde_json::from_str::<Value>(&text[start..=end])
        && let Some(roots) = find_root_nodes(&value)
    {
        for node in roots {
            flatten_axure(node, 0, "", &mut pages);
        }
    }
    for page in pages.iter_mut() {
        let file = page["file"].as_str().unwrap_or("").to_string();
        if let Some(text) = read_text(&root.join(&file)) {
            let clean = strip_blocks(&strip_blocks(&text, "script"), "style");
            let labels = attribute_values(&clean, "data-label");
            let mut titles = Vec::new();
            if let Some(title) = title_text(&text) {
                titles.push(title);
            }
            let hrefs: Vec<String> = attribute_values(&clean, "href")
                .into_iter()
                .filter(|value| value.to_ascii_lowercase().contains(".html"))
                .collect();
            page["labels"] = json!(labels);
            page["titles"] = json!(titles);
            page["links"] = json!(hrefs);
        }
    }
    pages.truncate(page_limit);
    let summary = format!("Axure HTML 原型包：{} 个页面节点", pages.len());
    (pages, summary)
}

fn scan_docs(root: &Path, files: &[String], page_limit: usize) -> Vec<Value> {
    let mut docs = Vec::new();
    for file in files {
        if is_doc(file) {
            let Some(text) = read_text(&root.join(file)) else {
                continue;
            };
            let mut outline = Vec::new();
            for line in text.lines() {
                let trimmed = line.trim();
                let level = trimmed.chars().take_while(|c| *c == '#').count();
                if level > 0 && level <= 2 && trimmed[level..].starts_with(' ') {
                    outline.push(trimmed.to_string());
                }
            }
            docs.push(json!({"path": file, "name": file.rsplit('/').next().unwrap_or(file), "chars": text.chars().count(), "outline": outline, "kind": "document"}));
        } else if is_binary_doc(file) {
            docs.push(json!({"path": file, "name": file.rsplit('/').next().unwrap_or(file), "note": "需由宿主转换或读取", "kind": "binary"}));
        }
        if docs.len() >= page_limit {
            break;
        }
    }
    docs
}

fn is_text_fingerprint(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    [
        ".html", ".htm", ".css", ".scss", ".less", ".js", ".mjs", ".cjs", ".jsx", ".ts", ".tsx",
        ".vue", ".json", ".md", ".txt", ".yaml", ".yml", ".toml", ".xml", ".svg", ".rs", ".go",
        ".py", ".java", ".kt", ".sql", ".prisma",
    ]
    .iter()
    .any(|extension| lower.ends_with(extension))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// 确定性源指纹：文本文件 ≤2 MiB 直接 sha256（touch 不引起假漂移），大文件计 len。
pub(crate) fn compute_source_digest(
    target: &Path,
    files: &[String],
) -> (String, BTreeMap<String, String>) {
    let mut fingerprints = BTreeMap::new();
    let mut hasher = Sha256::new();
    for file in files {
        let path = target.join(file);
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        let fingerprint = if metadata.len() <= 2 * 1024 * 1024 && is_text_fingerprint(file) {
            match fs::read(&path) {
                Ok(bytes) => hex(&Sha256::digest(&bytes)),
                Err(_) => format!("len:{}", metadata.len()),
            }
        } else {
            format!("len:{}", metadata.len())
        };
        hasher.update(file.as_bytes());
        hasher.update(b"\t");
        hasher.update(fingerprint.as_bytes());
        hasher.update(b"\n");
        if fingerprints.len() < 2000 {
            fingerprints.insert(file.clone(), fingerprint);
        }
    }
    (hex(&hasher.finalize()), fingerprints)
}

pub(crate) struct ScanOutcome {
    pub value: Value,
    pub detected_kind: String,
    pub codegraph_available: bool,
    pub summary: AdoptionSummary,
    pub source_digest: String,
    pub file_fingerprints: BTreeMap<String, String>,
    pub external_dep_warnings: Vec<ExternalDepWarning>,
}

pub(crate) fn scan_target(
    target: &Path,
    same_directory: bool,
    workspace_root: &Path,
    input: &ProjectAdoptScanInput,
) -> StudioResult<ScanOutcome> {
    let page_limit = input.max_pages.unwrap_or(80).min(500);
    let file_limit = input.max_files.unwrap_or(2000).min(10_000);
    let skip = skip_top_for(workspace_root, same_directory);
    let walk = collect_files(target, file_limit, &skip);
    let files = walk.files;
    let detected = match input.mode.as_deref().unwrap_or("auto") {
        "auto" => detect_kind(&files).to_string(),
        mode @ ("source" | "axure" | "pm-docs" | "html_prototype") => mode.to_string(),
        other => {
            return Err(StudioError::new(
                "INVALID_INPUT",
                other,
                "mode 使用 auto / html_prototype / source / axure / pm-docs",
            ));
        }
    };
    let codegraph_available =
        workspace_root.join(".codegraph").is_dir() || target.join(".codegraph").is_dir();
    let mut pages = Vec::new();
    let mut design_tokens: Vec<Value> = Vec::new();
    let mut docs_outline = Vec::new();
    let mut frameworks: Vec<String> = Vec::new();
    let mut ui_libraries: Vec<String> = Vec::new();
    let mut backend: Vec<Value> = Vec::new();
    let mut warnings: Vec<ExternalDepWarning> = Vec::new();
    let mut spa_risk = false;
    let kind_summary: String;
    match detected.as_str() {
        "html_prototype" => {
            let scan = scan_html_prototype(target, &files, page_limit);
            pages = scan.pages;
            design_tokens = scan.tokens;
            warnings = scan.warnings;
            spa_risk = scan.spa_risk;
            kind_summary = format!(
                "静态 HTML 原型：{} 个页面，{} 个设计 Token，{} 处外链依赖{}",
                pages.len(),
                design_tokens.len(),
                warnings.len(),
                if spa_risk {
                    "；检测到单文件 SPA 风险"
                } else {
                    ""
                }
            );
        }
        "source" => {
            let scan = scan_source(target, &files, page_limit);
            pages = scan.pages;
            design_tokens = scan.tokens;
            frameworks = scan.frameworks;
            ui_libraries = scan.ui_libraries;
            backend = scan.backend_clues;
            kind_summary = format!(
                "前端源码项目：{} 个页面，{} 个设计 Token，{} 条后端线索",
                pages.len(),
                design_tokens.len(),
                backend.len()
            );
        }
        "axure" => {
            let (axure_pages, summary) = scan_axure(target, &files, page_limit);
            pages = axure_pages;
            kind_summary = summary;
        }
        "pm-docs" => {
            docs_outline = scan_docs(target, &files, page_limit);
            kind_summary = format!("纯 PM 文档目录：{} 个文档", docs_outline.len());
        }
        _ => kind_summary = "未识别到 HTML 原型、源码、Axure 或 PM 文档特征".into(),
    }
    if docs_outline.is_empty() && detected != "pm-docs" {
        docs_outline = scan_docs(target, &files, 20.min(page_limit));
    }
    let screenshots: Vec<String> = files
        .iter()
        .filter(|file| is_image(file))
        .cloned()
        .collect();
    let mut suggested: Vec<String> = Vec::new();
    if codegraph_available {
        suggested.push(
            "检测到 .codegraph：优先用 `codegraph explore` 查看路由入口与页面目录的符号依赖".into(),
        );
    }
    match detected.as_str() {
        "html_prototype" => {
            suggested.push("先用画布查看无损收编的页面；外链依赖逐条清理后再做离线物理实测".into());
            if spa_risk {
                suggested.push("单文件 SPA 风险：按 canvas-advanced.md 拆分为多页静态原型".into());
            }
        }
        "source" => suggested.push(
            "按 package.json 的框架与 UI 组件库，读取 1–2 个路由入口和页面组件后再产出轻量现状地图；结合 backend_clues 核对后端 API 与数据模型".into(),
        ),
        "axure" => suggested.push("读取 data/document.js 的页面树与 data-label，仅提取中文页面名和控件语义，忽略 u123 定位噪声".into()),
        "pm-docs" => suggested.push(".docx/.pdf/.xlsx 需交给宿主转换或读取，再生成产品现状地图与设计 Token 基线".into()),
        _ => {}
    }
    suggested.push(
        "之后仅产出产品现状地图、存量设计 Token 基线（0–3 张冲突拍板卡），不要全量重写老 PRD"
            .into(),
    );
    let (source_digest, file_fingerprints) = compute_source_digest(target, &files);
    let summary = AdoptionSummary {
        text: kind_summary,
        frameworks,
        ui_libraries,
        page_count: pages.len(),
        token_count: design_tokens.len(),
        doc_count: docs_outline.len(),
        backend_clue_count: backend.len(),
        external_dep_count: warnings.len(),
        spa_risk,
        files_scanned: files.len(),
        files_truncated: walk.truncated,
        screenshot_count: screenshots.len(),
    };
    let value = json!({
        "detected_kind": detected,
        "codegraph_available": codegraph_available,
        "summary": serde_json::to_value(&summary)?,
        "pages": pages,
        "design_tokens": design_tokens,
        "docs_outline": docs_outline,
        "screenshots": screenshots,
        "backend_clues": backend,
        "external_dep_warnings": warnings,
        "source_digest": source_digest,
        "suggested_next_steps": suggested,
    });
    Ok(ScanOutcome {
        value,
        detected_kind: detected,
        codegraph_available,
        summary,
        source_digest,
        file_fingerprints,
        external_dep_warnings: warnings,
    })
}

/// 兼容旧行为：`action: scan` 纯只读，不要求工作区已初始化。
pub(crate) fn scan_project(root: &Path, input: &ProjectAdoptScanInput) -> StudioResult<Value> {
    let workspace = root.canonicalize()?;
    let (target, same_directory) = super::resolve_source_root(&workspace, input)?;
    let outcome = scan_target(&target, same_directory, &workspace, input)?;
    let mut value = outcome.value;
    value["action"] = json!("scan");
    value["source_root"] = json!(target.to_string_lossy());
    Ok(value)
}
