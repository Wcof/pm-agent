use super::*;

#[test]
fn prototype_content_requires_renderable_business_text_and_controls() {
    use pm_studio::delivery::prototype::{PrototypePlan, inspect};
    let plan: PrototypePlan = serde_json::from_value(json!({"design_basis":"商城","tokens":{"text":"#111"},"pages":[
        {"id":"shop","primary_job":"购买商品","trace_refs":["user"],"required_text":["茶杯"],"actions":["购买"],"states":["有库存"]}
    ]})).unwrap();
    for content in [
        "<section data-trace-page='shop'><script>茶杯</script><button data-trace-ref='user'>购买</button></section>",
        "<section data-trace-page='shop'><div hidden><article data-trace-ref='user'>茶杯</article></div></section>",
        "<section data-trace-page='shop'><article aria-hidden='true' data-trace-ref='user'>茶杯</article></section>",
    ] {
        assert!(!inspect(content, &plan).unwrap().is_empty());
    }
    assert!(inspect("<section data-trace-page='shop'><article data-trace-ref='user'>茶杯<button>购买</button></article></section>", &plan).unwrap().is_empty());
}

#[test]
fn prototype_bundle_checks_each_page_and_invalidates_when_supporting_files_change() {
    let mut project = Project::new();
    project.changes(vec![source("user", "user_statement", "商城原型")], vec![
        json!({"path":"product/pm/artifacts/index.html","content":"<main>商城入口</main>"}),
        json!({"path":"product/pm/artifacts/shop.html","content":"<section data-trace-page='shop'><article data-trace-ref='user'>茶杯<button>购买</button></article></section>"}),
        json!({"path":"product/pm/artifacts/checkout.html","content":"<section data-trace-page='checkout'><form data-trace-ref='user'>订单<button>提交</button></form></section>"}),
        json!({"path":"product/pm/artifacts/style.css","content":"body {color: #111}"}),
        json!({"path":"product/pm/artifacts/review.txt","content":"独立评阅夹具，全部计划检查通过"}),
    ]);
    let mut register = json!({"id":"bundle","kind":"prototype","path":"product/pm/artifacts/index.html",
    "supporting_files":["product/pm/artifacts/style.css"],"prototype_pages":{"shop":"product/pm/artifacts/shop.html","checkout":"product/pm/artifacts/checkout.html"},
    "inputs":["user"],"checks":[],"prototype_plan":{"design_basis":"简洁商城","tokens":{"text":"#111"},"pages":[
        {"id":"shop","primary_job":"浏览商品","trace_refs":["user"],"required_text":["茶杯"],"actions":["购买"],"states":["库存充足"]},
        {"id":"checkout","primary_job":"提交订单","trace_refs":["user"],"required_text":["订单"],"actions":["提交"],"states":["提交成功"]}
    ]}});
    plan_fixture(&mut register);
    let isolated = "product/pm/artifacts/rooms";
    let dir = project.root().join(isolated);
    fs::create_dir_all(dir.join("assets")).unwrap();
    for file in ["index.html", "shop.html", "checkout.html", "style.css"] {
        fs::copy(dir.parent().unwrap().join(file), dir.join(file)).unwrap();
    }
    let mut rooms = register.clone();
    rooms["id"] = json!("rooms");
    rooms["path"] = json!(format!("{isolated}/index.html"));
    rooms["prototype_pages"] = json!({"shop":format!("{isolated}/shop.html"), "checkout":format!("{isolated}/checkout.html")});
    rooms["supporting_files"] = json!([]);
    fs::write(dir.join("assets/icon.svg"), "<svg/>").unwrap();
    project.write("artifact_register", rooms.clone());
    let mut delivery = contract("deliver", "project", "model_first");
    delivery["artifacts"] = json!(["rooms"]);
    project.write(
        "task_start",
        json!({"id":"room-review","contract":delivery}),
    );
    let snapshot = project.call("artifact_status", json!({"id":"rooms","verbose":true}));
    let resumed = project.call("task_resume", json!({"id":"room-review"}));
    let args = resumed["delivery_status"]["rooms"]["design_snapshot"].clone();
    assert_eq!(args, json!({"directory":isolated}));
    let revision = project.revision();
    let design = project.call("design_snapshot", args);
    assert_eq!(project.revision(), revision);
    // 依赖目录和构建缓存可超过项目容量，不能挤占原型或接续任务的空间。
    for folder in [".cache", "assets/node_modules"] {
        fs::create_dir_all(dir.join(folder)).unwrap();
        fs::File::create(dir.join(folder).join("ignored.js"))
            .unwrap()
            .set_len(65 * 1024 * 1024)
            .unwrap();
    }
    assert_eq!(
        project.call("design_snapshot", json!({"directory":isolated})),
        design
    );
    assert_eq!(
        project.call("artifact_status", json!({"id":"rooms","verbose":true})),
        snapshot
    );
    assert_eq!(
        project.call("task_resume", json!({"id":"room-review"}))["project_revision"],
        revision
    );
    // 普通隐藏文件仍有业务修订保护，且不会发布入画布。
    fs::write(dir.join(".draft.json"), "draft").unwrap();
    assert_ne!(project.revision(), revision);
    assert_eq!(
        project.call("design_snapshot", json!({"directory":isolated})),
        design
    );
    for file in design["files"].as_array().unwrap() {
        assert!(
            snapshot["manifest"]["file_digests"][format!("{isolated}/{}", file.as_str().unwrap())]
                .is_string()
        );
    }
    assert!(
        snapshot["manifest"]["file_digests"][format!("{isolated}/assets/icon.svg")].is_string()
    );
    for name in [
        "new.html",
        "assets/theme.css",
        "assets/icon.svg",
        "assets/photo.PNG",
        "app.mjs",
    ] {
        fs::write(dir.join(name), "changed").unwrap();
        let stale = project.call("artifact_status", json!({"id":"rooms"}));
        assert!(
            stale["stale_inputs"]
                .as_array()
                .unwrap()
                .contains(&json!(format!("{isolated}/{name}")))
        );
        project.write("artifact_register", rooms.clone());
    }
    fs::remove_file(dir.join("assets/icon.svg")).unwrap();
    assert_eq!(
        project.call("artifact_status", json!({"id":"rooms"}))["current"],
        false
    );
    project.write("artifact_register", rooms);
    fs::write(dir.join(".cache.json"), "unrelated").unwrap();
    fs::write(
        dir.parent().unwrap().join("separate-evidence.png"),
        "screenshot",
    )
    .unwrap();
    assert_eq!(
        project.call("artifact_status", json!({"id":"rooms"}))["current"],
        true
    );
    project.write("artifact_register", register.clone());
    let state = project.call("artifact_status", json!({"id":"bundle"}));
    assert_eq!(state["passed"], false);
    let reports = [
        "browser_interaction",
        "accessibility",
        "business_content",
        "visual",
        "layout",
    ]
    .into_iter()
    .map(|check| {
        project.report(
            "bundle",
            check,
            "passed",
            vec![(check, json!("fixture-observed"))],
        )
    })
    .collect::<Vec<_>>();
    project.write("artifact_check", json!({"id":"bundle","reports":reports}));
    assert_eq!(
        project.call("artifact_status", json!({"id":"bundle"}))["passed"],
        true
    );
    let canvas = "product/pm/artifacts/canvas.json";
    fs::write(project.root().join(canvas), r#"{"version":1}"#).unwrap();
    let added = project.call("artifact_status", json!({"id":"bundle"}));
    assert_eq!(added["passed"], false);
    assert!(
        added["stale_inputs"]
            .as_array()
            .unwrap()
            .contains(&json!(canvas))
    );
    project.write("artifact_register", register.clone());
    let registered = project.call("artifact_status", json!({"id":"bundle","verbose":true}));
    assert_eq!(registered["current"], true);
    assert!(registered["manifest"]["file_digests"][canvas].is_string());
    fs::write(
        project.root().join(canvas),
        r#"{"version":1,"title":"新版"}"#,
    )
    .unwrap();
    let modified = project.call("artifact_status", json!({"id":"bundle"}));
    assert!(
        modified["stale_inputs"]
            .as_array()
            .unwrap()
            .contains(&json!(canvas))
    );
    assert_eq!(api::execute(project.root(), "artifact_check", json!({"operation_id":"stale-canvas","expected_revision":project.revision(),"input":{"id":"bundle","reports":[]}})).unwrap_err().code, "STALE_ARTIFACT");
    fs::remove_file(project.root().join(canvas)).unwrap();
    let removed = project.call("artifact_status", json!({"id":"bundle"}));
    assert!(
        removed["stale_inputs"]
            .as_array()
            .unwrap()
            .contains(&json!(canvas))
    );
    project.write("artifact_register", register.clone());
    fs::write(
        project.root().join("product/pm/artifacts/style.css"),
        "body {color: #fff}",
    )
    .unwrap();
    let changed = project.call("artifact_status", json!({"id":"bundle"}));
    assert_eq!(changed["passed"], false);
    assert!(
        changed["stale_inputs"]
            .as_array()
            .unwrap()
            .contains(&json!("product/pm/artifacts/style.css"))
    );
    assert_eq!(api::execute(project.root(), "artifact_check", json!({"operation_id":"stale-bundle","expected_revision":project.revision(),"input":{"id":"bundle","reports":[]}})).unwrap_err().code, "STALE_ARTIFACT");
    fs::write(
        project.root().join("product/pm/artifacts/checkout.html"),
        "<nav>订单</nav>",
    )
    .unwrap();
    project.write("artifact_register", register);
    project.write("artifact_check", json!({"id":"bundle","reports":[]}));
    let failed = project.call("artifact_status", json!({"id":"bundle"}));
    assert!(
        failed["missing_or_failed_checks"]
            .as_array()
            .unwrap()
            .contains(&json!("content"))
    );
}

#[test]
fn prototype_shell_and_missing_browser_evidence_cannot_pass() {
    let mut project = Project::new();
    project.changes(vec![source("user","user_statement","商城商品与购物车")],vec![json!({"path":"product/pm/artifacts/shop.html","content":"<section data-trace-page='shop'><span data-trace-ref='user'>TODO</span></section>"})]);
    let mut register = json!({"id":"demo","kind":"prototype","path":"product/pm/artifacts/shop.html","inputs":["user"],"checks":[],"prototype_plan":{"design_basis":"用户要求简洁商城","tokens":{"text":"#111111"},"pages":[{"id":"shop","primary_job":"浏览商品并加入购物车","trace_refs":["user"],"required_text":["茶杯"],"actions":["加入购物车"],"states":["购物车为空","已加入"]}]}});
    plan_fixture(&mut register);
    project.write("artifact_register", register.clone());
    project.write("artifact_check", json!({"id":"demo","reports":[]}));
    assert_eq!(
        project.call("artifact_status", json!({"id":"demo"}))["passed"],
        false
    );
    fs::write(project.root().join("product/pm/artifacts/shop.html"),"<section data-trace-page='shop'><article data-trace-ref='user'>茶杯<button>加入购物车</button></article></section>").unwrap();
    project.write("artifact_register", register);
    project.write("artifact_check", json!({"id":"demo","reports":[]}));
    let state = project.call("artifact_status", json!({"id":"demo"}));
    assert_eq!(state["passed"], false);
    assert!(
        state["missing_or_failed_checks"]
            .as_array()
            .unwrap()
            .contains(&json!("browser_interaction"))
    );
    assert!(
        !state["missing_or_failed_checks"]
            .as_array()
            .unwrap()
            .contains(&json!("content"))
    );
    let report = json!({"target_digest":state["manifest"]["artifact_digest"],"executor":"browser","check":"browser_interaction","status":"passed","evidence":["missing.json"],"limitations":[]});
    let request = json!({"operation_id":"fake-report","expected_revision":project.revision(),"input":{"id":"demo","reports":[report]}});
    assert_eq!(
        api::execute(project.root(), "artifact_check", request)
            .unwrap_err()
            .code,
        "IO_ERROR"
    );
}

#[test]
fn visual_review_requires_bound_screenshots_states_and_observations() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "商城商品与购物车")],
        vec![json!({"path":"product/pm/artifacts/shop.html","content":"<section data-trace-page='shop'><article data-trace-ref='user'>茶杯<button>加入购物车</button></article></section>"})],
    );
    let mut register = json!({"id":"demo","kind":"prototype","path":"product/pm/artifacts/shop.html","inputs":["user"],"checks":[],"prototype_plan":{"design_basis":"用户要求简洁商城","tokens":{"text":"#111111"},"pages":[{"id":"shop","primary_job":"浏览商品并加入购物车","trace_refs":["user"],"required_text":["茶杯"],"actions":["加入购物车"],"states":["购物车为空","已加入"]}]}});
    plan_fixture(&mut register);
    project.write("artifact_register", register);
    let report = project.report(
        "demo",
        "visual",
        "passed",
        vec![("visual", json!("fixture-observed"))],
    );
    let path = project.root().join("product/pm/artifacts/demo-visual.log");
    let valid: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for (operation, pointer, value) in [
        ("geometry-only", "/observations/visual_reviews", Value::Null),
        ("no-picture", "/attachments", json!([])),
        (
            "empty-review",
            "/observations/visual_reviews/0/observation",
            json!(" "),
        ),
        (
            "wrong-design",
            "/observations/visual_reviews/0/design_ref",
            json!("unused-library"),
        ),
        (
            "wrong-state",
            "/observations/visual_reviews/0/state",
            json!("not-in-plan"),
        ),
        (
            "wrong-viewport",
            "/observations/visual_reviews/0/viewport",
            json!("mobile"),
        ),
        ("no-states", "/observations/visual_reviews", json!([])),
        (
            "partial-states",
            "/observations/visual_reviews",
            json!([valid["observations"]["visual_reviews"][0]]),
        ),
        (
            "open-blocker",
            "/observations/visual_reviews/0/blockers",
            json!(["状态文字不可见"]),
        ),
    ] {
        let mut log = valid.clone();
        *log.pointer_mut(pointer).unwrap() = value;
        fs::write(&path, serde_json::to_vec(&log).unwrap()).unwrap();
        assert_eq!(
            api::execute(project.root(), "artifact_check", json!({"operation_id":operation,"expected_revision":project.revision(),"input":{"id":"demo","reports":[report]}})).unwrap_err().code,
            "INVALID_EVIDENCE",
            "{operation}"
        );
    }
    let mut blocked = valid.clone();
    blocked["observations"]["visual_reviews"][0]["blockers"] = json!(["状态文字不可见"]);
    fs::write(&path, serde_json::to_vec(&blocked).unwrap()).unwrap();
    let mut failed = report.clone();
    failed["status"] = json!("failed");
    project.write("artifact_check", json!({"id":"demo","reports":[failed]}));
    assert!(
        project.call("artifact_status", json!({"id":"demo"}))["missing_or_failed_checks"]
            .as_array()
            .unwrap()
            .contains(&json!("visual"))
    );
    let screenshot = project
        .root()
        .join(valid["attachments"][0].as_str().unwrap());
    let png = fs::read(&screenshot).unwrap();
    {
        let mut writer = png::Encoder::new(fs::File::create(&screenshot).unwrap(), 1, 1)
            .write_header()
            .unwrap();
        writer.write_image_data(&[0]).unwrap();
        writer.finish().unwrap();
    }
    fs::write(&path, serde_json::to_vec(&valid).unwrap()).unwrap();
    let size_error = api::execute(project.root(), "artifact_check", json!({"operation_id":"wrong-visual-size","expected_revision":project.revision(),"input":{"id":"demo","reports":[report]}})).unwrap_err();
    assert_eq!(size_error.code, "INVALID_EVIDENCE");
    assert!(
        size_error.message.contains("expected="),
        "{}",
        size_error.message
    );
    assert!(
        size_error.message.contains("actual=1x1"),
        "{}",
        size_error.message
    );
    assert!(
        size_error.message.contains("截图与登记视口尺寸不符"),
        "{}",
        size_error.message
    );
    fs::write(&screenshot, "0 elements outside the board").unwrap();
    fs::write(&path, serde_json::to_vec(&valid).unwrap()).unwrap();
    assert_eq!(api::execute(project.root(), "artifact_check", json!({"operation_id":"log-as-image","expected_revision":project.revision(),"input":{"id":"demo","reports":[report]}})).unwrap_err().code, "INVALID_EVIDENCE");
    fs::write(&screenshot, &png[..24]).unwrap();
    assert_eq!(api::execute(project.root(), "artifact_check", json!({"operation_id":"header-as-image","expected_revision":project.revision(),"input":{"id":"demo","reports":[report]}})).unwrap_err().code, "INVALID_EVIDENCE");
    fs::write(&screenshot, &png[..png.len() - 12]).unwrap();
    assert_eq!(api::execute(project.root(), "artifact_check", json!({"operation_id":"missing-iend","expected_revision":project.revision(),"input":{"id":"demo","reports":[report]}})).unwrap_err().code, "INVALID_EVIDENCE");
    let mut damaged = png.clone();
    let data = damaged
        .windows(4)
        .position(|marker| marker == b"IDAT")
        .unwrap()
        + 4;
    damaged[data] ^= 1;
    fs::write(&screenshot, damaged).unwrap();
    assert_eq!(api::execute(project.root(), "artifact_check", json!({"operation_id":"damaged-data","expected_revision":project.revision(),"input":{"id":"demo","reports":[report]}})).unwrap_err().code, "INVALID_EVIDENCE");
    fs::write(&screenshot, png).unwrap();
    project.write("artifact_check", json!({"id":"demo","reports":[report]}));
    assert!(
        !project.call("artifact_status", json!({"id":"demo"}))["missing_or_failed_checks"]
            .as_array()
            .unwrap()
            .contains(&json!("visual"))
    );
    let unavailable = project.report(
        "demo",
        "visual",
        "unavailable",
        vec![("visual", Value::Null)],
    );
    project.write(
        "artifact_check",
        json!({"id":"demo","reports":[unavailable]}),
    );
    assert!(
        project.call("artifact_status", json!({"id":"demo"}))["missing_or_failed_checks"]
            .as_array()
            .unwrap()
            .contains(&json!("visual"))
    );
}

