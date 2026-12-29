use serde_json::{Value, json};

/// 高频/复杂工具的最小合法 JSON 参数样例；由集成测试逐条经 Request 反序列化锁死。
pub fn tool_examples(name: &str) -> Vec<Value> {
    match name {
        "human_review" => vec![
            json!({"kind":"decision","id":"refund-policy"}),
            json!({"kind":"artifact","id":"prd","scope":"artifact"}),
        ],
        "method_search" => {
            vec![json!({"query":"写撤单的产品需求文档","limit":3,"include_steps":true})]
        }
        "context_search" => vec![
            json!({"query":"优化退款流程","limit":8,"budget":4000}),
            json!({"query":"积分退回","limit":5,"budget":2000,"include_history":true}),
        ],
        "context_read" => vec![json!({"id":"refund-source","check_original":true})],
        "task_resume" => vec![
            json!({"id":"task-1"}),
            json!({"id":"task-1","view":"brief","context_budget":2000}),
        ],
        "task_list" => vec![json!({}), json!({"status":"running","limit":20,"offset":0})],
        "doc_read" => vec![
            json!({"path": "pm/artifacts/feature-list.md", "mode": "features", "platform": "H5"}),
            json!({"path": "pm/artifacts/prd.md", "mode": "slice", "story_id": "US01"}),
            json!({"path": "pm/artifacts/prd.md", "mode": "slice", "feature_id": "F01", "platform": "H5"}),
            json!({"path": "pm/artifacts/business-flow.md", "mode": "flows"}),
        ],
        "design_edit" => vec![json!({
            "directory": "pm/artifacts/proto",
            "scope": "file",
            "file_hashes": {"index.html": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"},
            "change": {"action": "edit", "selector": "#headline", "property": "text", "value": "新的标题"}
        })],
        "doc_edit" => vec![json!({
            "path": "pm/artifacts/prd.md",
            "action": "replace_section",
            "anchor": "sec-overview",
            "content": "## 概述\n\n新的正文。",
            "sync_contract": true
        })],
        "design_generation" => vec![json!({
            "directory": "pm/artifacts/proto",
            "run_id": "draw-1",
            "phase": "begin",
            "files": ["index.html"],
            "label": "开始绘制",
            "action": "create"
        })],
        "workbench_requests" => vec![
            json!({"action": "list", "scope": "project"}),
            json!({"action": "claim", "id": "req-20261222-12345678", "actor": "agent-a", "run_id": "run-1"}),
        ],
        "change_impact" => vec![json!({
            "target_pages": ["create"],
            "change_kind": "interaction"
        })],
        "task_start" => vec![json!({
            "operation_id": "start-task-1",
            "expected_revision": "<project_revision>",
            "input": {
                "id": "task-1",
                "contract": {
                    "goal": "完善结算规则",
                    "interaction": "discuss",
                    "scope": "project",
                    "strategy": "model_first",
                    "artifacts": [],
                    "acceptance": ["明确结算边界"],
                    "authorization_basis": "用户请求"
                }
            }
        })],
        "task_checkpoint" => vec![json!({
            "operation_id": "checkpoint-1",
            "expected_revision": "<project_revision>",
            "input": {
                "id": "task-1",
                "task_revision": 3,
                "stage": "delivery",
                "result": {"summary": "已完成交付", "source_refs": ["model"], "evidence": [], "unresolved": []}
            }
        })],
        "artifact_register" => vec![
            json!({
                "operation_id": "register-1",
                "expected_revision": "<project_revision>",
                "input": {
                    "id": "spec",
                    "kind": "document",
                    "path": "pm/artifacts/spec.md",
                    "inputs": ["user"],
                    "checks": ["business_review"],
                    "input_digests": {"user": "<sha256>"}
                }
            }),
            json!({
                "operation_id": "refresh-1",
                "expected_revision": "<project_revision>",
                "input": {
                    "id": "spec",
                    "refresh_digests": true,
                    "upsert_verification_cases": [{"id": "case-1", "check": "business_review", "procedure": "审核文档正文", "expected": {"value": true}, "covers": ["acceptance:明确结算边界"]}],
                    "remove_verification_case_ids": ["case-old"]
                }
            }),
        ],
        "artifact_check" => vec![json!({
            "operation_id": "check-1",
            "expected_revision": "<project_revision>",
            "input": {
                "id": "spec",
                "reports": [{
                    "target_digest": "<artifact_digest>",
                    "executor": "pm-studio-browser",
                    "check": "business_review",
                    "status": "passed",
                    "evidence": ["pm/artifacts/.evidence/spec/business_review.json"],
                    "limitations": []
                }]
            }
        })],
        "changes_prepare" => vec![
            json!({
                "operation_id": "record-decision-1",
                "expected_revision": "<project_revision>",
                "reason": "记录已确认的结算规则",
                "records": [],
                "artifacts": [{"path": "pm/artifacts/decision.md", "content": "# 结算规则\n\n已确认。"}],
                "auto_apply": true
            }),
            json!({
                "operation_id": "decision-card-l2-1",
                "expected_revision": "<project_revision>",
                "reason": "记录 L2 推荐先行决策卡",
                "auto_apply": true,
                "records": [{
                    "schema_version": 1,
                    "id": "dec-billing-boundary",
                    "title": "账单出账边界",
                    "kind": "source",
                    "status": "proposed",
                    "source_refs": [],
                    "relations": [],
                    "rationale": "",
                    "revisit_when": null,
                    "source": {"kind": "model_inference", "locator": "model://decision-card", "captured_at": "2026-12-25", "published_at": null, "access_status": "obtained"},
                    "body": "按推荐方案先行推进；如改选请在概览页作答。",
                    "domain": "business",
                    "assets": [],
                    "template": "decision-card",
                    "decision_card": {
                        "level": "L2",
                        "question": "跨月订单的账单归期按哪一天算？",
                        "options": [
                            {"id": "A", "label": "方案 A：按支付成功日归期", "summary": "与财务对账口径一致"},
                            {"id": "B", "label": "方案 B：按订单创建日归期", "summary": "与下单时间一致"}
                        ],
                        "recommended": "A",
                        "rationale": "支付成功日与财务对账口径一致，返工范围可控。",
                        "impact_scope": {"pages": ["orders"], "rules": ["R12"]},
                        "proceeded_with": "A",
                        "blocking": false,
                        "status": "open"
                    }
                }],
                "artifacts": []
            }),
        ],
        "project_adopt_scan" => vec![
            json!({"action": "bind", "source_root": "/abs/path/to/upstream"}),
            json!({"action": "ingest_html"}),
            json!({"action": "check_drift"}),
        ],
        "workbench_todo" => vec![
            json!({"action": "create", "title": "核对结算边界", "priority": "high"}),
            json!({"action": "update", "id": "todo-1", "status": "done"}),
        ],
        "workbench_inbox" => vec![
            json!({"action": "add", "title": "新版本待评审", "summary": "请查看最新 PRD"}),
            json!({"action": "read", "id": "local-messages:msg-1"}),
        ],
        "v1_import" => vec![json!({"action": "discover"})],
        "workbench_plugin_manage" => vec![json!({"action": "list"})],
        "workbench_plugin_use" => vec![json!({"action": "tools", "plugin": "local-todos"})],
        _ => Vec::new(),
    }
}
