//! v5.1 WP0-A：静态 HTML 原型扫描、外链依赖体检与单文件 SPA 风险。
use super::ExternalDepWarning;
use super::scan::read_text;
use super::source::css_tokens;
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

pub(crate) fn is_html(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm")
}

pub(crate) fn attribute_values(html: &str, attribute: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let needle = format!("{}=", attribute.to_ascii_lowercase());
    let mut values = Vec::new();
    let mut cursor = 0;
    while let Some(relative) = lower[cursor..].find(&needle) {
        let start = cursor + relative + needle.len();
        let bytes = html.as_bytes();
        let mut pos = start;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let quote = bytes[pos];
        if quote == b'"' || quote == b'\'' {
            pos += 1;
            let value_start = pos;
            while pos < bytes.len() && bytes[pos] != quote {
                pos += 1;
            }
            if pos > value_start {
                values.push(html[value_start..pos].to_string());
            }
            cursor = pos.saturating_add(1);
        } else {
            cursor = start;
        }
    }
    values
}

pub(crate) fn strip_blocks(text: &str, tag: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let start_token = format!("<{tag}");
    let end_token = format!("</{tag}>");
    let mut output = String::new();
    let mut cursor = 0;
    while let Some(relative) = lower[cursor..].find(&start_token) {
        let start = cursor + relative;
        output.push_str(&text[cursor..start]);
        if let Some(end) = lower[start..].find(&end_token) {
            cursor = start + end + end_token.len();
        } else {
            cursor = text.len();
            break;
        }
    }
    output.push_str(&text[cursor..]);
    output
}

pub(crate) fn title_text(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title>")? + 7;
    let end = lower[start..].find("</title>")? + start;
    Some(html[start..end].trim().to_string()).filter(|value| !value.is_empty())
}