#[test]
fn evidence_modification_invalidates_a_previous_check() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "商城规则")],
        vec![
            json!({"path":"product/pm/artifacts/spec.md","content":"商城规则"}),
            json!({"path":"product/pm/artifacts/review.txt","content":"逐条核对规则通过"}),
        ],
    );
    project.write("artifact_register",json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}));
    project.review_document("spec");
    assert_eq!(
        project.call("artifact_status", json!({"id":"spec"}))["passed"],
        true
    );
    fs::write(
        project
            .root()
            .join("product/pm/artifacts/spec-business_review.log"),
        "检查失败",
    )
    .unwrap();
    assert_eq!(
        project.call("artifact_status", json!({"id":"spec"}))["passed"],
        false
    );
}

#[test]
fn independent_observations_cannot_be_overridden_by_a_success_report() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "新应用返回后仍可见")],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"新应用返回后仍可见"})],
    );
    project.write("artifact_register", json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":[],"verification_cases":[{"id":"visible","check":"business_review","procedure":"检查创建后真实观察","expected":"app-1","covers":[]}]}));
    let report = project.report(
        "spec",
        "business_review",
        "passed",
        vec![("visible", json!("missing"))],
    );
    let report_path = project.root().join(report["evidence"][0].as_str().unwrap());
    let mut execution: Value = serde_json::from_slice(&fs::read(&report_path).unwrap()).unwrap();
    execution["results"][0]["actual"] = json!({"value":true});
    fs::write(&report_path, serde_json::to_vec(&execution).unwrap()).unwrap();
    let request = |operation: &str, report: Value| json!({"operation_id":operation,"expected_revision":project.revision(),"input":{"id":"spec","reports":[report]}});
    assert_eq!(
        api::execute(project.root(), "artifact_check", request("forged", report))
            .unwrap_err()
            .code,
        "INVALID_EVIDENCE"
    );

    let report = project.report(
        "spec",
        "business_review",
        "passed",
        vec![("visible", json!("app-1"))],
    );
    let log_path = project
        .root()
        .join("product/pm/artifacts/spec-business_review.log");
    let valid: Value = serde_json::from_slice(&fs::read(&log_path).unwrap()).unwrap();
    for (operation, pointer, value) in [
        ("error-hidden", "/errors", json!(["创建后页面没有该应用"])),
        ("wrong-object", "/case_id", json!("other")),
        ("wrong-digest", "/target_digest", json!("old")),
        ("missing-observation", "/observations", json!({})),
    ] {
        let mut invalid = valid.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        fs::write(&log_path, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert_eq!(
            api::execute(
                project.root(),
                "artifact_check",
                request(operation, report.clone())
            )
            .unwrap_err()
            .code,
            "INVALID_EVIDENCE",
            "{operation}"
        );
    }
    fs::write(&log_path, serde_json::to_vec(&valid).unwrap()).unwrap();
    let mut execution: Value = serde_json::from_slice(&fs::read(&report_path).unwrap()).unwrap();
    execution["results"][0]["evidence"] = report["evidence"].clone();
    fs::write(&report_path, serde_json::to_vec(&execution).unwrap()).unwrap();
    assert_eq!(
        api::execute(
            project.root(),
            "artifact_check",
            request("self-reference", report)
        )
        .unwrap_err()
        .code,
        "INVALID_EVIDENCE"
    );
}

#[test]
fn changed_verification_contract_rejects_old_observations_for_identical_files() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "规则保持确定")],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"规则保持确定"})],
    );
    let mut registration = json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":[],"verification_cases":[{"id":"rule","check":"business_review","procedure":"核对规则正文","expected":"规则保持确定","covers":[]}]});
    project.write("artifact_register", registration.clone());
    let before = project.call("artifact_status", json!({"id":"spec"}))["manifest"].clone();
    let report = project.report(
        "spec",
        "business_review",
        "passed",
        vec![("rule", json!("规则保持确定"))],
    );
    registration["verification_cases"][0]["procedure"] = json!("增加额度耗尽后拒绝调用的核对");
    project.write("artifact_register", registration);
    let after =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    assert_eq!(before["artifact_digest"], after["artifact_digest"]);
    assert_ne!(before["verification_digest"], after["verification_digest"]);
    let mut remapped: pm_studio::delivery::ArtifactManifest =
        serde_json::from_value(after.clone()).unwrap();
    remapped.path = "product/pm/artifacts/other.md".into();
    assert!(pm_studio::delivery::verification::validate_manifest(&remapped).is_err());
    let error = api::execute(project.root(), "artifact_check", json!({"operation_id":"stale-contract","expected_revision":project.revision(),"input":{"id":"spec","reports":[report]}})).unwrap_err();
    assert_eq!(error.code, "INVALID_EVIDENCE");
    let fresh = project.report(
        "spec",
        "business_review",
        "passed",
        vec![("rule", json!("规则保持确定"))],
    );
    project.write("artifact_check", json!({"id":"spec","reports":[fresh]}));
    assert_eq!(
        project.call("artifact_status", json!({"id":"spec"}))["passed"],
        true
    );
}

