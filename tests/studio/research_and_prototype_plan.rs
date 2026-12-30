use super::*;

#[test]
fn bundled_design_research_is_offline_bound_to_content_and_tracks_revision() {
    let mut project = Project::new();
    let reference = project.call(
        "method_read",
        json!({"id":"prototype-plan","reference":"platform-web.md"}),
    );
    let mut local = source(
        "baseline",
        "project_document",
        reference["content"].as_str().unwrap(),
    );
    local["title"] = json!("内置 Web 设计规范");
    local["source"]["locator"] = json!("pm-studio:prototype-plan/platform-web.md");
    project.changes(
        vec![
            source("user", "user_statement", "开发一个开放平台"),
            source(
                "model",
                "model_inference",
                "公开门户、文档与控制台各自服务不同任务",
            ),
            local,
        ],
        vec![],
    );
    let mut offline = assessment();
    offline["research"] = json!({"mode":"bundled","rationale":"网络不可用，使用本地设计基线形成原型方向","basis_refs":[],"comparisons":[{"source_ref":"baseline","question":"如何组织不同页面","observation":"内置 W01/W02/W03 区分门户、文档与控制台","applicability":"适用于本次开放平台的任务分区；不证明竞品现状","decision":"分开阅读布局与对象管理布局"}],"bundled_sources":[{"source_ref":"baseline","method_id":"prototype-plan","method_version":reference["version"],"reference":"platform-web.md","digest":reference["digest"]}]});
    offline["search_limitations"] = json!(["网络连接失败；当前竞品未核验"]);
    for (pointer, bad) in [
        ("/research/bundled_sources/0/digest", json!("invented")),
        ("/research/bundled_sources/0/method_version", json!("0.0.0")),
        (
            "/research/bundled_sources/0/reference",
            json!("v1-source.md"),
        ),
        ("/research/bundled_sources", json!([])),
        ("/research/comparisons", json!([])),
        ("/research/comparisons/0/observation", json!("")),
        ("/search_limitations", json!([])),
    ] {
        let mut invalid = offline.clone();
        *invalid.pointer_mut(pointer).unwrap() = bad;
        let result = pm_studio::knowledge::validate(
            &Workspace::open(project.root()).unwrap(),
            serde_json::from_value(invalid).unwrap(),
        );
        assert!(
            result.is_err(),
            "invalid bundled evidence accepted: {pointer}"
        );
    }
    let mut wrong_mode = offline.clone();
    wrong_mode["research"]["mode"] = json!("bounded_change");
    wrong_mode["research"]["basis_refs"] = json!(["user"]);
    wrong_mode["research"]["comparisons"] = json!([]);
    assert!(
        pm_studio::knowledge::validate(
            &Workspace::open(project.root()).unwrap(),
            serde_json::from_value(wrong_mode).unwrap()
        )
        .is_err()
    );
    let path = project.root().join("product/pm/sources/baseline.md");
    let original = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{original}\n伪造额外规则")).unwrap();
    assert_eq!(
        pm_studio::knowledge::validate(
            &Workspace::open(project.root()).unwrap(),
            serde_json::from_value(offline.clone()).unwrap()
        )
        .unwrap_err()
        .code,
        "INVALID_BUNDLED_SOURCE"
    );
    fs::write(&path, &original).unwrap();
    let reuse = project.call(
        "method_read",
        json!({"id":"prototype-plan","reference":"design-reuse.md"}),
    );
    let mut reuse_source = source(
        "reuse",
        "project_document",
        reuse["content"].as_str().unwrap(),
    );
    reuse_source["source"]["locator"] = json!("pm-studio:prototype-plan/design-reuse.md");
    project.changes(vec![reuse_source], vec![]);
    let mut with_reuse = offline.clone();
    with_reuse["research"]["comparisons"][0]["source_ref"] = json!("reuse");
    with_reuse["research"]["bundled_sources"][0] = json!({"source_ref":"reuse","method_id":"prototype-plan","method_version":reuse["version"],"reference":"design-reuse.md","digest":reuse["digest"]});
    pm_studio::knowledge::validate(
        &Workspace::open(project.root()).unwrap(),
        serde_json::from_value(with_reuse).unwrap(),
    )
    .unwrap();

    let mut task_contract = contract("discuss", "project", "model_first");
    task_contract["goal"] = json!("形成开放平台的离线设计方向");
    task_contract["acceptance"] = json!(["区分文档阅读和应用管理"]);
    project.write("task_start", json!({"id":"task","contract":task_contract}));
    project.checkpoint("knowledge", result());
    let mut synthesis = result();
    synthesis["assessment"] = offline.clone();
    synthesis["acceptance"] =
        json!([{"criterion":"区分文档阅读和应用管理","evidence_refs":["baseline"]}]);
    project.checkpoint("synthesis", synthesis);
    project.write(
        "task_finish",
        json!({"id":"task","task_revision":project.task()["revision"]}),
    );
    assert_eq!(project.task()["status"], "completed");

    // 完整交付也必须实际关联内置依据；仅完成研究记录不足以通过。
    project.changes(vec![], vec![json!({"path":"product/pm/artifacts/app.html","content":"<main data-trace-page='app'><p data-trace-ref='user'>应用</p><button>创建</button></main>"})]);
    let mut delivery = contract("deliver", "project", "model_first");
    delivery["artifacts"] = json!(["app"]);
    delivery["acceptance"] = json!(["创建应用"]);
    project.write("task_start", json!({"id":"delivery","contract":delivery}));
    let error = api::execute(project.root(), "artifact_status", json!({"id":"app"})).unwrap_err();
    assert_eq!(error.code, "ARTIFACT_UNREGISTERED");
    assert_eq!(error.message, "app");
    assert_eq!(
        project.call("task_resume", json!({"id":"delivery"}))["unverified_artifacts"],
        json!(["app"])
    );
    assert_eq!(
        project.call("task_resume", json!({"id":"delivery"}))["delivery_status"]["app"]["state"],
        "unregistered"
    );
    for stage in ["knowledge", "synthesis"] {
        let task = project.call("task_resume", json!({"id":"delivery"}))["task"].clone();
        let mut stage_result = result();
        if stage == "synthesis" {
            stage_result["assessment"] = offline.clone();
        }
        project.write("task_checkpoint", json!({"id":"delivery","task_revision":task["revision"],"stage":stage,"result":stage_result}));
    }
    let mut registration = json!({"id":"app","kind":"prototype","path":"product/pm/artifacts/app.html","inputs":["user","baseline"],"checks":[],"prototype_plan":{"design_basis":"内置 W03 资源管理布局","tokens":{"text":"#111"},"pages":[{"id":"app","primary_job":"创建应用","trace_refs":["user"],"required_text":["应用"],"actions":["创建"],"states":["已创建"]}]}});
    plan_fixture(&mut registration);
    registration["verification_cases"][0]["covers"]
        .as_array_mut()
        .unwrap()
        .push(json!("acceptance:创建应用"));
    project.write("artifact_register", registration.clone());
    for applied in [false, true] {
        if applied {
            registration["prototype_plan"]["design_refs"] = json!(["baseline"]);
            project.write("artifact_register", registration.clone());
        }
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
                "app",
                check,
                "passed",
                vec![(check, json!("fixture-observed"))],
            )
        })
        .collect::<Vec<_>>();
        project.write("artifact_check", json!({"id":"app","reports":reports}));
        if !applied {
            let task = project.call("task_resume", json!({"id":"delivery"}))["task"].clone();
            project.write("task_checkpoint",json!({"id":"delivery","task_revision":task["revision"],"stage":"delivery","result":result()}));
        }
        let task = project.call("task_resume", json!({"id":"delivery"}))["task"].clone();
        let mut validation = result();
        validation["acceptance"] =
            json!([{"criterion":"创建应用","evidence_refs":["artifact:app"]}]);
        let response = api::execute(
            project.root(),
            "task_checkpoint",
            json!({"operation_id":if applied {"applied-design"} else {"unapplied-design"},"expected_revision":project.revision(),"input":{"id":"delivery","task_revision":task["revision"],"stage":"validation","result":validation}}),
        );
        if applied {
            response.unwrap();
        } else {
            assert_eq!(response.unwrap_err().code, "RESEARCH_NOT_APPLIED");
        }
    }
    let task = project.call("task_resume", json!({"id":"delivery"}))["task"].clone();
    project.write(
        "task_finish",
        json!({"id":"delivery","task_revision":task["revision"]}),
    );
    fs::write(&path, format!("{original}\n伪造额外规则")).unwrap();
    let resumed = project.call("task_resume", json!({"id":"task"}));
    assert!(
        resumed["invalidated_inputs"]
            .as_array()
            .unwrap()
            .contains(&json!("baseline"))
    );
    assert!(!resumed["completion_issues"].as_array().unwrap().is_empty());
}

