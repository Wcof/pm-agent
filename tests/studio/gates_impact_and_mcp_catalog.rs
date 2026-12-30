use super::*;

#[test]
fn v42_model_inference_cannot_be_self_accepted_by_ai_but_human_can_decide() {
    let mut project = Project::new();
    let mut inference = source("infer", "model_inference", "模型先验：高峰期需要排队");
    inference["status"] = json!("accepted");
    let error = api::execute(
        project.root(),
        "changes_prepare",
        json!({
            "operation_id": "self-accept",
            "expected_revision": project.revision(),
            "reason": "AI 试图自审模型先验",
            "records": [inference],
            "artifacts": []
        }),
    )
    .unwrap_err();
    assert_eq!(error.code, "INFERENCE_REQUIRES_HUMAN_APPROVAL");
    assert_eq!(error.message, "infer");
    assert!(error.next_action.contains("等待用户在工作台确认采纳"));

    let mut proposed = source("infer", "model_inference", "模型先验：高峰期需要排队");
    proposed["status"] = json!("proposed");
    project.changes(vec![proposed], vec![]);
    let accepted = pm_studio::memory::record_decide(
        project.root(),
        "infer",
        "accept",
        Some("用户在工作台确认采纳"),
    )
    .unwrap();
    assert_eq!(accepted["status"], "accepted");
    let stored = project.call("context_read", json!({"id": "infer"}));
    assert_eq!(stored["record"]["status"], "accepted");
    assert_eq!(stored["record"]["source"]["kind"], "model_inference");

    // 已由人工采纳的同记录、同正文可原样保存；改正文或新建 accepted 仍会被拦截。
    let mut unchanged = stored["record"].clone();
    let _preview = api::execute(
        project.root(),
        "changes_prepare",
        json!({
            "operation_id": "unchanged-accepted",
            "expected_revision": project.revision(),
            "reason": "原样保存已人工采纳的模型先验",
            "records": [unchanged],
            "artifacts": []
        }),
    )
    .unwrap();
    unchanged = stored["record"].clone();
    unchanged["body"] = json!("模型先验被悄悄改写为新事实");
    let changed_error = api::execute(
        project.root(),
        "changes_prepare",
        json!({
            "operation_id": "changed-accepted",
            "expected_revision": project.revision(),
            "reason": "AI 改写已采纳推断正文",
            "records": [unchanged],
            "artifacts": []
        }),
    )
    .unwrap_err();
    assert_eq!(changed_error.code, "INFERENCE_REQUIRES_HUMAN_APPROVAL");
}

#[test]
fn v42_external_observation_rejects_local_path_and_prompt_spoofing() {
    let mut project = Project::new();
    let base = source("spoof", "external_observation", "看似外部观察");
    for locator in [
        "/Users/me/notes/竞品调研.md",
        "~/Documents/prompt.txt",
        "C:\\Users\\me\\notes.txt",
        "用户会话：用户说竞品都有这个功能",
        "本会话提示词摘录，不是外部来源",
    ] {
        let mut bad = base.clone();
        bad["source"]["locator"] = json!(locator);
        let error = api::execute(
            project.root(),
            "changes_prepare",
            json!({
                "operation_id": "spoof-external",
                "expected_revision": project.revision(),
                "reason": "冒充外部实证",
                "records": [bad],
                "artifacts": []
            }),
        )
        .unwrap_err();
        assert_eq!(error.code, "INVALID_EXTERNAL_LOCATOR", "{locator}");
        assert!(error.message.contains("spoof:"));
        assert!(error.next_action.contains("project_document"));
        assert!(error.next_action.contains("access_status 设为 unavailable"));
    }
    let mut good = base.clone();
    good["source"]["locator"] = json!("https://example.org/standard/report");
    let mut unavailable = base.clone();
    unavailable["id"] = json!("offline-note");
    unavailable["title"] = json!("离线限制记录");
    unavailable["source"]["locator"] = json!("/Users/me/notes.md");
    unavailable["source"]["access_status"] = json!("unavailable");
    project.changes(vec![good, unavailable], vec![]);
    assert_eq!(
        project.call("context_read", json!({"id": "spoof"}))["record"]["source"]["locator"],
        "https://example.org/standard/report"
    );
}

#[test]
fn v42_visual_rejects_duplicate_state_screenshots_and_boilerplate_reviews() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "商城商品与购物车")],
        vec![json!({"path":"product/pm/artifacts/shop.html","content":"<section data-trace-page='shop'><article data-trace-ref='user'>茶杯<button>加入购物车</button></article></section>"})],
    );
    let mut register = json!({"id":"demo","kind":"prototype","path":"product/pm/artifacts/shop.html","inputs":["user"],"checks":[],"prototype_plan":{"design_basis":"用户要求简洁商城","tokens":{"text":"#111111"},"pages":[{"id":"shop","primary_job":"浏览商品并加入购物车","trace_refs":["user"],"required_text":["茶杯"],"actions":["加入购物车"],"states":["购物车为空","已加入","提交失败"]}]}});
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
    let reviews = valid["observations"]["visual_reviews"].as_array().unwrap();
    assert_eq!(reviews.len(), 3);
    let viewport = reviews[0]["viewport"].as_str().unwrap().to_owned();
    let shots: Vec<String> = reviews
        .iter()
        .map(|row| row["screenshot"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        shots
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        3
    );

    // 同一状态截图路径：三个状态全指向第一张截图。
    let mut same_path = valid.clone();
    for row in same_path["observations"]["visual_reviews"]
        .as_array_mut()
        .unwrap()
    {
        row["screenshot"] = json!(shots[0]);
    }
    fs::write(&path, serde_json::to_vec(&same_path).unwrap()).unwrap();
    let path_error = api::execute(
        project.root(),
        "artifact_check",
        json!({"operation_id":"state-path","expected_revision":project.revision(),"input":{"id":"demo","reports":[report]}}),
    )
    .unwrap_err();
    assert_eq!(path_error.code, "DUPLICATE_STATE_SCREENSHOTS");
    assert_eq!(
        path_error.message,
        format!("页面 shop ({viewport}) 的 3 个状态全部复用同一张截图")
    );
    assert!(path_error.next_action.contains("分别截图"));

    // 路径不同但字节哈希完全相同：复制第一张截图的字节到其余状态。
    let originals: Vec<Vec<u8>> = shots
        .iter()
        .map(|shot| fs::read(project.root().join(shot)).unwrap())
        .collect();
    for shot in &shots[1..] {
        fs::write(project.root().join(shot), &originals[0]).unwrap();
    }
    fs::write(&path, serde_json::to_vec(&valid).unwrap()).unwrap();
    let hash_error = api::execute(
        project.root(),
        "artifact_check",
        json!({"operation_id":"state-hash","expected_revision":project.revision(),"input":{"id":"demo","reports":[report]}}),
    )
    .unwrap_err();
    assert_eq!(hash_error.code, "DUPLICATE_STATE_SCREENSHOTS");
    for (index, shot) in shots.iter().enumerate() {
        fs::write(project.root().join(shot), &originals[index]).unwrap();
    }

    // 模板复读：虽然每行塞入 page/state/viewport，归一化后仍是同一个模板。
    let mut boilerplate = valid.clone();
    for row in boilerplate["observations"]["visual_reviews"]
        .as_array_mut()
        .unwrap()
    {
        row["observation"] = json!(format!(
            "{} {} {}：整个页面布局合理，信息密度适中，组件对齐且文字清晰可读。",
            row["page"].as_str().unwrap(),
            row["state"].as_str().unwrap(),
            row["viewport"].as_str().unwrap()
        ));
    }
    fs::write(&path, serde_json::to_vec(&boilerplate).unwrap()).unwrap();
    let boilerplate_error = api::execute(
        project.root(),
        "artifact_check",
        json!({"operation_id":"boilerplate-visual","expected_revision":project.revision(),"input":{"id":"demo","reports":[report]}}),
    )
    .unwrap_err();
    assert_eq!(boilerplate_error.code, "BOILERPLATE_VISUAL_REVIEW");
    assert_eq!(
        boilerplate_error.message,
        "visual_reviews 逐页观察文案高度模板化重复"
    );
    assert!(boilerplate_error.next_action.contains("不得复制套话"));
}

