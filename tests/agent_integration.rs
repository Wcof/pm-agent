//! 第 2.1 版独立运行与能力复用：项目范围、画布范围、身份与租约回归。
//!
//! 每个用例只使用临时目录中的合成项目与隔离的 PM_STUDIO_HOME。
use serde_json::{Value, json};
#[path = "agent_integration/guards.rs"]
mod guards;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn run_cli(home: &Path, args: &[&str], root: &Path, input: &Value) -> (bool, Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args(["--root", root.to_str().unwrap()])
        .args(args)
        .env("PM_STUDIO_HOME", home)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("PM_STUDIO_HOST", "cli")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if output.status.success() {
        (true, serde_json::from_str(&stdout).unwrap())
    } else {
        (
            false,
            serde_json::from_str(&stderr).unwrap_or_else(|_| json!({"message": stderr})),
        )
    }
}

fn wb(home: &Path, root: &Path, input: &Value) -> (bool, Value) {
    run_cli(
        home,
        &["call", "workbench_requests", "--input", "-"],
        root,
        input,
    )
}

fn wb_ok(home: &Path, root: &Path, input: &Value) -> Value {
    let (ok, value) = wb(home, root, input);
    assert!(ok, "workbench_requests 应成功: {value}");
    value
}

fn init_project(home: &Path, root: &Path, id: &str) -> Value {
    fs::create_dir_all(root).unwrap();
    let (ok, value) = run_cli(
        home,
        &["call", "project_open", "--input", "-"],
        root,
        &json!({"initialize":{"schema_version":1,"id":id,"name":id,"mode":"project","data_root":"pm","personal_roots":[]}}),
    );
    assert!(ok, "初始化 {id} 失败: {value}");
    value
}

struct Fixture {
    temp: tempfile::TempDir,
    home: std::path::PathBuf,
    a: std::path::PathBuf,
    b: std::path::PathBuf,
}

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let a = temp.path().join("project-a");
    let b = temp.path().join("project-b");
    let f = Fixture { temp, home, a, b };
    init_project(&f.home, &f.a, "proj-a");
    init_project(&f.home, &f.b, "proj-b");
    f
}

fn copy_dir(source: &Path, dest: &Path) {
    fs::create_dir_all(dest).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = dest.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn agent_integration_explicit_project_scope_never_falls_back_to_personal() {
    let f = fixture();
    let created = wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"create","scope":"project","prompt":"项目 A 的派单"}),
    );
    assert_eq!(
        created["request"]["project_root"],
        f.a.canonicalize().unwrap().to_string_lossy().as_ref()
    );
    let before = fs::read_to_string(f.a.join(".pm-studio/workbench/requests.json")).unwrap();

    // 工作台明确选 A，但目标目录已失效 / 未初始化：拒绝，不得改投个人队列。
    let gone = f.temp.path().join("gone-a");
    fs::create_dir_all(&gone).unwrap();
    let (ok, err) = wb(&f.home, &gone, &json!({"action":"list","scope":"project"}));
    assert!(!ok);
    assert_eq!(err["code"], "PROJECT_NOT_INITIALIZED");
    let (ok, err) = wb(
        &f.home,
        &gone,
        &json!({"action":"create","scope":"project","prompt":"不应落入个人队列"}),
    );
    assert!(!ok);
    assert_eq!(err["code"], "PROJECT_NOT_INITIALIZED");
    assert!(
        !f.home.join("workbench/requests.json").exists(),
        "明确 scope=project 的目标失效后不得新增个人记录"
    );

    // 旧独立调用的默认路径（未传 scope）保留回退个人的既有行为。
    let (ok, listed) = wb(&f.home, &gone, &json!({"action":"list"}));
    assert!(ok, "{listed}");
    assert_eq!(listed["requests"], json!([]));
    let personal = wb_ok(
        &f.home,
        &gone,
        &json!({"action":"create","prompt":"旧默认路径的个人派单"}),
    );
    assert_eq!(personal["request"]["project_root"], Value::Null);
    assert!(f.home.join("workbench/requests.json").is_file());

    // 矛盾输入：personal 与 project_root 并传、scope=all 用于写入、未知 scope。
    for (input, code) in [
        (
            json!({"action":"create","scope":"personal","project_root":f.a,"prompt":"x"}),
            "INVALID_INPUT",
        ),
        (
            json!({"action":"create","scope":"all","prompt":"x"}),
            "INVALID_INPUT",
        ),
        (
            json!({"action":"create","scope":"moon","prompt":"x"}),
            "INVALID_INPUT",
        ),
        (
            json!({"action":"create","scope":"project","project_root":f.a,"member_id":"member-01"}),
            "INVALID_INPUT",
        ),
    ] {
        let (ok, err) = wb(&f.home, &f.a, &input);
        assert!(!ok, "应拒绝 {input}: {err}");
        assert_eq!(err["code"], code, "{input}");
    }
    assert_eq!(
        fs::read_to_string(f.a.join(".pm-studio/workbench/requests.json")).unwrap(),
        before,
        "拒绝的矛盾输入不得改动项目队列"
    );

    // scope=all 的 list 使用显式 project_root 作为项目来源，只读。
    let all = wb_ok(
        &f.home,
        &f.b,
        &json!({"action":"list","scope":"all","project_root":f.a}),
    );
    assert_eq!(all["scope"], "all");
    assert!(
        all["requests"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["project_root"]
                == f.a.canonicalize().unwrap().to_string_lossy().as_ref())
    );
}

