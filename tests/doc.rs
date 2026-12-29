//! WP4 单源双读 PRD 引擎回归：投影与 M4 rule_contract、锁护栏、rebase、隔离撤销与 interrupted。
use pm_studio::{api, doc::DocEditInput, workspace::Workspace};
use serde_json::{Value, json};
use std::fs;
use tempfile::TempDir;

struct DocProject {
    directory: TempDir,
}

impl DocProject {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        api::execute(
            directory.path(),
            "project_open",
            json!({"initialize":{"schema_version":1,"id":"doc-project","name":"文档项目","mode":"project","data_root":"pm","personal_roots":[]}}),
        )
        .unwrap();
        Self { directory }
    }
    fn root(&self) -> &std::path::Path {
        self.directory.path()
    }
    fn write(&self, relative: &str, text: &str) {
        let path = self.root().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn call(&self, name: &str, input: Value) -> Value {
        api::execute(self.root(), name, input).unwrap()
    }
    fn error(&self, name: &str, input: Value) -> Value {
        serde_json::to_value(api::execute(self.root(), name, input).unwrap_err()).unwrap()
    }
}

fn edit(value: Value) -> DocEditInput {
    serde_json::from_value(value).unwrap()
}

const PRD: &str = r#"---
doc_type: prd
doc_id: prd-auth-v1
version: "1.0"
rule_contract_path: pm/artifacts/prd-auth.rules.json
---

# 认证需求

## 背景

用户登录需要可预期、可恢复的错误提示。

### [R01] 连续登录失败锁定账号 <!-- pm:locked -->
- **status**: decided
- **source_refs**: src-user-01, dec-auth-02
- **actor**: 未登录用户
- **precondition**: 账号处于正常状态且 15 分钟内密码连续错误 5 次
- **decision**: 锁定账号 30 分钟并拒绝后续密码校验
- **effect**: 返回 ACCOUNT_LOCKED 与剩余锁定秒数，写入安全审计日志
- **failure**: 未满 5 次错误或时间窗过期时不锁定，仅累计失败次数

### [R02] 登录成功回跳原页面
- **status**: assumed
- **source_refs**: src-user-02
- **actor**: 已登录用户
- **precondition**: 用户在登录前被重定向到登录页
- **decision**: 登录成功后回到原页面
- **effect**: 进入原目标页
- **failure**: 原页面不可用时回到首页
"#;

#[test]
fn same_stem_prose_preserves_independent_contract_on_edit_compile_and_undo() {
    let project = DocProject::new();
    let path = "pm/artifacts/spec.md";
    let rules = "pm/artifacts/spec.rules.json";
    let original = "# 会员登录\n## [R01] 登录失败锁定\n原文\n## [R02] 隐私条款\n保留原文\n";
    let independent = "[ {\"id\":\"R01\",\"decision\":\"独立规则\"} ]\n";
    project.write(path, original);
    project.write(rules, independent);
    let check = || {
        assert_eq!(
            fs::read(project.root().join(rules)).unwrap(),
            independent.as_bytes()
        )
    };
    let changed = project.call("doc_edit",json!({"action":"replace_section","path":path,"anchor":"R01","content":"会员输错密码 5 次后锁定 30 分钟。"}));
    check();
    assert_eq!(changed["contract_sync"]["synced"], false);
    assert!(changed["contract_sync"]["warning"].is_string());
    for (tool, args) in [
        ("doc_compile_contract", json!({"path":path,"write":true})),
        (
            "doc_edit",
            json!({"path":path,"action":"compile_contract","write":true,"rule_contract_path":rules}),
        ),
    ] {
        let result = project.call(tool, args);
        assert_eq!(result["written"], false);
        assert_eq!(result["rule_count"], 0);
        assert!(
            result["diagnostics"]
                .as_array()
                .is_some_and(|diags| !diags.is_empty())
        );
        check();
    }
    project.call("doc_edit", json!({"path":path,"action":"undo"}));
    assert_eq!(
        fs::read_to_string(project.root().join(path)).unwrap(),
        original
    );
    check();
    project.call("doc_edit", json!({"path":path,"action":"redo"}));
    check();
}

#[test]
fn same_stem_projection_updates_complete_rules_and_preserves_last_valid_contract() {
    let project = DocProject::new();
    let path = "pm/artifacts/spec.md";
    let rules = project.root().join("pm/artifacts/spec.rules.json");
    let body = PRD.split_once("### [R02] 登录成功回跳原页面\n").unwrap().1;
    project.write(path, &format!("## [R02] 登录成功回跳原页面\n{body}"));
    let compiled = project.call("doc_compile_contract", json!({"path":path,"write":true}));
    assert_eq!(compiled["written"], true);
    let replace = |content: &str| {
        project.call(
            "doc_edit",
            json!({"action":"replace_section","path":path,"anchor":"R02","content":content}),
        )
    };
    let changed = replace(&body.replace("登录成功后回到原页面", "登录后保留筛选"));
    assert_eq!(changed["contract_sync"]["synced"], true);
    let valid = fs::read(&rules).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&valid).unwrap()[0]["decision"],
        "登录后保留筛选"
    );
    for draft in ["- **decision**: 草稿", "改为普通章节"] {
        let result = replace(draft);
        assert_eq!(result["contract_sync"]["synced"], false);
        assert!(result["contract_sync"]["warning"].is_string());
        assert_eq!(fs::read(&rules).unwrap(), valid);
    }
}

#[test]
fn same_stem_deleting_last_rule_does_not_publish_an_empty_contract() {
    let project = DocProject::new();
    let path = "pm/artifacts/spec.md";
    let rules = project.root().join("pm/artifacts/spec.rules.json");
    let body = PRD.split_once("### [R02] 登录成功回跳原页面\n").unwrap().1;
    project.write(
        path,
        &format!("# 登录\n## [R02] 登录成功回跳原页面\n{body}"),
    );
    project.call("doc_compile_contract", json!({"path":path,"write":true}));
    let valid = fs::read(&rules).unwrap();
    let deleted = project.call(
        "doc_edit",
        json!({"path":path,"action":"delete_section","anchor":"R02"}),
    );
    assert_eq!(deleted["changed"], true);
    assert_eq!(deleted["contract_sync"]["synced"], false);
    assert!(deleted["contract_sync"]["warning"].is_string());
    assert_eq!(fs::read(&rules).unwrap(), valid);
    let restored = project.call("doc_edit", json!({"path":path,"action":"undo"}));
    assert_eq!(restored["contract_sync"]["synced"], true);
    assert_eq!(fs::read(&rules).unwrap(), valid);
}

#[test]
fn same_stem_structured_edit_preserves_changed_or_unreadable_rules() {
    let project = DocProject::new();
    let path = "pm/artifacts/prd-auth.md";
    let rules = "pm/artifacts/prd-auth.rules.json";
    let body = PRD.split_once("### [R02] 登录成功回跳原页面\n").unwrap().1;
    project.write(path, PRD);
    let compiled = project.call("doc_compile_contract", json!({"path":path,"write":true}));
    let mut independent = compiled["rules"].clone();
    independent[0]["decision"] = json!("独立修订");
    for (i, stored) in [independent.to_string(), "[".to_string()]
        .iter()
        .enumerate()
    {
        project.write(rules, stored);
        let content = body.replace("登录成功后回到原页面", &format!("登录后跳到第 {i} 页"));
        let result = project.call(
            "doc_edit",
            json!({"path":path,"action":"replace_section","anchor":"R02","content":content}),
        );
        assert_eq!(result["changed"], true);
        assert_eq!(result["contract_sync"]["synced"], false);
        assert!(result["contract_sync"]["warning"].is_string());
        assert_eq!(
            fs::read_to_string(project.root().join(rules)).unwrap(),
            *stored
        );
    }
}

#[test]
fn same_stem_independent_rules_are_not_replaced_when_adding_structured_fields() {
    let project = DocProject::new();
    let path = "pm/artifacts/spec.md";
    let rules = "pm/artifacts/spec.rules.json";
    project.write(path, "## [R02] 隐私条款\n正文\n");
    let independent = r#"[{"id":"R01","decision":"保留"}]"#;
    project.write(rules, independent);
    let body = PRD.split_once("### [R02] 登录成功回跳原页面\n").unwrap().1;
    let changed = pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(json!({"path":path,"action":"replace_section","anchor":"R02","content":body})),
    )
    .unwrap();
    assert_eq!(changed["contract_sync"]["synced"], false);
    assert!(changed["contract_sync"]["warning"].is_string());
    assert_eq!(
        fs::read_to_string(project.root().join(rules)).unwrap(),
        independent
    );
}