#[test]
fn v42_human_signoff_approved_rejected_and_stale_on_artifact_change() {
    let tools = api::tools().unwrap();
    assert_eq!(tools.len(), 42);
    assert!(!tools.iter().any(|tool| tool.name.contains("signoff")));
    assert!(
        !tools
            .iter()
            .any(|tool| tool.name == "studio-artifact-signoff")
    );

    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "退货期限 15 天")],
        vec![
            json!({"path":"product/pm/artifacts/spec.md","content":"退货期限 15 天，签收测试原文"}),
        ],
    );
    let register = json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]});
    project.write("artifact_register", register.clone());
    use pm_studio::delivery::signoff::{SignoffInput, apply, view};
    let manifest0 =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    let expected_artifact = manifest0["artifact_digest"].as_str().unwrap().to_string();
    let expected_verification = manifest0["verification_digest"]
        .as_str()
        .unwrap()
        .to_string();
    let rejected_without_comment = SignoffInput {
        artifact_id: "spec".into(),
        scope: "rule:R01".into(),
        decision: "rejected".into(),
        comment: "   ".into(),
        request_id: None,
        expected_artifact_digest: Some(expected_artifact.clone()),
        expected_verification_digest: Some(expected_verification.clone()),
    };
    let invalid = apply(project.root(), &rejected_without_comment).unwrap_err();
    assert_eq!(invalid.code, "INVALID_INPUT");

    let approved = apply(
        project.root(),
        &SignoffInput {
            artifact_id: "spec".into(),
            scope: "artifact".into(),
            decision: "approved".into(),
            comment: "整包验收通过".into(),
            request_id: None,
            expected_artifact_digest: Some(expected_artifact.clone()),
            expected_verification_digest: Some(expected_verification.clone()),
        },
    )
    .unwrap();
    assert_eq!(approved["decision"], "approved");
    let studio = pm_studio::studio::project(project.root()).unwrap();
    let artifact = studio["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "spec")
        .unwrap()
        .clone();
    assert_eq!(artifact["human_signoff"]["overall"]["decision"], "approved");
    assert_eq!(artifact["human_signoff"]["overall"]["stale"], false);
    assert_eq!(artifact["human_signoff"]["stale"], false);

    let rejected = apply(
        project.root(),
        &SignoffInput {
            artifact_id: "spec".into(),
            scope: "check:business_review".into(),
            decision: "rejected".into(),
            comment: "退货地址说明缺失，请补充".into(),
            request_id: Some("req-signoff-1".into()),
            expected_artifact_digest: Some(expected_artifact.clone()),
            expected_verification_digest: Some(expected_verification.clone()),
        },
    )
    .unwrap();
    assert_eq!(rejected["decision"], "rejected");
    let manifest: pm_studio::delivery::ArtifactManifest = serde_json::from_value(
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone(),
    )
    .unwrap();
    let workspace = Workspace::open(project.root()).unwrap();
    let after_reject = view(&workspace, &manifest).unwrap();
    let item = after_reject["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["scope"] == "check:business_review")
        .unwrap();
    assert_eq!(item["decision"], "rejected");
    assert_eq!(item["request_id"], "req-signoff-1");
    assert_eq!(item["stale"], false);
    assert!(after_reject["history"].as_array().unwrap().len() >= 2);
    drop(workspace);

    // 产物变更并重新登记后，旧人的签收自动 stale，不能假绿。
    fs::write(
        project.root().join("product/pm/artifacts/spec.md"),
        "退货期限 30 天，已改产物",
    )
    .unwrap();
    project.write("artifact_register", register.clone());
    let stale_studio = pm_studio::studio::project(project.root()).unwrap();
    let stale_artifact = stale_studio["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "spec")
        .unwrap();
    assert_eq!(stale_artifact["human_signoff"]["overall"]["stale"], true);
    assert_eq!(stale_artifact["human_signoff"]["stale"], true);
    assert_eq!(
        stale_artifact["human_signoff"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["scope"] == "check:business_review")
            .unwrap()["stale"],
        true
    );
    assert_eq!(
        stale_artifact["progress"]["state"], "pending",
        "人工签收不改变 M4 机器验证状态"
    );
}

#[test]
fn v42_stage_conflict_and_invalid_evidence_include_actionable_details() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "阶段冲突测试")],
        vec![],
    );
    project.write(
        "task_start",
        json!({"id":"task","contract":contract("discuss","project","model_first")}),
    );
    let task = project.task();
    let stage_error = api::execute(
        project.root(),
        "task_checkpoint",
        json!({
            "operation_id":"wrong-stage",
            "expected_revision":project.revision(),
            "input":{"id":"task","task_revision":task["revision"],"stage":"synthesis","result":result()}
        }),
    )
    .unwrap_err();
    assert_eq!(stage_error.code, "STAGE_CONFLICT");
    assert!(stage_error.message.contains("current_stage=knowledge"));
    assert!(
        stage_error
            .message
            .contains("allowed_next_stages=[knowledge]")
    );
    assert!(stage_error.next_action.contains("current_stage=knowledge"));
    assert!(
        stage_error
            .next_action
            .contains("allowed_next_stages=[knowledge]")
    );

    let mut evidence_project = Project::new();
    let original = "退货期限 15 天，证据报错测试原文";
    evidence_project.changes(
        vec![source("user", "user_statement", original)],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":original})],
    );
    evidence_project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}),
    );
    let report = evidence_project.report(
        "spec",
        "business_review",
        "passed",
        vec![("document-text", json!(original))],
    );
    let manifest_digest = evidence_project.call("artifact_status", json!({"id":"spec"}))["manifest"]
        ["artifact_digest"]
        .as_str()
        .unwrap()
        .to_owned();
    let report_file = evidence_project
        .root()
        .join(report["evidence"][0].as_str().unwrap());
    let valid_execution: Value = serde_json::from_slice(&fs::read(&report_file).unwrap()).unwrap();
    let log_rel = valid_execution["results"][0]["evidence"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let log_file = evidence_project.root().join(&log_rel);
    let valid_log: Value = serde_json::from_slice(&fs::read(&log_file).unwrap()).unwrap();
    let check = |reports: Value| {
        api::execute(
            evidence_project.root(),
            "artifact_check",
            json!({
                "operation_id":"detail-check",
                "expected_revision":evidence_project.revision(),
                "input":{"id":"spec","reports":reports}
            }),
        )
        .unwrap_err()
    };

    let mut ghost = valid_execution.clone();
    ghost["results"][0]["case_id"] = json!("ghost-case");
    fs::write(&report_file, serde_json::to_vec(&ghost).unwrap()).unwrap();
    let ghost_error = check(json!([report.clone()]));
    assert_eq!(ghost_error.code, "INVALID_EVIDENCE");
    assert!(ghost_error.message.contains("case_id=ghost-case"));
    assert!(ghost_error.message.contains("verification_cases"));
    assert!(ghost_error.message.contains("document-text"));
    fs::write(&report_file, serde_json::to_vec(&valid_execution).unwrap()).unwrap();

    let mut digest_report = report.clone();
    digest_report["target_digest"] = json!("f".repeat(64));
    let digest_error = check(json!([digest_report]));
    assert!(
        digest_error
            .message
            .contains("report.target_digest expected=")
    );
    assert!(digest_error.message.contains(&manifest_digest));
    assert!(digest_error.message.contains("actual="));

    let mut missing_observations = valid_log.clone();
    missing_observations
        .as_object_mut()
        .unwrap()
        .remove("observations");
    fs::write(
        &log_file,
        serde_json::to_vec(&missing_observations).unwrap(),
    )
    .unwrap();
    let observations_error = check(json!([report.clone()]));
    assert!(observations_error.message.contains("case_id=document-text"));
    assert!(observations_error.message.contains("observations"));
    assert!(observations_error.message.contains("missing field"));

    let mut failed_assertion = valid_log.clone();
    failed_assertion["observations"]["value"] = json!("不是原文的值");
    fs::write(&log_file, serde_json::to_vec(&failed_assertion).unwrap()).unwrap();
    let mut failed_execution = valid_execution.clone();
    failed_execution["results"][0]["actual"] = json!({"value": false});
    fs::write(&report_file, serde_json::to_vec(&failed_execution).unwrap()).unwrap();
    let assertion_error = check(json!([report.clone()]));
    assert!(
        assertion_error.message.contains("断言未通过"),
        "{}",
        assertion_error.message
    );
    assert!(assertion_error.message.contains("case_id=document-text"));
    assert!(assertion_error.message.contains("assertion_id=value"));
    assert!(assertion_error.message.contains("expected=true"));
    assert!(assertion_error.message.contains("actual=false"));
    assert!(assertion_error.message.contains("observation_value="));
    fs::write(&log_file, serde_json::to_vec(&valid_log).unwrap()).unwrap();
    fs::write(&report_file, serde_json::to_vec(&valid_execution).unwrap()).unwrap();
}

