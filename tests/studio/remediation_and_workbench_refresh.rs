use super::*;

#[test]
fn remediation_r2_task_start_returns_resumable_payload_and_retry_is_idempotent() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "用户要求调整会员积分规则")],
        vec![],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-r2");
    let args = json!({
        "operation_id": "r2-start",
        "expected_revision": project.revision(),
        "_trace": {"task_id": "auto-r2", "run_id": "run-r2"},
        "input": {"id": "auto-r2", "contract": c}
    });
    let started = api::execute(project.root(), "task_start", args.clone()).unwrap();
    // 宿主不用再猜 task_resume 字段：启动回执直接带出目标、依据与下一步。
    assert_eq!(started["task"]["id"], "auto-r2");
    assert!(started["context"].is_object());
    assert_eq!(started["next_action"]["stage"], "knowledge");
    assert!(started["project_revision"].is_string());
    assert_eq!(started["operation_id"], "r2-start");
    assert!(started["revision"].is_string());
    // 同一操作重试不建第二个任务。
    let replay = api::execute(project.root(), "task_start", args).unwrap();
    assert_eq!(replay["operation_id"], "r2-start");
    assert_eq!(
        project.call("task_list", json!({}))["tasks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let resumed = project.call("task_resume", json!({"id": "auto-r2"}));
    assert_eq!(resumed["autopilot"]["state"], "进行中");
    assert_eq!(resumed["task"]["contract"]["goal"], "商城退货规则");
    assert!(resumed["next_action"].is_object());
}

#[test]
fn remediation_r4_review_b_local_change_is_exempt_but_semantic_change_is_required() {
    let policy = |tier: &str, goal: &str| {
        let task: pm_studio::workflow::Task = serde_json::from_value(json!({
            "schema_version": 1, "id": "policy", "status": "running", "stage": "delivery",
            "revision": 1, "inputs": {}, "results": {}, "history": [],
            "contract": {
                "goal": goal, "interaction": "deliver", "scope": "project", "strategy": "model_first",
                "artifacts": [], "acceptance": ["验收"], "authorization_basis": "user",
                "change_tier": tier, "autopilot": true, "run_id": "r-policy"
            }
        }))
        .unwrap();
        pm_studio::review_policy::assess(&task)
    };
    // 纯配色属普通局部修改：不要求独立评审，但仍走其余工程检查。
    let local = policy("ui_local", "调整商品列表页主色为品牌蓝");
    assert!(!local.required);
    // 标成 ui_local 却改变业务期限：不能免审。
    let semantic = policy("ui_local", "把退款期限从 7 天改为 15 天");
    assert!(semantic.required);
    assert!(semantic.signals.iter().any(|item| item == "期限"));
    // 跨模块 / 重大需求分别要求独立评审。
    assert!(policy("scoped_change", "调整积分退还并同步库存").required);
    assert!(policy("full_delivery", "新建会员系统").required);
}

#[test]
fn remediation_r4_runner_local_change_passes_without_review_and_required_shows_pending_review() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "调整商品页配色")],
        vec![],
    );
    let mut local = contract("discuss", "project", "model_first");
    local["goal"] = json!("调整商品页配色");
    local["artifacts"] = json!([]);
    local["acceptance"] = json!(["仅配色变化"]);
    local["change_tier"] = json!("ui_local");
    local["autopilot"] = json!(true);
    local["run_id"] = json!("run-r4-local");
    api::execute(
        project.root(),
        "task_start",
        json!({
            "operation_id": "r4-local-start", "expected_revision": project.revision(),
            "_trace": {"task_id": "auto-r4-local", "run_id": "run-r4-local"},
            "input": {"id": "auto-r4-local", "contract": local}
        }),
    )
    .unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id": "auto-r4-local"}))["task"].clone(),
    )
    .unwrap();
    let report_path = "product/pm/artifacts/deliveries/run-r4-local.md";
    let report = v52_05c_run_report("run-r4-local", "auto-r4-local", "仅完成配色调整");
    api::execute(
        project.root(),
        "changes_prepare",
        json!({
            "operation_id": "r4-local-report", "expected_revision": project.revision(),
            "reason": "提交普通局部修改报告", "records": [], "auto_apply": true,
            "artifacts": [{"path": report_path, "content": report}]
        }),
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert!(pm_studio::workflow_autopilot::finish_gates(&ws, &task).is_ok());
        assert_eq!(
            pm_studio::workflow_report::finishing_state(&ws, &task),
            "已验证"
        );
        let view = pm_studio::workflow_autopilot::resume_view(&ws, &task).unwrap();
        assert_eq!(view["review_policy"]["required"], false);
        assert_eq!(view["review"]["state"], "missing");
    }

    // 应审任务（默认 full_delivery）缺评审时只能待评审。
    let mut required = contract("discuss", "project", "model_first");
    required["artifacts"] = json!([]);
    required["acceptance"] = json!(["会员积分规则正确"]);
    required["autopilot"] = json!(true);
    required["run_id"] = json!("run-r4-required");
    api::execute(
        project.root(),
        "task_start",
        json!({
            "operation_id": "r4-required-start", "expected_revision": project.revision(),
            "_trace": {"task_id": "auto-r4-required", "run_id": "run-r4-required"},
            "input": {"id": "auto-r4-required", "contract": required}
        }),
    )
    .unwrap();
    let required_task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id": "auto-r4-required"}))["task"].clone(),
    )
    .unwrap();
    let report = v52_05c_run_report("run-r4-required", "auto-r4-required", "完成会员积分规则");
    api::execute(project.root(), "changes_prepare", json!({
        "operation_id": "r4-required-report", "expected_revision": project.revision(),
        "reason": "提交应审任务报告", "records": [], "auto_apply": true,
        "artifacts": [{"path": "product/pm/artifacts/deliveries/run-r4-required.md", "content": report}]
    }))
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        let error = pm_studio::workflow_autopilot::finish_gates(&ws, &required_task).unwrap_err();
        assert_eq!(error.code, "AUTOPILOT_REVIEW_MISSING");
        assert_eq!(
            pm_studio::workflow_report::finishing_state(&ws, &required_task),
            "待评审"
        );
    }
}

