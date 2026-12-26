# 独立评审与作者答复（A2）

评审使用不同模型的独立会话，不读作者对话。先按原话、已确认要求和原始资料版本列关键预期与反例，再读业务规则、原型、证据及不确定清单；不重做整套产品。仅有作者摘要时明确披露限制。声明身份、可验证隔离和不同模型实测分别记录。

原项目只读：`project_open`、`doc_read`、`design_snapshot`、`artifact_status`、`context_read`。`verify-browser.mjs` 会写证据，不能当只读操作；需重测由作者按原断言执行或在隔离环境完成。评审报告放 `artifacts/reviews/<run_id>-r<n>.md`（经 M1、`template: review-report`），记录前后摘要、允许路径与回执。确认越权标 `scope_violation: true`，原报告作废。

每个问题有稳定 ID、category、severity（blocker/major/minor）、位置及引文或截图依据。五类：missing_info、wrong_judgment、method_issue、not_as_requested、quality。无发现也写已审范围、限制和结果。

## 评审原件与轮次（v5.2 DSH-06）

- 文件名固定 `<run_id>-r<n>.md`，frontmatter 必填 `template: review-report`、`run_id`（与文件名一致）、`round`（1 或 2，与文件名一致）、`reviewer`（身份声明，声明不构成独立性证明）、`reviewed_revision`（所审业务版本）、`before_revision` / `after_revision`（评审前后摘要，须与所审版本一致；并发改动导致基线变化须重新评审）与 `isolation_evidence: launch:<launch_id>`（真实独立 reviewer 启动记录，作者不能自行创建报告冒充）。四节：评审范围与版本 / 关键预期与反例 / 问题 / 已审范围、限制与结果；无发现须明确写「无发现」。
- 「问题」每行：`- <ID> | <category> | <blocker|major|minor> | <位置> | <引文或截图依据>`；无发现写「无发现」。
- 历史原件不可覆盖或删除（`REVIEW_IMMUTABLE`）；作者只能在 run-report 的「评审结论」一节引用原问题，不得回写原件或重抄问题正文。
- 最多两轮独立评审（r1、r2）。两轮后仍有未结争议交给人，不发起第三轮（`AUTOPILOT_REVIEW_ROUND_LIMIT`）。

## 作者答复与问题处置状态机

在交付摘要的 `## 评审结论` 一节逐项写（每条一行）：

- `- r1 <问题ID> fixed: <说明> | evidence: <复验证据引用>` —— 只接受可核引用：`artifact:<id>`（本轮产物，delivery::status 通过）或 `case:<id>`（已登记 verification case 的所属产物通过）；引用不存在、非本轮产物、未通过、已过期、跨轮复用都不解除；
- `- r1 <问题ID> to_decision: <card_id>` —— 未解决前不解除相关阻断；
- `- r1 <问题ID> rebutted: <理由>` —— 需独立复核或人裁定，不能仅凭填写解除。

阻断（blocker）与重大问题（major）逐项处理；轻微（minor）项明确去向即可。未处置返回 `AUTOPILOT_REVIEW_UNRESOLVED`，两轮用尽仍有未结返回 `AUTOPILOT_REVIEW_ESCALATED`。06 起 `task_finish`（以及 `task_resume.completion_issues` / `hook.mjs --task`）强制要求本轮有有效评审原件（缺 `AUTOPILOT_REVIEW_MISSING`，结构或身份不符 `AUTOPILOT_REVIEW_INVALID`），无生产绕过开关。
