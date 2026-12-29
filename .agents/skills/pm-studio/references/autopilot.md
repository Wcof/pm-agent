# 自主运行：决策分级（v5.1）

> 一句话：**小问题自决并记日志，中问题按推荐先行待确认，大方向绝不猜——挂起并等用户拍板。**

## 四级决策（按「可逆性 × 影响范围」判定）

| 级别 | 含义 | 典型示例 | 你的行为 | 存到什么状态 |
| --- | --- | --- | --- | --- |
| 自决 | 极小、随时可改、零业务风险 | 措辞润色、字段展示顺序 | 直接做，不落卡、不记日志 | 不存 |
| 自决并记录 | 局部交互或低风险细节，易修改 | 提示文案、弹窗 vs 抽屉、筛选条位置 | 自行决定并继续推进，落一条决策卡 | `level:"L1"`, `status:"logged"`, `blocking:false` |
| 推荐先行 | 有业务影响但返工范围可控 | 业务规则边界、模块划分、默认策略 | 给 ≥2 选项 + 推荐理由，**按 `proceeded_with` 先行推进**，落决策卡 | `level:"L2"`, `status:"open"`, `blocking:false`，`recommended` 与 `proceeded_with` 必填 |
| 阻塞停靠 | 方向、范围、目标用户、成本、合规等高代价决策 | 是否做小程序、是否接企业微信实名认证 | **绝不猜，该分支暂停**（无关分支可继续），落决策卡 | `level:"L3"`, `status:"open"`, `blocking:true`, `proceeded_with:null` |

判定边界：
- 方向 / 范围 / 目标用户 / 成本 / 合规 一律是阻塞停靠，**严禁降格成“推荐先行”**；拿不准时按更高级别处理。
- 微末措辞、字段顺序不要升格成“推荐先行”——自决即可；只有需要留下可追溯记录的低风险选择才用“自决并记录”。
- 同一件事不要拆成多张卡；一个问题一张卡。每个待确认的 L2/L3 决策都必须有 `question`、`rationale`、至少 2 个 `options`，并在 `impact_scope` 写清影响的页面、章节、规则 ID。

## 怎么写决策卡（0 新增工具）

用现有 `changes_prepare(auto_apply:true)` 的 `records[]` 写一条 `KnowledgeRecord`，唯一新增的是可选的 `decision_card` 对象（老记录没有这个字段，完全兼容）。最小 L2 模板：

```json
{
  "operation_id": "decision-card-1",
  "expected_revision": "<project_revision>",
  "reason": "记录 L2 推荐先行决策卡",
  "auto_apply": true,
  "artifacts": [],
  "records": [{
    "schema_version": 1, "id": "dec-billing-boundary", "title": "账单出账边界",
    "kind": "source", "status": "proposed", "source_refs": [], "relations": [],
    "rationale": "", "revisit_when": null,
    "source": {"kind": "model_inference", "locator": "model://decision-card", "captured_at": "2026-12-25", "published_at": null, "access_status": "obtained"},
    "body": "按推荐方案先行推进。", "domain": "business", "assets": [], "template": "decision-card",
    "decision_card": {
      "level": "L2", "question": "跨月订单的账单归期按哪一天算？",
      "options": [{"id": "A", "label": "方案 A：按支付成功日归期", "summary": "与财务对账口径一致"}, {"id": "B", "label": "方案 B：按订单创建日归期"}],
      "recommended": "A", "rationale": "支付成功日与财务对账口径一致。",
      "impact_scope": {"pages": ["orders"], "rules": ["R12"]},
      "proceeded_with": "A", "blocking": false, "status": "open"
    }
  }]
}
```

- L1：`level:"L1"`、`status:"logged"`、`blocking:false`；可空 `options`，`proceeded_with` 可指向选项（无选项时写 `null`，把结论写在 `rationale`）。
- L2：至少 2 个 options，`recommended` 与 `proceeded_with` 必填。
- L3：至少 2 个 options，`blocking:true` 且 `proceeded_with:null`。
- `decision_card.status` 初始只能是 `logged`（L1）或 `open`（L2/L3）。
- **红线**：严禁写 `status:"answered"`、`answer`、`answer_note`、`answered_by:"human"`、`answered_at`——那些是受信人工入口专用，AI 写入会被 `DECISION_ANSWER_REQUIRES_HUMAN` 拒绝。

## 接续与推进：先读 `project_open(initialize:null).summary.decisions`

```json
{"open_l3": 1, "open_l2": 2, "logged_l1": 3, "answered": 1, "diverged": 1, "pending_apply": 1,
 "items": [{"id": "dec-auth", "level": "L3", "status": "open", "blocking": true, "question": "...",
            "recommended": "A", "proceeded_with": null, "answer": null, "diverged_from_proceeded": false,
            "needs_apply": false, "applied_at": null, "applied_note": null,
            "impact_scope": {"pages": ["login"], "sections": ["sec-auth"], "rules": ["R01"]}}]}
```

- `open_l3 > 0`：只推进无关分支，暂停 `impact_scope` 受影响的章节/页面/规则分支。
- `diverged > 0` 只是历史偏离说明（答案与 proceeded_with 不同，含已处理）；接续调度只看 `needs_apply`，不要用 diverged 反复返工。无选项 L1 的 `accept` 是认可，不是改选。
- 人类已答 L3：恢复对应暂停分支并继续交付。
- `logged_l1` 只是日志，不阻塞；用户可在工作台认可或推翻改选。
- 需要单卡详情时用 `context_read` 读该记录。

