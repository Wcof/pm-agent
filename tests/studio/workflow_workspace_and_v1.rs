use super::*;

#[test]
fn eight_task_contracts_complete_through_public_api() {
    for interaction in ["discuss", "deliver"] {
        for scope in ["demo", "project"] {
            for strategy in ["model_first", "search_first"] {
                let mut project = Project::with_mode(scope);
                project.changes(
                    vec![
                        source("user", "user_statement", "商城退货期限 15 天"),
                        source("model", "model_inference", "商城售后模型与异常"),
                    ],
                    vec![],
                );
                project.write(
                    "task_start",
                    json!({"id":"task","contract":contract(interaction,scope,strategy)}),
                );
                assert_eq!(project.task()["stage"], "knowledge");
                project.checkpoint("knowledge", result());
                let mut synthesis = result();
                synthesis["assessment"] = assessment();
                synthesis["acceptance"] =
                    json!([{"criterion":"明确退货规则","evidence_refs":["user"]}]);
                project.checkpoint("synthesis", synthesis);
                if interaction == "deliver" {
                    project.changes(vec![],vec![json!({"path":"product/pm/artifacts/spec.md","content":"# 售后规则\n签收后 15 天内申请退货。"})]);
                    project.write("artifact_register",json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user","model"],"checks":[]}));
                    project.checkpoint("delivery", result());
                    assert!(
                        !project.call("artifact_status", json!({"id":"spec"}))["passed"]
                            .as_bool()
                            .unwrap()
                    );
                    project.review_document("spec");
                    project.checkpoint("validation", result());
                }
                project.write(
                    "task_finish",
                    json!({"id":"task","task_revision":project.task()["revision"]}),
                );
                assert_eq!(project.task()["status"], "completed");
                assert!(project.root().join("product/pm/handoffs/task.md").is_file());
                let resume = || project.call("task_resume", json!({"id":"task"}));
                let finished = resume();
                assert_eq!(finished["completion_issues"], json!([]));
                if interaction == "deliver" {
                    assert_eq!(finished["delivery_status"]["spec"]["state"], "verified");
                    assert_eq!(finished["unverified_artifacts"], json!([]));
                    let path = finished["delivery_status"]["spec"]["rule_contract"]
                        .as_str()
                        .unwrap();
                    assert_eq!(finished["rule_consumers"][path], json!(["spec"]));
                    let evidence = project
                        .root()
                        .join("product/pm/artifacts/spec-business_review.log");
                    let original = fs::read(&evidence).unwrap();
                    fs::write(&evidence, "{}").unwrap();
                    let revision = project.revision();
                    let stale = resume();
                    assert_eq!(stale["delivery_status"]["spec"]["state"], "pending");
                    assert_eq!(stale["unverified_artifacts"], json!(["spec"]));
                    assert!(
                        stale["completion_issues"]
                            .to_string()
                            .contains("DELIVERY_INCOMPLETE")
                    );
                    assert_eq!(stale["task"], finished["task"]);
                    assert_eq!(stale["next_action"]["stale"], true);
                    assert_eq!(stale["next_action"]["terminal"], true);
                    assert!(!stale["next_action"].to_string().contains("task_revise"));
                    assert_eq!(project.revision(), revision);
                    fs::write(&evidence, original).unwrap();
                    assert_eq!(resume()["completion_issues"], json!([]));
                    assert!(!finished["next_action"].to_string().contains("task_finish"));
                    // 同名产物可被其它任务重新登记，须按原任务的验收条款复核。
                    project.write("artifact_register",json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user","model"],"checks":[],"verification_cases":[{"id":"document-text","check":"business_review","procedure":"核对全文","expected":"# 售后规则\n签收后 15 天内申请退货。","covers":[]}]}));
                    project.review_document("spec");
                    assert_eq!(
                        project.call("artifact_status", json!({"id":"spec"}))["passed"],
                        true
                    );
                    let replaced = project.call("task_resume", json!({"id":"task"}));
                    assert!(
                        replaced["completion_issues"]
                            .to_string()
                            .contains("ACCEPTANCE_UNTESTED")
                    );
                }
            }
        }
    }
}

#[test]
fn retries_are_idempotent_and_conflicting_reuse_fails() {
    let mut project = Project::new();
    project.changes(vec![source("user", "user_statement", "商城")], vec![]);
    let request = json!({"operation_id":"start","expected_revision":project.revision(),"input":{"id":"task","contract":contract("discuss","project","model_first")}});
    let first = project.call("task_start", request.clone());
    assert_eq!(first, project.call("task_start", request.clone()));
    let mut changed = request;
    changed["input"]["contract"]["goal"] = json!("新目标");
    assert_eq!(
        api::execute(project.root(), "task_start", changed)
            .unwrap_err()
            .code,
        "OPERATION_CONFLICT"
    );
}

#[test]
fn stale_inputs_block_progress_and_revise_rebuilds_context() {
    let mut project = Project::new();
    project.changes(
        vec![
            source("user", "user_statement", "商城"),
            source("model", "model_inference", "商城规则"),
        ],
        vec![],
    );
    project.write(
        "task_start",
        json!({"id":"task","contract":contract("discuss","project","model_first")}),
    );
    let path = project.root().join("product/pm/sources/user.md");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(path, format!("{text}\n新增规则")).unwrap();
    let request = json!({"operation_id":"stale","expected_revision":project.revision(),"input":{"id":"task","task_revision":1,"stage":"knowledge","result":result()}});
    assert_eq!(
        api::execute(project.root(), "task_checkpoint", request)
            .unwrap_err()
            .code,
        "STALE_INPUT"
    );
    project.write("task_revise",json!({"id":"task","task_revision":1,"contract":contract("discuss","project","model_first")}));
    assert!(project.task()["inputs"].as_object().unwrap().is_empty());
    project.checkpoint("context", result());
    assert!(project.task()["inputs"]["user"].is_string());
    project.checkpoint("knowledge", result());
    let path = project.root().join("product/pm/sources/user.md");
    let original = fs::read_to_string(&path).unwrap();
    fs::write(path, format!("{original}\n再次变更")).unwrap();
    assert_eq!(
        project.call("task_resume", json!({"id":"task"}))["invalidated_inputs"],
        json!(["user"])
    );
}

#[test]
fn revision_rejects_broken_references_before_writing() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "已给定的约束")],
        vec![],
    );
    let original = contract("discuss", "project", "model_first");
    project.write("task_start", json!({"id":"task","contract":original}));
    let mut child = original.clone();
    child["parent_id"] = json!("task");
    project.write("task_start", json!({"id":"child","contract":child}));
    let revision = project.revision();
    for (index, field, value) in [
        (0, "parent_id", json!("task")),
        (1, "parent_id", json!("absent")),
        (2, "context_refs", json!(["absent"])),
        (3, "parent_id", json!("child")),
    ] {
        let mut invalid = original.clone();
        invalid[field] = value;
        let response = api::execute(
            project.root(),
            "task_revise",
            json!({"operation_id":format!("bad-revision-{index}"),"expected_revision":revision,"input":{"id":"task","task_revision":1,"contract":invalid}}),
        );
        assert!(response.is_err(), "{field}");
        assert_eq!(project.revision(), revision);
    }
}

