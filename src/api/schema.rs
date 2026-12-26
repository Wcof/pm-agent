use super::types::Request;
use crate::contracts::{StudioError, StudioResult};
use rmcp::{model::Tool, schemars};
use serde_json::{Value, json};
use std::sync::OnceLock;

const DOC_READ_MODES: &[&str] = &[
    "outline", "section", "slice", "features", "flows", "contract", "comments", "history",
];
const DOC_EDIT_ACTIONS: &[&str] = &[
    "replace_section",
    "insert_section",
    "delete_section",
    "upsert_rule",
    "edit_table_cell",
    "upsert_table_row",
    "delete_table_row",
    "set_lock",
    "comment_add",
    "comment_resolve",
    "comment_delete",
    "batch",
    "undo",
    "redo",
    "undo_group",
    "accept_group",
    "compile_contract",
];
const WORKBENCH_REQUEST_ACTIONS: &[&str] = &[
    "list",
    "create",
    "claim",
    "renew",
    "release",
    "force_release",
    "complete",
    "reject",
    "cancel",
];
const WORKBENCH_REQUEST_KINDS: &[&str] = &["workbench", "project", "doc", "canvas"];
const WORKBENCH_REQUEST_SCOPES: &[&str] = &["project", "personal", "all"];
const WORKBENCH_REQUEST_STATUSES: &[&str] =
    &["pending", "claimed", "done", "rejected", "cancelled"];
const DESIGN_EDIT_SCOPES: &[&str] = &["global", "file"];
const PROJECT_ADOPT_ACTIONS: &[&str] = &["scan", "bind", "ingest_html", "check_drift"];
const PROJECT_ADOPT_MODES: &[&str] = &["auto", "html_prototype", "source", "axure", "pm-docs"];
const DESIGN_CHANGE_ACTIONS: &[&str] = &[
    "edit",
    "insert",
    "delete",
    "duplicate",
    "override",
    "deleteOverride",
    "color",
    "editToken",
    "editRule",
    "deleteRule",
    "syncComponent",
    "reorder",
    "reparent",
    "group",
    "ungroup",
    "addBoard",
    "updateBoard",
    "deleteBoard",
    "batch",
    "layout",
    "reset",
    "undo",
    "redo",
    "undoGroup",
    "restore",
    "note",
    "resolve",
];
pub(super) const TOOL_SEARCH_CATEGORIES: &[&str] = &[
    "all",
    "core",
    "delivery",
    "knowledge",
    "design",
    "workbench",
];
const METHOD_READ_MODES: &[&str] = &["full", "outline", "section"];

pub(super) static RAW_TOOLS_CACHE: OnceLock<Vec<Tool>> = OnceLock::new();

#[cfg(test)]
pub(super) fn has_raw_tools_cache() -> bool {
    RAW_TOOLS_CACHE.get().is_some()
}

fn set_property_enum(input: &mut Value, property: &str, values: &[&str]) {
    if let Some(schema) = input
        .get_mut("properties")
        .and_then(|properties| properties.get_mut(property))
        .and_then(Value::as_object_mut)
    {
        schema.insert("type".into(), json!("string"));
        schema.insert("enum".into(), json!(values));
    }
}