#[test]
fn v46_record_optional_domain_assets_template_are_backward_compatible_and_validated() {
    let mut project = Project::new();
    let old = source(
        "legacy-note",
        "user_statement",
        "旧格式记录没有新增可选字段",
    );
    project.changes(vec![old], vec![]);
    let old_read = project.call("context_read", json!({"id": "legacy-note"}));
    assert!(old_read["record"].get("domain").is_none());
    assert!(old_read["record"].get("assets").is_none());

    let mut ui = source(
        "ui-system",
        "project_document",
        "Design System 组件规范与样式 Token",
    );
    ui["domain"] = json!("ui");
    ui["template"] = json!("research-external");
    ui["assets"] = json!(["product/pm/sources/assets/ui-system/reference.png"]);
    project.changes(vec![ui], vec![]);
    let stored = project.call("context_read", json!({"id": "ui-system"}));
    assert_eq!(stored["record"]["domain"], "ui");
    assert_eq!(stored["record"]["template"], "research-external");
    assert_eq!(
        stored["record"]["assets"],
        json!(["product/pm/sources/assets/ui-system/reference.png"])
    );
    let frontmatter =
        fs::read_to_string(project.root().join("product/pm/sources/ui-system.md")).unwrap();
    assert!(frontmatter.contains("domain: ui"));
    assert!(frontmatter.contains("template: research-external"));

    for bad in [
        "pm/sources/assets/ui-system/reference.svg",
        "product/pm/sources/assets/ui-system/../escape.png",
        "product/pm/sources/assets/other/reference.png",
        "/tmp/reference.png",
    ] {
        let mut invalid = source("ui-bad-asset", "project_document", "非法参考图路径");
        invalid["domain"] = json!("ui");
        invalid["assets"] = json!([bad]);
        let error = api::execute(
            project.root(),
            "changes_prepare",
            json!({
                "operation_id": "bad-asset",
                "expected_revision": project.revision(),
                "reason": "验证参考图路径",
                "records": [invalid],
                "artifacts": []
            }),
        )
        .unwrap_err();
        assert_eq!(error.code, "INVALID_ASSET", "{bad}");
    }
}

#[test]
fn v46_source_asset_upload_remove_uses_workspace_transaction_and_validates_raster_magic() {
    let mut project = Project::new();
    let mut record = source("ui-ref", "project_document", "界面配色与样式参考");
    record["domain"] = json!("ui");
    project.changes(vec![record], vec![]);
    let before = project.revision();
    let png = [
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0, b'I', b'E', b'N', b'D',
    ];
    let uploaded = pm_studio::memory::studio_source_asset_upload(
        project.root(),
        &json!({"record_id": "ui-ref", "filename": "reference.png", "data": pm_studio::contracts::encode_base64(&png)}),
    )
    .unwrap();
    let asset = uploaded["asset"].as_str().unwrap().to_owned();
    assert!(asset.starts_with("product/pm/sources/assets/ui-ref/"));
    assert!(asset.ends_with(".png"));
    assert_eq!(fs::read(project.root().join(&asset)).unwrap(), png);
    assert_ne!(project.revision(), before);
    let read = project.call("context_read", json!({"id": "ui-ref"}));
    assert_eq!(read["record"]["assets"], json!([asset]));

    let svg = pm_studio::memory::studio_source_asset_upload(
        project.root(),
        &json!({"record_id": "ui-ref", "filename": "bad.svg", "data": pm_studio::contracts::encode_base64(b"<svg/>")}),
    )
    .unwrap_err();
    assert_eq!(svg.code, "INVALID_ASSET");
    let fake = pm_studio::memory::studio_source_asset_upload(
        project.root(),
        &json!({"record_id": "ui-ref", "filename": "fake.png", "data": pm_studio::contracts::encode_base64(b"not a png")}),
    )
    .unwrap_err();
    assert_eq!(fake.code, "INVALID_ASSET");

    let removed = pm_studio::memory::studio_source_asset_remove(
        project.root(),
        &json!({"record_id": "ui-ref", "asset": asset}),
    )
    .unwrap();
    assert_eq!(removed["assets"], json!([]));
    assert!(!project.root().join(asset).exists());
    let read_after = project.call("context_read", json!({"id": "ui-ref"}));
    assert_eq!(read_after["record"].get("assets"), None);
}

