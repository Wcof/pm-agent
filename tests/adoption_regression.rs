use pm_studio::api;
use serde_json::json;
use std::{fs, path::Path};

fn call(root: &Path, tool: &str, input: serde_json::Value) -> serde_json::Value {
    api::execute(root, tool, input).unwrap()
}

fn initialize(root: &Path) {
    call(
        root,
        "project_open",
        json!({"initialize":{"schema_version":1,"id":"adoption-regression","name":"接管回归","mode":"project","data_root":"pm","personal_roots":[]}}),
    );
}

fn revision(root: &Path) -> String {
    call(root, "project_open", json!({}))["revision"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn a2_detects_equal_length_csharp_changes_and_preserves_unlocked_m7_edit() {
    let workspace = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    initialize(workspace.path());
    fs::write(
        source.path().join("index.html"),
        "<!doctype html><title>首页</title><a href=\"refund.html\">申请退货</a>",
    )
    .unwrap();
    fs::write(
        source.path().join("refund.html"),
        "<!doctype html><title>退货</title><h1 id=\"days\">退货期限 7 天</h1>",
    )
    .unwrap();
    fs::write(source.path().join("Refund.cs"), "const int refundDays = 7;").unwrap();

    call(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"bind","source_root":source.path()}),
    );
    call(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    );

    fs::write(source.path().join("Refund.cs"), "const int refundDays = 9;").unwrap();
    let drift = call(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"check_drift"}),
    );
    assert_eq!(drift["changed"], json!(["Refund.cs"]));

    let read = call(
        workspace.path(),
        "design_read",
        json!({"directory":"pm/artifacts/prototype","file":"refund.html"}),
    );
    call(
        workspace.path(),
        "design_edit",
        json!({
            "directory":"pm/artifacts/prototype",
            "schema_version":1,
            "revision":read["revision"],
            "fingerprint":read["fingerprint"],
            "change":{"action":"edit","file":"refund.html","selector":"#days","text":"本地改稿，待核对","hash":read["hash"]}
        }),
    );
    let locally_edited =
        fs::read_to_string(workspace.path().join("pm/artifacts/prototype/refund.html")).unwrap();
    fs::write(
        source.path().join("refund.html"),
        "<!doctype html><title>退货</title><h1 id=\"days\">退货期限 9 天</h1>",
    )
    .unwrap();
    let error = api::execute(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html","overwrite":true}),
    )
    .unwrap_err();
    assert_eq!(error.code, "ADOPTION_LOCAL_EDIT_CONFLICT");
    assert_eq!(
        fs::read_to_string(workspace.path().join("pm/artifacts/prototype/refund.html"),).unwrap(),
        locally_edited
    );
}

#[test]
fn a2_rebinding_same_source_preserves_drift_until_reingestion() {
    let project = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    let root = project.path();
    initialize(root);
    let page = source.path().join("index.html");
    let canvas = root.join("pm/artifacts/prototype/index.html");
    let bind = json!({"action":"bind","source_root":source.path()});
    let scan = |input| call(root, "project_adopt_scan", input);
    let drift =
        || call(root, "project_open", json!({}))["summary"]["adoption"]["source_drifted"].clone();
    fs::write(&page, "<title>退货</title><p>7 天</p>").unwrap();
    scan(bind.clone());
    let original = scan(json!({"action":"ingest_html"}));
    assert_eq!(drift(), false);
    fs::write(&page, "<title>退货</title><p>9 天</p>").unwrap();
    assert_eq!(drift(), true);
    let rebound = scan(bind);
    assert_eq!(drift(), true);
    assert_eq!(
        rebound["adoption"]["source_digest"],
        original["source_digest"]
    );
    let diff = scan(json!({"action":"check_drift"}));
    assert_eq!(diff["changed"], json!(["index.html"]));
    assert!(fs::read_to_string(&canvas).unwrap().contains("7 天"));
    scan(json!({"action":"ingest_html","overwrite":true}));
    assert_eq!(drift(), false);
    assert!(fs::read_to_string(canvas).unwrap().contains("9 天"));
}

