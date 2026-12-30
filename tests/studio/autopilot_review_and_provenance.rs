use super::*;

#[test]
fn v52_05a_autopilot_task_requires_explicit_run_identity_and_no_run_conflict() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "自主交付来源")],
        vec![],
    );
    let mut contract_json = contract("discuss", "project", "model_first");
    contract_json["autopilot"] = json!(true);
    contract_json["run_id"] = json!("run-5a-1");
    let rev = project.revision();
    let err = api::execute(project.root(), "task_start", json!({"operation_id":"a1","expected_revision":rev,"input":{"id":"auto-1","contract":contract_json}})).unwrap_err();
    assert_eq!(err.code, "AUTOPILOT_IDENTITY_REQUIRED");
    let rev = project.revision();
    let started = api::execute(project.root(), "task_start", json!({"operation_id":"a2","expected_revision":rev,"_trace":{"task_id":"auto-1","run_id":"run-5a-1"},"input":{"id":"auto-1","contract":contract_json}})).unwrap();
    assert_eq!(started["operation_id"], "a2");
    let resumed = project.call("task_resume", json!({"id":"auto-1"}));
    assert_eq!(resumed["task"]["contract"]["run_id"], "run-5a-1");
    assert_eq!(resumed["task"]["contract_basis"][0]["kind"], "initial");
    let rev = project.revision();
    let err = api::execute(project.root(), "task_start", json!({"operation_id":"a3","expected_revision":rev,"_trace":{"task_id":"auto-2","run_id":"run-5a-1"},"input":{"id":"auto-2","contract":contract_json}})).unwrap_err();
    assert_eq!(err.code, "AUTOPILOT_RUN_CONFLICT");
}

#[test]
fn v52_05b_run_report_template_and_validation() {
    let body = "# 交付报告\n\n## 本轮结论\n完成\n\n## 交付物清单\n- 首页\n\n## 待你拍板\n- 无阻塞决策；后续按已确认范围推进\n\n## 不确定清单\n- 来源类型：user_statement；目前无未核实缺口\n\n## 评审结论\n待评审\n\n## 自检结果\n- 通过\n";
    let ok = format!("---\ntemplate: run-report\nrun_id: r1\n---\n{body}");
    assert!(pm_studio::doc::run_report::validate_run_report_text(&ok).is_empty());
    assert!(!pm_studio::doc::run_report::validate_run_report_text(body).is_empty());
    let missing = ok.replace("## 评审结论", "## 其他");
    assert!(
        pm_studio::doc::run_report::validate_run_report_text(&missing)
            .iter()
            .any(|i| i.contains("评审结论"))
    );
    let setup = fs::read_to_string(
        env!("CARGO_MANIFEST_DIR").to_string() + "/.agents/skills/pm-studio/scripts/setup.mjs",
    )
    .unwrap();
    assert!(setup.contains("references/templates/run-report.md"));
}

#[test]
fn v52_05c_autopilot_finish_gate_path_linkage_and_scoped_pending_answers() {
    let mut project = Project::new();
    project.changes(
        vec![
            source("user", "user_statement", "用户要求 orders 页面显示正确"),
            v51_decision_card_record("v52-05c-related", "L2"),
            v51_decision_card_record("v52-05c-unrelated", "L2"),
        ],
        vec![],
    );
    // 两张卡都被人类改选 → needs_apply。related 的 impact_scope 命中本轮验收文本里的 orders。
    let mut unrelated =
        project.call("context_read", json!({"id":"v52-05c-unrelated"}))["record"].clone();
    unrelated["decision_card"]["impact_scope"] = json!({"pages":["billing"],"rules":["R99"]});
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-05c-scope","expected_revision":project.revision(),"reason":"改无关卡作用域","records":[unrelated],"artifacts":[],"auto_apply":true})).unwrap();
    pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-05c-related",
        "answer",
        Some("B"),
        None,
    )
    .unwrap();
    pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-05c-unrelated",
        "answer",
        Some("B"),
        None,
    )
    .unwrap();

    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-5c");
    c["acceptance"] = json!(["orders 页面显示正确"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-05c-start","expected_revision":project.revision(),"_trace":{"task_id":"auto-5c","run_id":"run-5c"},"input":{"id":"auto-5c","contract":c}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-5c"}))["task"].clone(),
    )
    .unwrap();

    // 报告缺失
    assert_eq!(
        v52_05c_finish_gate_code(project.root(), &task).as_deref(),
        Some("AUTOPILOT_REPORT_MISSING")
    );

    // 旧路径 data_root/deliveries 不再受理（公开入口 PATH_REJECTED）
    let old = v52_05c_run_report("run-5c", "auto-5c", "完成");
    let old_err = api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-05c-oldpath","expected_revision":project.revision(),"reason":"旧路径","records":[],"artifacts":[{"path":"product/pm/deliveries/run-5c.md","content":old}],"auto_apply":true})).unwrap_err();
    assert_eq!(old_err.code, "PATH_REJECTED");

    // run_id 与文件名不符 → AUTOPILOT_REPORT_INVALID
    let mismatched = v52_05c_run_report("other", "auto-5c", "完成");
    let err = api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-05c-badrun","expected_revision":project.revision(),"reason":"错轮报告","records":[],"artifacts":[{"path":"product/pm/artifacts/deliveries/run-5c.md","content":mismatched}],"auto_apply":true})).unwrap_err();
    assert_eq!(err.code, "AUTOPILOT_REPORT_INVALID");

    // 合法报告写入 artifacts/deliveries/<run_id>.md 成功
    let report_path = "product/pm/artifacts/deliveries/run-5c.md";
    let report = v52_05c_run_report("run-5c", "auto-5c", "完成 orders 页面");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-05c-report","expected_revision":project.revision(),"reason":"写本轮 run-report","records":[],"artifacts":[{"path":report_path,"content":report}],"auto_apply":true})).unwrap();

    // 相关卡尚未回写 → 阻断；无关卡只列待核实，不阻断
    let (blocking, unverified) = {
        let ws = Workspace::open(project.root()).unwrap();
        pm_studio::workflow_autopilot::pending_answer_scope(&ws, &task).unwrap()
    };
    assert_eq!(blocking, vec!["v52-05c-related".to_string()]);
    assert!(unverified.contains(&"v52-05c-unrelated".to_string()));
    {
        let ws = Workspace::open(project.root()).unwrap();
        let err = pm_studio::workflow_autopilot::finish_gates(&ws, &task).unwrap_err();
        assert_eq!(err.code, "AUTOPILOT_ANSWERS_UNAPPLIED");
        assert!(err.message.contains("v52-05c-related"));
        assert!(!err.message.contains("v52-05c-unrelated"));
    }

    // task_resume 给出同一结论
    let resumed = project.call("task_resume", json!({"id":"auto-5c"}));
    assert_eq!(resumed["autopilot"]["report"], "ok");
    assert_eq!(
        resumed["autopilot"]["pending_answers"],
        json!(["v52-05c-related"])
    );
    assert!(
        resumed["autopilot"]["unverified_answers"]
            .as_array()
            .unwrap()
            .contains(&json!("v52-05c-unrelated"))
    );

    // 建立真实复验通过的本轮产物
    project.changes(
        vec![],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"orders 页面显示正确"})],
    );
    project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}),
    );
    project.review_document("spec");
    // 回写 applied_at 后放行（无关卡仍未处理，但不阻断本轮）
    let mut applied =
        project.call("context_read", json!({"id":"v52-05c-related"}))["record"].clone();
    applied["decision_card"]["applied_at"] = json!(1_700_000_000_000u64);
    applied["decision_card"]["applied_note"] =
        json!("已按改选更新 orders 页面与规则 R12 | artifact:spec");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-05c-applied","expected_revision":project.revision(),"reason":"回写本轮相关卡","records":[applied],"artifacts":[],"auto_apply":true})).unwrap();
    assert_eq!(
        v52_05c_finish_gate_code(project.root(), &task).as_deref(),
        Some("AUTOPILOT_REVIEW_MISSING")
    );

    // task_id 不符 → 校验失败
    let wrong_task = v52_05c_run_report("run-5c", "another-task", "完成");
    assert!(
        pm_studio::doc::run_report::validate_run_report_for(&wrong_task, "run-5c", Some("auto-5c"))
            .iter()
            .any(|issue| issue.contains("task_id"))
    );
    assert!(
        pm_studio::doc::run_report::validate_run_report_for(&report, "run-5c", Some("auto-5c"))
            .is_empty()
    );
}

