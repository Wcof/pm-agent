//! 从安装后 Skill 的公开命令验证项目配置、真实 MCP 和 Hook 行为。
use pm_studio::api;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

fn setup(root: &Path) -> Output {
    Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.agents/skills/pm-studio/scripts/setup.mjs"
        ))
        .args([
            "--root",
            root.to_str().unwrap(),
            "--hosts",
            "all",
            "--binary",
            env!("CARGO_BIN_EXE_pm-studio"),
        ])
        .output()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn old_runtime_is_rejected_before_new_skill_configuration_is_written() {
    use std::os::unix::fs::PermissionsExt;
    for version in [
        "2.2.0", "2.3.0", "2.3.1", "2.3.2", "2.3.3", "2.3.4", "2.3.5", "2.3.6", "2.4.0", "3.0.0",
        "3.9.9", "4.0.0", "4.1.0",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old-pm-studio");
        fs::write(
            &old,
            format!("#!/bin/sh\nprintf 'pm-studio {version}\\n'\n"),
        )
        .unwrap();
        fs::set_permissions(&old, fs::Permissions::from_mode(0o755)).unwrap();
        let output = Command::new("node")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.agents/skills/pm-studio/scripts/setup.mjs"
            ))
            .args([
                "--root",
                dir.path().to_str().unwrap(),
                "--hosts",
                "codex",
                "--binary",
                old.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("--source"));
        assert!(!dir.path().join(".codex/config.toml").exists());
        assert!(!dir.path().join(".pm-studio/runtime/bin/pm-studio").exists());
    }
}

#[cfg(unix)]
#[test]
fn v41_in_place_upgrade_preserves_business_data_and_reclaims_dead_setup_lock() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    let old = json!({
        "schema_version": 1,
        "root": root.to_str().unwrap(),
        "binary": root.join(".pm-studio/runtime/bin/pm-studio").to_str().unwrap(),
        "version": "pm-studio 4.0.0",
        "provenance": {"binary_sha256": "0".repeat(64)},
        "verification": {"cli": "passed", "mcp": "passed"}
    });
    fs::write(
        root.join(".pm-studio/setup.json"),
        serde_json::to_vec(&old).unwrap(),
    )
    .unwrap();
    let files = [
        (
            "pm/artifacts/legacy-prd.md",
            "# 旧 PRD\n\n家长确认后放学。\n",
        ),
        (
            "pm/artifacts/legacy-prototype/index.html",
            "<!doctype html><h1>旧原型</h1>",
        ),
        ("pm/sources/source.md", "用户原话：家长确认"),
        ("pm/decisions/decision.md", "已拍板决定：家长确认"),
    ];
    for (relative, content) in files {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let snapshot = || {
        let mut pairs = files
            .iter()
            .map(|(relative, _)| (relative.to_string(), fs::read(root.join(relative)).unwrap()))
            .collect::<Vec<_>>();
        pairs.sort();
        pairs
    };
    let before = snapshot();
    let lock = root.join(".pm-studio/runtime/setup.lock");
    fs::write(&lock, "999999\n").unwrap();
    let output = setup(root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!lock.exists(), "dead setup.lock should be reclaimed");
    assert_eq!(
        snapshot(),
        before,
        "pm/ business data must be byte-for-byte preserved"
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["version"],
        format!("pm-studio {}", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(report["verification"]["tool_count"], 42);
    assert_eq!(report["verification"]["mcp_core_tool_count"], 10);
    assert_eq!(report["verification"]["cli"], "passed");
    for file in [
        "review.md",
        "templates/review-report.md",
        "templates/run-report.md",
    ] {
        assert!(
            dir.path()
                .join(".agents/skills/pm-studio/references")
                .join(file)
                .is_file()
        );
    }
    assert_eq!(report["capabilities"]["reviewer"]["ready"], false);
    assert_eq!(report["verification"]["mcp"], "passed");
    assert_eq!(
        report["provenance"]["binary_sha256"],
        pm_studio::contracts::digest(
            &fs::read(root.join(".pm-studio/runtime/bin/pm-studio")).unwrap()
        )
    );
    let check = Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.agents/skills/pm-studio/scripts/setup.mjs"
        ))
        .args([
            "--root",
            root.to_str().unwrap(),
            "--hosts",
            "all",
            "--binary",
            env!("CARGO_BIN_EXE_pm-studio"),
            "--check",
        ])
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
}