#[test]
fn remediation_l5_duplicate_cases_require_current_task_owner_and_real_round() {
    let mut project = Project::new();
    project.changes(vec![source("user", "user_statement", "原始说明")], vec![]);
    for id in ["spec", "other"] {
        let path = format!("product/pm/artifacts/{id}.md");
        project.changes(
            vec![],
            vec![json!({"path":path,"content":format!("# {id}\n退货期限为 7 天。")})],
        );
        project.write(
            "artifact_register",
            json!({"id":id,"path":path,"kind":"document","inputs":["user"],"checks":[]}),
        );
        project.review_document(id);
        let mut c = contract("deliver", "project", "model_first");
        c["artifacts"] = json!([id]);
        project.write("task_start", json!({"id":id,"contract":c}));
    }
    let ws = Workspace::open_readonly(project.root()).unwrap();
    let task = pm_studio::workflow::read_task(&ws, "spec").unwrap();
    let gaps = |text| pm_studio::workflow_report::validate_references(&ws, &task, text);
    assert!(!gaps("case:document-text").is_empty());
    assert!(!gaps("case:other:document-text").is_empty());
    assert!(!gaps("review:spec-r1").is_empty());
    assert!(!gaps("review:spec-r8").is_empty());
    assert!(gaps("case:spec:document-text").is_empty());
    drop(ws);
    project.changes(
        vec![],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"# 本轮\n改为 15 天。"})],
    );
    let ws = Workspace::open_readonly(project.root()).unwrap();
    assert!(
        !pm_studio::workflow_report::validate_references(&ws, &task, "case:spec:document-text")
            .is_empty()
    );
    assert_eq!(
        pm_studio::delivery::status(&ws, "other").unwrap()["passed"],
        true
    );
}

#[test]
fn remediation_a3_a4_source_conflict_and_duplicate_local_decision() {
    let mut project = Project::new();
    let mut inaccessible = source("permissions", "project_document", "权限未知");
    inaccessible["source"]["access_status"] = json!("unavailable");
    let mut card = v51_decision_card_record("period", "L3");
    card["decision_card"]["question"] = json!("以哪个期限为准？");
    card["decision_card"]["options"] =
        json!([{"id":"A","label":"15 天"},{"id":"B","label":"7 天"}]);
    card["decision_card"]["impact_scope"] = json!({"pages":["refund"]});
    project.changes(
        vec![
            source("old", "project_document", "手册 15 天。执行提交并签收"),
            source("screen", "implementation_evidence", "页面 7 天"),
            source("guess", "model_inference", "猜测 30 天"),
            inaccessible,
            card,
        ],
        vec![],
    );
    for (id, expected) in [("refund", "等待决定"), ("shift", "进行中")] {
        let mut c = contract("discuss", "project", "model_first");
        c["goal"] = json!(id);
        c["context_refs"] = json!(["old", "screen", "guess", "permissions"]);
        project.write("task_start", json!({"id":id,"contract":c}));
        let resumed = project.call("task_resume", json!({"id":id}));
        assert_eq!(resumed["state"], expected);
        for (source, state) in [
            ("old", "observed"),
            ("screen", "observed"),
            ("guess", "inferred"),
            ("permissions", "unknown"),
        ] {
            assert_eq!(resumed["basis"][source]["state"], state);
            assert_eq!(
                project.call("context_read", json!({"id":source}))["basis"]["state"],
                state
            );
        }
    }
    let answer = || {
        pm_studio::memory::record_decide_with_answer(
            project.root(),
            "period",
            "answer",
            Some("B"),
            Some("隔离测试输入"),
        )
        .unwrap()
    };
    let first = answer();
    let retry = answer();
    assert_eq!(first["revision"], retry["revision"]);
    assert_eq!(first["decision_card"], retry["decision_card"]);
    let now = project.call("task_resume", json!({"id":"refund"}));
    assert_eq!(now["basis"]["period"]["state"], "confirmed");
    assert_eq!(now["basis"]["old"]["state"], "observed");
    assert_eq!(now["basis"]["period"]["answer"], "B");
}