#[test]
fn v52_06_review_gate_rounds_dispositions_and_immutability() {
    if rerun_with_review_receipts!("v52_06_review_gate_rounds_dispositions_and_immutability") {
        return;
    }
    let mut project = Project::new();
    project.changes(
        vec![source(
            "user",
            "user_statement",
            "用户要求 orders 页面显示正确",
        )],
        vec![],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-6");
    c["acceptance"] = json!(["orders 页面显示正确"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-06-start","expected_revision":project.revision(),"_trace":{"task_id":"auto-6","run_id":"run-6"},"input":{"id":"auto-6","contract":c}})).unwrap();
    let task: pm_studio::workflow::Task =
        serde_json::from_value(project.call("task_resume", json!({"id":"auto-6"}))["task"].clone())
            .unwrap();
    project.changes(
        vec![],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"退货规则"})],
    );
    project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}),
    );
    project.review_document("spec");
    assert_eq!(
        project.call("artifact_status", json!({"id":"spec"}))["passed"],
        true
    );
    let review_revision = pm_studio::workflow_review::current_review_revision(
        &Workspace::open(project.root()).unwrap(),
        &task,
    )
    .unwrap();
    let report_path = "product/pm/artifacts/deliveries/run-6.md";
    let report = v52_05c_run_report("run-6", "auto-6", "完成 orders 页面");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06-report","expected_revision":project.revision(),"reason":"写 run-6 报告","records":[],"artifacts":[{"path":report_path,"content":report}],"auto_apply":true})).unwrap();
    assert_eq!(
        v52_05c_finish_gate_code(project.root(), &task).as_deref(),
        Some("AUTOPILOT_REVIEW_MISSING")
    );

    // 无效评审原件（无 template）→ changes_prepare 拒绝
    let bad = "# 独立评审报告\n\n## 评审范围与版本\n- x\n\n## 关键预期与反例\n- x\n\n## 问题\n- 无发现\n\n## 已审范围、限制与结果\n- x\n";
    let err = api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06-badreview","expected_revision":project.revision(),"reason":"坏评审原件","records":[],"artifacts":[{"path":"product/pm/artifacts/reviews/run-6-r1.md","content":bad}],"auto_apply":true})).unwrap_err();
    assert_eq!(err.code, "AUTOPILOT_REVIEW_INVALID");

    // 第 1 轮原件：一个 blocker 问题
    let review_path = "product/pm/artifacts/reviews/run-6-r1.md";
    let review1 = v52_06_review(
        "auto-6",
        "run-6",
        &review_revision,
        1,
        "- R1 | wrong_judgment | blocker | 订单页 | 复现：重复撤销多退一笔",
    );
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06-review1","expected_revision":project.revision(),"reason":"提交 r1 评审原件","records":[],"artifacts":[{"path":review_path,"content":review1}],"auto_apply":true})).unwrap();
    v52_06_review_launch(
        &review1,
        "auto-6",
        "run-6",
        "launch-r6",
        1,
        &review_revision,
        &pm_studio::workflow_review::current_review_revision(
            &Workspace::open(project.root()).unwrap(),
            &task,
        )
        .unwrap(),
    );
    assert_eq!(
        v52_05c_finish_gate_code(project.root(), &task).as_deref(),
        Some("AUTOPILOT_REVIEW_UNRESOLVED")
    );

    // 历史原件不可覆盖
    let tampered = review1.replace("重复撤销多退一笔", "无问题");
    let err = api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06-tamper","expected_revision":project.revision(),"reason":"作者篡改原件","records":[],"artifacts":[{"path":review_path,"content":tampered}],"auto_apply":true})).unwrap_err();
    assert_eq!(err.code, "REVIEW_IMMUTABLE");

    // 作者在 run-report 评审结论一节回写 fixed + evidence → 放行
    let fixed_report = report.replace(
        "## 评审结论\n待评审",
        "## 评审结论\n- r1 R1 fixed: 已修复重复入账 | evidence: artifact:spec",
    );
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06-fixed","expected_revision":project.revision(),"reason":"回写作者处置","records":[],"artifacts":[{"path":report_path,"content":fixed_report}],"auto_apply":true})).unwrap();
    assert_eq!(v52_05c_finish_gate_code(project.root(), &task), None);

    // fixed 无复验证据 → 仍未解除
    let fixed_no_evidence =
        report.replace("## 评审结论\n待评审", "## 评审结论\n- r1 R1 fixed: 已修复");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06-fixed-noev","expected_revision":project.revision(),"reason":"回写无证据处置","records":[],"artifacts":[{"path":report_path,"content":fixed_no_evidence}],"auto_apply":true})).unwrap();
    assert_eq!(
        v52_05c_finish_gate_code(project.root(), &task).as_deref(),
        Some("AUTOPILOT_REVIEW_UNRESOLVED")
    );

    // rebutted 不能自行解除
    let rebutted = report.replace(
        "## 评审结论\n待评审",
        "## 评审结论\n- r1 R1 rebutted: 我认为不是问题",
    );
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06-rebut","expected_revision":project.revision(),"reason":"作者反驳","records":[],"artifacts":[{"path":report_path,"content":rebutted}],"auto_apply":true})).unwrap();
    assert_eq!(
        v52_05c_finish_gate_code(project.root(), &task).as_deref(),
        Some("AUTOPILOT_REVIEW_UNRESOLVED")
    );

    // 第 2 轮仍 unresolved → 升级给人（两轮上限）
    let review2 = v52_06_review(
        "auto-6",
        "run-6",
        &review_revision,
        2,
        "- R1 | wrong_judgment | blocker | 订单页 | 仍未修复",
    )
    .replace("launch:launch-r6", "launch:launch-r6-r2");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06-review2","expected_revision":project.revision(),"reason":"提交 r2 评审原件","records":[],"artifacts":[{"path":"product/pm/artifacts/reviews/run-6-r2.md","content":review2}],"auto_apply":true})).unwrap();
    v52_06_review_launch(
        &review2,
        "auto-6",
        "run-6",
        "launch-r6-r2",
        2,
        &review_revision,
        &pm_studio::workflow_review::current_review_revision(
            &Workspace::open(project.root()).unwrap(),
            &task,
        )
        .unwrap(),
    );
    assert_eq!(
        v52_05c_finish_gate_code(project.root(), &task).as_deref(),
        Some("AUTOPILOT_REVIEW_ESCALATED")
    );

    let mut follow = c.clone();
    follow["parent_id"] = json!("auto-6");
    follow["run_id"] = json!("after-6");
    let next=project.call("task_start",json!({"operation_id":"follow-6", "expected_revision":project.revision(),"_trace":{"task_id":"child-6","run_id":"after-6"},"input":{"id":"child-6","contract":follow}}));
    assert_eq!(next["review_policy"]["state"], "escalated");
    assert_eq!(next["state"], "等待决定");
    assert_eq!(next["whole_delivery"], false);
    // 第 3 轮被拒绝
    let review3 = v52_06_review(
        "auto-6",
        "run-6",
        &review_revision,
        3,
        "- R1 | wrong_judgment | blocker | 订单页 | 第三轮",
    );
    let err = api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06-review3","expected_revision":project.revision(),"reason":"提交 r3 评审原件","records":[],"artifacts":[{"path":"product/pm/artifacts/reviews/run-6-r3.md","content":review3}],"auto_apply":true})).unwrap_err();
    assert_eq!(err.code, "AUTOPILOT_REVIEW_INVALID");

    // 越权报告作废
    let violated = review1.replace(
        "isolation_evidence: launch:launch-r6\n---",
        "isolation_evidence: launch:launch-r6\nscope_violation: true\n---",
    );
    assert!(
        pm_studio::doc::review_report::validate_review_report_for(&violated, "run-6", Some(1))
            .iter()
            .any(|issue| issue.contains("scope_violation"))
    );
    let missing_reviewer = review1.replace("reviewer: test-reviewer\n", "");
    assert!(
        pm_studio::doc::review_report::validate_review_report_for(
            &missing_reviewer,
            "run-6",
            Some(1)
        )
        .iter()
        .any(|issue| issue.contains("reviewer"))
    );
    let missing_revision = review1.replace(&format!("reviewed_revision: {review_revision}\n"), "");
    assert!(
        pm_studio::doc::review_report::validate_review_report_for(
            &missing_revision,
            "run-6",
            Some(1)
        )
        .iter()
        .any(|issue| issue.contains("reviewed_revision"))
    );
    // 处置解析
    let d = pm_studio::doc::review_report::parse_dispositions(
        "## 评审结论\n- r1 R1 fixed: 好 | evidence: a,b\n",
    );
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].kind, "fixed");
    assert_eq!(d[0].evidence, vec!["a".to_string(), "b".to_string()]);
}