#[cfg(unix)]
#[test]
fn failed_upgrade_probe_preserves_installed_program_and_configuration() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    let paths = [
        ".pm-studio/runtime/bin/pm-studio",
        ".pm-studio/setup.json",
        ".mcp.json",
        ".agents/skills/pm-studio/canvas/server.mjs",
    ];
    let snapshot =
        || paths.map(|file| pm_studio::contracts::digest(&fs::read(root.join(file)).unwrap()));
    let before = snapshot();
    let candidate = root.join("candidate");
    // 空目录、两端工具不一致、MCP 进程中断都必须在替换前拒绝。
    for behavior in [
        "tools) echo '[]'; exit 0;;",
        r#"tools) "$PM_TARGET" tools | sed 's/"task_list"/"other_tool"/g'; exit 0;;"#,
        "--root) exit 1;;",
    ] {
        let script = format!(
            r#"#!/bin/sh
case "$1" in
{behavior}
esac
exec "$PM_TARGET" "$@"
"#
        );
        fs::write(&candidate, script).unwrap();
        fs::set_permissions(&candidate, fs::Permissions::from_mode(0o755)).unwrap();
        let output = Command::new("node")
            .env("PM_TARGET", env!("CARGO_BIN_EXE_pm-studio"))
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.agents/skills/pm-studio/scripts/setup.mjs"
            ))
            .arg("--root")
            .arg(root)
            .args(["--hosts", "all", "--binary"])
            .arg(&candidate)
            .output()
            .unwrap();
        assert!(!output.status.success(), "{behavior}");
        assert_eq!(snapshot(), before);
    }
    assert!(
        Command::new(root.join(paths[0]))
            .args(["tools"])
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn setup_installs_runtime_mcp_hooks_and_preserves_other_settings() {
    let dir = tempfile::Builder::new()
        .prefix("product with spaces ")
        .tempdir()
        .unwrap();
    fs::create_dir(dir.path().join(".claude")).unwrap();
    fs::write(dir.path().join(".gitignore"), "existing/\n.pm-studio/docs/").unwrap();
    fs::write(
        dir.path().join(".mcp.json"),
        r#"{"mcpServers":{"other":{"command":"keep-me"}}}"#,
    )
    .unwrap();
    fs::write(dir.path().join(".claude/settings.json"), r#"{"permissions":{"deny":["Bash(rm *)"]},"hooks":{"Stop":[{"hooks":[{"type":"command","command":"existing-hook"}]}]}}"#).unwrap();
    let output = setup(dir.path());
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let ignore = fs::read_to_string(dir.path().join(".gitignore")).unwrap();
    for entry in [
        "existing/",
        ".tmp/",
        ".pm-studio/docs/",
        ".pm-studio/review-cart.json*",
        ".pm-studio/transactions/",
        ".pm-studio/workspace.lock",
        ".pm-studio/workbench/",
        ".pm-studio/handoffs/",
        ".pm-studio/prepared/",
        ".pm-studio/runtime/",
    ] {
        assert_eq!(
            ignore.lines().filter(|line| *line == entry).count(),
            1,
            "{entry}"
        );
    }
    assert!(!ignore.lines().any(|line| matches!(
        line,
        ".pm-studio/" | ".pm-studio/project.json" | ".pm-studio/runs/" | "pm/"
    )));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["verification"]["mcp"], "passed");
    assert_eq!(report["hosts"].as_array().unwrap().len(), 7);
    assert_eq!(report["activation_ready"], false);
    let workbuddy = report["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["host"] == "workbuddy")
        .unwrap();
    assert_eq!(workbuddy["registration"], "import_required");
    let mcp: Value =
        serde_json::from_slice(&fs::read(dir.path().join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(mcp["mcpServers"]["other"]["command"], "keep-me");
    assert!(Path::new(mcp["mcpServers"]["pm-studio"]["command"].as_str().unwrap()).is_file());
    let settings_path = dir.path().join(".claude/settings.json");
    let before = fs::read(&settings_path).unwrap();
    let settings: Value = serde_json::from_slice(&before).unwrap();
    assert_eq!(settings["permissions"]["deny"][0], "Bash(rm *)");
    assert_eq!(settings["hooks"]["Stop"].as_array().unwrap().len(), 2);
    for path in [
        ".codex/config.toml",
        ".codex/hooks.json",
        ".codebuddy/settings.json",
        ".workbuddy/settings.json",
        ".workbuddy/skills/pm-studio/SKILL.md",
        ".workbuddy/commands/PM.md",
        ".pm-studio/START.md",
        ".zcode/config.json",
        ".pm-studio/deepseek.cordis.yml",
        ".pm-studio/project.json",
    ] {
        assert!(dir.path().join(path).is_file(), "{path}");
    }
    let output = setup(dir.path());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read(settings_path).unwrap(), before);
}

#[test]
fn cli_setup_is_standalone_and_rejects_mixed_hosts_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let script = ".agents/skills/pm-studio/scripts/setup.mjs";
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(script);
    let run = |installer: &Path, hosts: &str, args: &[&str]| {
        Command::new("node")
            .arg(installer)
            .arg("--root")
            .arg(root)
            .args(["--hosts", hosts])
            .args(args)
            .output()
            .unwrap()
    };
    let binary = ["--binary", env!("CARGO_BIN_EXE_pm-studio")];
    let mixed = run(&source, "cli,codex", &binary);
    assert!(!mixed.status.success());
    assert!(String::from_utf8_lossy(&mixed.stderr).contains("cli 为独立安装方式"));
    assert_eq!(root.read_dir().unwrap().count(), 0);
    let installed = root.join(script);
    for result in [
        run(&source, "cli", &binary),
        run(&installed, "cli", &[]),
        run(&installed, "cli", &["--check"]),
    ] {
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["hosts"][0]["registration"], "standalone_cli");
        assert_eq!(report["hosts"][0]["hook"], "explicit_cli_required");
        assert_eq!(report["verification"]["mcp"], "passed");
        assert_eq!(report["activation_ready"], false);
    }
    for name in [
        ".codex",
        ".claude",
        ".mcp.json",
        ".codebuddy",
        ".workbuddy",
        ".zcode",
        ".pm-studio/deepseek.cordis.yml",
    ] {
        assert!(
            !root.join(name).exists(),
            "unexpected host configuration: {name}"
        );
    }
}

#[test]
fn atomcode_installation_is_portable_repeatable_and_keeps_existing_mcp_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original = json!({"mcpServers":{"other-mcp":{"command":"keep-existing","args":[]}}});
    fs::write(root.join(".mcp.json"), original.to_string()).unwrap();
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(".agents/skills/pm-studio/scripts/setup.mjs");
    let output = Command::new("node")
        .arg(source)
        .args([
            "--root",
            root.to_str().unwrap(),
            "--hosts",
            "atomcode",
            "--binary",
            env!("CARGO_BIN_EXE_pm-studio"),
            "--mode",
            "demo",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["hosts"][0]["host"], "atomcode");
    assert_eq!(report["hosts"][0]["hook"], "explicit_cli_required");
    assert_eq!(report["activation_ready"], false);
    let config: Value = serde_json::from_slice(&fs::read(root.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(
        config["mcpServers"]["other-mcp"],
        original["mcpServers"]["other-mcp"]
    );
    assert_eq!(config["mcpServers"].as_object().unwrap().len(), 2);
    for unexpected in [
        ".codex",
        ".claude",
        ".workbuddy",
        ".zcode",
        ".pm-studio/deepseek.cordis.yml",
        ".hooks.json",
    ] {
        assert!(!root.join(unexpected).exists(), "{unexpected}");
    }
    for reference in ["canvas.md", "design-reuse.md"] {
        assert_eq!(
            fs::read(
                root.join(".agents/skills/pm-studio/references")
                    .join(reference)
            )
            .unwrap(),
            fs::read(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(".agents/skills/pm-studio/references")
                    .join(reference)
            )
            .unwrap()
        );
    }
    let installed = root.join(".agents/skills/pm-studio/scripts/setup.mjs");
    let before_reinstall = fs::read(root.join(".mcp.json")).unwrap();
    for check in [false, true] {
        let mut command = Command::new("node");
        command
            .arg(&installed)
            .args(["--root", root.to_str().unwrap(), "--hosts", "atomcode"]);
        if check {
            command.arg("--check");
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(fs::read(root.join(".mcp.json")).unwrap(), before_reinstall);
    }
    let binary = root.join(".pm-studio/runtime/bin/pm-studio");
    let read = Command::new(binary)
        .env("PM_STUDIO_HOST", "AtomCode")
        .args([
            "--root",
            root.to_str().unwrap(),
            "call",
            "method_read",
            "--input",
            r#"{"id":"prototype-plan","reference":"canvas.md"}"#,
        ])
        .output()
        .unwrap();
    assert!(read.status.success());
    let body: Value = serde_json::from_slice(&read.stdout).unwrap();
    assert!(body["content"].as_str().unwrap().contains("内置画布"));
    let events =
        fs::read_to_string(root.join(".pm-studio/runtime/observability/events.jsonl")).unwrap();
    assert!(
        events
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .any(|event| event["host"] == "atomcode" && event["tool"] == "method_read")
    );
    let mut conflict = config;
    conflict["mcpServers"]["pm-studio"]["command"] = json!("another-project");
    fs::write(root.join(".mcp.json"), conflict.to_string()).unwrap();
    let output = Command::new("node")
        .arg(installed)
        .args(["--root", root.to_str().unwrap(), "--hosts", "atomcode"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(
        fs::read_to_string(root.join(".mcp.json")).unwrap(),
        conflict.to_string()
    );
}

fn hook(root: &Path, host: &str, event: &str) -> Value {
    hook_env(root, host, event, &[])
}

fn hook_env(root: &Path, host: &str, event: &str, env: &[(&str, &str)]) -> Value {
    let mut command = Command::new("node");
    command
        .arg(root.join(".pm-studio/runtime/hook.mjs"))
        .args([
            "--root",
            root.to_str().unwrap(),
            "--binary",
            env!("CARGO_BIN_EXE_pm-studio"),
            "--host",
            host,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in env {
        command.env(key, value);
    }
    let mut child = command.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(
            json!({"session_id":"test-session","cwd":root,"hook_event_name":event})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn strict_hook(root: &Path, host: &str, event: &str) -> Value {
    hook_env(root, host, event, &[("PM_STUDIO_STRICT_HOOK", "1")])
}

fn set_strict(root: &Path) {
    let mut workspace = pm_studio::workspace::Workspace::open(root).unwrap();
    workspace
        .set_gate_mode(pm_studio::workspace::GateMode::Strict)
        .unwrap();
}

fn mutate(root: &Path, tool: &str, input: Value) {
    let revision = api::execute(root, "project_open", json!({})).unwrap()["revision"].clone();
    api::execute(root, tool, json!({"operation_id":format!("op-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()),"expected_revision":revision,"input":input})).unwrap();
}

#[test]
fn hooks_block_new_unfinished_tasks_but_allow_waiting_and_unrelated_turns() {
    let dir = tempfile::tempdir().unwrap();
    assert!(setup(dir.path()).status.success());
    set_strict(dir.path());
    let hosts = [
        "codex",
        "claude-code",
        "codebuddy",
        "workbuddy",
        "zcode",
        "deepseek-harness",
    ];
    for host in hosts {
        strict_hook(dir.path(), host, "UserPromptSubmit");
        assert_eq!(strict_hook(dir.path(), host, "Stop"), json!({}));
    }
    mutate(
        dir.path(),
        "task_start",
        json!({"id":"task","contract":{"goal":"讨论售后","interaction":"discuss","scope":"project","strategy":"model_first","artifacts":[],"acceptance":["确认范围"],"authorization_basis":"用户要求"}}),
    );
    for host in hosts {
        let blocked = strict_hook(dir.path(), host, "Stop");
        if ["codebuddy", "workbuddy"].contains(&host) {
            assert_eq!(blocked["hookSpecificOutput"]["permissionDecision"], "deny");
        } else {
            assert_eq!(blocked["decision"], "block");
        }
        assert!(blocked["reason"].as_str().unwrap().contains("尚未完成"));
        for _ in 0..2 {
            assert!(strict_hook(dir.path(), host, "Stop")["reason"].is_string());
        }
        let stopped = strict_hook(dir.path(), host, "Stop");
        assert!(stopped["decision"].is_null());
        assert!(stopped["continue"].is_null());
        assert!(
            stopped["systemMessage"]
                .as_str()
                .unwrap()
                .contains("任务仍未完成")
        );
    }
    mutate(
        dir.path(),
        "task_status",
        json!({"id":"task","task_revision":1,"status":"waiting_input","reason":"等待用户确认范围"}),
    );
    for host in hosts {
        assert_eq!(strict_hook(dir.path(), host, "Stop"), json!({}));
    }
    mutate(
        dir.path(),
        "task_status",
        json!({"id":"task","task_revision":2,"status":"running","reason":"用户补充了目标"}),
    );
    for host in hosts {
        strict_hook(dir.path(), host, "UserPromptSubmit");
        assert_eq!(strict_hook(dir.path(), host, "Stop"), json!({}));
    }
}

#[test]
fn hook_errors_have_bounded_retries_and_reset_on_the_next_prompt() {
    let dir = tempfile::tempdir().unwrap();
    assert!(setup(dir.path()).status.success());
    set_strict(dir.path());
    let strict = [("PM_STUDIO_STRICT_HOOK", "1")];
    let project = dir.path().join(".pm-studio/project.json");
    let config = fs::read(&project).unwrap();
    for host in [
        "codex",
        "claude-code",
        "codebuddy",
        "workbuddy",
        "zcode",
        "deepseek-harness",
    ] {
        for broken_project in [false, true] {
            if broken_project {
                hook_env(dir.path(), host, "UserPromptSubmit", &strict);
                fs::write(&project, "{invalid").unwrap();
            }
            for _ in 0..3 {
                let blocked = hook_env(dir.path(), host, "Stop", &strict);
                assert!(blocked["reason"].as_str().unwrap().contains("无法完成检查"));
                if ["codebuddy", "workbuddy"].contains(&host) {
                    assert_eq!(blocked["hookSpecificOutput"]["permissionDecision"], "deny");
                } else {
                    assert_eq!(blocked["decision"], "block");
                }
            }
            let stopped = hook_env(dir.path(), host, "Stop", &strict);
            assert!(stopped["decision"].is_null());
            assert!(stopped["continue"].is_null());
            assert!(
                stopped["systemMessage"]
                    .as_str()
                    .unwrap()
                    .contains("自动重试结束")
            );
            fs::write(&project, &config).unwrap();
            hook_env(dir.path(), host, "UserPromptSubmit", &strict);
            assert_eq!(hook_env(dir.path(), host, "Stop", &strict), json!({}));
        }
    }
}

#[test]
fn invalid_or_conflicting_configuration_fails_before_installation() {
    for contents in [
        "{invalid",
        r#"{"mcpServers":{"pm-studio":{"command":"another-product"}}}"#,
    ] {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(".mcp.json"), contents).unwrap();
        let result = setup(dir.path());
        assert!(!result.status.success());
        assert_eq!(
            fs::read_to_string(dir.path().join(".mcp.json")).unwrap(),
            contents
        );
        assert!(!dir.path().join(".pm-studio/project.json").exists());
        assert!(!dir.path().join(".codex/config.toml").exists());
    }
}

#[cfg(unix)]
#[test]
fn installation_refuses_symlinked_configuration_directories() {
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("sentinel"), "keep").unwrap();
    for target in [outside.path().to_path_buf(), outside.path().join("missing")] {
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(&target, dir.path().join(".codex")).unwrap();
        let output = setup(dir.path());
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("配置路径不能是符号链接"));
        assert!(!dir.path().join(".pm-studio/project.json").exists());
    }
    assert_eq!(
        fs::read_to_string(outside.path().join("sentinel")).unwrap(),
        "keep"
    );
    assert!(!outside.path().join("config.toml").exists());
}

#[test]
fn check_detects_missing_hook_without_repairing_or_claiming_success() {
    let dir = tempfile::tempdir().unwrap();
    assert!(setup(dir.path()).status.success());
    let check = || {
        Command::new("node")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.agents/skills/pm-studio/scripts/setup.mjs"
            ))
            .args([
                "--root",
                dir.path().to_str().unwrap(),
                "--hosts",
                "all",
                "--check",
            ])
            .output()
            .unwrap()
    };
    assert!(check().status.success());
    let file = dir.path().join(".codex/hooks.json");
    fs::write(&file, "{}").unwrap();
    assert!(!check().status.success());
    assert_eq!(fs::read_to_string(file).unwrap(), "{}");
}

#[test]
fn desktop_registration_is_explicit_preserves_services_and_never_grants_trust() {
    let dir = tempfile::tempdir().unwrap();
    let user_config = tempfile::tempdir().unwrap();
    let registry = user_config.path().join("mcp.json");
    let approvals = user_config.path().join("mcp-approvals.json");
    fs::write(
        &registry,
        r#"{"mcpServers":{"existing":{"command":"keep"}}}"#,
    )
    .unwrap();
    fs::write(&approvals, "{\"existing\":true}").unwrap();
    fs::write(
        dir.path().join("AGENTS.md"),
        "# 用户项目\n保留原有产品规则。\n",
    )
    .unwrap();
    assert!(setup(dir.path()).status.success());
    assert!(!fs::read_to_string(&registry).unwrap().contains("pm-studio"));
    let invoke = |check: bool, explicit: bool| {
        let mut command = Command::new("node");
        command
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/.agents/skills/pm-studio/scripts/setup.mjs"
            ))
            .args(["--root", dir.path().to_str().unwrap(), "--hosts", "all"]);
        if explicit {
            command.args(["--workbuddy-config", user_config.path().to_str().unwrap()]);
        }
        if check {
            command.arg("--check");
        }
        command.output().unwrap()
    };
    let output = invoke(false, true);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let host = report["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|host| host["host"] == "workbuddy")
        .unwrap();
    assert_eq!(host["registration"], "user_registry_written");
    assert_eq!(host["session"], "not_verified");
    assert_eq!(report["activation_ready"], false);
    let saved = fs::read(&registry).unwrap();
    let config: Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(config["mcpServers"]["existing"]["command"], "keep");
    assert_eq!(config["mcpServers"].as_object().unwrap().len(), 2);
    assert_eq!(
        config["mcpServers"][host["server_name"].as_str().unwrap()]["args"][1],
        dir.path().canonicalize().unwrap().to_str().unwrap()
    );
    assert!(invoke(false, true).status.success());
    assert_eq!(fs::read(&registry).unwrap(), saved);
    assert_eq!(
        fs::read_to_string(&approvals).unwrap(),
        "{\"existing\":true}"
    );
    // Native editors may reorder keys or change whitespace without changing the server.
    let reformatted = format!("{}\n\n", serde_json::to_string(&config).unwrap());
    fs::write(&registry, &reformatted).unwrap();
    assert!(invoke(true, true).status.success());
    assert!(invoke(false, true).status.success());
    assert_eq!(fs::read_to_string(&registry).unwrap(), reformatted);
    let reinstall = invoke(false, false);
    assert!(reinstall.status.success());
    let reinstalled: Value = serde_json::from_slice(&reinstall.stdout).unwrap();
    assert_eq!(reinstalled["workbuddy_config"], report["workbuddy_config"]);
    let retained = reinstalled["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|host| host["host"] == "workbuddy")
        .unwrap();
    assert_eq!(retained["registration"], "previous_registry_not_checked");
    assert_eq!(fs::read_to_string(&registry).unwrap(), reformatted);
    assert!(invoke(true, false).status.success());
    fs::write(
        &registry,
        r#"{"mcpServers":{"existing":{"command":"keep"}}}"#,
    )
    .unwrap();
    let checked = invoke(true, false);
    assert!(!checked.status.success());
    assert!(!fs::read_to_string(&registry).unwrap().contains("pm-studio"));
    let instructions = fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
    assert!(instructions.starts_with("# 用户项目\n保留原有产品规则。\n"));
    assert_eq!(
        instructions
            .matches("<!-- BEGIN PM STUDIO ROUTING -->")
            .count(),
        1
    );
    assert!(instructions.contains("帮我做一个需求"));
    assert!(instructions.contains("/PM Studio"));
    let command = fs::read_to_string(dir.path().join(".workbuddy/commands/PM.md")).unwrap();
    assert!(command.contains("$ARGUMENTS"));
    assert!(command.contains(".agents/skills/pm-studio/SKILL.md"));
}

#[test]
fn deepseek_bundles_native_hooks_and_selects_mcp_by_profile() {
    let dir = tempfile::tempdir().unwrap();
    let output = setup(dir.path());
    assert!(output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let host = report["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|host| host["host"] == "deepseek-harness")
        .unwrap();
    assert_eq!(host["registration"], "overlay_load_required");
    assert_eq!(host["hook"], "configured_not_observed");
    assert_eq!(host["hook_adapter"], "native");
    assert_eq!(host["session"], "not_verified");
    let overlay: Value = serde_json::from_slice(
        &fs::read(dir.path().join(".pm-studio/deepseek.cordis.yml")).unwrap(),
    )
    .unwrap();
    assert_eq!(overlay.as_array().unwrap().len(), 2);
    assert_eq!(overlay[0]["id"], "mcp-manager");
    let servers = overlay[0]["config"]["servers"].as_object().unwrap();
    assert_eq!(servers.len(), 1);
    let server = &servers[host["server_name"].as_str().unwrap()];
    assert_eq!(server["transport"], "stdio");
    assert_eq!(server["args"][2], "serve");
    assert_eq!(server["env"]["PM_STUDIO_HOST"], "deepseek-harness");
    let headless: Value = serde_json::from_slice(
        &fs::read(dir.path().join(".pm-studio/deepseek.headless.cordis.yml")).unwrap(),
    )
    .unwrap();
    let client = &headless[0]["insert"][0];
    assert_eq!(client["name"], "@deepseek-ai/dsh-mcp-client");
    assert_eq!(client["config"]["serverName"], host["server_name"]);
    assert_eq!(client["config"]["command"], server["command"]);
    assert_eq!(headless[1], overlay[1]);
    let test = Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/deepseek_harness.mjs"
        ))
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(
        test.status.success(),
        "{}",
        String::from_utf8_lossy(&test.stderr)
    );
}

#[test]
fn deepseek_explicit_hook_bridge_survives_reinstall_and_check() {
    let dir = tempfile::tempdir().unwrap();
    assert!(setup(dir.path()).status.success());
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/.agents/skills/pm-studio/scripts/setup.mjs"
    );
    let invoke = |option: &str| {
        Command::new("node")
            .arg(script)
            .args([
                "--root",
                dir.path().to_str().unwrap(),
                "--hosts",
                "all",
                option,
            ])
            .output()
            .unwrap()
    };
    assert!(invoke("--deepseek-hooks").status.success());
    let overlay = dir.path().join(".pm-studio/deepseek.cordis.yml");
    let expected = fs::read(&overlay).unwrap();
    let parsed: Value = serde_json::from_slice(&expected).unwrap();
    assert_eq!(
        parsed[1]["insert"][0]["name"],
        "@deepseek-ai/dsh-hooks-claude-code"
    );
    assert!(setup(dir.path()).status.success());
    assert_eq!(fs::read(&overlay).unwrap(), expected);
    assert!(invoke("--check").status.success());

    let switched = invoke("--deepseek-native");
    assert!(
        switched.status.success(),
        "{}",
        String::from_utf8_lossy(&switched.stderr)
    );
    let receipt: Value = serde_json::from_slice(&switched.stdout).unwrap();
    assert_eq!(receipt["deepseek_hooks"], false);
    let native = fs::read(&overlay).unwrap();
    let web: Value = serde_json::from_slice(&native).unwrap();
    let headless: Value = serde_json::from_slice(
        &fs::read(dir.path().join(".pm-studio/deepseek.headless.cordis.yml")).unwrap(),
    )
    .unwrap();
    assert_eq!(web[1], headless[1]);
    assert_eq!(web[1]["insert"].as_array().unwrap().len(), 1);
    assert!(
        web[1]["insert"][0]["name"]
            .as_str()
            .unwrap()
            .ends_with("/deepseek-desktop/index.mjs")
    );
    assert!(setup(dir.path()).status.success());
    assert_eq!(fs::read(&overlay).unwrap(), native);
    assert!(invoke("--check").status.success());
}

#[test]
fn installation_preserves_conflicting_user_slash_commands() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join(".workbuddy/commands")).unwrap();
    let file = dir.path().join(".workbuddy/commands/PM.md");
    fs::write(&file, "user command").unwrap();
    assert!(!setup(dir.path()).status.success());
    assert_eq!(fs::read_to_string(&file).unwrap(), "user command");
    assert!(!dir.path().join(".pm-studio/project.json").exists());
}

#[test]
fn installation_updates_copied_skills_without_discarding_host_notes() {
    let dir = tempfile::tempdir().unwrap();
    let skill = dir.path().join(".workbuddy/skills/pm-studio");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\nname: pm-studio\ndescription: old\n---\nOld entry\n",
    )
    .unwrap();
    fs::write(skill.join("notes.md"), "user notes").unwrap();
    let result = setup(dir.path());
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        fs::read(skill.join("SKILL.md")).unwrap(),
        fs::read(dir.path().join(".agents/skills/pm-studio/SKILL.md")).unwrap()
    );
    assert_eq!(
        fs::read_to_string(skill.join("notes.md")).unwrap(),
        "user notes"
    );
    assert!(skill.join("agents/openai.yaml").is_file());
    assert_eq!(
        fs::read(skill.join("references/design-baseline.md")).unwrap(),
        fs::read(
            dir.path()
                .join(".agents/skills/pm-studio/references/design-baseline.md")
        )
        .unwrap()
    );
}

#[test]
fn completed_task_hook_rechecks_actual_inputs_and_evidence() {
    let dir = tempfile::tempdir().unwrap();
    assert!(setup(dir.path()).status.success());
    let root = dir.path();
    set_strict(root);
    let record = json!({"schema_version":1,"id":"model","title":"售后方案","kind":"source","status":"proposed","source_refs":[],"relations":[],"rationale":"","revisit_when":null,"source":{"kind":"model_inference","locator":"session/model","captured_at":"2026-12-03","published_at":null,"access_status":"obtained"},"body":"退货期限 15 天"});
    let mut user = record.clone();
    user["id"] = json!("user");
    user["source"]["kind"] = json!("user_statement");
    user["source"]["locator"] = json!("session/user");
    user["body"] = json!("仅核对给定规则：退货期限 15 天");
    let revision = api::execute(root, "project_open", json!({})).unwrap()["revision"].clone();
    api::execute(root,"changes_prepare",json!({"operation_id":"source","expected_revision":revision,"reason":"保存研讨依据","records":[record,user],"artifacts":[{"path":"pm/artifacts/spec.md","content":"退货期限 15 天"}]})).unwrap();
    mutate(root, "changes_apply", json!({"id":"source"}));
    mutate(
        root,
        "task_start",
        json!({"id":"task","contract":{"goal":"售后方案","interaction":"deliver","scope":"project","strategy":"model_first","artifacts":["spec"],"acceptance":["明确期限"],"authorization_basis":"用户要求","context_refs":["model"]}}),
    );
    let digest =
        api::execute(root, "context_read", json!({"id":"model"})).unwrap()["digest"].clone();
    fs::write(root.join("pm/artifacts/rules.json"), serde_json::to_vec(&json!([{"id":"term","source_refs":["model"],"decision":"15 天","status":"decided","actor":"买家","precondition":"查看规则","effect":"读到期限","failure":"错误内容拒绝"}])).unwrap()).unwrap();
    mutate(
        root,
        "artifact_register",
        json!({"id":"spec","kind":"document","path":"pm/artifacts/spec.md","rule_contract":"pm/artifacts/rules.json","inputs":["model"],"input_digests":{"model":digest},"checks":[],"business_rules":[{"id":"term","source_refs":["model"],"decision":"15 天","status":"decided","actor":"买家","precondition":"查看规则","effect":"读到期限","failure":"错误内容拒绝","success_case":"term","failure_case":null,"no_failure_reason":"固定文档读取；失败路径另行覆盖"}],"verification_cases":[{"id":"term","check":"business_review","procedure":"读取文档核对用户给定期限","expected":{"text":true},"assertions":[{"id":"text","pointer":"/text","operator":"equal","operand":{"kind":"literal","value":"退货期限 15 天"}}],"covers":["acceptance:明确期限","rule:term"]}]}),
    );
    let state = api::execute(root, "artifact_status", json!({"id":"spec"})).unwrap();
    let target = &state["manifest"]["artifact_digest"];
    let actual = fs::read_to_string(root.join("pm/artifacts/spec.md")).unwrap();
    fs::write(root.join("pm/artifacts/review.log"), serde_json::to_vec(&json!({"schema_version":1,"target_digest":target,"verification_digest":state["manifest"]["verification_digest"],"executor":"fixture-reader","case_id":"term","observations":{"text":actual,"citations":[{"path":"pm/artifacts/spec.md","quote":actual}],"rationale":"读取给定期限原文核对固定预期"},"errors":[],"attachments":[]})).unwrap()).unwrap();
    fs::write(root.join("pm/artifacts/review.json"), serde_json::to_vec(&json!({"schema_version":2,"target_digest":target,"verification_digest":state["manifest"]["verification_digest"],"executor":"fixture-reader","check":"business_review","results":[{"case_id":"term","actual":{"text":true},"evidence":["pm/artifacts/review.log"]}]})).unwrap()).unwrap();
    mutate(
        root,
        "artifact_check",
        json!({"id":"spec","reports":[{"target_digest":target,"executor":"fixture-reader","check":"business_review","status":"passed","evidence":["pm/artifacts/review.json"],"limitations":[]}]}),
    );
    for stage in ["knowledge", "synthesis", "delivery", "validation"] {
        let revision =
            api::execute(root, "task_resume", json!({"id":"task"})).unwrap()["task"]["revision"]
                .clone();
        let mut result = json!({"summary":"完成业务分析","source_refs":["model"],"evidence":[],"unresolved":[],"acceptance":[{"criterion":"明确期限","evidence_refs":["model"]}]});
        if stage == "synthesis" {
            result["assessment"] = json!({"questions":["期限如何确定"],"domain_model":"订单与售后","model_sources":["model"],"external_sources":[],"options":["7 天","15 天"],"recommendation":"15 天","conflicts":[],"search_limitations":["固定输入回归"],"research":{"mode":"bounded_change","rationale":"仅验证用户给定期限","basis_refs":["user"],"comparisons":[]}});
        }
        mutate(
            root,
            "task_checkpoint",
            json!({"id":"task","task_revision":revision,"stage":stage,"result":result}),
        );
    }
    let revision =
        api::execute(root, "task_resume", json!({"id":"task"})).unwrap()["task"]["revision"]
            .clone();
    mutate(
        root,
        "task_finish",
        json!({"id":"task","task_revision":revision}),
    );
    let check_input = json!({"operation_id":"observed-check","expected_revision":api::execute(root,"project_open",json!({})).unwrap()["revision"],"input":{"id":"spec","reports":[]}});
    let checked = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args([
            "--root",
            root.to_str().unwrap(),
            "call",
            "artifact_check",
            "--input",
            &check_input.to_string(),
        ])
        .env("PM_STUDIO_TASK_ID", "task")
        .env("PM_STUDIO_RUN_ID", "observed-cli")
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let observed = pm_studio::observability::diagnostics(root).unwrap();
    assert_eq!(observed["counts"]["usage:cli:success"], 1);
    assert_eq!(observed["latest_gates"]["usage:spec"]["gate_passed"], true);
    assert!(observed["latest_gates"]["usage:spec"]["verification_digest"].is_string());
    strict_hook(root, "codex", "UserPromptSubmit");
    assert_eq!(strict_hook(root, "codex", "Stop"), json!({}));
    let task_path = root.join(".pm-studio/runs/task.json");
    let original_task = fs::read(&task_path).unwrap();
    let mut legacy_task: Value = serde_json::from_slice(&original_task).unwrap();
    legacy_task["results"]["synthesis"]["assessment"]
        .as_object_mut()
        .unwrap()
        .remove("research");
    fs::write(&task_path, serde_json::to_vec(&legacy_task).unwrap()).unwrap();
    let blocked = strict_hook(root, "codex", "Stop");
    assert!(blocked.to_string().contains("RESEARCH_REQUIRED"));
    fs::write(&task_path, original_task).unwrap();
    fs::write(
        root.join("pm/artifacts/spec.md"),
        "改为 30 天，未经重新检查",
    )
    .unwrap();
    let result = strict_hook(root, "codex", "Stop");
    assert_eq!(result["decision"], "block");
    let observed = pm_studio::observability::diagnostics(root).unwrap();
    assert_eq!(
        observed["latest_gates"]["hook_check:spec"]["gate_passed"],
        false
    );
    assert!(
        observed["latest_gates"]["hook_check:spec"]["issue_count"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(
        result["reason"]
            .as_str()
            .unwrap()
            .contains("产物 spec 未通过")
    );
    assert_eq!(
        api::execute(root, "task_resume", json!({"id":"task"})).unwrap()["task"]["status"],
        "completed"
    );
    // 历史完成任务的登记丢失：保存有问题的基线，但不毒化新任务。
    fs::remove_file(root.join("pm/manifests/spec.json")).unwrap();
    assert!(strict_hook(root, "workbuddy", "UserPromptSubmit")["hookSpecificOutput"].is_object());
    assert_eq!(strict_hook(root, "workbuddy", "Stop"), json!({}));
    mutate(
        root,
        "task_start",
        json!({"id":"new-task","contract":{"goal":"新需求","interaction":"discuss","scope":"project","strategy":"model_first","artifacts":[],"acceptance":["确认范围"],"authorization_basis":"用户要求"}}),
    );
    let blocked = strict_hook(root, "workbuddy", "Stop");
    assert_eq!(blocked["hookSpecificOutput"]["permissionDecision"], "deny");
    assert!(blocked["reason"].as_str().unwrap().contains("new-task"));
    assert!(!blocked["reason"].as_str().unwrap().contains("缺少有效"));
    let diag = pm_studio::observability::diagnostics(root).unwrap();
    assert_eq!(
        diag["latest_hooks"]["usage:workbuddy:UserPromptSubmit"]["baseline_saved"],
        true
    );
    assert!(
        diag["latest_hooks"]["usage:workbuddy:UserPromptSubmit"]["issue_count"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(
        diag["latest_hooks"]["usage:workbuddy:Stop"]["decision"],
        "block_requested"
    );
    assert_eq!(diag["unfinished_calls"], 0);
    let explicit = Command::new("node")
        .arg(root.join(".pm-studio/runtime/hook.mjs"))
        .args([
            "--root",
            root.to_str().unwrap(),
            "--binary",
            env!("CARGO_BIN_EXE_pm-studio"),
            "--host",
            "cli",
            "--task",
            "task",
        ])
        .env("PM_STUDIO_RUN_ID", "observed-cli")
        .output()
        .unwrap();
    assert_eq!(explicit.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<Value>(&explicit.stdout).unwrap()["passed"],
        false
    );
    let output = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args([
            "--root",
            root.to_str().unwrap(),
            "diagnostics",
            "--task",
            "task",
            "--run",
            "observed-cli",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let diag: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(diag["counts"]["usage:cli:success"], 1);
    assert_eq!(
        diag["latest_hooks"]["usage:cli:ExplicitCheck"]["outcome"],
        "failed"
    );
    assert_eq!(diag["host_enforcement"], "not_verified");
    assert!(
        diag["uncorrelated_task_events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["event"] == "Stop" && event["run_id"].is_null())
    );
    let hook_hash = &diag["latest_hooks"]["usage:cli:ExplicitCheck"]["hook_invocation_hash"];
    assert!(
        diag["timeline"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["purpose"] == "hook_check"
                && event["task_id"] == "task"
                && &event["hook_invocation_hash"] == hook_hash)
    );
}

#[test]
fn diagnostics_separates_setup_calls_and_keeps_inputs_private() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    let original = api::execute(root, "project_open", json!({})).unwrap()["revision"].clone();
    let output = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args([
            "--root",
            root.to_str().unwrap(),
            "call",
            "method_search",
            "--input",
            r#"{"query":"secret-prompt-value","limit":1}"#,
        ])
        .env("PM_STUDIO_HOST", "workbuddy")
        .env("PM_STUDIO_SESSION_ID", "private-session-value")
        .output()
        .unwrap();
    assert!(output.status.success());
    let output = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args([
            "--root",
            root.to_str().unwrap(),
            "call",
            "task_resume",
            "--input",
            r#"{"id":"absent"}"#,
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let diag = pm_studio::observability::diagnostics(root).unwrap();
    assert!(diag["counts"]["setup_probe:mcp:success"].as_u64().unwrap() >= 3);
    assert_eq!(diag["counts"]["usage:cli:success"], 1);
    assert_eq!(diag["counts"]["usage:cli:error"], 1);
    assert_eq!(diag["errors"]["IO_ERROR"], 1);
    assert_eq!(diag["host_enforcement"], "not_verified");
    assert_eq!(diag["unfinished_calls"], 0);
    let log =
        fs::read_to_string(root.join(".pm-studio/runtime/observability/events.jsonl")).unwrap();
    assert!(!log.contains("secret-prompt-value"));
    assert!(!log.contains("private-session-value"));
    let observed = log
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|e| e["host"] == "workbuddy")
        .unwrap();
    assert_eq!(observed["session_hash"].as_str().unwrap().len(), 64);
    assert_eq!(
        api::execute(root, "project_open", json!({})).unwrap()["revision"],
        original
    );
    let file = root.join(".pm-studio/runtime/observability/events.jsonl");
    let before = fs::read(&file).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args(["--root", root.to_str().unwrap(), "diagnostics"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(fs::read(file).unwrap(), before);
}

#[cfg(unix)]
fn v45_source_fixture(dir: &Path) -> (std::path::PathBuf, String) {
    use std::os::unix::fs::PermissionsExt;
    let source = dir.join("source");
    fs::create_dir_all(source.join("src")).unwrap();
    fs::create_dir_all(source.join("methods")).unwrap();
    fs::write(
        source.join("Cargo.toml"),
        format!(
            "[package]\nname = \"pm-studio\"\nversion = \"{}\"\nedition = \"2021\"\n",
            env!("CARGO_PKG_VERSION")
        ),
    )
    .unwrap();
    fs::write(source.join("Cargo.lock"), "# fixture\n").unwrap();
    fs::write(source.join("build.rs"), "fn main() {}\n").unwrap();
    fs::write(source.join("src/main.rs"), "fn main() {}\n").unwrap();
    fs::write(source.join("methods/readme.md"), "fixture\n").unwrap();
    for args in [
        vec!["init", "-q"],
        vec!["config", "user.email", "v45@example.invalid"],
        vec!["config", "user.name", "v45 fixture"],
        vec!["add", "-A"],
        vec!["commit", "-qm", "fixture"],
    ] {
        let status = Command::new("git")
            .args(&args)
            .current_dir(&source)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }
    let head = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&source)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();
    fs::set_permissions(
        source.join("src/main.rs"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    (source, head)
}

#[cfg(unix)]
fn v45_fake_cargo(dir: &Path, log: &Path, target_log: &Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(dir).unwrap();
    let cargo = dir.join("cargo");
    fs::write(
        &cargo,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$FAKE_CARGO_LOG\"\nprintf '%s\\n' \"$CARGO_TARGET_DIR\" >> \"$FAKE_CARGO_TARGET_LOG\"\nmkdir -p \"$CARGO_TARGET_DIR/debug\"\ncp \"$FAKE_PM_BINARY\" \"$CARGO_TARGET_DIR/debug/pm-studio\"\nchmod 755 \"$CARGO_TARGET_DIR/debug/pm-studio\"\nexit 0\n",
    )
    .unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
    let _ = (log, target_log);
    cargo
}

#[cfg(unix)]
fn v45_source_setup(
    root: &Path,
    source: &Path,
    home: &Path,
    cargo_bin: &Path,
    log: &Path,
    target_log: &Path,
) -> Output {
    Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.agents/skills/pm-studio/scripts/setup.mjs"
        ))
        .args([
            "--root",
            root.to_str().unwrap(),
            "--hosts",
            "deepseek-harness",
        ])
        .args(["--source", source.to_str().unwrap()])
        .env("PM_STUDIO_HOME", home)
        .env(
            "PATH",
            format!(
                "{}:{}",
                cargo_bin.parent().unwrap().display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env("FAKE_CARGO_LOG", log)
        .env("FAKE_CARGO_TARGET_LOG", target_log)
        .env("FAKE_PM_BINARY", env!("CARGO_BIN_EXE_pm-studio"))
        .output()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn v45_setup_binary_upgrade_removes_legacy_runtime_source() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let legacy = root.join(".pm-studio/runtime/source/target/release");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("stale.bin"), vec![0u8; 4 * 1024 * 1024]).unwrap();
    assert!(root.join(".pm-studio/runtime/source").exists());
    let output = setup(root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !root.join(".pm-studio/runtime/source").exists(),
        "binary upgrade must reclaim legacy runtime/source"
    );
}

#[cfg(unix)]
#[test]
fn v45_setup_clean_source_reuses_shared_cache_and_dirty_source_never_does() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (source, head) = v45_source_fixture(dir.path());
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let log = dir.path().join("cargo.log");
    let target_log = dir.path().join("target.log");
    let cargo = v45_fake_cargo(&dir.path().join("fakebin"), &log, &target_log);
    let cache = home.join("cache/bin").join(format!(
        "pm-studio-{}-{}",
        env!("CARGO_PKG_VERSION"),
        &head[..12]
    ));
    fs::create_dir_all(cache.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_pm-studio"), &cache).unwrap();
    fs::set_permissions(&cache, fs::Permissions::from_mode(0o755)).unwrap();
    let clean_root = dir.path().join("clean-root");
    fs::create_dir_all(&clean_root).unwrap();
    let output = v45_source_setup(&clean_root, &source, &home, &cargo, &log, &target_log);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !log.exists(),
        "clean source must reuse matching cache without cargo"
    );
    assert!(clean_root.join(".pm-studio/runtime/bin/pm-studio").exists());
    assert!(!clean_root.join(".pm-studio/runtime/source").exists());

    fs::OpenOptions::new()
        .append(true)
        .open(source.join("src/main.rs"))
        .unwrap()
        .write_all(b"\n// dirty\n")
        .unwrap();
    let dirty_root = dir.path().join("dirty-root");
    fs::create_dir_all(&dirty_root).unwrap();
    let output = v45_source_setup(&dirty_root, &source, &home, &cargo, &log, &target_log);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(log.exists(), "dirty source must not reuse old cache");
    let args = fs::read_to_string(&log).unwrap();
    assert!(args.contains("build") && args.contains("--locked"));
    let target = fs::read_to_string(&target_log).unwrap();
    assert_eq!(
        Path::new(target.trim()),
        home.join("cache/cargo-target").as_path(),
        "default CARGO_TARGET_DIR must be the shared compile cache"
    );
    assert!(!target.contains("runtime/source/target"));

    let binary_root = dir.path().join("binary-root");
    fs::create_dir_all(&binary_root).unwrap();
    fs::write(&cache, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&cache, fs::Permissions::from_mode(0o755)).unwrap();
    let output = Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.agents/skills/pm-studio/scripts/setup.mjs"
        ))
        .args([
            "--root",
            binary_root.to_str().unwrap(),
            "--hosts",
            "deepseek-harness",
        ])
        .args(["--binary", env!("CARGO_BIN_EXE_pm-studio")])
        .env("PM_STUDIO_HOME", &home)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "--binary must ignore old cache: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn observations_are_bounded_validate_input_and_tolerate_storage_failure() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    let log = root.join(".pm-studio/runtime/observability/events.jsonl");
    let observation = json!({"invocation_id":"bounded-hook","host":"workbuddy","session_id":"session","task_id":null,"event":"Stop","outcome":"failed","duration_ms":12,"error_code":"CHECK_FAILED","issue_count":2,"decision":"block_requested","baseline_saved":true});
    for _ in 0..4 {
        fs::write(&log, vec![b'\n'; 2 * 1024 * 1024]).unwrap();
        pm_studio::observability::observe_hook(
            root,
            serde_json::from_value(observation.clone()).unwrap(),
        )
        .unwrap();
    }
    let dir_log = log.parent().unwrap();
    assert!(dir_log.join("events.1.jsonl").exists());
    assert!(dir_log.join("events.2.jsonl").exists());
    assert!(!dir_log.join("events.3.jsonl").exists());
    let mut invalid = observation.clone();
    invalid["prompt"] = json!("secret");
    assert!(serde_json::from_value::<pm_studio::observability::HookObservation>(invalid).is_err());
    let mut invalid = observation;
    invalid["error_code"] = json!("secret credential value");
    assert!(
        pm_studio::observability::observe_hook(root, serde_json::from_value(invalid).unwrap())
            .is_err()
    );
    fs::remove_file(&log).unwrap();
    fs::create_dir(&log).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args([
            "--root",
            root.to_str().unwrap(),
            "call",
            "project_open",
            "--input",
            "{}",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("PM_STUDIO_OBSERVATION_FAILED"));
}

#[test]
fn concurrent_cli_calls_preserve_complete_event_pairs() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    let mut children = Vec::new();
    for _ in 0..12 {
        children.push(
            Command::new(env!("CARGO_BIN_EXE_pm-studio"))
                .args([
                    "--root",
                    root.to_str().unwrap(),
                    "call",
                    "method_search",
                    "--input",
                    r#"{"query":"workspace","limit":1}"#,
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
    }
    for child in children {
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
    }
    let report = pm_studio::observability::diagnostics(root).unwrap();
    assert_eq!(report["counts"]["usage:cli:success"], 12);
    assert_eq!(report["unfinished_calls"], 0);
    assert_eq!(report["malformed_lines"], 0);
}

#[cfg(unix)]
#[test]
fn observation_symlinks_are_rejected_without_touching_external_data() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    api::execute(dir.path(),"project_open",json!({"initialize":{"schema_version":1,"id":"probe","name":"probe","mode":"project","data_root":"pm","personal_roots":[]}})).unwrap();
    fs::create_dir_all(dir.path().join(".pm-studio/runtime")).unwrap();
    fs::write(outside.path().join("events.jsonl"), "sentinel").unwrap();
    std::os::unix::fs::symlink(
        outside.path(),
        dir.path().join(".pm-studio/runtime/observability"),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pm-studio"))
        .args([
            "--root",
            dir.path().to_str().unwrap(),
            "call",
            "project_open",
            "--input",
            "{}",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("PM_STUDIO_OBSERVATION_FAILED"));
    assert_eq!(
        fs::read_to_string(outside.path().join("events.jsonl")).unwrap(),
        "sentinel"
    );
    assert_eq!(
        pm_studio::observability::diagnostics(dir.path())
            .unwrap_err()
            .code,
        "PATH_REJECTED"
    );
}

#[test]
fn diagnostics_exposes_unfinished_and_malformed_observations() {
    let dir = tempfile::tempdir().unwrap();
    assert!(setup(dir.path()).status.success());
    let input = json!({"invocation_id":"interrupted-hook","host":"workbuddy","session_id":"session","task_id":null,"event":"Stop","outcome":"started","duration_ms":0,"error_code":null,"issue_count":0,"decision":"none","baseline_saved":false});
    pm_studio::observability::observe_hook(dir.path(), serde_json::from_value(input).unwrap())
        .unwrap();
    let mut log = fs::OpenOptions::new()
        .append(true)
        .open(
            dir.path()
                .join(".pm-studio/runtime/observability/events.jsonl"),
        )
        .unwrap();
    log.write_all(b"{invalid\n").unwrap();
    let diag = pm_studio::observability::diagnostics(dir.path()).unwrap();
    assert_eq!(diag["unfinished_calls"], 1);
    assert_eq!(diag["malformed_lines"], 1);
    assert!(diag["latest_hooks"]["usage:workbuddy:Stop"].is_null());
}

#[test]
fn diagnostics_preserves_legacy_events_and_exposes_retention_limits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    api::execute(root,"project_open",json!({"initialize":{"schema_version":1,"id":"history","name":"历史观测","mode":"project","data_root":"pm","personal_roots":[]}})).unwrap();
    let input = json!({"invocation_id":"legacy-hook","host":"codex","session_id":null,"task_id":null,"event":"Stop","outcome":"success","duration_ms":0,"error_code":null,"issue_count":0,"decision":"allow","baseline_saved":true});
    pm_studio::observability::observe_hook(root, serde_json::from_value(input.clone()).unwrap())
        .unwrap();
    let file = root.join(".pm-studio/runtime/observability/events.jsonl");
    let mut legacy: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    legacy["schema_version"] = json!(1);
    for field in [
        "run_id",
        "stage",
        "stage_after",
        "task_revision",
        "task_revision_after",
        "method_id",
        "method_reference",
        "method_version",
        "method_digest",
        "parent_event_id",
        "hook_invocation_hash",
        "check_execution",
        "checks",
        "checked_task_ids",
    ] {
        legacy.as_object_mut().unwrap().remove(field);
    }
    fs::write(&file, format!("{legacy}\n")).unwrap();
    fs::rename(&file, file.with_file_name("events.1.jsonl")).unwrap();
    for index in 0..130 {
        let mut event = input.clone();
        event["invocation_id"] = json!(format!("hook-{index}"));
        event["outcome"] = json!("started");
        pm_studio::observability::observe_hook(
            root,
            serde_json::from_value(event.clone()).unwrap(),
        )
        .unwrap();
        event["outcome"] = json!("success");
        pm_studio::observability::observe_hook(root, serde_json::from_value(event).unwrap())
            .unwrap();
    }
    let diag = pm_studio::observability::diagnostics(root).unwrap();
    assert_eq!(diag["events"], 261);
    assert_eq!(diag["malformed_lines"], 0);
    assert_eq!(diag["retention"]["rotated_files_present"], true);
    assert_eq!(diag["retention"]["history_complete"], false);
    assert_eq!(diag["retention"]["completed_without_start"], 1);
    assert_eq!(diag["timeline"].as_array().unwrap().len(), 256);
    assert_eq!(diag["timeline_truncated"], true);
    assert_eq!(diag["unfinished_calls"], 0);
    let scoped = api::execute(
        root,
        "runtime_diagnostics",
        json!({"task_id":"deleted-task","run_id":"old-run"}),
    )
    .unwrap();
    assert_eq!(scoped["task_state"]["status"], "unavailable");
    assert_eq!(scoped["task_state"]["error_code"], "IO_ERROR");
}

#[test]
fn v48_fast_hook_first_prompt_is_one_line_then_l0_quiet_and_stop_ignores_completed_history() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    // 历史已完成任务（含旧 change_tier 缺省）绝不阻断日常改图。
    fs::write(
        root.join(".pm-studio/runs/history.json"),
        serde_json::to_vec(&json!({"id":"history","status":"completed","contract":{}})).unwrap(),
    )
    .unwrap();
    fs::write(root.join("legacy.html"), "<h1>旧 HTML</h1>").unwrap();

    let first = hook(root, "codex", "UserPromptSubmit");
    let line = first["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(line.starts_with("[PM Studio]"));
    assert!(line.contains(".agents/skills/pm-studio/SKILL.md"));
    assert!(!line.contains("setup.json"));
    assert!(!line.contains("task_finish"));
    assert!(
        line.chars().count() < 180,
        "{} chars: {line}",
        line.chars().count()
    );

    // 第 2 轮：{}、<100ms（取 5 次最快值，Node 启动抖动下仍留余量）。
    let mut fastest = u128::MAX;
    for _ in 0..5 {
        let started = std::time::Instant::now();
        let second = hook(root, "codex", "UserPromptSubmit");
        fastest = fastest.min(started.elapsed().as_millis());
        assert_eq!(second, json!({}));
    }
    assert!(fastest < 100, "fast UserPromptSubmit took {fastest}ms");

    let mut stop_fastest = u128::MAX;
    for _ in 0..5 {
        let started = std::time::Instant::now();
        let stopped = hook(root, "codex", "Stop");
        stop_fastest = stop_fastest.min(started.elapsed().as_millis());
        assert_eq!(stopped, json!({}));
    }
    assert!(stop_fastest < 100, "fast Stop took {stop_fastest}ms");
    fs::write(root.join("legacy.html"), "<h1>改完的旧 HTML</h1>").unwrap();
    assert_eq!(hook(root, "codex", "Stop"), json!({}));
}

#[test]
fn v48_fast_pending_cart_pointer_and_active_full_delivery_task_is_targeted() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    assert!(
        !hook(root, "codex", "UserPromptSubmit")["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("待处理变更篮派单")
    );
    fs::create_dir_all(root.join(".pm-studio/workbench")).unwrap();
    fs::write(
        root.join(".pm-studio/workbench/requests.json"),
        serde_json::to_vec(&json!({"schema_version":1,"requests":[{"id":"req-1","status":"pending","kind":"doc"}]})).unwrap(),
    )
    .unwrap();
    let pointer = hook(root, "codex", "UserPromptSubmit");
    let line = pointer["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(line.contains("1 条待处理变更篮派单"));
    assert!(line.contains("workbench_requests(action:\"list\")"));
    assert_eq!(hook(root, "codex", "UserPromptSubmit"), json!({}));

    mutate(
        root,
        "task_start",
        json!({"id":"active-full","contract":{"goal":"正式交付","interaction":"discuss","scope":"project","strategy":"model_first","artifacts":[],"acceptance":["验收"],"authorization_basis":"用户要求"}}),
    );
    let blocked = hook(root, "codex", "Stop");
    assert_eq!(blocked["decision"], "block");
    let reason = blocked["reason"].as_str().unwrap();
    assert!(reason.contains("active-full"));
    assert!(reason.contains("尚未完成"));
    assert!(reason.contains("pm_tool_call(task_status)"));
    assert!(!reason.contains("顶栏"));
}

#[test]
fn v51_single_mode_ignores_legacy_strict_gate_mode_and_explicit_task_checks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    mutate(
        root,
        "task_start",
        json!({"id":"legacy-strict","contract":{"goal":"历史遗留任务","interaction":"discuss","scope":"project","strategy":"model_first","artifacts":[],"acceptance":["确认范围"],"authorization_basis":"用户要求"}}),
    );
    // 老项目 project.json 残留 gate_mode: strict。
    set_strict(root);
    let first = hook(root, "codex", "UserPromptSubmit");
    let line = first["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(line.starts_with("[PM Studio]"), "{line}");
    assert!(!line.contains("严格交付模式"));
    // 单一实用模式：历史未触碰任务不再被 Stop 重阻塞（旧 strict 会阻断）。
    assert_eq!(hook(root, "codex", "Stop"), json!({}));
    // 本轮新建的 full_delivery 任务仍走轻量检查。
    mutate(
        root,
        "task_start",
        json!({"id":"fresh-task","contract":{"goal":"本轮新任务","interaction":"discuss","scope":"project","strategy":"model_first","artifacts":[],"acceptance":["确认范围"],"authorization_basis":"用户要求"}}),
    );
    let blocked = hook(root, "codex", "Stop");
    assert_eq!(blocked["decision"], "block");
    let reason = blocked["reason"].as_str().unwrap();
    assert!(reason.contains("fresh-task"));
    assert!(!reason.contains("legacy-strict"));
    assert!(!reason.contains("顶栏"));

    // 显式 --task 在单一模式下仍完整核验。
    let mut child = Command::new("node")
        .arg(root.join(".pm-studio/runtime/hook.mjs"))
        .args([
            "--root",
            root.to_str().unwrap(),
            "--binary",
            env!("CARGO_BIN_EXE_pm-studio"),
            "--host",
            "cli",
            "--task",
            "legacy-strict",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"{}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["passed"], false);
    assert_eq!(value["tasks"]["legacy-strict"]["status"], "running");
}

#[test]
fn v481_fast_pending_count_decrease_is_silently_saved_and_next_increase_reannounces() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    hook(root, "codex", "UserPromptSubmit");
    fs::create_dir_all(root.join(".pm-studio/workbench")).unwrap();
    let one =
        json!({"schema_version":1,"requests":[{"id":"req-1","status":"pending","kind":"doc"}]});
    fs::write(
        root.join(".pm-studio/workbench/requests.json"),
        serde_json::to_vec(&one).unwrap(),
    )
    .unwrap();
    let line = hook(root, "codex", "UserPromptSubmit")["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(line.contains("1 条待处理变更篮派单"));

    // 1 → 0：L0 必须静默写回 pending_count=0，不能注入上下文。
    let empty = json!({"schema_version":1,"requests":[]});
    fs::write(
        root.join(".pm-studio/workbench/requests.json"),
        serde_json::to_vec(&empty).unwrap(),
    )
    .unwrap();
    assert_eq!(hook(root, "codex", "UserPromptSubmit"), json!({}));
    let states = fs::read_dir(root.join(".pm-studio/runtime/hook-state"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .map(|entry| serde_json::from_slice::<Value>(&fs::read(entry.path()).unwrap()).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(states.len(), 1);
    assert_eq!(states[0]["pending_count"], 0);

    // 0 → 1：回落已写回，所以必须再次触发 L1 轻提示。
    fs::write(
        root.join(".pm-studio/workbench/requests.json"),
        serde_json::to_vec(&one).unwrap(),
    )
    .unwrap();
    let again = hook(root, "codex", "UserPromptSubmit")["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(again.contains("1 条待处理变更篮派单"));
}

fn hook_state_json(root: &Path) -> Value {
    let mut states = fs::read_dir(root.join(".pm-studio/runtime/hook-state"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .map(|entry| serde_json::from_slice::<Value>(&fs::read(entry.path()).unwrap()).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(states.len(), 1);
    states.remove(0)
}

#[test]
fn v50_wp04_fast_hook_legacy_running_task_is_silent_and_snapshot_refreshed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    mutate(
        root,
        "task_start",
        json!({"id":"legacy-running","contract":{"goal":"旧遗留任务","interaction":"discuss","scope":"project","strategy":"model_first","artifacts":[],"acceptance":["确认范围"],"authorization_basis":"用户要求"}}),
    );
    let task: Value = serde_json::from_slice(
        &fs::read(root.join(".pm-studio/runs/legacy-running.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(task["status"], "running");
    assert!(task["contract"].get("change_tier").is_none());

    // 首轮轻提示记录本轮起点快照，并在提示中列出新增的 running full_delivery 任务 ID。
    let first = hook(root, "codex", "UserPromptSubmit");
    let line = first["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(line.contains("legacy-running"));
    let state = hook_state_json(root);
    assert_eq!(state["full_tasks"]["legacy-running"]["status"], "running");
    assert_eq!(state["full_tasks"]["legacy-running"]["revision"], 1);
    assert_eq!(
        state["full_tasks"]["legacy-running"]["stage"],
        task["stage"]
    );

    // 之后连续两轮 UserPromptSubmit 静默，快照仍是同一份本轮起点。
    assert_eq!(hook(root, "codex", "UserPromptSubmit"), json!({}));
    assert_eq!(hook(root, "codex", "UserPromptSubmit"), json!({}));
    assert_eq!(
        hook_state_json(root)["full_tasks"]["legacy-running"]["status"],
        "running"
    );
    // 历史遗留、本轮未触碰的 running 任务不再阻断 Stop。
    assert_eq!(hook(root, "codex", "Stop"), json!({}));
}

#[test]
fn v50_wp04_fast_hook_blocks_new_running_full_delivery_task() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    assert!(hook(root, "codex", "UserPromptSubmit")["hookSpecificOutput"].is_object());
    mutate(
        root,
        "task_start",
        json!({"id":"fresh-running","contract":{"goal":"本轮新任务","interaction":"discuss","scope":"project","strategy":"model_first","artifacts":[],"acceptance":["确认范围"],"authorization_basis":"用户要求"}}),
    );
    let blocked = hook(root, "codex", "Stop");
    assert_eq!(blocked["decision"], "block");
    let reason = blocked["reason"].as_str().unwrap();
    assert!(reason.contains("fresh-running"));
    assert!(reason.contains("尚未完成"));
}

#[test]
fn v50_wp04_fast_hook_blocks_completed_task_with_invalid_artifact_this_round() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    assert!(hook(root, "codex", "UserPromptSubmit")["hookSpecificOutput"].is_object());
    mutate(
        root,
        "task_start",
        json!({"id":"stale-done","contract":{"goal":"本轮完成但产物失效","interaction":"discuss","scope":"project","strategy":"model_first","artifacts":["spec"],"acceptance":["确认范围"],"authorization_basis":"用户要求"}}),
    );
    let task_path = root.join(".pm-studio/runs/stale-done.json");
    let mut task: Value = serde_json::from_slice(&fs::read(&task_path).unwrap()).unwrap();
    task["status"] = json!("completed");
    task["revision"] = json!(task["revision"].as_u64().unwrap() + 1);
    fs::write(&task_path, serde_json::to_vec(&task).unwrap()).unwrap();
    let blocked = hook(root, "codex", "Stop");
    assert_eq!(blocked["decision"], "block");
    let reason = blocked["reason"].as_str().unwrap();
    assert!(reason.contains("spec"));
    assert!(reason.contains("ARTIFACT_UNREGISTERED"));
}

#[test]
fn v50_wp04_fast_hook_allows_waiting_input_after_new_task_this_round() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(setup(root).status.success());
    assert!(hook(root, "codex", "UserPromptSubmit")["hookSpecificOutput"].is_object());
    mutate(
        root,
        "task_start",
        json!({"id":"waiting-task","contract":{"goal":"本轮等待任务","interaction":"discuss","scope":"project","strategy":"model_first","artifacts":[],"acceptance":["确认范围"],"authorization_basis":"用户要求"}}),
    );
    mutate(
        root,
        "task_status",
        json!({"id":"waiting-task","task_revision":1,"status":"waiting_input","reason":"等待用户确认范围"}),
    );
    assert_eq!(hook(root, "codex", "Stop"), json!({}));
}

#[test]
fn v52_08_launcher_isolated_record_mutex_and_trust() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let trusted = tempfile::tempdir().unwrap();
    let review_copy = tempfile::tempdir().unwrap();
    let receipts = tempfile::tempdir().unwrap();
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/.agents/skills/pm-studio/scripts/launch.mjs"
    );
    let node = String::from_utf8(
        Command::new("node")
            .args(["-p", "process.execPath"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();
    let run = |name: &str| {
        let mut command = Command::new("node");
        command.arg(script).args([
            "--root",
            root.to_str().unwrap(),
            "--trusted-config",
            trusted.path().join("launchers.json").to_str().unwrap(),
            "--name",
            name,
            "--template",
            if name.starts_with("reviewer") {
                "review"
            } else {
                "continue"
            },
            "--task-id",
            "task-8",
            "--run-id",
            "run-8",
        ]);
        if name.starts_with("reviewer") {
            command.args([
                "--review-root",
                review_copy.path().to_str().unwrap(),
                "--receipts",
                receipts.path().to_str().unwrap(),
                "--binary",
                env!("CARGO_BIN_EXE_pm-studio"),
                "--round",
                "1",
            ]);
        }
        command.output().unwrap()
    };
    // 未配置 → 未配置（不是通用失败）
    let out = run("none");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("LAUNCHER_NOT_CONFIGURED"));

    let launchers = serde_json::json!({
        "schema_version": 1,
        "launchers": {
            "ok": {"argv": [node.clone(), "-e", "process.exit(0)"], "role": "author", "declared_model": "m", "limits": {"max_minutes": 1}, "trusted": true},
            "fail": {"argv": [node.clone(), "-e", "process.exit(2)"], "role": "author", "declared_model": "m", "limits": {"max_minutes": 1}, "trusted": true},
            "slow": {"argv": [node.clone(), "-e", "setTimeout(() => {}, 5000)"], "role": "author", "declared_model": "m", "limits": {"max_minutes": 0.001}, "trusted": true},
            "shell": {"argv": ["node -e process.exit(0);"], "role": "author", "declared_model": "m", "limits": {"max_minutes": 1}, "trusted": true},
            "reviewer": {"argv": [node.clone(), "-e", "process.exit(0)"], "role": "reviewer", "declared_model": "m", "limits": {"max_minutes": 1}, "trusted": true},
            "reviewer-write": {"argv": [node.clone(), "-e", "require('fs').writeFileSync('pm/business.txt','hack')"], "role": "reviewer", "declared_model": "m", "limits": {"max_minutes": 1}, "trusted": true},
            "untrusted": {"argv": [node, "-e", "process.exit(0)"], "role": "author", "declared_model": "m", "limits": {"max_minutes": 1}}
        }
    });
    fs::create_dir_all(root.join(".pm-studio")).unwrap();
    fs::write(trusted.path().join("launchers.json"), launchers.to_string()).unwrap();
    fs::create_dir_all(review_copy.path().join(".pm-studio/runs")).unwrap();
    fs::write(
        review_copy.path().join(".pm-studio/runs/task-8.json"),
        r#"{"id":"task-8","contract":{"run_id":"run-8","goal":"评审夹具","acceptance":[],"context_refs":[]}}"#,
    )
    .unwrap();

    // 未 trusted → LAUNCHER_UNTRUSTED
    let out = run("untrusted");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("LAUNCHER_UNTRUSTED"));

    // 成功 → 记录写入 .pm-studio/launches/（不是 .pm-studio/runs），且状态 succeeded
    let out = run("ok");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let records: Vec<_> = fs::read_dir(root.join(".pm-studio/launches"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    assert_eq!(records.len(), 1);
    let record: Value = serde_json::from_str(&fs::read_to_string(&records[0]).unwrap()).unwrap();
    assert_eq!(record["kind"], "launch");
    assert_eq!(record["status"], "succeeded");
    assert_eq!(record["exit_code"], 0);
    assert_eq!(record["role"], "author");
    assert!(record["declared_model"].is_string());
    assert_eq!(record["task_id"], "task-8");
    assert_eq!(record["run_id"], "run-8");
    assert!(String::from_utf8_lossy(&out.stdout).contains(record["launch_id"].as_str().unwrap()));
    assert!(record["revision_before"].is_string());
    assert_eq!(record["revision_before"], record["revision_after"]);
    assert_eq!(record["delivery_status"], "business_unchanged");
    assert!(record["no_raw_io"].as_bool().unwrap_or(false));
    assert!(!root.join(".pm-studio/runs").exists());
    // 未验证身份 / 模板 / shell 元字符均拒绝
    let bad = Command::new("node")
        .arg(script)
        .args([
            "--root",
            root.to_str().unwrap(),
            "--name",
            "ok",
            "--template",
            "continue",
            "--task-id",
            "../escape",
            "--run-id",
            "run-8",
        ])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&bad.stdout).contains("LAUNCHER_INVALID"));
    let bad2 = Command::new("node")
        .arg(script)
        .args([
            "--root",
            root.to_str().unwrap(),
            "--trusted-config",
            trusted.path().join("launchers.json").to_str().unwrap(),
            "--name",
            "shell",
            "--template",
            "continue",
            "--task-id",
            "task-8",
            "--run-id",
            "run-8",
        ])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&bad2.stdout).contains("LAUNCHER_INVALID"));

    // 非零退出 → failed
    let out = run("fail");
    assert!(!out.status.success());
    fs::create_dir_all(root.join(".pm-studio/runs")).unwrap();
    fs::copy(
        review_copy.path().join(".pm-studio/runs/task-8.json"),
        root.join(".pm-studio/runs/task-8.json"),
    )
    .unwrap();
    fs::create_dir_all(review_copy.path().join("pm")).unwrap();
    // 超时 → timeout
    let out = run("slow");
    assert!(!out.status.success());
    let mut statuses = Vec::new();
    for path in fs::read_dir(root.join(".pm-studio/launches")).unwrap() {
        let value: Value =
            serde_json::from_str(&fs::read_to_string(path.unwrap().path()).unwrap()).unwrap();
        if let Some(text) = value["status"].as_str() {
            statuses.push(text.to_string());
        }
    }
    assert!(statuses.contains(&"failed".to_string()));
    assert!(statuses.contains(&"timeout".to_string()));

    // 活锁 → LAUNCHER_BUSY；死锁可恢复
    fs::write(
        root.join(".pm-studio/launches/author.lock"),
        format!("{{\"pid\":{}}}", std::process::id()),
    )
    .unwrap();
    let out = run("ok");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("LAUNCHER_BUSY"));
    fs::write(
        root.join(".pm-studio/launches/author.lock"),
        "{\"pid\":999999999,\"launch_id\":\"old\",\"started_at\":1}",
    )
    .unwrap();
    let out = run("ok");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    // 无隔离提供方时，必须在启动 reviewer 前拒绝执行。
    if !cfg!(target_os = "macos") {
        let denied = run("reviewer-write");
        assert!(!denied.status.success());
        let payload: Value = serde_json::from_slice(&denied.stdout).unwrap();
        assert_eq!(payload["code"], "REVIEW_ISOLATION_UNAVAILABLE");
        assert!(!review_copy.path().join("pm/business.txt").exists());
        return;
    }
    // reviewer 只读边界：进程退出 0 但写业务 → scope_violation 作废
    fs::create_dir_all(root.join("pm")).unwrap();
    let out = run("reviewer-write");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("scope_violation"));
    // reviewer 退出 0 但无评审报告 → 不得算成功
    let out = run("reviewer");
    assert!(!out.status.success());
    let payload: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(payload["delivery_status"], "review_report_missing");
}

#[cfg(unix)]
#[test]
fn remediation_r3_reviewer_writes_only_outbox_and_launcher_commits_designated_round() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let trusted = tempfile::tempdir().unwrap();
    let review_copy = tempfile::tempdir().unwrap();
    let receipts = tempfile::tempdir().unwrap();
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/.agents/skills/pm-studio/scripts/launch.mjs"
    );
    api::execute(root, "project_open", json!({"initialize":{"schema_version":1,"id":"r3","name":"R3","mode":"project","data_root":"pm","personal_roots":[]}})).unwrap();
    fs::create_dir_all(root.join(".pm-studio/runs")).unwrap();
    fs::write(
        root.join(".pm-studio/runs/task-9.json"),
        r#"{"id":"task-9","contract":{"run_id":"run-9","goal":"评审","acceptance":[],"context_refs":[]}}"#,
    )
    .unwrap();
    fs::create_dir_all(review_copy.path().join(".pm-studio")).unwrap();
    fs::create_dir_all(review_copy.path().join("pm")).unwrap();
    fs::copy(
        root.join(".pm-studio/project.json"),
        review_copy.path().join(".pm-studio/project.json"),
    )
    .unwrap();
    fs::create_dir_all(review_copy.path().join(".pm-studio/runs")).unwrap();
    fs::write(
        review_copy.path().join(".pm-studio/runs/task-9.json"),
        r#"{"id":"task-9","contract":{"run_id":"run-9","goal":"评审","acceptance":[],"context_refs":[]}}"#,
    )
    .unwrap();
    let node = String::from_utf8(
        Command::new("node")
            .args(["-p", "process.execPath"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();
    let writer = trusted.path().join("reviewer.mjs");
    fs::write(&writer, r#"import fs from 'node:fs'; const prompt=process.argv.at(-1); const get=(name)=>new RegExp(`${name}=([^。 ]+)`).exec(prompt)[1]; const revision=get('reviewed_revision'); const launch=get('launch_id'); fs.writeFileSync(process.env.PM_STUDIO_REVIEW_OUTBOX, `---\ndoc_type: review-report\ntemplate: review-report\ntask_id: task-9\nrun_id: run-9\nround: 1\nreviewer: fixture\nreviewed_revision: ${revision}\nbefore_revision: ${revision}\nafter_revision: ${revision}\nisolation_evidence: launch:${launch}\n---\n# 独立评审报告\n\n## 评审范围与版本\n- x\n\n## 关键预期与反例\n- x\n\n## 问题\n- 无发现\n\n## 已审范围、限制与结果\n- x\n`);"#).unwrap();
    let intruder = r#"require('fs').writeFileSync('pm/business.txt','hack')"#;
    let launchers = serde_json::json!({
        "schema_version": 1,
        "launchers": {
            "outbox": {"argv": [node.clone(), writer, "{prompt}"], "role": "reviewer", "declared_model": "m", "limits": {"max_minutes": 1}, "trusted": true},
            "intruder": {"argv": [node.clone(), "-e", intruder, "{prompt}"], "role": "reviewer", "declared_model": "m", "limits": {"max_minutes": 1}, "trusted": true}
        }
    });
    fs::write(trusted.path().join("launchers.json"), launchers.to_string()).unwrap();
    let run = |name: &str| {
        Command::new("node")
            .arg(script)
            .args([
                "--root",
                root.to_str().unwrap(),
                "--review-root",
                review_copy.path().to_str().unwrap(),
                "--trusted-config",
                trusted.path().join("launchers.json").to_str().unwrap(),
                "--receipts",
                receipts.path().to_str().unwrap(),
                "--binary",
                env!("CARGO_BIN_EXE_pm-studio"),
                "--name",
                name,
                "--template",
                "review",
                "--task-id",
                "task-9",
                "--run-id",
                "run-9",
                "--round",
                "1",
            ])
            .output()
            .unwrap()
    };

    let out = run("outbox");
    if !cfg!(target_os = "macos") {
        assert!(!out.status.success());
        let payload: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(payload["code"], "REVIEW_ISOLATION_UNAVAILABLE");
        assert!(!root.join("pm/artifacts/reviews/run-9-r1.md").exists());
        return;
    }
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let payload: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(payload["delivery_status"], "review_recorded");
    assert_eq!(payload["scope_violation"], false);
    let review = fs::read_to_string(root.join("pm/artifacts/reviews/run-9-r1.md")).unwrap();
    assert!(review.contains("template: review-report"));
    let launch_files = fs::read_dir(root.join(".pm-studio/launches")).unwrap();
    let mut reviewer_record = None;
    for item in launch_files {
        let path = item.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let value: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            if value["launch_id"] == payload["launch_id"] {
                reviewer_record = Some(value);
            }
        }
    }
    let record = reviewer_record.unwrap();
    assert_eq!(record["role"], "reviewer");
    assert_eq!(record["report_committed"], true);
    assert_eq!(record["delivery_status"], "review_recorded");
    assert!(
        record["changed_paths"]
            .as_array()
            .unwrap()
            .iter()
            .any(|path| path == "pm/artifacts/reviews/run-9-r1.md")
    );
    assert!(
        record["outbox_report"]
            .as_str()
            .unwrap()
            .contains("review-staging")
    );
    assert!(record["receipt_digest"].as_str().is_some());
    assert!(
        receipts
            .path()
            .join(format!("{}.json", payload["launch_id"].as_str().unwrap()))
            .is_file()
    );

    // 评审进程试图直接写业务文件：沙箱拒绝，原稿不出现该文件。
    let out = run("intruder");
    assert!(!out.status.success());
    assert!(!root.join("pm/business.txt").exists());
    // 报告缺失不因进程退出 0 算成功。
    let launchers = serde_json::json!({
        "schema_version": 1,
        "launchers": {"noop": {"argv": [node, "-e", "process.exit(0)"], "role": "reviewer",
            "limits": {"max_minutes": 1}, "trusted": true}}
    });
    fs::write(trusted.path().join("launchers.json"), launchers.to_string()).unwrap();
    let out = run("noop");
    assert!(!out.status.success());
    let payload: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(payload["delivery_status"], "review_report_missing");
}