#[test]
fn doc_projection_read_outline_section_contract_and_m4_verify_hold() {
    let project = DocProject::new();
    project.write("pm/artifacts/prd-auth.md", PRD);

    let outline = project.call("doc_read", json!({"path":"pm/artifacts/prd-auth.md"}));
    assert_eq!(outline["file_digest"].as_str().unwrap().len(), 64);
    assert_eq!(outline["doc_id"], "prd-auth-v1");
    let sections = outline["sections"].as_array().unwrap();
    assert!(
        sections
            .iter()
            .any(|item| item["anchor"] == "R01" && item["is_rule"] == true)
    );
    let r01 = sections
        .iter()
        .find(|item| item["anchor"] == "R01")
        .unwrap();
    assert_eq!(r01["locked"], true);
    assert_eq!(r01["effective_locked"], true);
    assert_eq!(r01["rule_status"], "decided");
    assert!(r01["line_start"].as_u64().unwrap() > 0);
    assert!(
        sections
            .iter()
            .all(|item| item["anchor"].as_str().unwrap().len() >= 3)
    );

    let section = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd-auth.md","mode":"section","anchors":["R01"]}),
    );
    assert!(
        section["sections"][0]["content"]
            .as_str()
            .unwrap()
            .contains("锁定账号 30 分钟")
    );
    assert_eq!(section["sections"][0]["locked"], true);

    let contract = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd-auth.md","mode":"contract"}),
    );
    assert_eq!(contract["rules"].as_array().unwrap().len(), 2);
    assert_eq!(contract["rules"][0]["id"], "R01");
    assert_eq!(
        contract["rules"][0]["source_refs"],
        json!(["src-user-01", "dec-auth-02"])
    );
    assert_eq!(contract["diagnostics"].as_array().unwrap().len(), 0);

    let dry_run = project.call(
        "doc_compile_contract",
        json!({"path":"pm/artifacts/prd-auth.md","write":false}),
    );
    let compile = project.call(
        "doc_compile_contract",
        json!({"path":"pm/artifacts/prd-auth.md","write":true}),
    );
    assert_eq!(dry_run["written"], false);
    assert_eq!(dry_run["digest"], compile["digest"]);
    assert_eq!(compile["written"], true);
    assert_eq!(compile["rule_count"], 2);
    assert_eq!(compile["path"], "pm/artifacts/prd-auth.rules.json");
    let rules: Value = serde_json::from_slice(
        &fs::read(project.root().join("pm/artifacts/prd-auth.rules.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(rules.as_array().unwrap().len(), 2);
    assert_eq!(rules[0].as_object().unwrap().len(), 8);

    // 用投影出的规则构造 ArtifactManifest，直接跑 M4 的 verify_rule_contract。
    let business_rules: Vec<Value> = rules
        .as_array()
        .unwrap()
        .iter()
        .cloned()
        .map(|mut business_rule| {
            business_rule["success_case"] = json!("case-success");
            business_rule["failure_case"] = Value::Null;
            business_rule["no_failure_reason"] = json!("仅用于投影一致性校验");
            business_rule
        })
        .collect();
    let manifest: pm_studio::delivery::ArtifactManifest = serde_json::from_value(json!({
        "schema_version": 3, "id": "doc-auth", "kind": "document",
        "path": "pm/artifacts/prd-auth.md",
        "input_digests": {}, "artifact_digest": "x", "verification_digest": "",
        "file_digests": {"pm/artifacts/prd-auth.rules.json": compile["digest"]},
        "prototype_pages": {}, "required_checks": [], "reports": [],
        "prototype_plan": null, "verification_cases": [],
        "business_rules": business_rules, "rule_contract": "pm/artifacts/prd-auth.rules.json"
    }))
    .unwrap();
    let workspace = Workspace::open(project.root()).unwrap();
    pm_studio::delivery::verification::verify_rule_contract(&workspace, &manifest).unwrap();

    // 改一条规则字段但不重新投影：契约文件仍是旧值，M4 的核对会失败。
    let mut stale_rules: Value = rules.clone();
    stale_rules[0]["decision"] = json!("未经重新投影的新决定");
    fs::write(
        project.root().join("pm/artifacts/prd-auth.rules.json"),
        serde_json::to_vec(&stale_rules).unwrap(),
    )
    .unwrap();
    assert!(
        pm_studio::delivery::verification::verify_rule_contract(&workspace, &manifest).is_err()
    );
}

#[test]
fn doc_lock_matrix_includes_ancestors_subtrees_and_human_only_set_lock() {
    let project = DocProject::new();
    let text = "# 文\n\n## [P] 父章节\n\n导语\n\n### [C] 子章节 <!-- pm:locked -->\n内容\n\n### [C2] 兄弟子章节\n兄弟内容\n\n## [X] 其他\n内容\n";
    project.write("pm/artifacts/lock.md", text);
    // 1) 锁子章节 C：C 和其祖先 P 均为 CLAUSE_LOCKED，但同级兄弟 C2 和 X 仍可编辑。
    for anchor in ["C", "P"] {
        let error = project.error("doc_edit", json!({"path":"pm/artifacts/lock.md","action":"replace_section","anchor":anchor,"content":"改写"}));
        assert_eq!(error["code"], "CLAUSE_LOCKED", "{anchor}: {error}");
        let error = project.error(
            "doc_edit",
            json!({"path":"pm/artifacts/lock.md","action":"delete_section","anchor":anchor}),
        );
        assert_eq!(error["code"], "CLAUSE_LOCKED");
    }
    let sibling_ok = project.call("doc_edit", json!({"path":"pm/artifacts/lock.md","action":"replace_section","anchor":"C2","content":"兄弟已更新"}));
    assert_eq!(sibling_ok["changed"], true);

    let lock_error = project.error(
        "doc_edit",
        json!({"path":"pm/artifacts/lock.md","action":"set_lock","anchor":"X","locked":true}),
    );
    assert_eq!(lock_error["code"], "LOCK_HUMAN_ONLY");

    // 2) 解锁 C 后，锁父章节 P：子章节 C 与 C2 必须继承锁定（向下传播），但兄弟 X 不受影响。
    let unlocked = pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(
            json!({"path":"pm/artifacts/lock.md","action":"set_lock","anchor":"C","locked":false}),
        ),
    )
    .unwrap();
    assert_eq!(unlocked["changed"], true);
    pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(
            json!({"path":"pm/artifacts/lock.md","action":"set_lock","anchor":"P","locked":true}),
        ),
    )
    .unwrap();
    for anchor in ["P", "C", "C2"] {
        let error = project.error("doc_edit", json!({"path":"pm/artifacts/lock.md","action":"replace_section","anchor":anchor,"content":"改写"}));
        assert_eq!(
            error["code"], "CLAUSE_LOCKED",
            "父锁应向下保护 {anchor}: {error}"
        );
        let error = project.error(
            "doc_edit",
            json!({"path":"pm/artifacts/lock.md","action":"delete_section","anchor":anchor}),
        );
        assert_eq!(error["code"], "CLAUSE_LOCKED");
    }
    let x_ok = project.call("doc_edit", json!({"path":"pm/artifacts/lock.md","action":"replace_section","anchor":"X","content":"其他可改"}));
    assert_eq!(x_ok["changed"], true);

    // 3) 人工 UI 用 own_only 编辑父章节导语时，绝不能删除任何子章节。
    pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(json!({
            "path":"pm/artifacts/lock.md","action":"replace_section","anchor":"P",
            "content":"更新后的父导语","own_only":true
        })),
    )
    .unwrap();
    let after_parent_edit =
        fs::read_to_string(project.root().join("pm/artifacts/lock.md")).unwrap();
    assert!(after_parent_edit.contains("更新后的父导语"));
    assert!(
        after_parent_edit.contains("### [C] 子章节")
            && after_parent_edit.contains("### [C2] 兄弟子章节"),
        "own_only 编辑父章节必须保留所有子章节：{after_parent_edit}"
    );

    // 解锁 P 后 AI 可以编辑 C。
    pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(
            json!({"path":"pm/artifacts/lock.md","action":"set_lock","anchor":"P","locked":false}),
        ),
    )
    .unwrap();
    let replaced = project.call("doc_edit", json!({"path":"pm/artifacts/lock.md","action":"replace_section","anchor":"C","content":"已解锁内容"}));
    assert_eq!(replaced["changed"], true);
    assert!(
        fs::read_to_string(project.root().join("pm/artifacts/lock.md"))
            .unwrap()
            .contains("已解锁内容")
    );
    assert_eq!(pm_studio::doc::doc_edit_ui(project.root(), &edit(json!({"path":"pm/artifacts/lock.md","action":"set_lock","anchor":"X","locked":true}))).unwrap()["changed"], true);
    let locked = fs::read_to_string(project.root().join("pm/artifacts/lock.md")).unwrap();
    assert!(locked.contains("## [X] 其他 <!-- pm:locked -->"));
}

const REBASE_DOC: &str = "# 文档\n\n## [R01] 规则一\n- **status**: decided\n- **source_refs**: user\n- **actor**: 用户\n- **precondition**: 前置一\n- **decision**: 决定一\n- **effect**: 效果一\n- **failure**: 失败一\n\n## [R02] 规则二\n- **status**: decided\n- **source_refs**: user\n- **actor**: 用户\n- **precondition**: 前置二\n- **decision**: 决定二\n- **effect**: 效果二\n- **failure**: 失败二\n";

#[test]
fn doc_rebase_conflict_undo_isolation_and_interrupted_checkpoint_hold() {
    let project = DocProject::new();
    project.write("pm/artifacts/rebase.md", REBASE_DOC);
    let original_digest =
        project.call("doc_read", json!({"path":"pm/artifacts/rebase.md"}))["file_digest"]
            .as_str()
            .unwrap()
            .to_owned();

    // AI 改 R02。
    let ai = project.call("doc_edit", json!({
        "path":"pm/artifacts/rebase.md","action":"replace_section","anchor":"R02",
        "content":"- **status**: decided\n- **source_refs**: user\n- **actor**: 用户\n- **precondition**: 前置二\n- **decision**: AI 修改的决定二\n- **effect**: 效果二\n- **failure**: 失败二",
        "owner":"ai","actor_id":"agent-a","group_id":"g-1","summary":"AI 改 R02"
    }));
    assert_eq!(ai["changed"], true);
    // AI 通道严禁伪造 owner=human。
    let spoof = project.error(
        "doc_edit",
        json!({
            "path":"pm/artifacts/rebase.md","action":"replace_section","anchor":"R01",
            "content":"伪造人类","owner":"human"
        }),
    );
    assert_eq!(spoof["code"], "INVALID_INPUT");

    // 人类（通过人工 UI 通道）持有旧 expected_digest 改另一个章节 R01 → 自动 rebase 成功，双方修改保留。
    let human = pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(json!({
            "path":"pm/artifacts/rebase.md","action":"replace_section","anchor":"R01","expected_digest":original_digest,
            "content":"- **status**: decided\n- **source_refs**: user\n- **actor**: 用户\n- **precondition**: 前置一\n- **decision**: 人类修改的决定一\n- **effect**: 效果一\n- **failure**: 失败一",
            "owner":"human","actor_id":"human-1","summary":"人类改 R01"
        })),
    )
    .unwrap();
    assert_eq!(human["rebased"], true);
    let text = fs::read_to_string(project.root().join("pm/artifacts/rebase.md")).unwrap();
    assert!(text.contains("人类修改的决定一") && text.contains("AI 修改的决定二"));

    // AI 调用 undo 不能伪造 owner=human，且默认 undo 只能针对 AI 自身（不碰人类）。
    let spoof_undo = project.error(
        "doc_edit",
        json!({"path":"pm/artifacts/rebase.md","action":"undo","owner":"human"}),
    );
    assert_eq!(spoof_undo["code"], "INVALID_INPUT");

    // 人类 undo（通过人工 UI 通道）只撤最新 human 条目，不碰 AI：回到「AI 改 R02、R01 原文」的状态。
    let undone = pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(json!({"path":"pm/artifacts/rebase.md","action":"undo","owner":"human"})),
    )
    .unwrap();
    assert_eq!(undone["undone"], true);
    let text = fs::read_to_string(project.root().join("pm/artifacts/rebase.md")).unwrap();
    assert!(!text.contains("人类修改的决定一"));
    assert!(
        text.contains("AI 修改的决定二"),
        "human undo 不应撤 AI 的改动"
    );
    let after_undo = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/rebase.md","mode":"history"}),
    );
    assert!(
        after_undo["history"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["owner"] == "human" && e["undone"] == true)
    );

    // 同一章节被并发修改：旧的 expected_digest 必须 REVISION_CONFLICT。
    let before = project.call("doc_read", json!({"path":"pm/artifacts/rebase.md"}))["file_digest"]
        .as_str()
        .unwrap()
        .to_owned();
    project.call("doc_edit", json!({"path":"pm/artifacts/rebase.md","action":"replace_section","anchor":"R01","content":"决定一 AI 再改","owner":"ai","actor_id":"agent-a"}));
    let conflict = pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(json!({"path":"pm/artifacts/rebase.md","action":"replace_section","anchor":"R01","content":"冲突内容","expected_digest":before,"owner":"human"})),
    )
    .unwrap_err();
    assert_eq!(conflict.code, "REVISION_CONFLICT");

    // interrupted：AI 同 group 第 1 步 → 人类插改 → 同 group 第 2 步，则 interrupted 且 undo_group 拒绝。
    let step1 = project.call("doc_edit", json!({"path":"pm/artifacts/rebase.md","action":"replace_section","anchor":"R01","content":"AI g2 第 1 步","owner":"ai","actor_id":"agent-b","group_id":"g-2"}));
    assert_eq!(step1["changed"], true);
    pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(json!({"path":"pm/artifacts/rebase.md","action":"replace_section","anchor":"R02","content":"人类中途改 R02","owner":"human","actor_id":"human-1"})),
    )
    .unwrap();
    project.call("doc_edit", json!({"path":"pm/artifacts/rebase.md","action":"replace_section","anchor":"R01","content":"AI g2 第 2 步","owner":"ai","actor_id":"agent-b","group_id":"g-2"}));
    let history = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/rebase.md","mode":"history"}),
    );
    let cp = history["checkpoints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["group_id"] == "g-2")
        .unwrap();
    assert_eq!(cp["interrupted"], true, "{cp}");
    let blocked = project.error("doc_edit", json!({"path":"pm/artifacts/rebase.md","action":"undo_group","group_id":"g-2","actor_id":"agent-b"}));
    assert_eq!(blocked["code"], "UNDO_CONFLICT");
    let text_after = fs::read_to_string(project.root().join("pm/artifacts/rebase.md")).unwrap();
    assert!(
        text_after.contains("人类中途改 R02"),
        "undo_group 拒绝时保留人类修改"
    );
    let accepted = project.call(
        "doc_edit",
        json!({"path":"pm/artifacts/rebase.md","action":"accept_group","group_id":"g-2"}),
    );
    assert_eq!(accepted["accepted"], true);
    assert_eq!(
        fs::read_to_string(project.root().join("pm/artifacts/rebase.md")).unwrap(),
        text_after
    );
}