#[test]
fn v46_explicit_research_and_decision_templates_fail_closed_but_free_records_warn_only() {
    let mut project = Project::new();
    let valid_research = "## 调研对象\n外部规范中的表单校验\n\n## 核心结论\n- 先指出字段错误，再给出修复建议\n\n## 本次做法\n**复用**：沿用字段级反馈\n\n## 原始依据\n- 来源：https://example.com/guide\n- 原文引文：先说明如何修复\n";
    let mut research = source("research-valid", "external_observation", valid_research);
    research["title"] = json!("外部规范：表单校验");
    research["domain"] = json!("ui");
    research["template"] = json!("research-external");
    let prepared = api::execute(
        project.root(),
        "changes_prepare",
        json!({
            "operation_id": "research-valid-prepare",
            "expected_revision": project.revision(),
            "reason": "验证调研模板",
            "records": [research],
            "artifacts": []
        }),
    )
    .unwrap();
    assert!(prepared["structure_warnings"].is_array());
    project.write("changes_apply", json!({"id":"research-valid-prepare"}));

    let invalid_research = "## 调研对象\n外部规范中的表单校验\n\n## 核心结论\n经 web_fetch 实际打开 https://example.com/guide（HTTP 200）。\n\n## 本次做法\n**复用**：沿用字段级反馈\n\n## 原始依据\n- 来源：https://example.com/guide\n";
    for (id, body, expected) in [
        ("research-web", invalid_research, "web_fetch"),
        (
            "research-no-original",
            "## 调研对象\n对象\n\n## 核心结论\n- 结论\n\n## 本次做法\n**复用**：沿用\n",
            "原始依据",
        ),
    ] {
        let mut bad = source(id, "external_observation", body);
        bad["template"] = json!("research-external");
        let error = api::execute(
            project.root(),
            "changes_prepare",
            json!({
                "operation_id": format!("{id}-prepare"),
                "expected_revision": project.revision(),
                "reason": "验证调研模板负例",
                "records": [bad],
                "artifacts": []
            }),
        )
        .unwrap_err();
        assert_eq!(error.code, "TEMPLATE_STRUCTURE_INVALID");
        assert!(error.message.contains(expected), "{}", error.message);
    }

    let valid_decision = "## 决策问题\n是否引入新的审核流程？\n\n## 可选方案\n- 方案 A（推荐）：保留现有流程\n- 方案 B：引入分级审核\n\n## 推荐理由与依据\n风险更低。\n\n## 拍板结果\n待拍板\n";
    let mut decision = source("decision-valid", "model_inference", valid_decision);
    decision["status"] = json!("proposed");
    decision["template"] = json!("decision-card");
    project.changes(vec![decision], vec![]);

    let mut bad_decision = source(
        "decision-invalid",
        "model_inference",
        "## 决策问题\n是否引入？\n\n## 可选方案\n- 方案 A：仅一个方案\n",
    );
    bad_decision["status"] = json!("proposed");
    bad_decision["template"] = json!("decision-card");
    let error = api::execute(
        project.root(),
        "changes_prepare",
        json!({
            "operation_id": "decision-invalid-prepare",
            "expected_revision": project.revision(),
            "reason": "验证决策模板负例",
            "records": [bad_decision],
            "artifacts": []
        }),
    )
    .unwrap_err();
    assert_eq!(error.code, "TEMPLATE_STRUCTURE_INVALID");
    assert!(error.message.contains("2 个"));

    // 没有 template 的自由旧记录保持宽容：成功并仅返回 structure_warnings。
    let old = source(
        "free-old",
        "external_observation",
        "旧格式调研记录，没有小标题和 URL",
    );
    let response = api::execute(
        project.root(),
        "changes_prepare",
        json!({
            "operation_id": "free-old-prepare",
            "expected_revision": project.revision(),
            "reason": "旧自由记录兼容",
            "records": [old],
            "artifacts": []
        }),
    )
    .unwrap();
    assert!(
        response["structure_warnings"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    project.write("changes_apply", json!({"id":"free-old-prepare"}));
}

#[test]
fn v46_project_adopt_scan_detects_source_axure_and_pm_docs_without_execution() {
    let source = tempfile::tempdir().unwrap();
    fs::create_dir_all(source.path().join("src/pages")).unwrap();
    fs::create_dir_all(source.path().join("src/router")).unwrap();
    fs::create_dir_all(source.path().join("src/styles")).unwrap();
    fs::create_dir_all(source.path().join(".codegraph")).unwrap();
    fs::write(
        source.path().join("package.json"),
        r#"{"dependencies":{"vue":"^3","ant-design-vue":"^4"},"devDependencies":{"tailwindcss":"^3"}}"#,
    )
    .unwrap();
    fs::write(
        source.path().join("src/router/index.ts"),
        "export const routes=[{path:'/home'},{path:'/orders/create'}]",
    )
    .unwrap();
    fs::write(
        source.path().join("src/pages/Home.vue"),
        "<template><h1>首页</h1></template>",
    )
    .unwrap();
    fs::write(
        source.path().join("src/pages/OrderCreate.vue"),
        "<template><h1>建单</h1></template>",
    )
    .unwrap();
    fs::write(
        source.path().join("src/styles/tokens.css"),
        ":root { --color-brand: #0055ff; --font-body: Inter; }",
    )
    .unwrap();
    fs::write(source.path().join("shot.png"), b"fake screenshot").unwrap();
    let result = api::execute(source.path(), "project_adopt_scan", json!({})).unwrap();
    assert_eq!(result["detected_kind"], "source");
    assert_eq!(result["codegraph_available"], true);
    assert_eq!(result["summary"]["files_truncated"], false);
    let serialized = result.to_string();
    assert!(serialized.contains("Vue"));
    assert!(serialized.contains("Ant Design"));
    assert!(serialized.contains("--color-brand"));
    assert!(serialized.contains("/home"));
    assert!(serialized.contains("src/pages/OrderCreate.vue"));
    assert!(
        result["suggested_next_steps"]
            .to_string()
            .contains("codegraph")
    );
    let limited = api::execute(
        source.path(),
        "project_adopt_scan",
        json!({"mode":"source","max_pages":1,"max_files":1}),
    )
    .unwrap();
    assert!(limited["pages"].as_array().unwrap().len() <= 1);
    assert_eq!(limited["summary"]["files_truncated"], true);

    let axure = tempfile::tempdir().unwrap();
    fs::create_dir_all(axure.path().join("data")).unwrap();
    fs::create_dir_all(axure.path().join("resources/scripts/axure")).unwrap();
    fs::write(
        axure.path().join("data/document.js"),
        r#"$axure.loadDocument({"sitemap":{"rootNodes":[{"pageName":"首页","page":{"url":"首页.html"},"children":[{"pageName":"订单列表","page":{"url":"订单列表.html"}}]},{"pageName":"设置","page":{"url":"设置.html"}}]}});"#,
    )
    .unwrap();
    fs::write(
        axure.path().join("首页.html"),
        r#"<html><head><title>首页</title></head><body><div data-label="新建订单"></div><a href="订单列表.html">订单列表</a><script>window.pwned = true;</script></body></html>"#,
    )
    .unwrap();
    fs::write(
        axure.path().join("订单列表.html"),
        "<html><body data-label='订单列表'></body></html>",
    )
    .unwrap();
    fs::write(
        axure.path().join("设置.html"),
        "<html><body><h1>设置</h1></body></html>",
    )
    .unwrap();
    let ax = api::execute(axure.path(), "project_adopt_scan", json!({})).unwrap();
    assert_eq!(ax["detected_kind"], "axure");
    assert_eq!(ax["pages"].as_array().unwrap().len(), 3);
    assert!(ax["pages"].to_string().contains("首页"));
    assert!(ax["pages"].to_string().contains("订单列表"));
    assert!(ax["pages"].to_string().contains("新建订单"));
    assert!(ax["pages"].to_string().contains("订单列表.html"));
    assert!(!axure.path().join("pwned").exists());

    let docs = tempfile::tempdir().unwrap();
    fs::write(
        docs.path().join("产品说明.md"),
        "# 产品说明\n\n## 背景\n文字\n\n## 规则\n更多",
    )
    .unwrap();
    fs::write(docs.path().join("会议.txt"), "会议记录").unwrap();
    fs::write(docs.path().join("需求.pdf"), "PDF").unwrap();
    fs::write(docs.path().join("首页截图.png"), "PNG").unwrap();
    let dm = api::execute(docs.path(), "project_adopt_scan", json!({})).unwrap();
    assert_eq!(dm["detected_kind"], "pm-docs");
    assert!(dm["docs_outline"].to_string().contains("# 产品说明"));
    assert!(dm["docs_outline"].to_string().contains("## 规则"));
    assert!(
        dm["docs_outline"]
            .to_string()
            .contains("需由宿主转换或读取")
    );
    assert!(dm["screenshots"].to_string().contains("首页截图.png"));

    let escape = api::execute(
        source.path(),
        "project_adopt_scan",
        json!({"path":"../outside"}),
    )
    .unwrap_err();
    assert_eq!(escape.code, "PATH_REJECTED");
}

#[test]
fn v48_tools_schema_is_compact_and_preserves_54_tools_and_trace() {
    let tools = api::tools().unwrap();
    assert_eq!(tools.len(), 42);
    let compact = serde_json::to_string(&tools).unwrap();
    assert!(
        compact.len() <= 34_000,
        "tools compact JSON too large: {} bytes",
        compact.len()
    );
    for tool in &tools {
        assert!(!tool.name.is_empty());
        let desc = tool.description.as_deref().unwrap_or("");
        assert!(!desc.is_empty(), "empty description for {}", tool.name);
        let schema = serde_json::Value::Object(tool.input_schema.as_ref().clone());
        assert_eq!(
            schema["type"], "object",
            "non-object schema for {}",
            tool.name
        );
        assert!(
            schema["properties"]["_trace"]["properties"]["task_id"].is_object(),
            "missing _trace.task_id for {}",
            tool.name
        );
        assert!(
            schema["properties"]["_trace"]["properties"]["run_id"].is_object(),
            "missing _trace.run_id for {}",
            tool.name
        );
    }
}

#[test]
fn v461_cli_outputs_compact_json_by_default_and_pretty_with_flag() {
    let bin = env!("CARGO_BIN_EXE_pm-studio");
    let compact = std::process::Command::new(bin)
        .arg("tools")
        .output()
        .unwrap();
    assert!(compact.status.success());
    let compact_str = String::from_utf8(compact.stdout).unwrap();
    let trimmed = compact_str.trim();
    assert!(
        !trimmed.contains('\n'),
        "default tools CLI output should be single-line compact JSON"
    );
    assert!(
        trimmed.len() <= 31_500,
        "compact CLI tools={}",
        trimmed.len()
    );

    let pretty = std::process::Command::new(bin)
        .args(["--pretty", "tools"])
        .output()
        .unwrap();
    assert!(pretty.status.success());
    let pretty_str = String::from_utf8(pretty.stdout).unwrap();
    assert!(
        pretty_str.contains("\n  "),
        "--pretty tools output should be indented JSON"
    );
}

#[test]
fn v461_artifact_status_defaults_to_summary_and_errors_are_self_explaining() {
    let mut project = Project::new();
    project.changes(
        vec![json!({
            "schema_version":1,"id":"user","title":"用户要求","kind":"source","status":"accepted",
            "source_refs":[],"relations":[],"rationale":"","revisit_when":null,
            "source":{"kind":"user_statement","locator":"chat:1","captured_at":"2026-12-21","published_at":null,"access_status":"obtained"},
            "body":"明确退货规则"
        })],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"# 规格\n\n允许查看，未登录拒绝访问。\n"})],
    );
    let rev = project.revision();
    let rev_err = api::execute(
        project.root(),
        "changes_prepare",
        json!({
            "operation_id": "stale-rev",
            "expected_revision": "stale-revision-000",
            "reason": "冲突测试",
            "records": [],
            "artifacts": []
        }),
    )
    .unwrap_err();
    assert_eq!(rev_err.code, "REVISION_CONFLICT");
    assert!(
        rev_err.next_action.contains(&rev),
        "expected current_revision {rev} in next_action: {}",
        rev_err.next_action
    );

    let mut c = contract("deliver", "project", "model_first");
    c["artifacts"] = json!(["spec"]);
    c["acceptance"] = json!(["明确退货规则"]);
    project.write("task_start", json!({"id":"task","contract":c}));
    let stage_err = api::execute(
        project.root(),
        "task_checkpoint",
        json!({
            "operation_id": "bad-stage",
            "expected_revision": project.revision(),
            "input": {
                "id": "task",
                "task_revision": project.task()["revision"],
                "stage": "validation",
                "result": result()
            }
        }),
    )
    .unwrap_err();
    assert_eq!(stage_err.code, "STAGE_CONFLICT");
    assert!(stage_err.message.contains("current_stage="));
    assert!(stage_err.message.contains("allowed_next_stages="));

    project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":[]}),
    );
    let summary = project.call("artifact_status", json!({"id":"spec"}));
    assert!(summary.get("hint").is_some());
    assert!(summary["manifest"]["report_summary"].is_array());
    assert!(summary["manifest"].get("verification_cases").is_none());
    assert!(serde_json::to_string(&summary).unwrap().len() <= 8_000);

    let verbose = project.call("artifact_status", json!({"id":"spec","verbose":true}));
    assert!(verbose["manifest"]["reports"].is_array());
    assert!(verbose["manifest"]["verification_cases"].is_array());

    let ev_err = api::execute(
        project.root(),
        "artifact_check",
        json!({
            "operation_id":"bad-ev",
            "expected_revision": project.revision(),
            "input":{"id":"spec","reports":[{"check":"business_review","target_digest":"wrong","executor":"","status":"passed","evidence":[],"limitations":[]}]}
        }),
    )
    .unwrap_err();
    assert_eq!(ev_err.code, "INVALID_EVIDENCE");
    assert!(ev_err.next_action.contains("pm/artifacts/.evidence/spec/"));
}