#[test]
fn a1_heading_only_prd_does_not_claim_reverse_drafted() {
    let workspace = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    initialize(workspace.path());
    fs::write(source.path().join("index.html"), "<title>首页</title>").unwrap();
    call(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"bind","source_root":source.path()}),
    );
    let ingested = call(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"ingest_html"}),
    );
    call(
        workspace.path(),
        "changes_prepare",
        json!({
            "operation_id":"heading-only-prd",
            "expected_revision":ingested["revision"],
            "reason":"回归夹具写入标题草稿",
            "records":[],
            "artifacts":[{"path":"pm/artifacts/prd.md","content":"# 退货规则\n"}],
            "auto_apply":true
        }),
    );
    let summary = call(workspace.path(), "project_open", json!({}));
    assert_eq!(summary["summary"]["adoption"]["stage"], "baseline_ingested");
    assert!(revision(workspace.path()).len() > 20);
}

#[test]
fn a2_marks_missing_and_depth_limited_sources_as_unknown_or_incomplete() {
    let workspace = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    initialize(workspace.path());
    fs::write(source.path().join("index.html"), "<title>首页</title>").unwrap();
    call(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"bind","source_root":source.path()}),
    );
    let mut nested = source.path().to_path_buf();
    for index in 0..18 {
        nested.push(format!("level-{index}"));
        fs::create_dir(&nested).unwrap();
    }
    fs::write(nested.join("too-deep.md"), "退货期限 9 天").unwrap();
    let incomplete = call(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"check_drift"}),
    );
    assert_eq!(incomplete["coverage"], "incomplete");
    assert!(incomplete["source_drifted"].is_null());
    fs::remove_dir_all(source.path()).unwrap();
    let missing = call(
        workspace.path(),
        "project_adopt_scan",
        json!({"action":"check_drift"}),
    );
    assert_eq!(missing["coverage"], "unknown");
    assert!(missing["source_drifted"].is_null());
    assert_eq!(missing["unknown"], json!(["source_root_missing"]));
}

#[test]
fn a2_add_remove_unchanged_and_targeted_drift_on_large_tree() {
    let project = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    initialize(project.path());
    let root = project.path();
    let dir = source.path();
    fs::write(dir.join("Policy.cs"), "int days = 7;").unwrap();
    fs::write(dir.join("old.md"), "旧来源").unwrap();
    call(
        root,
        "project_adopt_scan",
        json!({"action":"bind","source_root":dir}),
    );
    fs::write(dir.join("Policy.cs"), "int days = 7;").unwrap();
    fs::rename(dir.join("old.md"), dir.join("new.md")).unwrap();
    let diff = call(root, "project_adopt_scan", json!({"action":"check_drift"}));
    assert_eq!(diff["added"], json!(["new.md"]));
    assert_eq!(diff["removed"], json!(["old.md"]));
    assert_eq!(diff["changed"], json!([]));
    for n in 0..2001 {
        fs::write(dir.join(format!("item-{n}.md")), "资料").unwrap();
    }
    fs::write(dir.join("Policy.cs"), "int days = 9;").unwrap();
    let global = call(root, "project_adopt_scan", json!({"action":"check_drift"}));
    assert!(global["source_drifted"].is_null());
    assert_eq!(global["coverage"], "incomplete");
    let targeted = call(
        root,
        "project_adopt_scan",
        json!({"action":"check_drift","files":["Policy.cs"]}),
    );
    assert_eq!(targeted["changed"], json!(["Policy.cs"]));
    assert_eq!(targeted["files_compared"], 1);
    fs::File::create(dir.join("huge.cs"))
        .unwrap()
        .set_len(17 * 1024 * 1024)
        .unwrap();
    let huge = call(
        root,
        "project_adopt_scan",
        json!({"action":"check_drift","files":["huge.cs"]}),
    );
    assert!(huge["source_drifted"].is_null());
    assert!(huge["unknown"].to_string().contains("huge.cs"));
}