#[test]
fn doc_tables_comments_batch_and_upsert_rule_are_atomic() {
    let project = DocProject::new();
    let text = "# T\n\n## [TBL] 表格\n\n说明\n\n| 名称 | 值 |\n| --- | --- |\n| A | 1 |\n| B | 2 |\n\n## [R03] 现有\n正文\n";
    project.write("pm/artifacts/table.md", text);
    let digest_before =
        project.call("doc_read", json!({"path":"pm/artifacts/table.md"}))["file_digest"].clone();
    let table = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/table.md","mode":"section","anchors":["TBL"]}),
    );
    assert_eq!(table["tables"][0]["headers"][0], "名称");
    assert_eq!(table["tables"][0]["rows"][0][1], "1");
    project.call("doc_edit", json!({"path":"pm/artifacts/table.md","action":"edit_table_cell","anchor":"TBL","table_index":0,"row":0,"column":1,"value":"99"}));
    assert!(
        fs::read_to_string(project.root().join("pm/artifacts/table.md"))
            .unwrap()
            .contains("99")
    );
    project.call("doc_edit", json!({"path":"pm/artifacts/table.md","action":"upsert_table_row","anchor":"TBL","table_index":0,"row":2,"values":["C","3"]}));
    let table2 = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/table.md","mode":"section","anchors":["TBL"]}),
    );
    assert_eq!(table2["tables"][0]["rows"].as_array().unwrap().len(), 3);
    project.call("doc_edit", json!({"path":"pm/artifacts/table.md","action":"delete_table_row","anchor":"TBL","table_index":0,"row":1}));
    let table3 = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/table.md","mode":"section","anchors":["TBL"]}),
    );
    assert_eq!(table3["tables"][0]["rows"].as_array().unwrap().len(), 2);

    // comment add 不改正文摘要。
    let before_comment =
        project.call("doc_read", json!({"path":"pm/artifacts/table.md"}))["file_digest"].clone();
    let comment = project.call("doc_edit", json!({"path":"pm/artifacts/table.md","action":"comment_add","anchor":"TBL","text":"这里需要确认"}));
    assert_eq!(comment["file_digest"], before_comment);
    let comments = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/table.md","mode":"comments"}),
    );
    assert_eq!(comments["comments"].as_array().unwrap().len(), 1);
    let comment_id = comments["comments"][0]["id"].as_str().unwrap().to_owned();
    let resolved = project.call(
        "doc_edit",
        json!({"path":"pm/artifacts/table.md","action":"comment_resolve","comment_id":comment_id}),
    );
    assert_eq!(resolved["comment"]["resolved"], true);
    project.call(
        "doc_edit",
        json!({"path":"pm/artifacts/table.md","action":"comment_delete","comment_id":comment_id}),
    );
    assert_eq!(
        project.call(
            "doc_read",
            json!({"path":"pm/artifacts/table.md","mode":"comments"})
        )["comments"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // batch 原子：第 2 步合法、第 3 步非法 -> 原稿完全不变。
    let snapshot = fs::read_to_string(project.root().join("pm/artifacts/table.md")).unwrap();
    let error = project.error(
        "doc_edit",
        json!({"path":"pm/artifacts/table.md","action":"batch","ops":[
            {"action":"replace_section","anchor":"R03","content":"第一条成功"},
            {"action":"replace_section","anchor":"NOPE","content":"不存在"}
        ]}),
    );
    assert_eq!(error["code"], "ANCHOR_NOT_FOUND");
    assert_eq!(
        fs::read_to_string(project.root().join("pm/artifacts/table.md")).unwrap(),
        snapshot
    );

    // upsert_rule 生成 8 字段规则块，可被投影，且标题行下不出现重复标题文本。
    let upsert = project.call(
        "doc_edit",
        json!({"path":"pm/artifacts/table.md","action":"upsert_rule","rule":{
            "id":"R09","title":"审批规则","status":"decided","source_refs":["user"],
            "actor":"用户","precondition":"前","decision":"新决定","effect":"效果","failure":"失败"
        }}),
    );
    assert_eq!(upsert["changed"], true);
    let raw_table = fs::read_to_string(project.root().join("pm/artifacts/table.md")).unwrap();
    assert!(raw_table.contains("### [R09] 审批规则\n- **status**: decided"));
    assert_eq!(
        raw_table.matches("审批规则").count(),
        1,
        "upsert_rule 不应重复写标题行：{raw_table}"
    );
    let contract = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/table.md","mode":"contract"}),
    );
    assert!(
        contract["rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "R09")
    );
    assert_eq!(
        contract["rules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "R09")
            .unwrap()["decision"],
        "新决定"
    );
    assert_ne!(
        digest_before,
        project.call("doc_read", json!({"path":"pm/artifacts/table.md"}))["file_digest"].clone()
    );
}

#[test]
fn doc_compile_contract_reports_duplicate_missing_and_unresolved_diagnostics() {
    let project = DocProject::new();
    let bad = "# 坏文档\n\n## [R01] 一\n- status: decided\n- source_refs: user\n- actor: u\n- precondition: p\n- decision: d\n- effect: e\n\n## [R01] 二\n- **status**: decided\n- **source_refs**: user\n- **actor**: u\n- **precondition**: p\n- **decision**: d\n- **effect**: e\n- **failure**: f\n\n## [R02] 待定\n- **status**: unresolved\n- **source_refs**: user\n- **actor**: u\n- **precondition**: p\n- **decision**: d\n- **effect**: e\n- **failure**: f\n";
    project.write("pm/artifacts/bad.md", bad);
    let result = project.call(
        "doc_compile_contract",
        json!({"path":"pm/artifacts/bad.md","write":true}),
    );
    let codes: Vec<&str> = result["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["code"].as_str())
        .collect();
    assert!(codes.contains(&"DUPLICATE_RULE_ID"));
    assert!(codes.contains(&"MISSING_RULE_FIELD"));
    assert!(codes.contains(&"UNRESOLVED_RULE"));
    assert_eq!(result["fatal"], true);
    assert_eq!(result["written"], false);
    assert!(!project.root().join("pm/artifacts/bad.rules.json").exists());
}

#[test]
fn v45_ui_doc_edit_silently_syncs_contract_without_rollback_on_warning() {
    let project = DocProject::new();
    project.write("pm/artifacts/prd-auth.md", PRD);
    let edited = pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(json!({
            "path":"pm/artifacts/prd-auth.md", "action":"replace_section", "anchor":"R02",
            "content":"- **status**: assumed\n- **source_refs**: src-user-02\n- **actor**: 已登录用户\n- **precondition**: 用户在登录前被重定向到登录页\n- **decision**: 登录成功后回到原页面并保留筛选\n- **effect**: 进入原目标页\n- **failure**: 原页面不可用时回到首页",
            "owner":"human", "summary":"v4.5 自动同步测试"
        })),
    )
    .unwrap();
    assert_eq!(edited["changed"], true);
    assert_eq!(edited["contract_sync"]["synced"], true);
    assert_eq!(edited["contract_sync"]["rule_count"], 2);
    assert_eq!(edited["contract_sync"]["warning"], serde_json::Value::Null);
    assert!(
        project
            .root()
            .join("pm/artifacts/prd-auth.rules.json")
            .is_file()
    );
    let contract = project.call(
        "doc_compile_contract",
        json!({"path":"pm/artifacts/prd-auth.md","write":false}),
    );
    assert_eq!(contract["written"], false);
    assert_eq!(contract["rule_count"], 2);

    let broken = pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(json!({
            "path":"pm/artifacts/prd-auth.md", "action":"replace_section", "anchor":"R02",
            "content":"- **status**: assumed\n- **decision**: 少字段但必须保存",
            "owner":"human", "summary":"残缺规则不阻断人工保存"
        })),
    )
    .unwrap();
    assert_eq!(broken["changed"], true);
    assert_eq!(broken["contract_sync"]["synced"], false);
    assert!(
        broken["contract_sync"]["warning"]
            .as_str()
            .is_some_and(|text| text.contains("未同步"))
    );
    assert!(
        fs::read_to_string(project.root().join("pm/artifacts/prd-auth.md"))
            .unwrap()
            .contains("少字段但必须保存")
    );
}

#[test]
fn v45_studio_doc_diff_tracks_section_delta_and_resets_baseline() {
    let project = DocProject::new();
    project.write("pm/artifacts/prd-auth.md", PRD);
    let first =
        pm_studio::doc::studio_doc_diff(project.root(), "pm/artifacts/prd-auth.md").unwrap();
    assert_eq!(first["has_diff"], false);
    assert_eq!(first["baseline_created"], true);
    let sidecars = fs::read_dir(project.root().join(".pm-studio/docs"))
        .unwrap()
        .filter_map(Result::ok)
        .flat_map(|entry| fs::read_dir(entry.path()).unwrap().filter_map(Result::ok))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert!(sidecars.iter().any(|name| name == "sync-baseline.json"));

    pm_studio::doc::doc_edit_ui(
        project.root(),
        &edit(json!({
            "path":"pm/artifacts/prd-auth.md", "action":"replace_section", "anchor":"R02",
            "content":"- **status**: assumed\n- **source_refs**: src-user-02\n- **actor**: 已登录用户\n- **precondition**: 用户在登录前被重定向到登录页\n- **decision**: 登录成功后回到原页面并保留筛选\n- **effect**: 进入原目标页\n- **failure**: 原页面不可用时回到首页",
            "owner":"human"
        })),
    )
    .unwrap();
    let changed =
        pm_studio::doc::studio_doc_diff(project.root(), "pm/artifacts/prd-auth.md").unwrap();
    assert_eq!(changed["has_diff"], true);
    assert!(
        changed["changed_sections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|section| section["anchor"] == "R02")
    );
    assert!(changed["added_lines"].as_u64().unwrap() >= 1);
    assert!(changed["changed_sections"][0]["hunks"][0]["before"].is_string());
    let reset =
        pm_studio::doc::studio_doc_baseline_reset(project.root(), "pm/artifacts/prd-auth.md")
            .unwrap();
    assert_eq!(reset["reset"], true);
    let after =
        pm_studio::doc::studio_doc_diff(project.root(), "pm/artifacts/prd-auth.md").unwrap();
    assert_eq!(after["has_diff"], false);
}

const V481_SLICE_PRD: &str = r#"# 切片测试 PRD

## 总览

公共背景与状态机说明，不属于任何单个页面。

## 页面 A（a.html）
<!-- pm:board=a.html -->

### 用户故事
用户故事 A 独有内容。

### 关联规则
- 关联规则：`R01`、`R02`

## 页面 B（b.html）
<!-- pm:board=b.html -->

页面 B 独有内容。关联规则：`R03`

## 规则明细

### [R01-alpha] 规则一
- **status**: decided
- **source_refs**: user
- **actor**: 用户
- **precondition**: 已登录
- **decision**: 允许操作
- **effect**: 操作成功
- **failure**: 拒绝访问

### [R02-beta] 规则二
- **status**: decided
- **source_refs**: user
- **actor**: 用户
- **precondition**: 有权限
- **decision**: 显示数据
- **effect**: 数据可见
- **failure**: 显示空态

### [R03-gamma] 规则三
- **status**: assumed
- **source_refs**: user
- **actor**: 用户
- **precondition**: 连接正常
- **decision**: 返回结果
- **effect**: 得到反馈
- **failure**: 提示重试
"#;

#[test]
fn board_and_rule_filters_preserve_order_boundaries_and_limits() {
    let project = DocProject::new();
    let path = "pm/artifacts/boards.md";
    let text = V481_SLICE_PRD.replace("用户故事 A 独有内容。", "前缀 XR03 和后缀 R03a 都不是规则编号。\n<!-- pm:board=c.html -->\n<!-- pm:board=a.html -->");
    project.write(path, &text);
    let slice = project.call("doc_read",json!({"path":path,"mode":"slice","boards":["a.html","c.html","missing.html"],"rule_ids":["rule:r02-BETA"]}));
    assert_eq!(
        slice["available_boards"],
        json!(["a.html", "c.html", "b.html"])
    );
    assert_eq!(slice["unmatched_boards"], json!(["missing.html"]));
    assert_eq!(slice["matched_sections"][0]["matched_by"], "board+rule");
    assert_eq!(slice["rule_count"], 2);
    let contract = project.call(
        "doc_read",
        json!({"path":path,"mode":"contract","boards":["c.html","a.html"],"rule_ids":["r01"]}),
    );
    assert_eq!(contract["rules"], slice["matched_rules"]);
    for mode in ["slice", "contract"] {
        let too_many = project.error(
            "doc_read",
            json!({"path":path,"mode":mode,"rule_ids":vec!["R01";33]}),
        );
        assert_eq!(too_many["code"], "INVALID_INPUT");
    }
}

#[test]
fn v481_doc_read_slice_returns_only_board_rules_and_global_budget_and_contract_filters() {
    let project = DocProject::new();
    project.write("pm/artifacts/prd-slice.md", V481_SLICE_PRD);
    let slice = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd-slice.md","mode":"slice","board":"a.html"}),
    );
    assert_eq!(slice["available_boards"], json!(["a.html", "b.html"]));
    assert_eq!(slice["matched_sections"].as_array().unwrap().len(), 1);
    assert!(
        slice["matched_sections"][0]["content"]
            .as_str()
            .unwrap()
            .contains("用户故事 A 独有内容")
    );
    assert!(
        !slice["matched_sections"]
            .to_string()
            .contains("页面 B 独有内容")
    );
    let rule_ids: Vec<&str> = slice["matched_rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|rule| rule["id"].as_str().unwrap())
        .collect();
    assert_eq!(rule_ids, vec!["R01-alpha", "R02-beta"]);
    assert!(
        slice["global_sections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|section| section["title"] == "总览")
    );
    let global_chars = slice["global_chars"].as_u64().unwrap() as usize;
    assert_eq!(
        global_chars,
        slice["global_sections"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|section| section["content"].as_str())
            .map(|content| content.chars().count())
            .sum::<usize>()
    );
    assert!(global_chars <= 4_000);
    assert!(
        serde_json::to_string(&slice["global_sections"])
            .unwrap()
            .len()
            <= 4_000
    );
    assert_eq!(slice["global_truncated"], true);
    assert!(slice["slice_chars"].as_u64().unwrap() < slice["total_chars"].as_u64().unwrap());
    let no_global = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd-slice.md","mode":"slice","board":"a.html","include_global":false}),
    );
    assert_eq!(no_global["global_sections"], json!([]));
    assert_eq!(no_global["global_truncated"], false);
    let by_rule = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd-slice.md","mode":"slice","rule_ids":["R02"]}),
    );
    assert!(
        by_rule["matched_sections"]
            .to_string()
            .contains("页面 A（a.html）")
    );
    assert!(by_rule["matched_sections"].to_string().contains("R02-beta"));
    assert!(
        by_rule["matched_rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|rule| rule["id"] == "R02-beta")
    );
    let all = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd-slice.md","mode":"contract"}),
    );
    assert_eq!(all["rule_count"], 3);
    let board = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd-slice.md","mode":"contract","board":"a.html"}),
    );
    assert_eq!(board["rule_count"], 2);
    assert_eq!(board["rules"][0]["id"], "R01-alpha");
    let one = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd-slice.md","mode":"contract","rule_ids":["R03"]}),
    );
    assert_eq!(one["rules"].as_array().unwrap().len(), 1);
    assert_eq!(one["rules"][0]["id"], "R03-gamma");
}