#[test]
fn v47_change_impact_maps_pages_rules_assets_cases_and_change_tiers_compactly() {
    let project = Project::new();
    let root = project.root();
    let artifacts = root.join("product/pm/artifacts/proto-demo");
    fs::create_dir_all(&artifacts).unwrap();
    fs::create_dir_all(root.join("product/pm/manifests")).unwrap();
    fs::write(
        artifacts.join("home.html"),
        r##"<link rel="stylesheet" href="shared.css"><script src="shared.js"></script><a href="detail.html">detail</a>"##,
    )
    .unwrap();
    fs::write(
        artifacts.join("detail.html"),
        r##"<link rel="stylesheet" href="shared.css"><script src="shared.js"></script><a href="home.html">home</a>"##,
    )
    .unwrap();
    fs::write(
        artifacts.join("other.html"),
        r##"<a href="home.html">home</a>"##,
    )
    .unwrap();
    fs::write(
        artifacts.join("canvas.json"),
        r#"{"version":1,"pages":[{"file":"home.html"},{"file":"detail.html"},{"file":"other.html"}],"links":[["home.html","other.html"]]}"#,
    )
    .unwrap();
    fs::write(
        root.join("product/pm/artifacts/demo-prd.md"),
        "# 示例 PRD\n\n## 页面主页（home.html）\n<!-- pm:board=home.html -->\n\n- 关联规则：`R01`\n\n### [R01-home] 规则 R01：主页规则\n主页行为必须可解释。\n",
    )
    .unwrap();
    fs::write(
        root.join("product/pm/manifests/doc-demo.json"),
        serde_json::to_vec(
            &json!({"id":"doc-demo","kind":"document","path":"product/pm/artifacts/demo-prd.md"}),
        )
        .unwrap(),
    )
    .unwrap();
    fs::write(
        root.join("product/pm/manifests/proto-demo.json"),
        serde_json::to_vec(&json!({
            "id":"proto-demo","kind":"prototype","path":"product/pm/artifacts/proto-demo/home.html",
            "prototype_pages":{"home":"product/pm/artifacts/proto-demo/home.html","detail":"product/pm/artifacts/proto-demo/detail.html","other":"product/pm/artifacts/proto-demo/other.html"},
            "prototype_plan":{"pages":[{"id":"home"},{"id":"detail"},{"id":"other"}]},
            "business_rules":[{"id":"R01-home","decision":"主页规则" }],
            "verification_cases":[
                {"id":"home-ui","check":"browser_interaction","covers":["page:home","rule:R01-home"],"steps":[{"action":"open","page":"home"},{"action":"click","selector":"button"},{"action":"observe","id":"t","selector":"#title"}]},
                {"id":"detail-only","check":"browser_interaction","covers":["page:detail"],"steps":[{"action":"open","page":"detail"},{"action":"click","selector":"#goHome"}]}
            ]
        })).unwrap(),
    )
    .unwrap();
    let before = project.revision();
    let impact = api::execute(
        root,
        "change_impact",
        json!({"target_pages":["home"],"change_kind":"ui_only"}),
    )
    .unwrap();
    assert_eq!(before, project.revision());
    assert_eq!(impact["target_pages"], json!(["home"]));
    assert_eq!(impact["change_tier"], "ui_local");
    assert_eq!(impact["recommended_tier"], "ui_local");
    assert!(
        impact["minimal_action_path"]
            .as_str()
            .unwrap()
            .contains("verify-browser --preview --page home")
    );
    assert!(
        impact["minimal_action_path"]
            .as_str()
            .unwrap()
            .contains("artifact_register(refresh_digests: true)")
    );
    assert_eq!(impact["upstream_pages"], json!(["detail", "other"]));
    assert_eq!(impact["downstream_pages"], json!(["detail", "other"]));
    assert_eq!(impact["shared_assets"], json!(["shared.css", "shared.js"]));
    assert_eq!(impact["business_rules"][0]["id"], "R01-home");
    assert!(
        impact["prd_sections"]
            .to_string()
            .contains("主页（home.html）")
    );
    assert_eq!(impact["verification_cases"].as_array().unwrap().len(), 1);
    assert_eq!(impact["verification_cases"][0]["id"], "home-ui");
    assert_eq!(impact["fragile_selectors"], json!(["button"]));
    assert!(impact["warnings"].to_string().contains("button"));
    assert!(serde_json::to_string(&impact).unwrap().len() <= 6_000);

    let scoped = api::execute(
        root,
        "change_impact",
        json!({"target_pages":["home"],"change_kind":"interaction"}),
    )
    .unwrap();
    assert_eq!(scoped["change_tier"], "scoped_change");
    let full = api::execute(
        root,
        "change_impact",
        json!({"target_pages":["home"],"change_kind":"new_feature"}),
    )
    .unwrap();
    assert_eq!(full["change_tier"], "full_delivery");
    let by_rule = api::execute(root, "change_impact", json!({"rule_ids":["R01"]})).unwrap();
    assert_eq!(by_rule["target_pages"], json!(["home"]));
    assert_eq!(
        api::execute(root, "change_impact", json!({"target_pages":["missing"]}))
            .unwrap_err()
            .code,
        "UNKNOWN_PAGE"
    );
    assert_eq!(
        api::execute(root, "change_impact", json!({}))
            .unwrap_err()
            .code,
        "INVALID_INPUT"
    );
    let tools = api::tools().unwrap();
    assert!(tools.iter().any(|tool| tool.name == "change_impact"));
}