/// 针对手写 `String` 字段补上运行时真实接受的枚举，保持 serde 反序列化不变。
fn apply_schema_contracts(name: &str, input: &mut Value) {
    match name {
        "doc_read" => set_property_enum(input, "mode", DOC_READ_MODES),
        "doc_edit" => set_property_enum(input, "action", DOC_EDIT_ACTIONS),
        "workbench_requests" => {
            set_property_enum(input, "action", WORKBENCH_REQUEST_ACTIONS);
            set_property_enum(input, "kind", WORKBENCH_REQUEST_KINDS);
            set_property_enum(input, "scope", WORKBENCH_REQUEST_SCOPES);
            set_property_enum(input, "status", WORKBENCH_REQUEST_STATUSES);
        }
        "design_edit" => {
            set_property_enum(input, "scope", DESIGN_EDIT_SCOPES);
            if let Some(properties) = input.get_mut("properties").and_then(Value::as_object_mut) {
                properties.insert(
                    "change".into(),
                    json!({
                        "type": "object",
                        "description": "change 为对象，必填 change.action；合法值见 enum（action 之外可有该动作自己的字段）",
                        "required": ["action"],
                        "properties": {
                            "action": {"type": "string", "enum": DESIGN_CHANGE_ACTIONS}
                        }
                    }),
                );
                if let Some(version) = properties
                    .get_mut("schema_version")
                    .and_then(Value::as_object_mut)
                {
                    version.insert("default".into(), json!(1));
                }
            }
        }
        "project_adopt_scan" => {
            set_property_enum(input, "action", PROJECT_ADOPT_ACTIONS);
            set_property_enum(input, "mode", PROJECT_ADOPT_MODES);
        }
        "pm_tool_search" => set_property_enum(input, "category", TOOL_SEARCH_CATEGORIES),
        "method_read" => set_property_enum(input, "mode", METHOD_READ_MODES),
        "workbench_todo" => set_property_enum(input, "action", &["create", "update"]),
        "workbench_inbox" => {
            set_property_enum(
                input,
                "action",
                &["add", "read", "unread", "archive", "unarchive"],
            );
        }
        "v1_import" => set_property_enum(input, "action", &["discover", "prepare"]),
        "workbench_plugin_manage" => {
            set_property_enum(
                input,
                "action",
                &["list", "install", "set_enabled", "remove"],
            );
        }
        "workbench_plugin_use" => {
            set_property_enum(input, "action", &["call", "tools", "skill_read"]);
        }
        _ => {}
    }
}

/// `pm_tool_search(include_schema:true)` 的查书专用完整 Schema。
/// 保留完整字段与 `$defs`，仅去展示冗余键；绝不把嵌套结构或枚举折叠为空 object。
pub fn tool_full_schema(name: &str) -> StudioResult<Value> {
    let tool = raw_tools()?
        .into_iter()
        .find(|tool| tool.name.as_ref() == name)
        .ok_or_else(|| StudioError::new("UNKNOWN_TOOL", name, "先用 pm_tool_search 查工具名"))?;
    let mut schema = Value::Object(tool.input_schema.as_ref().clone());
    strip_full_schema_noise(&mut schema);
    let definitions = schema
        .get("$defs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if !definitions.is_empty()
        && let Some(object) = schema.as_object_mut()
    {
        object.remove("$defs");
    }
    expand_full_schema_refs(&mut schema, &definitions, 0);
    if !definitions.is_empty()
        && let Some(object) = schema.as_object_mut()
    {
        object.insert("$defs".into(), Value::Object(definitions));
    }
    Ok(schema)
}

fn expand_full_schema_refs(
    value: &mut Value,
    definitions: &serde_json::Map<String, Value>,
    depth: usize,
) {
    if depth > 32 {
        return;
    }
    if let Some(reference) = value.get("$ref").and_then(Value::as_str)
        && let Some(definition) = reference
            .strip_prefix("#/$defs/")
            .and_then(|key| definitions.get(key))
    {
        let mut expanded = definition.clone();
        expand_full_schema_refs(&mut expanded, definitions, depth + 1);
        *value = expanded;
        return;
    }
    match value {
        Value::Object(map) => {
            for child in map.values_mut() {
                expand_full_schema_refs(child, definitions, depth + 1);
            }
        }
        Value::Array(items) => {
            for item in items {
                expand_full_schema_refs(item, definitions, depth + 1);
            }
        }
        _ => {}
    }
}

pub(super) fn raw_tools() -> StudioResult<Vec<Tool>> {
    if let Some(cached) = RAW_TOOLS_CACHE.get() {
        return Ok(cached.clone());
    }
    let built = build_raw_tools()?;
    Ok(RAW_TOOLS_CACHE.get_or_init(|| built).clone())
}

pub(super) fn build_raw_tools() -> StudioResult<Vec<Tool>> {
    let schema = serde_json::to_value(schemars::schema_for!(Request))?;
    let variants = schema["oneOf"]
        .as_array()
        .ok_or_else(|| StudioError::new("SCHEMA_ERROR", "缺少请求分支", "检查 schema 生成器"))?;
    let mut tools = Vec::new();
    for variant in variants {
        let name = variant["properties"]["tool"]["const"]
            .as_str()
            .ok_or_else(|| StudioError::new("SCHEMA_ERROR", "缺少工具名", "检查 schema 生成器"))?;
        let mut input = variant["properties"]["arguments"].clone();
        if let Some(reference) = input["$ref"].as_str() {
            let key = reference.strip_prefix("#/$defs/").ok_or_else(|| {
                StudioError::new("SCHEMA_ERROR", reference, "仅支持本地 schema 引用")
            })?;
            input = schema["$defs"][key].clone();
        }
        input["properties"]["_trace"] = json!({
            "type": "object",
            "properties": {
                "task_id": { "type": "string" },
                "run_id": { "type": "string" }
            }
        });
        let mut definitions = serde_json::Map::new();
        let mut pending = schema_references(&input);
        while let Some(key) = pending.pop() {
            if definitions.contains_key(&key) {
                continue;
            }
            let definition = schema["$defs"]
                .get(&key)
                .ok_or_else(|| StudioError::new("SCHEMA_ERROR", &key, "修复缺失的 schema 引用"))?
                .clone();
            pending.extend(schema_references(&definition));
            definitions.insert(key, definition);
        }
        if !definitions.is_empty() {
            input["$defs"] = Value::Object(definitions);
        }
        apply_schema_contracts(name, &mut input);
        let object = input
            .as_object()
            .ok_or_else(|| StudioError::new("SCHEMA_ERROR", name, "输入 schema 必须为对象"))?
            .clone();
        tools.push(Tool::new(
            name.to_owned(),
            variant["description"].as_str().unwrap_or(name).to_owned(),
            object,
        ));
    }
    Ok(tools)
}

fn strip_full_schema_noise(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("$schema");
            map.remove("title");
            map.remove("additionalProperties");
            for child in map.values_mut() {
                strip_full_schema_noise(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                strip_full_schema_noise(item);
            }
        }
        _ => {}
    }
}