#[test]
fn v481_doc_edit_default_auto_syncs_contract_and_sync_contract_false_skips() {
    let project = DocProject::new();
    project.write("pm/artifacts/prd-auth.md", PRD);
    let first_content = "- **status**: assumed\n- **source_refs**: src-user-02\n- **actor**: 已登录用户\n- **precondition**: 用户在登录前被重定向到登录页\n- **decision**: 登录成功后回到原页面\n- **effect**: 进入原目标页\n- **failure**: 原页面不可用时回到首页";
    let edited = project.call(
        "doc_edit",
        json!({"path":"pm/artifacts/prd-auth.md","action":"replace_section","anchor":"R02","content":first_content}),
    );
    assert_eq!(edited["changed"], true);
    assert_eq!(edited["contract_sync"]["synced"], true);
    assert_eq!(edited["contract_sync"]["rule_count"], 2);
    assert!(
        project
            .root()
            .join("pm/artifacts/prd-auth.rules.json")
            .is_file()
    );
    let repeat = project.call("doc_edit",json!({"path":"pm/artifacts/prd-auth.md","action":"replace_section","anchor":"R02","content":first_content}));
    assert_eq!(repeat["changed"], false);
    assert_eq!(repeat["entry_count"], edited["entry_count"]);
    let rules_bytes_before =
        fs::read(project.root().join("pm/artifacts/prd-auth.rules.json")).unwrap();
    let skipped = project.call(
        "doc_edit",
        json!({"path":"pm/artifacts/prd-auth.md","action":"replace_section","anchor":"R02","content":"- **status**: assumed\n- **source_refs**: src-user-02\n- **actor**: 已登录用户\n- **precondition**: 用户在登录前被重定向到登录页\n- **decision**: 登录成功后回到原页面并保留筛选\n- **effect**: 进入原目标页\n- **failure**: 原页面不可用时回到首页","sync_contract":false}),
    );
    assert_eq!(skipped["contract_sync"]["synced"], false);
    assert_eq!(
        fs::read(project.root().join("pm/artifacts/prd-auth.rules.json")).unwrap(),
        rules_bytes_before
    );
    assert!(
        fs::read_to_string(project.root().join("pm/artifacts/prd-auth.md"))
            .unwrap()
            .contains("保留筛选")
    );
}

#[test]
fn repeated_headings_keep_anchors_across_explicit_collisions_and_locks() {
    let project = DocProject::new();
    let path = "pm/artifacts/retries.md";
    let hash = pm_studio::contracts::digest("撤单 / 异常处理".as_bytes());
    let base = format!("sec-{}", &hash[..10]);
    let text = format!(
        "# 撤单\n## 异常处理\n### 说明 <!-- pm:locked -->\n保留\n## [{base}-2] 保留编号\n## 异常处理\n可修改\n## [{base}-4] 另一处\n## 异常处理\n末节\n"
    );
    project.write(path, &text);
    let outline = project.call("doc_read", json!({"path":path}));
    let sections = &outline["sections"];
    assert_eq!(sections[1]["anchor"], base);
    assert_eq!(sections[1]["effective_locked"], true);
    assert_eq!(sections[1]["line_end"], 4);
    assert_eq!(sections[4]["anchor"], format!("{base}-3"));
    assert!(sections[4].get("effective_locked").is_none());
    assert_eq!(sections[6]["anchor"], format!("{base}-5"));
    let last = project.call(
        "doc_read",
        json!({"path":path,"mode":"section","anchor":format!("{base}-5")}),
    );
    assert_eq!(last["sections"][0]["content"], "## 异常处理\n末节\n");
    let error = project.error(
        "doc_read",
        json!({"path":path,"mode":"section","anchor":format!("{base}-6")}),
    );
    assert_eq!(error["code"], "ANCHOR_NOT_FOUND");
}