#[test]
fn v52_06_fixed_evidence_must_be_real_current_and_same_round() {
    if rerun_with_review_receipts!("v52_06_fixed_evidence_must_be_real_current_and_same_round") {
        return;
    }
    let mut project = Project::new();
    project.changes(
        vec![source(
            "user",
            "user_statement",
            "用户要求 orders 页面显示正确",
        )],
        vec![],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-6e");
    c["acceptance"] = json!(["orders 页面显示正确"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-06e-start","expected_revision":project.revision(),"_trace":{"task_id":"auto-6e","run_id":"run-6e"},"input":{"id":"auto-6e","contract":c}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-6e"}))["task"].clone(),
    )
    .unwrap();
    project.changes(
        vec![],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"退货规则"})],
    );
    project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}),
    );
    project.review_document("spec");
    let review_revision = pm_studio::workflow_review::current_review_revision(
        &Workspace::open(project.root()).unwrap(),
        &task,
    )
    .unwrap();
    let report_path = "product/pm/artifacts/deliveries/run-6e.md";
    let report = v52_05c_run_report("run-6e", "auto-6e", "完成 orders 页面");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06e-report","expected_revision":project.revision(),"reason":"写 run-6e 报告","records":[],"artifacts":[{"path":report_path,"content":report}],"auto_apply":true})).unwrap();
    let review = v52_06_review(
        "auto-6e",
        "run-6e",
        &review_revision,
        1,
        "- R1 | wrong_judgment | blocker | 订单页 | 复现：重复撤销多退一笔",
    )
    .replace("launch:launch-r6", "launch:launch-r6e");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06e-review1","expected_revision":project.revision(),"reason":"提交 r1 评审原件","records":[],"artifacts":[{"path":"product/pm/artifacts/reviews/run-6e-r1.md","content":review}],"auto_apply":true})).unwrap();
    v52_06_review_launch(
        &review,
        "auto-6e",
        "run-6e",
        "launch-r6e",
        1,
        &review_revision,
        &pm_studio::workflow_review::current_review_revision(
            &Workspace::open(project.root()).unwrap(),
            &task,
        )
        .unwrap(),
    );
    for (suffix, disposition, code, needle) in [
        (
            "missing",
            "- r1 R1 fixed: 已修复 | evidence: case:dup-refund",
            "AUTOPILOT_REPORT_INVALID",
            "报告引用的验收用例不存在",
        ),
        (
            "foreign",
            "- r1 R1 fixed: 已修复 | evidence: artifact:not-this-task",
            "AUTOPILOT_REPORT_INVALID",
            "报告引用了非本轮产物",
        ),
        (
            "junk",
            "- r1 R1 fixed: 已修复 | evidence: whatever",
            "AUTOPILOT_REVIEW_UNRESOLVED",
            "无法识别的复验证据引用",
        ),
    ] {
        let text = report.replace(
            "## 评审结论\n待评审",
            &format!("## 评审结论\n{disposition}"),
        );
        api::execute(project.root(), "changes_prepare", json!({"operation_id":format!("v52-06e-{suffix}"),"expected_revision":project.revision(),"reason":"回写作者处置","records":[],"artifacts":[{"path":report_path,"content":text}],"auto_apply":true})).unwrap();
        let ws = Workspace::open(project.root()).unwrap();
        let err = pm_studio::workflow_autopilot::finish_gates(&ws, &task).unwrap_err();
        assert_eq!(err.code, code, "{suffix}");
        assert!(err.message.contains(needle), "{suffix}: {}", err.message);
    }
    // 真实复验通过：本轮产物 delivery::status passed 才能解除。
    let passing = report.replace(
        "## 评审结论\n待评审",
        "## 评审结论\n- r1 R1 fixed: 已修复 | evidence: artifact:spec",
    );
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06e-pass","expected_revision":project.revision(),"reason":"回写作者处置","records":[],"artifacts":[{"path":report_path,"content":passing}],"auto_apply":true})).unwrap();
    assert_eq!(v52_05c_finish_gate_code(project.root(), &task), None);
    // 原稿变了 → 旧复验证据过期
    fs::write(
        project.root().join("product/pm/artifacts/spec.md"),
        "改过的退货规则",
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        let err = pm_studio::workflow_autopilot::finish_gates(&ws, &task).unwrap_err();
        assert_eq!(err.code, "AUTOPILOT_REVIEW_UNRESOLVED");
        assert!(err.message.contains("复验证据已过期"), "{}", err.message);
    }
    // 重新复验为失败 → 复验证据未通过
    fs::write(
        project.root().join("product/pm/artifacts/spec.md"),
        "退货规则",
    )
    .unwrap();
    api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"v52-06e-refresh","expected_revision":project.revision(),"input":{"id":"spec","refresh_digests":true}}),
    )
    .unwrap();
    let failed = project.report(
        "spec",
        "business_review",
        "failed",
        vec![("document-text", json!("错误"))],
    );
    project.write("artifact_check", json!({"id":"spec","reports":[failed]}));
    {
        let ws = Workspace::open(project.root()).unwrap();
        let err = pm_studio::workflow_autopilot::finish_gates(&ws, &task).unwrap_err();
        assert!(err.message.contains("复验证据未通过"), "{}", err.message);
    }
    project.review_document("spec");
    assert_eq!(v52_05c_finish_gate_code(project.root(), &task), None);
    // 第 2 轮复用第 1 轮已用证据 → 跨轮引用旧证据
    let review2_revision = pm_studio::workflow_review::current_review_revision(
        &Workspace::open(project.root()).unwrap(),
        &task,
    )
    .unwrap();
    let review2 = v52_06_review(
        "auto-6e",
        "run-6e",
        &review2_revision,
        2,
        "- R2 | wrong_judgment | blocker | 订单页 | 第二轮发现另一个问题",
    )
    .replace("launch:launch-r6", "launch:launch-r6e-r2");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06e-review2","expected_revision":project.revision(),"reason":"提交 r2 评审原件","records":[],"artifacts":[{"path":"product/pm/artifacts/reviews/run-6e-r2.md","content":review2}],"auto_apply":true})).unwrap();
    v52_06_review_launch(
        &review2,
        "auto-6e",
        "run-6e",
        "launch-r6e-r2",
        2,
        &review2_revision,
        &pm_studio::workflow_review::current_review_revision(
            &Workspace::open(project.root()).unwrap(),
            &task,
        )
        .unwrap(),
    );
    let cross = report.replace(
        "## 评审结论\n待评审",
        "## 评审结论\n- r1 R1 fixed: 已修复 | evidence: artifact:spec\n- r2 R2 fixed: 已修复 | evidence: artifact:spec",
    );
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-06e-cross","expected_revision":project.revision(),"reason":"跨轮引用","records":[],"artifacts":[{"path":report_path,"content":cross}],"auto_apply":true})).unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        let err = pm_studio::workflow_autopilot::finish_gates(&ws, &task).unwrap_err();
        assert_eq!(err.code, "AUTOPILOT_REVIEW_ESCALATED");
        assert!(err.message.contains("跨轮引用旧证据"), "{}", err.message);
    }
}

#[test]
fn v52_04_core_source_locator_dedup_update_unavailable_and_new_session() {
    let mut project = Project::new();
    let doc = |id: &str, kind: &str, locator: &str, body: &str, status: &str| {
        json!({
            "schema_version": 1, "id": id, "title": format!("来源 {id}"),
            "kind": "source", "status": "proposed", "source_refs": [], "relations": [],
            "rationale": "04 核心来源验收夹具", "revisit_when": null,
            "source": {"kind": kind, "locator": locator, "captured_at": "2026-12-26", "published_at": null, "access_status": status},
            "body": body
        })
    };
    let user = doc(
        "src-user",
        "user_statement",
        "synthetic://meeting/user-quote",
        "整单撤销后把会员用掉的积分退回去；过期积分怎么处理还没决定。",
        "obtained",
    );
    let meeting = doc(
        "src-doc",
        "project_document",
        "local://.tmp/v5-2-verify/04/synthetic-minutes.md",
        "合成会议纪要：重复撤销不能重复入账，原流水保留。",
        "obtained",
    );
    let unavailable = doc(
        "src-web",
        "external_observation",
        "https://example.test/blocked",
        "访问受限，未获得正文",
        "unavailable",
    );
    let inference = doc(
        "src-infer",
        "model_inference",
        "model://context-intake/synthesis",
        "推断：需按订单幂等键去重",
        "obtained",
    );
    project.changes(
        vec![
            user.clone(),
            meeting.clone(),
            unavailable.clone(),
            inference.clone(),
        ],
        vec![],
    );
    let summary = project.call("project_open", json!({}))["summary"].clone();
    assert!(summary["decisions"].is_object());
    let first = project.call("context_read", json!({"id":"src-user"}))["record"].clone();
    assert_eq!(first["source"]["kind"], "user_statement");
    assert_eq!(first["source"]["access_status"], "obtained");
    assert_eq!(
        project.call("context_read", json!({"id":"src-doc"}))["record"]["source"]["kind"],
        "project_document"
    );
    assert_eq!(
        project.call("context_read", json!({"id":"src-web"}))["record"]["source"]["access_status"],
        "unavailable"
    );
    assert_eq!(
        project.call("context_read", json!({"id":"src-infer"}))["record"]["source"]["kind"],
        "model_inference"
    );
    // 同一 locator + 同一内容换 ID 重复读取 → 拒绝重复入库
    let mut duplicate = user.clone();
    duplicate["id"] = json!("src-user-copy");
    let err = api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-04-dup","expected_revision":project.revision(),"reason":"重复读取","records":[duplicate],"artifacts":[],"auto_apply":true})).unwrap_err();
    assert_eq!(err.code, "DUPLICATE_SOURCE_LOCATOR");
    // 更新同一定位的正文 → 旧版依据保留为独立历史记录
    let mut updated = first.clone();
    updated["body"] =
        json!("整单撤销后把会员用掉的积分退回去；过期积分等待人的决定，不得自动过期清零。");
    project.changes(vec![updated], vec![]);
    let after = project.call("context_read", json!({"id":"src-user"}))["record"].clone();
    assert!(after["body"].as_str().unwrap().contains("等待人的决定"));
    let archives: Vec<_> = pm_studio::memory::records(&Workspace::open(project.root()).unwrap())
        .unwrap()
        .into_values()
        .filter(|hit| hit.id.starts_with("source-version-"))
        .collect();
    assert_eq!(archives.len(), 1);
    assert!(archives[0].record.body.contains("过期积分怎么处理还没决定"));
    assert!(
        archives[0]
            .record
            .relations
            .iter()
            .any(|r| r.kind == pm_studio::memory::RelationKind::DerivedFrom
                && r.target == "src-user")
    );
    // 不可获得的来源不能作为已采纳决定的依据
    let bad_decision = json!({
        "schema_version": 1, "id": "dec-bad", "title": "把网页当依据",
        "kind": "decision", "status": "accepted", "source_refs": ["src-web"], "relations": [],
        "rationale": "用户明确要求", "revisit_when": null, "source": null, "body": "按网页处理"
    });
    let err = api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-04-baddec","expected_revision":project.revision(),"reason":"不可用来源","records":[bad_decision],"artifacts":[],"auto_apply":true})).unwrap_err();
    assert_eq!(err.code, "UNVERIFIED_SOURCE");
    // 真实已采纳决定引用用户原话；新会话能按稳定 ID 找回原始资料与决定
    let good_decision = json!({
        "schema_version": 1, "id": "dec-good", "title": "积分退还幂等",
        "kind": "decision", "status": "accepted", "source_refs": ["src-user", "src-doc"], "relations": [],
        "rationale": "用户原话与会议纪要确认", "revisit_when": null, "source": null,
        "body": "重复撤销不能重复入账"
    });
    project.changes(vec![good_decision], vec![]);
    let fresh = Workspace::open(project.root()).unwrap();
    let inventory = pm_studio::memory::records(&fresh).unwrap();
    assert!(inventory.contains_key("src-user"));
    assert!(inventory.contains_key("dec-good"));
    assert_eq!(
        inventory["dec-good"].record.source_refs,
        vec!["src-user", "src-doc"]
    );
    assert_eq!(
        inventory["src-web"]
            .record
            .source
            .as_ref()
            .unwrap()
            .access_status,
        pm_studio::memory::AccessStatus::Unavailable
    );
}