/// 精简对外输出的 JSON Schema 元数据，不改变 Rust 端 serde 运行时严格校验。
pub(super) fn compact_schema(value: &mut Value) {
    strip_schema_noise(value);
    // 对嵌套过深的大 Schema（如 artifact_register / task_checkpoint / changes_prepare），
    // 内联顶层 input 后将次级子对象引用折叠为 {"type":"object"}，避免每轮重复消耗数万 Token；
    // 完整字段与类型仍由 Rust serde 严格校验，细节以方法/参考文档为准。
    let compact_len = serde_json::to_string(value).map(|s| s.len()).unwrap_or(0);
    if compact_len <= 1500 {
        return;
    }
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    let Some(Value::Object(defs)) = obj.remove("$defs") else {
        return;
    };
    if let Some(Value::Object(props)) = obj.get_mut("properties") {
        if let Some(input_val) = props.get("input").cloned()
            && let Some(key) = input_val
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/$defs/"))
            && let Some(def) = defs.get(key)
        {
            let mut inlined = def.clone();
            compact_schema_refs(&mut inlined, &defs, 0);
            props.insert("input".into(), inlined);
        }
        for (name, prop) in props.iter_mut() {
            if name != "input" {
                compact_schema_refs(prop, &defs, 0);
            }
        }
    }
    // 所有层级（anyOf/oneOf/allOf/items/properties）均走同一解析器；若仍有引用，
    // 说明 schema 构建时漏收集了定义源，必须直接暴露而不是静默折叠。
    debug_assert!(
        schema_references(value).is_empty(),
        "compact_schema left dangling references: {:?}",
        schema_references(value)
    );
}