#[test]
fn nested_table_coordinates_edit_only_the_selected_feature() {
    let project = DocProject::new();
    let path = "pm/artifacts/feature-list.md";
    let text = "# 范围\n| 字段 | 值 |\n|---|---|\n| 状态 | 正常 |\n\n## [items] 功能\n\n| 字段 | 值 |\n|---|---|\n| 备注 | 保留 |\n\n| ID | 端 | 功能 | 关联 |\n|---|---|---|---|\n| F01 | Web | 退款 | story:US01 |\n\n### [story] 故事\n\n| 故事ID | 用户故事 | 验收标准 |\n|---|---|---|\n| US01 | 撤单 | 只退一次 |\n\n## [other] 附录\n| ID | 端 | 功能 |\n|---|---|---|\n| F02 | Web | 排班 |\n";
    project.write(path, text);
    let list = project.call("doc_read", json!({"path":path,"mode":"features"}));
    assert_eq!(list["total_features"], 1);
    assert_eq!(list["story_anchor"], "story");
    assert_eq!(list["story_table_index"], 0);
    assert_eq!(list["stories"][0]["feature_ids"], json!(["F01"]));
    assert_eq!(list["feature_anchor"], "items");
    assert_eq!(list["feature_table_index"], 1);
    project.call("doc_edit", json!({"path":path,"action":"edit_table_cell","anchor":list["feature_anchor"],"table_index":list["feature_table_index"],"row":0,"column":2,"value":"退款复核"}));
    let updated = project.call("doc_read", json!({"path":path,"mode":"features"}));
    assert_eq!(updated["features"][0]["name"], "退款复核");
    let body = fs::read_to_string(project.root().join(path)).unwrap();
    assert!(body.contains("| 备注 | 保留 |"));
    assert!(body.contains("| F02 | Web | 排班 |"));
}

