use super::*;

fn v51_snapshot_dir(root: &Path) -> Vec<(String, String)> {
    fn visit(root: &Path, dir: &Path, rows: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = fs::read_dir(dir).unwrap().filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let kind = entry.file_type().unwrap();
            let rel = entry
                .path()
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if kind.is_symlink() {
                rows.push((rel, "symlink".into()));
            } else if kind.is_dir() {
                visit(root, &entry.path(), rows);
            } else {
                rows.push((rel, digest(&fs::read(entry.path()).unwrap())));
            }
        }
    }
    let mut rows = Vec::new();
    visit(root, root, &mut rows);
    rows
}

#[test]
fn v51_wp0_html_prototype_scan_reports_external_deps_and_spa_risk() {
    let source = tempfile::tempdir().unwrap();
    fs::write(
        source.path().join("index.html"),
        "<!doctype html><html><head><title>控制台首页</title><link rel=\"stylesheet\" href=\"styles.css\"><script src=\"https://cdn.tailwindcss.com\"></script></head><body><h1>控制台</h1><form><input name=\"q\"><button>搜索</button></form><a href=\"orders.html\">订单</a><img src=\"https://cdn.example.com/hero.png\"></body></html>",
    )
    .unwrap();
    fs::write(
        source.path().join("orders.html"),
        "<!doctype html><html><head><title>订单</title></head><body><h1>订单列表</h1><a href=\"index.html\">首页</a></body></html>",
    )
    .unwrap();
    fs::write(
        source.path().join("settings.html"),
        "<!doctype html><html><head><title>设置</title></head><body><h1>设置</h1></body></html>",
    )
    .unwrap();
    fs::write(
        source.path().join("styles.css"),
        ":root{--color-brand:#0055ff;--radius-card:12px}\nbody{background:url(https://cdn.example.com/bg.png)}\n",
    )
    .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hosts", source.path().join("leak.txt")).unwrap();
    let result = api::execute(
        source.path(),
        "project_adopt_scan",
        json!({"source_root": source.path()}),
    )
    .unwrap();
    assert_eq!(result["detected_kind"], "html_prototype");
    assert_eq!(result["summary"]["page_count"], 3);
    assert_eq!(result["summary"]["external_dep_count"], 3);
    assert_eq!(result["summary"]["spa_risk"], false);
    assert_eq!(result["summary"]["files_scanned"], 4);
    let warnings = result["external_dep_warnings"].as_array().unwrap();
    assert!(warnings.iter().any(|warning| warning["kind"] == "script"
        && warning["url"] == "https://cdn.tailwindcss.com"
        && warning["file"] == "index.html"
        && warning["line"] == 1));
    assert!(warnings.iter().any(|warning| warning["kind"] == "css-url"
        && warning["url"] == "https://cdn.example.com/bg.png"
        && warning["file"] == "styles.css"
        && warning["line"] == 2));
    assert!(
        result["design_tokens"]
            .to_string()
            .contains("--color-brand")
    );
    let index = result["pages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|page| page["file"] == "index.html")
        .unwrap();
    assert_eq!(index["title"], "控制台首页");
    assert_eq!(index["h1"], "控制台");
    assert_eq!(index["forms"], 1);
    assert!(index["links"].to_string().contains("orders.html"));
    assert!(!result.to_string().contains("leak.txt"));

    let spa = tempfile::tempdir().unwrap();
    fs::write(
        spa.path().join("app.html"),
        "<!doctype html><html><head><title>单页应用</title></head><body><div id=\"app\"></div><script>function view(){document.body.innerHTML='<p>x</p>';document.body.innerHTML='<p>x</p>';document.body.innerHTML='<p>x</p>';document.body.innerHTML='<p>x</p>';document.body.innerHTML='<p>x</p>';document.body.innerHTML='<p>x</p>';} history.pushState({}, '', '/orders');</script></body></html>",
    )
    .unwrap();
    let result = api::execute(
        spa.path(),
        "project_adopt_scan",
        json!({"source_root": spa.path()}),
    )
    .unwrap();
    assert_eq!(result["detected_kind"], "html_prototype");
    assert_eq!(result["summary"]["spa_risk"], true);
}

#[test]
fn v51_wp0_source_scan_handles_monorepo_backend_clues_and_codegraph() {
    let source = tempfile::tempdir().unwrap();
    fs::create_dir_all(source.path().join("web/src/pages")).unwrap();
    fs::create_dir_all(source.path().join("web/src/router")).unwrap();
    fs::create_dir_all(source.path().join("backend")).unwrap();
    fs::create_dir_all(source.path().join("prisma")).unwrap();
    fs::create_dir_all(source.path().join(".codegraph")).unwrap();
    fs::write(
        source.path().join("web/package.json"),
        r#"{"dependencies":{"react":"^18","tailwindcss":"^3"},"devDependencies":{"vite":"^5"}}"#,
    )
    .unwrap();
    fs::write(
        source.path().join("web/src/pages/Orders.tsx"),
        "export default function Orders(){return null}",
    )
    .unwrap();
    fs::write(
        source.path().join("web/src/router/index.tsx"),
        "export const routes=[{path:'/dashboard'}]",
    )
    .unwrap();
    fs::write(
        source.path().join("backend/openapi.yaml"),
        "openapi: 3.0.0\npaths: {}\n",
    )
    .unwrap();
    fs::write(
        source.path().join("prisma/schema.prisma"),
        "model Order { id Int @id }\n",
    )
    .unwrap();
    fs::write(
        source.path().join("backend/routes.ts"),
        "router.get('/api/orders', handler)",
    )
    .unwrap();
    fs::write(source.path().join(".codegraph/index.json"), "{}").unwrap();
    let result = api::execute(
        source.path(),
        "project_adopt_scan",
        json!({"source_root": source.path()}),
    )
    .unwrap();
    assert_eq!(result["detected_kind"], "source");
    assert_eq!(result["codegraph_available"], true);
    assert_eq!(result["summary"]["frameworks"], json!(["React"]));
    assert_eq!(result["summary"]["ui_libraries"], json!(["Tailwind CSS"]));
    let routes: Vec<String> = result["pages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|page| page["route"].as_str().map(str::to_string))
        .collect();
    assert!(routes.iter().any(|route| route == "/orders"), "{routes:?}");
    assert!(
        routes.iter().any(|route| route == "/dashboard"),
        "{routes:?}"
    );
    let clues = result["backend_clues"].to_string();
    assert!(clues.contains("openapi.yaml"));
    assert!(clues.contains("prisma/schema.prisma"));
    assert!(result["summary"]["backend_clue_count"].as_u64().unwrap() >= 2);
}

#[test]
fn v51_wp0_bind_ingest_check_drift_and_summary_stay_readonly_on_source() {
    let source = tempfile::tempdir().unwrap();
    fs::write(
        source.path().join("index.html"),
        "<!doctype html><html><head><title>控制台首页</title><script src=\"https://cdn.tailwindcss.com\"></script></head><body><h1>控制台</h1><a href=\"orders.html\">订单</a></body></html>",
    )
    .unwrap();
    fs::write(
        source.path().join("orders.html"),
        "<!doctype html><html><head><title>订单</title></head><body><h1>订单列表</h1><a href=\"index.html\">首页</a></body></html>",
    )
    .unwrap();
    fs::write(
        source.path().join("settings.html"),
        "<!doctype html><html><head><title>设置</title></head><body><h1>设置</h1></body></html>",
    )
    .unwrap();
    fs::write(
        source.path().join("styles.css"),
        ":root{--color-brand:#0055ff}\n",
    )
    .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hosts", source.path().join("leak.txt")).unwrap();
    let before = v51_snapshot_dir(source.path());

    let workspace = tempfile::tempdir().unwrap();
    api::execute(
        workspace.path(),
        "project_open",
        json!({"initialize":{"schema_version":1,"id":"adopt","name":"纳管项目","mode":"project","data_root":"pm","personal_roots":[]}}),
    )
    .unwrap();
    let fresh = api::execute(workspace.path(), "project_open", json!({})).unwrap();
    assert!(fresh["summary"].get("adoption").is_none());

    let rejected = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"bind","source_root":"/"}),
    )
    .unwrap_err();
    assert_eq!(rejected.code, "PATH_REJECTED");
    let relative = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"bind","source_root":"../outside"}),
    )
    .unwrap_err();
    assert_eq!(relative.code, "PATH_REJECTED");

    let bound = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"bind","source_root":source.path()}),
    )
    .unwrap();
    assert_eq!(bound["action"], "bind");
    assert_eq!(bound["detected_kind"], "html_prototype");
    assert_eq!(bound["adoption"]["stage"], "bound");
    assert_eq!(bound["adoption"]["same_directory"], false);
    assert_eq!(bound["external_dep_warnings"].as_array().unwrap().len(), 1);
    assert_eq!(
        bound["external_dep_warnings"][0]["url"],
        "https://cdn.tailwindcss.com"
    );
    assert!(workspace.path().join(".pm-studio/adoption.json").is_file());
    assert_eq!(v51_snapshot_dir(source.path()), before);

    let ingested = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap();
    assert_eq!(ingested["ok"], true);
    assert_eq!(ingested["canvas_dir"], "pm/artifacts/prototype");
    assert_eq!(ingested["stage"], "baseline_ingested");
    assert_eq!(ingested["external_dep_count"], 1);
    assert_eq!(ingested["ingested_boards"].as_array().unwrap().len(), 3);
    let canvas_dir = workspace.path().join("pm/artifacts/prototype");
    assert!(canvas_dir.join("canvas.json").is_file());
    assert!(canvas_dir.join("index.html").is_file());
    assert!(canvas_dir.join("styles.css").is_file());
    assert!(!canvas_dir.join("leak.txt").exists());
    let canvas: Value =
        serde_json::from_slice(&fs::read(canvas_dir.join("canvas.json")).unwrap()).unwrap();
    assert_eq!(canvas["version"], 1);
    assert_eq!(canvas["pages"].as_array().unwrap().len(), 3);
    let index_board = ingested["ingested_boards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|board| board["board_file"] == "index.html")
        .unwrap();
    assert_eq!(
        index_board["source_sha256"],
        digest(&fs::read(source.path().join("index.html")).unwrap())
    );
    assert_eq!(index_board["external_dep_count"], 1);
    assert_eq!(v51_snapshot_dir(source.path()), before);

    let summary = api::execute(workspace.path(), "project_open", json!({})).unwrap();
    let adoption = &summary["summary"]["adoption"];
    assert_eq!(adoption["detected_kind"], "html_prototype");
    assert_eq!(adoption["stage"], "baseline_ingested");
    assert_eq!(adoption["source_exists"], true);
    assert_eq!(adoption["source_drifted"], false);
    assert_eq!(adoption["page_count"], 3);
    assert_eq!(adoption["ingested_boards"], 3);
    assert_eq!(adoption["canvas_dir"], "pm/artifacts/prototype");
    assert_eq!(adoption["external_dep_warnings"], 1);
    assert_eq!(adoption["spa_risk"], false);
    assert_eq!(adoption["codegraph_available"], false);
    assert!(
        adoption["next_action"]
            .as_str()
            .unwrap()
            .contains("清理 1 处外链 CDN")
    );

    let adoption_bytes = fs::read(workspace.path().join(".pm-studio/adoption.json")).unwrap();
    let unchanged = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"check_drift"}),
    )
    .unwrap();
    assert_eq!(unchanged["source_drifted"], false);
    assert_eq!(
        fs::read(workspace.path().join(".pm-studio/adoption.json")).unwrap(),
        adoption_bytes
    );
    assert_eq!(v51_snapshot_dir(source.path()), before);

    let orders = source.path().join("orders.html");
    let mut html = fs::read_to_string(&orders).unwrap();
    html.push_str("<p>新增一行</p>");
    fs::write(&orders, html).unwrap();
    let drifted = api::execute(workspace.path(), "project_open", json!({})).unwrap();
    assert_eq!(drifted["summary"]["adoption"]["source_drifted"], true);
    let drift = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"check_drift"}),
    )
    .unwrap();
    assert_eq!(drift["source_drifted"], true);
    assert_eq!(drift["changed"], json!(["orders.html"]));
    assert_eq!(drift["added"], json!([]));
    assert_eq!(drift["removed"], json!([]));

    let refused = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "CANVAS_NOT_EMPTY");
    let overwritten = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","overwrite":true}),
    )
    .unwrap();
    assert_eq!(overwritten["ok"], true);
    assert!(
        fs::read_to_string(canvas_dir.join("orders.html"))
            .unwrap()
            .contains("新增一行")
    );
    assert!(
        fs::read_to_string(canvas_dir.join("canvas.json"))
            .unwrap()
            .contains("orders.html")
    );
    assert_eq!(
        api::execute(workspace.path(), "project_open", json!({})).unwrap()["summary"]["adoption"]["source_drifted"],
        false
    );

    let escape = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","target_dir":"../outside"}),
    )
    .unwrap_err();
    assert_eq!(escape.code, "PATH_REJECTED");
}