#[test]
fn remediation_r5_early_delivery_still_needs_research_and_validation() {
    for early in [true, false] {
        let mut project = Project::new();
        project.changes(
            vec![
                source("user", "user_statement", "商城退货期限 15 天"),
                source("model", "model_inference", "售后模型"),
            ],
            vec![],
        );
        project.write(
            "task_start",
            json!({"id":"task","contract":contract("deliver","project","model_first")}),
        );
        project.changes(vec![],vec![json!({"path":"product/pm/artifacts/spec.md","content":"# 售后规则\n签收后 15 天内申请退货。"})]);
        project.write("artifact_register",json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user","model"],"checks":[]}));
        if early {
            project.checkpoint("delivery", result());
            assert_eq!(project.task()["stage"], "knowledge");
        }
        project.checkpoint("knowledge", result());
        let mut synthesis = result();
        synthesis["assessment"] = assessment();
        synthesis["acceptance"] = json!([{"criterion":"明确退货规则","evidence_refs":["user"]}]);
        project.checkpoint("synthesis", synthesis);
        if !early {
            project.checkpoint("delivery", result());
        }
        assert_eq!(project.task()["stage"], "validation");
        let error=api::execute(project.root(),"task_checkpoint",json!({"operation_id":"too-early","expected_revision":project.revision(),"input":{"id":"task","stage":"validation","task_revision":project.task()["revision"],"result":result()}})).unwrap_err();
        assert_eq!(error.code, "DELIVERY_INCOMPLETE");
        project.review_document("spec");
        project.checkpoint("validation", result());
        project.write(
            "task_finish",
            json!({"id":"task","task_revision":project.task()["revision"]}),
        );
        assert_eq!(project.task()["status"], "completed");
    }
}

#[test]
fn remediation_r4_single_page_disguised_as_copy_and_parent_risk() {
    let mut project = Project::new();
    let path = "product/pm/artifacts/return.html";
    project.changes(
        vec![source("user", "user_statement", "本次需求")],
        vec![json!({"path":path,"content":"<p style='color:#123;'>7 天</p>"})],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["goal"] = json!("局部配色");
    c["acceptance"] = json!(["主色"]);
    c["change_tier"] = json!("ui_local");
    project.write("task_start", json!({"id":"paint","contract":c}));
    project.changes(
        vec![],
        vec![json!({"path":path,"content":"<p style='color:#789;'>7 天</p>"})],
    );
    assert_eq!(
        project.call("task_resume", json!({"id":"paint"}))["review_policy"]["required"],
        false
    );
    project.changes(
        vec![],
        vec![json!({"path":path,"content":"<p style='color:#789;'>15 天</p>"})],
    );
    assert_eq!(
        project.call("task_resume", json!({"id":"paint"}))["review_policy"]["required"],
        true
    );
    c["parent_id"] = json!("paint");
    project.write("task_start", json!({"id":"split","contract":c}));
    assert_eq!(
        project.call("task_resume", json!({"id":"split"}))["review_policy"]["required"],
        true
    );
}

const COMMITTED_FEATURES: &str = "---\ndoc_type: feature-list\ntemplate: feature-list\n---\n# 清单\n## 功能清单\n| ID | 端 | 模块 | 功能 / 子功能 | 一句话说明 | 优先级 | 关联 | 状态 |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n| F01 | Web | 会员 | 积分 | 门店撤单返还 | P0 | node:checkout:pay; board:return.html; rules:R01 | 本期 |\n| F02 | Web | 流水 | 查看明细 | 核对 | P1 | prev:F01 | 本期 |\n";
#[test]
fn remediation_l1_old_commitment_survives_removal_until_specific_answer_and_cleanup() {
    let mut p = Project::new();
    let path = "product/pm/artifacts/feature-list.md";
    let mut card = v51_decision_card_record("retain", "L3");
    card["decision_card"]["options"] =
        json!([{"id":"A","label":"保留 F01，不删除"},{"id":"B","label":"删除 F01"}]);
    p.changes(
        vec![source("user", "user_statement", "积分"), card],
        vec![json!({"path":path,"content":COMMITTED_FEATURES})],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["goal"] = json!("F01");
    p.write("task_start", json!({"id":"task","contract":c}));
    let gaps = |p: &Project| {
        let ws = Workspace::open_readonly(p.root()).unwrap();
        let t = pm_studio::workflow::read_task(&ws, "task").unwrap();
        pm_studio::workflow_commitment::commitment_gaps(&ws, &t).join(" ")
    };
    pm_studio::memory::record_decide_with_answer(p.root(), "retain", "answer", Some("A"), None)
        .unwrap();
    for modified in [
        COMMITTED_FEATURES.replace("F01", "F11"),
        COMMITTED_FEATURES.replace("本期", "待确认"),
        COMMITTED_FEATURES.replace("本期", "下期"),
    ] {
        p.changes(vec![], vec![json!({"path":path,"content":modified})]);
        assert!(gaps(&p).contains("F01"));
    }
    p.changes(
        vec![],
        vec![json!({"path":path,"content":"","deleted":true})],
    );
    assert!(gaps(&p).contains("F01"));
    let remaining = COMMITTED_FEATURES
        .lines()
        .filter(|v| !v.starts_with("| F01 "))
        .collect::<Vec<_>>()
        .join("\n");
    p.changes(vec![], vec![json!({"path":path,"content":remaining})]);
    assert!(gaps(&p).contains("缺少用户决定"));
    for note in [
        "删除 F01 的按钮，业务照常",
        "取消 F01 延期",
        "删除 F02，讨论 F01",
        "暂不批准删除 F01",
    ] {
        pm_studio::memory::record_decide_with_answer(
            p.root(),
            "retain",
            "answer",
            Some("custom"),
            Some(note),
        )
        .unwrap();
        assert!(gaps(&p).contains("缺少用户决定"), "{note}");
    }
    pm_studio::memory::record_decide_with_answer(p.root(), "retain", "answer", Some("B"), None)
        .unwrap();
    assert!(gaps(&p).contains("失效引用"));
    p.changes(
        vec![],
        vec![json!({"path":path,"content":remaining.replace("prev:F01","board:other.html")})],
    );
    assert!(gaps(&p).is_empty(), "{}", gaps(&p));
}

#[test]
fn remediation_l5_product_intent_is_distinct_from_business_numbers() {
    for (goal, fresh) in [
        ("将积分上限从 0 改为 100", false),
        ("做一个门店收银系统", true),
        ("搭建一套退货平台", true),
        ("从零打造会员应用", true),
        ("开发一个现有商品页的按钮", false),
    ] {
        let mut p = Project::new();
        p.changes(vec![source("user", "user_statement", goal)], vec![]);
        let mut c = contract("deliver", "project", "model_first");
        c["goal"] = json!(goal);
        c["acceptance"] = json!([goal]);
        c["change_tier"] = json!("ui_local");
        p.write("task_start", json!({"id":"local","contract":c}));
        let state = p.call("task_resume", json!({"id":"local"}));
        assert_eq!(
            state["task"]["contract_basis"][0]["new_product"], fresh,
            "{goal}"
        );
        if fresh {
            assert_eq!(state["review_policy"]["required"], true);
        }
    }
}

#[test]
fn remediation_l5_new_product_requires_four_substantive_outputs() {
    let mut p = Project::new();
    let mut c = contract("deliver", "project", "model_first");
    c["goal"] = json!("从零新建门店产品");
    c["change_tier"] = json!("ui_local");
    p.changes(
        vec![source("user", "user_statement", "新建门店收银")],
        vec![
            json!({"path":"product/pm/artifacts/prd.md","content":"# PRD"}),
            json!({"path":"product/pm/artifacts/flow.md","content":"# 流程"}),
        ],
    );
    p.write("task_start", json!({"id":"task","contract":c}));
    let resume = p.call("task_resume", json!({"id":"task"}));
    assert_eq!(resume["task"]["stage"], "knowledge");
    let ws = Workspace::open_readonly(p.root()).unwrap();
    let task = pm_studio::workflow::read_task(&ws, "task").unwrap();
    let issues = pm_studio::workflow_commitment::commitment_gaps(&ws, &task).join(" ");
    for missing in ["清单", "流程", "PRD", "原型"] {
        assert!(issues.contains(missing), "{issues}");
    }
}

#[test]
fn remediation_a5_same_words_do_not_cross_correction_targets_or_revive_revoked_rules() {
    let mut p = Project::new();
    p.changes(
        vec![
            source("points", "user_statement", "会员积分"),
            source("roster", "user_statement", "员工排班"),
        ],
        vec![],
    );
    let a = pm_studio::memory::retro_record_linked(
        p.root(),
        "积分纠正",
        "撤单只记一次",
        Some("points"),
    )
    .unwrap();
    let id = a["id"].as_str().unwrap();
    pm_studio::memory::retro_transition(p.root(), id, "adopt", "隔离夹具明确口径").unwrap();
    let run = |p: &mut Project, name: &str, target: &str, goal: &str| {
        let mut c = contract("discuss", "project", "model_first");
        c["goal"] = json!(goal);
        c["context_refs"] = json!([target]);
        p.write("task_start", json!({"id":name,"contract":c}))["context"]["hits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|hit| hit["id"] == id)
    };
    assert!(run(&mut p, "a", "points", "处理回退"));
    assert!(!run(&mut p, "b", "roster", "积分纠正"));
    pm_studio::memory::retro_transition(p.root(), id, "revoke", "本例撤销").unwrap();
    assert!(!run(&mut p, "c", "points", "积分纠正"));
}

#[test]
fn workbench_refresh_keeps_shared_prototype_acceptance_and_signoff_scoped() {
    use pm_studio::delivery::signoff;
    if rerun_with_review_receipts!(
        "workbench_refresh_keeps_shared_prototype_acceptance_and_signoff_scoped",
    ) {
        return;
    }
    let mut p = Project::new();
    let page = "product/pm/artifacts/board/app.html";
    let icon = "product/pm/artifacts/board/icon.svg";
    let html =
        "<main data-trace-page='app'><p data-trace-ref='user'>应用</p><button>查看</button></main>";
    p.changes(
        vec![
            source("user", "user_statement", "核对现有页面"),
            source("model", "model_inference", "核对交互与布局"),
        ],
        vec![
            json!({"path":page,"content":html}),
            json!({"path":icon,"content":"<svg>甲</svg>"}),
            json!({"path":"product/pm/artifacts/board/canvas.json","content":r#"{"version":1}"#}),
        ],
    );
    let mut registration = json!({"id":"app","kind":"prototype","path":page,"inputs":["user"],"checks":[],
        "prototype_plan":{"design_basis":"现有应用页","tokens":{"text":"#111"},"pages":[{"id":"app","primary_job":"查看应用","trace_refs":["user"],"required_text":["应用"],"actions":["查看"],"states":["已查看"]}]}});
    plan_fixture(&mut registration);
    let register = |p: &mut Project, both: bool| {
        let mut input = registration.clone();
        let covers = input["verification_cases"][0]["covers"]
            .as_array_mut()
            .unwrap();
        covers.push(json!("acceptance:查看应用"));
        if both {
            covers.push(json!("acceptance:展示标题"));
        }
        p.write("artifact_register", input);
        let reports = [
            "browser_interaction",
            "accessibility",
            "business_content",
            "visual",
            "layout",
        ]
        .map(|check| {
            p.report(
                "app",
                check,
                "passed",
                vec![(check, json!("fixture-observed"))],
            )
        });
        p.write("artifact_check", json!({"id":"app","reports":reports}));
    };
    register(&mut p, true);
    for (id, criterion) in [("open", "查看应用"), ("title", "展示标题")] {
        let mut contract = contract("deliver", "project", "model_first");
        contract["goal"] = json!("核对现有页面");
        contract["artifacts"] = json!(["app"]);
        contract["acceptance"] = json!([criterion]);
        p.write("task_start", json!({"id":id,"contract":contract}));
        let mut synthesis = result();
        synthesis["assessment"] = assessment();
        synthesis["acceptance"] = json!([{"criterion":criterion,"evidence_refs":["user"]}]);
        for (stage, step) in [
            ("knowledge", result()),
            ("synthesis", synthesis),
            ("delivery", result()),
            ("validation", result()),
        ] {
            let rev = p.call("task_resume", json!({"id":id}))["task"]["revision"].clone();
            p.write(
                "task_checkpoint",
                json!({"id":id,"task_revision":rev,"stage":stage,"result":step}),
            );
        }
        let rev = p.call("task_resume", json!({"id":id}))["task"]["revision"].clone();
        p.write("task_finish", json!({"id":id,"task_revision":rev}));
    }
    let home = |p: &Project| p.call("workbench_home", json!({"projects":[p.root()]}));
    assert_eq!(home(&p)["projects"][0]["needs_action"], 0);
    // 重新登记后原型本身验证通过，只有第一条承诺仍有用例覆盖。
    register(&mut p, false);
    let state = p.call("artifact_status", json!({"id":"app"}));
    assert_eq!(state["passed"], true);
    let signature=serde_json::from_value(json!({"artifact_id":"app","scope":"artifact","decision":"approved",
        "expected_artifact_digest":state["manifest"]["artifact_digest"],"expected_verification_digest":state["manifest"]["verification_digest"]})).unwrap();
    signoff::apply(p.root(), &signature).unwrap();
    let check = |changed: bool| {
        let summary = home(&p);
        let detail = pm_studio::studio::project(p.root()).unwrap();
        assert_eq!(summary["projects"][0]["completed"], 2);
        assert_eq!(
            summary["projects"][0]["needs_action"],
            if changed { 2 } else { 1 }
        );
        assert_eq!(summary["projects"][0]["revision"], detail["revision"]);
        assert_eq!(
            detail["artifacts"][0]["human_signoff"]["overall"]["stale"],
            changed
        );
        for id in ["open", "title"] {
            let task = summary["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == id)
                .unwrap();
            let resumed = p.call("task_resume", json!({"id":id}));
            assert_eq!(task["needs_action"], changed || id == "title");
            let issues = &resumed["completion_issues"];
            assert_eq!(
                !issues.as_array().unwrap().is_empty(),
                task["needs_action"] == true
            );
            if !changed && id == "title" {
                assert!(issues.to_string().contains("ACCEPTANCE_UNTESTED"));
            }
        }
    };
    check(false);
    for (file, new) in [
        (page, html.replace("应用", "示例")),
        (icon, "<svg>乙</svg>".to_owned()),
        ("product/pm/artifacts/app-layout.log", "{}".to_owned()),
    ] {
        let path = p.root().join(file);
        let original = fs::read(&path).unwrap();
        fs::write(&path, new).unwrap();
        check(true);
        assert_eq!(
            signoff::apply(p.root(), &signature).unwrap_err().code,
            "SIGNOFF_VERSION_CONFLICT"
        );
        fs::write(path, original).unwrap();
        check(false);
    }
}

#[test]
fn workbench_refresh_rechecks_completed_tasks_sharing_a_canvas_attachment() {
    if rerun_with_review_receipts!(
        "workbench_refresh_rechecks_completed_tasks_sharing_a_canvas_attachment",
    ) {
        return;
    }
    let mut p = Project::new();
    let path = "product/pm/artifacts/board/spec.md";
    let asset = "product/pm/artifacts/board/icon.svg";
    p.changes(
        vec![
            source("user", "user_statement", "商城退货期限 15 天"),
            source("model", "model_inference", "商城售后模型与异常"),
        ],
        vec![],
    );
    p.write(
        "task_start",
        json!({"id":"task","contract":contract("deliver","project","model_first")}),
    );
    p.checkpoint("knowledge", result());
    let mut synthesis = result();
    synthesis["assessment"] = assessment();
    synthesis["acceptance"] = json!([{"criterion":"明确退货规则","evidence_refs":["user"]}]);
    p.checkpoint("synthesis", synthesis);
    p.changes(
        vec![],
        vec![
            json!({"path":path,"content":"# 售后规则\n签收后 15 天内申请退货。"}),
            json!({"path":asset,"content":"<svg>甲</svg>"}),
            json!({"path":"product/pm/artifacts/board/canvas.json","content":"{}"}),
        ],
    );
    p.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":path,
        "inputs":["user","model"],"checks":[],"supporting_files":[asset]}),
    );
    p.checkpoint("delivery", result());
    p.review_document("spec");
    p.checkpoint("validation", result());
    p.write(
        "task_finish",
        json!({"id":"task","task_revision":p.task()["revision"]}),
    );

    // 模拟另一条完成历史指向同一份登记，保留它自己的验收承诺。
    let mut other = p.task();
    other["id"] = json!("older");
    other["contract"]["acceptance"] = json!(["另行核对物流时效"]);
    fs::write(
        p.root().join(".pm-studio/runs/older.json"),
        serde_json::to_vec(&other).unwrap(),
    )
    .unwrap();
    let check = |changed: bool| {
        let home = p.call("workbench_home", json!({"projects":[p.root()]}));
        let detail = pm_studio::studio::project(p.root()).unwrap();
        assert_eq!(home["projects"][0]["completed"], 2);
        assert_eq!(home["tasks"].as_array().unwrap().len(), 2);
        assert_eq!(
            home["projects"][0]["needs_action"],
            if changed { 2 } else { 1 }
        );
        assert_eq!(home["projects"][0]["revision"], detail["revision"]);
        for item in home["tasks"].as_array().unwrap() {
            let task = detail["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == item["id"])
                .unwrap();
            let pending = changed || item["id"] == "older";
            assert_eq!(item["needs_action"], pending);
            assert_eq!(!task["issues"].as_array().unwrap().is_empty(), pending);
        }
    };
    check(false);
    fs::write(p.root().join(asset), "<svg>乙</svg>").unwrap();
    check(true);
    fs::write(p.root().join(asset), "<svg>甲</svg>").unwrap();
    check(false);
    fs::write(
        p.root()
            .join("product/pm/artifacts/spec-business_review.log"),
        "{}",
    )
    .unwrap();
    check(true);
}

#[test]
fn workbench_refresh_rechecks_registered_documents_sources_signoff_and_evidence() {
    use pm_studio::delivery::signoff;
    if rerun_with_review_receipts!(
        "workbench_refresh_rechecks_registered_documents_sources_signoff_and_evidence",
    ) {
        return;
    }
    let mut p = Project::new();
    let first = "product/pm/artifacts/first.md";
    let second = "product/pm/artifacts/second.md";
    let shared = "product/pm/artifacts/shared.svg";
    p.changes(
        vec![source("user", "user_statement", "会员登录")],
        vec![
            json!({"path":first,"content":"会员甲"}),
            json!({"path":second,"content":"会员乙"}),
            json!({"path":shared,"content":"<svg>甲</svg>"}),
        ],
    );
    for (id, path) in [("first", first), ("second", second)] {
        p.write(
            "artifact_register",
            json!({"id":id,"kind":"document","path":path,"inputs":["user"],"checks":[],"supporting_files":[shared]}),
        );
        p.review_document(id);
    }
    let state = p.call("artifact_status", json!({"id":"first"}));
    let signature = serde_json::from_value(json!({
        "artifact_id":"first", "scope":"artifact", "decision":"approved",
        "expected_artifact_digest":state["manifest"]["artifact_digest"],
        "expected_verification_digest":state["manifest"]["verification_digest"]
    }))
    .unwrap();
    signoff::apply(p.root(), &signature).unwrap();
    let home = || p.call("workbench_home", json!({"projects":[p.root()]}));
    let initial = home();
    let summary = &initial["projects"][0];
    assert_eq!(summary["docs"], 2);
    assert_eq!(summary["pending_review"], 0);
    assert_eq!(summary["revision"], p.revision());
    assert!(!initial.to_string().contains("会员甲"));
    // 同一附件绑定两份登记。外部等长修改且保留修改时间也会使二者失效。
    let asset = p.root().join(shared);
    let modified = asset.metadata().unwrap().modified().unwrap();
    fs::write(&asset, "<svg>乙</svg>").unwrap();
    fs::File::options()
        .write(true)
        .open(&asset)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let edited = home();
    assert_eq!(edited["projects"][0]["pending_docs"], 2);
    assert_ne!(edited["projects"][0]["revision"], summary["revision"]);
    let detail = pm_studio::studio::project(p.root()).unwrap();
    assert_eq!(
        detail["artifacts"][0]["human_signoff"]["overall"]["stale"],
        true
    );
    assert_eq!(
        signoff::apply(p.root(), &signature).unwrap_err().code,
        "SIGNOFF_VERSION_CONFLICT"
    );
    fs::remove_file(&asset).unwrap();
    assert_eq!(home()["projects"][0]["pending_docs"], 2);
    fs::write(&asset, "<svg>甲</svg>").unwrap();
    assert_eq!(home()["projects"][0], *summary);
    // 两份登记共用本次读取的真实摘要，但仍逐份核对各自的内容报告。
    let manifest_path = p.root().join("product/pm/manifests/second.json");
    let original_manifest = fs::read(&manifest_path).unwrap();
    let mut manifest: Value = serde_json::from_slice(&original_manifest).unwrap();
    let report = manifest["reports"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|report| report["check"] == "content")
        .unwrap();
    report["evidence_digests"][shared] = json!(digest(b"old"));
    fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let invalid = home();
    assert_eq!(invalid["projects"][0]["pending_docs"], 1);
    assert_eq!(invalid["notifications"][0]["route"]["id"], "second");
    fs::write(manifest_path, original_manifest).unwrap();
    // 相同长度的外部改稿也必须在下一次读取失效。
    fs::write(p.root().join(first), "会员丙").unwrap();
    let changed = home();
    assert_ne!(changed["projects"][0]["revision"], summary["revision"]);
    assert_eq!(changed["projects"][0]["pending_docs"], 1);
    assert_eq!(changed["notifications"][0]["route"]["id"], "first");
    fs::write(p.root().join(first), "会员甲").unwrap();
    let source_file = p.root().join(
        p.call("context_read", json!({"id":"user"}))["path"]
            .as_str()
            .unwrap(),
    );
    let original = fs::read_to_string(&source_file).unwrap();
    fs::write(&source_file, original.replace("会员登录", "会员登出")).unwrap();
    assert_eq!(home()["projects"][0]["pending_docs"], 2);
    fs::write(&source_file, "损坏的来源记录").unwrap();
    assert_eq!(home()["projects"][0]["pending_review"], 2);
    fs::write(&source_file, original).unwrap();
    assert_eq!(home()["projects"][0]["pending_review"], 0);
    fs::write(
        p.root()
            .join("product/pm/artifacts/second-business_review.log"),
        "{}",
    )
    .unwrap();
    assert_eq!(home()["projects"][0]["pending_docs"], 1);
    let signatures = p.root().join("product/pm/signoffs");
    fs::create_dir_all(&signatures).unwrap();
    fs::write(signatures.join("first.json"), "{").unwrap();
    let broken = home();
    assert_eq!(broken["projects"][0]["pending_review"], 2);
    assert!(
        broken["notifications"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["route"]["id"] == "first" && n["severity"] == "error")
    );
}

#[test]
fn same_stem_edit_invalidates_evidence_and_signoff_even_when_contract_is_independent() {
    use pm_studio::delivery::{read_manifest, signoff};
    let mut p = Project::new();
    let path = "product/pm/artifacts/spec.md";
    let rules = "product/pm/artifacts/spec.rules.json";
    let definition = json!({"id":"R01","source_refs":["user"],"status":"decided","actor":"会员","decision":"输错 5 次后锁定 30 分钟","precondition":"登录时密码错误","effect":"达到阈值时锁定","failure":"不足 5 次不锁定"});
    let contract = json!([definition]).to_string();
    p.changes(vec![source("user","user_statement","输错 5 次后锁定 30 分钟")], vec![
        json!({"path":path,"content":"## [R01] 会员登录\n输错 5 次后锁定 30 分钟。\n## [R02] 隐私条款\n条款原文\n"}),
        json!({"path":rules,"content":contract}),
    ]);
    let mut rule = definition;
    rule["success_case"] = json!("document-text");
    rule["no_failure_reason"] = json!("仅核验本次测试文档全文的读取");
    let registration = |text: String| {
        json!({
            "id":"spec", "kind":"document", "path":path, "inputs":["user"], "checks":[],
            "rule_contract":rules, "business_rules":[rule],
            "verification_cases":[{"id":"document-text","check":"business_review",
                "procedure":"逐字核对原稿","expected":text,"covers":["rule:R01"]}]
        })
    };
    let original = fs::read_to_string(p.root().join(path)).unwrap();
    p.write("artifact_register", registration(original));
    p.review_document("spec");
    let before = p.call("artifact_status", json!({"id":"spec"}));
    assert_eq!(before["passed"], true);
    let signature: signoff::SignoffInput = serde_json::from_value(json!({
        "artifact_id":"spec", "scope":"artifact", "decision":"approved",
        "expected_artifact_digest":before["manifest"]["artifact_digest"],
        "expected_verification_digest":before["manifest"]["verification_digest"]
    }))
    .unwrap();
    let signoff_stale = |p: &Project| {
        let ws = Workspace::open_readonly(p.root()).unwrap();
        let manifest = read_manifest(&ws, "spec").unwrap();
        signoff::view(&ws, &manifest).unwrap()["overall"]["stale"].clone()
    };
    signoff::apply(p.root(), &signature).unwrap();
    assert_eq!(signoff_stale(&p), false);
    p.call("doc_edit",json!({"path":path,"action":"replace_section","anchor":"R01","content":"连续输错密码 5 次后锁定 30 分钟。"}));
    assert_eq!(fs::read_to_string(p.root().join(rules)).unwrap(), contract);
    let stale = p.call("artifact_status", json!({"id":"spec"}));
    assert_eq!(stale["current"], false);
    assert_eq!(stale["passed"], false);
    assert_eq!(stale["stale_inputs"], json!([path]));
    assert_eq!(signoff_stale(&p), true);
    assert_eq!(
        signoff::apply(p.root(), &signature).unwrap_err().code,
        "SIGNOFF_VERSION_CONFLICT"
    );
    p.call("artifact_register",json!({"operation_id":"refresh-spec","expected_revision":p.revision(),"input":{"id":"spec","refresh_digests":true}}));
    // 刷新登记保留旧报告。正文检查与业务复验必须各自重新完成。
    let refreshed = p.call("artifact_status", json!({"id":"spec","verbose":true}));
    let revised = fs::read_to_string(p.root().join(path)).unwrap();
    assert_eq!(
        refreshed["manifest"]["file_digests"][path],
        digest(revised.as_bytes())
    );
    assert_eq!(refreshed["stale_inputs"], json!([path]));
    assert_eq!(refreshed["passed"], false);
    assert_eq!(signoff_stale(&p), true);
    p.write("artifact_check", json!({"id":"spec","reports":[]}));
    let checked = p.call("artifact_status", json!({"id":"spec"}));
    assert_eq!(checked["current"], true);
    assert_eq!(checked["passed"], false);
    assert_eq!(
        checked["missing_or_failed_checks"],
        json!(["business_review"])
    );
    p.write("artifact_register", registration(revised));
    p.review_document("spec");
    assert_eq!(
        p.call("artifact_status", json!({"id":"spec"}))["passed"],
        true
    );
    assert_eq!(signoff_stale(&p), true);
}

#[test]
fn remediation_l4_revert_and_reverify_does_not_revive_signoff() {
    use pm_studio::delivery::signoff::{SignoffInput, apply, view};
    let mut p = Project::new();
    let path = "product/pm/artifacts/spec.md";
    p.changes(
        vec![source("user", "user_statement", "退货期限")],
        vec![json!({"path":path,"content":"7 天"})],
    );
    let register = json!({"id":"spec","kind":"document","path":path,"inputs":["user"],"checks":[]});
    p.write("artifact_register", register.clone());
    p.review_document("spec");
    let m = p.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    apply(
        p.root(),
        &SignoffInput {
            artifact_id: "spec".into(),
            scope: "artifact".into(),
            decision: "approved".into(),
            comment: "隔离签收机制测试".into(),
            request_id: None,
            expected_artifact_digest: Some(m["artifact_digest"].as_str().unwrap().into()),
            expected_verification_digest: Some(m["verification_digest"].as_str().unwrap().into()),
        },
    )
    .unwrap();
    for value in ["15 天", "7 天"] {
        p.changes(vec![], vec![json!({"path":path,"content":value})]);
        assert_eq!(
            p.call("artifact_status", json!({"id":"spec"}))["passed"],
            false
        );
        p.write("artifact_register", register.clone());
        p.review_document("spec");
        let ws = Workspace::open_readonly(p.root()).unwrap();
        let m = pm_studio::delivery::read_manifest(&ws, "spec").unwrap();
        assert_eq!(
            pm_studio::delivery::status(&ws, "spec").unwrap()["passed"],
            true
        );
        assert_eq!(view(&ws, &m).unwrap()["overall"]["stale"], true);
    }
}

#[test]
fn remediation_r4_one_request_survives_renaming_and_reclassification() {
    let mut p = Project::new();
    p.changes(
        vec![source("user", "user_statement", "本次委托按原材料执行")],
        vec![],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["goal"] = json!("单页退款金额改为 15 元");
    c["change_tier"] = json!("ui_local");
    c["run_id"] = json!("first");
    p.write("task_start", json!({"id":"amount","contract":c}));
    c["run_id"] = json!("second");
    c["goal"] = json!("只改错字");
    c["acceptance"] = json!(["局部错字"]);
    c["artifacts"] = json!(["page"]);
    p.write("task_start", json!({"id":"rename","contract":c}));
    let state = p.call("task_resume", json!({"id":"rename"}));
    assert_eq!(state["review_policy"]["required"], true, "{state}");
    assert_eq!(state["task"]["contract_basis"][0]["commission"], "amount");
}

#[test]
fn remediation_r4_inline_logic_is_not_a_typo() {
    let mut p = Project::new();
    let path = "product/pm/artifacts/order.html";
    p.changes(
        vec![source("user", "user_statement", "仅改错字")],
        vec![json!({"path":path,"content":"<p>详清</p><script>const allowed=false</script>"})],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["goal"] = json!("只改错字");
    c["acceptance"] = json!(["局部错字"]);
    c["change_tier"] = json!("ui_local");
    p.write("task_start", json!({"id":"typo","contract":c}));
    for (allowed, expected) in [(false, false), (true, true)] {
        p.changes(vec![],vec![json!({"path":path,"content":format!("<p>详情</p><script>const allowed={allowed}</script>")})]);
        let state = p.call("task_resume", json!({"id":"typo"}));
        assert_eq!(state["review_policy"]["required"], expected);
    }
}

#[test]
fn remediation_r5_prototype_or_specification_first_uses_the_same_checks() {
    for prototype_first in [true, false] {
        let mut p = Project::new();
        let path = "product/pm/artifacts/app.html";
        p.changes(vec![source("user","user_statement","核对既有页面给定的退货期限 15 天"),source("model","model_inference","售后边界")],vec![json!({"path":path,"content":"<main data-trace-page='app'><p data-trace-ref='user'>退货期限 15 天</p><button>查看</button></main>"})]);
        let mut c = contract("deliver", "project", "model_first");
        c["artifacts"] = json!(["app"]);
        p.write("task_start", json!({"id":"task","contract":c}));
        let prototype = |p: &mut Project| {
            let mut registration = json!({"id":"app","kind":"prototype","path":path,"inputs":["user"],"checks":[],"prototype_plan":{"design_basis":"用户提供的固定旧版页面","tokens":{"text":"#111"},"pages":[{"id":"app","primary_job":"查看退货时间","trace_refs":["user"],"required_text":["退货期限"],"actions":["查看"],"states":["已查看"]}]}});
            plan_fixture(&mut registration);
            registration["verification_cases"][0]["covers"]
                .as_array_mut()
                .unwrap()
                .push(json!("acceptance:明确退货规则"));
            p.write("artifact_register", registration);
            p.checkpoint("delivery", result());
        };
        if prototype_first {
            prototype(&mut p);
        }
        p.checkpoint("knowledge", result());
        let mut synthesis = result();
        synthesis["assessment"] = assessment();
        synthesis["acceptance"] = json!([{"criterion":"明确退货规则","evidence_refs":["user"]}]);
        p.checkpoint("synthesis", synthesis);
        if !prototype_first {
            prototype(&mut p);
        }
        assert_eq!(p.task()["stage"], "validation");
        assert_eq!(
            p.call("artifact_status", json!({"id":"app"}))["passed"],
            false
        );
        let reports = [
            "browser_interaction",
            "accessibility",
            "business_content",
            "visual",
            "layout",
        ]
        .into_iter()
        .map(|check| {
            p.report(
                "app",
                check,
                "passed",
                vec![(check, json!("fixture-observed"))],
            )
        })
        .collect::<Vec<_>>();
        p.write("artifact_check", json!({"id":"app","reports":reports}));
        p.checkpoint("validation", result());
        p.write(
            "task_finish",
            json!({"id":"task","task_revision":p.task()["revision"]}),
        );
        assert_eq!(
            p.call("task_resume", json!({"id":"task"}))["whole_delivery"],
            true
        );
    }
}

#[test]
fn remediation_g2_expiry_question_stops_only_the_affected_scope() {
    let mut p = Project::new();
    let mut card = v51_decision_card_record("expiry", "L3");
    card["decision_card"]["question"] = json!("原抵扣积分已过期是否退回？");
    card["decision_card"]["options"] =
        json!([{"id":"A","label":"按原到期日退回"},{"id":"B","label":"不退过期部分"}]);
    card["decision_card"]["impact_scope"] = json!({"rules":["expired_points"]});
    p.changes(vec![card], vec![]);
    for (name, goal, blocked) in [
        ("expired", "expired_points 退回已过期积分", true),
        ("normal", "有效积分撤单退回 100", false),
    ] {
        let mut c = contract("deliver", "project", "model_first");
        c["context_refs"] = json!([]);
        c["goal"] = json!(goal);
        c["artifacts"] = json!([name]);
        c["acceptance"] = json!(["初始 20 撤单后 120，重复无新增"]);
        p.write("task_start", json!({"id":name,"contract":c}));
        let state = p.call("task_resume", json!({"id":name}));
        assert_eq!(state["state"] == "等待决定", blocked);
        assert_eq!(state["whole_delivery"], false);
        let task = serde_json::from_value(state["task"].clone()).unwrap();
        assert_eq!(
            v52_05c_finish_gate_code(p.root(), &task).as_deref(),
            Some(if blocked {
                "DECISION_PENDING"
            } else {
                "AUTOPILOT_REVIEW_MISSING"
            })
        );
    }
}

#[test]
fn remediation_a4_contract_write_is_also_protected_by_a_document_lease() {
    let mut p = Project::new();
    let path = "product/pm/artifacts/prd.md";
    p.changes(
        vec![],
        vec![json!({"path":path,"content":"# 规则\n## [R01] 审批\n原稿"})],
    );
    let item=p.call("workbench_requests",json!({"action":"create","kind":"doc","prompt":"补充审批","target":{"file":path,"anchor":"R01"}}));
    p.call(
        "workbench_requests",
        json!({"action":"claim","id":item["request"]["id"],"actor":"author","run_id":"active"}),
    );
    assert_eq!(
        p.call("doc_compile_contract", json!({"path":path,"write":false}))["written"],
        false
    );
    let err = api::execute(
        p.root(),
        "doc_compile_contract",
        json!({"path":path,"write":true,"run_id":"expired"}),
    )
    .unwrap_err();
    assert_eq!(err.code, "REQUEST_NOT_OWNED");
    assert!(
        !p.root()
            .join("product/pm/artifacts/prd.rules.json")
            .exists()
    );
}

#[test]
fn remediation_r4_css_color_is_local_but_content_is_not() {
    let mut p = Project::new();
    let path = "product/pm/artifacts/store.css";
    p.changes(
        vec![source("user", "user_statement", "只改配色")],
        vec![json!({"path":path,"content":"button{color:#112233}.hint{content:'7 天'}"})],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["goal"] = json!("局部配色");
    c["acceptance"] = json!(["按钮配色"]);
    c["change_tier"] = json!("ui_local");
    p.write("task_start", json!({"id":"paint","contract":c}));
    for (days, required) in [(7, false), (15, true)] {
        p.changes(vec![],vec![json!({"path":path,"content":format!("button{{color:#223344}}.hint{{content:'{days} 天'}}")})]);
        assert_eq!(
            p.call("task_resume", json!({"id":"paint"}))["review_policy"]["required"],
            required
        );
    }
}

#[test]
fn remediation_r4_transcription_cannot_invent_a_new_deadline() {
    let mut p = Project::new();
    p.changes(
        vec![
            source("user", "user_statement", "商城退货期限 7 天"),
            source("model", "model_inference", "售后模型"),
        ],
        vec![],
    );
    p.write(
        "task_start",
        json!({"id":"task","contract":contract("deliver","project","model_first")}),
    );
    p.checkpoint("knowledge", result());
    let mut summary = result();
    summary["assessment"] = assessment();
    summary["acceptance"] = json!([{"criterion":"明确退货规则","evidence_refs":["user"]}]);
    p.checkpoint("synthesis", summary);
    p.changes(vec![],vec![json!({"path":"product/pm/artifacts/spec.md","content":"# 售后规则\n签收后 15 天内申请退货。"})]);
    p.write("artifact_register",json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user","model"],"checks":[]}));
    assert_eq!(
        p.call("task_resume", json!({"id":"task"}))["review_policy"]["required"],
        true
    );
}

#[test]
fn project_memory_review_scopes_candidates_but_keeps_original_commission_and_old_receipts() {
    if rerun_with_review_receipts!(
        "project_memory_review_scopes_candidates_but_keeps_original_commission_and_old_receipts",
    ) {
        return;
    }
    let mut p = Project::new();
    p.changes(
        vec![source("user", "user_statement", "用户要求退回原订单积分")],
        vec![],
    );
    let mut contract = contract("deliver", "project", "model_first");
    contract["autopilot"] = json!(true);
    contract["run_id"] = json!("run-memory");
    api::execute(p.root(),"task_start",json!({"operation_id":"start","expected_revision":p.revision(),"_trace":{"task_id":"memory","run_id":"run-memory"},"input":{"id":"memory","contract":contract}})).unwrap();
    let task: pm_studio::workflow::Task =
        serde_json::from_value(p.call("task_resume", json!({"id":"memory"}))["task"].clone())
            .unwrap();
    let revision = |p: &Project| {
        pm_studio::workflow_review::launch_revision(p.root(), "memory", "run-memory").unwrap()
    };
    let initial = revision(&p);
    let report = v52_05c_run_report("run-memory", "memory", "完成积分退还");
    let review = v52_06_review("memory", "run-memory", &initial, 1, "- 无发现");
    p.changes(
        vec![],
        vec![
            json!({"path":"product/pm/artifacts/deliveries/run-memory.md","content":report}),
            json!({"path":"product/pm/artifacts/reviews/run-memory-r1.md","content":review}),
        ],
    );
    v52_06_review_launch(
        &review,
        "memory",
        "run-memory",
        "launch-r6",
        1,
        &initial,
        &initial,
    );
    let gate = |p: &Project| v52_05c_finish_gate_code(p.root(), &task);
    assert_eq!(gate(&p), None);
    let mut draft = json!({"schema_version":1,"id":"different-shift","kind":"concept","title":"排班候选","body":"仅供比较","status":"proposed","source_refs":["user"],"relations":[],"rationale":"限定另一模块"});
    p.changes(vec![draft.clone()], vec![]);
    // 旧版未标算法的回执仍然严格核全量。
    assert_eq!(
        gate(&p).as_deref(),
        Some("AUTOPILOT_REVIEW_ISOLATION_INVALID")
    );
    let receipt =
        Path::new(&std::env::var("PM_STUDIO_REVIEW_RECEIPTS").unwrap()).join("launch-r6.json");
    let mut fixture: Value = serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    fixture["revision_algorithm"] = json!("project-review-v2");
    fs::write(&receipt, serde_json::to_vec(&fixture).unwrap()).unwrap();
    assert_eq!(revision(&p), initial);
    assert_eq!(gate(&p), None);
    draft["body"] = json!("仅调整排班会议纪要");
    p.changes(vec![draft], vec![]);
    assert_eq!(gate(&p), None);
    for body in ["班次排班的独立猜测", "第二版班次假设"] {
        p.changes(vec![source("roster-clue", "model_inference", body)], vec![]);
        assert_eq!(revision(&p), initial);
        assert_eq!(gate(&p), None);
    }
    let saved = receipt.with_extension("private");
    fs::rename(&receipt, &saved).unwrap();
    let missing = p.call("task_resume", json!({"id":"memory"}));
    assert_ne!(missing["review_policy"]["state"], "verified");
    assert_eq!(missing["whole_delivery"], false);
    fs::rename(&saved, &receipt).unwrap();
    let file = p.root().join("product/pm/sources/user.md");
    let moved = file.with_file_name("source-renamed.md");
    fs::rename(&file, &moved).unwrap();
    assert_ne!(revision(&p), initial);
    assert!(gate(&p).is_some());
    fs::rename(&moved, &file).unwrap();
    assert_eq!(gate(&p), None);
    p.changes(
        vec![source("user", "user_statement", "退回积分的原话已改")],
        vec![],
    );
    assert_ne!(revision(&p), initial);
    assert!(gate(&p).is_some());
}