#[test]
fn bundle_matches_individual_views_after_same_size_rewrite_and_duplicate_anchors() {
    let project = DocProject::new();
    let path = "pm/artifacts/returns.md";
    let mut text = String::from("# 撤单\n## [again] 第一次\n原文\n");
    for i in 0..20 {
        text.push_str(&format!("## [step-{i}] 验收\n第 {i} 步\n"));
    }
    text.push_str("## [again] 第二次\n同名\n");
    project.write(path, &text);
    let first = pm_studio::doc::studio_doc_bundle(project.root(), path).unwrap();
    assert_eq!(first["diff"]["baseline_created"], true);
    project.call(
        "doc_edit",
        json!({"path":path,"action":"comment_add","anchor":"step-18","text":"核对期限"}),
    );
    project.write(path, &text.replace("原文", "新稿"));
    let next = pm_studio::doc::studio_doc_bundle(project.root(), path).unwrap();
    assert_ne!(first["file_digest"], next["file_digest"]);
    assert_eq!(next["diff"]["has_diff"], true);
    assert_eq!(
        next["diff"],
        pm_studio::doc::studio_doc_diff(project.root(), path).unwrap()
    );
    assert_eq!(next["sections"][20]["comment_count"], 1);
    assert_eq!(next["sections"][1], next["sections"][22]);
    assert!(
        next["sections"][1]["content"]
            .as_str()
            .unwrap()
            .contains("新稿")
    );
    for mode in ["outline", "contract", "comments", "history"] {
        assert_eq!(
            next[mode],
            project.call("doc_read", json!({"path":path,"mode":mode}))
        );
    }
    let anchors: Vec<_> = next["outline"]["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["anchor"])
        .collect();
    let full = json!({"path":path,"mode":"section","anchors":anchors});
    assert_eq!(project.error("doc_read", full)["code"], "INVALID_INPUT");
    let mut sections = Vec::new();
    for chunk in anchors.chunks(16) {
        let view = project.call(
            "doc_read",
            json!({"path":path,"mode":"section","anchors":chunk}),
        );
        sections.extend_from_slice(view["sections"].as_array().unwrap());
    }
    assert_eq!(next["sections"], json!(sections));
}

#[test]
fn frontmatter_handles_crlf_invalid_and_unterminated_headers() {
    use pm_studio::doc::{document_doc_type, document_template};
    let project = DocProject::new();
    let path = "pm/artifacts/header.md";
    for (text, valid) in [
        (
            "---\r\ntemplate: prd-full\r\ndoc_type: prd\r\n---\r\n# 说明\r\n",
            true,
        ),
        ("---\ntemplate: prd-full\ndoc_type: prd\n---", true),
        (
            "---\ntemplate: prd-full\ndoc_type: prd\n# 缺少结束标记",
            false,
        ),
        ("---\ntemplate: [\n---\n# 无效", false),
        ("# 说明\n---\ntemplate: prd-full\n---", false),
    ] {
        project.write(path, text);
        let outline = project.call("doc_read", json!({"path":path}));
        assert_eq!(
            document_template(text).as_deref(),
            valid.then_some("prd-full")
        );
        assert_eq!(document_doc_type(text).as_deref(), valid.then_some("prd"));
        assert_eq!(outline["doc_type"].as_str(), valid.then_some("prd"));
    }
}

#[test]
fn v46_studio_doc_bundle_returns_all_read_models_in_one_call() {
    let project = DocProject::new();
    project.write("pm/artifacts/prd-auth.md", PRD);
    let bundle =
        pm_studio::doc::studio_doc_bundle(project.root(), "pm/artifacts/prd-auth.md").unwrap();
    assert_eq!(bundle["file_digest"].as_str().unwrap().len(), 64);
    assert_eq!(bundle["file_digest"], bundle["outline"]["file_digest"]);
    assert_eq!(
        bundle["sections"].as_array().unwrap().len(),
        bundle["outline"]["sections"].as_array().unwrap().len()
    );
    assert!(
        bundle["sections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|section| section["anchor"] == "R01" && section["content"].as_str().is_some())
    );
    assert_eq!(bundle["contract"]["rule_count"], 2);
    assert!(bundle["comments"]["comments"].is_array());
    assert!(bundle["history"]["entries"].is_array());
    assert_eq!(bundle["diff"]["has_diff"], false);
}

#[test]
fn v46_template_prd_board_binding_gate_is_explicit_only_and_names_missing_page() {
    let project = DocProject::new();
    let template = PRD.replacen(
        "doc_id: prd-auth-v1",
        "doc_id: prd-auth-v1\ntemplate: prd-feature",
        1,
    );
    project.write("pm/artifacts/prd-template.md", &template);
    project.write(
        "pm/manifests/proto.json",
        &json!({
            "schema_version": 3,
            "id": "proto",
            "kind": "prototype",
            "path": "pm/artifacts/proto/home.html",
            "input_digests": {},
            "artifact_digest": "0".repeat(64),
            "required_checks": [],
            "reports": [],
            "prototype_pages": {"home": "pm/artifacts/proto/home.html"}
        })
        .to_string(),
    );
    let blocked = project.call(
        "doc_compile_contract",
        json!({"path":"pm/artifacts/prd-template.md","write":true}),
    );
    assert_eq!(blocked["fatal"], true);
    assert_eq!(blocked["written"], false);
    assert!(
        blocked["diagnostics"]
            .to_string()
            .contains("PRD_BOARD_UNBOUND")
    );
    assert!(blocked["diagnostics"].to_string().contains("home.html"));

    let bound = template.replacen("## 背景\n", "## 背景\n\n<!-- pm:board=home.html -->\n", 1);
    project.write("pm/artifacts/prd-template.md", &bound);
    let passed = project.call(
        "doc_compile_contract",
        json!({"path":"pm/artifacts/prd-template.md","write":true}),
    );
    assert_eq!(passed["fatal"], false);
    assert_eq!(passed["written"], true);
    assert!(
        !passed["diagnostics"]
            .to_string()
            .contains("PRD_BOARD_UNBOUND")
    );

    // 未声明 template 的自由文档不触发新门禁，也不写坏原稿。
    project.write("pm/artifacts/free.md", PRD);
    let free = project.call(
        "doc_compile_contract",
        json!({"path":"pm/artifacts/free.md","write":false}),
    );
    assert!(
        !free["diagnostics"]
            .to_string()
            .contains("PRD_BOARD_UNBOUND")
    );

    // 显式模板 + 缺字段：复用既有诊断并阻断。
    project.write(
        "pm/artifacts/prd-bad-template.md",
        "---\ntemplate: prd-feature\n---\n# 模板坏文档\n\n## [R01] 缺字段\n- **status**: decided\n- **source_refs**: src\n- **actor**: u\n- **precondition**: p\n- **decision**: d\n- **effect**: e\n",
    );
    let bad = project.call(
        "doc_compile_contract",
        json!({"path":"pm/artifacts/prd-bad-template.md","write":false}),
    );
    assert_eq!(bad["fatal"], true);
    assert!(
        bad["diagnostics"]
            .to_string()
            .contains("MISSING_RULE_FIELD")
    );
}

#[test]
fn v461_doc_read_outline_omits_duplicate_and_default_zero_flags() {
    let project = DocProject::new();
    project.write(
        "pm/artifacts/prd-auth.md",
        &format!("{PRD}\n## 备注\n普通说明。\n"),
    );
    let outline = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd-auth.md","mode":"outline"}),
    );
    assert!(outline.get("outline").is_none());
    let sections = outline["sections"].as_array().unwrap();
    assert!(!sections.is_empty());
    let plain = sections
        .iter()
        .find(|s| s["title"] == "备注")
        .expect("expected plain section");
    assert!(plain.get("is_rule").is_none());
    assert!(plain.get("locked").is_none());
    assert!(plain.get("effective_locked").is_none());
    assert!(plain.get("comment_count").is_none());
    let rule = sections.iter().find(|s| s["anchor"] == "R01").unwrap();
    assert_eq!(rule["is_rule"], true);
}

#[test]
fn v47_doc_edit_strips_duplicate_first_heading_for_replace_and_insert() {
    let project = DocProject::new();
    project.write(
        "pm/artifacts/heading.md",
        "# 标题\n\n## [Intro] 介绍\n\n旧内容\n\n## [Other] 其他\n\n其他内容\n",
    );
    project.call(
        "doc_edit",
        json!({"path":"pm/artifacts/heading.md","action":"replace_section","anchor":"Intro","title":"新介绍","content":"## [Intro] 新介绍\n\n新内容"}),
    );
    let text = fs::read_to_string(project.root().join("pm/artifacts/heading.md")).unwrap();
    assert_eq!(text.matches("## [Intro] 新介绍").count(), 1);
    assert!(text.contains("## [Intro] 新介绍\n\n新内容"));

    project.call(
        "doc_edit",
        json!({"path":"pm/artifacts/heading.md","action":"replace_section","anchor":"Intro","title":"最终介绍","content":"\n## 最终介绍\n\n最终内容"}),
    );
    let text = fs::read_to_string(project.root().join("pm/artifacts/heading.md")).unwrap();
    assert_eq!(text.matches("最终介绍").count(), 1);
    assert!(text.contains("## [Intro] 最终介绍\n\n最终内容"));

    project.call(
        "doc_edit",
        json!({"path":"pm/artifacts/heading.md","action":"insert_section","new_anchor":"Appendix","title":"附录","content":"## [Appendix] 附录\n\n- 条目"}),
    );
    let text = fs::read_to_string(project.root().join("pm/artifacts/heading.md")).unwrap();
    assert_eq!(text.matches("## [Appendix] 附录").count(), 1);
    let outline = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/heading.md","mode":"outline"}),
    );
    assert!(
        outline["sections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["anchor"] == "Appendix")
    );
}

// ─────────────────────── v4.9：用户故事 × 多端功能清单 / Mermaid 流程图 ───────────────────────

const V49_FEATURE_LIST: &str = r#"---
doc_type: feature-list
doc_id: feature-list
template: feature-list
---
# 用户故事与功能清单

## 用户故事

| 故事 ID | 角色 | 用户故事 | 验收标准（AC） | 优先级 | 状态 |
| --- | --- | --- | --- | --- | --- |
| US01 | 调度员 | 作为调度员，我希望快速创建并派发作业看护任务，以便现场人员按时接单执行 | 1. 选票与等待点后可提交 2. 现场端实时收到任务 | P0 | 进行中 |
| US02 | 现场人员 | 作为现场人员，我希望接单并打卡 | 1. 能接单 2. 能打卡 | P1 | 待开始 |

## 功能清单

| ID | 端 | 模块 | 功能 / 子功能 | 一句话说明 | 优先级 | 关联 | 状态 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F01 | Web | 作业看护 | 创建作业看护任务 | 选票后提交 | P0 | story:US01; board:create.html; rules:R01-create,R02-wait; prd:#sec-create; next:H5:F08 | 待开始 |
| F01.1 | Web | 作业看护/创建 | 等待点选择 | 在地图选择等待点 | P1 | story:US01; board:create.html | 待开始 |
| F08 | H5 | 现场接单 | 现场接单与打卡 | 接单并打卡 | P0 | story:US01; board:h5-checkin.html; prev:Web:F01 | 待开始 |
| F09 | 通用 | 公共 | 登录 | 手机号登录 | P1 | story:US02 | 待开始 |
"#;

const V49_SLICE_PRD: &str = r#"---
doc_type: prd
doc_id: work-watch
---
# 作业看护 PRD

## 总览

作业看护总览说明：审批、派发与执行在同一条链路上闭环。

## 页面：创建作业看护任务

<!-- pm:board=create.html -->

### [R01-create] 创建前校验
- **status**: decided
- **source_refs**: src-01
- **actor**: 调度员
- **precondition**: 已选票
- **decision**: 选票后方可提交
- **effect**: 创建成功
- **failure**: 提示缺项

### [R02-wait] 等待点选择
- **status**: decided
- **source_refs**: src-02
- **actor**: 调度员
- **precondition**: 已进入创建页
- **decision**: 可在地图选择等待点
- **effect**: 保存等待点
- **failure**: 提示重选

### [R09-untracked] 未登记的新规则
- **status**: decided
- **source_refs**: src-09
- **actor**: 调度员
- **precondition**: 提交
- **decision**: 新规则兜底扫描
- **effect**: 进入 matched_rules
- **failure**: 无

## 页面：现场接单

<!-- pm:board=h5-checkin.html -->

### [R08-checkin] 现场接单
- **status**: decided
- **source_refs**: src-08
- **actor**: 现场人员
- **precondition**: 收到任务
- **decision**: 可接单与打卡
- **effect**: 回执提交
- **failure**: 提示重试

## 页面：其他

<!-- pm:board=other.html -->

### [R07-other] 其他页面规则
- **status**: decided
- **source_refs**: src-07
- **actor**: 其他人
- **precondition**: 无
- **decision**: 其他规则
- **effect**: 其他
- **failure**: 其他
"#;

const V49_FLOW_DOC: &str = r#"---
doc_type: business-flow
doc_id: business-flow
template: business-flow
---
# 业务流程图

## 主业务流程图
<!-- pm:stories=US01 -->
<!-- pm:boards=create.html,h5-checkin.html -->

```mermaid
flowchart LR
  subgraph Web端
    A[创建作业看护任务] --> B[提交校验]
  end
  subgraph H5端
    C[现场接单与打卡] --> D[提交回执]
  end
  B --> C
```

## 异常与状态流转
<!-- pm:stories=US01,US02 -->

```mermaid
stateDiagram-v2
  [*] --> 待接单
  待接单 --> 执行中: 接单
```
"#;

#[test]
fn v49_doc_read_features_parses_scrum_links_and_filters_by_platform_story_priority_module() {
    let project = DocProject::new();
    project.write("pm/artifacts/feature-list.md", V49_FEATURE_LIST);
    let all = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/feature-list.md","mode":"features"}),
    );
    assert_eq!(all["total_stories"], 2);
    assert_eq!(all["total_features"], 4);
    assert_eq!(all["matched_features"], 4);
    assert_eq!(all["by_platform"]["Web"], 2);
    assert_eq!(all["by_platform"]["H5"], 1);
    assert_eq!(all["by_platform"]["通用"], 1);
    let feature = all["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "F01")
        .unwrap();
    assert_eq!(feature["links"]["stories"], json!(["US01"]));
    assert_eq!(feature["links"]["boards"], json!(["create.html"]));
    assert_eq!(feature["links"]["rules"], json!(["R01-create", "R02-wait"]));
    assert_eq!(feature["links"]["prd_anchors"], json!(["sec-create"]));
    assert_eq!(feature["links"]["next"][0]["platform"], "H5");
    assert_eq!(feature["links"]["next"][0]["feature_id"], "F08");
    assert_eq!(feature["is_subfeature"], false);
    assert_eq!(
        all["features"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == "F01.1")
            .unwrap()["is_subfeature"],
        true
    );
    let story = all["stories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "US01")
        .unwrap();
    assert!(
        story["acceptance_criteria"]
            .as_str()
            .unwrap()
            .contains("选票")
    );
    assert_eq!(story["feature_ids"], json!(["F01", "F01.1", "F08"]));

    let h5 = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/feature-list.md","mode":"features","platform":"H5"}),
    );
    let ids: Vec<&str> = h5["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"F08") && ids.contains(&"F09"));
    assert!(!ids.contains(&"F01"));
    assert_eq!(h5["matched_features"], 2);
    let h5_only = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/feature-list.md","mode":"features","platform":"H5","include_shared":false}),
    );
    assert_eq!(
        h5_only["features"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["F08"]
    );
    let module = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/feature-list.md","mode":"features","module":"作业看护"}),
    );
    assert_eq!(module["matched_features"], 2);
    assert_eq!(module["features"][0]["id"], "F01");
    let p0 = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/feature-list.md","mode":"features","priority":"P0"}),
    );
    assert_eq!(
        p0["features"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["F01", "F08"]
    );
    let story = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/feature-list.md","mode":"features","story_id":"US01"}),
    );
    assert_eq!(story["matched_features"], 3);
    assert_eq!(story["stories"].as_array().unwrap().len(), 1);
    assert_eq!(story["stories"][0]["id"], "US01");
}

#[test]
fn v49_doc_read_features_tolerates_english_headers_and_platform_aliases() {
    let project = DocProject::new();
    project.write(
        "pm/artifacts/feature-alias.md",
        r#"---
doc_type: feature-list
---
# 英文列名

## 用户故事

| Story ID | Role | User Story | Acceptance Criteria | Priority | Status |
| --- | --- | --- | --- | --- | --- |
| US10 | 访客 | As a visitor I can search | 1. results show | P1 | 待开始 |

## 功能清单

| Feature ID | Platform | Module | Feature | Description | Priority | Links | Status |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F20 | h5 | 搜索 | 搜索框 | 输入关键字即可搜索 | P0 | story:US10; board:search.html | 待开始 |
| F21 | desktop | 搜索 | 首页搜索 | 桌面搜索入口 | P0 | story:US10 | 待开始 |
| F22 | shared | 公共 | 公共栏 | 全局可见 | P1 | story:US10 | 待开始 |
"#,
    );
    let result = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/feature-alias.md","mode":"features"}),
    );
    assert_eq!(result["total_stories"], 1);
    assert_eq!(result["stories"][0]["role"], "访客");
    assert_eq!(
        result["stories"][0]["acceptance_criteria"],
        "1. results show"
    );
    let platforms: Vec<&str> = result["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["platform"].as_str().unwrap())
        .collect();
    assert_eq!(platforms, vec!["H5", "Web", "通用"]);
    assert_eq!(result["features"][0]["links"]["stories"], json!(["US10"]));
    assert_eq!(
        result["features"][0]["links"]["boards"],
        json!(["search.html"])
    );
}