#[test]
fn research_cannot_be_skipped_by_a_free_text_limitation() {
    let mut project = Project::new();
    project.changes(
        vec![
            source("user", "user_statement", "开发一个开放平台"),
            source("model", "model_inference", "应用、密钥与 API"),
        ],
        vec![],
    );
    project.write(
        "task_start",
        json!({"id":"task","contract":contract("discuss","project","model_first")}),
    );
    project.checkpoint("knowledge", result());
    let mut synthesis = result();
    synthesis["assessment"] = assessment();
    synthesis["assessment"]
        .as_object_mut()
        .unwrap()
        .remove("research");
    synthesis["assessment"]["search_limitations"] = json!(["不涉及时效信息，因此无需外部检索"]);
    let response = api::execute(
        project.root(),
        "task_checkpoint",
        json!({"operation_id":"no-research","expected_revision":project.revision(),"input":{"id":"task","task_revision":project.task()["revision"],"stage":"synthesis","result":synthesis}}),
    );
    assert!(response.is_err(), "新产品研究不能被一句自由文本绕过");
}

#[test]
fn run_diagnostics_keep_parallel_tasks_and_external_claims_distinct() {
    use pm_studio::observability::{self, Invocation};
    let mut project = Project::new();
    project.changes(
        vec![
            source("user", "user_statement", "规则依据"),
            source("model", "model_inference", "分析依据"),
        ],
        vec![],
    );
    for id in ["task-a", "task-b"] {
        project.write(
            "task_start",
            json!({"id":id,"contract":contract("discuss","project","model_first")}),
        );
    }
    std::thread::scope(|scope| {
        for (task, run, reference) in [
            ("task-a", "run-a", "design-reuse.md"),
            ("task-b", "run-b", "platform-web.md"),
        ] {
            let root = project.root();
            scope.spawn(move || observability::execute(root, "method_read", json!({"id":"prototype-plan","reference":reference,"_trace":{"task_id":task,"run_id":run}}), Invocation{transport:"mcp",client:Some("AtomCode".into()),request_id:Some("private-request".into())}).unwrap());
        }
    });
    let invoke = |tool: &str, args: Value| {
        observability::execute(
            project.root(),
            tool,
            args,
            Invocation {
                transport: "mcp",
                client: Some("AtomCode".into()),
                request_id: None,
            },
        )
    };
    let trace = json!({"task_id":"task-a","run_id":"run-a"});
    invoke(
        "method_search",
        json!({"query":"private-query-body","limit":1,"_trace":trace}),
    )
    .unwrap();
    let checkpoint = json!({"operation_id":"record-stage","expected_revision":project.revision(),"input":{"id":"task-a","task_revision":1,"stage":"knowledge","result":{"summary":"private-stage-report","source_refs":["model"],"evidence":[],"unresolved":[],"activities":[{"tool":"web.search","outcome":"succeeded","evidence_refs":["model"]}]}},"_trace":trace});
    let mut invalid = checkpoint.clone();
    invalid["input"]["result"]["activities"][0]["evidence_refs"] = json!(["absent-source"]);
    assert_eq!(
        invoke("task_checkpoint", invalid).unwrap_err().code,
        "BROKEN_REFERENCE"
    );
    assert_eq!(
        project.call("task_resume", json!({"id":"task-a"}))["task"]["revision"],
        1
    );
    invoke("task_checkpoint", checkpoint).unwrap();
    observability::observe_hook(project.root(), serde_json::from_value(json!({"invocation_id":"native-stop","host":"codex","session_id":"private-session","task_id":null,"checked_task_ids":["task-a","task-b"],"event":"Stop","outcome":"success","duration_ms":1,"error_code":null,"issue_count":0,"decision":"allow","baseline_saved":true})).unwrap()).unwrap();
    let log_path = project
        .root()
        .join(".pm-studio/runtime/observability/events.jsonl");
    let before = fs::read(&log_path).unwrap();
    let revision = project.revision();
    let diag = project.call(
        "runtime_diagnostics",
        json!({"task_id":"task-a","run_id":"run-a"}),
    );
    assert_eq!(diag["project_id"], "shop");
    assert_eq!(diag["runs"].as_object().unwrap().len(), 1);
    assert_eq!(
        diag["runs"]["task-a:run-a:usage"]["methods"],
        json!(["prototype-plan:design-reuse.md"])
    );
    assert_eq!(diag["counts"]["usage:mcp:success"], 3);
    assert_eq!(diag["counts"]["usage:mcp:error"], 1);
    assert_eq!(diag["uncorrelated_task_event_count"], 1);
    assert_eq!(diag["unfinished_calls"], 0);
    let events = diag["timeline"].as_array().unwrap();
    assert!(
        events
            .iter()
            .all(|e| e["task_id"] == "task-a" && e["run_id"] == "run-a")
    );
    let checkpoint_event = events
        .iter()
        .find(|e| e["tool"] == "task_checkpoint" && e["outcome"] == "success")
        .unwrap();
    assert_eq!(checkpoint_event["stage"], "knowledge");
    assert_eq!(checkpoint_event["stage_after"], "synthesis");
    assert_eq!(checkpoint_event["task_revision_after"], 2);
    let stages = diag["task_state"]["stage_reports"].as_array().unwrap();
    let knowledge = stages
        .iter()
        .find(|stage| stage["stage"] == "knowledge")
        .unwrap();
    assert_eq!(knowledge["activity_origin"], "model_declared");
    assert_eq!(knowledge["activities"][0]["tool"], "web.search");
    assert!(!events.iter().any(|e| e["tool"] == "web.search"));
    assert_eq!(fs::read(&log_path).unwrap(), before);
    assert_eq!(project.revision(), revision);
    let log = String::from_utf8(before).unwrap();
    for secret in [
        "private-query-body",
        "private-stage-report",
        "private-session",
        "private-request",
        "web.search",
    ] {
        assert!(!log.contains(secret), "{secret}");
    }
    assert_eq!(
        api::execute(
            project.root(),
            "task_resume",
            json!({"id":"task-b","_trace":trace})
        )
        .unwrap_err()
        .code,
        "INVALID_TRACE"
    );
    assert!(api::execute(project.root(),"method_read",json!({"id":"prototype-plan","_trace":{"task_id":"task-a","run_id":"run-a","prompt":"secret"}})).is_err());
    assert!(
        project.call("runtime_diagnostics", json!({"task_id":"task-b"}))["runs"]
            .as_object()
            .unwrap()
            .contains_key("task-b:run-b:usage")
    );
    assert_eq!(
        api::execute(
            project.root(),
            "runtime_diagnostics",
            json!({"run_id":"run-a"})
        )
        .unwrap_err()
        .code,
        "INVALID_INPUT"
    );
}