#[test]
fn boolean_conclusions_empty_steps_and_self_comparisons_are_rejected() {
    use pm_studio::delivery::verification::{VerificationCase, validate_cases};
    let case = json!({"id":"permission","check":"browser_interaction","procedure":"选中只读密钥并尝试写入","covers":[],"expected":{"status":true},"assertions":[{"id":"status","pointer":"/response/text","operator":"equal","operand":{"kind":"literal","value":"403"}}],"steps":[{"action":"open","page":"sandbox"},{"action":"click","selector":"#send"},{"action":"observe","id":"response","selector":"#response","storage_key":null}]});
    let parsed: VerificationCase = serde_json::from_value(case.clone()).unwrap();
    validate_cases(&["browser_interaction".into()], &[parsed], None).unwrap();
    for (pointer, replacement) in [
        ("/assertions/0/operand/value", json!(true)),
        (
            "/assertions/0/operand",
            json!({"kind":"observation","pointer":"/response/text"}),
        ),
        ("/assertions/0/pointer", json!("/not-collected/status")),
        ("/steps", json!([])),
        ("/steps/2/id", json!("_execution")),
    ] {
        let mut invalid = case.clone();
        *invalid.pointer_mut(pointer).unwrap() = replacement;
        let parsed = serde_json::from_value(invalid).unwrap();
        assert!(
            validate_cases(&["browser_interaction".into()], &[parsed], None).is_err(),
            "{pointer}"
        );
    }
    let mut document = case;
    document["check"] = json!("business_review");
    document["steps"] = json!([]);
    document["assertions"][0]["operand"]["value"] = json!({"documented":true});
    assert!(
        validate_cases(
            &["business_review".into()],
            &[serde_json::from_value(document).unwrap()],
            None
        )
        .is_err()
    );
}