#[test]
fn v47_change_tier_ui_local_delivers_without_research_and_full_delivery_stays_strict() {
    use pm_studio::workflow::{ChangeTier, TaskContract};
    let legacy: TaskContract =
        serde_json::from_value(contract("discuss", "project", "model_first")).unwrap();
    assert_eq!(legacy.change_tier, ChangeTier::FullDelivery);
    assert!(!legacy.autopilot);
    assert!(
        serde_json::to_value(&legacy)
            .unwrap()
            .get("change_tier")
            .is_none()
    );
    assert!(
        serde_json::to_value(&legacy)
            .unwrap()
            .get("autopilot")
            .is_none()
    );
    let mut auto: TaskContract =
        serde_json::from_value(contract("discuss", "project", "model_first")).unwrap();
    auto.autopilot = true;
    assert_eq!(serde_json::to_value(&auto).unwrap()["autopilot"], true);
    let mut project = Project::new();
    project.changes(
        vec![
            source("user", "user_statement", "调整商城文案"),
            source("model", "model_inference", "定位受影响商品页"),
        ],
        vec![json!({"path":"product/pm/artifacts/shop.html","content":"<section data-trace-page='shop'><article data-trace-ref='user'>茶杯<button>加入购物车</button></article></section>"})],
    );
    let mut local = contract("deliver", "project", "model_first");
    local["goal"] = json!("调整商城商品页文案");
    local["artifacts"] = json!(["demo"]);
    local["acceptance"] = json!(["操作成功"]);
    local["change_tier"] = json!("ui_local");
    project.write(
        "task_start",
        json!({"id":"ui-local","contract":local.clone()}),
    );
    let started = project.call("task_resume", json!({"id":"ui-local"}));
    assert_eq!(started["task"]["stage"], "delivery");
    assert_eq!(started["task"]["contract"]["change_tier"], "ui_local");
    assert!(started["task"]["results"].get("synthesis").is_none());
    let mut register = json!({"id":"demo","kind":"prototype","path":"product/pm/artifacts/shop.html","inputs":["user"],"checks":[],"prototype_plan":{"design_basis":"用户要求简洁商城","tokens":{"text":"#111111"},"pages":[{"id":"shop","primary_job":"浏览商品并加入购物车","trace_refs":["user"],"required_text":["茶杯"],"actions":["加入购物车"],"states":["购物车为空","已加入"]}]}});
    plan_fixture(&mut register);
    register["verification_cases"][0]["covers"]
        .as_array_mut()
        .unwrap()
        .push(json!("acceptance:操作成功"));
    project.write("artifact_register", register);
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
            "demo",
            check,
            "passed",
            vec![(check, json!("fixture-observed"))],
        )
    })
    .collect::<Vec<_>>();
    project.write("artifact_check", json!({"id":"demo","reports":reports}));
    assert_eq!(
        project.call("artifact_status", json!({"id":"demo"}))["passed"],
        true
    );
    let revision =
        project.call("task_resume", json!({"id":"ui-local"}))["task"]["revision"].clone();
    project.write(
        "task_checkpoint",
        json!({"id":"ui-local","task_revision":revision,"stage":"delivery","result":result()}),
    );
    let validation = project.call("task_resume", json!({"id":"ui-local"}));
    assert_eq!(validation["task"]["stage"], "validation");
    let mut checkpoint = result();
    checkpoint["acceptance"] = json!([{"criterion":"操作成功","evidence_refs":["artifact:demo"]}]);
    project.write("task_checkpoint", json!({"id":"ui-local","task_revision":validation["task"]["revision"],"stage":"validation","result":checkpoint}));
    let finishing = project.call("task_resume", json!({"id":"ui-local"}));
    assert_eq!(finishing["task"]["stage"], "finish");
    assert_eq!(finishing["task"]["results"].get("synthesis"), None);
    project.write(
        "task_finish",
        json!({"id":"ui-local","task_revision":finishing["task"]["revision"]}),
    );
    assert_eq!(
        project.call("task_resume", json!({"id":"ui-local"}))["task"]["status"],
        "completed"
    );

    // scoped_change may reuse an existing confirmed research baseline and start at delivery.
    let mut scoped = local;
    scoped["change_tier"] = json!("scoped_change");
    project.write("task_start", json!({"id":"scoped","contract":scoped}));
    assert_eq!(
        project.call("task_resume", json!({"id":"scoped"}))["task"]["stage"],
        "delivery"
    );

    // Without a baseline, scoped_change stays on the normal knowledge path.
    let empty = Project::new();
    let mut no_baseline = contract("deliver", "project", "model_first");
    no_baseline["change_tier"] = json!("scoped_change");
    no_baseline["context_refs"] = json!([]);
    empty.call(
        "task_start",
        json!({"operation_id":"scoped-empty","expected_revision":empty.revision(),"input":{"id":"scoped-empty","contract":no_baseline}}),
    );
    assert_eq!(
        empty.call("task_resume", json!({"id":"scoped-empty"}))["task"]["stage"],
        "knowledge"
    );

    // FullDelivery keeps the strict four-stage gate: synthesis without an assessment is still rejected.
    let mut full = contract("deliver", "project", "model_first");
    full["goal"] = json!("完整交付商城规则");
    project.write("task_start", json!({"id":"full","contract":full}));
    assert_eq!(
        project.call("task_resume", json!({"id":"full"}))["task"]["stage"],
        "knowledge"
    );
    project.write(
        "task_checkpoint",
        json!({"id":"full","task_revision":1,"stage":"knowledge","result":result()}),
    );
    let blocked = api::execute(
        project.root(),
        "task_checkpoint",
        json!({"operation_id":"full-without-assessment","expected_revision":project.revision(),"input":{"id":"full","task_revision":2,"stage":"synthesis","result":result()}}),
    )
    .unwrap_err();
    assert_eq!(blocked.code, "ASSESSMENT_REQUIRED");
}