#[test]
fn agent_integration_canvas_actions_follow_resolved_project_root() {
    let f = fixture();
    for (root, label) in [(&f.a, "A"), (&f.b, "B")] {
        fs::create_dir_all(root.join("demo")).unwrap();
        fs::write(
            root.join("demo/index.html"),
            format!("<!doctype html><html><body><h1>{label} 标题</h1></body></html>"),
        )
        .unwrap();
    }
    let make = |root: &Path| {
        wb_ok(
            &f.home,
            root,
            &json!({"action":"create","kind":"canvas","scope":"project","prompt":"改标题",
                "target":{"directory":"demo","file":"index.html","board_id":"index.html","selectors":["h1"]}}),
        )
    };
    let a_req = make(&f.a);
    let b_req = make(&f.b);
    let a_id = a_req["id"].as_str().unwrap().to_owned();
    let b_id = b_req["id"].as_str().unwrap().to_owned();
    assert_ne!(a_id, b_id);

    // 运行根为 B、显式 project_root 为 A：只能看到 A 的画布队列，不能混入 B 的同名画布。
    let list = wb_ok(
        &f.home,
        &f.b,
        &json!({"action":"list","kind":"canvas","scope":"project","project_root":f.a}),
    );
    let ids: Vec<&str> = list["requests"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert!(ids.contains(&a_id.as_str()), "{list}");
    assert!(
        !ids.contains(&b_id.as_str()),
        "不得混入运行根 B 的同名画布: {list}"
    );

    // 认领 / 续期 / 完成都跟随已解析的 A，而不是运行根 B。
    let claimed = wb_ok(
        &f.home,
        &f.b,
        &json!({"action":"claim","kind":"canvas","scope":"project","project_root":f.a,"id":a_id,
            "actor":"agent-x","run_id":"run-x","target":{"directory":"demo"}}),
    );
    assert_eq!(claimed["request"]["status"], "claimed");
    assert_eq!(claimed["request"]["run_id"], "run-x");
    let renewed = wb_ok(
        &f.home,
        &f.b,
        &json!({"action":"renew","kind":"canvas","scope":"project","project_root":f.a,"id":a_id,"run_id":"run-x","target":{"directory":"demo"}}),
    );
    assert_eq!(renewed["request"]["status"], "claimed");
    let done = wb_ok(
        &f.home,
        &f.b,
        &json!({"action":"complete","kind":"canvas","scope":"project","project_root":f.a,"id":a_id,
            "run_id":"run-x","group_id":"grp-x","target":{"directory":"demo"}}),
    );
    assert_eq!(done["request"]["status"], "done");

    // B 自己的画布队列不受影响。
    let b_list = wb_ok(
        &f.home,
        &f.b,
        &json!({"action":"list","kind":"canvas","scope":"project"}),
    );
    assert_eq!(b_list["requests"].as_array().unwrap().len(), 1);
    assert_eq!(b_list["requests"][0]["id"], b_id);
    assert_eq!(b_list["requests"][0]["status"], "pending");

    // 用运行根 B 直接操作 B 的队列（不带 project_root）仍正常。
    let b_claimed = wb_ok(
        &f.home,
        &f.b,
        &json!({"action":"claim","kind":"canvas","scope":"project","id":b_id,"actor":"agent-y","run_id":"run-y","target":{"directory":"demo"}}),
    );
    assert_eq!(b_claimed["request"]["status"], "claimed");
    let b_cancelled = wb_ok(
        &f.home,
        &f.b,
        &json!({"action":"cancel","kind":"canvas","scope":"project","id":b_id,"run_id":"run-y","target":{"directory":"demo"}}),
    );
    assert_eq!(b_cancelled["request"]["status"], "cancelled");

    // scope=personal 不能携带画布（画布属于项目范围）。
    let (ok, err) = wb(
        &f.home,
        &f.a,
        &json!({"action":"list","kind":"canvas","scope":"personal"}),
    );
    assert!(ok, "个人 list 只是空: {err}");
    let (ok, err) = wb(
        &f.home,
        &f.a,
        &json!({"action":"claim","kind":"canvas","scope":"personal","id":a_id,"actor":"x","run_id":"run-z","target":{"directory":"demo"}}),
    );
    assert!(!ok);
    assert_eq!(err["code"], "INVALID_INPUT");
}

#[test]
fn agent_integration_lease_ownership_is_run_id_not_display_name() {
    let f = fixture();
    let first = wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"create","scope":"project","prompt":"同名成员任务一"}),
    );
    let second = wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"create","scope":"project","prompt":"同名成员任务二"}),
    );
    let first_id = first["request"]["id"].as_str().unwrap().to_owned();
    let second_id = second["request"]["id"].as_str().unwrap().to_owned();

    // 同名两人，各自认领不同任务：run_id 独立，不按姓名合并。
    wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"claim","scope":"project","id":first_id,"actor":"小林","run_id":"run-1"}),
    );
    wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"claim","scope":"project","id":second_id,"actor":"小林","run_id":"run-2"}),
    );
    let wrong = wb(
        &f.home,
        &f.a,
        &json!({"action":"renew","scope":"project","id":first_id,"run_id":"run-2"}),
    );
    assert!(!wrong.0);
    assert_eq!(wrong.1["code"], "REQUEST_NOT_OWNED");
    let wrong = wb(
        &f.home,
        &f.a,
        &json!({"action":"complete","scope":"project","id":first_id,"run_id":"run-2"}),
    );
    assert_eq!(wrong.1["code"], "REQUEST_NOT_OWNED");

    // 租约过期后另一运行接管；原运行迟到的续期 / 完成被拒绝，负责人不被姓名接管。
    let queue = f.a.join(".pm-studio/workbench/requests.json");
    let mut state: Value = serde_json::from_str(&fs::read_to_string(&queue).unwrap()).unwrap();
    for item in state["requests"].as_array_mut().unwrap() {
        if item["id"] == first_id.as_str() {
            item["lease_expires_at"] = json!(1);
        }
    }
    fs::write(&queue, serde_json::to_vec(&state).unwrap()).unwrap();
    let takeover = wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"claim","scope":"project","id":first_id,"actor":"小林","run_id":"run-3"}),
    );
    assert_eq!(takeover["request"]["run_id"], "run-3");
    assert_eq!(takeover["request"]["previous_runs"][0], "run-1");
    for action in ["renew", "complete", "reject"] {
        let (ok, err) = wb(
            &f.home,
            &f.a,
            &json!({"action":action,"scope":"project","id":first_id,"run_id":"run-1"}),
        );
        assert!(!ok, "{action} 迟到应被拒绝");
        assert_eq!(err["code"], "REQUEST_NOT_OWNED");
    }
    let done = wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"complete","scope":"project","id":first_id,"run_id":"run-3","note":"完成"}),
    );
    assert_eq!(done["request"]["status"], "done");

    // 同编号副本保留磁盘上的原租约，但不能把原目录的派单投影成副本任务。
    let copy = f.temp.path().join("project-a-copy");
    copy_dir(&f.a, &copy);
    let copy_list = wb_ok(&f.home, &copy, &json!({"action":"list","scope":"project"}));
    assert_eq!(copy_list["requests"], json!([]));
    let copied_queue = copy.join(".pm-studio/workbench/requests.json");
    let before = fs::read(&copied_queue).unwrap();
    let history: Value = serde_json::from_slice(&before).unwrap();
    assert!(
        history["requests"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == second_id.as_str()
                && item["status"] == "claimed"
                && item["run_id"] == "run-2")
    );
    let copy_claim = wb(
        &f.home,
        &copy,
        &json!({"action":"claim","scope":"project","id":second_id,"actor":"另一个人","run_id":"run-4"}),
    );
    assert!(!copy_claim.0);
    assert_eq!(copy_claim.1["code"], "REQUEST_ALREADY_CLAIMED");
    assert_eq!(before, fs::read(copied_queue).unwrap());
    let original_after = wb_ok(&f.home, &f.a, &json!({"action":"list","scope":"project"}));
    assert!(
        original_after["requests"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == second_id.as_str() && item["run_id"] == "run-2"),
        "副本操作不得改动原项目队列"
    );
}