#[test]
fn shared_rule_contract_rejects_omissions_drift_and_unbound_files() {
    use pm_studio::delivery::{ArtifactKind, ArtifactManifest, verification::verify_rule_contract};
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "只读密钥不得写入")],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"只读密钥不得写入"})],
    );
    project.write("artifact_register", json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":[]}));
    let manifest: ArtifactManifest = serde_json::from_value(
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone(),
    )
    .unwrap();
    let workspace = Workspace::open(project.root()).unwrap();
    verify_rule_contract(&workspace, &manifest).unwrap();
    for variant in [
        "missing-rule",
        "changed-precondition",
        "missing-contract",
        "unbound-contract",
        "duplicate-definition",
    ] {
        let mut invalid = manifest.clone();
        match variant {
            "missing-rule" => invalid.business_rules.clear(),
            "changed-precondition" => {
                invalid.business_rules[0].precondition = "无需入驻审核".into()
            }
            "missing-contract" => invalid.rule_contract = None,
            "unbound-contract" => {
                invalid
                    .file_digests
                    .remove(manifest.rule_contract.as_ref().unwrap());
            }
            _ => {
                let file = project
                    .root()
                    .join(manifest.rule_contract.as_ref().unwrap());
                let mut rules: Vec<Value> =
                    serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
                rules.push(rules[0].clone());
                fs::write(file, serde_json::to_vec(&rules).unwrap()).unwrap();
            }
        }
        assert!(
            verify_rule_contract(&workspace, &invalid).is_err(),
            "{variant}"
        );
    }
    let mut prototype = manifest.clone();
    prototype.id = "prototype".into();
    prototype.kind = ArtifactKind::Prototype;
    prototype.rule_contract = Some("product/pm/artifacts/different-rules.json".into());
    fs::write(
        project.root().join("product/pm/manifests/prototype.json"),
        serde_json::to_vec(&prototype).unwrap(),
    )
    .unwrap();
    assert_eq!(
        pm_studio::delivery::ensure_delivered(&workspace, &["spec".into(), "prototype".into()])
            .unwrap_err()
            .code,
        "RULE_CONTRACT_MISMATCH"
    );
    drop(workspace);
    assert_eq!(
        project.call("artifact_status", json!({"id":"spec"}))["passed"],
        false
    );
}

