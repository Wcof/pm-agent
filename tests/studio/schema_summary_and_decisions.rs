use super::*;

fn v481_collect_dangling_refs(value: &Value, defs: &Value, missing: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(reference) = map.get("$ref").and_then(Value::as_str)
                && let Some(key) = reference.strip_prefix("#/$defs/")
                && defs.get(key).is_none()
            {
                missing.push(reference.to_owned());
            }
            for child in map.values() {
                v481_collect_dangling_refs(child, defs, missing);
            }
        }
        Value::Array(items) => {
            for item in items {
                v481_collect_dangling_refs(item, defs, missing);
            }
        }
        _ => {}
    }
}

#[test]
fn v481_schema_health_is_zero_dangling_zero_enum_damage_and_within_budget() {
    let all = api::tools().unwrap();
    assert_eq!(all.len(), 42);
    let core = api::mcp_tools(api::McpProfile::Core).unwrap();
    assert_eq!(core.len(), 10);
    let all_bytes = serde_json::to_string(&all).unwrap().len();
    let core_bytes = serde_json::to_string(&core).unwrap().len();
    assert!(core_bytes <= 7_500, "core compact JSON {core_bytes}");
    assert!(all_bytes <= 34_000, "full compact JSON {all_bytes}");
    for tools in [&all, &core] {
        for tool in tools {
            let schema = Value::Object(tool.input_schema.as_ref().clone());
            let null = Value::Null;
            let defs = schema.get("$defs").unwrap_or(&null);
            let mut missing = Vec::new();
            v481_collect_dangling_refs(&schema, defs, &mut missing);
            assert!(
                missing.is_empty(),
                "{} has dangling refs: {missing:?}",
                tool.name
            );
        }
    }
    let schema = |name: &str| -> Value {
        Value::Object(
            all.iter()
                .find(|tool| tool.name.as_ref() == name)
                .unwrap()
                .input_schema
                .as_ref()
                .clone(),
        )
    };
    assert_eq!(
        schema("design_generation")["properties"]["phase"]["enum"],
        json!(["begin", "update", "end", "cancel"])
    );
    assert_eq!(
        schema("design_generation")["properties"]["action"]["anyOf"][0]["enum"],
        json!([
            "navigate",
            "inspect",
            "create",
            "edit_text",
            "edit_style",
            "layout",
            "delete",
            "update"
        ])
    );
    assert_eq!(
        schema("artifact_register")["properties"]["input"]["properties"]["kind"]["anyOf"][0]["enum"],
        json!(["document", "prototype", "implementation"])
    );
    assert_eq!(
        schema("change_impact")["$defs"]["ChangeKind"]["enum"],
        json!(["ui_only", "interaction", "logic_data", "new_feature"])
    );
    assert_eq!(
        schema("task_checkpoint")["properties"]["input"]["properties"]["stage"]["enum"],
        json!([
            "context",
            "knowledge",
            "synthesis",
            "delivery",
            "validation",
            "finish"
        ])
    );
    for (name, field, expected) in [
        (
            "doc_read",
            "mode",
            json!([
                "outline", "section", "slice", "features", "flows", "contract", "comments",
                "history"
            ]),
        ),
        (
            "doc_edit",
            "action",
            json!([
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
                "compile_contract"
            ]),
        ),
        (
            "workbench_requests",
            "action",
            json!([
                "list",
                "create",
                "claim",
                "renew",
                "release",
                "force_release",
                "complete",
                "reject",
                "cancel"
            ]),
        ),
        (
            "workbench_requests",
            "kind",
            json!(["workbench", "project", "doc", "canvas"]),
        ),
        (
            "workbench_requests",
            "scope",
            json!(["project", "personal", "all"]),
        ),
        (
            "workbench_requests",
            "status",
            json!(["pending", "claimed", "done", "rejected", "cancelled"]),
        ),
        ("design_edit", "scope", json!(["global", "file"])),
        (
            "pm_tool_search",
            "category",
            json!([
                "all",
                "core",
                "delivery",
                "knowledge",
                "design",
                "workbench"
            ]),
        ),
    ] {
        assert_eq!(
            schema(name)["properties"][field]["enum"],
            expected,
            "{name}.{field}"
        );
    }
    let change = &schema("design_edit")["properties"]["change"];
    assert_eq!(change["type"], "object");
    assert_eq!(change["required"], json!(["action"]));
    assert_eq!(
        change["properties"]["action"]["enum"]
            .as_array()
            .unwrap()
            .len(),
        27
    );
    assert!(change.get("additionalProperties").is_none());
    assert!(
        change["properties"]["action"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "edit")
    );
    let edit = schema("design_edit");
    assert_eq!(edit["properties"]["schema_version"]["default"], 1);
    assert!(
        !edit["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "schema_version")
    );
}

#[test]
fn v481_tool_search_names_returns_full_schema_and_all_examples_deserialize() {
    let project = Project::new();
    let names = [
        "design_edit",
        "doc_edit",
        "design_generation",
        "workbench_requests",
        "change_impact",
        "task_start",
        "task_checkpoint",
        "artifact_register",
        "artifact_check",
        "changes_prepare",
        "doc_read",
    ];
    let result = api::execute(
        project.root(),
        "pm_tool_search",
        json!({"names": names, "include_schema": true}),
    )
    .unwrap();
    assert_eq!(result["matched"], names.len());
    let tools = result["tools"].as_array().unwrap();
    assert_eq!(tools.len(), names.len());
    for name in names {
        let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
        assert!(
            tool["input_schema"].is_object(),
            "missing full schema for {name}"
        );
        let examples = tool["examples"].as_array().unwrap();
        assert!(!examples.is_empty() && examples.len() <= 4);
        for example in examples {
            let parsed = serde_json::from_value::<api::Request>(json!({
                "tool": name,
                "arguments": example
            }))
            .unwrap_or_else(|error| {
                panic!("{name} example does not deserialize: {error}: {example}")
            });
            if name == "design_edit" {
                let request = match parsed {
                    api::Request::DesignEdit(input) => input,
                    _ => unreachable!(),
                };
                let action = request.change["action"].as_str().unwrap();
                assert!(
                    [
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
                        "resolve"
                    ]
                    .contains(&action)
                );
            }
        }
    }
    let task_checkpoint = api::tool_full_schema("task_checkpoint").unwrap();
    assert_eq!(
        task_checkpoint["properties"]["input"]["properties"]["stage"]["enum"],
        json!([
            "context",
            "knowledge",
            "synthesis",
            "delivery",
            "validation",
            "finish"
        ])
    );
    let artifact = api::tool_full_schema("artifact_register").unwrap();
    let cases = &artifact["properties"]["input"]["properties"]["verification_cases"]["items"];
    assert!(
        cases["properties"]["id"].is_object(),
        "verification_cases.items lost its fields"
    );
    assert!(
        artifact["properties"]["input"]["properties"]["business_rules"]["items"]["properties"]
            .is_object()
    );
    assert!(
        artifact["properties"]["input"]["properties"]
            .get("upsert_verification_cases")
            .is_some()
    );
    assert!(
        artifact["properties"]["input"]["properties"]
            .get("remove_verification_case_ids")
            .is_some()
    );
    assert_eq!(api::tool_examples("task_start").len(), 1);
    assert_eq!(
        api::tool_examples("method_search")[0]["include_steps"],
        true
    );
    let mut all_examples = 0;
    for tool in &api::tools().unwrap() {
        let examples = api::tool_examples(tool.name.as_ref());
        if !examples.is_empty() {
            all_examples += examples.len();
            for example in &examples {
                serde_json::from_value::<api::Request>(
                    json!({"tool":tool.name.as_ref(),"arguments":example}),
                )
                .unwrap_or_else(|error| panic!("{} example failed: {error}", tool.name));
            }
            assert!(
                [
                    "design_edit",
                    "doc_edit",
                    "design_generation",
                    "workbench_requests",
                    "change_impact",
                    "task_start",
                    "task_checkpoint",
                    "artifact_register",
                    "artifact_check",
                    "changes_prepare",
                    "doc_read",
                    "workbench_todo",
                    "workbench_inbox",
                    "v1_import",
                    "workbench_plugin_manage",
                    "workbench_plugin_use",
                    "project_adopt_scan",
                    "method_search",
                    "context_search",
                    "context_read",
                    "task_resume",
                    "human_review",
                    "task_list"
                ]
                .contains(&tool.name.as_ref())
            );
        }
    }
    assert!(all_examples >= 10);
    assert_eq!(
        api::execute(
            project.root(),
            "pm_tool_search",
            json!({"names": vec!["x"; 13]})
        )
        .unwrap_err()
        .code,
        "INVALID_INPUT"
    );
}

#[test]
fn v481_errors_guide_one_step_and_design_edit_schema_version_defaults_to_one() {
    let project = Project::new();
    let root = project.root();
    fs::create_dir(root.join("demo")).unwrap();
    let html = "<!doctype html><html><body><h1 id=\"hero\">初始标题</h1></body></html>";
    fs::write(root.join("demo/index.html"), html).unwrap();
    let read = project.call(
        "design_read",
        json!({"directory":"demo","file":"index.html"}),
    );
    let edited = api::execute(
        root,
        "design_edit",
        json!({
            "directory":"demo",
            "revision":read["revision"],
            "fingerprint":read["fingerprint"],
            "change":{"action":"edit","file":"index.html","selector":"#hero","text":"新标题","hash":read["hash"]}
        }),
    )
    .unwrap();
    assert!(edited["hashes"]["index.html"].is_string());
    assert!(
        fs::read_to_string(root.join("demo/index.html"))
            .unwrap()
            .contains("新标题")
    );
    let read2 = project.call(
        "design_read",
        json!({"directory":"demo","file":"index.html"}),
    );
    let invalid = api::execute(
        root,
        "design_edit",
        json!({
            "directory":"demo","scope":"file","file_hashes":{"index.html":read2["hash"]},
            "change":{"action":"definitely-not-a-canvas-action"}
        }),
    )
    .unwrap_err();
    assert_eq!(invalid.code, "INVALID_INPUT");
    assert!(invalid.message.contains("change.action"));
    assert!(
        invalid
            .next_action
            .contains("pm_tool_search(names:[\"design_edit\"], include_schema:true)")
    );
    let invalid_shape = api::execute(
        root,
        "design_edit",
        json!({"directory":"demo","scope":"file","file_hashes":{"index.html":read2["hash"]},"change":"not-an-object"}),
    )
    .unwrap_err();
    assert_eq!(invalid_shape.code, "INVALID_INPUT");

    fs::write(root.join("product/pm/artifacts/doc.md"), "# 文档\n\n正文\n").unwrap();
    let bad_action = api::execute(
        root,
        "doc_edit",
        json!({"path":"product/pm/artifacts/doc.md","action":"not-a-doc-action"}),
    )
    .unwrap_err();
    assert_eq!(bad_action.code, "INVALID_INPUT");
    for action in [
        "replace_section",
        "delete_section",
        "upsert_rule",
        "edit_table_cell",
        "comment_add",
        "undo_group",
        "accept_group",
    ] {
        assert!(
            bad_action.next_action.contains(action),
            "{}",
            bad_action.next_action
        );
    }
    assert!(
        bad_action
            .next_action
            .contains("pm_tool_search(names:[\"doc_edit\"]")
    );
    let serde_error =
        api::execute(root, "doc_read", json!({"path":"x.md","unexpected":1})).unwrap_err();
    assert_eq!(serde_error.code, "INVALID_INPUT");
    assert!(
        serde_error
            .next_action
            .contains("pm_tool_search(names:[\"doc_read\"], include_schema:true)")
    );
}

#[test]
fn v481_project_open_summary_is_compact_readonly_and_scans_docs_prototypes_requests_tasks() {
    let mut project = Project::new();
    let root = project.root();
    fs::create_dir_all(root.join("product/pm/artifacts/proto")).unwrap();
    fs::create_dir_all(root.join("product/pm/artifacts/.evidence")).unwrap();
    fs::write(root.join("product/pm/artifacts/a.md"), "# A\n").unwrap();
    fs::write(
        root.join("product/pm/artifacts/.evidence/hidden.md"),
        "# hidden\n",
    )
    .unwrap();
    fs::write(
        root.join("product/pm/artifacts/proto/index.html"),
        "<h1>原型</h1>",
    )
    .unwrap();
    fs::write(root.join("product/pm/artifacts/proto/canvas.json"), "{}").unwrap();
    project.call(
        "workbench_requests",
        json!({"action":"create","prompt":"请评审"}),
    );
    let mut contract = contract("discuss", "project", "model_first");
    contract["context_refs"] = json!([]);
    project.write(
        "task_start",
        json!({"id":"task-summary","contract":contract}),
    );
    let snapshot = project.call("project_open", json!({}));
    assert!(
        snapshot["config"].is_object()
            && snapshot["root"].is_string()
            && snapshot["revision"].is_string()
    );
    let summary = &snapshot["summary"];
    assert_eq!(summary["docs"], json!(["product/pm/artifacts/a.md"]));
    assert_eq!(
        summary["prototype_dirs"],
        json!(["product/pm/artifacts/proto"])
    );
    assert_eq!(summary["pending_requests"], 1);
    assert_eq!(summary["active_tasks"][0]["id"], "task-summary");
    assert_eq!(summary["active_tasks"][0]["stage"], "knowledge");
    assert_eq!(summary["active_tasks"][0]["change_tier"], "full_delivery");
    assert!(serde_json::to_vec(summary).unwrap().len() < 400);
    assert_eq!(project.revision(), snapshot["revision"].as_str().unwrap());
}

#[test]
fn v481_changes_prepare_auto_apply_is_one_step_and_default_stays_two_step() {
    let project = Project::new();
    let root = project.root();
    let applied = api::execute(
        root,
        "changes_prepare",
        json!({
            "operation_id":"auto-apply",
            "expected_revision":project.revision(),
            "reason":"直接写入知识产物",
            "records":[],
            "artifacts":[{"path":"product/pm/artifacts/auto.md","content":"# Auto\n"}],
            "auto_apply":true
        }),
    )
    .unwrap();
    assert_eq!(applied["applied"], true);
    assert!(applied["receipt"].is_object());
    assert_eq!(applied["revision"], project.revision());
    assert!(root.join("product/pm/artifacts/auto.md").is_file());
    assert!(!root.join(".pm-studio/prepared/auto-apply.json").exists());
    let prepared = api::execute(
        root,
        "changes_prepare",
        json!({
            "operation_id":"manual-2-step",
            "expected_revision":project.revision(),
            "reason":"预览后提交",
            "records":[],
            "artifacts":[{"path":"product/pm/artifacts/manual.md","content":"# Manual\n"}]
        }),
    )
    .unwrap();
    assert!(prepared.get("applied").is_none());
    assert!(!root.join("product/pm/artifacts/manual.md").exists());
    assert!(
        root.join(".pm-studio/prepared/manual-2-step.json")
            .is_file()
    );
    let done = api::execute(
        root,
        "changes_apply",
        json!({"operation_id":"manual-apply","expected_revision":project.revision(),"input":{"id":"manual-2-step"}}),
    )
    .unwrap();
    assert!(done["revision"].is_string());
    assert!(root.join("product/pm/artifacts/manual.md").is_file());
}

#[test]
fn v481_method_read_outline_section_truncates_big_reference_without_changing_digest() {
    let project = Project::new();
    let root = project.root();
    let outline = api::execute(
        root,
        "method_read",
        json!({"id":"prototype-plan","reference":"prototype-templates.md","mode":"outline"}),
    )
    .unwrap();
    assert!(outline["content"].is_null());
    assert!(serde_json::to_string(&outline).unwrap().len() < 1_500);
    assert_eq!(outline["outline_total"], 81);
    let outline2 = outline["outline"].as_array().unwrap();
    assert!(
        outline2
            .iter()
            .any(|entry| entry[1] == "零、Pencil MCP Manifest 模板")
    );
    let section = api::execute(
        root,
        "method_read",
        json!({"id":"prototype-plan","reference":"prototype-templates.md","mode":"section","heading":"零、Pencil MCP Manifest 模板"}),
    )
    .unwrap();
    assert!(
        section["content"]
            .as_str()
            .unwrap()
            .contains("Pencil MCP Manifest")
    );
    assert_eq!(section["heading"], "零、Pencil MCP Manifest 模板");
    assert!(section["line_start"].as_u64().unwrap() <= section["line_end"].as_u64().unwrap());
    let default = api::execute(
        root,
        "method_read",
        json!({"id":"prototype-plan","reference":"prototype-templates.md"}),
    )
    .unwrap();
    assert_eq!(default["truncated"], true);
    assert_eq!(default["total_chars"], 64_250);
    assert_eq!(default["content"].as_str().unwrap().chars().count(), 12_000);
    assert!(default["outline"].is_array());
    let full =
        pm_studio::capabilities::read("prototype-plan", None, Some("prototype-templates.md"))
            .unwrap();
    assert_eq!(default["digest"], full["digest"]);
    assert_eq!(
        default["digest"],
        digest(full["content"].as_str().unwrap().as_bytes())
    );
    let explicit = api::execute(
        root,
        "method_read",
        json!({"id":"prototype-plan","reference":"prototype-templates.md","max_chars":20000}),
    )
    .unwrap();
    assert_eq!(
        explicit["content"].as_str().unwrap().chars().count(),
        20_000
    );
    assert_eq!(explicit["truncated"], true);
    let all = api::execute(
        root,
        "method_read",
        json!({"id":"prototype-plan","reference":"prototype-templates.md","max_chars":100000}),
    )
    .unwrap();
    assert_eq!(all["truncated"], false);
    assert_eq!(all["content"].as_str().unwrap().chars().count(), 64_250);
}

#[test]
fn v481_artifact_register_incremental_cases_keep_unmentioned_and_reject_full_conflict() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "验收规则")],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"# 规格\n\n验收规则"})],
    );
    project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}),
    );
    let before =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    let original = before["verification_cases"].as_array().unwrap().clone();
    assert_eq!(original.len(), 1);
    let mut extra = original[0].clone();
    extra["id"] = json!("case-extra");
    extra["procedure"] = json!("增量新增用例");
    let added = api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"v481-case-add","expected_revision":project.revision(),"input":{"id":"spec","refresh_digests":true,"upsert_verification_cases":[extra]}}),
    )
    .unwrap();
    assert!(added["operation_id"].is_string());
    let after_add =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    let cases = after_add["verification_cases"].as_array().unwrap();
    assert_eq!(cases.len(), original.len() + 1);
    assert!(cases.iter().any(|case| case["id"] == "case-extra"));
    assert!(cases.iter().any(|case| case["id"] == original[0]["id"]));
    let mut replacement = original[0].clone();
    replacement["procedure"] = json!("按 id 覆盖后的说明");
    api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"v481-case-update","expected_revision":project.revision(),"input":{"id":"spec","refresh_digests":true,"upsert_verification_cases":[replacement],"remove_verification_case_ids":["case-extra"]}}),
    )
    .unwrap();
    let after_update =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    let cases = after_update["verification_cases"].as_array().unwrap();
    assert_eq!(cases.len(), original.len());
    assert!(!cases.iter().any(|case| case["id"] == "case-extra"));
    assert!(
        cases.iter().any(
            |case| case["id"] == original[0]["id"] && case["procedure"] == "按 id 覆盖后的说明"
        )
    );
    let conflict = api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"v481-case-conflict","expected_revision":project.revision(),"input":{"id":"spec","refresh_digests":true,"verification_cases":cases,"upsert_verification_cases":[original[0].clone()]}}),
    )
    .unwrap_err();
    assert_eq!(conflict.code, "INVALID_INPUT");
    let no_refresh = api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"v481-case-norefresh","expected_revision":project.revision(),"input":{"id":"spec","upsert_verification_cases":[original[0].clone()]}}),
    )
    .unwrap_err();
    assert_eq!(no_refresh.code, "INVALID_INPUT");
}