#[test]
fn invalid_inputs_cannot_write_internal_state_or_escape_root() {
    let project = Project::new();
    for path in [
        "../outside.md",
        "product/pm/artifacts/../../../../outside.md",
        ".pm-studio/runs/fake.json",
        "product/pm/artifacts/.pm-studio-write-hidden",
        "product/pm/artifacts/rooms/.cache/partial.json",
        "product/pm/artifacts/rooms/assets/node_modules/ignored.js",
    ] {
        let request = json!({"operation_id":"invalid","expected_revision":project.revision(),"reason":"test","records":[],"artifacts":[{"path":path,"content":"bad"}]});
        assert_eq!(
            api::execute(project.root(), "changes_prepare", request)
                .unwrap_err()
                .code,
            "PATH_REJECTED"
        );
    }
    assert_eq!(
        api::execute(project.root(), "project_open", json!({"unexpected":true}))
            .unwrap_err()
            .code,
        "INVALID_INPUT"
    );
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(
            outside.path(),
            project.root().join("product/pm/artifacts/link"),
        )
        .unwrap();
        assert_eq!(
            api::execute(project.root(), "project_open", json!({}))
                .unwrap_err()
                .code,
            "PATH_REJECTED"
        );
    }
}

#[test]
fn supersession_invalidates_transitive_artifacts_and_preserves_history() {
    let mut project = Project::new();
    project.changes(
        vec![
            source("user", "user_statement", "商城"),
            decision("old", None),
        ],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"商城规则"})],
    );
    project.write("artifact_register",json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["old"],"checks":[]}));
    project.review_document("spec");
    assert_eq!(
        project.call("artifact_status", json!({"id":"spec"}))["passed"],
        true
    );
    project.changes(vec![decision("new", Some("old"))], vec![]);
    assert_eq!(
        project.call("context_read", json!({"id":"old"}))["record"]["status"],
        "superseded"
    );
    assert_eq!(
        project.call("artifact_status", json!({"id":"spec"}))["passed"],
        false
    );
    assert_eq!(
        project.call("impact", json!({"changed":["old"]}))["artifacts"],
        json!(["spec"])
    );
}