#[test]
fn v52_04_decision_cards_share_model_locator_and_update_independently() {
    let make_card = |id: &str, level: &str, question: &str| {
        json!({
            "schema_version": 1, "id": id, "title": format!("决策 {id}"),
            "kind": "source", "status": "proposed",
            "source_refs": [], "relations": [], "rationale": "", "revisit_when": null,
            "source": {
                "kind": "model_inference", "locator": "model://decision-card",
                "captured_at": "2026-12-25", "published_at": null, "access_status": "obtained"
            },
            "body": "这是一张决策卡。", "domain": "business", "assets": [], "template": "decision-card",
            "decision_card": {
                "level": level, "question": question,
                "options": [
                    {"id": "A", "label": "方案 A", "summary": "方案 A 摘要"},
                    {"id": "B", "label": "方案 B", "summary": "方案 B 摘要"}
                ],
                "recommended": "A",
                "rationale": format!("推荐理由：{id}"),
                "impact_scope": {"pages": ["orders"], "rules": ["R12"]},
                "proceeded_with": if level == "L3" { Value::Null } else { json!("A") },
                "blocking": level == "L3",
                "status": if level == "L1" { "logged" } else { "open" }
            }
        })
    };

    // 1. 一次批量创建多张共享 model://decision-card 与相同 body 的决策卡，并逐条作答与改选
    let mut batch = Project::new();
    batch.changes(
        vec![
            make_card("dec-l1a", "L1", "筛选条位置"),
            make_card("dec-l2a", "L2", "退款计算日期 A"),
            make_card("dec-l2b", "L2", "退款计算日期 B"),
            make_card("dec-l3", "L3", "是否做小程序"),
        ],
        vec![],
    );
    let r1 = pm_studio::memory::record_decide_with_answer(
        batch.root(),
        "dec-l2a",
        "answer",
        Some("A"),
        None,
    )
    .unwrap();
    assert_eq!(r1["status"], "accepted");
    assert_eq!(r1["decision_card"]["answer"], "A");
    assert_eq!(r1["diverged_from_proceeded"], false);

    let r2 = pm_studio::memory::record_decide_with_answer(
        batch.root(),
        "dec-l2b",
        "answer",
        Some("B"),
        Some("改用方案 B"),
    )
    .unwrap();
    assert_eq!(r2["status"], "accepted");
    assert_eq!(r2["decision_card"]["answer"], "B");
    assert_eq!(r2["diverged_from_proceeded"], true);

    let r3 = pm_studio::memory::record_decide_with_answer(
        batch.root(),
        "dec-l3",
        "answer",
        Some("A"),
        None,
    )
    .unwrap();
    assert_eq!(r3["decision_card"]["status"], "answered");

    let r4 = pm_studio::memory::record_decide_with_answer(
        batch.root(),
        "dec-l1a",
        "accept",
        None,
        Some("认可自决"),
    )
    .unwrap();
    assert_eq!(r4["status"], "accepted");

    // 同一决策卡再次改选也不被阻断
    let r2_again = pm_studio::memory::record_decide_with_answer(
        batch.root(),
        "dec-l2b",
        "answer",
        Some("custom"),
        Some("自定义新方案"),
    )
    .unwrap();
    assert_eq!(r2_again["decision_card"]["answer"], "custom");

    // 2. 分批创建并反转更新顺序，结果应同样成功
    let mut seq = Project::new();
    seq.changes(vec![make_card("dec-1", "L2", "问题 1")], vec![]);
    seq.changes(vec![make_card("dec-2", "L2", "问题 2")], vec![]);
    seq.changes(vec![make_card("dec-3", "L3", "问题 3")], vec![]);
    for (id, ans) in [("dec-3", "B"), ("dec-1", "A"), ("dec-2", "B")] {
        let res =
            pm_studio::memory::record_decide_with_answer(seq.root(), id, "answer", Some(ans), None)
                .unwrap();
        assert_eq!(res["decision_card"]["answer"], ans);
    }

    // 3. 真实外部来源重复定位与内容仍须严格拒绝
    let src = |id: &str| {
        json!({
            "schema_version": 1, "id": id, "title": format!("外部来源 {id}"),
            "kind": "source", "status": "proposed", "source_refs": [], "relations": [],
            "rationale": "去重回归", "revisit_when": null,
            "source": {"kind": "external_observation", "locator": "https://example.test/spec", "captured_at": "2026-12-26", "published_at": null, "access_status": "obtained"},
            "body": "同一份外部文档内容"
        })
    };
    seq.changes(vec![src("ext-1")], vec![]);
    let err = api::execute(
        seq.root(),
        "changes_prepare",
        json!({"operation_id":"v52-04-ext-dup","expected_revision":seq.revision(),"reason":"重复外部来源","records":[src("ext-2")],"artifacts":[],"auto_apply":true}),
    )
    .unwrap_err();
    assert_eq!(err.code, "DUPLICATE_SOURCE_LOCATOR");
}

#[test]
fn v52_04_batch_external_source_dedup_and_decision_exemption() {
    let ext = |id: &str, locator: &str, body: &str| {
        json!({
            "schema_version": 1, "id": id, "title": format!("外部来源 {id}"),
            "kind": "source", "status": "proposed", "source_refs": [], "relations": [],
            "rationale": "同批去重回归", "revisit_when": null,
            "source": {
                "kind": "external_observation", "locator": locator,
                "captured_at": "2026-12-26", "published_at": null, "access_status": "obtained"
            },
            "body": body
        })
    };
    let good_extra = ext(
        "good-other",
        "https://example.test/other",
        "独立的合法外部来源",
    );
    let proj = Project::new();
    let initial_rev = proj.revision();

    // S02: 同批次两条相同外部来源、相同内容、不同 ID → 拒绝整个事务且 revision 不推进
    let err = api::execute(
        proj.root(),
        "changes_prepare",
        json!({
            "operation_id": "op-batch-dup-1",
            "expected_revision": initial_rev,
            "reason": "同批重复来源",
            "records": [
                ext("ext-1", "https://example.test/spec", "同一份外部文档内容"),
                ext("ext-2", "https://example.test/spec", "同一份外部文档内容")
            ],
            "artifacts": [],
            "auto_apply": true
        }),
    )
    .unwrap_err();
    assert_eq!(err.code, "DUPLICATE_SOURCE_LOCATOR");
    assert_eq!(proj.revision(), initial_rev);
    let inv = pm_studio::memory::records(&Workspace::open(proj.root()).unwrap()).unwrap();
    assert!(!inv.contains_key("ext-1"));
    assert!(!inv.contains_key("ext-2"));

    // S03: 交换顺序同样拒绝
    let err = api::execute(
        proj.root(),
        "changes_prepare",
        json!({
            "operation_id": "op-batch-dup-rev",
            "expected_revision": initial_rev,
            "reason": "反序同批重复来源",
            "records": [
                ext("ext-2", "https://example.test/spec", "同一份外部文档内容"),
                ext("ext-1", "https://example.test/spec", "同一份外部文档内容")
            ],
            "artifacts": [],
            "auto_apply": true
        }),
    )
    .unwrap_err();
    assert_eq!(err.code, "DUPLICATE_SOURCE_LOCATOR");
    assert_eq!(proj.revision(), initial_rev);

    // S04/S05: 同批包含合法记录与重复记录 → 整个事务原子回滚
    let err = api::execute(
        proj.root(),
        "changes_prepare",
        json!({
            "operation_id": "op-batch-atomic",
            "expected_revision": initial_rev,
            "reason": "原子回滚校验",
            "records": [
                good_extra.clone(),
                ext("ext-a", "https://example.test/spec", "同一份外部文档内容"),
                ext("ext-b", "https://example.test/spec", "同一份外部文档内容")
            ],
            "artifacts": [],
            "auto_apply": true
        }),
    )
    .unwrap_err();
    assert_eq!(err.code, "DUPLICATE_SOURCE_LOCATOR");
    assert_eq!(proj.revision(), initial_rev);
    let inv = pm_studio::memory::records(&Workspace::open(proj.root()).unwrap()).unwrap();
    assert!(!inv.contains_key("good-other"));

    // 真实外部来源即使附加 decision_card，也不得绕过去重
    let mut ext_card_1 = ext(
        "ext-card-1",
        "https://example.test/card-src",
        "外部来源正文",
    );
    ext_card_1["decision_card"] = json!({
        "level": "L2", "question": "问题一",
        "options": [{"id": "A", "label": "A"}, {"id": "B", "label": "B"}],
        "recommended": "A", "rationale": "理由", "proceeded_with": "A",
        "blocking": false, "status": "open"
    });
    let mut ext_card_2 = ext_card_1.clone();
    ext_card_2["id"] = json!("ext-card-2");
    ext_card_2["decision_card"]["question"] = json!("问题二");
    let err = api::execute(
        proj.root(),
        "changes_prepare",
        json!({
            "operation_id": "op-ext-card-dup",
            "expected_revision": initial_rev,
            "reason": "外部来源附加决策卡不得绕过去重",
            "records": [ext_card_1, ext_card_2],
            "artifacts": [],
            "auto_apply": true
        }),
    )
    .unwrap_err();
    assert_eq!(err.code, "DUPLICATE_SOURCE_LOCATOR");

    // S09: 相同正文但不同合法来源正常允许；S08: 同一 operation_id 重试幂等
    let proj2 = Project::new();
    let rev2 = proj2.revision();
    let op = json!({
        "operation_id": "op-valid-same-body",
        "expected_revision": rev2,
        "reason": "不同来源同正文",
        "records": [
            ext("diff-1", "https://example.test/a", "相同正文内容"),
            ext("diff-2", "https://example.test/b", "相同正文内容")
        ],
        "artifacts": [],
        "auto_apply": true
    });
    let first = api::execute(proj2.root(), "changes_prepare", op.clone()).unwrap();
    let retry = api::execute(proj2.root(), "changes_prepare", op).unwrap();
    assert_eq!(first["revision"], retry["revision"]);
    // S16: 已有来源与本批次新记录混合出现 → 仍正确去重
    let err = api::execute(
        proj2.root(),
        "changes_prepare",
        json!({
            "operation_id": "op-mixed-dup",
            "expected_revision": proj2.revision(),
            "reason": "混合去重",
            "records": [
                ext("diff-3", "https://example.test/c", "全新正文"),
                ext("diff-1-copy", "https://example.test/a", "相同正文内容")
            ],
            "artifacts": [],
            "auto_apply": true
        }),
    )
    .unwrap_err();
    assert_eq!(err.code, "DUPLICATE_SOURCE_LOCATOR");
    let inv2 = pm_studio::memory::records(&Workspace::open(proj2.root()).unwrap()).unwrap();
    assert!(!inv2.contains_key("diff-3"));
    assert!(!inv2.contains_key("diff-1-copy"));
}