#[test]
fn v481_workbench_claim_inlines_handoff_content_with_boundaries_and_symlink_guard() {
    let project = Project::new();
    let root = project.root();
    fs::create_dir_all(root.join(".pm-studio/handoffs")).unwrap();
    let content = "第一行\n第二行\n";
    fs::write(root.join(".pm-studio/handoffs/review-1.md"), content).unwrap();
    let created = project.call(
        "workbench_requests",
        json!({"action":"create","prompt":"处理评审变更篮","target":{"file":".pm-studio/handoffs/review-1.md"}}),
    );
    let id = created["request"]["id"].as_str().unwrap().to_owned();
    let claimed = project.call(
        "workbench_requests",
        json!({"action":"claim","id":id,"actor":"reviewer","run_id":"run-1"}),
    );
    assert_eq!(claimed["handoff_content"], content);
    assert_eq!(claimed["handoff_truncated"], false);

    let long = "测".repeat(6000);
    fs::write(root.join(".pm-studio/handoffs/long.md"), &long).unwrap();
    let created = project.call(
        "workbench_requests",
        json!({"action":"create","prompt":"处理超长变更篮","target":{"file":".pm-studio/handoffs/long.md"}}),
    );
    let id = created["request"]["id"].as_str().unwrap().to_owned();
    let long_claim = project.call(
        "workbench_requests",
        json!({"action":"claim","id":id,"actor":"reviewer","run_id":"run-2"}),
    );
    assert_eq!(long_claim["handoff_truncated"], true);
    let clipped = long_claim["handoff_content"].as_str().unwrap();
    assert!(clipped.len() <= 16 * 1024);
    assert!(clipped.chars().all(|character| character == '测'));
    assert_eq!(clipped.chars().count(), 16_383 / 3);

    #[cfg(unix)]
    {
        fs::write(root.join("outside-secret.md"), "SECRET").unwrap();
        let link = root.join(".pm-studio/handoffs/link.md");
        std::os::unix::fs::symlink(root.join("outside-secret.md"), &link).unwrap();
        let created = project.call(
            "workbench_requests",
            json!({"action":"create","prompt":"链接攻击","target":{"file":".pm-studio/handoffs/link.md"}}),
        );
        let id = created["request"]["id"].as_str().unwrap().to_owned();
        let blocked = project.call(
            "workbench_requests",
            json!({"action":"claim","id":id,"actor":"reviewer","run_id":"run-3"}),
        );
        assert!(blocked.get("handoff_content").is_none());
        assert!(!blocked.to_string().contains("SECRET"));
    }
}