#[test]
fn run_checks_expose_missing_failed_unavailable_passed_and_stale_evidence() {
    use pm_studio::observability::{self, Invocation};
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "退货规则")],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"退货规则"})],
    );
    project.write(
        "task_start",
        json!({"id":"task","contract":contract("deliver","project","model_first")}),
    );
    project.write("artifact_register",json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":[]}));
    let invoke = |name: &str, mut args: Value| {
        args["_trace"] = json!({"task_id":"task","run_id":"review"});
        observability::execute(
            project.root(),
            name,
            args,
            Invocation {
                transport: "cli",
                client: None,
                request_id: None,
            },
        )
    };
    invoke("artifact_status", json!({"id":"spec"})).unwrap();
    let missing = project.call(
        "runtime_diagnostics",
        json!({"task_id":"task","run_id":"review"}),
    );
    let checks = missing["latest_gates"]["usage:spec"]["checks"]
        .as_array()
        .unwrap();
    assert!(
        checks
            .iter()
            .all(|check| check["reported_status"].is_null() && check["satisfied"] == false)
    );
    for (index, status, actual) in [
        (0, "failed", json!("错误规则")),
        (1, "unavailable", Value::Null),
        (2, "passed", json!("退货规则")),
    ] {
        let report = project.report(
            "spec",
            "business_review",
            status,
            vec![("document-text", actual)],
        );
        invoke("artifact_check",json!({"operation_id":format!("review-{index}"),"expected_revision":project.revision(),"input":{"id":"spec","reports":[report]}})).unwrap();
        let diag = project.call(
            "runtime_diagnostics",
            json!({"task_id":"task","run_id":"review"}),
        );
        let gate = &diag["latest_gates"]["usage:spec"];
        assert_eq!(gate["gate_passed"], status == "passed");
        assert!(gate["parent_event_id"].is_string());
        let check = gate["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["check"] == "business_review")
            .unwrap();
        assert_eq!(check["reported_status"], status);
        assert_eq!(check["satisfied"], status == "passed");
    }
    assert!(invoke("artifact_check",json!({"operation_id":"invalid-report","expected_revision":project.revision(),"input":{"id":"spec","reports":[{"check":"business_review","status":"passed","target_digest":"wrong","executor":"fixture","evidence":[],"limitations":[]}]}})).is_err());
    let diag = project.call(
        "runtime_diagnostics",
        json!({"task_id":"task","run_id":"review"}),
    );
    assert!(
        diag["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["check_execution"] == "request_rejected"
                && e["error_code"] == "INVALID_EVIDENCE")
    );
    fs::write(
        project.root().join("product/pm/artifacts/spec.md"),
        "过期的新规则",
    )
    .unwrap();
    invoke("artifact_status", json!({"id":"spec"})).unwrap();
    let diag = project.call(
        "runtime_diagnostics",
        json!({"task_id":"task","run_id":"review"}),
    );
    assert_eq!(diag["latest_gates"]["usage:spec"]["gate_passed"], false);
    assert!(
        diag["latest_gates"]["usage:spec"]["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|check| check["satisfied"] == false)
    );
    let mut other = contract("discuss", "project", "model_first");
    other["context_refs"] = json!([]);
    api::execute(project.root(),"task_start",json!({"operation_id":"other-task","expected_revision":project.revision(),"input":{"id":"other","contract":other}})).unwrap();
    assert_eq!(
        api::execute(
            project.root(),
            "artifact_status",
            json!({"id":"spec","_trace":{"task_id":"other","run_id":"review"}})
        )
        .unwrap_err()
        .code,
        "INVALID_TRACE"
    );
}

#[test]
fn a_passed_label_cannot_override_failed_evidence() {
    let mut project = Project::new();
    project.changes(vec![source("user", "user_statement", "退货规则")], vec![
        json!({"path":"product/pm/artifacts/spec.md","content":"退货规则"}),
        json!({"path":"product/pm/artifacts/failed.json","content":"{\"allPassed\":false,\"missingSections\":[\"验收\"]}"})
    ]);
    project.write("artifact_register", json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}));
    let state = project.call("artifact_status", json!({"id":"spec","verbose":true}));
    let response = api::execute(
        project.root(),
        "artifact_check",
        json!({"operation_id":"false-pass","expected_revision":project.revision(),"input":{"id":"spec","reports":[{"target_digest":state["manifest"]["artifact_digest"],"executor":"reviewer","check":"business_review","status":"passed","evidence":["product/pm/artifacts/failed.json"],"limitations":[]}]}}),
    );
    assert!(
        response.is_err(),
        "不能只根据 passed 标签接受失败或不可解析的证据"
    );
}