#[test]
fn v52_07_retro_record_binds_own_source_time_and_dedupes() {
    let mut project = Project::new();
    project.changes(vec![source("user", "user_statement", "积分规则")], vec![]);
    let first =
        pm_studio::memory::retro_record(project.root(), "积分纠正", "退款回退只记一次").unwrap();
    let second =
        pm_studio::memory::retro_record(project.root(), "排班纠正", "员工请假需指定交接人")
            .unwrap();
    assert_ne!(first["source_ref"], second["source_ref"]);
    let first_id = first["id"].as_str().unwrap();
    let second_id = second["id"].as_str().unwrap();
    let first_record = project.call("context_read", json!({"id": first_id}));
    let second_record = project.call("context_read", json!({"id": second_id}));
    assert_eq!(
        first_record["record"]["source_refs"],
        json!([first["source_ref"]])
    );
    assert_eq!(
        second_record["record"]["source_refs"],
        json!([second["source_ref"]])
    );
    assert_eq!(first_record["record"]["status"], "proposed");
    let first_source = project.call(
        "context_read",
        json!({"id": first["source_ref"].as_str().unwrap()}),
    );
    assert_eq!(first_source["record"]["source"]["kind"], "user_statement");
    assert!(
        first_source["record"]["source"]["captured_at"]
            .as_str()
            .unwrap()
            .starts_with("epoch_ms:")
    );
    // 相同内容重复提交：不重复建，修订不变
    let revision = project.revision();
    let again =
        pm_studio::memory::retro_record(project.root(), "积分纠正", "退款回退只记一次").unwrap();
    assert_eq!(again["exists"], true);
    assert_eq!(project.revision(), revision);
    // 关键词补充发现仍可找到
    let found = project.call(
        "context_search",
        json!({"query":"积分纠正","limit":10,"budget":4000}),
    );
    assert!(found.to_string().contains("积分纠正"));
}

#[test]
fn v52_05c_report_requires_task_id_body_and_real_references() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "用户要求积分退还")],
        vec![],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-p03");
    c["acceptance"] = json!(["积分退还"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-p03-start","expected_revision":project.revision(),"_trace":{"task_id":"auto-p03","run_id":"run-p03"},"input":{"id":"auto-p03","contract":c}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-p03"}))["task"].clone(),
    )
    .unwrap();
    let valid = v52_05c_run_report("run-p03", "auto-p03", "完成积分退还");
    // 缺 task_id
    let missing_task = valid.replace("task_id: auto-p03\n", "");
    assert!(
        pm_studio::doc::run_report::validate_run_report_for(
            &missing_task,
            "run-p03",
            Some("auto-p03")
        )
        .iter()
        .any(|issue| issue.contains("task_id"))
    );
    // 只有标题没有正文
    let empty = "---\ndoc_type: run-report\ntemplate: run-report\nrun_id: run-p03\ntask_id: auto-p03\n---\n# 交付报告\n\n## 本轮结论\n\n## 交付物清单\n\n## 待你拍板\n\n## 不确定清单\n\n## 评审结论\n\n## 自检结果\n";
    let issues = pm_studio::doc::run_report::validate_run_report_text(empty);
    assert_eq!(issues.len(), 6, "{issues:?}");
    {
        let ws = Workspace::open(project.root()).unwrap();
        let gaps = pm_studio::workflow_report::validate_references(
            &ws,
            &task,
            &valid.replace(
                "完成积分退还",
                "artifact:other-task case:ghost decision:missing-card review:run-other-r1",
            ),
        );
        assert!(gaps.len() >= 4, "{gaps:?}");
        assert!(pm_studio::workflow_report::validate_references(&ws, &task, &valid).is_empty());
    }
    // 报告自称已签收 → 拒绝
    let self_signed = valid.replace("status: 待评审", "status: 已签收");
    assert!(
        pm_studio::doc::run_report::validate_run_report_for(
            &self_signed,
            "run-p03",
            Some("auto-p03")
        )
        .iter()
        .any(|issue| issue.contains("已签收"))
    );
    // 报告写入路径后，引用不存在的 artifact 被 finish_gates 拒绝
    let bad_ref = valid.replace("完成积分退还", "完成积分退还 artifact:ghost");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-p03-report","expected_revision":project.revision(),"reason":"写报告","records":[],"artifacts":[{"path":"product/pm/artifacts/deliveries/run-p03.md","content":bad_ref}],"auto_apply":true})).unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        let err = pm_studio::workflow_autopilot::finish_gates(&ws, &task).unwrap_err();
        assert_eq!(err.code, "AUTOPILOT_REPORT_INVALID");
        assert!(err.message.contains("非本轮产物"), "{}", err.message);
    }
    // 修正报告引用后，进入评审关卡（报告本身有效）
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-p03-report2","expected_revision":project.revision(),"reason":"修正引用","records":[],"artifacts":[{"path":"product/pm/artifacts/deliveries/run-p03.md","content":valid}],"auto_apply":true})).unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        let err = pm_studio::workflow_autopilot::finish_gates(&ws, &task).unwrap_err();
        assert_eq!(err.code, "AUTOPILOT_REVIEW_MISSING");
    }
}

#[test]
fn v52_05c_applied_claim_requires_current_reverification_evidence() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "用户要求积分退还")],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"积分退还规则"})],
    );
    let mut card = v51_decision_card_record("v52-p03-card", "L2");
    card["decision_card"]["impact_scope"] = json!({"pages":["积分退还"],"rules":["R12"]});
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-p03-card","expected_revision":project.revision(),"reason":"决策卡","records":[card],"artifacts":[],"auto_apply":true})).unwrap();
    pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-p03-card",
        "answer",
        Some("B"),
        None,
    )
    .unwrap();
    project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}),
    );
    project.review_document("spec");
    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-applied");
    c["acceptance"] = json!(["积分退还"]);
    c["context_refs"] = json!(["v52-p03-card", "user"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-p03-applied-start","expected_revision":project.revision(),"_trace":{"task_id":"auto-applied","run_id":"run-applied"},"input":{"id":"auto-applied","contract":c}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-applied"}))["task"].clone(),
    )
    .unwrap();
    let mut applied = project.call("context_read", json!({"id":"v52-p03-card"}))["record"].clone();
    applied["decision_card"]["applied_at"] = json!(1_700_000_000_000u64);
    applied["decision_card"]["applied_note"] = json!("已经按答案改完了");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-p03-applied1","expected_revision":project.revision(),"reason":"仅声明","records":[applied.clone()],"artifacts":[],"auto_apply":true})).unwrap();
    let report = v52_05c_run_report("run-applied", "auto-applied", "完成积分退还");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-p03-applied-report","expected_revision":project.revision(),"reason":"写报告","records":[],"artifacts":[{"path":"product/pm/artifacts/deliveries/run-applied.md","content":report}],"auto_apply":true})).unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        let gaps = pm_studio::workflow_report::applied_answer_gaps(&ws, &task);
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        let err = pm_studio::workflow_autopilot::finish_gates(&ws, &task).unwrap_err();
        assert_eq!(err.code, "AUTOPILOT_ANSWERS_UNAPPLIED");
    }
    // 带真实通过证据
    applied["decision_card"]["applied_note"] = json!("已更新积分退还规则 | artifact:spec");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-p03-applied2","expected_revision":project.revision(),"reason":"补复验证据","records":[applied],"artifacts":[],"auto_apply":true})).unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        let gaps = pm_studio::workflow_report::applied_answer_gaps(&ws, &task);
        assert!(gaps.is_empty(), "{gaps:?}");
    }
    // 原稿变化导致证据过期
    fs::write(
        project.root().join("product/pm/artifacts/spec.md"),
        "改过的规则",
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert_eq!(
            pm_studio::workflow_report::applied_answer_gaps(&ws, &task).len(),
            1
        );
    }
}

