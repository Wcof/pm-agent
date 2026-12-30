use super::*;

#[test]
fn package_contains_only_runtime_and_public_bootstrap_files() {
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "package",
            "--offline",
            "--locked",
            "--allow-dirty",
            "--list",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let manifest = String::from_utf8(output.stdout).unwrap();
    for path in manifest.lines() {
        let runtime_directory = [
            "src/",
            "methods/",
            "adapters/",
            ".agents/skills/pm-studio/",
            "tests/studio/",
        ]
        .iter()
        .any(|prefix| path.starts_with(prefix));
        let public_file = [
            ".cargo_vcs_info.json",
            "Cargo.toml",
            "Cargo.toml.orig",
            "Cargo.lock",
            "build.rs",
            "README.md",
            "README.en.md",
            "INSTALL.md",
            "LICENSE",
            "tests/studio.rs",
            "tests/setup.rs",
            "tests/deepseek_harness.mjs",
            "tests/browser_verification.mjs",
        ]
        .contains(&path);
        assert!(
            runtime_directory || public_file,
            "unexpected package file: {path}"
        );
    }
    let canvas: Value =
        serde_json::from_str(include_str!("../../src/canvas/manifest.json")).unwrap();
    for group in ["browser", "runtime"] {
        for file in canvas[group].as_array().unwrap() {
            let name = format!("src/canvas/{}", file.as_str().unwrap());
            assert!(manifest.lines().any(|path| path == name), "missing {name}");
        }
    }
    assert!(manifest.lines().any(|path| path == "src/design.rs"));
    for required in [
        "SKILL.md",
        "references/canvas.md",
        "references/design-reuse.md",
        "scripts/setup.mjs",
        "scripts/hook.mjs",
        "scripts/deepseek-harness.mjs",
        "agents/openai.yaml",
    ] {
        assert!(
            manifest
                .lines()
                .any(|path| path == format!(".agents/skills/pm-studio/{required}"))
        );
    }
}

#[test]
fn portable_skill_references_resolve_inside_distribution() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".agents/skills/pm-studio")
        .canonicalize()
        .unwrap();
    let entry = fs::read_to_string(root.join("SKILL.md")).unwrap();
    let metadata: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(entry.split("---").nth(1).unwrap()).unwrap();
    assert_eq!(metadata["name"].as_str(), Some("pm-studio"));
    assert!(!metadata["description"].as_str().unwrap().is_empty());
    assert_ne!(metadata["disable-model-invocation"].as_bool(), Some(true));

    let mut directories = vec![root.clone()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                directories.push(path);
                continue;
            }
            assert!(path.canonicalize().unwrap().starts_with(&root));
            if path == root.join("agents/openai.yaml") {
                let content = fs::read_to_string(&path).unwrap();
                let config: serde_yaml_ng::Value = serde_yaml_ng::from_str(&content).unwrap();
                assert_eq!(
                    config["interface"]["display_name"].as_str(),
                    Some("PM Studio")
                );
                assert_eq!(
                    config["policy"]["allow_implicit_invocation"].as_bool(),
                    Some(true)
                );
                assert!(
                    config["interface"]["default_prompt"]
                        .as_str()
                        .unwrap()
                        .contains("$pm-studio")
                );
                continue;
            }
            if matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("mjs" | "py" | "js" | "html" | "css")
            ) {
                assert!(
                    [
                        root.join("scripts/setup.mjs"),
                        root.join("scripts/hook.mjs"),
                        root.join("scripts/deepseek-harness.mjs"),
                        root.join("scripts/verify-browser.mjs"),
                        root.join("scripts/verify-editability.mjs"),
                        root.join("scripts/capture-snapshot.mjs"),
                        root.join("scripts/launch.mjs"),
                        root.join("scripts/request-example.py"),
                    ]
                    .contains(&path)
                );
                continue;
            }
            assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("md"));
            let content = fs::read_to_string(&path).unwrap();
            for link in content.split("](").skip(1) {
                let target = link.split(')').next().unwrap();
                if target.starts_with("https://") || target.starts_with('#') {
                    continue;
                }
                let (filename, anchor) = target
                    .split_once('#')
                    .map_or((target, None), |(file, anchor)| (file, Some(anchor)));
                let target = path.parent().unwrap().join(filename);
                let resolved = target.canonicalize().unwrap_or_else(|error| {
                    panic!("{} -> {}: {error}", path.display(), target.display())
                });
                assert!(resolved.starts_with(&root));
                assert!(resolved.is_file());
                if let Some(anchor) = anchor {
                    assert!(
                        fs::read_to_string(&resolved)
                            .unwrap()
                            .contains(&format!("id=\"{anchor}\"")),
                        "{} 缺少锚点 {anchor}",
                        resolved.display()
                    );
                }
            }
        }
    }
}

#[test]
fn method_search_respects_named_methods_and_domain_vocabulary() {
    for (query, expected) in [
        ("/pm-need 我想做个会员体系重构 --auto", "task-orchestration"),
        (
            "使用 /PM-IA梳理访谈、需求、原型和市场竞争",
            "information-architecture",
        ),
        (
            "用 process-flow 说明角色与权限、来源和检索规则",
            "process-flow",
        ),
        ("TAM SAM SOM", "market-research"),
        ("写 PRD", "spec-plan"),
        ("AI PRD", "engineering-spec"),
        ("Human PRD", "review-spec"),
        ("A/B测试", "experiment-evaluation"),
        ("置信区间 显著性 SRM", "experiment-evaluation"),
        ("扫一个非 git 仓库的目录", "context-intake"),
        ("把知识库设成 /nonexistent/path", "workspace-setup"),
        ("新会话按项目记忆接续并核对未解问题", "handoff"),
    ] {
        let found = pm_studio::capabilities::search(query, 1).unwrap();
        assert_eq!(found["methods"][0]["id"], expected, "{query}");
        assert!(found["methods"][0].get("body").is_none());
    }
    assert_eq!(
        pm_studio::capabilities::search("pm-unknown-zzz", 5).unwrap()["total"],
        0
    );
}