#[test]
fn v51_wp0_same_directory_bind_skips_managed_data_to_avoid_self_loop() {
    let workspace = tempfile::tempdir().unwrap();
    api::execute(
        workspace.path(),
        "project_open",
        json!({"initialize":{"schema_version":1,"id":"self","name":"同目录纳管","mode":"project","data_root":"pm","personal_roots":[]}}),
    )
    .unwrap();
    fs::write(workspace.path().join("index.html"), "<h1>根首页</h1>").unwrap();
    fs::create_dir_all(workspace.path().join("legacy")).unwrap();
    fs::write(workspace.path().join("legacy/page.html"), "<h1>旧页面</h1>").unwrap();
    fs::create_dir_all(workspace.path().join("pm/artifacts/prototype")).unwrap();
    fs::write(
        workspace.path().join("pm/artifacts/prototype/old.html"),
        "<h1>受管画布不应被自扫描</h1>",
    )
    .unwrap();
    fs::create_dir_all(workspace.path().join(".agents/skills/pm-studio")).unwrap();
    fs::write(
        workspace.path().join(".agents/skills/pm-studio/SKILL.md"),
        "# skill",
    )
    .unwrap();
    let bound = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"bind","source_root":workspace.path()}),
    )
    .unwrap();
    assert_eq!(bound["adoption"]["same_directory"], true);
    assert_eq!(bound["detected_kind"], "html_prototype");
    assert_eq!(bound["summary"]["page_count"], 2);
    assert_eq!(bound["summary"]["files_scanned"], 2);
    assert!(!bound.to_string().contains("受管画布不应被自扫描"));
    let ingested = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","target_dir":"pm/artifacts/imported"}),
    )
    .unwrap();
    assert_eq!(ingested["canvas_dir"], "pm/artifacts/imported");
    assert!(
        workspace
            .path()
            .join("pm/artifacts/imported/index.html")
            .is_file()
    );
    assert!(
        !workspace
            .path()
            .join("pm/artifacts/imported/legacy")
            .exists()
            || workspace
                .path()
                .join("pm/artifacts/imported/legacy/page.html")
                .is_file()
    );
    let again = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"bind","source_root":workspace.path()}),
    )
    .unwrap();
    assert_eq!(again["summary"]["files_scanned"], 2);
}