#[test]
fn v52_05c_finishing_state_distinguishes_waiting_verified_and_signed() {
    if rerun_with_review_receipts!(
        "v52_05c_finishing_state_distinguishes_waiting_verified_and_signed",
    ) {
        return;
    }
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "用户要求积分退还")],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"积分退还规则"})],
    );
    project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}),
    );
    project.review_document("spec");
    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-state");
    c["artifacts"] = json!(["spec"]);
    c["acceptance"] = json!(["积分退还"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-p03-state-start","expected_revision":project.revision(),"_trace":{"task_id":"auto-state","run_id":"run-state"},"input":{"id":"auto-state","contract":c}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-state"}))["task"].clone(),
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert_eq!(
            pm_studio::workflow_report::finishing_state(&ws, &task),
            "进行中"
        );
    }
    // 有未出口的 L3 阻塞决定 → 等待决定
    let card = v51_decision_card_record("v52-p03-l3", "L3");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-p03-l3","expected_revision":project.revision(),"reason":"L3 阻塞","records":[card],"artifacts":[],"auto_apply":true})).unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert_eq!(
            pm_studio::workflow_report::finishing_state(&ws, &task),
            "等待决定"
        );
    }
    // 移除 L3 后写齐报告与评审 → 已验证
    let mut clean = project.call("context_read", json!({"id":"v52-p03-l3"}))["record"].clone();
    clean["status"] = json!("superseded");
    clean["decision_card"]["status"] = json!("superseded");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-p03-l3-gone","expected_revision":project.revision(),"reason":"撤销 L3","records":[clean],"artifacts":[],"auto_apply":true})).unwrap();
    let report = v52_05c_run_report("run-state", "auto-state", "完成积分退还");
    let review_revision = pm_studio::workflow_review::current_review_revision(
        &Workspace::open(project.root()).unwrap(),
        &task,
    )
    .unwrap();
    let review = v52_06_review("auto-state", "run-state", &review_revision, 1, "- 无发现")
        .replace("launch:launch-r6", "launch:launch-rstate");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-p03-state-artifacts","expected_revision":project.revision(),"reason":"报告与评审","records":[],"artifacts":[{"path":"product/pm/artifacts/deliveries/run-state.md","content":report},{"path":"product/pm/artifacts/reviews/run-state-r1.md","content":review}],"auto_apply":true})).unwrap();
    v52_06_review_launch(
        &review,
        "auto-state",
        "run-state",
        "launch-rstate",
        1,
        &review_revision,
        &pm_studio::workflow_review::current_review_revision(
            &Workspace::open(project.root()).unwrap(),
            &task,
        )
        .unwrap(),
    );
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert!(pm_studio::workflow_autopilot::finish_gates(&ws, &task).is_ok());
        assert_eq!(
            pm_studio::workflow_report::finishing_state(&ws, &task),
            "已验证"
        );
    }
    // 完成任务后 → 已验证
    let mut completed = task.clone();
    completed.status = pm_studio::workflow::TaskStatus::Completed;
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert_eq!(
            pm_studio::workflow_report::finishing_state(&ws, &completed),
            "已验证"
        );
    }
    // 人工签收后 → 已签收
    let digest = project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"]["artifact_digest"].clone();
    let vdigest = project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"]
        ["verification_digest"]
        .clone();
    pm_studio::delivery::signoff::apply(
        project.root(),
        &pm_studio::delivery::signoff::SignoffInput {
            artifact_id: "spec".into(),
            scope: "artifact".into(),
            decision: "approved".into(),
            comment: "确认".into(),
            request_id: None,
            expected_artifact_digest: Some(digest.as_str().unwrap().into()),
            expected_verification_digest: Some(vdigest.as_str().unwrap().into()),
        },
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert_eq!(
            pm_studio::workflow_report::finishing_state(&ws, &completed),
            "已签收"
        );
    }
}