#[test]
fn method_search_distinguishes_reference_material_from_requested_output() {
    for (query, expected) in [
        ("根据用户访谈提纲，做用户画像", "persona"),
        ("根据用户访谈提纲，帮我改掉诱导性的问题", "interview-design"),
        ("已有产品路线图。下一轮迭代如何估算容量", "iteration-plan"),
        ("参考产品路线图，按交付收益排优先级", "prioritization"),
        ("参考业务流程图，", "process-flow"),
        (
            "根据 /pm-ia 给的材料，讨论用户画像",
            "information-architecture",
        ),
    ] {
        let result = pm_studio::capabilities::search(query, 1).unwrap();
        assert_eq!(result["methods"][0]["id"], expected, "{query}");
    }
}

#[test]
fn method_search_preserves_names_limits_and_word_boundaries() {
    use pm_studio::capabilities::{catalog, search};
    for method in catalog().unwrap() {
        for name in
            std::iter::once(&method.id).chain(method.inputs.iter().filter(|v| v.starts_with("pm-")))
        {
            let query = format!(
                "请用 /{}分析项目配置、产品需求文档与人员访谈",
                name.to_uppercase()
            );
            let result = search(&query, 1).unwrap();
            assert_eq!(result["methods"][0]["id"], method.id, "{query}");
            assert_eq!(result["methods"].as_array().unwrap().len(), 1);
            assert!(result["total"].as_u64().unwrap() > 1);
        }
    }
    for query in ["???", "pm-unknown-zzz", "SOMETHING999", "202603", "🪴"] {
        assert_eq!(search(query, 5).unwrap(), json!({"total":0,"methods":[]}));
    }
    for (query, limit) in [(" ", 5), ("访谈", 0), ("访谈", 53)] {
        assert_eq!(search(query, limit).unwrap_err().code, "INVALID_INPUT");
    }
    let first = search("SQL 访谈", 52).unwrap();
    assert_eq!(first, search(&"SQL 访谈 ".repeat(1000), 52).unwrap());
    assert_eq!(
        first["methods"].as_array().unwrap().len() as u64,
        first["total"]
    );
}

#[test]
fn method_search_delivers_only_the_requested_first_section_with_original_provenance() {
    let project = Project::new();
    for method in pm_studio::capabilities::catalog().unwrap() {
        assert!(
            !method.body.contains("输入为当前 TaskContract"),
            "{}",
            method.id
        );
        assert!(
            !method.body.contains("task_finish 检查通过后结束"),
            "{}",
            method.id
        );
        let args = json!({"query":format!("{} 产品需求", method.id),"limit":3});
        let plain = project.call("method_search", args.clone());
        assert_eq!(plain["methods"][0]["id"], method.id);
        assert!(
            plain["methods"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v.get("steps").is_none())
        );
        let mut request = args;
        request["include_steps"] = json!(true);
        let mut combined = project.call("method_search", request);
        let steps = combined["methods"][0]
            .as_object_mut()
            .unwrap()
            .remove("steps")
            .unwrap();
        assert_eq!(combined, plain);
        assert_eq!(steps["digest"], digest(method.body.as_bytes()));
        assert_eq!(steps["version"], method.version);
        assert_eq!(steps["method_id"], method.id);
        let section = method
            .body
            .split_once("## 业务步骤")
            .unwrap()
            .1
            .split("\n## ")
            .next()
            .unwrap();
        let content = format!("## 业务步骤{section}");
        assert_eq!(
            steps["content"].as_str().unwrap().trim_end(),
            content.chars().take(2400).collect::<String>().trim_end()
        );
        assert_eq!(steps["truncated"], content.chars().count() > 2400);
    }
    assert_eq!(
        project.call(
            "method_search",
            json!({"query":"???","limit":1,"include_steps":true})
        ),
        json!({"methods":[],"total":0})
    );
    assert_eq!(
        api::execute(
            project.root(),
            "method_search",
            json!({"query":"PRD","limit":1,"include_steps":"yes"})
        )
        .unwrap_err()
        .code,
        "INVALID_INPUT"
    );
}

#[test]
fn bundled_methods_have_separate_readable_references_and_fixed_versions() {
    let methods = pm_studio::capabilities::catalog().unwrap();
    assert_eq!(methods.len(), 52);
    let canvas = pm_studio::capabilities::read("prototype-plan", None, Some("canvas.md")).unwrap();
    assert_eq!(
        canvas["content"].as_str().unwrap(),
        include_str!("../../.agents/skills/pm-studio/references/canvas.md")
    );
    assert_eq!(
        pm_studio::capabilities::read("prototype-plan", None, Some("penpot.md"))
            .unwrap_err()
            .code,
        "REFERENCE_NOT_FOUND"
    );
    for query in ["设计体系 组件复用", "shadcn", "UI UX Pro Max"] {
        let found = pm_studio::capabilities::search(query, 5).unwrap();
        assert!(
            found["methods"]
                .as_array()
                .unwrap()
                .iter()
                .any(|method| method["id"] == "prototype-plan"),
            "{query}"
        );
    }
    let reuse =
        pm_studio::capabilities::read("prototype-plan", None, Some("design-reuse.md")).unwrap();
    assert_eq!(
        reuse["content"].as_str().unwrap(),
        include_str!("../../.agents/skills/pm-studio/references/design-reuse.md")
    );
    for method in methods {
        let bundle =
            pm_studio::capabilities::read(&method.id, Some(&method.version), None).unwrap();
        assert!(
            bundle["method"]["body"]
                .as_str()
                .unwrap()
                .contains("业务步骤")
        );
        for reference in bundle["method"]["references"].as_array().unwrap() {
            assert!(reference.get("content").is_none());
            let body =
                pm_studio::capabilities::read(&method.id, None, reference["id"].as_str()).unwrap();
            assert!(!body["content"].as_str().unwrap().is_empty());
        }
    }
    assert_eq!(
        pm_studio::capabilities::read("knowledge-expansion", Some("missing"), None)
            .unwrap_err()
            .code,
        "METHOD_VERSION_UNAVAILABLE"
    );
}