#[test]
fn document_and_prototype_can_complete_using_the_same_rule_inventory() {
    let mut project = Project::new();
    project.changes(vec![source("user","user_statement","核对同一规则的文档和原型")], vec![
        json!({"path":"product/pm/artifacts/spec.md","content":"应用状态需要验证"}),
        json!({"path":"product/pm/artifacts/app.html","content":"<main data-trace-page='app'><p data-trace-ref='user'>应用</p><button>创建</button></main>"}),
    ]);
    project.write("artifact_register",json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":[]}));
    project.review_document("spec");
    let document =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    let mut prototype = json!({"id":"app","kind":"prototype","path":"product/pm/artifacts/app.html","inputs":["user"],"checks":[],"rule_contract":document["rule_contract"],"business_rules":document["business_rules"],"prototype_plan":{"design_basis":"桌面应用状态","tokens":{"text":"#111"},"pages":[{"id":"app","primary_job":"创建应用","trace_refs":["user"],"required_text":["应用"],"actions":["创建"],"states":["已创建"]}]}});
    plan_fixture(&mut prototype);
    prototype["verification_cases"][0]["covers"]
        .as_array_mut()
        .unwrap()
        .push(json!("rule:fixture"));
    prototype["business_rules"][0]["success_case"] = json!("browser_interaction");
    project.write("artifact_register", prototype);
    let reports = [
        "browser_interaction",
        "business_content",
        "accessibility",
        "visual",
        "layout",
    ]
    .into_iter()
    .map(|check| {
        project.report(
            "app",
            check,
            "passed",
            vec![(check, json!("fixture-observed"))],
        )
    })
    .collect::<Vec<_>>();
    project.write("artifact_check", json!({"id":"app","reports":reports}));
    let workspace = Workspace::open(project.root()).unwrap();
    pm_studio::delivery::ensure_delivered(&workspace, &["spec".into(), "app".into()]).unwrap();
    drop(workspace);
    let file = project
        .root()
        .join(document["rule_contract"].as_str().unwrap());
    let mut rules: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    rules[0]["effect"] = json!("新增审批前置条件");
    fs::write(file, serde_json::to_vec(&rules).unwrap()).unwrap();
    for id in ["spec", "app"] {
        assert_eq!(
            project.call("artifact_status", json!({"id":id}))["passed"],
            false
        );
    }
}

#[test]
fn review_requires_actual_registered_quotes_and_explanation() {
    let mut project = Project::new();
    project.changes(vec![source("user","user_statement","返回明确状态码")],vec![json!({"path":"product/pm/artifacts/spec.md","content":"POST 成功返回 201，拒绝返回 403"})]);
    project.write("artifact_register", json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":[]}));
    let report = project.report(
        "spec",
        "business_review",
        "passed",
        vec![("document-text", json!("POST 成功返回 201，拒绝返回 403"))],
    );
    let file = project
        .root()
        .join("product/pm/artifacts/spec-business_review.log");
    let valid: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    for (index, (pointer, value)) in [
        ("/observations/citations", json!([])),
        ("/observations/citations/0/quote", json!("POST 返回 200")),
        (
            "/observations/citations/0/path",
            json!("product/pm/artifacts/unregistered.md"),
        ),
        ("/observations/rationale", json!(" ")),
        ("/observations/value", json!(true)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut invalid = valid.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        fs::write(&file, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert_eq!(api::execute(project.root(),"artifact_check",json!({"operation_id":format!("review-{index}"),"expected_revision":project.revision(),"input":{"id":"spec","reports":[report.clone()]}})).unwrap_err().code,"INVALID_EVIDENCE");
    }
    fs::write(file, serde_json::to_vec(&valid).unwrap()).unwrap();
    project.write("artifact_check", json!({"id":"spec","reports":[report]}));
    assert_eq!(
        project.call("artifact_status", json!({"id":"spec"}))["passed"],
        true
    );
}

#[test]
fn business_rules_require_decisions_sources_and_distinct_failure_cases() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "审核需原因并支持重提")],
        vec![
            json!({"path":"product/pm/artifacts/spec.md","content":"驳回必须填写原因；修改后重提"}),
        ],
    );
    project.write("artifact_register", json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":[]}));
    let registered =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    let mut manifest: pm_studio::delivery::ArtifactManifest =
        serde_json::from_value(registered).unwrap();
    let mut failure = manifest.verification_cases[0].clone();
    failure.id = "missing-reason".into();
    manifest.verification_cases.push(failure);
    manifest.business_rules[0].failure_case = Some("missing-reason".into());
    manifest.business_rules[0].no_failure_reason = None;
    pm_studio::delivery::verification::validate_rules(&manifest).unwrap();
    for value in ["unresolved", "unknown"] {
        let mut invalid = serde_json::to_value(&manifest).unwrap();
        invalid["business_rules"][0]["status"] = json!(value);
        let parsed = serde_json::from_value::<pm_studio::delivery::ArtifactManifest>(invalid);
        assert!(
            parsed.is_err()
                || pm_studio::delivery::verification::validate_rules(&parsed.unwrap()).is_err()
        );
    }
    for failure in ["missing", "document-text"] {
        manifest.business_rules[0].failure_case = Some(failure.into());
        assert!(pm_studio::delivery::verification::validate_rules(&manifest).is_err());
    }
    manifest.business_rules[0].failure_case = Some("missing-reason".into());
    manifest.business_rules[0].source_refs = vec!["unregistered".into()];
    assert!(pm_studio::delivery::verification::validate_rules(&manifest).is_err());
}

#[test]
fn desktop_is_default_and_additional_viewports_need_a_requirement_source() {
    use pm_studio::delivery::prototype::{PrototypePlan, validate_plan};
    let mut registration = json!({"prototype_plan":{"design_basis":"桌面应用","tokens":{"text":"#111"},"pages":[{"id":"app","primary_job":"创建应用","trace_refs":["user"],"required_text":["应用"],"actions":["创建"],"states":["已创建"]}]}});
    plan_fixture(&mut registration);
    let mut plan: PrototypePlan =
        serde_json::from_value(registration["prototype_plan"].clone()).unwrap();
    let inputs = std::collections::BTreeMap::from([("user".into(), "digest".into())]);
    assert_eq!(plan.viewports.len(), 1);
    assert_eq!(
        (plan.viewports[0].width, plan.viewports[0].height),
        (1920, 1080)
    );
    validate_plan(&plan, &inputs).unwrap();
    plan.viewports[0].width = 390;
    assert_eq!(
        validate_plan(&plan, &inputs).unwrap_err().code,
        "INVALID_VIEWPORT"
    );
    plan.viewports[0].source_ref = Some("user".into());
    validate_plan(&plan, &inputs).unwrap();
    plan.viewports.push(plan.viewports[0].clone());
    assert!(validate_plan(&plan, &inputs).is_err());
}

#[test]
fn a_layout_boolean_cannot_override_overflow_measurements() {
    let mut project = Project::new();
    project.changes(vec![source("user", "user_statement", "桌面应用")], vec![json!({"path":"product/pm/artifacts/app.html","content":"<main data-trace-page='app'><button data-trace-ref='user'>应用</button></main>"})]);
    let mut registration = json!({"id":"app","kind":"prototype","path":"product/pm/artifacts/app.html","inputs":["user"],"checks":[],"prototype_plan":{"design_basis":"桌面应用","tokens":{"text":"#111"},"pages":[{"id":"app","primary_job":"创建应用","trace_refs":["user"],"required_text":["应用"],"actions":["创建"],"states":["已创建"]}]}});
    plan_fixture(&mut registration);
    project.write("artifact_register", registration);
    let mut report = project.report(
        "app",
        "layout",
        "passed",
        vec![("layout", json!("fixture-observed"))],
    );
    let log_path = project.root().join("product/pm/artifacts/app-layout.log");
    let mut log: Value = serde_json::from_slice(&fs::read(&log_path).unwrap()).unwrap();
    let screenshot = project.root().join(log["attachments"][0].as_str().unwrap());
    let png = fs::read(&screenshot).unwrap();
    fs::write(&screenshot, &png[..24]).unwrap();
    assert_eq!(api::execute(project.root(), "artifact_check", json!({"operation_id":"layout-header","expected_revision":project.revision(),"input":{"id":"app","reports":[report]}})).unwrap_err().code, "INVALID_EVIDENCE");
    fs::write(&screenshot, png).unwrap();
    log["observations"]["layout"][0]["document_width"] = json!(2100);
    fs::write(&log_path, serde_json::to_vec(&log).unwrap()).unwrap();
    assert_eq!(api::execute(project.root(), "artifact_check", json!({"operation_id":"overflow","expected_revision":project.revision(),"input":{"id":"app","reports":[report]}})).unwrap_err().code, "INVALID_EVIDENCE");
    report["status"] = json!("failed");
    project.write("artifact_check", json!({"id":"app","reports":[report]}));
    let state = project.call("artifact_status", json!({"id":"app"}));
    assert!(
        state["missing_or_failed_checks"]
            .as_array()
            .unwrap()
            .contains(&json!("layout"))
    );
}

#[test]
fn registered_bundle_rejects_links_to_an_old_version_even_if_it_exists() {
    let files = std::collections::BTreeMap::from([
        ("pm/artifacts/current.html".into(), "digest".into()),
        ("pm/artifacts/assets/style.css".into(), "digest".into()),
    ]);
    assert!(
        pm_studio::delivery::prototype::inspect_links(
            "<a href='./current.html?app=1'>应用</a><link href='assets/style.css'>",
            "pm/artifacts/current.html",
            &files
        )
        .unwrap()
        .is_empty()
    );
    assert_eq!(
        pm_studio::delivery::prototype::inspect_links(
            "<a href='old.html'>旧应用</a>",
            "pm/artifacts/current.html",
            &files
        )
        .unwrap()
        .len(),
        1
    );
}

#[test]
fn unavailable_sources_and_missing_acceptance_block_completion() {
    let mut project = Project::new();
    let mut missing = source("external", "external_observation", "访问失败");
    missing["source"]["access_status"] = json!("unavailable");
    project.changes(
        vec![
            source("user", "user_statement", "商城"),
            source("model", "model_inference", "商城"),
            missing,
        ],
        vec![],
    );
    project.write(
        "task_start",
        json!({"id":"task","contract":contract("discuss","project","search_first")}),
    );
    project.checkpoint("knowledge", result());
    let mut bad = result();
    bad["assessment"] = assessment();
    bad["assessment"]["external_sources"] = json!(["external"]);
    let request = json!({"operation_id":"bad-source","expected_revision":project.revision(),"input":{"id":"task","task_revision":2,"stage":"synthesis","result":bad}});
    assert_eq!(
        api::execute(project.root(), "task_checkpoint", request)
            .unwrap_err()
            .code,
        "UNVERIFIED_SOURCE"
    );
    let mut synthesis = result();
    synthesis["assessment"] = assessment();
    project.checkpoint("synthesis", synthesis);
    let request = json!({"operation_id":"finish","expected_revision":project.revision(),"input":{"id":"task","task_revision":project.task()["revision"]}});
    assert_eq!(
        api::execute(project.root(), "task_finish", request)
            .unwrap_err()
            .code,
        "ACCEPTANCE_INCOMPLETE"
    );
}