fn strip_schema_noise(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("$schema");
            map.remove("title");
            map.remove("additionalProperties");
            map.remove("default");
            map.remove("description");
            let is_integer = matches!(map.get("type"), Some(Value::String(t)) if t == "integer")
                || matches!(map.get("type"), Some(Value::Array(arr)) if arr.iter().any(|v| v.as_str() == Some("integer")));
            if is_integer {
                if matches!(
                    map.get("format").and_then(Value::as_str),
                    Some(
                        "uint"
                            | "uint8"
                            | "uint16"
                            | "uint32"
                            | "uint64"
                            | "int"
                            | "int8"
                            | "int16"
                            | "int32"
                            | "int64"
                    )
                ) {
                    map.remove("format");
                }
                if map.get("minimum").and_then(Value::as_u64) == Some(0) {
                    map.remove("minimum");
                }
            }
            if let Some(Value::Array(types)) = map.get("type") {
                let non_null: Vec<Value> = types
                    .iter()
                    .filter(|v| v.as_str() != Some("null"))
                    .cloned()
                    .collect();
                if non_null.len() == 1 {
                    map.insert("type".into(), non_null[0].clone());
                }
            }
            for child in map.values_mut() {
                strip_schema_noise(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                strip_schema_noise(item);
            }
        }
        _ => {}
    }
}

fn schema_definition_is_enum(definition: &Value) -> bool {
    definition.get("enum").is_some_and(Value::is_array) || definition.get("const").is_some()
}

/// 大 Schema 的紧凑化边界：
/// 1. 枚举定义与 ≤240 B 的小定义原地内联，真实 enum 永不被折叠成 object；
/// 2. 只有仍会被引用的超大对象折叠成 {"type":"object"}；
/// 3. 递归覆盖任何层级，顶层 `$defs` 移除后整棵树零悬空 `$ref`。
fn compact_schema_refs(value: &mut Value, defs: &serde_json::Map<String, Value>, depth: usize) {
    if depth > 32 {
        *value = json!({"type": "object"});
        return;
    }
    if let Some(reference) = value.get("$ref").and_then(Value::as_str) {
        let key = reference.strip_prefix("#/$defs/").unwrap_or("");
        let replacement = defs.get(key).and_then(|definition| {
            let small = serde_json::to_vec(definition)
                .map(|bytes| bytes.len() <= 240)
                .unwrap_or(false);
            if schema_definition_is_enum(definition) || small {
                Some(definition.clone())
            } else {
                None
            }
        });
        if let Some(mut inlined) = replacement {
            compact_schema_refs(&mut inlined, defs, depth + 1);
            *value = inlined;
        } else {
            *value = json!({"type": "object"});
        }
        return;
    }
    match value {
        Value::Object(map) => {
            for child in map.values_mut() {
                compact_schema_refs(child, defs, depth + 1);
            }
        }
        Value::Array(items) => {
            for item in items {
                compact_schema_refs(item, defs, depth + 1);
            }
        }
        _ => {}
    }
}

pub(super) fn restore_compact_schema_hints(name: &str, value: &mut Value) {
    if name == "project_open"
        && let Some(obj) = value.as_object_mut()
    {
        if let Some(props) = obj.get_mut("properties").and_then(Value::as_object_mut)
            && let Some(init) = props.get_mut("initialize")
        {
            *init = json!({
                "type": "object",
                "description": "仅首次初始化时填写；已有项目传 null。完整字段可 pm_tool_search(names:[\"project_open\"], include_schema:true)"
            });
        }
        obj.remove("$defs");
        return;
    }
    let Some(properties) = value.get_mut("properties").and_then(Value::as_object_mut) else {
        return;
    };
    if name == "design_edit" {
        if let Some(change) = properties.get_mut("change").and_then(Value::as_object_mut) {
            change.insert(
                "description".into(),
                json!("change 为对象，必填 change.action；合法值见 enum，其余字段随 action。"),
            );
        }
        if let Some(version) = properties
            .get_mut("schema_version")
            .and_then(Value::as_object_mut)
        {
            version.insert("default".into(), json!(1));
        }
    }
}

pub(super) fn schema_references(value: &Value) -> Vec<String> {
    match value {
        Value::Object(object) => object
            .iter()
            .flat_map(|(key, value)| {
                if key == "$ref" {
                    value
                        .as_str()
                        .and_then(|value| value.strip_prefix("#/$defs/"))
                        .map(str::to_owned)
                        .into_iter()
                        .collect()
                } else {
                    schema_references(value)
                }
            })
            .collect(),
        Value::Array(items) => items.iter().flat_map(schema_references).collect(),
        _ => Vec::new(),
    }
}
