pub(crate) use pm_studio::{api, contracts::digest, workspace::Workspace};
pub(crate) use serde_json::{Value, json};
pub(crate) use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};
pub(crate) use tempfile::TempDir;

pub(crate) struct Project {
    pub(crate) directory: TempDir,
    pub(crate) operation: usize,
}

impl Project {
    fn new() -> Self {
        Self::with_mode("project")
    }
    fn with_mode(mode: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        api::execute(directory.path(), "project_open", json!({"initialize":{"schema_version":1,"id":"shop","name":"商城","mode":mode,"data_root":"product/pm","personal_roots":[]}})).unwrap();
        Self {
            directory,
            operation: 0,
        }
    }
    fn root(&self) -> &Path {
        self.directory.path()
    }
    fn call(&self, name: &str, args: Value) -> Value {
        api::execute(self.root(), name, args).unwrap()
    }
    fn revision(&self) -> String {
        self.call("project_open", json!({}))["revision"]
            .as_str()
            .unwrap()
            .into()
    }
    fn write(&mut self, name: &str, mut input: Value) -> Value {
        if name == "artifact_register" {
            if input["kind"] == "document" && input.get("verification_cases").is_none() {
                // 固定输入回归只核对文档全文；产品验收测试另行提供业务用例。
                let text =
                    fs::read_to_string(self.root().join(input["path"].as_str().unwrap())).unwrap();
                input["verification_cases"] = json!([{"id":"document-text","check":"business_review","procedure":"读取文档，核对本用例明确给定的完整规则","expected":text,"covers":["acceptance:明确退货规则"]}]);
            }
            for case in input["verification_cases"].as_array_mut().unwrap() {
                if case.get("assertions").is_none() {
                    case["assertions"] = json!([{"id":"value","pointer":"/value","operator":"equal","operand":{"kind":"literal","value":case["expected"]}}]);
                    case["expected"] = json!({"value":true});
                }
            }
            if input["kind"] != "implementation" && input.get("business_rules").is_none() {
                let check = if input["kind"] == "prototype" {
                    "browser_interaction"
                } else {
                    "business_review"
                };
                let case = input["verification_cases"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|case| case["check"] == check)
                    .unwrap();
                case["covers"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!("rule:fixture"));
                let id = case["id"].clone();
                input["business_rules"] = json!([{"id":"fixture","source_refs":[input["inputs"][0]],"decision":"固定协议夹具值，真实业务回归另行测试","status":"decided","actor":"测试观察者","precondition":"固定输入已准备","effect":"读到指定值","failure":"值不符则拒绝","success_case":id,"failure_case":null,"no_failure_reason":"仅校验本用例固定读值；门禁失败路径由独立测试覆盖"}]);
            }
            if input["kind"] != "implementation" && input.get("rule_contract").is_none() {
                let path = format!(
                    "product/pm/artifacts/{}-rules.json",
                    input["id"].as_str().unwrap()
                );
                let mut rules = input["business_rules"].clone();
                for rule in rules.as_array_mut().unwrap() {
                    for field in ["success_case", "failure_case", "no_failure_reason"] {
                        rule.as_object_mut().unwrap().remove(field);
                    }
                }
                fs::write(self.root().join(&path), serde_json::to_vec(&rules).unwrap()).unwrap();
                input["rule_contract"] = json!(path);
            }
            let mut ids = input["inputs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|id| id.as_str().unwrap().to_owned())
                .collect::<Vec<_>>();
            let mut digests = serde_json::Map::new();
            while let Some(id) = ids.pop() {
                if digests.contains_key(&id) {
                    continue;
                }
                let record = self.call("context_read", json!({"id":id}));
                digests.insert(id, record["digest"].clone());
                ids.extend(
                    record["record"]["source_refs"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|id| id.as_str().unwrap().to_owned()),
                );
            }
            input["input_digests"] = Value::Object(digests);
        }
        self.operation += 1;
        self.call(name, json!({"operation_id":format!("op-{}",self.operation),"expected_revision":self.revision(),"input":input}))
    }
    fn changes(&mut self, records: Vec<Value>, artifacts: Vec<Value>) {
        self.operation += 1;
        let id = format!("preview-{}", self.operation);
        self.call("changes_prepare", json!({"operation_id":id,"expected_revision":self.revision(),"reason":"测试要求的资料与产物","records":records,"artifacts":artifacts}));
        self.write("changes_apply", json!({"id":id}));
    }
    fn task(&self) -> Value {
        self.call("task_resume", json!({"id":"task"}))["task"].clone()
    }
    fn checkpoint(&mut self, stage: &str, result: Value) {
        self.write("task_checkpoint", json!({"id":"task","task_revision":self.task()["revision"],"stage":stage,"result":result}));
    }
    fn report(&self, id: &str, check: &str, status: &str, values: Vec<(&str, Value)>) -> Value {
        let state = self.call("artifact_status", json!({"id":id,"verbose":true}));
        let report_path = format!("product/pm/artifacts/{id}-{check}.json");
        let results = values.into_iter().enumerate().map(|(index, (case_id, raw))| {
            let log_path = if index == 0 { format!("product/pm/artifacts/{id}-{check}.log") } else { format!("product/pm/artifacts/{id}-{check}-{index}.log") };
            let mut observations = if raw.is_null() { Value::Null } else { json!({"value":raw}) };
            if !observations.is_null() && check == "browser_interaction" {
                observations = json!({"sample":{"text":observations["value"]},"_execution":state["manifest"]["verification_cases"].as_array().unwrap().iter().find(|case|case["id"]==case_id).map(|case|case["steps"].clone()).unwrap_or(json!([]))});
            }
            if !observations.is_null() && check == "business_review" {
                let document = state["manifest"]["path"].as_str().unwrap();
                observations["citations"] = json!([{"path":document,"quote":fs::read_to_string(self.root().join(document)).unwrap()}]);
                observations["rationale"] = json!("协议夹具：核对固定输入全文；不证明真实模型的业务审阅能力");
            }
            let mut attachments = Vec::new();
            if matches!(check, "layout" | "visual") && !observations.is_null() {
                let mut layout = Vec::new();
                let mut reviews = Vec::new();
                for (page_index, page) in state["manifest"]["prototype_plan"]["pages"].as_array().unwrap().iter().enumerate() {
                    for viewport in state["manifest"]["prototype_plan"]["viewports"].as_array().unwrap() {
                        let width = viewport["width"].as_u64().unwrap() as u32;
                        let height = viewport["height"].as_u64().unwrap() as u32;
                        let write_png = |file: String, page_byte: u8, state_byte: u8| {
                            // 有效的单色 PNG 只用于验证证据协议，真实截图由浏览器回归覆盖。
                            let mut encoder = png::Encoder::new(fs::File::create(self.root().join(&file)).unwrap(), width, height);
                            encoder.set_depth(png::BitDepth::One);
                            let mut writer = encoder.write_header().unwrap();
                            let mut pixels = vec![0; (width.div_ceil(8) * height) as usize];
                            if !pixels.is_empty() { pixels[0] = page_byte; }
                            if pixels.len() > 1 { pixels[1] = state_byte; }
                            writer.write_image_data(&pixels).unwrap();
                            writer.finish().unwrap();
                        };
                        if check == "layout" {
                            let screenshot = format!("product/pm/artifacts/fixture-{}-{}.png", page["id"].as_str().unwrap(), viewport["id"].as_str().unwrap());
                            write_png(screenshot.clone(), (page_index + 1) as u8, (page_index >> 8) as u8);
                            attachments.push(screenshot.clone());
                            layout.push(json!({"page":page["id"],"viewport":viewport["id"],"width":viewport["width"],"height":viewport["height"],"document_width":viewport["width"],"screenshot":screenshot}));
                        } else {
                            for (state_index, page_state) in page["states"].as_array().unwrap().iter().enumerate() {
                                let screenshot = format!("product/pm/artifacts/fixture-{}-s{}-{}.png", page["id"].as_str().unwrap(), state_index, viewport["id"].as_str().unwrap());
                                write_png(screenshot.clone(), (page_index + 1) as u8, (state_index + 1) as u8);
                                attachments.push(screenshot.clone());
                                reviews.push(json!({"page":page["id"],"state":page_state,"viewport":viewport["id"],"screenshot":screenshot,"design_ref":state["manifest"]["prototype_plan"]["design_refs"][0],"observation":format!("协议夹具第 {page_index}-{state_index} 条：分区排布、信息密度与主操作可见性各不相同，需逐屏审阅"),"blockers":[]}));
                            }
                        }
                    }
                }
                if check == "layout" {
                    observations["layout"] = json!(layout);
                } else {
                    observations["visual_reviews"] = json!(reviews);
                }
            }
            let actual = state["manifest"]["verification_cases"].as_array().unwrap().iter().find(|case| case["id"] == case_id).map(|case| {
                if observations.is_null() { Value::Null } else { pm_studio::delivery::verification::evaluate_assertions(&serde_json::from_value(case.clone()).unwrap(), &observations) }
            }).unwrap_or(json!({}));
            fs::write(self.root().join(&log_path), serde_json::to_vec(&json!({"schema_version":1,"target_digest":state["manifest"]["artifact_digest"],"verification_digest":state["manifest"]["verification_digest"],"executor":"fixture-observer","case_id":case_id,"observations":observations,"errors":[],"attachments":attachments})).unwrap()).unwrap();
            json!({"case_id":case_id,"actual":actual,"evidence":[log_path]})
        }).collect::<Vec<_>>();
        fs::write(self.root().join(&report_path), serde_json::to_vec(&json!({"schema_version":2,"target_digest":state["manifest"]["artifact_digest"],"verification_digest":state["manifest"]["verification_digest"],"executor":"fixture-observer","check":check,"results":results})).unwrap()).unwrap();
        json!({"target_digest":state["manifest"]["artifact_digest"],"executor":"fixture-observer","check":check,"status":status,"evidence":[report_path],"limitations":["仅用于门禁协议回归，不代表真实浏览器执行"]})
    }
    fn review_document(&mut self, id: &str) {
        let state = self.call("artifact_status", json!({"id":id}));
        let actual = fs::read_to_string(
            self.root()
                .join(state["manifest"]["path"].as_str().unwrap()),
        )
        .unwrap();
        let report = self.report(
            id,
            "business_review",
            "passed",
            vec![("document-text", json!(actual))],
        );
        self.write("artifact_check", json!({"id":id,"reports":[report]}));
    }
}

fn source(id: &str, kind: &str, body: &str) -> Value {
    json!({"schema_version":1,"id":id,"title":body,"kind":"source","status":"proposed","source_refs":[],"relations":[],"rationale":"","revisit_when":null,"source":{"kind":kind,"locator":format!("session/{id}"),"captured_at":"2026-12-03","published_at":null,"access_status":"obtained"},"body":body})
}

fn decision(id: &str, supersedes: Option<&str>) -> Value {
    json!({"schema_version":1,"id":id,"title":"退货期限","kind":"decision","status":"accepted","source_refs":["user"],"relations":supersedes.map(|id|vec![json!({"kind":"supersedes","target":id})]).unwrap_or_default(),"rationale":"用户明确要求","revisit_when":null,"source":null,"body":format!("商城退货规则 {id}")})
}

fn contract(interaction: &str, scope: &str, strategy: &str) -> Value {
    json!({"goal":"商城退货规则","interaction":interaction,"scope":scope,"strategy":strategy,"artifacts":if interaction=="deliver"{vec!["spec"]}else{vec![]},"acceptance":["明确退货规则"],"authorization_basis":"用户请求","context_refs":["user"]})
}

fn result() -> Value {
    json!({"summary":"完成该阶段业务分析","source_refs":["model"],"evidence":[],"unresolved":[]})
}

fn assessment() -> Value {
    json!({"questions":["退货期限如何确定"],"domain_model":"用户、商品、订单、支付、履约和售后","model_sources":["model"],"external_sources":[],"options":["7 天","15 天"],"recommendation":"按本项目要求采用 15 天","conflicts":[],"search_limitations":["本用例只核对用户已给定规则"],"research":{"mode":"bounded_change","rationale":"仅核对用户给定的退货期限，没有新产品或外部事实判断","basis_refs":["user"],"comparisons":[]}})
}

// 小型固定页面用于验证登记/摘要协议，浏览器效果不由此夹具证明。
fn plan_fixture(register: &mut Value) {
    let plan = &mut register["prototype_plan"];
    plan["design_refs"] = json!(["user"]);
    plan["state_model"] = json!("固定样例商品；各页使用同一商品 ID 与购物车状态");
    let mut steps = Vec::new();
    let mut covers = Vec::new();
    for page in plan["pages"].as_array_mut().unwrap() {
        page["audience"] = json!("买家");
        page["layout"] = json!("按用户指定的简洁商城布局");
        covers.push(format!("page:{}", page["id"].as_str().unwrap()));
        for action in page["actions"].as_array().unwrap() {
            for state in page["states"].as_array().unwrap() {
                steps.push(json!({"page":page["id"],"action":action,"state":state}));
            }
        }
    }
    plan["journeys"] = json!([{"id":"purchase","actor":"买家","object":"cup-1","precondition":"商品有库存，购物车为空","steps":steps,"outcome":"购买状态在各页保持一致"}]);
    let page = plan["pages"][0]["id"].clone();
    register["verification_cases"] = json!(["browser_interaction","accessibility","business_content","visual","layout"].into_iter().map(|check| json!({"id":check,"check":check,"procedure":"此固定夹具验证结构化结果绑定；真实浏览器另行验证","expected":{"value":true},"assertions":[{"id":"value","pointer":if check=="browser_interaction" {"/sample/text"} else {"/value"},"operator":"equal","operand":{"kind":"literal","value":"fixture-observed"}}],"steps":if check=="browser_interaction" {json!([{"action":"open","page":page},{"action":"observe","id":"sample","selector":"body","storage_key":null}])} else {json!([])},"covers":if check=="browser_interaction" {vec!["journey:purchase".into()]} else {covers.clone()}})).collect::<Vec<_>>());
}

fn v51_decision_card_record(id: &str, level: &str) -> Value {
    let mut record = source(id, "model_inference", "决策卡正文（自动化测试）");
    record["title"] = json!("决策卡");
    record["template"] = json!("decision-card");
    record["rationale"] = json!("决策卡说明");
    record["decision_card"] = match level {
        "L1" => json!({
            "level": "L1", "question": "筛选条放上面还是下面？",
            "options": [{"id": "A", "label": "放上面"}], "recommended": "A",
            "rationale": "在顶部更容易发现且随时可改。", "proceeded_with": "A",
            "blocking": false, "status": "logged"
        }),
        "L2" => json!({
            "level": "L2", "question": "跨月订单的账单归期按哪一天算？",
            "options": [{"id": "A", "label": "按支付成功日"}, {"id": "B", "label": "按订单创建日"}],
            "recommended": "A", "rationale": "与财务对账口径一致。",
            "impact_scope": {"pages": ["orders"], "rules": ["R12"]},
            "proceeded_with": "A", "blocking": false, "status": "open"
        }),
        _ => json!({
            "level": "L3", "question": "是否做小程序？",
            "options": [{"id": "A", "label": "做"}, {"id": "B", "label": "不做"}],
            "recommended": "A", "rationale": "方向与成本很高，不能替用户猜。",
            "blocking": true, "status": "open"
        }),
    };
    record
}

fn v52_05c_run_report(run_id: &str, task_id: &str, conclusion: &str) -> String {
    format!(
        "---\ndoc_type: run-report\ntemplate: run-report\nrun_id: {run_id}\ntask_id: {task_id}\nstatus: 待评审\n---\n# 交付报告\n\n## 本轮结论\n{conclusion}\n\n## 交付物清单\n- 首页\n\n## 待你拍板\n- 无阻塞决策；后续按已确认范围推进\n\n## 不确定清单\n- 来源类型：user_statement；目前无未核实缺口\n\n## 评审结论\n待评审\n\n## 自检结果\n- 通过\n"
    )
}

fn v52_05c_finish_gate_code(root: &Path, task: &pm_studio::workflow::Task) -> Option<String> {
    let ws = Workspace::open(root).unwrap();
    pm_studio::workflow_autopilot::finish_gates(&ws, task)
        .err()
        .map(|e| e.code.to_string())
}

pub(crate) fn rerun_with_review_receipts_in(module: &str, test_name: &str) -> bool {
    let qualified = match module.split_once("::") {
        Some((_, rest)) if !rest.is_empty() => format!("{rest}::{test_name}"),
        _ => test_name.to_owned(),
    };
    if std::env::var("PM_STUDIO_RECEIPT_FIXTURE").as_deref() == Ok(qualified.as_str()) {
        let receipts = std::env::var("PM_STUDIO_REVIEW_RECEIPTS")
            .expect("评审回执夹具必须在子进程的项目外目录运行");
        fs::write(Path::new(&receipts).join(".child_ran"), b"1").unwrap();
        return false;
    }
    let receipts = tempfile::tempdir().unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &qualified, "--nocapture"])
        .env("PM_STUDIO_RECEIPT_FIXTURE", &qualified)
        .env(
            "PM_STUDIO_HOME",
            receipts.path().canonicalize().unwrap().join("home"),
        )
        .env("PM_STUDIO_REVIEW_RECEIPTS", receipts.path())
        .status()
        .unwrap();
    assert!(status.success(), "隔离回执子进程测试失败：{qualified}");
    assert!(
        receipts.path().join(".child_ran").is_file(),
        "隔离回执子进程未命中目标测试：{qualified}"
    );
    true
}