## 作答的 3A 入篮规则（工作台自动处理）

- L2 选择与 `proceeded_with` 一致：直接回写 A 面，**不入变更篮**。
- L2 改选 / 自定义、L3 任一作答、L1 被推翻改选：自动加入变更篮待处理。

## 处理人类答案（v5.2 R3）

- 接续先看 `project_open(initialize:null).summary.decisions.pending_apply`；`pending_apply > 0` 时核对关联范围，相关答案未落实不得宣称本轮完成（A1 收尾关卡会以 `AUTOPILOT_ANSWERS_UNAPPLIED` 拒绝）。
- `items[]` 中 `needs_apply:true` 的卡（`status:"answered"` 且 `applied_at` 尚未回写）：按 `impact_scope` 调 `change_impact`，完成对应页面 / 章节 / 规则的修改后复验。
- 用 `changes_prepare` 原样带回整张卡，只补 `applied_at`（毫秒时间戳）与 `applied_note`（≤500 字，说明改了哪些页面 / 章节 / 规则），其余字段一字不动；未作答的卡不能写这两个字段（`INVALID_DECISION_CARD`）。
- 人类改选后 `applied_at` / `applied_note` 会被清空，需要按新答案重新处理。
- `summary.decisions` 的 `items` 只展示前 32 项：读 `status`（ok / empty / read_error）、`total`、`shown`、`truncated`、`remaining_ids`，用 `context_read` 取回剩余项；`read_error` 不得当作无待办。
- 作答成功但变更篮未入：页面显示「已记录你的选择，加入变更篮失败」，可重试只补入篮（以卡片、答案版本与操作身份去重）；旧答案重试不会复活。

## 纠正记录复用（v5.2 DSH-07 首版）

- 复盘/纠正必须绑定真实反馈、作答或失败用例、对象、版本与实际日期；无依据先列为候选，不能替用户采纳；旧记录仍可读，不批量改写旧来源。
- 功能纠正绑定对象、规则与反例；项目偏好限定范围与例外（删除按钮不等于全项目取消功能）。后续无关修改不得恢复删除项，有语义冲突再问。
- 取回按本轮功能、规则、依赖/替代关系走，关键词只做补充发现；更名沿稳定关系，不靠文本相似合并不同业务。区分「已保存、已命中、已采用、已复验」；只做项目内复用，不自动写个人库。
- 工作台复盘表单与 `studio-retro-record` 可传 `target`（功能／规则／产物记录 ID），同文不同对象分别保存、不合并。状态入口：`studio-retro-state`（adopt/verify/revoke/supersede，verify 必须引用当前通过复验的 `artifact:<id>` 或 `case:<id>`）与 `studio-retro-supersede`（旧记录标已替代并保留历史事件）。已撤销或被替代的记录不会因重复提交重新生效；`task_resume.autopilot.correction_states` 给出可读状态。限定引用优先用 `case:<artifact-id>:<id>`。

## 自主交付收尾（v5.2 DSH-05b / 05c）

- 缩减范围时，核对人实际选中的答案能否明确处置完整条目。建议选项直写「撤单明细导出延期」或「撤单明细导出延期到二期」。待评估、提问、附条件的安排和未选的选项均不构成同意。无法识别的表述保留原承诺，回查决定。
- 交付摘要固定写在 `<data>/artifacts/deliveries/<run_id>.md`，frontmatter 含 `template: run-report`、`run_id`（与文件名、合同一致）与 `task_id`（与本任务一致），正文六节齐全。经 `changes_prepare.artifacts` 走同一 M1 事务。旧轮或路径不符的摘要不能冒用（`AUTOPILOT_REPORT_INVALID`）。
- `contract.autopilot=true` 的任务在 `task_finish` 前必须同时满足：本轮范围与交付物可核；本轮相关的已答卡已回写 `applied_at` / `applied_note` 并复验；同轮 run-report 存在且结构与关联有效；已登记检查绑定当前内容与验证契约；按整次委托核定评审 B，命中时须有有效评审与重大问题处置。原始依据、同一委托拆分与修订前的目标一并核对。单文件金额、期限或权限变更也应审。影响不明待核实，不能从局部标签推导免审。
- 失败码：`AUTOPILOT_IDENTITY_REQUIRED`、`AUTOPILOT_REPORT_MISSING`、`AUTOPILOT_REPORT_INVALID`、`AUTOPILOT_ANSWERS_UNAPPLIED`。`task_resume.completion_issues` 与 `hook.mjs --task` 用同一份领域结论；`task_resume.autopilot` 给出 `report`（ok/missing/invalid）、`pending_answers`（本轮相关未处理）与 `unverified_answers`（关系无法判定，列为待核实，不以全局计数阻断）。

同一委托拆分的子任务用 `parent_id` 关联。未结交付任务引用同一条用户委托时也合并核查，独立新需求应保留自己的来源。未结委托沿原任务接续，评审次数合并，改运行编号不能重置。可先登记试作原型或规格，提前提交 `delivery` 检查点，随后补齐所需研究、综合与验证。重复提交决定沿用同一答案。只对受影响分支暂停，整轮仍有本期缺口时报告部分完成。
