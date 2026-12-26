//! v5.1 WP0-A：源码工程扫描——Monorepo package.json、页面路由、设计 Token 与后端线索。
use super::scan::read_text;
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

pub(crate) fn is_package_json(file: &str) -> bool {
    file == "package.json"
        || matches!(
            file,
            "frontend/package.json" | "web/package.json" | "client/package.json"
        )
        || ((file.starts_with("apps/") || file.starts_with("packages/"))
            && file.ends_with("/package.json")
            && file.matches('/').count() == 2)
}

fn package_names(text: &str) -> BTreeSet<String> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return BTreeSet::new();
    };
    let mut names = BTreeSet::new();
    for field in ["dependencies", "devDependencies", "peerDependencies"] {
        if let Some(object) = value[field].as_object() {
            for name in object.keys() {
                names.insert(name.to_ascii_lowercase());
            }
        }
    }
    names
}

fn has_prefix(names: &BTreeSet<String>, prefix: &str) -> bool {
    names.iter().any(|name| {
        name == prefix
            || name.starts_with(&format!("{prefix}-"))
            || name.starts_with(&format!("{prefix}/"))
    })
}

fn source_frameworks(names: &BTreeSet<String>) -> (Vec<String>, Vec<String>) {
    let mut frameworks = Vec::new();
    let mut ui = Vec::new();
    if names.contains("vue") || has_prefix(names, "@vue") {
        frameworks.push("Vue".to_string());
    }
    if names.contains("react") || names.contains("react-dom") {
        frameworks.push("React".to_string());
    }
    if names.contains("next") {
        frameworks.push("Next.js".to_string());
    }
    if names.contains("nuxt") {
        frameworks.push("Nuxt".to_string());
    }
    if names.contains("svelte") {
        frameworks.push("Svelte".to_string());
    }
    if names.contains("antd")
        || names.contains("ant-design-vue")
        || has_prefix(names, "@ant-design")
    {
        ui.push("Ant Design".to_string());
    }
    if names.contains("element-plus") || names.contains("element-ui") {
        ui.push("Element Plus".to_string());
    }
    if names.contains("@carbon/react") || names.contains("carbon-components-react") {
        ui.push("Carbon".to_string());
    }
    if names.contains("tailwindcss") {
        ui.push("Tailwind CSS".to_string());
    }
    (frameworks, ui)
}

fn extract_route_paths(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut routes = Vec::new();
    let mut index = 0;
    while index + 4 <= bytes.len() {
        if &bytes[index..index + 4] != b"path" {
            index += 1;
            continue;
        }
        let before_ok = index == 0 || !bytes[index - 1].is_ascii_alphanumeric();
        let mut cursor = index + 4;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if !before_ok || cursor >= bytes.len() || bytes[cursor] != b':' {
            index += 1;
            continue;
        }
        cursor += 1;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= bytes.len() || !matches!(bytes[cursor], b'\'' | b'"' | b'`') {
            index += 1;
            continue;
        }
        let quote = bytes[cursor];
        cursor += 1;
        let start = cursor;
        while cursor < bytes.len() && bytes[cursor] != quote {
            cursor += 1;
        }
        if cursor > start
            && cursor - start < 200
            && let Ok(value) = std::str::from_utf8(&bytes[start..cursor])
        {
            let value = value.trim();
            if !value.is_empty() && !value.contains(char::is_whitespace) {
                routes.push(if value.starts_with('/') {
                    value.to_string()
                } else {
                    format!("/{value}")
                });
            }
        }
        index = cursor.saturating_add(1);
    }
    routes
}

pub(crate) fn page_route_from_file(file: &str) -> Option<String> {
    let prefixes = [
        "src/pages/",
        "src/views/",
        "src/app/",
        "app/",
        "pages/",
        "views/",
    ];
    let lower = file.to_ascii_lowercase();
    for prefix in prefixes {
        let start = if lower.starts_with(prefix) {
            Some(0)
        } else {
            lower.find(&format!("/{prefix}")).map(|index| index + 1)
        };
        let Some(start) = start else {
            continue;
        };
        let mut rest = &file[start + prefix.len()..];
        for extension in [".vue", ".tsx", ".jsx", ".ts", ".js", ".html"] {
            if rest.to_ascii_lowercase().ends_with(extension) {
                rest = &rest[..rest.len() - extension.len()];
                break;
            }
        }
        if rest.ends_with("/index") {
            rest = &rest[..rest.len() - "/index".len()];
        }
        let route = rest.trim_matches('/').to_ascii_lowercase();
        return Some(if route.is_empty() {
            "/".into()
        } else {
            format!("/{route}")
        });
    }
    None
}