fn v52_r1_source(root: &Path) {
    fs::write(
        root.join("index.html"),
        "<!doctype html><html><head><title>控制台首页</title></head><body><h1>控制台</h1><a href=\"orders.html\">订单</a></body></html>",
    )
    .unwrap();
    fs::write(
        root.join("orders.html"),
        "<!doctype html><html><head><title>订单</title></head><body><h1>订单列表</h1><a href=\"index.html\">首页</a></body></html>",
    )
    .unwrap();
    fs::write(root.join("styles.css"), ":root{--color-brand:#0055ff}\n").unwrap();
}

fn v52_r1_workspace(source: &Path) -> TempDir {
    let workspace = tempfile::tempdir().unwrap();
    api::execute(
        workspace.path(),
        "project_open",
        json!({"initialize":{"schema_version":1,"id":"adopt-r1","name":"纳管 R1","mode":"project","data_root":"pm","personal_roots":[]}}),
    )
    .unwrap();
    api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"bind","source_root":source}),
    )
    .unwrap();
    workspace
}

fn v52_r1_write_manifest(workspace: &Path, id: &str, digest: &str) -> (String, String) {
    let manifest = json!({
        "schema_version": 3,
        "id": id,
        "kind": "prototype",
        "path": "pm/artifacts/prototype/index.html",
        "input_digests": {},
        "artifact_digest": digest,
        "verification_digest": "",
        "required_checks": [],
        "reports": []
    });
    fs::write(
        workspace.join(format!("pm/manifests/{id}.json")),
        serde_json::to_string(&manifest).unwrap(),
    )
    .unwrap();
    (digest.to_string(), String::new())
}

#[test]
fn v52_r1_ingest_html_goes_through_m1_transaction_with_receipt_paths() {
    let source = tempfile::tempdir().unwrap();
    v52_r1_source(source.path());
    let workspace = v52_r1_workspace(source.path());
    let before = api::execute(workspace.path(), "project_open", json!({})).unwrap()["revision"]
        .as_str()
        .unwrap()
        .to_string();
    let ingested = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap();
    let after = api::execute(workspace.path(), "project_open", json!({})).unwrap()["revision"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(before, after, "收编必须改变项目修订");
    let operation_id = ingested["operation_id"].as_str().unwrap();
    assert!(operation_id.starts_with("adoption-ingest-"));
    assert_eq!(ingested["revision"].as_str().unwrap(), after);
    let journal_path = workspace
        .path()
        .join(format!(".pm-studio/transactions/{operation_id}.json"));
    assert!(journal_path.is_file(), "M1 journal 必须存在");
    let journal: Value = serde_json::from_slice(&fs::read(&journal_path).unwrap()).unwrap();
    assert_eq!(
        journal["request"]["operation_id"].as_str().unwrap(),
        operation_id
    );
    assert_eq!(
        journal["request"]["expected_revision"].as_str().unwrap(),
        before
    );
    assert_eq!(
        journal["receipt"]["operation_id"].as_str().unwrap(),
        operation_id
    );
    assert_eq!(journal["receipt"]["revision"].as_str().unwrap(), after);
    let paths: Vec<&str> = journal["receipt"]["paths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|path| path.as_str().unwrap())
        .collect();
    for expected in [
        "pm/artifacts/prototype/index.html",
        "pm/artifacts/prototype/orders.html",
        "pm/artifacts/prototype/styles.css",
        "pm/artifacts/prototype/canvas.json",
    ] {
        assert!(
            paths.contains(&expected),
            "receipt paths 缺 {expected}: {paths:?}"
        );
    }
    for board in ingested["ingested_boards"].as_array().unwrap() {
        assert_eq!(board["operation_id"].as_str().unwrap(), operation_id);
    }
}

#[test]
fn v52_r1_overwrite_blocks_pm_locked_pages_and_accepts_explicit_zero() {
    let source = tempfile::tempdir().unwrap();
    v52_r1_source(source.path());
    let workspace = v52_r1_workspace(source.path());
    api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap();
    let target = workspace.path().join("pm/artifacts/prototype");
    let index = target.join("index.html");
    let original = fs::read_to_string(&index).unwrap();

    fs::write(
        &index,
        original.replacen(
            "</body>",
            "<div style=\"--pm-locked:1\">锁定</div></body>",
            1,
        ),
    )
    .unwrap();
    let locked_snapshot = v51_snapshot_dir(&target);
    let locked = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","overwrite":true}),
    )
    .unwrap_err();
    assert_eq!(locked.code, "CANVAS_LOCKED");
    assert_eq!(v51_snapshot_dir(&target), locked_snapshot);
    assert!(locked.next_action.contains("画布含人工锁定或已签收内容"));

    fs::write(
        &index,
        format!(
            "{original}<style data-pm-overrides=\"1\">\nbody > div:nth-of-type(1) {{ --pm-locked:1!important; }}\n</style>"
        ),
    )
    .unwrap();
    let locked_override = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","overwrite":true}),
    )
    .unwrap_err();
    assert_eq!(locked_override.code, "CANVAS_LOCKED");

    let note = original.replacen(
        "</body>",
        "<div style=\"--pm-locked:0\">人工锁柜流程</div></body>",
        1,
    );
    fs::write(&index, &note).unwrap();
    assert!(
        api::execute(
            workspace.path(),
            "project_adopt_scan",
            json!({"action":"ingest_html","overwrite":true})
        )
        .is_err()
    );
    assert_eq!(fs::read_to_string(&index).unwrap(), note);

    fs::write(
        &index,
        original.replacen(
            "</body>",
            "<div style=\"--pm-locked:0\">未锁</div></body>",
            1,
        ),
    )
    .unwrap();
    let unlocked = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","overwrite":true}),
    )
    .unwrap();
    assert_eq!(unlocked["ok"], true);
    assert_eq!(fs::read_to_string(&index).unwrap(), original);
}