#[test]
fn recovery_rejects_unmanaged_paths_before_any_write() {
    let project = Project::new();
    fs::write(project.root().join("README.md"), "user content").unwrap();
    let request = json!({
        "operation_id": "unsafe-recovery",
        "expected_revision": project.revision(),
        "reason": "interrupted write",
        "changes": [
            {"path": "product/pm/artifacts/safe.md", "content": "safe"},
            {"path": "README.md", "content": "overwrite"}
        ]
    });
    let journal = json!({
        "request": request,
        "request_digest": digest(&serde_json::to_vec(&request).unwrap()),
        "before": {"product/pm/artifacts/safe.md": null, "README.md": digest(b"user content")},
        "receipt": null
    });
    fs::write(
        project
            .root()
            .join(".pm-studio/transactions/unsafe-recovery.json"),
        serde_json::to_vec(&journal).unwrap(),
    )
    .unwrap();
    assert_eq!(
        Workspace::open(project.root()).err().unwrap().code,
        "PATH_REJECTED"
    );
    assert_eq!(
        fs::read_to_string(project.root().join("README.md")).unwrap(),
        "user content"
    );
    assert!(!project.root().join("product/pm/artifacts/safe.md").exists());
}

#[test]
fn design_generation_validates_targets_and_keeps_business_state_unchanged() {
    let project = Project::new();
    let root = project.root();
    fs::create_dir(root.join("demo")).unwrap();
    fs::write(root.join("demo/index.html"), "<h1>画板</h1>").unwrap();
    let revision = project.revision();
    let input = json!({"directory":"demo","run_id":"draw-1","phase":"begin","files":["index.html"],"targets":[{"file":"index.html","selector":"h1"}],"label":"正在绘制标题"});
    let mut invalid = Vec::new();
    for file in [
        "../index.html",
        "/index.html",
        "a/../../index.html",
        "node_modules/a.js",
        ".secret/a.html",
        "a\\b.html",
        "a:bad.html",
        "a.txt",
    ] {
        let mut value = input.clone();
        value["files"] = json!([file]);
        invalid.push(value);
    }
    for target in [
        json!({"file":"index.html"}),
        json!({"file":"other.html","selector":"h1"}),
        json!({"file":"index.html","selector":"h1","offset":0}),
        json!({"file":"index.html","path":[]}),
        json!({"file":"index.html","offset":3145729}),
        json!({"file":"index.html","selector":"h1\n"}),
    ] {
        let mut value = input.clone();
        value["targets"] = json!([target]);
        invalid.push(value);
    }
    for (field, value) in [
        ("files", json!([])),
        ("phase", json!("waiting")),
        ("run_id", json!("../bad")),
        ("label", json!(" ")),
        ("unexpected", json!(true)),
    ] {
        let mut body = input.clone();
        body[field] = value;
        invalid.push(body);
    }
    for body in invalid {
        assert!(
            api::execute(root, "design_generation", body.clone()).is_err(),
            "{body}"
        );
        assert!(
            !root.join(".pm-studio/canvas").exists(),
            "无效输入不能产生绘制副作用"
        );
    }
    let started = project.call("design_generation", input);
    let updated = project.call("design_generation", json!({"directory":"demo","run_id":"draw-1","phase":"update","files":["index.html"],"targets":[{"file":"index.html","offset":0}]}));
    assert!(updated["at"].as_u64() > started["at"].as_u64());
    let ended = project.call(
        "design_generation",
        json!({"directory":"demo","run_id":"draw-1","phase":"end"}),
    );
    assert_eq!(ended["files"], json!(["index.html"]));
    assert_eq!(project.revision(), revision);
    assert_eq!(
        fs::read_to_string(root.join("demo/index.html")).unwrap(),
        "<h1>画板</h1>"
    );
    // 尚未创建的文件可以预告，终态可取消；不会替 Agent 创建文件。
    project.call(
        "design_generation",
        json!({"directory":"demo","run_id":"draw-2","phase":"begin","files":["new.HTML"],"targets":[{"file":"new.HTML","selector":"h1"}]}),
    );
    project.call(
        "design_generation",
        json!({"directory":"demo","run_id":"draw-2","phase":"cancel"}),
    );
    assert!(!root.join("demo/new.HTML").exists());
    let folder = root.join(format!(
        ".pm-studio/canvas/{}/generation",
        &pm_studio::contracts::digest(b"demo")[..20]
    ));
    let marker = folder.join(format!("{}.json", pm_studio::contracts::digest(b"draw-1")));
    let mut expired: Value = serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    expired["at"] = json!(0);
    fs::write(&marker, serde_json::to_vec(&expired).unwrap()).unwrap();
    project.call(
        "design_generation",
        json!({"directory":"demo","run_id":"draw-3","phase":"begin","files":["index.html"]}),
    );
    assert!(!marker.exists(), "过期标记被清理");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("demo/index.html"), root.join("demo/link.html"))
            .unwrap();
        assert!(
            api::execute(
                root,
                "design_generation",
                json!({"directory":"demo","run_id":"bad","phase":"begin","files":["link.html"]})
            )
            .is_err()
        );
    }
    for index in 4..=9 {
        project.call("design_generation", json!({"directory":"demo","run_id":format!("draw-{index}"),"phase":"begin","files":["index.html"]}));
    }
    assert_eq!(
        api::execute(
            root,
            "design_generation",
            json!({"directory":"demo","run_id":"draw-10","phase":"begin","files":["index.html"]})
        )
        .unwrap_err()
        .code,
        "GENERATION_LIMIT"
    );
}

