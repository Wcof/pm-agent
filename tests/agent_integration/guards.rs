//! 用隔离项目核对派单失败路径的实际文件副作用。
use super::*;
const QUEUE: &str = ".pm-studio/workbench/requests.json";
fn denied(f: &Fixture, input: Value, code: &str) {
    let files = [
        f.a.join(QUEUE),
        f.b.join(QUEUE),
        f.home.join("workbench/requests.json"),
    ];
    let snapshot = || files.each_ref().map(|p| fs::read(p).ok());
    let before = snapshot();
    let (ok, err) = wb(&f.home, &f.a, &input);
    assert!(!ok, "意外放行 {:?}", input["action"]);
    assert_eq!(err["code"], code, "{err}");
    assert!(snapshot() == before, "拒绝后队列发生变化");
}
#[test]
fn copied_and_moved_queues_cannot_use_old_content_roots() {
    for (kind, file) in [
        ("doc", "pm/artifacts/prd.md"),
        ("workbench", ".pm-studio/handoffs/one.md"),
    ] {
        let f = fixture();
        for (root, label) in [(&f.a, "only-A"), (&f.b, "only-B")] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("### [R01] 标题\n{label}\n")).unwrap();
        }
        let r = wb_ok(
            &f.home,
            &f.a,
            &json!({"action":"create","scope":"project","kind":kind,"prompt":"核对","target":{"file":file,"anchor":"R01"}}),
        );
        copy_dir(
            &f.a.join(".pm-studio/workbench"),
            &f.b.join(".pm-studio/workbench"),
        );
        let mut input = json!({"action":"claim","project_root":f.b,"actor":"same","run_id":"r","id":r["request"]["id"]});
        denied(&f, input.clone(), "PROJECT_MISMATCH");
        let moved = f.temp.path().join("moved");
        fs::rename(&f.a, &moved).unwrap();
        let before = fs::read(f.b.join(QUEUE)).unwrap();
        let (ok, err) = wb(&f.home, &moved, &input);
        assert!(!ok);
        assert_eq!(err["code"], "PROJECT_MISMATCH");
        assert_eq!(before, fs::read(f.b.join(QUEUE)).unwrap());
        let mut state: Value = serde_json::from_slice(&before).unwrap();
        state["requests"][0]
            .as_object_mut()
            .unwrap()
            .remove("project_root");
        fs::write(f.b.join(QUEUE), serde_json::to_vec(&state).unwrap()).unwrap();
        input["expected_project_id"] = json!("proj-b");
        let result = wb_ok(&f.home, &moved, &input);
        let key = if kind == "doc" {
            "scoped_content"
        } else {
            "handoff_content"
        };
        assert!(result[key].as_str().unwrap().contains("only-B"));
    }
}
#[test]
fn personal_claim_never_inlines_runtime_project_content() {
    let f = fixture();
    let file = ".pm-studio/handoffs/one.md";
    fs::create_dir_all(f.a.join(".pm-studio/handoffs")).unwrap();
    fs::write(f.a.join(file), "only-A").unwrap();
    let r = wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"create","scope":"personal","prompt":"personal","target":{"file":file}}),
    );
    let c = wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"claim","scope":"personal","actor":"a","run_id":"r","id":r["request"]["id"]}),
    );
    assert!(c.get("handoff_content").is_none());
}
#[test]
fn expected_identity_checked_before_read_claim_replay_or_canvas() {
    let f = fixture();
    let create =
        json!({"action":"create","project_root":f.a,"operation_id":"stable","prompt":"before"});
    let r = wb_ok(&f.home, &f.b, &create);
    fs::copy(
        f.b.join(".pm-studio/project.json"),
        f.a.join(".pm-studio/project.json"),
    )
    .unwrap();
    for mut input in [
        create,
        json!({"action":"list"}),
        json!({"action":"claim","id":r["request"]["id"],"actor":"a","run_id":"r"}),
        json!({"action":"list","kind":"canvas"}),
    ] {
        input["expected_project_id"] = json!("proj-a");
        input["project_root"] = json!(f.a);
        denied(&f, input, "PROJECT_MISMATCH");
    }
    denied(
        &f,
        json!({"action":"list","expected_project_id":"proj-b"}),
        "INVALID_INPUT",
    );
    wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"list","project_root":f.b,"expected_project_id":"proj-b"}),
    );
}
#[test]
fn contradictory_routing_rejected_before_creating_records() {
    let f = fixture();
    for input in [
        json!({"scope":"moon","project_root":f.a,"action":"create","prompt":"bad"}),
        json!({"kind":"other","action":"list"}),
        json!({"kind":"canvas","scope":"personal","action":"create","prompt":"bad"}),
        json!({"kind":"doc","action":"create","prompt":"bad","target":{"file":"../other.md"}}),
        json!({"action":"create","prompt":"bad","target":"wrong"}),
    ] {
        denied(&f, input, "INVALID_INPUT");
    }
}
fn seed(f: &Fixture, state: &Value) {
    let q = f.a.join(QUEUE);
    fs::create_dir_all(q.parent().unwrap()).unwrap();
    fs::write(q, serde_json::to_vec(state).unwrap()).unwrap();
}
#[test]
fn active_requests_are_never_evicted_or_allowed_to_overflow() {
    let f = fixture();
    let mut rows: Vec<_> = (0..200)
        .map(|i| json!({"id":format!("r-{i}"),"status":"pending"}))
        .collect();
    rows[0] = json!({"id":"busy","status":"claimed","run_id":"owner"});
    seed(&f, &json!({"requests":rows}));
    let create = json!({"action":"create","prompt":"new","operation_id":"op"});
    denied(&f, create.clone(), "SIZE_LIMIT");
    wb_ok(&f.home, &f.a, &json!({"action":"cancel","id":"r-1"}));
    wb_ok(&f.home, &f.a, &create);
    let state: Value = serde_json::from_slice(&fs::read(f.a.join(QUEUE)).unwrap()).unwrap();
    assert_eq!(state["requests"].as_array().unwrap().len(), 200);
    assert_eq!(state["requests"][0]["run_id"], "owner");
}
#[test]
fn oversized_serialized_queue_keeps_previous_readable_state() {
    let f = fixture();
    let limit = 4 * 1024 * 1024;
    seed(
        &f,
        &json!({"requests":[{"id":"old","status":"pending","prompt":"x".repeat(limit-900)}]}),
    );
    denied(
        &f,
        json!({"action":"create","prompt":"x","operation_id":"op-large","target":{"selectors":["y".repeat(2048)]}}),
        "SIZE_LIMIT",
    );
    wb_ok(&f.home, &f.a, &json!({"action":"list","status":"done"}));
    seed(&f, &json!({"requests":[],"padding":"x".repeat(limit)}));
    denied(
        &f,
        json!({"action":"create","prompt":"retry"}),
        "SIZE_LIMIT",
    );
}
#[test]
fn corrupt_receipts_do_not_recreate_or_return_an_unrelated_request() {
    let f = fixture();
    let input = json!({"action":"create","operation_id":"op-stable","prompt":"first"});
    wb_ok(&f.home, &f.a, &input);
    let original: Value = serde_json::from_slice(&fs::read(f.a.join(QUEUE)).unwrap()).unwrap();
    let entry = &original["operations"][0];
    for operations in [
        json!({}),
        json!([]),
        json!([entry, entry]),
        json!([{"operation_id":"op-stable"}]),
    ] {
        let mut state = original.clone();
        state["operations"] = operations;
        seed(&f, &state);
        denied(&f, input.clone(), "OPERATION_LOG_INVALID");
    }
    for key in ["operation_id", "prompt", "id"] {
        let mut state = original.clone();
        state["requests"][0][key] = json!("different");
        seed(&f, &state);
        denied(&f, input.clone(), "OPERATION_LOG_INVALID");
    }
    let mut legacy = original.clone();
    legacy.as_object_mut().unwrap().remove("operations");
    seed(&f, &legacy);
    denied(&f, input, "OPERATION_LOG_INVALID");
}