#[test]
fn v52_r1_overwrite_blocks_when_target_artifact_has_valid_signoff() {
    let source = tempfile::tempdir().unwrap();
    v52_r1_source(source.path());
    let workspace = v52_r1_workspace(source.path());
    api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap();
    let (expected_artifact, expected_verification) =
        v52_r1_write_manifest(workspace.path(), "proto-r1", "r1-fixture-digest");
    pm_studio::delivery::signoff::apply(
        workspace.path(),
        &pm_studio::delivery::signoff::SignoffInput {
            artifact_id: "proto-r1".into(),
            scope: "artifact".into(),
            decision: "approved".into(),
            comment: String::new(),
            request_id: None,
            expected_artifact_digest: Some(expected_artifact),
            expected_verification_digest: Some(expected_verification),
        },
    )
    .unwrap();
    let target = workspace.path().join("pm/artifacts/prototype");
    let snapshot = v51_snapshot_dir(&target);
    let err = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","overwrite":true}),
    )
    .unwrap_err();
    assert_eq!(err.code, "CANVAS_SIGNED");
    assert_eq!(v51_snapshot_dir(&target), snapshot);
}

#[test]
fn v52_r1_overwrite_archives_old_canvas_and_old_signoff_is_stale() {
    let source = tempfile::tempdir().unwrap();
    v52_r1_source(source.path());
    let workspace = v52_r1_workspace(source.path());
    api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap();
    let target = workspace.path().join("pm/artifacts/prototype");
    fs::write(target.join("legacy.html"), "<h1>旧归档页</h1>").unwrap();
    let old_snapshot = v51_snapshot_dir(&target);
    let old_orders = fs::read(target.join("orders.html")).unwrap();
    let old_index = fs::read(target.join("index.html")).unwrap();

    let (expected_artifact, expected_verification) =
        v52_r1_write_manifest(workspace.path(), "proto-r1", "r1-fixture-digest");
    pm_studio::delivery::signoff::apply(
        workspace.path(),
        &pm_studio::delivery::signoff::SignoffInput {
            artifact_id: "proto-r1".into(),
            scope: "artifact".into(),
            decision: "approved".into(),
            comment: String::new(),
            request_id: None,
            expected_artifact_digest: Some(expected_artifact),
            expected_verification_digest: Some(expected_verification),
        },
    )
    .unwrap();
    // 模拟产物重登记后旧签收失效（view 的 stale 判定）。
    let manifest_path = workspace.path().join("pm/manifests/proto-r1.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["artifact_digest"] = json!("r1-after-reregister-digest");
    fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    {
        let ws = Workspace::open(workspace.path()).unwrap();
        let manifest = pm_studio::delivery::read_manifest(&ws, "proto-r1").unwrap();
        let view = pm_studio::delivery::signoff::view(&ws, &manifest).unwrap();
        assert_eq!(view["stale"], true);
    }

    fs::write(
        source.path().join("orders.html"),
        "<!doctype html><html><head><title>订单</title></head><body><h1>订单列表（第二版）</h1></body></html>",
    )
    .unwrap();
    let overwritten = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","overwrite":true}),
    )
    .unwrap();
    let operation_id = overwritten["operation_id"].as_str().unwrap();
    let archive = workspace
        .path()
        .join(".pm-studio/archive")
        .join(format!("adoption-{operation_id}"));
    assert!(archive.join("index.html").is_file());
    assert!(archive.join("orders.html").is_file());
    assert!(archive.join("legacy.html").is_file());
    assert!(archive.join("canvas.json").is_file());
    assert_eq!(
        fs::read(archive.join("legacy.html")).unwrap(),
        "<h1>旧归档页</h1>".as_bytes()
    );
    assert_eq!(fs::read(archive.join("orders.html")).unwrap(), old_orders);
    assert_eq!(fs::read(archive.join("index.html")).unwrap(), old_index);
    assert_eq!(old_snapshot.len(), 5);
    assert!(!target.join("legacy.html").exists());
    assert!(
        fs::read_to_string(target.join("orders.html"))
            .unwrap()
            .contains("第二版")
    );
    {
        let ws = Workspace::open(workspace.path()).unwrap();
        let manifest = pm_studio::delivery::read_manifest(&ws, "proto-r1").unwrap();
        let view = pm_studio::delivery::signoff::view(&ws, &manifest).unwrap();
        assert_eq!(view["stale"], true);
    }
}