#[test]
fn v49_workbench_claim_canvas_returns_current_file_hash_target_context_and_stale() {
    let project = Project::new();
    let root = project.root();
    let dir = root.join("product/pm/artifacts/proto");
    fs::create_dir_all(&dir).unwrap();
    let html = "<!doctype html><html><body><main><h1 id=\"hero\">创建页标题</h1><p id=\"hint\">等待点选择</p></main></body></html>";
    fs::write(dir.join("page.html"), html).unwrap();
    let snap = project.call(
        "design_snapshot",
        json!({"directory":"product/pm/artifacts/proto"}),
    );
    let board_id = snap["boards"][0]["id"].as_str().unwrap().to_owned();
    let created = project.call(
        "workbench_requests",
        json!({"action":"create","kind":"canvas","prompt":"把标题改短","target":{"directory":"product/pm/artifacts/proto","file":"page.html","board_id":board_id,"selectors":["#hero"]}}),
    );
    let id = created["id"].as_str().unwrap().to_owned();
    let claimed = project.call(
        "workbench_requests",
        json!({"action":"claim","kind":"canvas","id":id,"actor":"agent-a","run_id":"run-1","target":{"file":"page.html"}}),
    );
    assert_eq!(claimed["current_file_hash"], json!(digest(html.as_bytes())));
    assert_eq!(claimed["stale"], json!(false));
    let context = claimed["target_context"].as_str().unwrap();
    assert!(context.len() <= 4096);
    assert!(context.contains("#hero") || context.contains("创建页标题"));
    assert_eq!(claimed["request"]["file"], json!("page.html"));

    let created = project.call(
        "workbench_requests",
        json!({"action":"create","kind":"canvas","prompt":"再次修改","target":{"directory":"product/pm/artifacts/proto","file":"page.html","board_id":board_id,"selectors":["#hero"]}}),
    );
    let id = created["id"].as_str().unwrap().to_owned();
    fs::write(dir.join("page.html"), format!("{html}\n<!-- changed -->")).unwrap();
    let stale = project.call(
        "workbench_requests",
        json!({"action":"claim","kind":"canvas","id":id,"actor":"agent-b","run_id":"run-2","target":{"file":"page.html"}}),
    );
    assert_eq!(stale["stale"], json!(true));
    assert_ne!(stale["current_file_hash"], claimed["current_file_hash"]);
}

