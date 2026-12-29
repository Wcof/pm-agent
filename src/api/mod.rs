//! CLI 与 MCP 共用的类型化请求边界和操作去重。

mod aliases;
mod catalog;
mod dispatch;
mod examples;
pub(crate) mod review;
mod schema;
mod summary;
mod types;

pub use catalog::{
    CORE_TOOL_NAMES, DEPRECATED_ALIASES, McpProfile, deprecated_alias_target, is_known_tool,
    mcp_tools, tool_category, tool_search, tool_tier, tools,
};
pub use dispatch::execute;
pub use examples::tool_examples;
pub use schema::tool_full_schema;
pub use types::{
    ArtifactStatusInput, CapabilityInput, ChangesInput, CheckInput, CheckpointInput, Empty,
    FinishInput, IdInput, ImpactInput, MethodRead, MethodSearch, Mutation, OpenInput, Request,
    ReviseInput, RunTrace, SearchInput, StartInput, StatusInput, ToolCallInput, ToolSearchInput,
    V1ImportInput, WorkbenchInboxInput, WorkbenchPluginManageInput, WorkbenchPluginUseInput,
    WorkbenchTodoInput, trace_context,
};

pub(crate) use catalog::resolve_tool_call;

#[cfg(test)]
mod wp1_tool_cache_tests {
    use super::*;
    use serde_json::{Value, json};
    use std::time::Instant;

    #[test]
    fn v50_wp1_tools_are_cached_and_is_known_tool_uses_static_set() {
        let cold = Instant::now();
        let first = tools().unwrap();
        let cold_elapsed = cold.elapsed();
        assert_eq!(first.len(), 42);
        assert!(catalog::has_tools_cache());
        assert!(schema::has_raw_tools_cache());
        for tool in &first {
            assert!(is_known_tool(tool.name.as_ref()), "{}", tool.name);
        }
        for (alias, target) in DEPRECATED_ALIASES {
            assert!(is_known_tool(alias), "alias {alias} must be accepted");
            assert!(is_known_tool(target), "target {target} must exist");
        }
        assert!(!is_known_tool("definitely_not_a_registered_tool"));
        let warm = Instant::now();
        for _ in 0..100 {
            assert!(tools().unwrap().len() == first.len());
        }
        let warm_elapsed = warm.elapsed();
        let lookup = Instant::now();
        for _ in 0..1000 {
            assert!(is_known_tool("doc_read"));
        }
        let lookup_elapsed = lookup.elapsed();
        let rebuild = Instant::now();
        let _ = schema::build_raw_tools().unwrap();
        let rebuild_elapsed = rebuild.elapsed();
        eprintln!(
            "WP2_TOOL_CACHE cold={:?} warm_x100={:?} lookup_x1000={:?} rebuild_raw={:?}",
            cold_elapsed, warm_elapsed, lookup_elapsed, rebuild_elapsed
        );
    }

    #[test]
    fn v50_wp2_core_10_bytes_and_all_54_legacy_names_compatible() {
        let core = mcp_tools(McpProfile::Core).unwrap();
        assert_eq!(core.len(), 10);
        let core_bytes = serde_json::to_vec(&core).unwrap().len();
        eprintln!("WP2_CORE_BYTES={core_bytes}");
        assert!(
            core_bytes <= 7500,
            "core schema bytes {core_bytes} exceeded 7500"
        );
        // project_open.initialize must be collapsed
        let project_open = core
            .iter()
            .find(|t| t.name.as_ref() == "project_open")
            .unwrap();
        let init_schema = &project_open.input_schema["properties"]["initialize"];
        assert_eq!(init_schema["type"], "object");
        assert!(init_schema["properties"].is_null());
        // doc_edit / design_edit core enums must stay intact
        let doc_edit = core.iter().find(|t| t.name.as_ref() == "doc_edit").unwrap();
        assert!(doc_edit.input_schema["properties"]["action"]["enum"].is_array());
        let design_edit = core
            .iter()
            .find(|t| t.name.as_ref() == "design_edit")
            .unwrap();
        assert!(
            design_edit.input_schema["properties"]["change"]["properties"]["action"]["enum"]
                .is_array()
        );
        assert_eq!(
            design_edit.input_schema["properties"]["change"]["required"],
            json!(["action"])
        );
        // 0 dangling $ref across all 42 standard tools
        for tool in tools().unwrap() {
            let schema_val = Value::Object(tool.input_schema.as_ref().clone());
            let refs = schema::schema_references(&schema_val);
            if let Some(defs) = schema_val.get("$defs").and_then(Value::as_object) {
                for r in refs {
                    assert!(defs.contains_key(&r), "dangling $ref {r} in {}", tool.name);
                }
            } else {
                assert!(refs.is_empty(), "dangling $ref {:?} in {}", refs, tool.name);
            }
            for ex in tool_examples(tool.name.as_ref()) {
                let parsed: Request =
                    serde_json::from_value(json!({"tool": tool.name.as_ref(), "arguments": ex}))
                        .unwrap_or_else(|e| panic!("example for {} failed: {e}", tool.name));
                let _ = parsed;
            }
        }
        // All 54 historical tool names must remain accepted
        let legacy_54 = [
            "design_snapshot",
            "design_read",
            "design_edit",
            "design_generation",
            "design_measure",
            "design_requests",
            "runtime_diagnostics",
            "alignment_check",
            "experience_prepare",
            "experience_apply",
            "import_discover",
            "import_prepare",
            "project_promote",
            "project_open",
            "context_search",
            "context_read",
            "method_search",
            "method_read",
            "task_start",
            "task_resume",
            "task_list",
            "task_checkpoint",
            "task_revise",
            "task_status",
            "task_finish",
            "changes_prepare",
            "changes_apply",
            "artifact_register",
            "artifact_check",
            "artifact_status",
            "impact",
            "change_impact",
            "knowledge_health",
            "capability_match",
            "workbench_home",
            "workbench_plugins",
            "workbench_plugin_install",
            "workbench_plugin_set_enabled",
            "workbench_plugin_remove",
            "workbench_plugin_call",
            "workbench_plugin_tools",
            "workbench_plugin_skill_read",
            "workbench_requests",
            "doc_read",
            "doc_edit",
            "doc_compile_contract",
            "workbench_todo_create",
            "workbench_todo_update",
            "workbench_notification_action",
            "workbench_message_add",
            "workbench_protocol",
            "project_adopt_scan",
            "pm_tool_search",
            "pm_tool_call",
        ];
        assert_eq!(legacy_54.len(), 54);
        for name in legacy_54 {
            assert!(is_known_tool(name), "legacy tool {name} not recognized");
        }
        // include_deprecated lists all 18 aliases
        let search = tool_search(&ToolSearchInput {
            names: None,
            query: None,
            category: None,
            include_schema: None,
            include_deprecated: Some(true),
            limit: None,
        })
        .unwrap();
        assert_eq!(search["total_tools"], 42);
        assert_eq!(search["deprecated_aliases"].as_array().unwrap().len(), 18);
    }
}