#[macro_export]
macro_rules! rerun_with_review_receipts {
    ($test_name:expr $(,)?) => {
        $crate::rerun_with_review_receipts_in(module_path!(), $test_name)
    };
}

fn v52_06_review_launch(
    report: &str,
    task_id: &str,
    run_id: &str,
    launch_id: &str,
    round: u32,
    reviewed_revision: &str,
    revision_after: &str,
) {
    let receipts = std::env::var("PM_STUDIO_REVIEW_RECEIPTS")
        .expect("评审回执夹具必须在子进程的项目外目录运行");
    fs::write(
        Path::new(&receipts).join(format!("{launch_id}.json")),
        json!({
            "kind": "review-launch-receipt", "schema_version": 1, "launch_id": launch_id,
            "role": "reviewer", "status": "succeeded", "scope_violation": false,
            "report_committed": true, "delivery_status": "review_recorded",
            "task_id": task_id, "run_id": run_id, "round": round,
            "reviewed_revision": reviewed_revision, "revision_before": reviewed_revision,
            "report_digest":pm_studio::contracts::digest(report.as_bytes()), "revision_after": revision_after, "declared_model": "independent-reviewer"
        })
        .to_string(),
    )
    .unwrap();
}

fn v52_06_review(task_id: &str, run_id: &str, revision: &str, round: u32, issue: &str) -> String {
    format!(
        "---\ndoc_type: review-report\ntemplate: review-report\ntask_id: {task_id}\nrun_id: {run_id}\nround: {round}\nreviewer: test-reviewer\nreviewed_revision: {revision}\nbefore_revision: {revision}\nafter_revision: {revision}\nisolation_evidence: launch:launch-r6\n---\n# 独立评审报告\n\n## 评审范围与版本\n- 已审来源与业务版本：{run_id} 第 1 版\n\n## 关键预期与反例\n- 重复撤销只退一次\n\n## 问题\n{issue}\n\n## 已审范围、限制与结果\n- 已审订单页，无其他限制\n"
    )
}

#[path = "studio/adoption_ingest_and_signoff.rs"]
mod adoption_ingest_and_signoff;
#[path = "studio/autopilot_review_and_provenance.rs"]
mod autopilot_review_and_provenance;
#[path = "studio/delivery_and_verification.rs"]
mod delivery_and_verification;
#[path = "studio/gates_impact_and_mcp_catalog.rs"]
mod gates_impact_and_mcp_catalog;
#[path = "studio/package_methods_and_canvas.rs"]
mod package_methods_and_canvas;
#[path = "studio/remediation_and_workbench_refresh.rs"]
mod remediation_and_workbench_refresh;
#[path = "studio/research_and_prototype_plan.rs"]
mod research_and_prototype_plan;
#[path = "studio/schema_summary_and_decisions.rs"]
mod schema_summary_and_decisions;
#[path = "studio/workflow_workspace_and_v1.rs"]
mod workflow_workspace_and_v1;
