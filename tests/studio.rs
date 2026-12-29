use pm_studio::{api, contracts::digest, workspace::Workspace};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};
use tempfile::TempDir;

struct Project {
    directory: TempDir,
    operation: usize,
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
    if rerun_with_review_receipts(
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
    if rerun_with_review_receipts(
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
        let runtime_directory = ["src/", "methods/", "adapters/", ".agents/skills/pm-studio/"]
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
    let canvas: Value = serde_json::from_str(include_str!("../src/canvas/manifest.json")).unwrap();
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
        include_str!("../.agents/skills/pm-studio/references/canvas.md")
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
        include_str!("../.agents/skills/pm-studio/references/design-reuse.md")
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

fn v481_collect_dangling_refs(value: &Value, defs: &Value, missing: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(reference) = map.get("$ref").and_then(Value::as_str)
                && let Some(key) = reference.strip_prefix("#/$defs/")
                && defs.get(key).is_none()
            {
                missing.push(reference.to_owned());
            }
            for child in map.values() {
                v481_collect_dangling_refs(child, defs, missing);
            }
        }
        Value::Array(items) => {
            for item in items {
                v481_collect_dangling_refs(item, defs, missing);
            }
        }
        _ => {}
    }
}

#[test]
fn v481_schema_health_is_zero_dangling_zero_enum_damage_and_within_budget() {
    let all = api::tools().unwrap();
    assert_eq!(all.len(), 42);
    let core = api::mcp_tools(api::McpProfile::Core).unwrap();
    assert_eq!(core.len(), 10);
    let all_bytes = serde_json::to_string(&all).unwrap().len();
    let core_bytes = serde_json::to_string(&core).unwrap().len();
    assert!(core_bytes <= 7_500, "core compact JSON {core_bytes}");
    assert!(all_bytes <= 34_000, "full compact JSON {all_bytes}");
    for tools in [&all, &core] {
        for tool in tools {
            let schema = Value::Object(tool.input_schema.as_ref().clone());
            let null = Value::Null;
            let defs = schema.get("$defs").unwrap_or(&null);
            let mut missing = Vec::new();
            v481_collect_dangling_refs(&schema, defs, &mut missing);
            assert!(
                missing.is_empty(),
                "{} has dangling refs: {missing:?}",
                tool.name
            );
        }
    }
    let schema = |name: &str| -> Value {
        Value::Object(
            all.iter()
                .find(|tool| tool.name.as_ref() == name)
                .unwrap()
                .input_schema
                .as_ref()
                .clone(),
        )
    };
    assert_eq!(
        schema("design_generation")["properties"]["phase"]["enum"],
        json!(["begin", "update", "end", "cancel"])
    );
    assert_eq!(
        schema("design_generation")["properties"]["action"]["anyOf"][0]["enum"],
        json!([
            "navigate",
            "inspect",
            "create",
            "edit_text",
            "edit_style",
            "layout",
            "delete",
            "update"
        ])
    );
    assert_eq!(
        schema("artifact_register")["properties"]["input"]["properties"]["kind"]["anyOf"][0]["enum"],
        json!(["document", "prototype", "implementation"])
    );
    assert_eq!(
        schema("change_impact")["$defs"]["ChangeKind"]["enum"],
        json!(["ui_only", "interaction", "logic_data", "new_feature"])
    );
    assert_eq!(
        schema("task_checkpoint")["properties"]["input"]["properties"]["stage"]["enum"],
        json!([
            "context",
            "knowledge",
            "synthesis",
            "delivery",
            "validation",
            "finish"
        ])
    );
    for (name, field, expected) in [
        (
            "doc_read",
            "mode",
            json!([
                "outline", "section", "slice", "features", "flows", "contract", "comments",
                "history"
            ]),
        ),
        (
            "doc_edit",
            "action",
            json!([
                "replace_section",
                "insert_section",
                "delete_section",
                "upsert_rule",
                "edit_table_cell",
                "upsert_table_row",
                "delete_table_row",
                "set_lock",
                "comment_add",
                "comment_resolve",
                "comment_delete",
                "batch",
                "undo",
                "redo",
                "undo_group",
                "accept_group",
                "compile_contract"
            ]),
        ),
        (
            "workbench_requests",
            "action",
            json!([
                "list",
                "create",
                "claim",
                "renew",
                "release",
                "force_release",
                "complete",
                "reject",
                "cancel"
            ]),
        ),
        (
            "workbench_requests",
            "kind",
            json!(["workbench", "project", "doc", "canvas"]),
        ),
        (
            "workbench_requests",
            "scope",
            json!(["project", "personal", "all"]),
        ),
        (
            "workbench_requests",
            "status",
            json!(["pending", "claimed", "done", "rejected", "cancelled"]),
        ),
        ("design_edit", "scope", json!(["global", "file"])),
        (
            "pm_tool_search",
            "category",
            json!([
                "all",
                "core",
                "delivery",
                "knowledge",
                "design",
                "workbench"
            ]),
        ),
    ] {
        assert_eq!(
            schema(name)["properties"][field]["enum"],
            expected,
            "{name}.{field}"
        );
    }
    let change = &schema("design_edit")["properties"]["change"];
    assert_eq!(change["type"], "object");
    assert_eq!(change["required"], json!(["action"]));
    assert_eq!(
        change["properties"]["action"]["enum"]
            .as_array()
            .unwrap()
            .len(),
        27
    );
    assert!(change.get("additionalProperties").is_none());
    assert!(
        change["properties"]["action"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "edit")
    );
    let edit = schema("design_edit");
    assert_eq!(edit["properties"]["schema_version"]["default"], 1);
    assert!(
        !edit["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "schema_version")
    );
}

#[test]
fn v481_tool_search_names_returns_full_schema_and_all_examples_deserialize() {
    let project = Project::new();
    let names = [
        "design_edit",
        "doc_edit",
        "design_generation",
        "workbench_requests",
        "change_impact",
        "task_start",
        "task_checkpoint",
        "artifact_register",
        "artifact_check",
        "changes_prepare",
        "doc_read",
    ];
    let result = api::execute(
        project.root(),
        "pm_tool_search",
        json!({"names": names, "include_schema": true}),
    )
    .unwrap();
    assert_eq!(result["matched"], names.len());
    let tools = result["tools"].as_array().unwrap();
    assert_eq!(tools.len(), names.len());
    for name in names {
        let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
        assert!(
            tool["input_schema"].is_object(),
            "missing full schema for {name}"
        );
        let examples = tool["examples"].as_array().unwrap();
        assert!(!examples.is_empty() && examples.len() <= 4);
        for example in examples {
            let parsed = serde_json::from_value::<api::Request>(json!({
                "tool": name,
                "arguments": example
            }))
            .unwrap_or_else(|error| {
                panic!("{name} example does not deserialize: {error}: {example}")
            });
            if name == "design_edit" {
                let request = match parsed {
                    api::Request::DesignEdit(input) => input,
                    _ => unreachable!(),
                };
                let action = request.change["action"].as_str().unwrap();
                assert!(
                    [
                        "edit",
                        "insert",
                        "delete",
                        "duplicate",
                        "override",
                        "deleteOverride",
                        "color",
                        "editToken",
                        "editRule",
                        "deleteRule",
                        "syncComponent",
                        "reorder",
                        "reparent",
                        "group",
                        "ungroup",
                        "addBoard",
                        "updateBoard",
                        "deleteBoard",
                        "batch",
                        "layout",
                        "reset",
                        "undo",
                        "redo",
                        "undoGroup",
                        "restore",
                        "note",
                        "resolve"
                    ]
                    .contains(&action)
                );
            }
        }
    }
    let task_checkpoint = api::tool_full_schema("task_checkpoint").unwrap();
    assert_eq!(
        task_checkpoint["properties"]["input"]["properties"]["stage"]["enum"],
        json!([
            "context",
            "knowledge",
            "synthesis",
            "delivery",
            "validation",
            "finish"
        ])
    );
    let artifact = api::tool_full_schema("artifact_register").unwrap();
    let cases = &artifact["properties"]["input"]["properties"]["verification_cases"]["items"];
    assert!(
        cases["properties"]["id"].is_object(),
        "verification_cases.items lost its fields"
    );
    assert!(
        artifact["properties"]["input"]["properties"]["business_rules"]["items"]["properties"]
            .is_object()
    );
    assert!(
        artifact["properties"]["input"]["properties"]
            .get("upsert_verification_cases")
            .is_some()
    );
    assert!(
        artifact["properties"]["input"]["properties"]
            .get("remove_verification_case_ids")
            .is_some()
    );
    assert_eq!(api::tool_examples("task_start").len(), 1);
    assert_eq!(
        api::tool_examples("method_search")[0]["include_steps"],
        true
    );
    let mut all_examples = 0;
    for tool in &api::tools().unwrap() {
        let examples = api::tool_examples(tool.name.as_ref());
        if !examples.is_empty() {
            all_examples += examples.len();
            for example in &examples {
                serde_json::from_value::<api::Request>(
                    json!({"tool":tool.name.as_ref(),"arguments":example}),
                )
                .unwrap_or_else(|error| panic!("{} example failed: {error}", tool.name));
            }
            assert!(
                [
                    "design_edit",
                    "doc_edit",
                    "design_generation",
                    "workbench_requests",
                    "change_impact",
                    "task_start",
                    "task_checkpoint",
                    "artifact_register",
                    "artifact_check",
                    "changes_prepare",
                    "doc_read",
                    "workbench_todo",
                    "workbench_inbox",
                    "v1_import",
                    "workbench_plugin_manage",
                    "workbench_plugin_use",
                    "project_adopt_scan",
                    "method_search",
                    "context_search",
                    "context_read",
                    "task_resume",
                    "human_review",
                    "task_list"
                ]
                .contains(&tool.name.as_ref())
            );
        }
    }
    assert!(all_examples >= 10);
    assert_eq!(
        api::execute(
            project.root(),
            "pm_tool_search",
            json!({"names": vec!["x"; 13]})
        )
        .unwrap_err()
        .code,
        "INVALID_INPUT"
    );
}

#[test]
fn v481_errors_guide_one_step_and_design_edit_schema_version_defaults_to_one() {
    let project = Project::new();
    let root = project.root();
    fs::create_dir(root.join("demo")).unwrap();
    let html = "<!doctype html><html><body><h1 id=\"hero\">初始标题</h1></body></html>";
    fs::write(root.join("demo/index.html"), html).unwrap();
    let read = project.call(
        "design_read",
        json!({"directory":"demo","file":"index.html"}),
    );
    let edited = api::execute(
        root,
        "design_edit",
        json!({
            "directory":"demo",
            "revision":read["revision"],
            "fingerprint":read["fingerprint"],
            "change":{"action":"edit","file":"index.html","selector":"#hero","text":"新标题","hash":read["hash"]}
        }),
    )
    .unwrap();
    assert!(edited["hashes"]["index.html"].is_string());
    assert!(
        fs::read_to_string(root.join("demo/index.html"))
            .unwrap()
            .contains("新标题")
    );
    let read2 = project.call(
        "design_read",
        json!({"directory":"demo","file":"index.html"}),
    );
    let invalid = api::execute(
        root,
        "design_edit",
        json!({
            "directory":"demo","scope":"file","file_hashes":{"index.html":read2["hash"]},
            "change":{"action":"definitely-not-a-canvas-action"}
        }),
    )
    .unwrap_err();
    assert_eq!(invalid.code, "INVALID_INPUT");
    assert!(invalid.message.contains("change.action"));
    assert!(
        invalid
            .next_action
            .contains("pm_tool_search(names:[\"design_edit\"], include_schema:true)")
    );
    let invalid_shape = api::execute(
        root,
        "design_edit",
        json!({"directory":"demo","scope":"file","file_hashes":{"index.html":read2["hash"]},"change":"not-an-object"}),
    )
    .unwrap_err();
    assert_eq!(invalid_shape.code, "INVALID_INPUT");

    fs::write(root.join("product/pm/artifacts/doc.md"), "# 文档\n\n正文\n").unwrap();
    let bad_action = api::execute(
        root,
        "doc_edit",
        json!({"path":"product/pm/artifacts/doc.md","action":"not-a-doc-action"}),
    )
    .unwrap_err();
    assert_eq!(bad_action.code, "INVALID_INPUT");
    for action in [
        "replace_section",
        "delete_section",
        "upsert_rule",
        "edit_table_cell",
        "comment_add",
        "undo_group",
        "accept_group",
    ] {
        assert!(
            bad_action.next_action.contains(action),
            "{}",
            bad_action.next_action
        );
    }
    assert!(
        bad_action
            .next_action
            .contains("pm_tool_search(names:[\"doc_edit\"]")
    );
    let serde_error =
        api::execute(root, "doc_read", json!({"path":"x.md","unexpected":1})).unwrap_err();
    assert_eq!(serde_error.code, "INVALID_INPUT");
    assert!(
        serde_error
            .next_action
            .contains("pm_tool_search(names:[\"doc_read\"], include_schema:true)")
    );
}

#[test]
fn v481_project_open_summary_is_compact_readonly_and_scans_docs_prototypes_requests_tasks() {
    let mut project = Project::new();
    let root = project.root();
    fs::create_dir_all(root.join("product/pm/artifacts/proto")).unwrap();
    fs::create_dir_all(root.join("product/pm/artifacts/.evidence")).unwrap();
    fs::write(root.join("product/pm/artifacts/a.md"), "# A\n").unwrap();
    fs::write(
        root.join("product/pm/artifacts/.evidence/hidden.md"),
        "# hidden\n",
    )
    .unwrap();
    fs::write(
        root.join("product/pm/artifacts/proto/index.html"),
        "<h1>原型</h1>",
    )
    .unwrap();
    fs::write(root.join("product/pm/artifacts/proto/canvas.json"), "{}").unwrap();
    project.call(
        "workbench_requests",
        json!({"action":"create","prompt":"请评审"}),
    );
    let mut contract = contract("discuss", "project", "model_first");
    contract["context_refs"] = json!([]);
    project.write(
        "task_start",
        json!({"id":"task-summary","contract":contract}),
    );
    let snapshot = project.call("project_open", json!({}));
    assert!(
        snapshot["config"].is_object()
            && snapshot["root"].is_string()
            && snapshot["revision"].is_string()
    );
    let summary = &snapshot["summary"];
    assert_eq!(summary["docs"], json!(["product/pm/artifacts/a.md"]));
    assert_eq!(
        summary["prototype_dirs"],
        json!(["product/pm/artifacts/proto"])
    );
    assert_eq!(summary["pending_requests"], 1);
    assert_eq!(summary["active_tasks"][0]["id"], "task-summary");
    assert_eq!(summary["active_tasks"][0]["stage"], "knowledge");
    assert_eq!(summary["active_tasks"][0]["change_tier"], "full_delivery");
    assert!(serde_json::to_vec(summary).unwrap().len() < 400);
    assert_eq!(project.revision(), snapshot["revision"].as_str().unwrap());
}

#[test]
fn v481_changes_prepare_auto_apply_is_one_step_and_default_stays_two_step() {
    let project = Project::new();
    let root = project.root();
    let applied = api::execute(
        root,
        "changes_prepare",
        json!({
            "operation_id":"auto-apply",
            "expected_revision":project.revision(),
            "reason":"直接写入知识产物",
            "records":[],
            "artifacts":[{"path":"product/pm/artifacts/auto.md","content":"# Auto\n"}],
            "auto_apply":true
        }),
    )
    .unwrap();
    assert_eq!(applied["applied"], true);
    assert!(applied["receipt"].is_object());
    assert_eq!(applied["revision"], project.revision());
    assert!(root.join("product/pm/artifacts/auto.md").is_file());
    assert!(!root.join(".pm-studio/prepared/auto-apply.json").exists());
    let prepared = api::execute(
        root,
        "changes_prepare",
        json!({
            "operation_id":"manual-2-step",
            "expected_revision":project.revision(),
            "reason":"预览后提交",
            "records":[],
            "artifacts":[{"path":"product/pm/artifacts/manual.md","content":"# Manual\n"}]
        }),
    )
    .unwrap();
    assert!(prepared.get("applied").is_none());
    assert!(!root.join("product/pm/artifacts/manual.md").exists());
    assert!(
        root.join(".pm-studio/prepared/manual-2-step.json")
            .is_file()
    );
    let done = api::execute(
        root,
        "changes_apply",
        json!({"operation_id":"manual-apply","expected_revision":project.revision(),"input":{"id":"manual-2-step"}}),
    )
    .unwrap();
    assert!(done["revision"].is_string());
    assert!(root.join("product/pm/artifacts/manual.md").is_file());
}

#[test]
fn v481_method_read_outline_section_truncates_big_reference_without_changing_digest() {
    let project = Project::new();
    let root = project.root();
    let outline = api::execute(
        root,
        "method_read",
        json!({"id":"prototype-plan","reference":"prototype-templates.md","mode":"outline"}),
    )
    .unwrap();
    assert!(outline["content"].is_null());
    assert!(serde_json::to_string(&outline).unwrap().len() < 1_500);
    assert_eq!(outline["outline_total"], 81);
    let outline2 = outline["outline"].as_array().unwrap();
    assert!(
        outline2
            .iter()
            .any(|entry| entry[1] == "零、Pencil MCP Manifest 模板")
    );
    let section = api::execute(
        root,
        "method_read",
        json!({"id":"prototype-plan","reference":"prototype-templates.md","mode":"section","heading":"零、Pencil MCP Manifest 模板"}),
    )
    .unwrap();
    assert!(
        section["content"]
            .as_str()
            .unwrap()
            .contains("Pencil MCP Manifest")
    );
    assert_eq!(section["heading"], "零、Pencil MCP Manifest 模板");
    assert!(section["line_start"].as_u64().unwrap() <= section["line_end"].as_u64().unwrap());
    let default = api::execute(
        root,
        "method_read",
        json!({"id":"prototype-plan","reference":"prototype-templates.md"}),
    )
    .unwrap();
    assert_eq!(default["truncated"], true);
    assert_eq!(default["total_chars"], 64_250);
    assert_eq!(default["content"].as_str().unwrap().chars().count(), 12_000);
    assert!(default["outline"].is_array());
    let full =
        pm_studio::capabilities::read("prototype-plan", None, Some("prototype-templates.md"))
            .unwrap();
    assert_eq!(default["digest"], full["digest"]);
    assert_eq!(
        default["digest"],
        digest(full["content"].as_str().unwrap().as_bytes())
    );
    let explicit = api::execute(
        root,
        "method_read",
        json!({"id":"prototype-plan","reference":"prototype-templates.md","max_chars":20000}),
    )
    .unwrap();
    assert_eq!(
        explicit["content"].as_str().unwrap().chars().count(),
        20_000
    );
    assert_eq!(explicit["truncated"], true);
    let all = api::execute(
        root,
        "method_read",
        json!({"id":"prototype-plan","reference":"prototype-templates.md","max_chars":100000}),
    )
    .unwrap();
    assert_eq!(all["truncated"], false);
    assert_eq!(all["content"].as_str().unwrap().chars().count(), 64_250);
}

#[test]
fn v481_artifact_register_incremental_cases_keep_unmentioned_and_reject_full_conflict() {
    let mut project = Project::new();
    project.changes(
        vec![source("user", "user_statement", "验收规则")],
        vec![json!({"path":"product/pm/artifacts/spec.md","content":"# 规格\n\n验收规则"})],
    );
    project.write(
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"product/pm/artifacts/spec.md","inputs":["user"],"checks":["business_review"]}),
    );
    let before =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    let original = before["verification_cases"].as_array().unwrap().clone();
    assert_eq!(original.len(), 1);
    let mut extra = original[0].clone();
    extra["id"] = json!("case-extra");
    extra["procedure"] = json!("增量新增用例");
    let added = api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"v481-case-add","expected_revision":project.revision(),"input":{"id":"spec","refresh_digests":true,"upsert_verification_cases":[extra]}}),
    )
    .unwrap();
    assert!(added["operation_id"].is_string());
    let after_add =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    let cases = after_add["verification_cases"].as_array().unwrap();
    assert_eq!(cases.len(), original.len() + 1);
    assert!(cases.iter().any(|case| case["id"] == "case-extra"));
    assert!(cases.iter().any(|case| case["id"] == original[0]["id"]));
    let mut replacement = original[0].clone();
    replacement["procedure"] = json!("按 id 覆盖后的说明");
    api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"v481-case-update","expected_revision":project.revision(),"input":{"id":"spec","refresh_digests":true,"upsert_verification_cases":[replacement],"remove_verification_case_ids":["case-extra"]}}),
    )
    .unwrap();
    let after_update =
        project.call("artifact_status", json!({"id":"spec","verbose":true}))["manifest"].clone();
    let cases = after_update["verification_cases"].as_array().unwrap();
    assert_eq!(cases.len(), original.len());
    assert!(!cases.iter().any(|case| case["id"] == "case-extra"));
    assert!(
        cases.iter().any(
            |case| case["id"] == original[0]["id"] && case["procedure"] == "按 id 覆盖后的说明"
        )
    );
    let conflict = api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"v481-case-conflict","expected_revision":project.revision(),"input":{"id":"spec","refresh_digests":true,"verification_cases":cases,"upsert_verification_cases":[original[0].clone()]}}),
    )
    .unwrap_err();
    assert_eq!(conflict.code, "INVALID_INPUT");
    let no_refresh = api::execute(
        project.root(),
        "artifact_register",
        json!({"operation_id":"v481-case-norefresh","expected_revision":project.revision(),"input":{"id":"spec","upsert_verification_cases":[original[0].clone()]}}),
    )
    .unwrap_err();
    assert_eq!(no_refresh.code, "INVALID_INPUT");
}