pub(crate) fn css_tokens(text: &str) -> Vec<(String, String)> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if &bytes[index..index + 2] != b"--" {
            index += 1;
            continue;
        }
        let start = index;
        index += 2;
        while index < bytes.len()
            && (bytes[index].is_ascii_alphanumeric()
                || bytes[index] == b'-'
                || bytes[index] == b'_')
        {
            index += 1;
        }
        let name = text[start..index].to_string();
        let mut cursor = index;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor < bytes.len() && bytes[cursor] == b':' {
            cursor += 1;
            let value_start = cursor;
            while cursor < bytes.len() && !matches!(bytes[cursor], b';' | b'\n' | b'}') {
                cursor += 1;
            }
            let value = text[value_start..cursor]
                .trim()
                .trim_end_matches(',')
                .trim()
                .to_string();
            if !value.is_empty() && value.len() < 160 && name.len() > 2 {
                tokens.push((name, value));
            }
            index = index.max(cursor);
        }
    }
    tokens
}

fn backend_clues(files: &[String]) -> Vec<Value> {
    let mut clues = Vec::new();
    for file in files {
        let lower = file.to_ascii_lowercase();
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        let kind = if (name.contains("openapi") || name.contains("swagger"))
            && (lower.ends_with(".yaml") || lower.ends_with(".yml") || lower.ends_with(".json"))
        {
            "openapi"
        } else if lower.ends_with(".prisma") {
            "prisma"
        } else if lower.ends_with(".sql") {
            "sql"
        } else if is_backend_source(&lower, name) {
            "route"
        } else {
            continue;
        };
        clues.push(json!({"path": file, "kind": kind, "name": name}));
        if clues.len() >= 40 {
            break;
        }
    }
    clues
}

fn is_backend_source(lower: &str, name: &str) -> bool {
    let extension = [".rs", ".go", ".py", ".java", ".kt", ".ts", ".js"]
        .iter()
        .any(|extension| lower.ends_with(extension));
    extension
        && (lower.contains("/routes/")
            || lower.contains("/controllers/")
            || lower.contains("/models/")
            || lower.contains("/handlers/")
            || lower.contains("/api/")
            || name.starts_with("route")
            || name.starts_with("controller")
            || name.starts_with("model")
            || name.contains("router"))
}

pub(crate) struct SourceScan {
    pub pages: Vec<Value>,
    pub tokens: Vec<Value>,
    pub frameworks: Vec<String>,
    pub ui_libraries: Vec<String>,
    pub backend_clues: Vec<Value>,
}

pub(crate) fn scan_source(root: &Path, files: &[String], page_limit: usize) -> SourceScan {
    let mut names = BTreeSet::new();
    for file in files.iter().filter(|file| is_package_json(file)) {
        if let Some(text) = read_text(&root.join(file)) {
            names.extend(package_names(&text));
        }
    }
    let (frameworks, ui_libraries) = source_frameworks(&names);
    let mut pages = Vec::new();
    let mut seen_routes = BTreeSet::new();
    for file in files {
        let lower = file.to_ascii_lowercase();
        if (lower.contains("router") || lower.contains("routes"))
            && let Some(text) = read_text(&root.join(file))
        {
            for route in extract_route_paths(&text) {
                if seen_routes.insert(route.clone()) {
                    let name = route
                        .trim_start_matches('/')
                        .split('/')
                        .next()
                        .unwrap_or("home");
                    pages.push(json!({"name": if name.is_empty() { "首页" } else { name }, "route": route, "file": file, "source": "router", "level": 0}));
                }
            }
        }
    }
    for file in files {
        let Some(route) = page_route_from_file(file) else {
            continue;
        };
        if seen_routes.contains(&route) {
            continue;
        }
        let stem = file
            .rsplit('/')
            .next()
            .unwrap_or(file)
            .split('.')
            .next()
            .unwrap_or(file);
        pages.push(json!({"name": stem, "route": route.clone(), "file": file, "source": "page_dir", "level": 0}));
        seen_routes.insert(route);
    }
    pages.sort_by_key(|page| page["route"].as_str().unwrap_or("").to_string());
    pages.truncate(page_limit);
    let mut tokens = Vec::new();
    let mut seen_tokens = BTreeSet::new();
    for file in files {
        let lower = file.to_ascii_lowercase();
        if lower.ends_with(".css")
            || lower.ends_with(".scss")
            || lower.ends_with(".less")
            || lower.ends_with(".vue")
        {
            let Some(text) = read_text(&root.join(file)) else {
                continue;
            };
            for (name, value) in css_tokens(&text) {
                if seen_tokens.insert(format!("{name}={value}")) {
                    tokens.push(json!({"name": name, "value": value, "file": file}));
                }
            }
        }
    }
    tokens.truncate(80);
    SourceScan {
        pages,
        tokens,
        frameworks,
        ui_libraries,
        backend_clues: backend_clues(files),
    }
}