#[test]
fn v52_r1_ingest_html_rejects_transaction_oversize_without_residue() {
    let source = tempfile::tempdir().unwrap();
    fs::write(
        source.path().join("index.html"),
        "<!doctype html><html><head><title>大目录</title></head><body><h1>大</h1></body></html>",
    )
    .unwrap();
    for name in ["big-a.css", "big-b.css", "big-c.css"] {
        fs::write(source.path().join(name), "x".repeat(3 * 1024 * 1024)).unwrap();
    }
    let workspace = v52_r1_workspace(source.path());
    let err = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap_err();
    assert_eq!(err.code, "INGEST_LIMIT_EXCEEDED");
    assert!(!workspace.path().join("pm/artifacts/prototype").exists());
    assert!(!workspace.path().join(".pm-studio/archive").exists());
    let prepared = fs::read_dir(workspace.path().join(".pm-studio/prepared"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("adoption-ingest-")
        })
        .count();
    assert_eq!(prepared, 0);
    let transactions = fs::read_dir(workspace.path().join(".pm-studio/transactions"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("adoption-ingest-")
        })
        .count();
    assert_eq!(transactions, 0);

    let source2 = tempfile::tempdir().unwrap();
    fs::write(
        source2.path().join("index.html"),
        "<!doctype html><html><head><title>大文件</title></head><body><h1>大</h1></body></html>",
    )
    .unwrap();
    fs::write(
        source2.path().join("huge.css"),
        "x".repeat(4 * 1024 * 1024 + 1),
    )
    .unwrap();
    let workspace2 = v52_r1_workspace(source2.path());
    let per_file = api::execute(
        workspace2.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap_err();
    assert_eq!(per_file.code, "INGEST_LIMIT_EXCEEDED");
    assert!(!workspace2.path().join("pm/artifacts/prototype").exists());
}

#[test]
fn v52_r1_ingest_html_same_input_replay_is_idempotent() {
    let source = tempfile::tempdir().unwrap();
    v52_r1_source(source.path());
    let workspace = v52_r1_workspace(source.path());
    let first = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap();
    let target = workspace.path().join("pm/artifacts/prototype");
    let snapshot = v51_snapshot_dir(&target);
    let tx_before = fs::read_dir(workspace.path().join(".pm-studio/transactions"))
        .unwrap()
        .count();
    let second = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","overwrite":true}),
    )
    .unwrap();
    assert_eq!(second["ok"], true);
    assert_eq!(second["recovered"], true);
    assert_eq!(second["stage"], first["stage"]);
    assert_eq!(second["source_digest"], first["source_digest"]);
    assert_eq!(second["ingested_boards"].as_array().unwrap().len(), 2);
    assert_eq!(v51_snapshot_dir(&target), snapshot);
    assert_eq!(
        fs::read_dir(workspace.path().join(".pm-studio/transactions"))
            .unwrap()
            .count(),
        tx_before,
        "同输入重放不得新开事务"
    );
    assert!(
        !workspace.path().join(".pm-studio/archive").exists(),
        "同输入重放不得重复归档"
    );
}

#[test]
fn v52_r3_applied_fields_guard_flow_and_pending_apply_summary() {
    let mut project = Project::new();
    project.changes(
        vec![
            v51_decision_card_record("v52-r3-l2", "L2"),
            v51_decision_card_record("v52-r3-l3", "L3"),
        ],
        vec![],
    );
    let source_text =
        fs::read_to_string(project.root().join("product/pm/sources/v52-r3-l2.md")).unwrap();
    assert!(!source_text.contains("applied_at"));
    let summary0 = project.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert_eq!(summary0["pending_apply"], 0);

    // 未作答的卡写 applied_at → INVALID_DECISION_CARD
    let mut open = project.call("context_read", json!({"id":"v52-r3-l2"}))["record"].clone();
    open["decision_card"]["applied_at"] = json!(1_700_000_000_000u64);
    let err = api::execute(
        project.root(),
        "changes_prepare",
        json!({"operation_id":"v52-r3-open-applied","expected_revision":project.revision(),"reason":"非法写 applied_at","records":[open],"artifacts":[]}),
    )
    .unwrap_err();
    assert_eq!(err.code, "INVALID_DECISION_CARD");

    // 人类 L2 改选 → diverged，needs_apply 为 true
    let answered = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-r3-l2",
        "answer",
        Some("B"),
        None,
    )
    .unwrap();
    assert_eq!(answered["diverged_from_proceeded"], true);
    let summary = project.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert_eq!(summary["pending_apply"], 1);
    let items = summary["items"].as_array().unwrap();
    assert_eq!(items[0]["id"], "v52-r3-l2");
    assert_eq!(items[0]["needs_apply"], true);
    assert!(items[0]["applied_at"].is_null());

    // 人类回答 L3 → 同样进入待处理
    let l3 = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-r3-l3",
        "answer",
        Some("A"),
        None,
    )
    .unwrap();
    assert_eq!(l3["diverged_from_proceeded"], false);
    let summary = project.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert_eq!(summary["pending_apply"], 2);
    let items = summary["items"].as_array().unwrap();
    assert_eq!(items[0]["needs_apply"], true);
    assert_eq!(items[1]["needs_apply"], true);

    // AI 按人类答案返工后只补 applied_at / applied_note → 成功
    let stored = project.call("context_read", json!({"id":"v52-r3-l2"}))["record"].clone();
    let mut applied = stored.clone();
    applied["decision_card"]["applied_at"] = json!(1_700_000_000_000u64);
    applied["decision_card"]["applied_note"] = json!("已按你的改选更新订单页与规则 R12");
    let done = api::execute(
        project.root(),
        "changes_prepare",
        json!({"operation_id":"v52-r3-apply-ok","expected_revision":project.revision(),"reason":"AI 回写已处理","records":[applied],"artifacts":[],"auto_apply":true}),
    )
    .unwrap();
    assert_eq!(done["applied"], true);
    let summary = project.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert_eq!(summary["pending_apply"], 1);
    let items = summary["items"].as_array().unwrap();
    assert_eq!(items[0]["id"], "v52-r3-l3");
    assert_eq!(items[0]["needs_apply"], true);
    let l2_item = items.iter().find(|item| item["id"] == "v52-r3-l2").unwrap();
    assert_eq!(l2_item["needs_apply"], false);
    assert_eq!(l2_item["applied_at"], json!(1_700_000_000_000u64));
    assert_eq!(l2_item["applied_note"], "已按你的改选更新订单页与规则 R12");

    // AI 借补 applied_at 同时改 answer → 被拒
    let mut tampered = stored.clone();
    tampered["decision_card"]["applied_at"] = json!(1_700_000_000_001u64);
    tampered["decision_card"]["answer"] = json!("A");
    let err = api::execute(
        project.root(),
        "changes_prepare",
        json!({"operation_id":"v52-r3-tamper","expected_revision":project.revision(),"reason":"借补 applied_at 改 answer","records":[tampered],"artifacts":[]}),
    )
    .unwrap_err();
    assert_eq!(err.code, "DECISION_ANSWER_REQUIRES_HUMAN");

    // 人类改选后 applied_at / applied_note 被清空
    let reanswered = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-r3-l2",
        "answer",
        Some("A"),
        None,
    )
    .unwrap();
    assert!(reanswered["decision_card"].get("applied_at").is_none());
    assert!(reanswered["decision_card"].get("applied_note").is_none());
    assert_eq!(reanswered["diverged_from_proceeded"], false);
    let after = project.call("context_read", json!({"id":"v52-r3-l2"}))["record"].clone();
    assert!(after["decision_card"].get("applied_at").is_none());
}