#[test]
fn v481_workbench_claim_inlines_handoff_content_with_boundaries_and_symlink_guard() {
    let project = Project::new();
    let root = project.root();
    fs::create_dir_all(root.join(".pm-studio/handoffs")).unwrap();
    let content = "第一行\n第二行\n";
    fs::write(root.join(".pm-studio/handoffs/review-1.md"), content).unwrap();
    let created = project.call(
        "workbench_requests",
        json!({"action":"create","prompt":"处理评审变更篮","target":{"file":".pm-studio/handoffs/review-1.md"}}),
    );
    let id = created["request"]["id"].as_str().unwrap().to_owned();
    let claimed = project.call(
        "workbench_requests",
        json!({"action":"claim","id":id,"actor":"reviewer","run_id":"run-1"}),
    );
    assert_eq!(claimed["handoff_content"], content);
    assert_eq!(claimed["handoff_truncated"], false);

    let long = "测".repeat(6000);
    fs::write(root.join(".pm-studio/handoffs/long.md"), &long).unwrap();
    let created = project.call(
        "workbench_requests",
        json!({"action":"create","prompt":"处理超长变更篮","target":{"file":".pm-studio/handoffs/long.md"}}),
    );
    let id = created["request"]["id"].as_str().unwrap().to_owned();
    let long_claim = project.call(
        "workbench_requests",
        json!({"action":"claim","id":id,"actor":"reviewer","run_id":"run-2"}),
    );
    assert_eq!(long_claim["handoff_truncated"], true);
    let clipped = long_claim["handoff_content"].as_str().unwrap();
    assert!(clipped.len() <= 16 * 1024);
    assert!(clipped.chars().all(|character| character == '测'));
    assert_eq!(clipped.chars().count(), 16_383 / 3);

    #[cfg(unix)]
    {
        fs::write(root.join("outside-secret.md"), "SECRET").unwrap();
        let link = root.join(".pm-studio/handoffs/link.md");
        std::os::unix::fs::symlink(root.join("outside-secret.md"), &link).unwrap();
        let created = project.call(
            "workbench_requests",
            json!({"action":"create","prompt":"链接攻击","target":{"file":".pm-studio/handoffs/link.md"}}),
        );
        let id = created["request"]["id"].as_str().unwrap().to_owned();
        let blocked = project.call(
            "workbench_requests",
            json!({"action":"claim","id":id,"actor":"reviewer","run_id":"run-3"}),
        );
        assert!(blocked.get("handoff_content").is_none());
        assert!(!blocked.to_string().contains("SECRET"));
    }
}