fn strip_tags(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for ch in text.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn h1_text(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<h1")?;
    let open_end = lower[start..].find('>')? + start + 1;
    let close = lower[open_end..].find("</h1>")? + open_end;
    let text = strip_tags(&html[open_end..close]);
    (!text.is_empty()).then_some(text)
}

fn line_of(text: &str, index: usize) -> usize {
    1 + text.as_bytes()[..index.min(text.len())]
        .iter()
        .filter(|byte| **byte == b'\n')
        .count()
}

fn external_dependencies(html: &str) -> Vec<(usize, String, String)> {
    let lower = html.to_ascii_lowercase();
    let bytes = html.as_bytes();
    let mut found: BTreeSet<(usize, String, String)> = BTreeSet::new();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] != b'<' {
            index += 1;
            continue;
        }
        let mut cursor = index + 1;
        while cursor < bytes.len() && (bytes[cursor].is_ascii_alphabetic() || bytes[cursor] == b'/')
        {
            cursor += 1;
        }
        let name = lower[index + 1..cursor].trim_start_matches('/').to_string();
        let mut end = cursor;
        let mut quote = 0u8;
        while end < bytes.len() {
            let byte = bytes[end];
            if quote != 0 {
                if byte == quote {
                    quote = 0;
                }
            } else if byte == b'"' || byte == b'\'' {
                quote = byte;
            } else if byte == b'>' {
                break;
            }
            end += 1;
        }
        if matches!(name.as_str(), "script" | "link" | "img") {
            let attribute = if name == "link" { "href" } else { "src" };
            let tag = &html[index..end.min(html.len())];
            for value in attribute_values(tag, attribute) {
                let value = value.trim();
                if value.starts_with("http://") || value.starts_with("https://") {
                    found.insert((line_of(html, index), name.clone(), value.to_string()));
                }
            }
        }
        index = end.saturating_add(1);
    }
    // 内联样式与本地 CSS 中的 url(http...) / @import 外链。
    let mut from = 0usize;
    while let Some(relative) = lower[from..].find("url(") {
        let start = from + relative;
        let mut begin = start + 4;
        let mut end = begin;
        while end < lower.len()
            && !matches!(
                lower.as_bytes()[end],
                b'"' | b'\'' | b')' | b' ' | b'\t' | b'\r' | b'\n' | b';' | b'>'
            )
        {
            end += 1;
        }
        if begin < end
            && (lower[begin..end].starts_with("http://")
                || lower[begin..end].starts_with("https://"))
        {
            found.insert((
                line_of(html, start),
                "css-url".into(),
                html[begin..end].to_string(),
            ));
        }
        begin = end;
        from = begin.max(start + 4);
    }
    let mut from = 0usize;
    while let Some(relative) = lower[from..].find("@import") {
        let start = from + relative;
        let mut cursor = start + "@import".len();
        while cursor < lower.len() && lower.as_bytes()[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if lower[cursor..].starts_with("url(") {
            cursor += 4;
            while cursor < lower.len() && lower.as_bytes()[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
        }
        if cursor < lower.len() && matches!(lower.as_bytes()[cursor], b'"' | b'\'') {
            let quote = lower.as_bytes()[cursor];
            cursor += 1;
            let begin = cursor;
            while cursor < lower.len()
                && lower.as_bytes()[cursor] != quote
                && !matches!(lower.as_bytes()[cursor], b'\r' | b'\n' | b';')
            {
                cursor += 1;
            }
            let value = &html[begin..cursor];
            if value.starts_with("http://") || value.starts_with("https://") {
                found.insert((line_of(html, start), "import".into(), value.to_string()));
            }
        }
        from = cursor.max(start + "@import".len());
    }
    found.into_iter().collect()
}

fn script_length(html: &str) -> usize {
    let lower = html.to_ascii_lowercase();
    let mut total = 0usize;
    let mut from = 0usize;
    while let Some(relative) = lower[from..].find("<script") {
        let start = from + relative;
        let Some(open) = lower[start..].find('>') else {
            break;
        };
        let body_start = start + open + 1;
        let Some(close) = lower[body_start..].find("</script>") else {
            break;
        };
        total += close;
        from = body_start + close + "</script>".len();
    }
    total
}

pub(crate) struct HtmlScan {
    pub(crate) pages: Vec<Value>,
    pub(crate) tokens: Vec<Value>,
    pub(crate) warnings: Vec<ExternalDepWarning>,
    pub(crate) spa_risk: bool,
}

pub(crate) fn scan_html_prototype(root: &Path, files: &[String], page_limit: usize) -> HtmlScan {
    let mut pages = Vec::new();
    let mut tokens = Vec::new();
    let mut warnings = Vec::new();
    let mut seen_tokens = BTreeSet::new();
    let mut html_files = Vec::new();
    for file in files {
        if is_html(file)
            && let Some(text) = read_text(&root.join(file))
        {
            html_files.push((file.clone(), text));
        }
    }
    for file in files {
        let lower = file.to_ascii_lowercase();
        if (lower.ends_with(".css") || lower.ends_with(".scss") || lower.ends_with(".less"))
            && let Some(text) = read_text(&root.join(file))
        {
            for (name, value) in css_tokens(&text) {
                if seen_tokens.insert(format!("{name}={value}")) {
                    tokens.push(json!({"name": name, "value": value, "file": file}));
                }
            }
            for (line, kind, url) in external_dependencies(&text) {
                warnings.push(ExternalDepWarning {
                    file: file.clone(),
                    line,
                    kind,
                    url,
                });
            }
        }
    }
    for (file, html) in &html_files {
        let deps = external_dependencies(html);
        let mut links: Vec<String> = attribute_values(
            &strip_blocks(&strip_blocks(html, "script"), "style"),
            "href",
        )
        .into_iter()
        .filter(|value| {
            let lower = value.to_ascii_lowercase();
            lower.contains(".html") || lower.contains(".htm")
        })
        .collect();
        links.sort();
        links.dedup();
        let lower = html.to_ascii_lowercase();
        let forms = lower.matches("<form").count();
        let controls = ["<input", "<select", "<textarea", "<button"]
            .iter()
            .map(|tag| lower.matches(tag).count())
            .sum::<usize>();
        if pages.len() < page_limit {
            pages.push(json!({
                "file": file,
                "title": title_text(html),
                "h1": h1_text(html),
                "forms": forms,
                "controls": controls,
                "links": links,
                "external_dep_count": deps.len(),
            }));
        }
        for (line, kind, url) in deps {
            warnings.push(ExternalDepWarning {
                file: file.clone(),
                line,
                kind,
                url,
            });
        }
        for (name, value) in css_tokens(html) {
            if seen_tokens.insert(format!("{name}={value}")) {
                tokens.push(json!({"name": name, "value": value, "file": file}));
            }
        }
    }
    warnings.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.url.cmp(&b.url))
    });
    warnings.dedup();
    tokens.truncate(120);
    let spa_risk = html_files.len() == 1 && {
        let html = &html_files[0].1;
        let lower = html.to_ascii_lowercase();
        lower.matches("innerhtml").count() >= 6
            || lower.contains("history.pushstate")
            || lower.contains("hashchange")
            || lower.contains("location.hash")
            || lower.contains("react-router")
            || lower.contains("vue-router")
            || script_length(html) > 60_000
    };
    HtmlScan {
        pages,
        tokens,
        warnings,
        spa_risk,
    }
}