#[test]
fn agent_integration_history_prune_is_bounded_and_not_absence_proof() {
    let f = fixture();
    // 200 条上限只裁剪最旧终态。裁剪后按 id 查询与“从未创建”同样 REQUEST_NOT_FOUND。
    let mut last_id = String::new();
    for index in 0..201 {
        let input =
            json!({"action":"create","scope":"project","prompt":format!("裁剪测试 {index}")});
        let (ok, value) = wb(&f.home, &f.a, &input);
        assert!(ok, "{value}");
        last_id = value["request"]["id"].as_str().unwrap().to_owned();
        if index == 0 {
            // 第一个置为终态，成为可裁剪的最旧终态。
            wb_ok(
                &f.home,
                &f.a,
                &json!({"action":"claim","scope":"project","id":last_id,"actor":"a","run_id":"run-prune"}),
            );
            wb_ok(
                &f.home,
                &f.a,
                &json!({"action":"complete","scope":"project","id":last_id,"run_id":"run-prune"}),
            );
        }
    }
    let listed = wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"list","scope":"project","status":"done"}),
    );
    assert_eq!(listed["requests"].as_array().unwrap().len(), 0);
    let (ok, err) = wb(
        &f.home,
        &f.a,
        &json!({"action":"claim","scope":"project","id":"req-not-exist","actor":"a","run_id":"run-x"}),
    );
    assert!(!ok);
    assert_eq!(err["code"], "REQUEST_NOT_FOUND");
    assert!(!last_id.is_empty());
    let all = wb_ok(&f.home, &f.a, &json!({"action":"list","scope":"project"}));
    assert_eq!(all["requests"].as_array().unwrap().len(), 200);
}