#[test]
fn v49_doc_read_slice_by_story_and_feature_slices_prd_rules_dependencies_and_warnings() {
    let project = DocProject::new();
    project.write("pm/artifacts/prd.md", V49_SLICE_PRD);
    project.write("pm/artifacts/feature-list.md", V49_FEATURE_LIST);
    let slice = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd.md","mode":"slice","story_id":"US01"}),
    );
    assert_eq!(slice["story"]["id"], "US01");
    assert_eq!(slice["story"]["role"], "调度员");
    assert_eq!(slice["matched_features"].as_array().unwrap().len(), 3);
    assert_eq!(slice["feature_doc"], "pm/artifacts/feature-list.md");
    assert_eq!(slice["matched_sections"].as_array().unwrap().len(), 2);
    let section_titles: Vec<&str> = slice["matched_sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|section| section["title"].as_str().unwrap())
        .collect();
    assert!(
        section_titles
            .iter()
            .any(|title| title.contains("创建作业看护任务"))
    );
    assert!(
        section_titles
            .iter()
            .any(|title| title.contains("现场接单"))
    );
    let rule_ids: Vec<&str> = slice["matched_rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|rule| rule["id"].as_str().unwrap())
        .collect();
    assert!(rule_ids.contains(&"R01-create"));
    assert!(rule_ids.contains(&"R02-wait"));
    assert!(rule_ids.contains(&"R08-checkin"));
    assert!(rule_ids.contains(&"R09-untracked"));
    assert!(!rule_ids.contains(&"R07-other"));
    let warnings = slice["index_warnings"].as_array().unwrap();
    assert!(warnings.iter().any(|warning| {
        warning["code"] == "MISSING_RULE_LINK" && warning["rule_id"] == "R09-untracked"
    }));
    let deps = slice["dependency_context"].as_array().unwrap();
    assert!(
        deps.iter()
            .any(|dep| dep["direction"] == "prev" && dep["feature_id"] == "F01")
    );
    assert!(
        deps.iter()
            .any(|dep| dep["direction"] == "next" && dep["feature_id"] == "F08")
    );
    assert!(slice["global_sections"].is_array());
    assert!(
        serde_json::to_string(&slice["global_sections"])
            .unwrap()
            .len()
            <= 4000
    );

    let by_feature = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd.md","mode":"slice","feature_id":"F08","platform":"H5"}),
    );
    assert_eq!(by_feature["matched_features"].as_array().unwrap().len(), 1);
    assert_eq!(by_feature["matched_features"][0]["id"], "F08");
    let deps = by_feature["dependency_context"].as_array().unwrap();
    assert!(
        deps.iter()
            .any(|dep| dep["direction"] == "prev" && dep["feature_id"] == "F01")
    );
    assert_eq!(deps[0]["name"], "创建作业看护任务");
    assert!(
        deps[0]["rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|rule| rule == "R01-create")
    );

    let explicit = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/prd.md","mode":"slice","feature_id":"F01","feature_doc":"pm/artifacts/feature-list.md","include_global":false}),
    );
    assert!(!explicit["global_sections"].as_array().unwrap().len().gt(&0));
    assert_eq!(explicit["matched_features"][0]["id"], "F01");
}

#[test]
fn v49_doc_read_flows_extracts_mermaid_blocks_types_sections_and_bindings() {
    let project = DocProject::new();
    project.write("pm/artifacts/business-flow.md", V49_FLOW_DOC);
    let result = project.call(
        "doc_read",
        json!({"path":"pm/artifacts/business-flow.md","mode":"flows"}),
    );
    assert_eq!(result["total_diagrams"], 2);
    let diagrams = result["diagrams"].as_array().unwrap();
    assert_eq!(diagrams.len(), 2);
    assert_eq!(diagrams[0]["id"], "flow-1");
    assert_eq!(diagrams[0]["index"], 0);
    assert_eq!(diagrams[0]["title"], "主业务流程图");
    assert_eq!(diagrams[0]["diagram_type"], "swimlane");
    assert_eq!(diagrams[0]["diagram_label"], "泳道图");
    assert!(
        diagrams[0]["code"]
            .as_str()
            .unwrap()
            .contains("flowchart LR")
    );
    assert_eq!(
        diagrams[0]["boards"],
        json!(["create.html", "h5-checkin.html"])
    );
    assert_eq!(diagrams[0]["stories"], json!(["US01"]));
    assert!(diagrams[0]["anchor"].as_str().unwrap().len() >= 3);
    assert!(diagrams[0]["heading_line"].as_u64().unwrap() > 0);
    assert!(
        diagrams[0]["line_start"].as_u64().unwrap() < diagrams[0]["line_end"].as_u64().unwrap()
    );
    assert_eq!(diagrams[1]["diagram_type"], "state");
    assert_eq!(diagrams[1]["diagram_label"], "状态流转图");
    assert_eq!(diagrams[1]["stories"], json!(["US01", "US02"]));
    assert_eq!(diagrams[1]["boards"], json!([]));
}

#[test]
fn v49_project_open_summary_adds_compact_features_and_flows() {
    let project = DocProject::new();
    project.write("pm/artifacts/feature-list.md", V49_FEATURE_LIST);
    project.write("pm/artifacts/business-flow.md", V49_FLOW_DOC);
    let opened = project.call("project_open", json!({"initialize": null}));
    let summary = &opened["summary"];
    assert_eq!(summary["features"]["doc"], "pm/artifacts/feature-list.md");
    assert_eq!(summary["features"]["total_stories"], 2);
    assert_eq!(summary["features"]["total_features"], 4);
    assert!(summary["features"]["by_platform"]["Web"].as_u64().unwrap() >= 1);
    assert_eq!(summary["flows"]["total_diagrams"], 2);
    assert_eq!(
        summary["flows"]["docs"],
        json!(["pm/artifacts/business-flow.md"])
    );
    let features = serde_json::to_string(&summary["features"]).unwrap().len();
    let flows = serde_json::to_string(&summary["flows"]).unwrap().len();
    assert!(features + flows < 180, "features={features} flows={flows}");
}

#[test]
fn document_edit_and_undo_commit_original_rules_and_history_together() {
    let project = DocProject::new();
    let path = "pm/artifacts/prd-auth.md";
    let rules = "pm/artifacts/prd-auth.rules.json";
    project.write(path, PRD);
    let changed = PRD
        .split_once("### [R02] 登录成功回跳原页面\n")
        .unwrap()
        .1
        .replace("登录成功后回到原页面", "登录后打开工作台");
    let submit = |input: Value| pm_studio::doc::doc_edit_ui(project.root(), &edit(input)).unwrap();
    let result =
        submit(json!({"path":path,"action":"replace_section","anchor":"R02","content":changed}));
    assert_eq!(result["contract_sync"]["synced"], true);
    assert!(
        fs::read_to_string(project.root().join(rules))
            .unwrap()
            .contains("登录后打开工作台")
    );
    let history = format!(
        ".pm-studio/docs/{}/history.json",
        &pm_studio::contracts::digest(path.as_bytes())[..20]
    );
    let journals = project.root().join(".pm-studio/transactions");
    let files = fs::read_dir(&journals)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(files.len(), 1);
    let mut journal: Value = serde_json::from_slice(&fs::read(files[0].path()).unwrap()).unwrap();
    assert_eq!(journal["receipt"]["paths"], json!([path, rules, history]));
    assert_eq!(journal["request"]["changes"], json!([]));
    let original_revision = journal["receipt"]["revision"].clone();
    // 模拟正文已提交、规则与历史尚未替换时进程退出。
    let changes: Vec<_> = [path, rules, &history]
        .iter()
        .map(|p| json!({"path":p,"content":fs::read_to_string(project.root().join(p)).unwrap()}))
        .collect();
    journal["request"]["changes"] = json!(changes);
    journal["receipt"] = Value::Null;
    fs::remove_file(project.root().join(rules)).unwrap();
    fs::remove_file(project.root().join(&history)).unwrap();
    fs::write(files[0].path(), serde_json::to_vec(&journal).unwrap()).unwrap();
    assert_eq!(
        project.error("doc_compile_contract", json!({"path":path,"write":false}))["code"],
        "RECOVERY_REQUIRED"
    );
    assert!(!project.root().join(rules).exists());
    assert!(!project.root().join(&history).exists());
    assert_eq!(
        Workspace::open(project.root())
            .unwrap()
            .snapshot()
            .unwrap()
            .revision,
        original_revision
    );
    assert_eq!(
        fs::read_to_string(project.root().join(rules)).unwrap(),
        changes[1]["content"]
    );
    assert_eq!(
        fs::read_to_string(project.root().join(&history)).unwrap(),
        changes[2]["content"]
    );
    let undone = submit(json!({"path":path,"action":"undo"}));
    assert_eq!(undone["contract_sync"]["synced"], true);
    assert_eq!(fs::read_to_string(project.root().join(path)).unwrap(), PRD);
    assert!(
        !fs::read_to_string(project.root().join(rules))
            .unwrap()
            .contains("登录后打开工作台")
    );
    let redone = submit(json!({"path":path,"action":"redo"}));
    assert_eq!(redone["contract_sync"]["synced"], true);
    assert_eq!(
        fs::read_to_string(project.root().join(rules)).unwrap(),
        changes[1]["content"]
    );
}

#[test]
fn document_rejects_invalid_history_and_stale_rows_before_overwriting() {
    let project = DocProject::new();
    let path = "pm/artifacts/feature-list.md";
    project.write(path, V49_FEATURE_LIST);
    let model = project.call("doc_read", json!({"path":path,"mode":"features"}));
    let op = json!({"path":path,"action":"edit_table_cell","anchor":model["feature_anchor"],"row":0,"column":0,"value":"F99","expected_digest":model["file_digest"]});
    let newer = V49_FEATURE_LIST.replace("F01", "F09");
    project.write(path, &newer);
    assert_eq!(
        project.error("doc_edit", op.clone())["code"],
        "REVISION_CONFLICT"
    );
    let history = format!(
        ".pm-studio/docs/{}/history.json",
        &pm_studio::contracts::digest(path.as_bytes())[..20]
    );
    project.write(&history, "broken history");
    let mut current = op;
    current["expected_digest"] = json!(pm_studio::contracts::digest(newer.as_bytes()));
    assert_eq!(project.error("doc_edit", current)["code"], "INVALID_INPUT");
    assert_eq!(
        fs::read_to_string(project.root().join(path)).unwrap(),
        newer
    );
    assert_eq!(
        fs::read_to_string(project.root().join(&history)).unwrap(),
        "broken history"
    );
    let ws = Workspace::open(project.root()).unwrap();
    let request = serde_json::from_value(json!({
        "operation_id": "direct-history",
        "expected_revision": ws.snapshot().unwrap().revision,
        "reason": "禁止通用写入修改历史",
        "changes": [{"path":path,"content":"replaced"},{"path":history,"content":"{}"}]
    }))
    .unwrap();
    assert_eq!(ws.commit(request).unwrap_err().code, "PATH_REJECTED");
}