#[test]
fn v50_wp1_batch_cli_summary_diffs_and_docs_meta_cover_all_docs() {
    let project = Project::new();
    let root = project.root();
    let artifacts = root.join("product/pm/artifacts");
    fs::create_dir_all(&artifacts).unwrap();
    fs::write(
        artifacts.join("flow.md"),
        "# 流程\n\n```mermaid\nsequenceDiagram\n用户->>系统: 提交\n```\n",
    )
    .unwrap();
    fs::write(
        artifacts.join("prd.md"),
        "# PRD\n\n## [R01] 规则\n- **status**: decided\n- **decision**: 可提交\n",
    )
    .unwrap();

    let summary_output = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args(["--root", root.to_str().unwrap(), "studio-project-summary"])
        .output()
        .unwrap();
    assert!(summary_output.status.success());
    let summary: Value = serde_json::from_slice(&summary_output.stdout).unwrap();
    let mut keys = summary
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    keys.sort();
    assert_eq!(
        keys,
        vec!["cover_candidates", "dataRoot", "status_data", "updated"]
    );
    assert_eq!(summary["dataRoot"], json!("product/pm"));
    assert!(summary["status_data"]["tasks"].is_array());
    assert!(summary["status_data"]["warnings"].is_array());
    assert!(summary["status_data"]["artifacts"].is_array());
    assert!(summary["status_data"].get("docs").is_none());
    assert!(!summary.to_string().contains("可提交"));
    assert!(summary["cover_candidates"].is_array());

    let meta_output = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args(["--root", root.to_str().unwrap(), "studio-docs-meta"])
        .output()
        .unwrap();
    assert!(meta_output.status.success());
    let meta: Value = serde_json::from_slice(&meta_output.stdout).unwrap();
    assert_eq!(
        meta["flows"]["product/pm/artifacts/flow.md"]["diagrams"][0]["diagram_type"],
        "sequence"
    );
    assert!(meta["contracts"]["product/pm/artifacts/prd.md"].is_object());
    assert_eq!(
        meta["flows"]["product/pm/artifacts/prd.md"]["diagrams"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let first = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args(["--root", root.to_str().unwrap(), "studio-doc-diffs"])
        .output()
        .unwrap();
    assert!(first.status.success());
    let first: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first["diffs"].as_array().unwrap().len(), 2);
    assert!(
        first["diffs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["has_diff"] == false)
    );

    fs::write(
        artifacts.join("prd.md"),
        "# PRD\n\n## [R01] 规则\n- **status**: decided\n- **decision**: 可以继续\n",
    )
    .unwrap();
    let second = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args(["--root", root.to_str().unwrap(), "studio-doc-diffs"])
        .output()
        .unwrap();
    assert!(second.status.success());
    let second: Value = serde_json::from_slice(&second.stdout).unwrap();
    assert!(
        second["diffs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["has_diff"] == true)
    );
}

#[test]
fn v50_wp1_project_open_summary_skips_oversized_markdown_scan() {
    let project = Project::new();
    let root = project.root();
    let artifacts = root.join("product/pm/artifacts");
    fs::create_dir_all(&artifacts).unwrap();
    fs::write(
        artifacts.join("small.md"),
        "# 小文档\n\n```mermaid\nflowchart LR\nA-->B\n```\n",
    )
    .unwrap();
    let unit = "# 巨大\n\n```mermaid\nflowchart LR\nA-->B\n```\n";
    let mut huge = String::from(unit);
    while huge.len() <= 512 * 1024 {
        huge.push_str(unit);
    }
    assert!(huge.len() > 512 * 1024);
    fs::write(artifacts.join("huge.md"), &huge).unwrap();

    let snapshot = project.call("project_open", json!({}));
    let summary = &snapshot["summary"];
    assert_eq!(
        summary["flows"]["docs"],
        json!(["product/pm/artifacts/small.md"])
    );
    assert_eq!(summary["flows"]["total_diagrams"], 1);
    assert!(!summary["flows"]["docs"].to_string().contains("huge.md"));
}

#[test]
fn v50_single_canvas_multiple_dirs_diagnostics_and_primary_selection() {
    let project = Project::new();
    let root = project.root();
    let artifacts = root.join("product/pm/artifacts");
    for name in ["canvas-a", "canvas-b"] {
        let dir = artifacts.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("index.html"),
            "<!doctype html><html><body><h1>单画布测试</h1></body></html>",
        )
        .unwrap();
        fs::write(
            dir.join("canvas.json"),
            json!({"version":1,"title":name,"pages":[{"file":"index.html","group":"g"}]})
                .to_string(),
        )
        .unwrap();
    }
    let snapshot = api::execute(
        root,
        "design_snapshot",
        json!({"directory":"product/pm/artifacts/canvas-a"}),
    )
    .unwrap();
    let snapshot_warnings = snapshot["warnings"].as_array().unwrap();
    assert!(snapshot_warnings.iter().any(|item| {
        item.as_str()
            .unwrap_or("")
            .starts_with("MULTIPLE_CANVAS_DIRS:")
    }));
    assert!(snapshot_warnings[0].as_str().unwrap().contains("canvas-b"));

    let summary = project.call("project_open", json!({}))["summary"].clone();
    assert_eq!(
        summary["primary_prototype_dir"],
        "product/pm/artifacts/canvas-a"
    );
    assert!(summary["warnings"].as_array().unwrap().iter().any(|item| {
        item.as_str()
            .unwrap_or("")
            .starts_with("MULTIPLE_CANVAS_DIRS:")
    }));

    let config_path = root.join(".pm-studio/project.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&config_path).unwrap()).unwrap();
    config["primary_prototype_dir"] = json!("product/pm/artifacts/canvas-b");
    fs::write(&config_path, serde_json::to_vec(&config).unwrap()).unwrap();
    let configured = project.call("project_open", json!({}))["summary"].clone();
    assert_eq!(
        configured["primary_prototype_dir"],
        "product/pm/artifacts/canvas-b"
    );
}

#[test]
fn v51_decision_card_levels_validation_matrix() {
    let mut project = Project::new();
    project.changes(
        vec![source(
            "dec-user",
            "user_statement",
            "用户确认可以调整筛选条",
        )],
        vec![],
    );
    fn submit(
        project: &Project,
        records: Vec<Value>,
    ) -> Result<Value, pm_studio::contracts::StudioError> {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
        api::execute(
            project.root(),
            "changes_prepare",
            json!({
                "operation_id": format!("v51-matrix-{}", SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)),
                "expected_revision": project.revision(),
                "reason": "v5.1 决策卡校验矩阵",
                "records": records,
                "artifacts": []
            }),
        )
    }
    let code = |result: Result<Value, pm_studio::contracts::StudioError>| -> String {
        match result {
            Ok(_) => "OK".into(),
            Err(error) => error.code,
        }
    };

    // L3 漏 blocking:true
    let mut bad = v51_decision_card_record("v51-l3-blocking", "L3");
    bad["decision_card"]["blocking"] = json!(false);
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L3 填 proceeded_with
    let mut bad = v51_decision_card_record("v51-l3-proceeded", "L3");
    bad["decision_card"]["proceeded_with"] = json!("A");
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L2 缺 recommended
    let mut bad = v51_decision_card_record("v51-l2-recommended", "L2");
    bad["decision_card"]
        .as_object_mut()
        .unwrap()
        .remove("recommended");
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L2 缺 proceeded_with
    let mut bad = v51_decision_card_record("v51-l2-proceeded", "L2");
    bad["decision_card"]
        .as_object_mut()
        .unwrap()
        .remove("proceeded_with");
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L2 选项不足 2 个
    let mut bad = v51_decision_card_record("v51-l2-options", "L2");
    bad["decision_card"]["options"] = json!([{"id": "A", "label": "只有一项"}]);
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L1 blocking:true 不合法
    let mut bad = v51_decision_card_record("v51-l1-blocking", "L1");
    bad["decision_card"]["blocking"] = json!(true);
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L2 状态不能是 answered（AI 写）
    let mut bad = v51_decision_card_record("v51-l2-answered", "L2");
    bad["decision_card"]["status"] = json!("answered");
    assert_eq!(
        code(submit(&project, vec![bad])),
        "DECISION_ANSWER_REQUIRES_HUMAN"
    );
    // L2 写 answered_by human
    let mut bad = v51_decision_card_record("v51-l2-human", "L2");
    bad["decision_card"]["answered_by"] = json!("human");
    assert_eq!(
        code(submit(&project, vec![bad])),
        "DECISION_ANSWER_REQUIRES_HUMAN"
    );

    // L1 合法：status logged 且 RecordStatus::Proposed 通过
    let mut ok = v51_decision_card_record("v51-l1-ok", "L1");
    ok["decision_card"]["status"] = json!("logged");
    let prepared = submit(&project, vec![ok]).unwrap();
    let prepared_id = prepared["operation_id"].as_str().unwrap().to_string();
    project.write("changes_apply", json!({"id": prepared_id}));
    let stored = project.call("context_read", json!({"id": "v51-l1-ok"}));
    assert_eq!(stored["record"]["status"], "proposed");
    assert_eq!(stored["record"]["decision_card"]["level"], "L1");
    assert_eq!(stored["record"]["decision_card"]["status"], "logged");

    // L3 合法通过
    let ok = v51_decision_card_record("v51-l3-ok", "L3");
    assert_eq!(code(submit(&project, vec![ok])), "OK");

    // 老项目无 decision_card：正常解析且不写空字段，旧正文门禁仍有效
    let mut legacy = source("v51-legacy", "model_inference", "旧 decision-card 正文");
    legacy["template"] = json!("decision-card");
    legacy["status"] = json!("proposed");
    legacy["body"] = json!("## 可选方案\n- 方案 A：只有一个方案\n");
    assert_eq!(
        code(submit(&project, vec![legacy])),
        "TEMPLATE_STRUCTURE_INVALID"
    );
    let plain = source("v51-plain", "model_inference", "普通观察");
    let prepared = submit(&project, vec![plain]).unwrap();
    let prepared_id = prepared["operation_id"].as_str().unwrap().to_string();
    project.write("changes_apply", json!({"id": prepared_id}));
    let stored = project.call("context_read", json!({"id": "v51-plain"}));
    assert!(stored["record"].get("decision_card").is_none());
    let raw = fs::read_to_string(project.root().join("product/pm/sources/v51-plain.md")).unwrap();
    assert!(!raw.contains("decision_card"));
}

#[test]
fn v51_decision_human_answer_divergence_and_summary() {
    let mut project = Project::new();
    let records = vec![
        v51_decision_card_record("v51-l2-a", "L2"),
        v51_decision_card_record("v51-l2-b", "L2"),
        v51_decision_card_record("v51-l3-a", "L3"),
        v51_decision_card_record("v51-l1-a", "L1"),
    ];
    project.changes(records, vec![]);

    let summary = project.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert_eq!(summary["open_l3"], 1);
    assert_eq!(summary["open_l2"], 2);
    assert_eq!(summary["logged_l1"], 1);
    assert_eq!(summary["answered"], 0);
    assert_eq!(summary["diverged"], 0);
    let items = summary["items"].as_array().unwrap();
    assert_eq!(items[0]["id"], "v51-l3-a");
    assert_eq!(items[0]["level"], "L3");
    assert_eq!(items[0]["blocking"], true);
    assert_eq!(items[0]["proceeded_with"], Value::Null);
    assert_eq!(
        items[0]["impact_scope"]["rules"],
        json!(["R12"])
            .as_array()
            .map(|_| Value::Null)
            .unwrap_or(Value::Null)
    );
    // 排序：L3 open → L2 open → L1 logged
    assert!(
        items
            .iter()
            .position(|item| item["id"] == "v51-l3-a")
            .unwrap()
            < items
                .iter()
                .position(|item| item["id"] == "v51-l2-a")
                .unwrap()
    );
    assert!(
        items
            .iter()
            .position(|item| item["id"] == "v51-l2-a")
            .unwrap()
            < items
                .iter()
                .position(|item| item["id"] == "v51-l1-a")
                .unwrap()
    );

    // L2 选推荐项：diverged=false
    let chosen = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v51-l2-a",
        "answer",
        Some("A"),
        None,
    )
    .unwrap();
    assert_eq!(chosen["diverged_from_proceeded"], false);
    assert_eq!(chosen["decision_card"]["status"], "answered");
    assert_eq!(chosen["decision_card"]["answered_by"], "human");
    assert_eq!(chosen["status"], "accepted");
    assert!(chosen["decision_card"]["answered_at"].is_number());

    // L2 改选：diverged=true
    let diverged = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v51-l2-b",
        "answer",
        Some("B"),
        Some("按创建日更好对账"),
    )
    .unwrap();
    assert_eq!(diverged["diverged_from_proceeded"], true);
    // 自定义方案缺 rationale 拒绝
    let error = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v51-l3-a",
        "answer",
        Some("custom"),
        None,
    )
    .unwrap_err();
    assert_eq!(error.code, "INVALID_INPUT");
    // 不在选项中的 answer 拒绝
    let error = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v51-l3-a",
        "answer",
        Some("ZZ"),
        None,
    )
    .unwrap_err();
    assert_eq!(error.code, "INVALID_INPUT");

    let summary = project.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert_eq!(summary["answered"], 2);
    assert_eq!(summary["diverged"], 1);
    assert_eq!(summary["open_l2"], 0);
    assert_eq!(summary["pending_apply"], 1);
    let items = summary["items"].as_array().unwrap();
    // v5.2 R3：pending_apply 优先（L2 改选待处理）→ 再 open L3
    assert_eq!(items[0]["id"], "v51-l2-b");
    assert_eq!(items[0]["needs_apply"], true);
    assert_eq!(items[0]["diverged_from_proceeded"], true);
    assert_eq!(items[1]["id"], "v51-l3-a");
    assert_eq!(items[1]["needs_apply"], false);

    // 已有人类作答的卡：Agent 改 answer 或 question → DECISION_ANSWER_REQUIRES_HUMAN
    let stored = project.call("context_read", json!({"id": "v51-l2-a"}))["record"].clone();
    let mut tampered = stored.clone();
    tampered["decision_card"]["answer"] = json!("B");
    let error = api::execute(project.root(), "changes_prepare", json!({
        "operation_id": "v51-tamper-answer", "expected_revision": project.revision(), "reason": "篡改",
        "records": [tampered], "artifacts": []
    })).unwrap_err();
    assert_eq!(error.code, "DECISION_ANSWER_REQUIRES_HUMAN");
    let mut tampered = stored.clone();
    tampered["decision_card"]["question"] = json!("换一个问题？");
    let error = api::execute(project.root(), "changes_prepare", json!({
        "operation_id": "v51-tamper-question", "expected_revision": project.revision(), "reason": "篡改",
        "records": [tampered], "artifacts": []
    })).unwrap_err();
    assert_eq!(error.code, "DECISION_ANSWER_REQUIRES_HUMAN");
    // 原样重保存放行
    api::execute(project.root(), "changes_prepare", json!({
        "operation_id": "v51-keep-answer", "expected_revision": project.revision(), "reason": "原样",
        "records": [stored.clone()], "artifacts": []
    })).unwrap();
    // 标记 superseded 且答案不变放行
    let mut superseded = stored.clone();
    superseded["decision_card"]["status"] = json!("superseded");
    api::execute(project.root(), "changes_prepare", json!({
        "operation_id": "v51-supersede-answer", "expected_revision": project.revision(), "reason": "归档",
        "records": [superseded], "artifacts": []
    })).unwrap();
}