#[test]
fn agent_integration_operation_id_is_idempotent_conflict_checked_and_prune_safe() {
    let f = fixture();
    let payload = json!({
        "action":"create","scope":"project","kind":"doc","operation_id":"op-create-1",
        "prompt":"幂等创建测试","target":{"file":"pm/artifacts/prd.md","anchor":"R01"}
    });
    let first = wb_ok(&f.home, &f.a, &payload);
    assert_eq!(first["replayed"], false);
    let id = first["request"]["id"].as_str().unwrap().to_owned();
    assert_eq!(first["request"]["operation_id"], "op-create-1");

    // 同号同内容：返回原编号，不产生第二份。
    let replay = wb_ok(&f.home, &f.a, &payload);
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["request"]["id"], id);
    assert_eq!(
        wb_ok(&f.home, &f.a, &json!({"action":"list","scope":"project"}))["requests"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // 保存后（含认领/完成）用原操作号可查回原编号与当前状态。
    wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"claim","scope":"project","id":id,"actor":"a","run_id":"run-op-1"}),
    );
    wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"complete","scope":"project","id":id,"run_id":"run-op-1","note":"完成"}),
    );
    let after = wb_ok(&f.home, &f.a, &payload);
    assert_eq!(after["replayed"], true);
    assert_eq!(after["request"]["id"], id);
    assert_eq!(after["request"]["status"], "done");

    // 同号异内容：OPERATION_CONFLICT，不改变原派单。
    let mut changed = payload.clone();
    changed["prompt"] = json!("换了内容的幂等创建");
    let conflict = wb(&f.home, &f.a, &changed);
    assert!(!conflict.0);
    assert_eq!(conflict.1["code"], "OPERATION_CONFLICT");
    let mut changed_target = payload.clone();
    changed_target["target"] = json!({"file":"pm/artifacts/other.md","anchor":"R02"});
    let conflict = wb(&f.home, &f.a, &changed_target);
    assert_eq!(conflict.1["code"], "OPERATION_CONFLICT");

    // 非法操作号 / 错误动作 / 画布不支持 operation_id。
    let (ok, err) = wb(
        &f.home,
        &f.a,
        &json!({"action":"create","scope":"project","operation_id":"bad id!","prompt":"x"}),
    );
    assert!(!ok);
    assert_eq!(err["code"], "INVALID_ID");
    let (ok, err) = wb(
        &f.home,
        &f.a,
        &json!({"action":"list","scope":"project","operation_id":"op-list"}),
    );
    assert!(!ok);
    assert_eq!(err["code"], "INVALID_INPUT");
    let (ok, err) = wb(
        &f.home,
        &f.a,
        &json!({"action":"create","kind":"canvas","scope":"project","operation_id":"op-canvas","prompt":"x",
            "target":{"directory":"demo","file":"index.html","board_id":"index.html","selectors":["h1"]}}),
    );
    assert!(!ok);
    assert_eq!(err["code"], "INVALID_INPUT");

    // 操作号按 store 作用域独立：同一操作号在另一项目可各自创建。
    let b_first = wb_ok(&f.home, &f.b, &payload);
    assert_eq!(b_first["replayed"], false);
    assert_ne!(b_first["request"]["id"], id);
    assert_eq!(
        wb_ok(&f.home, &f.a, &json!({"action":"list","scope":"project"}))["requests"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        wb_ok(&f.home, &f.b, &json!({"action":"list","scope":"project"}))["requests"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // 原派单被 200 条上限裁剪后，同号重放仍返回原编号（pruned），不重新创建。
    let c = f.temp.path().join("project-c");
    init_project(&f.home, &c, "proj-c");
    let created = pm_studio::api::execute(
        &c,
        "workbench_requests",
        json!({"action":"create","scope":"project","operation_id":"op-prune","prompt":"将被裁剪"}),
    )
    .unwrap();
    let prune_id = created["request"]["id"].as_str().unwrap().to_owned();
    for (action, extra) in [
        ("claim", json!({"actor":"a","run_id":"run-prune"})),
        ("complete", json!({"run_id":"run-prune"})),
    ] {
        let mut input = json!({"action":action,"scope":"project","id":prune_id});
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        pm_studio::api::execute(&c, "workbench_requests", input).unwrap();
    }
    for index in 0..200 {
        pm_studio::api::execute(
            &c,
            "workbench_requests",
            json!({"action":"create","scope":"project","prompt":format!("占位 {index}")}),
        )
        .unwrap();
    }
    let pruned = pm_studio::api::execute(
        &c,
        "workbench_requests",
        json!({"action":"create","scope":"project","operation_id":"op-prune","prompt":"将被裁剪"}),
    )
    .unwrap();
    assert_eq!(pruned["replayed"], true);
    assert_eq!(pruned["pruned"], true);
    assert_eq!(pruned["request_id"], prune_id);
    assert!(pruned["request"].is_null());
    let listed = pm_studio::api::execute(
        &c,
        "workbench_requests",
        json!({"action":"list","scope":"project"}),
    )
    .unwrap();
    assert_eq!(listed["requests"].as_array().unwrap().len(), 200);
}

#[test]
fn agent_integration_operation_log_full_fails_closed_without_evicting() {
    let f = fixture();
    let queue = f.a.join(".pm-studio/workbench/requests.json");
    fs::create_dir_all(queue.parent().unwrap()).unwrap();
    fs::write(&queue, r#"{"schema_version":1,"requests":[]}"#).unwrap();
    let mut state: Value = serde_json::from_str(&fs::read_to_string(&queue).unwrap()).unwrap();
    state["operations"] = json!(
        (0..2000)
            .map(|index| json!({
                "operation_id": format!("full-{index}"),
                "digest": "a".repeat(64),
                "request_id": format!("req-old-{index}"),
                "created_at": index
            }))
            .collect::<Vec<_>>()
    );
    fs::write(&queue, serde_json::to_vec(&state).unwrap()).unwrap();
    let (ok, err) = wb(
        &f.home,
        &f.a,
        &json!({"action":"create","scope":"project","operation_id":"op-new","prompt":"满额后新建"}),
    );
    assert!(!ok);
    assert_eq!(err["code"], "OPERATION_LOG_FULL");
    let after: Value = serde_json::from_str(&fs::read_to_string(&queue).unwrap()).unwrap();
    assert_eq!(after["operations"].as_array().unwrap().len(), 2000);
    assert_eq!(after["requests"].as_array().unwrap().len(), 0);
}

#[test]
fn agent_integration_corrupt_project_config_is_rejected_not_personal_fallback() {
    let f = fixture();
    let config = f.a.join(".pm-studio/project.json");
    fs::write(&config, r#"{"schema_version":1,"id":"broken""#).unwrap();
    for (root, input) in [
        (&f.a, json!({"action":"list","scope":"project"})),
        (&f.a, json!({"action":"list"})),
        (
            &f.b,
            json!({"action":"list","scope":"project","project_root":f.a}),
        ),
    ] {
        let (ok, err) = wb(&f.home, root, &input);
        assert!(!ok, "损坏配置必须拒绝: {input} -> {err}");
        assert!(!f.home.join("workbench/requests.json").exists());
    }
    fs::write(
        &config,
        json!({"schema_version":99,"id":"broken","name":"x","mode":"project","data_root":"pm"})
            .to_string(),
    )
    .unwrap();
    let (ok, _) = wb(&f.home, &f.a, &json!({"action":"list","scope":"project"}));
    assert!(!ok);
    assert!(!f.home.join("workbench/requests.json").exists());
}