#[test]
fn v50_wp02_prd_template_board_alias_matching_and_extra_dedup() {
    let project = DocProject::new();
    let template = PRD.replacen(
        "doc_id: prd-auth-v1",
        "doc_id: prd-auth-v1\ntemplate: prd-feature",
        1,
    );
    let bound = template.replacen(
        "## 背景\n",
        "## 背景\n\n<!-- pm:board=Index.html -->\n\n<!-- pm:board=detail.html -->\n",
        1,
    );
    project.write("pm/artifacts/prd-template.md", &bound);
    let pages = json!({
        "home": "pm/artifacts/proto/index.html",
        "detail": "pm/artifacts/proto/detail.html"
    });
    project.write(
        "pm/manifests/proto.json",
        &json!({"schema_version":3,"id":"proto","kind":"prototype","path":"pm/artifacts/proto/index.html",
            "input_digests":{}, "artifact_digest":"0".repeat(64), "required_checks":[], "reports":[],
            "prototype_pages": pages})
        .to_string(),
    );
    let workspace = Workspace::open(project.root()).unwrap();
    let board_missing = |diagnostics: Vec<Value>| -> Vec<String> {
        diagnostics
            .iter()
            .filter(|item| item["code"] == "PRD_BOARD_UNBOUND")
            .filter_map(|item| item["file"].as_str().map(str::to_owned))
            .collect()
    };

    // ① 大小写不敏感的别名：Index.html 命中 page_path 的 basename index.html。
    let diagnostics =
        pm_studio::delivery::prd_template_diagnostics(&workspace, "pm/artifacts/prd-template.md")
            .unwrap();
    assert!(
        diagnostics.is_empty(),
        "{}",
        serde_json::Value::Array(diagnostics)
    );

    // ② 删掉 Index.html 注释，只报真实文件名 index.html，不报 page 别名 home.html。
    let unbound = bound.replacen("<!-- pm:board=Index.html -->\n\n", "", 1);
    project.write("pm/artifacts/prd-template.md", &unbound);
    let diagnostics =
        pm_studio::delivery::prd_template_diagnostics(&workspace, "pm/artifacts/prd-template.md")
            .unwrap();
    let missing = board_missing(diagnostics);
    assert_eq!(missing, vec!["index.html".to_owned()]);
    assert!(!missing.iter().any(|item| item == "home.html"));

    // ③ 磁盘旧清单仍含已删除的 legacy.html，同 id extra 重登记后不再报它缺失。
    project.write(
        "pm/manifests/proto.json",
        &json!({"schema_version":3,"id":"proto","kind":"prototype","path":"pm/artifacts/proto/index.html",
            "input_digests":{}, "artifact_digest":"0".repeat(64), "required_checks":[], "reports":[],
            "prototype_pages": {"legacy":"pm/artifacts/proto/legacy.html","home":"pm/artifacts/proto/index.html","detail":"pm/artifacts/proto/detail.html"}})
        .to_string(),
    );
    project.write("pm/artifacts/prd-template.md", &bound);
    let stale =
        pm_studio::delivery::prd_template_diagnostics(&workspace, "pm/artifacts/prd-template.md")
            .unwrap();
    assert_eq!(board_missing(stale), vec!["legacy.html".to_owned()]);

    let extra: pm_studio::delivery::ArtifactManifest = serde_json::from_value(json!({
        "schema_version":3, "id":"proto", "kind":"prototype", "path":"pm/artifacts/proto/index.html",
        "input_digests":{}, "artifact_digest":"0".repeat(64), "required_checks":[], "reports":[],
        "prototype_pages": pages
    }))
    .unwrap();
    let refreshed = pm_studio::delivery::prd_template_diagnostics_with_extra(
        &workspace,
        "pm/artifacts/prd-template.md",
        &extra,
    )
    .unwrap();
    assert!(
        refreshed.is_empty(),
        "{}",
        serde_json::Value::Array(refreshed)
    );
}

#[test]
fn a4_managed_doc_edits_require_current_lease_before_writing_or_renewing() {
    let project = DocProject::new();
    let file = "pm/artifacts/request.md";
    let source = "# 局部变更\n\n## [R01] 审批\n原样\n\n## [R02] 排班\n不涉及\n";
    project.write(file, source);
    let created = project.call(
        "workbench_requests",
        json!({"action":"create", "kind":"doc",
        "prompt":"修改审批说明", "target":{"file":file, "anchor":"R01"}}),
    );
    let request = |action: &str, run: &str| json!({"action":action,"actor":"agent","run_id":run,"id":created["request"]["id"]});
    let edit_for = |run: &str, anchor: &str| json!({"path":file,"action":"replace_section","anchor":anchor,"run_id":run,"content":"更新审批"});
    project.call("workbench_requests", request("claim", "old"));
    let queue = ".pm-studio/workbench/requests.json";
    let mut state: Value =
        serde_json::from_slice(&fs::read(project.root().join(queue)).unwrap()).unwrap();
    state["requests"][0]["lease_expires_at"] = json!(1);
    project.write(queue, &state.to_string());
    assert_eq!(
        project.call("workbench_requests", request("renewByRun", "old"))["renewed"],
        0
    );
    assert_eq!(
        pm_studio::workbench::requests::renew_doc_lease_by_run(project.root(), "old").unwrap(),
        0
    );
    for action in ["renew", "complete", "reject", "claim"] {
        assert_eq!(
            project.error("workbench_requests", request(action, "old"))["code"],
            "REQUEST_NOT_OWNED"
        );
    }
    assert_eq!(
        project.error("doc_edit", edit_for("old", "R01"))["code"],
        "REQUEST_NOT_OWNED"
    );
    project.call("workbench_requests", request("claim", "new"));
    for action in ["renew", "complete", "reject", "release"] {
        assert_eq!(
            project.error("workbench_requests", request(action, "old"))["code"],
            "REQUEST_NOT_OWNED"
        );
    }
    let mut anonymous = edit_for("old", "R01");
    anonymous.as_object_mut().unwrap().remove("run_id");
    for edit in [
        edit_for("old", "R01"),
        anonymous,
        edit_for("new", "R02"),
        json!({"action":"batch","path":file,"run_id":"new","ops":[edit_for("new","R01"),edit_for("new","R02")]}),
    ] {
        assert_eq!(project.error("doc_edit", edit)["code"], "REQUEST_NOT_OWNED");
    }
    assert_eq!(
        fs::read_to_string(project.root().join(file)).unwrap(),
        source
    );
    project.call("doc_edit", edit_for("new", "R01"));
    let written = fs::read_to_string(project.root().join(file)).unwrap();
    assert!(written.contains("更新审批") && written.contains("不涉及"));
    project.call("workbench_requests", request("cancel", "new"));
    assert_eq!(
        project.error("doc_edit", edit_for("new", "R01"))["code"],
        "REQUEST_CANCELLED"
    );
    assert_eq!(
        project.error("doc_edit", edit_for("old", "R01"))["code"],
        "REQUEST_NOT_OWNED"
    );
    assert_eq!(
        project.error("workbench_requests", request("complete", "new"))["code"],
        "REQUEST_CANCELLED"
    );
    assert_eq!(
        fs::read_to_string(project.root().join(file)).unwrap(),
        written
    );
    let unrelated = json!({"path":file,"action":"replace_section","anchor":"R02","content":"普通修改不需要派单"});
    assert_eq!(project.call("doc_edit", unrelated)["changed"], true);
}

#[test]
fn a4_claim_prevents_direct_and_previously_prepared_replacement() {
    let project = DocProject::new();
    let file = "pm/artifacts/managed.md";
    let original = "# 接管\n\n## [R01] 审批\n原稿\n";
    project.write(file, original);
    let revision = project.call("project_open", json!({}))["revision"].clone();
    let proposal = |op: &str, auto: bool| json!({"operation_id":op,"expected_revision":revision,"records":[],"reason":"测试整份覆盖","artifacts":[{"path":file,"content":"# 已覆盖"}],"auto_apply":auto});
    project.call("changes_prepare", proposal("earlier", false));
    let req = project.call("workbench_requests",json!({"action":"create","kind":"doc","prompt":"更新审批","target":{"file":file,"anchor":"R01"}}));
    project.call(
        "workbench_requests",
        json!({"action":"claim","id":req["request"]["id"],"run_id":"active","actor":"worker"}),
    );
    assert_eq!(
        project.error("changes_prepare", proposal("overwrite", true))["code"],
        "REQUEST_NOT_OWNED"
    );
    assert_eq!(
        project.error(
            "changes_apply",
            json!({"operation_id":"late","expected_revision":revision,"input":{"id":"earlier"}})
        )["code"],
        "REQUEST_NOT_OWNED"
    );
    assert_eq!(
        fs::read_to_string(project.root().join(file)).unwrap(),
        original
    );
}

const NOTICE: &str = "# 门店服务说明

## [intro] 服务说明
请在服务台查看详清。

## [period] 售后期限
签收后 7 天内可申请退货，第 8 天起不受理。
";

#[test]
fn remediation_g1_notice_preserves_bytes_outside_the_edit() {
    let p = DocProject::new();
    let path = "pm/artifacts/service.md";
    p.write(path, NOTICE);
    p.call("doc_edit",json!({"path":path,"action":"replace_section","anchor":"intro","content":"## [intro] 服务说明
请在服务台查看详情。"}));
    let copy = NOTICE.replace("详清", "详情");
    assert_eq!(fs::read_to_string(p.root().join(path)).unwrap(), copy);
    p.call("doc_edit",json!({"path":path,"action":"replace_section","anchor":"period","content":"签收后 15 天内可申请退货，第 16 天起不受理。"}));
    assert_eq!(
        fs::read_to_string(p.root().join(path)).unwrap(),
        copy.replace("7 天", "15 天").replace("8 天", "16 天")
    );
}

#[test]
fn remediation_g1_notice_needs_a_current_local_diff_to_exempt() {
    let p = DocProject::new();
    let path = "pm/artifacts/service.md";
    p.write(path, NOTICE);
    let impact = |anchor: &str| {
        p.call(
            "change_impact",
            json!({"doc_path":path,"anchor":anchor,"change_kind":"ui_only"}),
        )["review_policy"]["state"]
            .clone()
    };
    assert_eq!(impact("intro"), "unknown");
    p.call("doc_edit",json!({"path":path,"action":"replace_section","anchor":"intro","content":"请在服务台查看详情。","summary":"更正错字"}));
    assert_eq!(impact("intro"), "exempt");
    assert_ne!(impact("period"), "exempt");
    p.call("doc_edit",json!({"path":path,"action":"replace_section","anchor":"period","content":"签收后 15 天内可申请退货，第 16 天起不受理。","summary":"更正错字"}));
    assert_eq!(impact("period"), "pending_review");
    p.write(path, NOTICE);
    assert_ne!(impact("intro"), "exempt");
}