#[test]
fn execution_results_are_compared_to_registered_expectations_without_truthiness() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "密钥必须实际轮换")],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"密钥轮换规则"})],
    );
    project.write("artifact_register", json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":[],"verification_cases":[{"id":"rotation","check":"business_review","procedure":"轮换后比较新旧凭据及旧凭据失效状态","expected":{"key":"key-1","changed":true,"oldKeyValid":false},"covers":[]}]}));
    for (index, values) in [
        vec![("rotation", json!("轮换失败"))],
        vec![("rotation", json!({"changed":"true","oldKeyValid":false}))],
        vec![("rotation", json!(null))],
        vec![],
        vec![("unknown", json!(true))],
        vec![("rotation", json!(true)), ("rotation", json!(true))],
    ]
    .into_iter()
    .enumerate()
    {
        let report = project.report("spec", "business_review", "passed", values);
        assert_eq!(api::execute(project.root(), "artifact_check", json!({"operation_id":format!("bad-{index}"),"expected_revision":project.revision(),"input":{"id":"spec","reports":[report]}})).unwrap_err().code, "INVALID_EVIDENCE");
    }
    for (status, actual, expected_pass) in [
        (
            "failed",
            json!({"key":"key-1","changed":false,"oldKeyValid":true}),
            false,
        ),
        ("unavailable", Value::Null, false),
        (
            "passed",
            json!({"key":"key-1","changed":true,"oldKeyValid":false}),
            true,
        ),
    ] {
        let report = project.report(
            "spec",
            "business_review",
            status,
            vec![("rotation", actual)],
        );
        project.write("artifact_check", json!({"id":"spec","reports":[report]}));
        let state = project.call("artifact_status", json!({"id":"spec"}));
        assert_eq!(state["passed"], expected_pass);
    }
    let manifest_path = project.root().join("product/pm/manifests/spec.json");
    let mut legacy: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    legacy["schema_version"] = json!(1);
    fs::write(manifest_path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let state = project.call("artifact_status", json!({"id":"spec"}));
    assert_eq!(state["passed"], false, "旧协议报告不能静默继续通过");
    assert!(!state["verification_issues"].as_array().unwrap().is_empty());
}

#[test]
fn research_requires_observations_or_a_real_user_basis_and_tracks_their_revision() {
    let mut project = Project::new();
    let mut external = source(
        "reference",
        "external_observation",
        "官方文档将文档导航与应用管理区分；本例为来源协议夹具",
    );
    external["source"]["locator"] = json!("https://example.com/reference");
    project.changes(
        vec![
            source(
                "user",
                "user_statement",
                "只做离线方案，联网能力不可用时保留限制",
            ),
            source("model", "model_inference", "应用与密钥模型"),
            external,
        ],
        vec![],
    );
    let mut offline = assessment();
    offline["research"]["mode"] = json!("user_offline");
    offline["research"]["basis_refs"] = json!(["model"]);
    assert_eq!(
        pm_studio::knowledge::validate(
            &Workspace::open(project.root()).unwrap(),
            serde_json::from_value(offline.clone()).unwrap()
        )
        .unwrap_err()
        .code,
        "INVALID_RESEARCH"
    );
    offline["research"]["basis_refs"] = json!(["user"]);
    pm_studio::knowledge::validate(
        &Workspace::open(project.root()).unwrap(),
        serde_json::from_value(offline).unwrap(),
    )
    .unwrap();
    let mut researched = assessment();
    researched["external_sources"] = json!(["reference"]);
    researched["research"] = json!({"mode":"conducted","rationale":"核对开发者任务如何组织","basis_refs":[],"comparisons":[{"source_ref":"reference","question":"文档与应用管理如何衔接","observation":"文档导航独立于应用管理","applicability":"两类用户任务不同，适用于本次开发者平台","decision":"分别设计文档阅读布局和应用管理布局，沿用当前品牌"}]});
    project.write(
        "task_start",
        json!({"id":"task","contract":contract("discuss","project","model_first")}),
    );
    project.checkpoint("knowledge", result());
    let mut synthesis = result();
    synthesis["assessment"] = researched;
    synthesis["acceptance"] = json!([{"criterion":"明确退货规则","evidence_refs":["model"]}]);
    project.checkpoint("synthesis", synthesis);
    project.write(
        "task_finish",
        json!({"id":"task","task_revision":project.task()["revision"]}),
    );
    let reference = project.root().join("product/pm/sources/reference.md");
    let previous = fs::read_to_string(&reference).unwrap();
    fs::write(reference, format!("{previous}\n来源更新")).unwrap();
    assert!(
        project.call("task_resume", json!({"id":"task"}))["invalidated_inputs"]
            .as_array()
            .unwrap()
            .contains(&json!("reference"))
    );
}

#[test]
fn prototype_actions_and_pages_need_journey_and_review_coverage() {
    use pm_studio::delivery::{prototype, verification};
    let mut registration = json!({"prototype_plan":{"design_basis":"用户指定布局","tokens":{"text":"#111"},"pages":[{"id":"app","primary_job":"创建应用","trace_refs":["user"],"required_text":["应用"],"actions":["创建"],"states":["已创建"]}]}});
    plan_fixture(&mut registration);
    let inputs = std::collections::BTreeMap::from([("user".into(), "digest".into())]);
    let mut plan: prototype::PrototypePlan =
        serde_json::from_value(registration["prototype_plan"].clone()).unwrap();
    prototype::validate_plan(&plan, &inputs).unwrap();
    plan.pages[0].actions.push("导出".into());
    assert_eq!(
        prototype::validate_plan(&plan, &inputs).unwrap_err().code,
        "UNCOVERED_JOURNEY"
    );
    plan.pages[0].actions.pop();
    plan.journeys[0].steps[0].page = "missing".into();
    assert_eq!(
        prototype::validate_plan(&plan, &inputs).unwrap_err().code,
        "INVALID_JOURNEY"
    );
    plan.journeys[0].steps[0].page = "app".into();
    let mut cases: Vec<verification::VerificationCase> =
        serde_json::from_value(registration["verification_cases"].clone()).unwrap();
    let checks = [
        "browser_interaction",
        "business_content",
        "visual",
        "accessibility",
        "layout",
    ]
    .map(String::from);
    verification::validate_cases(&checks, &cases, Some(&plan)).unwrap();
    cases[0].covers.clear();
    assert!(verification::validate_cases(&checks, &cases, Some(&plan)).is_err());
}

#[test]
fn prototype_size_follows_content_and_keeps_coverage_guards() {
    for count in [1, 7, 128] {
        let mut project = Project::new();
        let pages = (0..count)
            .map(|i| {
                json!({
                    "id":format!("page-{i}"),"primary_job":format!("查看分区 {i}"),
                    "trace_refs":["user"],"required_text":[format!("分区 {i}")],
                    "actions":["查看"],"states":["已展示"]
                })
            })
            .collect::<Vec<_>>();
        let mut html = (0..count).map(|i| format!(
            "<section data-trace-page=\"page-{i}\"><article data-trace-ref=\"user\">分区 {i}</article><button>查看</button></section>"
        )).collect::<String>();
        let mut files = vec![json!({"path":"product/pm/artifacts/sections.html","content":html})];
        if count > 1 {
            html.push_str("<script>const active = new URLSearchParams(location.search).get('state');</script>");
            files[0]["content"] = json!(html);
            // 多页同文件必须带合法多态 canvas.json，每页唯一 state 并覆盖页面计划。
            let states = (0..count)
                .map(|i| (format!("page-{i}"), json!(format!("分区 {i}"))))
                .collect::<serde_json::Map<_, _>>();
            files.push(json!({"path":"product/pm/artifacts/canvas.json","content":json!({"version":1,"pages":[{"file":"sections.html","states":states}]}).to_string()}));
        }
        project.changes(
            vec![source("user", "user_statement", "页面按业务分区需要展开")],
            files,
        );
        let mut register = json!({"id":"sections","kind":"prototype",
            "path":"product/pm/artifacts/sections.html","inputs":["user"],"checks":[],
            "prototype_plan":{"design_basis":"各业务分区分别呈现，不预设数量",
                "tokens":{"text":"#111"},"pages":pages}});
        plan_fixture(&mut register);
        // 同时覆盖一条跨全部页面的旅程和每个分区的独立入口。
        for i in 0..count {
            register["prototype_plan"]["journeys"].as_array_mut().unwrap().push(json!({
                "id":format!("section-{i}"),"actor":"买家","object":"cup-1",
                "precondition":"从对应分区进入","steps":[{"page":format!("page-{i}"),"action":"查看","state":"已展示"}],
                "outcome":"展示所选分区"
            }));
            register["verification_cases"][0]["covers"]
                .as_array_mut()
                .unwrap()
                .push(json!(format!("journey:section-{i}")));
        }
        project.write("artifact_register", register.clone());
        let manifest =
            project.call("artifact_status", json!({"id":"sections","verbose":true}))["manifest"]
                .clone();
        assert_eq!(
            manifest["prototype_plan"]["pages"]
                .as_array()
                .unwrap()
                .len(),
            count
        );
        assert_eq!(
            manifest["prototype_plan"]["journeys"]
                .as_array()
                .unwrap()
                .len(),
            count + 1
        );
        assert_eq!(
            manifest["prototype_plan"]["journeys"][0]["steps"]
                .as_array()
                .unwrap()
                .len(),
            count
        );
        project.write("artifact_check", json!({"id":"sections","reports":[]}));
        let status = project.call("artifact_status", json!({"id":"sections","verbose":true}));
        assert_eq!(status["manifest"]["reports"][0]["status"], "passed");
        // 内容结构通过不代表浏览器、视觉等检查已经执行。
        assert_eq!(status["passed"], false);

        if count == 128 {
            register["input_digests"] = manifest["input_digests"].clone();
            for (index, expected_code) in [
                "INVALID_DESIGN_PLAN",
                "INVALID_CONTENT_PLAN",
                "UNCOVERED_JOURNEY",
                "INVALID_EVIDENCE",
            ]
            .into_iter()
            .enumerate()
            {
                let mut invalid = register.clone();
                match index {
                    0 => invalid["prototype_plan"]["pages"] = json!([]),
                    1 => invalid["prototype_plan"]["pages"][127]["id"] = json!("page-0"),
                    2 => {
                        invalid["prototype_plan"]["pages"][127]["actions"] = json!(["查看", "导出"])
                    }
                    _ => {
                        invalid["verification_cases"][3]["covers"]
                            .as_array_mut()
                            .unwrap()
                            .pop();
                    }
                }
                let error = api::execute(project.root(), "artifact_register", json!({
                    "operation_id":format!("invalid-{index}"),"expected_revision":project.revision(),"input":invalid
                })).unwrap_err();
                assert_eq!(error.code, expected_code);
            }
        }
    }
}

fn seven_page_demo_fixture() -> (Vec<Value>, String) {
    let pages = (0..7)
        .map(|index| {
            json!({
                "id": format!("page-{index}"),
                "primary_job": format!("处理第 {index} 类作业看护事项"),
                "trace_refs": ["user"],
                "required_text": [format!("分区 {index}")],
                "actions": ["查看"],
                "states": ["已展示"]
            })
        })
        .collect::<Vec<_>>();
    let html = (0..7)
        .map(|index| {
            format!(
                "<section data-trace-page=\"page-{index}\"><article data-trace-ref=\"user\">分区 {index}</article><button>查看</button></section>"
            )
        })
        .collect::<String>()
        + "<script>const view = new URLSearchParams(location.search).get('state');</script>";
    (pages, html)
}

#[test]
fn multipage_prototype_single_board_collapse_requires_independent_pages_or_state_canvas() {
    let mut project = Project::new();
    let (pages, html) = seven_page_demo_fixture();
    project.changes(
        vec![source("user", "user_statement", "作业看护多页原型")],
        vec![json!({"path":"product/pm/artifacts/index.html","content":html})],
    );
    let mut register = json!({
        "id":"watch","kind":"prototype","path":"product/pm/artifacts/index.html","inputs":["user"],"checks":[],
        "prototype_plan":{"design_basis":"作业看护的业务主页","tokens":{"text":"#111"},"pages":pages}
    });
    plan_fixture(&mut register);
    let mut attempt = register.clone();
    attempt["input_digests"] =
        json!({"user": project.call("context_read", json!({"id":"user"}))["digest"]});
    let error = api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"collapse-check","expected_revision":project.revision(),"input":attempt}),
    )
    .unwrap_err();
    assert_eq!(error.code, "SINGLE_BOARD_COLLAPSE", "{error:?}");

    // 合法多态 canvas.json：每个画板唯一 state 且 HTML 读取 state 查询参数。
    let states = (0..7)
        .map(|index| (format!("page-{index}"), json!(format!("分区 {index}"))))
        .collect::<serde_json::Map<_, _>>();
    let canvas = json!({"version":1,"pages":[{"file":"index.html","states":states}]});
    project.changes(
        vec![],
        vec![json!({"path":"product/pm/artifacts/canvas.json","content":canvas.to_string()})],
    );
    project.write("artifact_register", register.clone());
    assert_eq!(
        project.call("artifact_status", json!({"id":"watch"}))["manifest"]["prototype_plan"]["pages"]
            .as_array()
            .unwrap()
            .len(),
        7
    );

    // 推荐的多文件画板路径同样可以登记通过。
    let mut multipage = Project::new();
    let (pages, _) = seven_page_demo_fixture();
    let mut files = Vec::new();
    for (index, _) in pages.iter().enumerate() {
        files.push(json!({
            "path": format!("product/pm/artifacts/watch/page-{index}.html"),
            "content": format!("<section data-trace-page=\"page-{index}\"><article data-trace-ref=\"user\">分区 {index}</article><button>查看</button></section>")
        }));
    }
    multipage.changes(
        vec![source("user", "user_statement", "作业看护多页原型")],
        files,
    );
    let mut split = json!({
        "id":"watch","kind":"prototype","path":"product/pm/artifacts/watch/page-0.html","inputs":["user"],"checks":[],
        "prototype_pages": (0..7).map(|index| (format!("page-{index}"), json!(format!("product/pm/artifacts/watch/page-{index}.html")))).collect::<serde_json::Map<_, _>>(),
        "prototype_plan":{"design_basis":"作业看护的业务主页","tokens":{"text":"#111"},"pages":pages}
    });
    plan_fixture(&mut split);
    multipage.write("artifact_register", split);
    assert_eq!(
        multipage.call("artifact_status", json!({"id":"watch"}))["manifest"]["prototype_pages"]
            .as_object()
            .unwrap()
            .len(),
        7
    );
}