#[test]
fn v49_workbench_claim_canvas_returns_current_file_hash_target_context_and_stale() {
    let project = Project::new();
    let root = project.root();
    let dir = root.join("product/pm/artifacts/proto");
    fs::create_dir_all(&dir).unwrap();
    let html = "<!doctype html><html><body><main><h1 id=\"hero\">创建页标题</h1><p id=\"hint\">等待点选择</p></main></body></html>";
    fs::write(dir.join("page.html"), html).unwrap();
    let snap = project.call(
        "design_snapshot",
        json!({"directory":"product/pm/artifacts/proto"}),
    );
    let board_id = snap["boards"][0]["id"].as_str().unwrap().to_owned();
    let created = project.call(
        "workbench_requests",
        json!({"action":"create","kind":"canvas","prompt":"把标题改短","target":{"directory":"product/pm/artifacts/proto","file":"page.html","board_id":board_id,"selectors":["#hero"]}}),
    );
    let id = created["id"].as_str().unwrap().to_owned();
    let claimed = project.call(
        "workbench_requests",
        json!({"action":"claim","kind":"canvas","id":id,"actor":"agent-a","run_id":"run-1","target":{"file":"page.html"}}),
    );
    assert_eq!(claimed["current_file_hash"], json!(digest(html.as_bytes())));
    assert_eq!(claimed["stale"], json!(false));
    let context = claimed["target_context"].as_str().unwrap();
    assert!(context.len() <= 4096);
    assert!(context.contains("#hero") || context.contains("创建页标题"));
    assert_eq!(claimed["request"]["file"], json!("page.html"));

    let created = project.call(
        "workbench_requests",
        json!({"action":"create","kind":"canvas","prompt":"再次修改","target":{"directory":"product/pm/artifacts/proto","file":"page.html","board_id":board_id,"selectors":["#hero"]}}),
    );
    let id = created["id"].as_str().unwrap().to_owned();
    fs::write(dir.join("page.html"), format!("{html}\n<!-- changed -->")).unwrap();
    let stale = project.call(
        "workbench_requests",
        json!({"action":"claim","kind":"canvas","id":id,"actor":"agent-b","run_id":"run-2","target":{"file":"page.html"}}),
    );
    assert_eq!(stale["stale"], json!(true));
    assert_ne!(stale["current_file_hash"], claimed["current_file_hash"]);
}