#[test]
fn workspace_lock_and_prepared_revision_protect_concurrent_writes() {
    let project = Project::new();
    let lock = Workspace::open(project.root()).unwrap();
    assert_eq!(
        Workspace::open(project.root()).err().unwrap().code,
        "WORKSPACE_BUSY"
    );
    drop(lock);
    project.call("changes_prepare",json!({"operation_id":"preview","expected_revision":project.revision(),"reason":"test","records":[],"artifacts":[{"path":"product/pm/artifacts/test.md","content":"first"}]}));
    fs::write(
        project.root().join("product/pm/artifacts/external.md"),
        "external edit",
    )
    .unwrap();
    let request = json!({"operation_id":"apply","expected_revision":project.revision(),"input":{"id":"preview"}});
    assert_eq!(
        api::execute(project.root(), "changes_apply", request)
            .unwrap_err()
            .code,
        "REVISION_CONFLICT"
    );
    assert!(!project.root().join("product/pm/artifacts/test.md").exists());
}

#[test]
fn concurrent_readonly_opens_share_the_lock_without_blocking_each_other() {
    let project = Project::new();
    let expected = project.revision();
    let first = Workspace::open_readonly(project.root()).unwrap();
    let revisions = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..2)
            .map(|_| {
                scope.spawn(|| {
                    let workspace = Workspace::open_readonly(project.root()).unwrap();
                    workspace.snapshot().unwrap().revision
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(revisions, vec![expected.clone(), expected]);
    assert!(first.snapshot().unwrap().revision == revisions[0]);
}

#[test]
fn waiting_readonly_open_succeeds_when_exclusive_writer_releases_within_retry_budget() {
    let project = Project::new();
    let lock = Workspace::open(project.root()).unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let handle = {
        let barrier = barrier.clone();
        let root = project.root().to_path_buf();
        std::thread::spawn(move || {
            barrier.wait();
            let begin = std::time::Instant::now();
            let workspace = Workspace::open_readonly(&root).unwrap();
            (begin.elapsed(), workspace.snapshot().unwrap().revision)
        })
    };
    barrier.wait();
    std::thread::sleep(Duration::from_millis(150));
    drop(lock);
    let (elapsed, _) = handle.join().unwrap();
    assert!(elapsed < Duration::from_millis(400), "waited {elapsed:?}");
}

#[test]
fn long_held_exclusive_writer_still_returns_workspace_busy_after_bounded_retry() {
    let project = Project::new();
    let lock = Workspace::open(project.root()).unwrap();
    let begin = std::time::Instant::now();
    let error = Workspace::open_readonly(project.root()).err().unwrap();
    assert_eq!(error.code, "WORKSPACE_BUSY");
    let elapsed = begin.elapsed();
    assert!(elapsed >= Duration::from_millis(1900), "waited {elapsed:?}");
    assert!(elapsed < Duration::from_millis(3500), "waited {elapsed:?}");
    drop(lock);
    assert!(Workspace::open_readonly(project.root()).is_ok());
}

#[test]
fn incomplete_transaction_recovers_and_external_conflict_is_preserved() {
    for conflict in [false, true] {
        let project = Project::new();
        let request = json!({"operation_id":"crash","expected_revision":project.revision(),"reason":"interrupted write","changes":[{"path":"product/pm/artifacts/a.md","content":"new a"},{"path":"product/pm/artifacts/b.md","content":"new b"}]});
        fs::write(project.root().join(".pm-studio/transactions/crash.json"),serde_json::to_vec(&json!({"request":request,"request_digest":digest(&serde_json::to_vec(&request).unwrap()),"before":{"product/pm/artifacts/a.md":null,"product/pm/artifacts/b.md":null},"receipt":null})).unwrap()).unwrap();
        fs::write(
            project.root().join("product/pm/artifacts/a.md"),
            if conflict { "external" } else { "new a" },
        )
        .unwrap();
        // Reading an interrupted transaction must never replay either file.
        assert_eq!(
            Workspace::open_readonly(project.root()).err().unwrap().code,
            "RECOVERY_REQUIRED"
        );
        assert_eq!(
            api::execute(project.root(), "project_open", json!({}))
                .unwrap_err()
                .code,
            "RECOVERY_REQUIRED"
        );
        assert!(!project.root().join("product/pm/artifacts/b.md").exists());
        if conflict {
            assert_eq!(
                Workspace::open(project.root()).err().unwrap().code,
                "RECOVERY_CONFLICT"
            );
            assert_eq!(
                fs::read_to_string(project.root().join("product/pm/artifacts/a.md")).unwrap(),
                "external"
            );
            assert!(!project.root().join("product/pm/artifacts/b.md").exists());
        } else {
            let workspace = Workspace::open(project.root()).unwrap();
            assert_eq!(
                workspace.read("product/pm/artifacts/b.md").unwrap(),
                "new b"
            );
            assert_eq!(workspace.receipt("crash").unwrap().paths.len(), 2);
        }
    }
}

#[test]
fn cli_and_real_stdio_mcp_share_schemas_and_errors() {
    let directory = tempfile::tempdir().unwrap();
    let binary = env!("CARGO_BIN_EXE_pm-studio");
    let output = Command::new(binary).args(["--version"]).output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        format!("pm-studio {}", env!("CARGO_PKG_VERSION"))
    );
    let mut child = Command::new(binary)
        .args(["--root", directory.path().to_str().unwrap(), "serve"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if sender.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    writeln!(input,"{}",json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"studio-test","version":"1"}}})).unwrap();
    let initialize: Value =
        serde_json::from_str(&receiver.recv_timeout(Duration::from_secs(10)).unwrap()).unwrap();
    assert_eq!(initialize["result"]["serverInfo"]["name"], "pm-studio");
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}})
    )
    .unwrap();
    let listed: Value =
        serde_json::from_str(&receiver.recv_timeout(Duration::from_secs(10)).unwrap()).unwrap();
    let listed_tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(listed_tools.len(), 10, "默认 MCP 只直出 10 个核心工具");
    assert_eq!(
        listed_tools.len(),
        api::mcp_tools(api::McpProfile::Core).unwrap().len()
    );
    for name in ["pm_tool_search", "method_search"] {
        assert!(listed_tools.iter().any(|tool| tool["name"] == name));
    }
    assert!(
        !listed_tools
            .iter()
            .any(|tool| tool["name"] == "workbench_requests")
    );
    writeln!(input,"{}",json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"method_search","arguments":{"query":"商城需求","limit":5}}})).unwrap();
    let response: Value =
        serde_json::from_str(&receiver.recv_timeout(Duration::from_secs(10)).unwrap()).unwrap();
    assert_ne!(response["result"]["isError"], true);
    writeln!(input,"{}",json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"task_finish","arguments":{"invalid":true}}})).unwrap();
    let response: Value =
        serde_json::from_str(&receiver.recv_timeout(Duration::from_secs(10)).unwrap()).unwrap();
    assert_eq!(response["result"]["isError"], true);
    let root = directory.path();
    fs::create_dir(root.join("demo")).unwrap();
    fs::write(root.join("demo/index.html"), "<title>商品商城</title>").unwrap();
    let arguments = json!({"directory":"demo"});
    writeln!(input,"{}",json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"design_snapshot","arguments":arguments}})).unwrap();
    let response: Value =
        serde_json::from_str(&receiver.recv_timeout(Duration::from_secs(10)).unwrap()).unwrap();
    let reply: Value =
        serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let cli = Command::new(binary)
        .arg("--root")
        .arg(root)
        .args(["call", "design_snapshot", "--input", &arguments.to_string()])
        .output()
        .unwrap();
    assert!(cli.status.success());
    assert_eq!(reply, serde_json::from_slice::<Value>(&cli.stdout).unwrap());
    assert_eq!(reply["boards"][0]["title"], "商品商城");
    assert!(!root.join(".pm-studio/canvas").exists());
    for path in [
        "/",
        "../demo",
        "demo/..",
        ".pm-studio",
        "node_modules",
        "demo/index.html",
    ] {
        assert_eq!(
            api::execute(root, "design_snapshot", json!({"directory":path}))
                .unwrap_err()
                .code,
            "PATH_REJECTED"
        );
    }
    fs::write(root.join("demo/canvas.json"), r#"{"version":2}"#).unwrap();
    assert_eq!(
        api::execute(root, "design_snapshot", arguments)
            .unwrap_err()
            .code,
        "DESIGN_UNAVAILABLE"
    );
    let mut task_contract = contract("discuss", "project", "model_first");
    task_contract["context_refs"] = json!([]);
    let mut revision = Value::Null;
    for (id, name, mut arguments) in [
        (
            5,
            "project_open",
            json!({"initialize": {"schema_version": 1, "id": "mcp", "name": "MCP 写任务", "mode": "project", "data_root": "pm", "personal_roots": []}}),
        ),
        (
            6,
            "task_start",
            json!({"operation_id": "mcp-start", "expected_revision": "", "input": {"id": "mcp-task", "contract": task_contract}}),
        ),
        (7, "task_resume", json!({"id": "mcp-task"})),
    ] {
        if name == "task_start" {
            arguments["expected_revision"] = revision.clone();
        }
        writeln!(input, "{}", json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": arguments}})).unwrap();
        let response: Value =
            serde_json::from_str(&receiver.recv_timeout(Duration::from_secs(10)).unwrap()).unwrap();
        assert_ne!(response["result"]["isError"], true, "{response}");
        let body: Value =
            serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        if name == "project_open" {
            revision = body["revision"].clone();
        }
        if name == "task_resume" {
            assert_eq!(body["task"]["status"], "running");
            assert_eq!(body["task"]["contract"]["goal"], "商城退货规则");
        }
    }
    writeln!(input,"{}",json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"method_read","arguments":{"id":"prototype-plan","reference":"design-reuse.md","_trace":{"task_id":"mcp-task","run_id":"mcp-run"}}}})).unwrap();
    let response: Value =
        serde_json::from_str(&receiver.recv_timeout(Duration::from_secs(10)).unwrap()).unwrap();
    assert_ne!(response["result"]["isError"], true);
    writeln!(input,"{}",json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"runtime_diagnostics","arguments":{"task_id":"mcp-task","run_id":"mcp-run"}}})).unwrap();
    let response: Value =
        serde_json::from_str(&receiver.recv_timeout(Duration::from_secs(10)).unwrap()).unwrap();
    assert_ne!(response["result"]["isError"], true);
    let body: Value =
        serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["counts"]["usage:mcp:success"], 1);
    assert_eq!(
        body["runs"]["mcp-task:mcp-run:usage"]["methods"],
        json!(["prototype-plan:design-reuse.md"])
    );
    drop(input);
    child.wait().unwrap();
    let observed = pm_studio::observability::diagnostics(directory.path()).unwrap();
    assert_eq!(observed["counts"]["usage:mcp:success"], 4);
    assert_eq!(observed["latest_calls"]["usage:mcp"]["task_id"], "mcp-task");
    assert_eq!(observed["unfinished_calls"], 0);
}