#[test]
fn v52_r3_supersede_reject_answer_and_empty_accept_are_rejected() {
    let mut project = Project::new();
    project.changes(vec![v51_decision_card_record("v52-r3-f5-l2", "L2")], vec![]);

    let err = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-r3-f5-l2",
        "supersede",
        Some("A"),
        None,
    )
    .unwrap_err();
    assert_eq!(err.code, "INVALID_INPUT");
    assert!(err.next_action.contains("decision=answer"));
    let err = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-r3-f5-l2",
        "reject",
        Some("A"),
        Some("打回"),
    )
    .unwrap_err();
    assert_eq!(err.code, "INVALID_INPUT");
    let unchanged = project.call("context_read", json!({"id":"v52-r3-f5-l2"}))["record"].clone();
    assert_eq!(unchanged["decision_card"]["status"], "open");
    assert!(unchanged["decision_card"]["answer"].is_null());

    // 有选项但无 recommended / proceeded_with 的 L1：accept 空选 → INVALID_INPUT
    let mut nochoice = v51_decision_card_record("v52-r3-f5-nochoice", "L1");
    {
        let card = nochoice["decision_card"].as_object_mut().unwrap();
        card.remove("recommended");
        card.insert("proceeded_with".into(), Value::Null);
    }
    project.changes(vec![nochoice], vec![]);
    let err =
        pm_studio::memory::record_decide(project.root(), "v52-r3-f5-nochoice", "accept", None)
            .unwrap_err();
    assert_eq!(err.code, "INVALID_INPUT");
    assert!(err.next_action.contains("请选择一个方案"));
}

#[test]
fn v52_01_changes_prepare_sources_only_accepts_snapshot_files() {
    let mut project = Project::new();
    project.changes(vec![v51_decision_card_record("v52-01-card", "L2")], vec![]);
    assert!(
        project.call("project_open", json!({}))["summary"]["decisions"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == "v52-01-card")
    );
    let err = api::execute(
        project.root(),
        "changes_prepare",
        json!({"operation_id":"v52-01-note","expected_revision":project.revision(),"reason":"T1 普通笔记","records":[],"artifacts":[{"path":"product/pm/sources/snapshot/note.md","content":"# 普通标题\n"}]}),
    )
    .unwrap_err();
    assert_eq!(err.code, "PATH_REJECTED");
    assert!(
        !project
            .root()
            .join("product/pm/sources/snapshot/note.md")
            .exists()
    );
    // 合法快照文件（含自定义输出目录）仍可通过同一公开入口
    let applied = api::execute(
        project.root(),
        "changes_prepare",
        json!({"operation_id":"v52-01-snapshot-ok","expected_revision":project.revision(),"reason":"合法快照","records":[],"auto_apply":true,"artifacts":[
            {"path":"product/pm/sources/captured/screenshots/index.png","content":"png-bytes"},
            {"path":"product/pm/sources/captured/pages/index.html","content":"<h1>ok</h1>"},
            {"path":"product/pm/sources/captured/tokens.json","content":"{}"},
            {"path":"product/pm/sources/captured/capture-manifest.json","content":"{}"},
            {"path":"product/pm/sources/mycap/pages/other.html","content":"<h1>custom</h1>"}
        ]}),
    )
    .unwrap();
    assert_eq!(applied["applied"], true);
    // 原卡仍可读，summary.decisions 仍在
    assert_eq!(
        project.call("context_read", json!({"id":"v52-01-card"}))["record"]["decision_card"]["level"],
        "L2"
    );
    assert!(project.call("project_open", json!({}))["summary"]["decisions"].is_object());
    // 其它 sources 路径仍拒绝
    for path in [
        "product/pm/sources/captured/note.md",
        "product/pm/sources/captured/evil.json",
        "product/pm/sources/snapshot/notes.txt",
    ] {
        let err = api::execute(
            project.root(),
            "changes_prepare",
            json!({"operation_id":format!("v52-01-reject-{}", path.len()),"expected_revision":project.revision(),"reason":"x","records":[],"artifacts":[{"path":path,"content":"x"}]}),
        )
        .unwrap_err();
        assert_eq!(err.code, "PATH_REJECTED", "{path}");
    }
    // 损坏记录：读取必须给出可定位的 INVALID_RECORD，而不是把 decisions 当缺失/零
    fs::create_dir_all(project.root().join("product/pm/sources/broken")).unwrap();
    fs::write(
        project.root().join("product/pm/sources/broken/bad.md"),
        "# 不是记录\n",
    )
    .unwrap();
    let corrupted = api::execute(project.root(), "project_open", json!({})).unwrap();
    let decisions = &corrupted["summary"]["decisions"];
    assert_eq!(decisions["status"], "read_error");
    assert_eq!(decisions["error"]["code"], "INVALID_RECORD");
    assert!(
        decisions["error"]["message"]
            .as_str()
            .unwrap()
            .contains("bad.md")
    );
    assert!(decisions["pending_apply"].is_null());
    let read_err =
        api::execute(project.root(), "context_read", json!({"id":"v52-01-card"})).unwrap_err();
    assert_eq!(read_err.code, "INVALID_RECORD");
    fs::remove_file(project.root().join("product/pm/sources/broken/bad.md")).unwrap();
    assert_eq!(
        project.call("project_open", json!({}))["summary"]["decisions"]["status"],
        "ok"
    );
}

fn v52_01_boundary_source(pad_b: usize) -> TempDir {
    let source = tempfile::tempdir().unwrap();
    fs::write(source.path().join("index.html"), "<h1>x</h1>").unwrap();
    fs::write(
        source.path().join("canvas.json"),
        r#"{"version":1,"pages":[{"file":"index.html","title":"t"}],"links":[]}"#,
    )
    .unwrap();
    fs::write(source.path().join("pad-a.css"), "a".repeat(4 * 1024 * 1024)).unwrap();
    fs::write(source.path().join("pad-b.css"), "a".repeat(pad_b)).unwrap();
    source
}