#[test]
fn v50_wp1_batch_cli_summary_diffs_and_docs_meta_cover_all_docs() {
    let project = Project::new();
    let root = project.root();
    let artifacts = root.join("product/pm/artifacts");
    fs::create_dir_all(&artifacts).unwrap();
    fs::write(
        artifacts.join("flow.md"),
        "# 流程\n\n```mermaid\nsequenceDiagram\n用户->>系统: 提交\n```\n",
    )
    .unwrap();
    fs::write(
        artifacts.join("prd.md"),
        "# PRD\n\n## [R01] 规则\n- **status**: decided\n- **decision**: 可提交\n",
    )
    .unwrap();

    let summary_output = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args(["--root", root.to_str().unwrap(), "studio-project-summary"])
        .output()
        .unwrap();
    assert!(summary_output.status.success());
    let summary: Value = serde_json::from_slice(&summary_output.stdout).unwrap();
    let mut keys = summary
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    keys.sort();
    assert_eq!(
        keys,
        vec!["cover_candidates", "dataRoot", "status_data", "updated"]
    );
    assert_eq!(summary["dataRoot"], json!("product/pm"));
    assert!(summary["status_data"]["tasks"].is_array());
    assert!(summary["status_data"]["warnings"].is_array());
    assert!(summary["status_data"]["artifacts"].is_array());
    assert!(summary["status_data"].get("docs").is_none());
    assert!(!summary.to_string().contains("可提交"));
    assert!(summary["cover_candidates"].is_array());

    let meta_output = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args(["--root", root.to_str().unwrap(), "studio-docs-meta"])
        .output()
        .unwrap();
    assert!(meta_output.status.success());
    let meta: Value = serde_json::from_slice(&meta_output.stdout).unwrap();
    assert_eq!(
        meta["flows"]["product/pm/artifacts/flow.md"]["diagrams"][0]["diagram_type"],
        "sequence"
    );
    assert!(meta["contracts"]["product/pm/artifacts/prd.md"].is_object());
    assert_eq!(
        meta["flows"]["product/pm/artifacts/prd.md"]["diagrams"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let first = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args(["--root", root.to_str().unwrap(), "studio-doc-diffs"])
        .output()
        .unwrap();
    assert!(first.status.success());
    let first: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first["diffs"].as_array().unwrap().len(), 2);
    assert!(
        first["diffs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["has_diff"] == false)
    );

    fs::write(
        artifacts.join("prd.md"),
        "# PRD\n\n## [R01] 规则\n- **status**: decided\n- **decision**: 可以继续\n",
    )
    .unwrap();
    let second = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args(["--root", root.to_str().unwrap(), "studio-doc-diffs"])
        .output()
        .unwrap();
    assert!(second.status.success());
    let second: Value = serde_json::from_slice(&second.stdout).unwrap();
    assert!(
        second["diffs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["has_diff"] == true)
    );
}

#[test]
fn v50_wp1_project_open_summary_skips_oversized_markdown_scan() {
    let project = Project::new();
    let root = project.root();
    let artifacts = root.join("product/pm/artifacts");
    fs::create_dir_all(&artifacts).unwrap();
    fs::write(
        artifacts.join("small.md"),
        "# 小文档\n\n```mermaid\nflowchart LR\nA-->B\n```\n",
    )
    .unwrap();
    let unit = "# 巨大\n\n```mermaid\nflowchart LR\nA-->B\n```\n";
    let mut huge = String::from(unit);
    while huge.len() <= 512 * 1024 {
        huge.push_str(unit);
    }
    assert!(huge.len() > 512 * 1024);
    fs::write(artifacts.join("huge.md"), &huge).unwrap();

    let snapshot = project.call("project_open", json!({}));
    let summary = &snapshot["summary"];
    assert_eq!(
        summary["flows"]["docs"],
        json!(["product/pm/artifacts/small.md"])
    );
    assert_eq!(summary["flows"]["total_diagrams"], 1);
    assert!(!summary["flows"]["docs"].to_string().contains("huge.md"));
}

#[test]
fn v50_single_canvas_multiple_dirs_diagnostics_and_primary_selection() {
    let project = Project::new();
    let root = project.root();
    let artifacts = root.join("product/pm/artifacts");
    for name in ["canvas-a", "canvas-b"] {
        let dir = artifacts.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("index.html"),
            "<!doctype html><html><body><h1>单画布测试</h1></body></html>",
        )
        .unwrap();
        fs::write(
            dir.join("canvas.json"),
            json!({"version":1,"title":name,"pages":[{"file":"index.html","group":"g"}]})
                .to_string(),
        )
        .unwrap();
    }
    let snapshot = api::execute(
        root,
        "design_snapshot",
        json!({"directory":"product/pm/artifacts/canvas-a"}),
    )
    .unwrap();
    let snapshot_warnings = snapshot["warnings"].as_array().unwrap();
    assert!(snapshot_warnings.iter().any(|item| {
        item.as_str()
            .unwrap_or("")
            .starts_with("MULTIPLE_CANVAS_DIRS:")
    }));
    assert!(snapshot_warnings[0].as_str().unwrap().contains("canvas-b"));

    let summary = project.call("project_open", json!({}))["summary"].clone();
    assert_eq!(
        summary["primary_prototype_dir"],
        "product/pm/artifacts/canvas-a"
    );
    assert!(summary["warnings"].as_array().unwrap().iter().any(|item| {
        item.as_str()
            .unwrap_or("")
            .starts_with("MULTIPLE_CANVAS_DIRS:")
    }));

    let config_path = root.join(".pm-studio/project.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&config_path).unwrap()).unwrap();
    config["primary_prototype_dir"] = json!("product/pm/artifacts/canvas-b");
    fs::write(&config_path, serde_json::to_vec(&config).unwrap()).unwrap();
    let configured = project.call("project_open", json!({}))["summary"].clone();
    assert_eq!(
        configured["primary_prototype_dir"],
        "product/pm/artifacts/canvas-b"
    );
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

#[test]
fn v51_decision_card_levels_validation_matrix() {
    let mut project = Project::new();
    project.changes(
        vec![source(
            "dec-user",
            "user_statement",
            "用户确认可以调整筛选条",
        )],
        vec![],
    );
    fn submit(
        project: &Project,
        records: Vec<Value>,
    ) -> Result<Value, pm_studio::contracts::StudioError> {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
        api::execute(
            project.root(),
            "changes_prepare",
            json!({
                "operation_id": format!("v51-matrix-{}", SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)),
                "expected_revision": project.revision(),
                "reason": "v5.1 决策卡校验矩阵",
                "records": records,
                "artifacts": []
            }),
        )
    }
    let code = |result: Result<Value, pm_studio::contracts::StudioError>| -> String {
        match result {
            Ok(_) => "OK".into(),
            Err(error) => error.code,
        }
    };

    // L3 漏 blocking:true
    let mut bad = v51_decision_card_record("v51-l3-blocking", "L3");
    bad["decision_card"]["blocking"] = json!(false);
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L3 填 proceeded_with
    let mut bad = v51_decision_card_record("v51-l3-proceeded", "L3");
    bad["decision_card"]["proceeded_with"] = json!("A");
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L2 缺 recommended
    let mut bad = v51_decision_card_record("v51-l2-recommended", "L2");
    bad["decision_card"]
        .as_object_mut()
        .unwrap()
        .remove("recommended");
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L2 缺 proceeded_with
    let mut bad = v51_decision_card_record("v51-l2-proceeded", "L2");
    bad["decision_card"]
        .as_object_mut()
        .unwrap()
        .remove("proceeded_with");
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L2 选项不足 2 个
    let mut bad = v51_decision_card_record("v51-l2-options", "L2");
    bad["decision_card"]["options"] = json!([{"id": "A", "label": "只有一项"}]);
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L1 blocking:true 不合法
    let mut bad = v51_decision_card_record("v51-l1-blocking", "L1");
    bad["decision_card"]["blocking"] = json!(true);
    assert_eq!(code(submit(&project, vec![bad])), "INVALID_DECISION_CARD");
    // L2 状态不能是 answered（AI 写）
    let mut bad = v51_decision_card_record("v51-l2-answered", "L2");
    bad["decision_card"]["status"] = json!("answered");
    assert_eq!(
        code(submit(&project, vec![bad])),
        "DECISION_ANSWER_REQUIRES_HUMAN"
    );
    // L2 写 answered_by human
    let mut bad = v51_decision_card_record("v51-l2-human", "L2");
    bad["decision_card"]["answered_by"] = json!("human");
    assert_eq!(
        code(submit(&project, vec![bad])),
        "DECISION_ANSWER_REQUIRES_HUMAN"
    );

    // L1 合法：status logged 且 RecordStatus::Proposed 通过
    let mut ok = v51_decision_card_record("v51-l1-ok", "L1");
    ok["decision_card"]["status"] = json!("logged");
    let prepared = submit(&project, vec![ok]).unwrap();
    let prepared_id = prepared["operation_id"].as_str().unwrap().to_string();
    project.write("changes_apply", json!({"id": prepared_id}));
    let stored = project.call("context_read", json!({"id": "v51-l1-ok"}));
    assert_eq!(stored["record"]["status"], "proposed");
    assert_eq!(stored["record"]["decision_card"]["level"], "L1");
    assert_eq!(stored["record"]["decision_card"]["status"], "logged");

    // L3 合法通过
    let ok = v51_decision_card_record("v51-l3-ok", "L3");
    assert_eq!(code(submit(&project, vec![ok])), "OK");

    // 老项目无 decision_card：正常解析且不写空字段，旧正文门禁仍有效
    let mut legacy = source("v51-legacy", "model_inference", "旧 decision-card 正文");
    legacy["template"] = json!("decision-card");
    legacy["status"] = json!("proposed");
    legacy["body"] = json!("## 可选方案\n- 方案 A：只有一个方案\n");
    assert_eq!(
        code(submit(&project, vec![legacy])),
        "TEMPLATE_STRUCTURE_INVALID"
    );
    let plain = source("v51-plain", "model_inference", "普通观察");
    let prepared = submit(&project, vec![plain]).unwrap();
    let prepared_id = prepared["operation_id"].as_str().unwrap().to_string();
    project.write("changes_apply", json!({"id": prepared_id}));
    let stored = project.call("context_read", json!({"id": "v51-plain"}));
    assert!(stored["record"].get("decision_card").is_none());
    let raw = fs::read_to_string(project.root().join("product/pm/sources/v51-plain.md")).unwrap();
    assert!(!raw.contains("decision_card"));
}

#[test]
fn v51_decision_human_answer_divergence_and_summary() {
    let mut project = Project::new();
    let records = vec![
        v51_decision_card_record("v51-l2-a", "L2"),
        v51_decision_card_record("v51-l2-b", "L2"),
        v51_decision_card_record("v51-l3-a", "L3"),
        v51_decision_card_record("v51-l1-a", "L1"),
    ];
    project.changes(records, vec![]);

    let summary = project.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert_eq!(summary["open_l3"], 1);
    assert_eq!(summary["open_l2"], 2);
    assert_eq!(summary["logged_l1"], 1);
    assert_eq!(summary["answered"], 0);
    assert_eq!(summary["diverged"], 0);
    let items = summary["items"].as_array().unwrap();
    assert_eq!(items[0]["id"], "v51-l3-a");
    assert_eq!(items[0]["level"], "L3");
    assert_eq!(items[0]["blocking"], true);
    assert_eq!(items[0]["proceeded_with"], Value::Null);
    assert_eq!(
        items[0]["impact_scope"]["rules"],
        json!(["R12"])
            .as_array()
            .map(|_| Value::Null)
            .unwrap_or(Value::Null)
    );
    // 排序：L3 open → L2 open → L1 logged
    assert!(
        items
            .iter()
            .position(|item| item["id"] == "v51-l3-a")
            .unwrap()
            < items
                .iter()
                .position(|item| item["id"] == "v51-l2-a")
                .unwrap()
    );
    assert!(
        items
            .iter()
            .position(|item| item["id"] == "v51-l2-a")
            .unwrap()
            < items
                .iter()
                .position(|item| item["id"] == "v51-l1-a")
                .unwrap()
    );

    // L2 选推荐项：diverged=false
    let chosen = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v51-l2-a",
        "answer",
        Some("A"),
        None,
    )
    .unwrap();
    assert_eq!(chosen["diverged_from_proceeded"], false);
    assert_eq!(chosen["decision_card"]["status"], "answered");
    assert_eq!(chosen["decision_card"]["answered_by"], "human");
    assert_eq!(chosen["status"], "accepted");
    assert!(chosen["decision_card"]["answered_at"].is_number());

    // L2 改选：diverged=true
    let diverged = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v51-l2-b",
        "answer",
        Some("B"),
        Some("按创建日更好对账"),
    )
    .unwrap();
    assert_eq!(diverged["diverged_from_proceeded"], true);
    // 自定义方案缺 rationale 拒绝
    let error = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v51-l3-a",
        "answer",
        Some("custom"),
        None,
    )
    .unwrap_err();
    assert_eq!(error.code, "INVALID_INPUT");
    // 不在选项中的 answer 拒绝
    let error = pm_studio::memory::record_decide_with_answer(
        project.root(),
        "v51-l3-a",
        "answer",
        Some("ZZ"),
        None,
    )
    .unwrap_err();
    assert_eq!(error.code, "INVALID_INPUT");

    let summary = project.call("project_open", json!({}))["summary"]["decisions"].clone();
    assert_eq!(summary["answered"], 2);
    assert_eq!(summary["diverged"], 1);
    assert_eq!(summary["open_l2"], 0);
    assert_eq!(summary["pending_apply"], 1);
    let items = summary["items"].as_array().unwrap();
    // v5.2 R3：pending_apply 优先（L2 改选待处理）→ 再 open L3
    assert_eq!(items[0]["id"], "v51-l2-b");
    assert_eq!(items[0]["needs_apply"], true);
    assert_eq!(items[0]["diverged_from_proceeded"], true);
    assert_eq!(items[1]["id"], "v51-l3-a");
    assert_eq!(items[1]["needs_apply"], false);

    // 已有人类作答的卡：Agent 改 answer 或 question → DECISION_ANSWER_REQUIRES_HUMAN
    let stored = project.call("context_read", json!({"id": "v51-l2-a"}))["record"].clone();
    let mut tampered = stored.clone();
    tampered["decision_card"]["answer"] = json!("B");
    let error = api::execute(project.root(), "changes_prepare", json!({
        "operation_id": "v51-tamper-answer", "expected_revision": project.revision(), "reason": "篡改",
        "records": [tampered], "artifacts": []
    })).unwrap_err();
    assert_eq!(error.code, "DECISION_ANSWER_REQUIRES_HUMAN");
    let mut tampered = stored.clone();
    tampered["decision_card"]["question"] = json!("换一个问题？");
    let error = api::execute(project.root(), "changes_prepare", json!({
        "operation_id": "v51-tamper-question", "expected_revision": project.revision(), "reason": "篡改",
        "records": [tampered], "artifacts": []
    })).unwrap_err();
    assert_eq!(error.code, "DECISION_ANSWER_REQUIRES_HUMAN");
    // 原样重保存放行
    api::execute(project.root(), "changes_prepare", json!({
        "operation_id": "v51-keep-answer", "expected_revision": project.revision(), "reason": "原样",
        "records": [stored.clone()], "artifacts": []
    })).unwrap();
    // 标记 superseded 且答案不变放行
    let mut superseded = stored.clone();
    superseded["decision_card"]["status"] = json!("superseded");
    api::execute(project.root(), "changes_prepare", json!({
        "operation_id": "v51-supersede-answer", "expected_revision": project.revision(), "reason": "归档",
        "records": [superseded], "artifacts": []
    })).unwrap();
}