#[test]
fn v47_artifact_register_refresh_digests_keeps_fields_and_rejects_preview_reports() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "第一版规则")],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"第一版规则"})],
    );
    project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}),
    );
    project.review_document("spec");
    let old =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    assert!(!old["reports"].as_array().unwrap().is_empty());
    assert_eq!(old["verification_cases"].as_array().unwrap().len(), 1);
    assert_eq!(old["business_rules"].as_array().unwrap().len(), 1);
    assert_eq!(old["verification_digest"].as_str().unwrap().len(), 64);

    fs::write(
        project.root().join("product/pm/artifacts/spec.md"),
        "第二版规则",
    )
    .unwrap();
    let receipt = api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"refresh-spec","expected_revision":project.revision(),"input":{"id":"spec","refresh_digests":true}}),
    )
    .unwrap();
    assert_eq!(receipt["operation_id"], "refresh-spec");
    let after =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    assert_eq!(
        after["file_digests"]["product/pm/artifacts/spec.md"],
        json!(digest("第二版规则".as_bytes()))
    );
    assert_ne!(after["artifact_digest"], old["artifact_digest"]);
    assert_eq!(after["input_digests"], old["input_digests"]);
    assert_eq!(after["required_checks"], old["required_checks"]);
    assert_eq!(after["verification_cases"], old["verification_cases"]);
    assert_eq!(after["business_rules"], old["business_rules"]);
    assert_eq!(after["rule_contract"], old["rule_contract"]);
    assert_eq!(after["reports"], old["reports"]);

    // 局部更新只覆盖传入的字段，其余仍继承；摘要随契约一起重算。
    let mut cases = old["verification_cases"].clone();
    cases[0]["procedure"] = json!("第二版验收说明");
    api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"refresh-cases","expected_revision":project.revision(),"input":{"id":"spec","refresh_digests":true,"verification_cases":cases}}),
    )
    .unwrap();
    let updated =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    assert_eq!(
        updated["verification_cases"][0]["procedure"],
        "第二版验收说明"
    );
    assert_eq!(updated["business_rules"], old["business_rules"]);
    assert_eq!(updated["file_digests"], after["file_digests"]);
    assert_ne!(updated["verification_digest"], old["verification_digest"]);

    let preview_report = json!({
        "target_digest": updated["artifact_digest"], "executor":"pm-studio-browser", "check":"business_review",
        "status":"passed", "evidence":["preview.json"], "limitations":[], "preview":true
    });
    let rejected = api::execute(
        project.root(),
        "artifact_check",
        json!({"operation_id":"preview-rejected","expected_revision":project.revision(),"input":{"id":"spec","reports":[preview_report]}}),
    )
    .unwrap_err();
    assert_eq!(rejected.code, "PREVIEW_REPORT_REJECTED");
    assert!(rejected.message.contains("preview"));
    assert_eq!(
        api::execute(project.root(), "artifact_status", json!({"id":"spec"})).unwrap()["passed"],
        false
    );
}

#[test]
fn v48_mcp_profiles_are_core_11_full_54_and_catalog_partition_is_exact() {
    let core = api::mcp_tools(api::McpProfile::Core).unwrap();
    let core_names: Vec<String> = core.iter().map(|tool| tool.name.to_string()).collect();
    let expected: Vec<String> = api::CORE_TOOL_NAMES
        .iter()
        .map(|name| name.to_string())
        .collect();
    assert_eq!(core_names, expected);
    assert_eq!(core.len(), 10);
    let core_bytes = serde_json::to_string(&core).unwrap().len();
    assert!(core_bytes <= 7_500, "core tools compact JSON: {core_bytes}");

    let full = api::mcp_tools(api::McpProfile::Full).unwrap();
    assert_eq!(full.len(), 42);
    let full_bytes = serde_json::to_string(&full).unwrap().len();
    assert!(
        full_bytes <= 34_000,
        "full tools compact JSON: {full_bytes}"
    );

    let mut catalog = Vec::new();
    for tool in &full {
        let name = tool.name.to_string();
        assert_ne!(
            api::tool_category(&name),
            "unknown",
            "missing category: {name}"
        );
        if api::tool_tier(&name) == "core" {
            assert!(core_names.contains(&name));
        } else {
            catalog.push(name);
        }
    }
    assert_eq!(catalog.len(), 32);
    let mut union: Vec<String> = core_names
        .iter()
        .cloned()
        .chain(catalog.iter().cloned())
        .collect();
    union.sort();
    union.dedup();
    assert_eq!(
        union.len(),
        42,
        "core 10 + catalog 32 must cover all 42 standard tools exactly"
    );

    for (category, count) in [
        ("delivery", 12),
        ("knowledge", 10),
        ("design", 2),
        ("workbench", 8),
    ] {
        let result = api::tool_search(&api::ToolSearchInput {
            names: None,
            query: None,
            category: Some(category.into()),
            include_schema: None,
            include_deprecated: None,
            limit: None,
        })
        .unwrap();
        assert_eq!(result["matched"], count, "{category}");
        for name in result["names"].as_str().unwrap().split(' ') {
            assert_eq!(api::tool_category(name), category);
            assert_eq!(api::tool_tier(name), "catalog");
        }
    }
    assert_eq!(api::McpProfile::parse("core"), Some(api::McpProfile::Core));
    assert_eq!(api::McpProfile::parse("full"), Some(api::McpProfile::Full));
    assert_eq!(api::McpProfile::parse("other"), None);
}