#[test]
fn v52_05c_autopilot_identity_cannot_be_bypassed_by_revise() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "用户要求积分退还")],
        vec![],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-identity");
    c["acceptance"] = json!(["积分退还"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-05i-start","expected_revision":project.revision(),"_trace":{"task_id":"auto-identity","run_id":"run-identity"},"input":{"id":"auto-identity","contract":c.clone()}})).unwrap();
    let rev = project.call("task_resume", json!({"id":"auto-identity"}))["task"]["revision"]
        .as_u64()
        .unwrap();
    // 反例 1：修订关闭 autopilot → 绕过完成关卡
    let mut off = c.clone();
    off["autopilot"] = json!(false);
    let err = api::execute(project.root(), "task_revise", json!({"operation_id":"v52-05i-off","expected_revision":project.revision(),"input":{"id":"auto-identity","task_revision":rev,"contract":off}})).unwrap_err();
    assert_eq!(err.code, "AUTOPILOT_IDENTITY_IMMUTABLE");
    // 反例 2：修订改换 run_id → 换本轮归属
    let mut moved = c.clone();
    moved["run_id"] = json!("run-other");
    let err = api::execute(project.root(), "task_revise", json!({"operation_id":"v52-05i-move","expected_revision":project.revision(),"input":{"id":"auto-identity","task_revision":rev,"contract":moved}})).unwrap_err();
    assert_eq!(err.code, "AUTOPILOT_IDENTITY_IMMUTABLE");
    // 正例：保持身份的修订仍可用；初始契约与当前契约身份一致
    let mut same = c.clone();
    same["acceptance"] = json!(["积分退还", "原流水保留"]);
    api::execute(project.root(), "task_revise", json!({"operation_id":"v52-05i-same","expected_revision":project.revision(),"input":{"id":"auto-identity","task_revision":rev,"contract":same}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-identity"}))["task"].clone(),
    )
    .unwrap();
    assert_eq!(task.contract.run_id.as_deref(), Some("run-identity"));
    assert!(task.contract.autopilot);
    {
        let ws = Workspace::open(project.root()).unwrap();
        let err = pm_studio::workflow_autopilot::finish_gates(&ws, &task).unwrap_err();
        assert_eq!(err.code, "AUTOPILOT_REPORT_MISSING");
    }
    // 普通任务修订不回归
    let mut plain = contract("deliver", "project", "model_first");
    plain["acceptance"] = json!(["普通验收"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-05i-plain","expected_revision":project.revision(),"input":{"id":"plain-identity","contract":plain.clone()}})).unwrap();
    let plain_rev = project.call("task_resume", json!({"id":"plain-identity"}))["task"]["revision"]
        .as_u64()
        .unwrap();
    let mut plain2 = plain.clone();
    plain2["acceptance"] = json!(["普通验收调整"]);
    api::execute(project.root(), "task_revise", json!({"operation_id":"v52-05i-plain2","expected_revision":project.revision(),"input":{"id":"plain-identity","task_revision":plain_rev,"contract":plain2}})).unwrap();
}

#[test]
fn scope_shrink_decisions_only_cover_the_selected_commitment_and_revision() {
    let mut project = Project::new();
    let mut card = v51_decision_card_record("defer-audit", "L3");
    card["decision_card"]["options"] = json!([
        {"id":"A","label":"本期完成全部"},
        {"id":"B","label":"撤单明细导出延期到二期"}
    ]);
    project.changes(
        vec![source("user", "user_statement", "核对撤单"), card],
        vec![],
    );
    pm_studio::memory::record_decide_with_answer(
        project.root(),
        "defer-audit",
        "answer",
        Some("B"),
        None,
    )
    .unwrap();
    let mut c = contract("deliver", "project", "model_first");
    c["acceptance"] = json!(["撤单", "撤单明细导出", "保留原流水"]);
    project.write("task_start", json!({"id":"cashier","contract":c}));
    let mut revise = |acceptance: Value, basis: &str| {
        c["acceptance"] = acceptance;
        let rev = project.call("task_resume", json!({"id":"cashier"}))["task"]["revision"].clone();
        project.write(
            "task_revise",
            json!({"id":"cashier","task_revision":rev,"contract":c,"basis":basis}),
        );
        let result = project.call("task_resume", json!({"id":"cashier"}));
        let task = serde_json::from_value(result["task"].clone()).unwrap();
        let ws = Workspace::open(project.root()).unwrap();
        pm_studio::workflow_commitment::scope_removed_without_basis(&ws, &task)
    };
    assert_eq!(
        revise(json!(["保留原流水"]), "decision:defer-audit"),
        ["撤单"]
    );
    assert!(revise(json!(["撤单", "撤单明细导出", "保留原流水"]), "").is_empty());
    assert_eq!(revise(json!(["撤单", "保留原流水"]), ""), ["撤单明细导出"]);
}

#[test]
fn a_question_about_deferral_is_not_approval() {
    let mut project = Project::new();
    let mut card = v51_decision_card_record("discuss", "L3");
    card["decision_card"]["question"] = json!("需要进一步确认哪项范围？");
    card["decision_card"]["options"] = json!([
        {"id":"A","label":"撤单延期到二期是否合适？待评估"},
        {"id":"B","label":"对账延期到二期"}
    ]);
    project.changes(
        vec![source("user", "user_statement", "门店需求"), card],
        vec![],
    );
    pm_studio::memory::record_decide_with_answer(
        project.root(),
        "discuss",
        "answer",
        Some("A"),
        None,
    )
    .unwrap();
    let mut c = contract("deliver", "project", "model_first");
    c["acceptance"] = json!(["撤单", "对账", "原流水"]);
    let start = project.write("task_start", json!({"id":"refund","contract":c}));
    c["acceptance"] = json!(["原流水"]);
    project.write("task_revise", json!({"id":"refund","task_revision":start["task"]["revision"],"contract":c,"basis":"decision:discuss"}));
    let result = project.call("task_resume", json!({"id":"refund"}));
    let task = serde_json::from_value(result["task"].clone()).unwrap();
    let ws = Workspace::open(project.root()).unwrap();
    assert_eq!(
        pm_studio::workflow_commitment::scope_removed_without_basis(&ws, &task),
        ["撤单", "对账"]
    );
}

#[test]
fn v52_05c_scope_shrink_requires_basis() {
    let mut project = Project::new();
    project.changes(
        vec![source(
            "user",
            "user_statement",
            "用户要求 orders 页面显示正确",
        )],
        vec![],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-5d");
    c["acceptance"] = json!(["orders 页面显示正确"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-05d-start","expected_revision":project.revision(),"_trace":{"task_id":"auto-5d","run_id":"run-5d"},"input":{"id":"auto-5d","contract":c.clone()}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-5d"}))["task"].clone(),
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert!(pm_studio::workflow_autopilot::scope_removed_without_basis(&ws, &task).is_empty());
    }
    // task_revise 无依据地删去初始承诺 → scope_removed_without_basis 报出
    let mut shrunk = c.clone();
    shrunk["acceptance"] = json!(["另一个验收"]);
    let rev = project.call("task_resume", json!({"id":"auto-5d"}))["task"]["revision"]
        .as_u64()
        .unwrap();
    api::execute(project.root(), "task_revise", json!({"operation_id":"v52-05d-revise","expected_revision":project.revision(),"input":{"id":"auto-5d","task_revision":rev,"contract":shrunk}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-5d"}))["task"].clone(),
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert_eq!(
            pm_studio::workflow_autopilot::scope_removed_without_basis(&ws, &task),
            vec!["orders 页面显示正确".to_string()]
        );
    }
    // AI 自由文本「用户同意」不能证明用户认可
    let rev = project.call("task_resume", json!({"id":"auto-5d"}))["task"]["revision"]
        .as_u64()
        .unwrap();
    api::execute(project.root(), "task_revise", json!({"operation_id":"v52-05d-revise-free","expected_revision":project.revision(),"input":{"id":"auto-5d","task_revision":rev,"contract":shrunk,"basis":"用户同意把该承诺延期到二期"}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-5d"}))["task"].clone(),
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert_eq!(
            pm_studio::workflow_autopilot::scope_removed_without_basis(&ws, &task),
            vec!["orders 页面显示正确".to_string()]
        );
    }
    // 真实人类已答决策卡明确指向被移出项，才构成认可依据
    let mut card = v51_decision_card_record("v52-05d-defer", "L3");
    card["decision_card"]["options"] = json!([
        {"id":"A","label":"本期完成 orders 页面显示正确"},
        {"id":"B","label":"用户认可：把 orders 页面显示正确延期到二期"}
    ]);
    project.changes(vec![card], vec![]);
    pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-05d-defer",
        "answer",
        Some("B"),
        None,
    )
    .unwrap();
    let rev = project.call("task_resume", json!({"id":"auto-5d"}))["task"]["revision"]
        .as_u64()
        .unwrap();
    api::execute(project.root(), "task_revise", json!({"operation_id":"v52-05d-revise2","expected_revision":project.revision(),"input":{"id":"auto-5d","task_revision":rev,"contract":shrunk,"basis":"decision:v52-05d-defer"}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-5d"}))["task"].clone(),
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert!(pm_studio::workflow_autopilot::scope_removed_without_basis(&ws, &task).is_empty());
    }
    assert_eq!(
        project.call("task_resume", json!({"id":"auto-5d"}))["autopilot"]["scope_removed_without_basis"],
        json!([])
    );
}

#[test]
fn v52_07_linked_correction_is_retrieved_by_relation() {
    let mut project = Project::new();
    project.changes(
        vec![
            source("feature-x", "user_statement", "积分退还功能"),
            source("other-x", "user_statement", "门店排班"),
        ],
        vec![],
    );
    let r = pm_studio::memory::retro_record_linked(
        project.root(),
        "积分纠正",
        "退款回退只记一次",
        Some("feature-x"),
    )
    .unwrap();
    let retro_id = r["id"].as_str().unwrap().to_string();
    let ws = Workspace::open(project.root()).unwrap();
    let linked = pm_studio::memory::linked_corrections(&ws, &["feature-x".to_string()]).unwrap();
    assert!(linked.iter().any(|hit| hit.id == retro_id));
    assert!(
        pm_studio::memory::linked_corrections(&ws, &["other-x".to_string()])
            .unwrap()
            .is_empty()
    );
    drop(ws);
    // 本轮 context_refs 指向功能记录时，稳定关系把相关纠正带进 context（不靠词面）
    let mut c = contract("discuss", "project", "model_first");
    c["context_refs"] = json!(["feature-x"]);
    let contract_value: pm_studio::workflow::TaskContract = serde_json::from_value(c).unwrap();
    let ws = Workspace::open(project.root()).unwrap();
    let started =
        pm_studio::workflow::start(&ws, "link-7", contract_value, "v52-07-link-start").unwrap();
    assert!(
        started["context"]["hits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|hit| hit["id"] == retro_id)
    );
}

#[test]
fn v52_06_isolation_evidence_must_link_real_reviewer_launch() {
    if rerun_with_review_receipts!("v52_06_isolation_evidence_must_link_real_reviewer_launch") {
        return;
    }
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "用户要求积分退还")],
        vec![],
    );
    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-iso");
    c["acceptance"] = json!(["积分退还"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-iso-start","expected_revision":project.revision(),"_trace":{"task_id":"auto-iso","run_id":"run-iso"},"input":{"id":"auto-iso","contract":c}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-iso"}))["task"].clone(),
    )
    .unwrap();
    let report = v52_05c_run_report("run-iso", "auto-iso", "完成积分退还");
    let review_revision = pm_studio::workflow_review::current_review_revision(
        &Workspace::open(project.root()).unwrap(),
        &task,
    )
    .unwrap();
    let review = v52_06_review("auto-iso", "run-iso", &review_revision, 1, "- 无发现")
        .replace("launch:launch-r6", "launch:author-self");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-iso-artifacts","expected_revision":project.revision(),"reason":"写入报告与自造评审","records":[],"artifacts":[{"path":"product/pm/artifacts/deliveries/run-iso.md","content":report},{"path":"product/pm/artifacts/reviews/run-iso-r1.md","content":review}],"auto_apply":true})).unwrap();
    assert_eq!(
        v52_05c_finish_gate_code(project.root(), &task).as_deref(),
        Some("AUTOPILOT_REVIEW_ISOLATION_INVALID")
    );
    // 同一原件不可改。新项目使用外部回执验证正例。
    let clean = v52_06_review("auto-iso", "run-iso", &review_revision, 1, "- 无发现")
        .replace("launch:launch-r6", "launch:launch-r6-invalid")
        .replace(
            "isolation_evidence: launch:launch-r6-invalid",
            "isolation_evidence: launch:launch-riso",
        );
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-iso-clean","expected_revision":project.revision(),"reason":"替换评审原件","records":[],"artifacts":[{"path":"product/pm/artifacts/reviews/run-iso-r1.md","content":clean}],"auto_apply":true})).unwrap_err();
    // 原件不可覆盖，改用新项目验证正例
    let mut ok = Project::new();
    ok.changes(
        vec![source("user", "user_statement", "用户要求积分退还")],
        vec![],
    );
    let mut c2 = contract("deliver", "project", "model_first");
    c2["autopilot"] = json!(true);
    c2["run_id"] = json!("run-iso2");
    c2["acceptance"] = json!(["积分退还"]);
    api::execute(ok.root(), "task_start", json!({"operation_id":"v52-iso2-start","expected_revision":ok.revision(),"_trace":{"task_id":"auto-iso2","run_id":"run-iso2"},"input":{"id":"auto-iso2","contract":c2}})).unwrap();
    let report2 = v52_05c_run_report("run-iso2", "auto-iso2", "完成积分退还");
    let task2: pm_studio::workflow::Task =
        serde_json::from_value(ok.call("task_resume", json!({"id":"auto-iso2"}))["task"].clone())
            .unwrap();
    let review2_revision = pm_studio::workflow_review::current_review_revision(
        &Workspace::open(ok.root()).unwrap(),
        &task2,
    )
    .unwrap();
    let review2 = v52_06_review("auto-iso2", "run-iso2", &review2_revision, 1, "- 无发现")
        .replace("launch:launch-r6", "launch:launch-riso2");
    api::execute(ok.root(), "changes_prepare", json!({"operation_id":"v52-iso2-artifacts","expected_revision":ok.revision(),"reason":"写入报告与独立评审","records":[],"artifacts":[{"path":"product/pm/artifacts/deliveries/run-iso2.md","content":report2},{"path":"product/pm/artifacts/reviews/run-iso2-r1.md","content":review2}],"auto_apply":true})).unwrap();
    v52_06_review_launch(
        &review2,
        "auto-iso2",
        "run-iso2",
        "launch-riso2",
        1,
        &review2_revision,
        &pm_studio::workflow_review::current_review_revision(
            &Workspace::open(ok.root()).unwrap(),
            &task2,
        )
        .unwrap(),
    );
    assert_eq!(v52_05c_finish_gate_code(ok.root(), &task2), None);
    let current = ok.call("task_resume", json!({"id":"auto-iso2"}));
    assert_eq!(current["review_policy"]["state"], "verified");
    let path = ok
        .root()
        .join("product/pm/artifacts/reviews/run-iso2-r1.md");
    fs::write(path, review2.replace("无发现", "无发现，报告内容已被替换")).unwrap();
    assert_eq!(
        v52_05c_finish_gate_code(ok.root(), &task2).as_deref(),
        Some("AUTOPILOT_REVIEW_ISOLATION_INVALID")
    );
}

#[test]
fn v52_07_correction_lifecycle_states_and_target_isolation() {
    let mut project = Project::new();
    project.changes(
        vec![
            source("feature-x", "user_statement", "积分退还功能"),
            source("other-x", "user_statement", "门店排班"),
        ],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"积分退还规则"})],
    );
    project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["feature-x"],"checks":["business_review"]}),
    );
    project.review_document("spec");
    // 同样内容绑定不同对象 → 不合并
    let a = pm_studio::memory::retro_record_linked(
        project.root(),
        "积分纠正",
        "退款回退只记一次",
        Some("feature-x"),
    )
    .unwrap();
    let b = pm_studio::memory::retro_record_linked(
        project.root(),
        "积分纠正",
        "退款回退只记一次",
        Some("other-x"),
    )
    .unwrap();
    assert_ne!(a["id"], b["id"]);
    let id = a["id"].as_str().unwrap().to_owned();
    let ws = Workspace::open(project.root()).unwrap();
    assert_eq!(
        pm_studio::memory::correction_states(&ws)
            .get(&id)
            .map(String::as_str),
        Some("已保存")
    );
    assert_eq!(
        pm_studio::memory::linked_corrections(&ws, &["feature-x".into()])
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        pm_studio::memory::linked_corrections(&ws, &["other-x".into()])
            .unwrap()
            .len(),
        1
    );
    drop(ws);
    // verify 无有效证据 → 拒绝
    let err = pm_studio::memory::retro_transition(project.root(), &id, "verify", "随便说已复验")
        .unwrap_err();
    assert_eq!(err.code, "CORRECTION_EVIDENCE_INVALID");
    // 真实当前通过证据 → 已复验
    let verified = pm_studio::memory::retro_transition(
        project.root(),
        &id,
        "verify",
        "已按纠正复验 | artifact:spec",
    )
    .unwrap();
    assert_eq!(verified["state"], "已复验");
    let ws = Workspace::open(project.root()).unwrap();
    assert_eq!(
        pm_studio::memory::correction_states(&ws)
            .get(&id)
            .map(String::as_str),
        Some("已复验")
    );
    drop(ws);
    // 撤销后不再命中、重复提交不能复活
    let revoked =
        pm_studio::memory::retro_transition(project.root(), &id, "revoke", "用户撤回该纠正")
            .unwrap();
    assert_eq!(revoked["state"], "已撤销");
    let again = pm_studio::memory::retro_record_linked(
        project.root(),
        "积分纠正",
        "退款回退只记一次",
        Some("feature-x"),
    )
    .unwrap();
    assert_eq!(again["exists"], true);
    assert_eq!(again["state"], "已撤销");
    let ws = Workspace::open(project.root()).unwrap();
    assert!(
        pm_studio::memory::linked_corrections(&ws, &["feature-x".into()])
            .unwrap()
            .is_empty()
    );
    drop(ws);
    // 替代：旧记录保留历史，新记录以 Supersedes 指向旧记录
    let replaced = pm_studio::memory::retro_supersede(
        project.root(),
        &id,
        "积分纠正新版",
        "退款回退只记一次且保留原流水",
        Some("feature-x"),
    )
    .unwrap();
    let new_id = replaced["id"].as_str().unwrap();
    let new_record = project.call("context_read", json!({"id":new_id}))["record"].clone();
    assert!(
        new_record["relations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| { r["kind"] == "references" && r["target"] == id })
    );
    let ws = Workspace::open(project.root()).unwrap();
    assert_eq!(
        pm_studio::memory::linked_corrections(&ws, &["feature-x".into()])
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        pm_studio::memory::correction_states(&ws)
            .get(new_id)
            .map(String::as_str),
        Some("已保存")
    );
    drop(ws);
    // 真实 CLI 入口传 target 并走关联取回
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .current_dir(project.root())
        .args(["--root", ".", "studio-retro-record", "--input", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = output;
    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            json!({"title":"CLI 纠正","body":"过期积分先等人决定","target":"feature-x"})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cli: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(cli["target"], "feature-x");
    let ws = Workspace::open(project.root()).unwrap();
    assert!(
        pm_studio::memory::linked_corrections(&ws, &["feature-x".into()])
            .unwrap()
            .iter()
            .any(|hit| hit.id == cli["id"].as_str().unwrap())
    );
}

#[test]
fn v52_05c_feature_list_commitment_gap_detected() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "用户要求积分退还")],
        vec![],
    );
    let feature_list = "---\ndoc_type: feature-list\ntemplate: feature-list\n---\n# 功能清单\n\n## 功能清单\n\n| ID | 端 | 模块 | 功能 / 子功能 | 一句话说明 | 优先级 | 关联 | 状态 |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n| F01 | Web | 积分 | 积分退还 | 退还积分 | P0 | story:US01; board:absent.html | 待开始 |\n";
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-05e-list","expected_revision":project.revision(),"reason":"功能清单","records":[],"artifacts":[{"path":"product/pm/artifacts/feature-list.md","content":feature_list}],"auto_apply":true})).unwrap();
    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-5e");
    c["acceptance"] = json!(["积分退还"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-05e-start","expected_revision":project.revision(),"_trace":{"task_id":"auto-5e","run_id":"run-5e"},"input":{"id":"auto-5e","contract":c}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-5e"}))["task"].clone(),
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        let gaps = pm_studio::workflow_autopilot::commitment_gaps(&ws, &task);
        assert_eq!(
            gaps,
            vec!["F01: 引用的页面 absent.html 不存在或未登记在正式画布".to_string()]
        );
    }
    let resumed = project.call("task_resume", json!({"id":"auto-5e"}));
    assert_eq!(
        resumed["autopilot"]["commitment_gaps"][0],
        "F01: 引用的页面 absent.html 不存在或未登记在正式画布"
    );
    // 单方面把状态改为「已延期」不能解除阻断
    let deferred = feature_list.replace("待开始", "已延期");
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-05e-list2","expected_revision":project.revision(),"reason":"功能清单标延期","records":[],"artifacts":[{"path":"product/pm/artifacts/feature-list.md","content":deferred}],"auto_apply":true})).unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert_eq!(
            pm_studio::workflow_autopilot::commitment_gaps(&ws, &task),
            vec!["F01: 标为延期但缺少用户认可的范围变更依据".to_string()]
        );
    }
    // 人类已答决策卡明确认可 F01 延期，才解除
    let mut card = v51_decision_card_record("v52-05e-defer", "L3");
    card["decision_card"]["options"] = json!([
        {"id":"A","label":"本期完成 F01 积分退还"},
        {"id":"B","label":"用户认可：F01 积分退还延期到二期"}
    ]);
    project.changes(vec![card], vec![]);
    pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v52-05e-defer",
        "answer",
        Some("B"),
        None,
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert!(pm_studio::workflow_autopilot::commitment_gaps(&ws, &task).is_empty());
    }
}