#[test]
fn design_ai_native_crud_and_implicit_presence_work_together() {
    let project = Project::new();
    let root = project.root();
    fs::create_dir(root.join("demo")).unwrap();
    fs::write(
        root.join("demo/index.html"),
        "<!doctype html><html><body><main id=\"app\"><h1 data-trace-ref=\"hero\">初始标题</h1></main></body></html>",
    )
    .unwrap();
    // 校验 design_generation 新增字段的输入边界
    assert!(
        api::execute(
            root,
            "design_generation",
            json!({"directory":"demo","run_id":"bad-color","phase":"begin","files":["index.html"],"actor":{"color":"orange"}})
        )
        .is_err()
    );
    assert!(
        api::execute(
            root,
            "design_generation",
            json!({"directory":"demo","run_id":"bad-bounds","phase":"begin","files":["index.html"],"bounds":{"x":0,"y":0,"width":0,"height":100}})
        )
        .is_err()
    );
    // design_read 支持 selector / include_html 与 actor 隐式 inspect 活动
    let read = project.call(
        "design_read",
        json!({
            "directory": "demo",
            "file": "index.html",
            "selector": "#app",
            "include_html": true,
            "actor": {"id": "agent-reader", "name": "审阅者", "color": "#0D9488"}
        }),
    );
    assert_eq!(read["total"], 2);
    assert_eq!(read["items"][0]["selector"], "#app");
    assert!(
        read["items"][0]["outer_html"]
            .as_str()
            .unwrap()
            .contains("初始标题")
    );

    // design_edit 支持 batch 原子事务与隐式多光标活动落盘
    let edited = project.call(
        "design_edit",
        json!({
            "directory": "demo",
            "schema_version": 1,
            "revision": read["revision"],
            "fingerprint": read["fingerprint"],
            "actor": {"id": "agent-builder", "name": "构建师", "color": "#2F6BFF", "label": "构建首页与子页"},
            "change": {
                "action": "batch",
                "file": "index.html",
                "ops": [
                    {"action": "edit", "target": {"ref": "hero"}, "text": "重构后标题", "style": {"color": "#2f6bff"}},
                    {"action": "insert", "parent": "#app", "position": "append", "html": "<p id=\"sub\">说明文案</p>"},
                    {"action": "addBoard", "file": "detail.html", "title": "详情页", "width": 1440, "height": 900, "body_html": "<h2 id=\"d-title\">详情</h2>"}
                ]
            }
        }),
    );
    assert_eq!(edited["results"].as_array().unwrap().len(), 3);
    let html = fs::read_to_string(root.join("demo/index.html")).unwrap();
    assert!(html.contains("重构后标题") && html.contains("id=\"sub\""));
    assert!(root.join("demo/detail.html").is_file());

    let folder = root.join(format!(
        ".pm-studio/canvas/{}/generation",
        &pm_studio::contracts::digest(b"demo")[..20]
    ));
    let marker = folder.join(format!(
        "{}.json",
        pm_studio::contracts::digest(b"agent-builder")
    ));
    let marker_json: Value = serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    assert_eq!(marker_json["actor"]["name"], "构建师");
    assert_eq!(marker_json["actor"]["color"], "#2F6BFF");
    assert_eq!(marker_json["committed"], true);
}

#[test]
fn accepted_decisions_require_supersession_and_generation_requires_original_digests() {
    let mut project = Project::new();
    project.changes(
        vec![
            source("user", "user_statement", "7 天退货"),
            decision("returns", None),
        ],
        vec![],
    );
    let original = project.call("context_read", json!({"id": "user"}))["digest"].clone();
    let mut edited = decision("returns", None);
    edited["body"] = json!("原地改为 15 天");
    let rejected = api::execute(
        project.root(),
        "changes_prepare",
        json!({
            "operation_id": "edit-decision", "expected_revision": project.revision(),
            "reason": "change policy", "records": [edited], "artifacts": []
        }),
    )
    .unwrap_err();
    assert_eq!(rejected.code, "DECISION_IMMUTABLE");
    project.changes(
        vec![source("user", "user_statement", "15 天退货")],
        vec![json!({"path": "product/pm/artifacts/old.md", "content": "旧需求生成的规格"})],
    );
    let stale = api::execute(
        project.root(),
        "artifact_register",
        json!({
            "operation_id": "register-stale", "expected_revision": project.revision(),
            "input": {"id": "old", "kind": "document", "path": "product/pm/artifacts/old.md",
                "inputs": ["user"], "input_digests": {"user": original}, "checks": []}
        }),
    )
    .unwrap_err();
    assert_eq!(stale.code, "STALE_GENERATION");
    assert!(
        !project
            .root()
            .join("product/pm/manifests/old.json")
            .exists()
    );
}