#[test]
fn v51_decision_budget_and_examples() {
    let all = api::tools().unwrap();
    let core = api::mcp_tools(api::McpProfile::Core).unwrap();
    assert_eq!(all.len(), 42);
    assert_eq!(core.len(), 10);
    let all_bytes = serde_json::to_string(&all).unwrap().len();
    let core_bytes = serde_json::to_string(&core).unwrap().len();
    eprintln!("V51_BUDGET core={core_bytes} all={all_bytes}");
    assert!(core_bytes <= 7_500, "core compact JSON {core_bytes}");
    assert!(all_bytes <= 34_000, "full compact JSON {all_bytes}");
    assert_eq!(api::tool_examples("changes_prepare").len(), 2);
    let example = &api::tool_examples("changes_prepare")[1];
    assert!(example["records"][0]["decision_card"]["level"] == "L2");
    assert_eq!(example["records"][0]["source_refs"], json!([]));
    let parsed: pm_studio::api::Request =
        serde_json::from_value(json!({"tool": "changes_prepare", "arguments": example})).unwrap();
    let _ = parsed;
    let root = env!("CARGO_MANIFEST_DIR");
    let skill = fs::read(format!("{root}/.agents/skills/pm-studio/SKILL.md")).unwrap();
    let workflow = fs::read(format!(
        "{root}/.agents/skills/pm-studio/references/workflow.md"
    ))
    .unwrap();
    eprintln!(
        "V51_SKILL_BYTES {} + {} = {}",
        skill.len(),
        workflow.len(),
        skill.len() + workflow.len()
    );
    assert!(skill.len() + workflow.len() <= 15_000);
    let autopilot = fs::read_to_string(format!(
        "{root}/.agents/skills/pm-studio/references/autopilot.md"
    ))
    .unwrap();
    assert!(autopilot.contains("阻塞停靠") && autopilot.contains("decision_card"));
    assert!(!autopilot.contains("src-user"));
    let setup =
        fs::read_to_string(format!("{root}/.agents/skills/pm-studio/scripts/setup.mjs")).unwrap();
    assert!(setup.contains("references/autopilot.md"));
    assert!(setup.contains("references/ingest.md"));
    let ingest = fs::read_to_string(format!(
        "{root}/.agents/skills/pm-studio/references/ingest.md"
    ))
    .unwrap();
    for needle in [
        "user_statement",
        "external_observation",
        "model_inference",
        "access_status",
    ] {
        assert!(ingest.contains(needle), "ingest.md 缺 {needle}");
    }
}