#[test]
fn v52_05c_commitment_requires_real_board_and_unrelated_features_do_not_block() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "用户要求积分退还")],
        vec![],
    );
    let feature_list = "---
doc_type: feature-list
template: feature-list
---
# 功能清单

## 功能清单

| ID | 端 | 模块 | 功能 / 子功能 | 一句话说明 | 优先级 | 关联 | 状态 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F01 | Web | 积分 | 积分退还 | 退还积分 | P0 | story:US01; board:orders.html | 待开始 |
| F99 | Web | 排班 | 排班调整 |  unrelated | P2 | board:missing-shift.html | 待开始 |
";
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-05f-list","expected_revision":project.revision(),"reason":"功能清单","records":[],"artifacts":[{"path":"product/pm/artifacts/feature-list.md","content":feature_list}],"auto_apply":true})).unwrap();
    // 同名页面放在别处冒充正式画布，不算登记
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-05f-impersonate","expected_revision":project.revision(),"reason":"无关同名页面","records":[],"artifacts":[{"path":"product/pm/sources/pages/orders.html","content":"<h1>假页面</h1>"}],"auto_apply":true})).unwrap();
    let mut c = contract("deliver", "project", "model_first");
    c["autopilot"] = json!(true);
    c["run_id"] = json!("run-5f");
    c["acceptance"] = json!(["积分退还"]);
    api::execute(project.root(), "task_start", json!({"operation_id":"v52-05f-start","expected_revision":project.revision(),"_trace":{"task_id":"auto-5f","run_id":"run-5f"},"input":{"id":"auto-5f","contract":c}})).unwrap();
    let task: pm_studio::workflow::Task = serde_json::from_value(
        project.call("task_resume", json!({"id":"auto-5f"}))["task"].clone(),
    )
    .unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert_eq!(
            pm_studio::workflow_autopilot::commitment_gaps(&ws, &task),
            vec!["F01: 引用的页面 orders.html 不存在或未登记在正式画布".to_string()]
        );
    }
    // 正式画布目录登记 orders.html，但尚未有通过的复验证据
    api::execute(project.root(), "changes_prepare", json!({"operation_id":"v52-05f-canvas","expected_revision":project.revision(),"reason":"正式画布","records":[],"artifacts":[{"path":"product/pm/artifacts/prototype/canvas.json","content":"{\"version\":1}"},{"path":"product/pm/artifacts/prototype/orders.html","content":"<h1>积分退还</h1>"}],"auto_apply":true})).unwrap();
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert_eq!(
            pm_studio::workflow_autopilot::commitment_gaps(&ws, &task),
            vec!["F01: 页面 orders.html 缺少当前通过的有效复验证据".to_string()]
        );
    }
    // 登记并通过针对该页面的产物检查
    project.write(
        "artifact_register",
        json!({"id":"orders-proto","kind":"document","path":"product/pm/artifacts/prototype/orders.html","inputs":["user"],"checks":["business_review"]}),
    );
    project.review_document("orders-proto");
    assert_eq!(
        project.call("artifact_status", json!({"id":"orders-proto"}))["passed"],
        true
    );
    {
        let ws = Workspace::open(project.root()).unwrap();
        assert!(pm_studio::workflow_autopilot::commitment_gaps(&ws, &task).is_empty());
    }
}