#[test]
fn alignment_needs_code_and_passing_evidence_and_health_locates_malformed_notes() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "退货期限 15 天")],
        vec![],
    );
    let item = json!({
        "requirement_ref": "user", "implementation": "implemented", "code_path": null,
        "code_line": null, "test_evidence": null, "difference": "", "recommendation": "保留",
        "accepted_decision": null
    });
    assert_eq!(
        api::execute(project.root(), "alignment_check", json!({"items": [item]}))
            .unwrap_err()
            .code,
        "IMPLEMENTATION_UNVERIFIED"
    );
    fs::write(project.root().join("policy.txt"), "returns_days=15\n").unwrap();
    let evidence = json!({"command": "policy-check", "exit_code": 0,
        "checks": ["returns_days=15"], "observed_output": "15"});
    fs::write(project.root().join("result.json"), evidence.to_string()).unwrap();
    let verified = json!({
        "requirement_ref": "user", "implementation": "implemented", "code_path": "policy.txt",
        "code_line": 1, "test_evidence": "result.json", "difference": "", "recommendation": "保留",
        "accepted_decision": null
    });
    let alignment = project.call("alignment_check", json!({"items": [verified]}));
    assert_eq!(
        alignment["items"][0]["code_digest"],
        digest(b"returns_days=15\n")
    );
    let mut failed = evidence;
    failed["exit_code"] = json!(1);
    fs::write(project.root().join("result.json"), failed.to_string()).unwrap();
    assert_eq!(
        api::execute(
            project.root(),
            "alignment_check",
            json!({"items": [verified]})
        )
        .unwrap_err()
        .code,
        "INVALID_EVIDENCE"
    );
    fs::write(
        project.root().join("product/pm/knowledge/broken.md"),
        "---\ninvalid: [\n---\n",
    )
    .unwrap();
    let health = project.call("knowledge_health", json!({}));
    assert_eq!(health["status"], "invalid");
    assert_eq!(
        health["findings"][0]["path"],
        "product/pm/knowledge/broken.md"
    );
}

#[test]
fn missing_capabilities_require_concrete_plans_and_successful_host_recheck() {
    let project = Project::new();
    let initial = project.call(
        "capability_match",
        json!({"needs": ["browser"], "available": []}),
    );
    assert_eq!(initial["capabilities"][0]["status"], "discovery_required");
    let plan = json!({
        "category": "browser", "package": "test-browser", "version": "1.0.0",
        "official_source": "https://example.com/test-browser", "checked_at": "2026-12-03",
        "source_evidence": "测试夹具中的来源核验记录", "working_directory": ".tools/browser",
        "install": {"program": "installer", "args": ["test-browser@1.0.0"]},
        "configuration_changes": [{"path": ".tools/browser/config.json", "content": "{}"}],
        "verify": {"program": "test-browser", "args": ["--version"]},
        "expected_result": "1.0.0", "permissions": ["项目目录写入"],
        "authorization_basis": "用户授权项目内安装"
    });
    let planned = project.call(
        "capability_match",
        json!({"needs": ["browser"], "available": [], "setup_plans": [plan]}),
    );
    assert_eq!(planned["capabilities"][0]["status"], "planned");
    assert!(!project.root().join(".tools").exists());
    let available = project.call("capability_match", json!({"needs": ["browser"], "available": [
        {"category": "browser", "tool_name": "browser.open", "available": true, "limitations": []}
    ]}));
    assert_eq!(available["capabilities"][0]["status"], "available");
    let mut escaped = plan;
    escaped["working_directory"] = json!("../global");
    assert_eq!(
        api::execute(
            project.root(),
            "capability_match",
            json!({"needs": ["browser"], "available": [], "setup_plans": [escaped]})
        )
        .unwrap_err()
        .code,
        "PATH_REJECTED"
    );
}

#[test]
fn scope_mismatch_fails_and_waiting_task_can_resume_or_cancel_at_budget() {
    let mut project = Project::new();
    project.changes(vec![source("user", "user_statement", "研讨商城")], vec![]);
    assert_eq!(
        api::execute(
            project.root(),
            "task_start",
            json!({
                "operation_id": "wrong-scope", "expected_revision": project.revision(),
                "input": {"id": "task", "contract": contract("discuss", "demo", "model_first")}
            })
        )
        .unwrap_err()
        .code,
        "SCOPE_CONFLICT"
    );
    let mut limited = contract("discuss", "project", "model_first");
    limited["max_steps"] = json!(4);
    project.write("task_start", json!({"id": "task", "contract": limited}));
    project.write("task_status", json!({"id": "task", "task_revision": project.task()["revision"], "status": "waiting_capability", "reason": "等待浏览器"}));
    assert_eq!(project.task()["status"], "waiting_capability");
    project.write("task_status", json!({"id": "task", "task_revision": project.task()["revision"], "status": "running", "reason": "浏览器已就绪"}));
    project.write("task_status", json!({"id": "task", "task_revision": project.task()["revision"], "status": "failed", "reason": "预算测试"}));
    project.write("task_status", json!({"id": "task", "task_revision": project.task()["revision"], "status": "cancelled", "reason": "用户停止"}));
    assert_eq!(project.task()["status"], "cancelled");
}

#[test]
fn oversized_collections_and_overlapping_personal_roots_are_rejected() {
    let project = Project::new();
    let large = fs::File::create(project.root().join("product/pm/artifacts/large.bin")).unwrap();
    large.set_len(65 * 1024 * 1024).unwrap();
    assert_eq!(
        api::execute(project.root(), "project_open", json!({}))
            .unwrap_err()
            .code,
        "SIZE_LIMIT"
    );
    let directory = tempfile::tempdir().unwrap();
    let vault = tempfile::tempdir().unwrap();
    assert_eq!(api::execute(directory.path(), "project_open", json!({"initialize": {
        "schema_version": 1, "id": "overlap", "name": "overlap", "mode": "project", "data_root": "pm",
        "personal_roots": [vault.path(), vault.path()]
    }})).unwrap_err().code, "SCOPE_CONFLICT");
    assert!(!directory.path().join(".pm-studio").exists());
}