#[test]
fn v51_decision_accept_fallback_prefers_recommended_then_proceeded_with() {
    let mut project = Project::new();
    let mut record = v51_decision_card_record("v51-accept-fallback", "L1");
    {
        let card = record["decision_card"].as_object_mut().unwrap();
        card.remove("recommended");
        card.insert(
            "options".into(),
            json!([{"id": "A", "label": "顶部"}, {"id": "B", "label": "底部"}]),
        );
        card.insert("proceeded_with".into(), json!("B"));
    }
    project.changes(vec![record], vec![]);
    let result =
        pm_studio::memory::record_decide(project.root(), "v51-accept-fallback", "accept", None)
            .unwrap();
    assert_eq!(result["decision_card"]["answer"], "B");

    let mut fallback = v51_decision_card_record("v51-accept-fallback-2", "L1");
    {
        let card = fallback["decision_card"].as_object_mut().unwrap();
        card.remove("recommended");
        card.insert("options".into(), json!([]));
        card.insert("proceeded_with".into(), Value::Null);
    }
    project.changes(vec![fallback], vec![]);
    let result =
        pm_studio::memory::record_decide(project.root(), "v51-accept-fallback-2", "accept", None)
            .unwrap();
    assert_eq!(result["decision_card"]["answer"], "accept");
    assert_eq!(result["decision_card"]["status"], "answered");
}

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