#[test]
fn v1_discovery_resolves_custom_configuration_and_preserves_all_setup_fields() {
    let project = Project::new();
    fs::create_dir_all(project.root().join("legacy/specs/prd")).unwrap();
    fs::write(project.root().join("AGENTS.md"), "# 项目\n## PMSkill\n- 产物目录：`legacy/specs/`\n- 语言：中文\n- 知识库：~/notes\n- 自定义字段：保留\n## 其他\n- 产物目录：ignore\n").unwrap();
    fs::write(project.root().join("legacy/specs/.pmskill-setup.stamp"), "product_dir: legacy/specs/\nlanguage: 中文\nkb: ~/notes\nsetup_time: 2026-01-01\nagent_rules_file: AGENTS.md\npmcontext_exists: true\ncustom: retained\n").unwrap();
    fs::write(
        project.root().join("legacy/specs/pm-context.md"),
        "# PMContext\n## 概述\n商城\n",
    )
    .unwrap();
    fs::write(
        project.root().join("legacy/specs/prd/ai-prd.md"),
        "商城规格",
    )
    .unwrap();
    let before = project.revision();
    let report = project.call("import_discover", json!({}));
    assert_eq!(report["status"], "ready");
    assert_eq!(report["artifact_root"], "legacy/specs");
    assert_eq!(report["configurations"][0]["fields"]["自定义字段"], "保留");
    assert_eq!(report["configurations"][1]["fields"]["custom"], "retained");
    assert_eq!(report["files"].as_array().unwrap().len(), 4);
    assert_eq!(report["import_batches"][0].as_array().unwrap().len(), 4);
    assert_eq!(project.revision(), before);
    assert!(
        project.call("project_open", json!({}))["config"]["personal_roots"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn v1_discovery_reports_conflicts_and_rejects_unsafe_or_overlapping_paths() {
    let project = Project::new();
    for (file, root) in [("AGENTS.md", "legacy-a"), ("CLAUDE.md", "legacy-b")] {
        fs::write(
            project.root().join(file),
            format!("## PMSkill\n- 产物目录：{root}\n"),
        )
        .unwrap();
        fs::create_dir(project.root().join(root)).unwrap();
    }
    assert_eq!(
        project.call("import_discover", json!({}))["status"],
        "conflict"
    );
    assert_eq!(
        project.call("import_discover", json!({"rules_file":"AGENTS.md"}))["artifact_root"],
        "legacy-a"
    );
    for (path, code) in [
        ("../outside", "PATH_REJECTED"),
        ("product/pm", "IMPORT_SCOPE_OVERLAP"),
    ] {
        assert_eq!(
            api::execute(
                project.root(),
                "import_discover",
                json!({"artifact_root":path})
            )
            .unwrap_err()
            .code,
            code
        );
    }
    fs::write(
        project.root().join("legacy-a/.pmskill-setup.stamp"),
        "product_dir: legacy-b\n",
    )
    .unwrap();
    assert_eq!(
        project.call("import_discover", json!({"rules_file":"AGENTS.md"}))["status"],
        "conflict"
    );
    assert_eq!(
        project.call("import_discover", json!({"artifact_root":"legacy-a"}))["status"],
        "ready"
    );
    fs::write(
        project.root().join("legacy-a/.pmskill-setup.stamp"),
        "product_dir: [\n",
    )
    .unwrap();
    assert_eq!(
        api::execute(
            project.root(),
            "import_discover",
            json!({"artifact_root":"legacy-a"})
        )
        .unwrap_err()
        .code,
        "INVALID_IMPORT_CONFIG"
    );
}

#[test]
fn v1_template_mapping_preserves_decision_rows_assumptions_and_verified_records() {
    let mut project = Project::new();
    let original = "# PMContext\n## 购物车\n### 事实\n已支持商品列表\n### 规则\n每人限购 2 件\n### 验收\n超限提示\n## 决策日志\n| 决策点 | 最终选择 | 理由 | 来源 |\n|---|---|---|---|\n| 退货 | 7 天 | 历史要求 | PM |\n| 支付 | 模拟 | Demo | PM |\n## 假设清单与验证计划\n| 假设 | 置信度 | 验证方式 |\n|---|---|---|\n| 用户愿意购买 | 6 | 访谈 |\n## 代码示例\n```md\n## 假标题\n### 规则\n```\n";
    fs::write(project.root().join("legacy.md"), original).unwrap();
    let report = project.call("import_prepare", json!({"operation_id":"v1-fields","expected_revision":project.revision(),"paths":["legacy.md"],"captured_at":"2026-01-01"}));
    project.write("changes_apply", json!({"id":"v1-fields"}));
    let fields = report["report"]["sources"][0]["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 7);
    assert_eq!(fields[0]["kind"], "observation");
    assert_eq!(fields[1]["kind"], "constraint");
    assert_eq!(fields[2]["kind"], "requirement");
    assert_eq!(fields[5]["kind"], "assumption");
    let id = fields[3]["id"].clone();
    let mut decision = project.call("context_read", json!({"id":id}))["record"].clone();
    assert!(
        decision["body"]
            .as_str()
            .unwrap()
            .contains("| 退货 | 7 天 | 历史要求 | PM |")
    );
    decision["status"] = json!("accepted");
    decision["rationale"] = json!("按用户已有要求核对");
    project.changes(vec![decision.clone()], vec![]);
    let source_id = report["report"]["sources"][0]["source_id"].clone();
    project.call("import_prepare", json!({"operation_id":"v1-repeat","expected_revision":project.revision(),"paths":["legacy.md"],"captured_at":"2026-12-03"}));
    project.write("changes_apply", json!({"id":"v1-repeat"}));
    assert_eq!(
        project.call("context_read", json!({"id":id}))["record"],
        decision
    );
    assert_eq!(
        project.call("context_read", json!({"id":source_id}))["record"]["source"]["captured_at"],
        "2026-01-01"
    );
    fs::write(
        project.root().join("legacy.md"),
        original.replace("7 天", "15 天"),
    )
    .unwrap();
    let changed = project.call("import_prepare", json!({"operation_id":"v1-changed","expected_revision":project.revision(),"paths":["legacy.md"],"captured_at":"2026-12-03"}));
    project.write("changes_apply", json!({"id":"v1-changed"}));
    assert_eq!(
        project.call("context_read", json!({"id":id}))["record"],
        decision
    );
    assert_ne!(changed["report"]["sources"][0]["fields"][3]["id"], id);
    assert_eq!(
        changed["report"]["sources"][0]["fields"][3]["status"],
        "proposed"
    );
}

#[test]
fn v1_import_is_repeatable_and_retains_unknown_content() {
    let mut project = Project::new();
    let original = "# PMContext\n\n原始背景\n\n## 用户场景\n买家申请退货。\n\n## 未知扩展\ncustom_field: untouched\n";
    fs::write(project.root().join("legacy.md"), original).unwrap();
    for index in 0..2 {
        let id = format!("import-{index}");
        let report=project.call("import_prepare",json!({"operation_id":id,"expected_revision":project.revision(),"paths":["legacy.md"],"captured_at":"2026-12-03"}));
        project.write("changes_apply", json!({"id":id}));
        let source_id = report["report"]["sources"][0]["source_id"].clone();
        assert_eq!(
            project.call("context_read", json!({"id":source_id}))["record"]["body"],
            original.trim()
        );
    }
    assert_eq!(
        fs::read_dir(project.root().join("product/pm/sources"))
            .unwrap()
            .count(),
        1
    );
    assert_eq!(
        fs::read_dir(project.root().join("product/pm/knowledge"))
            .unwrap()
            .count(),
        2
    );
    assert_eq!(
        fs::read_to_string(project.root().join("legacy.md")).unwrap(),
        original
    );
}

fn allow_test_vault(project: &Path, vault: &Path) {
    use pm_studio::workspace::personal::{Grant, Rights, authorize};
    authorize(
        project,
        vec![Grant {
            directory: vault.canonicalize().unwrap(),
            rights: Rights {
                read: true,
                disclose: true,
                share: false,
                export: true,
                initialize: true,
            },
        }],
    )
    .unwrap();
}

#[test]
fn personal_notes_are_searchable_and_experience_retries_after_target_setup() {
    if rerun_with_review_receipts!(
        "personal_notes_are_searchable_and_experience_retries_after_target_setup",
    ) {
        return;
    }
    let vault = tempfile::tempdir().unwrap();
    fs::write(
        vault.path().join("商城经验.md"),
        "商城售后应区分退款与退货。",
    )
    .unwrap();
    let directory = tempfile::tempdir().unwrap();
    allow_test_vault(directory.path(), vault.path());
    api::execute(directory.path(),"project_open",json!({"initialize":{"schema_version":1,"id":"shop","name":"商城","mode":"project","data_root":"product/pm","personal_roots":[vault.path().canonicalize().unwrap()]}})).unwrap();
    let mut project = Project {
        directory,
        operation: 0,
    };
    let hits = project.call(
        "context_search",
        json!({"query":"商城","limit":5,"budget":1000,"include_personal":true}),
    );
    assert!(
        hits["hits"][0]["path"]
            .as_str()
            .unwrap()
            .starts_with("personal:")
    );
    project.changes(
        vec![
            source("user", "user_statement", "请将商城经验沉淀到个人库"),
            source("model", "model_inference", "商城售后流程"),
        ],
        vec![],
    );
    project.write("experience_prepare",json!({"id":"returns-learning","personal_root":0,"source_refs":["model"],"title":"售后流程经验","body":"退款与退货分别建模。","authorization_ref":"user","captured_at":"2026-12-03","initialize_target":false}));
    assert_eq!(
        api::execute(
            project.root(),
            "experience_apply",
            json!({"id":"returns-learning"})
        )
        .unwrap_err()
        .code,
        "PROJECT_NOT_INITIALIZED"
    );
    assert!(
        project
            .root()
            .join("product/pm/exports/returns-learning.json")
            .is_file()
    );
    api::execute(vault.path(),"project_open",json!({"initialize":{"schema_version":1,"id":"personal","name":"个人库","mode":"project","data_root":"pm-studio","personal_roots":[]}})).unwrap();
    let first = project.call("experience_apply", json!({"id":"returns-learning"}));
    assert!(first["receipt"].is_object());
    assert_eq!(
        first,
        project.call("experience_apply", json!({"id":"returns-learning"}))
    );
    let learned = api::execute(
        vault.path(),
        "context_read",
        json!({"id":"returns-learning"}),
    )
    .unwrap();
    assert_eq!(learned["record"]["body"], "退款与退货分别建模。");
    assert_eq!(
        fs::read_to_string(vault.path().join("商城经验.md")).unwrap(),
        "商城售后应区分退款与退货。"
    );
}

#[test]
fn experience_resume_after_target_commit_preserves_receipt_and_rejects_id_collision() {
    if rerun_with_review_receipts!(
        "experience_resume_after_target_commit_preserves_receipt_and_rejects_id_collision",
    ) {
        return;
    }
    let vault = tempfile::tempdir().unwrap();
    let directory = tempfile::tempdir().unwrap();
    allow_test_vault(directory.path(), vault.path());
    api::execute(directory.path(), "project_open", json!({"initialize":{"schema_version":1,"id":"shop","name":"商城","mode":"project","data_root":"product/pm","personal_roots":[vault.path().canonicalize().unwrap()]}})).unwrap();
    let mut project = Project {
        directory,
        operation: 0,
    };
    project.changes(
        vec![
            source("user", "user_statement", "沉淀经验"),
            source("model", "model_inference", "退款流程"),
        ],
        vec![],
    );
    project.write("experience_prepare", json!({"id":"refunds","personal_root":0,"source_refs":["model"],"title":"退款经验","body":"退款前核对订单","authorization_ref":"user","captured_at":"2026-12-03","initialize_target":true}));
    let completed = project.call("experience_apply", json!({"id":"refunds"}));
    let target_revision =
        api::execute(vault.path(), "project_open", json!({})).unwrap()["revision"].clone();
    // 重建真实中断边界，目标已提交，源项目仍只有待提交计划且没有完成事务。
    let mut interrupted = completed.clone();
    interrupted["receipt"] = Value::Null;
    fs::write(
        project.root().join("product/pm/exports/refunds.json"),
        serde_json::to_vec(&interrupted).unwrap(),
    )
    .unwrap();
    fs::remove_file(project.root().join(format!(
        ".pm-studio/transactions/export-done-{}.json",
        &digest(b"refunds")[..24]
    )))
    .unwrap();
    let resumed = project.call("experience_apply", json!({"id":"refunds"}));
    assert_eq!(resumed["receipt"], completed["receipt"]);
    assert_eq!(
        api::execute(vault.path(), "project_open", json!({})).unwrap()["revision"],
        target_revision
    );

    let second = tempfile::tempdir().unwrap();
    allow_test_vault(second.path(), vault.path());
    api::execute(second.path(), "project_open", json!({"initialize":{"schema_version":1,"id":"other-shop","name":"另一商城","mode":"project","data_root":"product/pm","personal_roots":[vault.path().canonicalize().unwrap()]}})).unwrap();
    let mut another = Project {
        directory: second,
        operation: 0,
    };
    another.changes(
        vec![source("user", "user_statement", "沉淀另一经验")],
        vec![],
    );
    another.write("experience_prepare", json!({"id":"refunds","personal_root":0,"source_refs":["user"],"title":"不同经验","body":"另一种业务规则","authorization_ref":"user","captured_at":"2026-12-03","initialize_target":false}));
    assert_eq!(
        api::execute(another.root(), "experience_apply", json!({"id":"refunds"}))
            .unwrap_err()
            .code,
        "EXPORT_TARGET_CONFLICT"
    );
    assert_eq!(
        api::execute(vault.path(), "context_read", json!({"id":"refunds"})).unwrap()["record"]["body"],
        "退款前核对订单"
    );
}

#[test]
fn demo_promotion_requires_user_basis_and_assumption_review() {
    let directory = tempfile::tempdir().unwrap();
    api::execute(directory.path(),"project_open",json!({"initialize":{"schema_version":1,"id":"shop","name":"商城","mode":"demo","data_root":"product/pm","personal_roots":[]}})).unwrap();
    let mut project = Project {
        directory,
        operation: 0,
    };
    let mut assumption = decision("mock-payment", None);
    assumption["kind"] = json!("assumption");
    assumption["status"] = json!("proposed");
    project.changes(
        vec![
            source("user", "user_statement", "Demo 转持续维护"),
            assumption,
        ],
        vec![],
    );
    let request = json!({"operation_id":"promote-missing","expected_revision":project.revision(),"input":{"basis_ref":"user","reviewed_assumptions":[],"reason":"持续维护"}});
    assert_eq!(
        api::execute(project.root(), "project_promote", request)
            .unwrap_err()
            .code,
        "ASSUMPTION_REVIEW_REQUIRED"
    );
    project.write("project_promote",json!({"basis_ref":"user","reviewed_assumptions":["mock-payment"],"reason":"用户确认长期维护，支付仍为演示假设"}));
    assert_eq!(
        project.call("project_open", json!({}))["config"]["mode"],
        "project"
    );
}