#[test]
fn task_tracks_transitive_sources_even_when_search_does_not_recall_them() {
    let mut project = Project::new();
    let rule = json!({"schema_version": 1, "id": "rule", "title": "Policy", "kind": "concept",
        "status": "proposed", "source_refs": ["underlying"], "relations": [], "rationale": "",
        "revisit_when": null, "source": null, "body": "Derived policy"});
    project.changes(
        vec![
            source("underlying", "project_document", "alpha"),
            rule,
            source("model", "model_inference", "model"),
        ],
        vec![],
    );
    let mut task_contract = contract("discuss", "project", "model_first");
    task_contract["goal"] = json!("targetflow");
    task_contract["context_refs"] = json!(["rule"]);
    project.write(
        "task_start",
        json!({"id": "task", "contract": task_contract}),
    );
    assert!(project.task()["inputs"].get("underlying").is_some());
    project.changes(
        vec![source("underlying", "project_document", "beta")],
        vec![],
    );
    let failure = api::execute(
        project.root(),
        "task_checkpoint",
        json!({
            "operation_id": "stale-dependency", "expected_revision": project.revision(),
            "input": {"id": "task", "task_revision": 1, "stage": "knowledge", "result": result()}
        }),
    )
    .unwrap_err();
    assert_eq!(failure.code, "STALE_INPUT");
    assert_eq!(project.task()["stage"], "knowledge");
}