#[test]
fn multipage_prototype_plan_with_identical_page_copy_is_rejected() {
    let plan: pm_studio::delivery::prototype::PrototypePlan = serde_json::from_value(json!({
        "design_basis":"未阅读设计规范直接套用",
        "tokens":{"text":"#111"},
        "design_refs":["user"],
        "state_model":"固定样例",
        "journeys":[{"id":"all","actor":"用户","object":"任务","precondition":"进入","steps":[{"page":"page-0","action":"查看","state":"已展示"}],"outcome":"看到内容"}],
        "pages": (0..7).map(|index| json!({
            "id":format!("page-{index}"),"primary_job":"查看页面内容","trace_refs":["user"],
            "required_text":["页面内容"],"actions":["查看"],"states":["已展示"],
            "audience":"用户","layout":"页面"
        })).collect::<Vec<_>>()
    }))
    .unwrap();
    let inputs = std::collections::BTreeMap::from([("user".to_string(), "digest".to_string())]);
    assert_eq!(
        pm_studio::delivery::prototype::validate_plan(&plan, &inputs)
            .unwrap_err()
            .code,
        "INVALID_DESIGN_PLAN"
    );
}

#[test]
fn multipage_layout_and_visual_duplicate_screenshots_are_rejected() {
    let mut project = Project::new();
    let (pages, html) = seven_page_demo_fixture();
    project.changes(
        vec![source("user", "user_statement", "作业看护多页原型")],
        vec![json!({"path":"product/pm/artifacts/index.html","content":html})],
    );
    let states = (0..7)
        .map(|index| (format!("page-{index}"), json!(format!("分区 {index}"))))
        .collect::<serde_json::Map<_, _>>();
    let canvas = json!({"version":1,"pages":[{"file":"index.html","states":states}]});
    project.changes(
        vec![],
        vec![json!({"path":"product/pm/artifacts/canvas.json","content":canvas.to_string()})],
    );
    let mut register = json!({
        "id":"watch","kind":"prototype","path":"product/pm/artifacts/index.html","inputs":["user"],"checks":[],
        "prototype_plan":{"design_basis":"作业看护的业务主页","tokens":{"text":"#111"},"pages":pages}
    });
    plan_fixture(&mut register);
    project.write("artifact_register", register);

    let report = project.report(
        "watch",
        "layout",
        "passed",
        vec![("layout", json!("fixture-observed"))],
    );
    // 复现 7 张截图 SHA-256 完全相同（复制粘贴同一张截图充数）。
    let screenshot_dir = project.root().join("product/pm/artifacts");
    let copies: Vec<_> = fs::read_dir(&screenshot_dir)
        .unwrap()
        .filter_map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().to_string();
            (name.starts_with("fixture-") && name.ends_with(".png")).then_some(entry.path())
        })
        .collect();
    assert!(copies.len() > 1);
    let first = fs::read(&copies[0]).unwrap();
    for path in &copies[1..] {
        fs::write(path, &first).unwrap();
    }
    let error = api::execute(
        project.root(),
        "artifact_check",
        json!({"operation_id":"duplicate-layout","expected_revision":project.revision(),"input":{"id":"watch","reports":[report]}}),
    )
    .unwrap_err();
    assert_eq!(error.code, "DUPLICATE_PAGE_SCREENSHOTS");
}