#[test]
fn v52_01_ingest_serialized_changeset_and_single_file_boundaries() {
    let source = v52_01_boundary_source(4_193_774);
    let workspace = v52_r1_workspace(source.path());
    let result = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap();
    assert_eq!(result["ok"], true);
    let operation_id = result["operation_id"].as_str().unwrap();
    let journal: Value = serde_json::from_slice(
        &fs::read(
            workspace
                .path()
                .join(format!(".pm-studio/transactions/{operation_id}.json")),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        serde_json::to_string(&journal["request"]).unwrap().len(),
        8 * 1024 * 1024,
        "恰好 8 MiB 的序列化 ChangeSet 应成功"
    );

    let source_over = v52_01_boundary_source(4_193_775);
    let workspace_over = v52_r1_workspace(source_over.path());
    let before = {
        let mut names: Vec<_> = fs::read_dir(workspace_over.path().join(".pm-studio/transactions"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .collect();
        names.sort();
        names
    };
    let err = api::execute(
        workspace_over.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap_err();
    assert_eq!(err.code, "INGEST_LIMIT_EXCEEDED");
    assert!(
        !workspace_over
            .path()
            .join("pm/artifacts/prototype")
            .exists()
    );
    let after: Vec<_> = fs::read_dir(workspace_over.path().join(".pm-studio/transactions"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(before.len(), after.len());
    assert!(!workspace_over.path().join(".pm-studio/archive").exists());

    // 单文件解码后 4 MiB 边界（base64 承载）
    let source_bin = tempfile::tempdir().unwrap();
    fs::write(source_bin.path().join("index.html"), "<h1>bin</h1>").unwrap();
    let png = vec![0x89u8; 4 * 1024 * 1024];
    fs::write(source_bin.path().join("hero.png"), &png).unwrap();
    let workspace_bin = v52_r1_workspace(source_bin.path());
    let ok = api::execute(
        workspace_bin.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap();
    assert_eq!(ok["ok"], true);
    assert_eq!(
        fs::read(workspace_bin.path().join("pm/artifacts/prototype/hero.png")).unwrap(),
        png
    );
    let source_bin_over = tempfile::tempdir().unwrap();
    fs::write(source_bin_over.path().join("index.html"), "<h1>bin</h1>").unwrap();
    fs::write(
        source_bin_over.path().join("hero.png"),
        vec![0x89u8; 4 * 1024 * 1024 + 1],
    )
    .unwrap();
    let workspace_bin_over = v52_r1_workspace(source_bin_over.path());
    let err = api::execute(
        workspace_bin_over.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap_err();
    assert_eq!(err.code, "INGEST_LIMIT_EXCEEDED");
    assert!(
        !workspace_bin_over
            .path()
            .join("pm/artifacts/prototype")
            .exists()
    );
}

#[test]
fn v52_01_invalid_canvas_config_and_rejected_signoff_hint_are_distinct() {
    let source = tempfile::tempdir().unwrap();
    fs::write(source.path().join("index.html"), "<h1>坏清单</h1>").unwrap();
    fs::write(source.path().join("canvas.json"), "{broken json").unwrap();
    let workspace = v52_r1_workspace(source.path());
    let err = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap_err();
    assert_eq!(err.code, "INVALID_CANVAS_CONFIG");
    assert!(!workspace.path().join("pm/artifacts/prototype").exists());

    let source2 = tempfile::tempdir().unwrap();
    v52_r1_source(source2.path());
    let workspace2 = v52_r1_workspace(source2.path());
    api::execute(
        workspace2.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap();
    let (expected_artifact, expected_verification) =
        v52_r1_write_manifest(workspace2.path(), "proto-r1", "r1-fixture-digest");
    pm_studio::delivery::signoff::apply(
        workspace2.path(),
        &pm_studio::delivery::signoff::SignoffInput {
            artifact_id: "proto-r1".into(),
            scope: "artifact".into(),
            decision: "rejected".into(),
            comment: "订单页字段缺失，请补齐".into(),
            request_id: None,
            expected_artifact_digest: Some(expected_artifact),
            expected_verification_digest: Some(expected_verification),
        },
    )
    .unwrap();
    let target = workspace2.path().join("pm/artifacts/prototype");
    let snapshot = v51_snapshot_dir(&target);
    let err = api::execute(
        workspace2.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","overwrite":true}),
    )
    .unwrap_err();
    assert_eq!(err.code, "CANVAS_SIGNED");
    assert!(err.message.contains("已打回"), "{}", err.message);
    assert_eq!(v51_snapshot_dir(&target), snapshot);
}

#[test]
fn v52_01_ingest_recovers_after_record_write_loss_without_overwriting_human_edits() {
    let source = tempfile::tempdir().unwrap();
    v52_r1_source(source.path());
    let workspace = v52_r1_workspace(source.path());
    let record_path = workspace.path().join(".pm-studio/adoption.json");
    let bound_record = fs::read(&record_path).unwrap();
    let target = workspace.path().join("pm/artifacts/prototype");
    let first = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    )
    .unwrap();
    let op = first["operation_id"].as_str().unwrap().to_string();
    let snapshot = v51_snapshot_dir(&target);
    let tx_before = fs::read_dir(workspace.path().join(".pm-studio/transactions"))
        .unwrap()
        .count();

    // 模拟 commit 成功但纳管记录写失败：把 adoption.json 退回绑定态
    fs::write(&record_path, &bound_record).unwrap();
    let recovered = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","overwrite":true}),
    )
    .unwrap();
    assert_eq!(recovered["recovered"], true);
    assert_eq!(recovered["operation_id"], op);
    assert_eq!(recovered["stage"], "baseline_ingested");
    assert_eq!(v51_snapshot_dir(&target), snapshot);
    assert_eq!(
        fs::read_dir(workspace.path().join(".pm-studio/transactions"))
            .unwrap()
            .count(),
        tx_before
    );
    assert!(!workspace.path().join(".pm-studio/archive").exists());
    let after_record: Value = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    assert_eq!(after_record["stage"], "baseline_ingested");
    assert_eq!(after_record["ingested_boards"][0]["operation_id"], op);

    // 半成功后又有人改了画布：同输入恢复不得覆盖人改
    fs::write(&record_path, &bound_record).unwrap();
    fs::write(target.join("index.html"), "<h1>人工改过</h1>").unwrap();
    let err = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","overwrite":true}),
    )
    .unwrap_err();
    assert_eq!(err.code, "RECOVERY_REQUIRED");
    assert_eq!(
        fs::read_to_string(target.join("index.html")).unwrap(),
        "<h1>人工改过</h1>"
    );
}

#[test]
fn v52_02_l1_accept_is_acknowledgement_not_divergence() {
    let mut project = Project::new();
    let mut fallback = v51_decision_card_record("v52-02-l1-accept", "L1");
    {
        let card = fallback["decision_card"].as_object_mut().unwrap();
        card.remove("recommended");
        card.insert("options".into(), json!([]));
        card.insert("proceeded_with".into(), Value::Null);
    }
    project.changes(vec![fallback], vec![]);
    let result =
        pm_studio::memory::record_decide(project.root(), "v52-02-l1-accept", "accept", None)
            .unwrap();
    assert_eq!(result["decision_card"]["answer"], "accept");
    assert_eq!(result["diverged_from_proceeded"], false);
    let summary = project.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert_eq!(summary["pending_apply"], 0);
    let item = summary["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "v52-02-l1-accept")
        .unwrap();
    assert_eq!(item["needs_apply"], false);
    assert_eq!(item["diverged_from_proceeded"], false);
    // 无选项 L1 自定义答案（不是 accept）仍按改选处理
    let mut custom = v51_decision_card_record("v52-02-l1-custom", "L1");
    {
        let card = custom["decision_card"].as_object_mut().unwrap();
        card.remove("recommended");
        card.insert("options".into(), json!([]));
        card.insert("proceeded_with".into(), Value::Null);
    }
    project.changes(vec![custom], vec![]);
    let custom = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-02-l1-custom",
        "answer",
        Some("custom"),
        Some("改用别的方案"),
    )
    .unwrap();
    assert_eq!(custom["diverged_from_proceeded"], true);
    assert_eq!(custom["decision_card"]["applied_at"], Value::Null);
    // accept 特殊处理只限「无选项 L1 认可」：有选项 L1 把 accept 当选项仍按改选处理
    let mut optioned = v51_decision_card_record("v52-02-l1-option-accept", "L1");
    {
        let card = optioned["decision_card"].as_object_mut().unwrap();
        card.insert(
            "options".into(),
            json!([{"id": "accept", "label": "接受"}, {"id": "B", "label": "B"}]),
        );
        card.insert("recommended".into(), json!("accept"));
        card.insert("proceeded_with".into(), json!("B"));
    }
    project.changes(vec![optioned], vec![]);
    let optioned = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-02-l1-option-accept",
        "answer",
        Some("accept"),
        None,
    )
    .unwrap();
    assert_eq!(optioned["diverged_from_proceeded"], true);
    let after = project.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert!(
        after["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == "v52-02-l1-option-accept" && item["needs_apply"] == true)
    );
}

#[test]
fn v52_02_decisions_summary_reports_total_truncation_and_remaining_ids() {
    let mut project = Project::new();
    let records: Vec<Value> = (0..35)
        .map(|index| v51_decision_card_record(&format!("v52-02-card-{index:02}"), "L2"))
        .collect();
    project.changes(records, vec![]);
    let summary = project.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert_eq!(summary["status"], "ok");
    assert_eq!(summary["total"], 35);
    assert_eq!(summary["shown"], 32);
    assert_eq!(summary["truncated"], true);
    assert_eq!(summary["remaining"], 3);
    let items = summary["items"].as_array().unwrap();
    assert_eq!(items.len(), 32);
    let remaining = summary["remaining_ids"].as_array().unwrap();
    assert_eq!(remaining.len(), 3);
    let ids: Vec<&str> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
    for id in remaining {
        assert!(!ids.contains(&id.as_str().unwrap()));
        let read = project.call("context_read", json!({"id": id}));
        assert_eq!(read["record"]["decision_card"]["level"], "L2");
    }
    // 无卡 vs 有卡：无卡状态有明确空摘要状态，不是读取失败
    let empty = Project::new();
    let empty_summary = empty.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert_eq!(empty_summary["status"], "empty");
    assert_eq!(empty_summary["total"], 0);
}

#[test]
fn v52_03_signoff_requires_read_version_and_rejects_stale_concurrent_requests() {
    use pm_studio::delivery::signoff::{SignoffInput, apply, view};
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "退货期限 15 天")],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"退货期限 15 天，签收版本测试原文"})],
    );
    project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}),
    );
    let status = project.call("artifact_status", json!({"id":"spec","verbose":true}));
    let manifest = status["manifest"].clone();
    let artifact_digest = manifest["artifact_digest"].as_str().unwrap().to_string();
    let verification_digest = manifest["verification_digest"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(!artifact_digest.is_empty() && !verification_digest.is_empty());
    let artifact_view = pm_studio::studio::project(project.root()).unwrap();
    let exposed = artifact_view["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "spec")
        .unwrap()
        .clone();
    assert_eq!(exposed["artifact_digest"], artifact_digest);
    assert_eq!(exposed["verification_digest"], verification_digest);

    let missing = SignoffInput {
        artifact_id: "spec".into(),
        scope: "artifact".into(),
        decision: "approved".into(),
        comment: String::new(),
        request_id: None,
        expected_artifact_digest: None,
        expected_verification_digest: None,
    };
    assert_eq!(
        apply(project.root(), &missing).unwrap_err().code,
        "SIGNOFF_VERSION_REQUIRED"
    );

    // T2：旧阅读摘要（old）在登记摘要变 new 后不得落签收
    fs::write(
        project.root().join("product/pm/artifacts/spec.md"),
        "原稿被改了，但还没重登记",
    )
    .unwrap();
    let stale_file = SignoffInput {
        artifact_id: "spec".into(),
        scope: "artifact".into(),
        decision: "approved".into(),
        comment: String::new(),
        request_id: None,
        expected_artifact_digest: Some(artifact_digest.clone()),
        expected_verification_digest: Some(verification_digest.clone()),
    };
    assert_eq!(
        apply(project.root(), &stale_file).unwrap_err().code,
        "SIGNOFF_VERSION_CONFLICT"
    );
    assert!(
        !project
            .root()
            .join("product/pm/signoffs/spec.json")
            .exists()
    );
    fs::write(
        project.root().join("product/pm/artifacts/spec.md"),
        "退货期限 15 天，签收版本测试原文",
    )
    .unwrap();

    let old_request = SignoffInput {
        artifact_id: "spec".into(),
        scope: "artifact".into(),
        decision: "approved".into(),
        comment: "看 old 时点了通过".into(),
        request_id: None,
        expected_artifact_digest: Some("old".into()),
        expected_verification_digest: Some(verification_digest.clone()),
    };
    let err = apply(project.root(), &old_request).unwrap_err();
    assert_eq!(err.code, "SIGNOFF_VERSION_CONFLICT");
    assert!(
        !project
            .root()
            .join("product/pm/signoffs/spec.json")
            .exists()
    );
    let old_verification = SignoffInput {
        expected_artifact_digest: Some(artifact_digest.clone()),
        expected_verification_digest: Some("checks-old".into()),
        ..old_request.clone()
    };
    assert_eq!(
        apply(project.root(), &old_verification).unwrap_err().code,
        "SIGNOFF_VERSION_CONFLICT"
    );

    let good = SignoffInput {
        artifact_id: "spec".into(),
        scope: "artifact".into(),
        decision: "approved".into(),
        comment: "对照当前登记版本通过".into(),
        request_id: None,
        expected_artifact_digest: Some(artifact_digest.clone()),
        expected_verification_digest: Some(verification_digest.clone()),
    };
    assert_eq!(
        apply(project.root(), &good).unwrap()["decision"],
        "approved"
    );
    // 仅证据契约变化（artifact_digest 不变）也要判 stale
    let mpath = project.root().join("product/pm/manifests/spec.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&mpath).unwrap()).unwrap();
    m["verification_digest"] = json!("checks-after-evidence-change");
    fs::write(&mpath, serde_json::to_vec(&m).unwrap()).unwrap();
    let ws = Workspace::open_readonly(project.root()).unwrap();
    let changed_manifest = pm_studio::delivery::read_manifest(&ws, "spec").unwrap();
    let stale_view = view(&ws, &changed_manifest).unwrap();
    assert_eq!(stale_view["stale"], true);
    assert_eq!(stale_view["overall"]["stale"], true);
    assert!(stale_view["stale_reason"].is_string());
    assert!(
        stale_view["overall"]["stale_reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r == "verification_digest")
    );
    assert_eq!(stale_view["history"].as_array().unwrap().len(), 1);
    assert_eq!(stale_view["history"][0]["decision"], "approved");
}