fn rerun_with_review_receipts(test_name: &str) -> bool {
    if std::env::var("PM_STUDIO_RECEIPT_FIXTURE").as_deref() == Ok(test_name) {
        return false;
    }
    let receipts = tempfile::tempdir().unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test_name, "--nocapture"])
        .env("PM_STUDIO_RECEIPT_FIXTURE", test_name)
        .env(
            "PM_STUDIO_HOME",
            receipts.path().canonicalize().unwrap().join("home"),
        )
        .env("PM_STUDIO_REVIEW_RECEIPTS", receipts.path())
        .status()
        .unwrap();
    assert!(status.success(), "隔离回执子进程测试失败：{test_name}");
    true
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

#[test]
fn v52_06_review_gate_rounds_dispositions_and_immutability() {
    if rerun_with_review_receipts("v52_06_review_gate_rounds_dispositions_and_immutability") {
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
    if rerun_with_review_receipts("v52_06_fixed_evidence_must_be_real_current_and_same_round") {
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
    if rerun_with_review_receipts(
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
    if rerun_with_review_receipts("v52_06_isolation_evidence_must_link_real_reviewer_launch") {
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
    if rerun_with_review_receipts(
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
    if rerun_with_review_receipts(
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
    if rerun_with_review_receipts(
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
    if rerun_with_review_receipts(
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