#[test]
fn passing_an_artifact_does_not_satisfy_an_uncovered_task_acceptance() {
    let mut project = Project::new();
    project.changes(
        vec![
            source("user", "user_statement", "退货期限 15 天"),
            source("model", "model_inference", "售后规则"),
        ],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"退货期限 15 天"})],
    );
    project.write(
        "task_start",
        json!({"id":"task","contract":contract("deliver","project","model_first")}),
    );
    project.checkpoint("knowledge", result());
    let mut synthesis = result();
    synthesis["assessment"] = assessment();
    synthesis["acceptance"] = json!([{"criterion":"明确退货规则","evidence_refs":["user"]}]);
    project.checkpoint("synthesis", synthesis);
    project.write("artifact_register", json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":[],"verification_cases":[{"id":"document-text","check":"business_review","procedure":"读取文档全文","expected":"退货期限 15 天","covers":[]}]}));
    project.review_document("spec");
    project.checkpoint("delivery", result());
    let response = api::execute(
        project.root(),
        "task_checkpoint",
        json!({"operation_id":"uncovered","expected_revision":project.revision(),"input":{"id":"task","task_revision":project.task()["revision"],"stage":"validation","result":result()}}),
    );
    assert_eq!(response.unwrap_err().code, "ACCEPTANCE_UNTESTED");
    assert_eq!(project.task()["stage"], "validation");
}