#[test]
fn v51_decision_budget_and_examples() {
    let all = api::tools().unwrap();
    let core = api::mcp_tools(api::McpProfile::Core).unwrap();
    assert_eq!(all.len(), 42);
    assert_eq!(core.len(), 10);
    let all_bytes = serde_json::to_string(&all).unwrap().len();
    let core_bytes = serde_json::to_string(&core).unwrap().len();
    eprintln!("V51_BUDGET core={core_bytes} all={all_bytes}");
    assert!(core_bytes <= 7_500, "core compact JSON {core_bytes}");
    assert!(all_bytes <= 34_000, "full compact JSON {all_bytes}");
    assert_eq!(api::tool_examples("changes_prepare").len(), 2);
    let example = &api::tool_examples("changes_prepare")[1];
    assert!(example["records"][0]["decision_card"]["level"] == "L2");
    assert_eq!(example["records"][0]["source_refs"], json!([]));
    let parsed: pm_studio::api::Request =
        serde_json::from_value(json!({"tool": "changes_prepare", "arguments": example})).unwrap();
    let _ = parsed;
    let root = env!("CARGO_MANIFEST_DIR");
    let skill = fs::read(format!("{root}/.agents/skills/pm-studio/SKILL.md")).unwrap();
    let workflow = fs::read(format!(
        "{root}/.agents/skills/pm-studio/references/workflow.md"
    ))
    .unwrap();
    eprintln!(
        "V51_SKILL_BYTES {} + {} = {}",
        skill.len(),
        workflow.len(),
        skill.len() + workflow.len()
    );
    assert!(skill.len() + workflow.len() <= 15_000);
    let autopilot = fs::read_to_string(format!(
        "{root}/.agents/skills/pm-studio/references/autopilot.md"
    ))
    .unwrap();
    assert!(autopilot.contains("阻塞停靠") && autopilot.contains("decision_card"));
    assert!(!autopilot.contains("src-user"));
    let setup =
        fs::read_to_string(format!("{root}/.agents/skills/pm-studio/scripts/setup.mjs")).unwrap();
    assert!(setup.contains("references/autopilot.md"));
    assert!(setup.contains("references/ingest.md"));
    let ingest = fs::read_to_string(format!(
        "{root}/.agents/skills/pm-studio/references/ingest.md"
    ))
    .unwrap();
    for needle in [
        "user_statement",
        "external_observation",
        "model_inference",
        "access_status",
    ] {
        assert!(ingest.contains(needle), "ingest.md 缺 {needle}");
    }
}