#[test]
fn v48_tool_search_and_call_are_connected_without_double_journaling() {
    let project = Project::new();
    let root = project.root();

    let empty = api::execute(root, "pm_tool_search", json!({})).unwrap();
    assert_eq!(empty["total_tools"], 42);
    assert_eq!(empty["matched"], 42);
    assert_eq!(empty["names"].as_str().unwrap().split(' ').count(), 42);
    assert!(empty.get("tools").is_none());
    assert!(serde_json::to_vec(&empty).unwrap().len() <= 1500);

    let search = api::execute(root, "pm_tool_search", json!({"query":"task_finish"})).unwrap();
    assert_eq!(search["matched"], 1);
    assert_eq!(search["tools"][0]["name"], "task_finish");
    assert_eq!(search["tools"][0]["tier"], "catalog");
    assert!(search["tools"][0]["input_schema"]["properties"]["input"].is_object());

    let broad = api::execute(
        root,
        "pm_tool_search",
        json!({"query":"workbench","limit":5}),
    )
    .unwrap();
    assert!(broad["matched"].as_u64().unwrap() > 3);
    assert!(broad["tools"][0].get("input_schema").is_none());
    let explicit = api::execute(
        root,
        "pm_tool_search",
        json!({"query":"workbench","limit":1,"include_schema":true}),
    )
    .unwrap();
    assert!(explicit["tools"][0].get("input_schema").is_some());
    assert_eq!(
        api::execute(root, "pm_tool_search", json!({"category":"nope"}))
            .unwrap_err()
            .code,
        "INVALID_INPUT"
    );

    let invocation = || pm_studio::observability::Invocation {
        transport: "cli",
        client: None,
        request_id: None,
    };
    let result = pm_studio::observability::execute(
        root,
        "pm_tool_call",
        json!({"name":"task_list","arguments":{}}),
        invocation(),
    )
    .unwrap();
    assert!(result["tasks"].is_array());
    let log_path = root.join(".pm-studio/runtime/observability/events.jsonl");
    let lines = |path: &Path| -> Vec<Value> {
        fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    };
    let events = lines(&log_path);
    assert_eq!(
        events
            .iter()
            .filter(|event| event["tool"] == "task_list" && event["outcome"] == "success")
            .count(),
        1
    );
    assert!(events.iter().all(|event| event["tool"] != "pm_tool_call"));

    let recursion = pm_studio::observability::execute(
        root,
        "pm_tool_call",
        json!({"name":"pm_tool_call","arguments":{}}),
        invocation(),
    )
    .unwrap_err();
    assert_eq!(recursion.code, "INVALID_INPUT");
    let events = lines(&log_path);
    assert!(
        events
            .iter()
            .any(|event| event["tool"] == "pm_tool_call" && event["outcome"] == "error")
    );

    let contract = json!({"goal":"检查 trace 透传","interaction":"discuss","scope":"project","strategy":"model_first","artifacts":[],"acceptance":["确认范围"],"authorization_basis":"用户要求"});
    let revision = api::execute(root, "project_open", json!({})).unwrap()["revision"].clone();
    api::execute(
        root,
        "task_start",
        json!({"operation_id":"trace-start","expected_revision":revision,"input":{"id":"trace-task","contract":contract}}),
    )
    .unwrap();
    let traced = pm_studio::observability::execute(
        root,
        "pm_tool_call",
        json!({"name":"task_resume","arguments":{"id":"trace-task"},"_trace":{"task_id":"trace-task","run_id":"run-trace"}}),
        invocation(),
    )
    .unwrap();
    assert_eq!(traced["task"]["id"], "trace-task");
    let events = lines(&log_path);
    assert!(events.iter().any(|event| event["tool"] == "task_resume"
        && event["run_id"] == "run-trace"
        && event["outcome"] == "success"));
    assert!(
        events
            .iter()
            .filter(|event| event["outcome"] == "success")
            .all(|event| event["tool"] != "pm_tool_call")
    );
}

#[test]
fn v48_gate_mode_defaults_fast_and_switches_through_m1_transaction() {
    use pm_studio::workspace::{GateMode, ProjectConfig, Workspace};
    let project = Project::new();
    let root = project.root();
    let snapshot = api::execute(root, "project_open", json!({})).unwrap();
    assert_eq!(snapshot["config"]["gate_mode"], "fast");

    let mut old = snapshot["config"].clone();
    old.as_object_mut().unwrap().remove("gate_mode");
    let parsed: ProjectConfig = serde_json::from_value(old).unwrap();
    assert_eq!(parsed.gate_mode, GateMode::Fast);

    let before_revision = snapshot["revision"].as_str().unwrap().to_owned();
    let mut workspace = Workspace::open(root).unwrap();
    let strict = workspace.set_gate_mode(GateMode::Strict).unwrap();
    assert_eq!(strict.config.gate_mode, GateMode::Strict);
    assert_eq!(strict.config.id, "shop");
    assert_eq!(strict.config.data_root, "product/pm");
    assert!(strict.revision != before_revision);
    let persisted: Value =
        serde_json::from_slice(&fs::read(root.join(".pm-studio/project.json")).unwrap()).unwrap();
    assert_eq!(persisted["gate_mode"], "strict");
    drop(workspace);
    assert_eq!(
        api::execute(root, "project_open", json!({})).unwrap()["config"]["gate_mode"],
        "strict"
    );

    let output = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args([
            "--root",
            root.to_str().unwrap(),
            "studio-set-gate-mode",
            "--input",
            r#"{"gate_mode":"fast"}"#,
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let restored: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(restored["config"]["gate_mode"], "fast");
    assert_eq!(
        api::execute(root, "project_open", json!({})).unwrap()["config"]["gate_mode"],
        "fast"
    );
    let tools = api::tools().unwrap();
    assert!(
        !tools
            .iter()
            .any(|tool| tool.name.contains("gate_mode") || tool.name.contains("gate-mode"))
    );
    assert!(
        serde_json::from_value::<pm_studio::workspace::GateModeInput>(
            json!({"gate_mode":"strict","unknown":1})
        )
        .is_err()
    );

    // 回到同一修订后再切一次（来回切换）不能复用旧 operation_id 的旧回执而静默不落盘。
    let mut workspace = Workspace::open(root).unwrap();
    let again = workspace.set_gate_mode(GateMode::Strict).unwrap();
    assert_eq!(again.config.gate_mode, GateMode::Strict);
    drop(workspace);
    let persisted_again: Value =
        serde_json::from_slice(&fs::read(root.join(".pm-studio/project.json")).unwrap()).unwrap();
    assert_eq!(persisted_again["gate_mode"], "strict");
}