#[test]
fn copied_lease_cannot_write_or_extend_and_changed_config_stops_old_run() {
    let f = fixture();
    let path = "pm/artifacts/prd.md";
    for root in [&f.a, &f.b] {
        fs::write(root.join(path), "## [R01] 标题\noriginal\n").unwrap();
    }
    let r = wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"create","kind":"doc","project_root":f.a,"expected_project_id":"proj-a","prompt":"edit","target":{"file":path,"anchor":"R01"}}),
    );
    let id = &r["request"]["id"];
    wb_ok(
        &f.home,
        &f.a,
        &json!({"action":"claim","actor":"one","id":id,"run_id":"r"}),
    );
    copy_dir(
        &f.a.join(".pm-studio/workbench"),
        &f.b.join(".pm-studio/workbench"),
    );
    for target in [&f.b, &f.a] {
        if target == &f.a {
            fs::copy(
                f.b.join(".pm-studio/project.json"),
                f.a.join(".pm-studio/project.json"),
            )
            .unwrap();
        }
        for action in ["renew", "renewByRun", "complete", "reject"] {
            denied(
                &f,
                json!({"project_root":target,"action":action,"id":id,"run_id":"r","reason":"test"}),
                "PROJECT_MISMATCH",
            );
        }
        let before = fs::read(target.join(QUEUE)).unwrap();
        let (ok, error) = run_cli(
            &f.home,
            &["call", "doc_edit", "--input", "-"],
            target,
            &json!({"action":"replace_section","path":path,"anchor":"R01","run_id":"r","content":"changed"}),
        );
        assert!(!ok);
        assert_eq!(error["code"], "PROJECT_MISMATCH");
        assert_eq!(
            fs::read_to_string(target.join(path)).unwrap(),
            "## [R01] 标题\noriginal\n"
        );
        assert_eq!(fs::read(target.join(QUEUE)).unwrap(), before);
    }
}

#[test]
fn copied_queue_is_not_presented_as_a_task_of_the_destination() {
    for managed in [true, false] {
        let f = fixture();
        let mut input = json!({"action":"create","project_root":f.a,"prompt":"only-A"});
        if managed {
            input["expected_project_id"] = json!("proj-a");
        }
        let request = wb_ok(&f.home, &f.a, &input);
        let visible = |root: &Path| {
            let (ok, home) = run_cli(
                &f.home,
                &["call", "workbench_home", "--input", "-"],
                root,
                &json!({"projects":[root]}),
            );
            assert!(ok, "{home}");
            home["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|task| task["id"] == request["request"]["id"])
        };
        assert!(visible(&f.a));
        copy_dir(
            &f.a.join(".pm-studio/workbench"),
            &f.b.join(".pm-studio/workbench"),
        );
        let before = fs::read(f.b.join(QUEUE)).unwrap();
        assert!(!visible(&f.b), "首页将 A 的派单归到 B，managed={managed}");
        if managed {
            denied(
                &f,
                json!({"action":"list","project_root":f.b}),
                "PROJECT_MISMATCH",
            );
        } else {
            for scope in ["project", "all"] {
                let list = wb_ok(&f.home, &f.b, &json!({"action":"list","scope":scope}));
                assert_eq!(list["requests"], json!([]));
                if scope == "project" {
                    assert_eq!(list["counts"]["pending"], 0);
                }
            }
        }
        assert_eq!(before, fs::read(f.b.join(QUEUE)).unwrap());
    }
}