#[test]
fn v51_decision_accept_fallback_prefers_recommended_then_proceeded_with() {
    let mut project = Project::new();
    let mut record = v51_decision_card_record("v51-accept-fallback", "L1");
    {
        let card = record["decision_card"].as_object_mut().unwrap();
        card.remove("recommended");
        card.insert(
            "options".into(),
            json!([{"id": "A", "label": "顶部"}, {"id": "B", "label": "底部"}]),
        );
        card.insert("proceeded_with".into(), json!("B"));
    }
    project.changes(vec![record], vec![]);
    let result =
        pm_studio::memory::record_decide(project.root(), "v51-accept-fallback", "accept", None)
            .unwrap();
    assert_eq!(result["decision_card"]["answer"], "B");

    let mut fallback = v51_decision_card_record("v51-accept-fallback-2", "L1");
    {
        let card = fallback["decision_card"].as_object_mut().unwrap();
        card.remove("recommended");
        card.insert("options".into(), json!([]));
        card.insert("proceeded_with".into(), Value::Null);
    }
    project.changes(vec![fallback], vec![]);
    let result =
        pm_studio::memory::record_decide(project.root(), "v51-accept-fallback-2", "accept", None)
            .unwrap();
    assert_eq!(result["decision_card"]["answer"], "accept");
    assert_eq!(result["decision_card"]["status"], "answered");
}