#[test]
fn canvas_design_lock_reclaim_file_scope_and_addboard_merge_hold() {
    let project = Project::new();
    let root = project.root();
    fs::create_dir(root.join("demo")).unwrap();
    fs::write(
        root.join("demo/index.html"),
        "<!doctype html><html><body><div id=\"a\">A</div><div id=\"b\">B</div><div id=\"c\">C</div></body></html>",
    )
    .unwrap();
    let read = project.call(
        "design_read",
        json!({"directory":"demo","file":"index.html"}),
    );
    let hash = read["hash"].as_str().unwrap().to_owned();
    let revision = read["revision"].clone();
    let fingerprint = read["fingerprint"].clone();
    let canvas_dir = root.join(format!(
        ".pm-studio/canvas/{}",
        &pm_studio::contracts::digest(b"demo")[..20]
    ));
    fs::create_dir_all(&canvas_dir).unwrap();
    let lock = canvas_dir.join("writing.lock");
    fs::write(
        &lock,
        json!({"pid": 99999999u64, "started_at": 1, "token": "dead"}).to_string(),
    )
    .unwrap();
    let started = std::time::Instant::now();
    let edited = project.call(
        "design_edit",
        json!({"directory":"demo","schema_version":1,"revision":revision,"fingerprint":fingerprint,
            "change":{"action":"edit","file":"index.html","selector":"#a","text":"A2","hash":hash}}),
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(
        fs::read_to_string(root.join("demo/index.html"))
            .unwrap()
            .contains("A2")
    );

    // 不同文件并发：scope=file 只校验目标文件摘要，即使全局 revision 已过期也能落盘。
    let next_hash = edited["hashes"]["index.html"].as_str().unwrap().to_owned();
    let scoped = project.call(
        "design_edit",
        json!({"directory":"demo","schema_version":1,"scope":"file",
            "file_hashes":{"index.html": next_hash},
            "change":{"action":"edit","file":"index.html","selector":"#b","text":"B2","hash":next_hash}}),
    );
    assert!(
        fs::read_to_string(root.join("demo/index.html"))
            .unwrap()
            .contains("B2")
    );
    let stale = api::execute(
        root,
        "design_edit",
        json!({"directory":"demo","schema_version":1,"scope":"file",
            "file_hashes":{"index.html": "0".repeat(64)},
            "change":{"action":"edit","file":"index.html","selector":"#c","text":"C2"}}),
    );
    assert!(stale.is_err());

    // 并发 addBoard：同一旧快照两次 scope=file 调用，board-N 在锁内分配且两个 canvas.json 条目都保留。
    let _ = scoped;
    for _ in 0..2 {
        project.call(
            "design_edit",
            json!({"directory":"demo","schema_version":1,"scope":"file","file_hashes":{},
                "change":{"action":"addBoard","title":"新板","width":800,"height":600}}),
        );
    }
    let config: Value =
        serde_json::from_str(&fs::read_to_string(root.join("demo/canvas.json")).unwrap()).unwrap();
    let files: Vec<_> = config["pages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|page| page["file"].as_str())
        .collect();
    assert!(files.contains(&"board-1.html") && files.contains(&"board-2.html"));
    assert!(root.join("demo/board-1.html").is_file() && root.join("demo/board-2.html").is_file());
}

#[test]
fn canvas_design_checkpoints_undo_isolation_and_lock_guards_hold() {
    let project = Project::new();
    let root = project.root();
    fs::create_dir(root.join("demo")).unwrap();
    fs::write(
        root.join("demo/index.html"),
        "<!doctype html><html><body><div id=\"a\" style=\"--pm-locked:1\"><span id=\"child\">x</span></div><div id=\"b\">B</div></body></html>",
    )
    .unwrap();
    let read = project.call(
        "design_read",
        json!({"directory":"demo","file":"index.html"}),
    );
    let locked = api::execute(
        root,
        "design_edit",
        json!({"directory":"demo","schema_version":1,"revision":read["revision"],"fingerprint":read["fingerprint"],
            "change":{"action":"edit","file":"index.html","selector":"#child","text":"不能改","hash":read["hash"]}}),
    );
    assert_eq!(locked.unwrap_err().code, "ELEMENT_LOCKED");

    let unlocked = project.call(
        "design_read",
        json!({"directory":"demo","file":"index.html","selector":"#b"}),
    );
    let batch = project.call(
        "design_edit",
        json!({"directory":"demo","schema_version":1,"revision":unlocked["revision"],"fingerprint":unlocked["fingerprint"],
            "change":{"action":"batch","ops":[
                {"action":"edit","file":"index.html","selector":"#b","text":"B2","hash":unlocked["hash"]},
                {"action":"addBoard","file":"new.html","title":"新板","width":800,"height":600,"body_html":"<main id=\"m\">新</main>"}
            ]}}),
    );
    let group = batch["group_id"].as_str().unwrap().to_owned();
    assert_eq!(batch["rollback_available"], true);
    assert!(root.join("demo/new.html").is_file());
    let undone = project.call(
        "design_edit",
        json!({"directory":"demo","schema_version":1,"revision":batch["revision"],"fingerprint":batch["fingerprint"],
            "change":{"action":"undoGroup","group_id":group}}),
    );
    assert!(undone["undone_group"].is_string());
    assert!(!root.join("demo/new.html").exists());
    assert!(
        !fs::read_to_string(root.join("demo/index.html"))
            .unwrap()
            .contains("B2")
    );
    assert!(
        !fs::read_to_string(root.join("demo/canvas.json"))
            .unwrap()
            .contains("new.html")
    );

    // 单步 AI 编辑不占 16 个检查点槽位。
    let slots_before = undone["checkpoints"].as_array().unwrap().len();
    let single = project.call(
        "design_edit",
        json!({"directory":"demo","schema_version":1,"revision":undone["revision"],"fingerprint":undone["fingerprint"],
            "change":{"action":"edit","file":"index.html","selector":"#b","text":"B3","hash":undone["hashes"]["index.html"]}}),
    );
    assert!(single.get("group_id").is_none());
    assert_eq!(
        single["checkpoints"].as_array().unwrap().len(),
        slots_before
    );

    // group_id 所有权：不同 actor 不能复用同一检查点。
    let g = project.call(
        "design_edit",
        json!({"directory":"demo","schema_version":1,"revision":single["revision"],"fingerprint":single["fingerprint"],
            "actor":{"id":"agent-a","name":"甲"},"group_id":"grp-owner-x",
            "change":{"action":"edit","file":"index.html","selector":"#b","text":"B4","hash":single["hashes"]["index.html"]}}),
    );
    let mismatch = api::execute(
        root,
        "design_edit",
        json!({"directory":"demo","schema_version":1,"revision":g["revision"],"fingerprint":g["fingerprint"],
            "actor":{"id":"agent-b","name":"乙"},"group_id":"grp-owner-x",
            "change":{"action":"edit","file":"index.html","selector":"#b","text":"B5","hash":g["hashes"]["index.html"]}}),
    );
    assert_eq!(mismatch.unwrap_err().code, "GROUP_OWNERSHIP_MISMATCH");
}

#[test]
fn design_measure_validates_paths_and_reports_real_browser_geometry_when_available() {
    let project = Project::new();
    let root = project.root();
    fs::create_dir(root.join("demo")).unwrap();
    fs::write(
        root.join("demo/index.html"),
        "<!doctype html><html><body style=\"margin:0\"><div id=\"wide\" style=\"width:2400px;height:40px\">很宽</div><p id=\"tiny\" style=\"font-size:8px;margin:0\">小字</p><button id=\"bare\"></button></body></html>",
    )
    .unwrap();
    let rejected = api::execute(
        root,
        "design_measure",
        json!({"directory":"demo","file":"index.html","screenshot_path":"demo/shot.png"}),
    )
    .unwrap_err();
    assert_eq!(rejected.code, "PATH_REJECTED");
    let escaped = api::execute(
        root,
        "design_measure",
        json!({"directory":"demo","file":"index.html","screenshot_path":"../shot.png"}),
    )
    .unwrap_err();
    assert_eq!(escaped.code, "PATH_REJECTED");
    assert_eq!(
        api::execute(
            root,
            "design_measure",
            json!({"directory":"demo","file":"index.html","selectors":[""]})
        )
        .unwrap_err()
        .code,
        "INVALID_INPUT"
    );

    let result = pm_studio::observability::execute(
        root,
        "design_measure",
        json!({"directory":"demo","file":"index.html","run_id":"measure-run-1","selectors":["#wide","#tiny","#bare"],"viewport":[1280,800]}),
        pm_studio::observability::Invocation {
            transport: "cli",
            client: None,
            request_id: None,
        },
    );
    match result {
        Ok(value) => {
            assert_eq!(value["viewport"]["width"], 1280);
            assert_eq!(value["horizontal_overflow"], true);
            let codes: Vec<&str> = value["issues"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|issue| issue["code"].as_str())
                .collect();
            assert!(codes.contains(&"HORIZONTAL_OVERFLOW"));
            assert!(codes.contains(&"SMALL_FONT"));
            assert!(codes.contains(&"UNNAMED_CONTROL"));
            let log =
                fs::read_to_string(root.join(".pm-studio/runtime/observability/events.jsonl"))
                    .unwrap();
            assert!(log.contains("design_measure") && log.contains("measure-run-1"));
        }
        Err(error) => assert_eq!(error.code, "MEASURE_UNAVAILABLE"),
    }
}

#[test]
fn design_requests_claim_lease_cancel_and_observability_hold() {
    let project = Project::new();
    let root = project.root();
    fs::create_dir(root.join("demo")).unwrap();
    fs::write(
        root.join("demo/index.html"),
        "<!doctype html><html><body><h1 id=\"t\">标题</h1></body></html>",
    )
    .unwrap();
    let file_hash =
        digest("<!doctype html><html><body><h1 id=\"t\">标题</h1></body></html>".as_bytes());
    let canvas = root.join(format!(".pm-studio/canvas/{}", &digest(b"demo")[..20]));
    fs::create_dir_all(&canvas).unwrap();
    let request = |id: &str| {
        json!({"id":id,"status":"pending","file":"index.html","board_id":"index.html",
            "file_hash":file_hash.clone(),"targets":[{"selector":"#t"}],"prompt":"请改标题","snippet":"",
            "created_at":1,"actor":"human","run_id":null,"lease_expires_at":null,
            "group_id":null,"resolution_note":null})
    };
    fs::write(
        canvas.join("requests.json"),
        json!({"version":1,"requests":[request("req-one"),request("req-two"),request("req-three")]}).to_string(),
    )
    .unwrap();
    let listed = project.call(
        "design_requests",
        json!({"directory":"demo","action":"list","status":"pending"}),
    );
    assert_eq!(listed["requests"].as_array().unwrap().len(), 3);

    let claimed = project.call(
        "design_requests",
        json!({"directory":"demo","action":"claim","id":"req-one","actor":"agent-a","run_id":"run-one"}),
    );
    assert_eq!(claimed["request"]["status"], "claimed");
    assert_eq!(claimed["stale"], false);
    assert_eq!(claimed["resolved_targets"][0]["ok"], true);
    assert!(!claimed["subtree"].as_array().unwrap().is_empty());
    assert_eq!(claimed["file_hash"], file_hash);
    let again = api::execute(
        root,
        "design_requests",
        json!({"directory":"demo","action":"claim","id":"req-one","actor":"agent-b","run_id":"run-two"}),
    )
    .unwrap_err();
    assert_eq!(again.code, "REQUEST_ALREADY_CLAIMED");

    let wrong = api::execute(
        root,
        "design_requests",
        json!({"directory":"demo","action":"complete","id":"req-one","run_id":"run-other","group_id":"grp-1"}),
    )
    .unwrap_err();
    assert_eq!(wrong.code, "REQUEST_NOT_OWNED");
    let done = project.call(
        "design_requests",
        json!({"directory":"demo","action":"complete","id":"req-one","run_id":"run-one","group_id":"grp-1","note":"改好了"}),
    );
    assert_eq!(done["request"]["status"], "done");

    // 租约超时后可被另一个 run 重领，原认领者迟到 complete 返回 REQUEST_NOT_OWNED。
    let claimed_two = project.call(
        "design_requests",
        json!({"directory":"demo","action":"claim","id":"req-two","actor":"agent-a","run_id":"run-a"}),
    );
    assert_eq!(claimed_two["request"]["status"], "claimed");
    let mut state: Value =
        serde_json::from_str(&fs::read_to_string(canvas.join("requests.json")).unwrap()).unwrap();
    for row in state["requests"].as_array_mut().unwrap() {
        if row["id"] == "req-two" {
            row["lease_expires_at"] = json!(1);
        }
    }
    fs::write(canvas.join("requests.json"), state.to_string()).unwrap();
    let reclaimed = project.call(
        "design_requests",
        json!({"directory":"demo","action":"claim","id":"req-two","actor":"agent-b","run_id":"run-b"}),
    );
    assert_eq!(reclaimed["request"]["run_id"], "run-b");
    let late = api::execute(
        root,
        "design_requests",
        json!({"directory":"demo","action":"complete","id":"req-two","run_id":"run-a","group_id":"grp-2"}),
    )
    .unwrap_err();
    assert_eq!(late.code, "REQUEST_NOT_OWNED");

    // 取消后 complete 返回 REQUEST_CANCELLED。
    let claimed_three = project.call(
        "design_requests",
        json!({"directory":"demo","action":"claim","id":"req-three","actor":"agent-c","run_id":"run-c"}),
    );
    assert_eq!(claimed_three["request"]["status"], "claimed");
    let cancelled = project.call(
        "design_requests",
        json!({"directory":"demo","action":"cancel","id":"req-three"}),
    );
    assert_eq!(cancelled["request"]["status"], "cancelled");
    let after_cancel = api::execute(
        root,
        "design_requests",
        json!({"directory":"demo","action":"complete","id":"req-three","run_id":"run-c","group_id":"grp-3"}),
    )
    .unwrap_err();
    assert_eq!(after_cancel.code, "REQUEST_CANCELLED");

    // observability 记录显式 run_id
    let _ = pm_studio::observability::execute(
        root,
        "design_requests",
        json!({"directory":"demo","action":"list","run_id":"run-observable-1"}),
        pm_studio::observability::Invocation {
            transport: "cli",
            client: None,
            request_id: None,
        },
    )
    .unwrap();
    let log =
        fs::read_to_string(root.join(".pm-studio/runtime/observability/events.jsonl")).unwrap();
    assert!(log.contains("design_requests") && log.contains("run-observable-1"));
}

#[test]
fn design_generation_without_requests_file_skips_lease_renewal_quickly() {
    let project = Project::new();
    let root = project.root();
    fs::create_dir(root.join("demo")).unwrap();
    fs::write(root.join("demo/index.html"), "<h1>画板</h1>").unwrap();
    let requests = root.join(format!(
        ".pm-studio/canvas/{}/requests.json",
        &pm_studio::contracts::digest(b"demo")[..20]
    ));
    assert!(!requests.exists());
    let started = std::time::Instant::now();
    for index in 0..7 {
        project.call(
            "design_generation",
            json!({
                "directory": "demo",
                "run_id": format!("renew-{index}"),
                "phase": "begin",
                "files": ["index.html"]
            }),
        );
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "无 requests.json 时 design_generation 应走早退快路径，实际耗时 {elapsed:?}"
    );
    assert!(!requests.exists(), "早退路径不得创建空 requests.json");
}
