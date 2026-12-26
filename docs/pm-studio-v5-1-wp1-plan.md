# PM Studio v5.1 WP1 实施方案：决策分级协议 + 决策卡数据

- **上游方向文档**：[pm-studio-v5-1-autopilot-direction.md](pm-studio-v5-1-autopilot-direction.md)
- **已拍板的设计决策（2026-12-25 用户确认 `1A / 2A / 3A / 4A`，执行时严禁推翻）**：
  - **1A（0 新增工具）**：Agent 写决策卡复用 `changes_prepare(auto_apply:true)`，开局总览复用 `project_open(initialize:null).summary.decisions`，单卡详情复用 `context_read`。Core 保持 **10 工具**（紧凑 JSON ≤ 7,500 B，+0 B 增量），标准 Catalog 保持 **41 工具**。
  - **2A（L1 不放宽防伪门禁）**：L1「自决并记录」在 `KnowledgeRecord.status` 上保持 `proposed`（表达尚未经人背书），在 `decision_card` 上标 `level: L1`、`status: logged`。B 面将其折叠进「AI 自决决策日志」，不占置顶待拍板区；不放宽 `INFERENCE_REQUIRES_HUMAN_APPROVAL`。
  - **3A（精准入变更篮）**：人类在 B 面作答 L2 推荐项且与 `proceeded_with` 一致时，直接回写 A 面、**不入变更篮**；以下三种情况自动入变更篮：① L2 改选非 `proceeded_with` 项或自定义方案；② L3 任一作答（解除分支阻塞，驱动 Agent 继续该分支）；③ L1 决策日志被推翻改选。
  - **4A（独立验收 WP1）**：本轮只实施并验收 **WP1**（不动 WP3 打回五类归因，留待 WP1 真实需求验证误判率后再做）。
  - **共识 #1 与人类防伪双守**：**不新增任何 `studio-*` 私有命令**，扩展存量 `studio-record-decide` 受理结构化人类作答；AI 经公开 MCP/CLI 通道绝对无法写入人类作答字段。

---

## 一、决策分级定义（L0–L3）与 B 面映射

按 **可逆性 × 影响范围** 将 Agent 自主执行过程中的判断分为四级：

| 级别 | 含义 | 典型示例 | Agent 行为 | 存储状态 | B 面默认展示（严禁裸露 `L1/L2/L3` 代码） |
| --- | --- | --- | --- | --- | --- |
| **L0 自决** | 极小、随时可改、零业务风险 | 措辞润色、字段展示顺序 | 直接做，**不落卡、不记日志** | 不存 | 不可见 |
| **L1 自决并记录** | 局部交互或低风险细节，易修改 | 提示文案、弹窗 vs 抽屉、筛选条位置 | 自行决定并继续推进，落一条 L1 决策卡 | `RecordStatus::Proposed` + `level=L1, status=logged` | 默认折叠进「**AI 自决决策日志（N 项）**」，支持一键认可或推翻改选 |
| **L2 推荐先行** | 有业务影响但返工范围可控 | 业务规则边界、模块划分、默认策略 | 给 ≥2 选项 + 推荐理由，**按 `proceeded_with` 先行推进**，落 L2 决策卡 | `RecordStatus::Proposed` + `level=L2, status=open, blocking=false` | 「待你拍板」选择题卡，标「**已按推荐推进 · 待你确认**」（改选触发变更篮） |
| **L3 阻塞停靠** | 方向、范围、目标用户、成本、合规等高代价决策 | 是否做小程序、是否接企业微信实名认证 | **绝不猜，该分支暂停**（无关分支可继续），落 L3 决策卡 | `RecordStatus::Proposed` + `level=L3, status=open, blocking=true, proceeded_with=null` | **置顶标红**选择题卡，标「**需要你拍板 · 已暂停该分支**」 |

---

## 二、红线与棘轮约束（实施前必核）

执行前务必遵守 `AGENTS.md` 与 `scripts/check_architecture_guard.mjs` 全部硬约束：

| 约束项 | 当前实测 | 硬上限 / 规则 | 本方案应对 |
| --- | --- | --- | --- |
| `src/memory.rs` 行数 | 1,245 行 | 棘轮上限 **1,246 行**（余 1 行） | **新建 `src/memory/decision.rs`** 承载全部决策卡类型、校验与 `record_decide` 逻辑；将原 `record_decide` 迁入新文件，净减 `src/memory.rs` 约 50 行。 |
| `src/studio/projects.mjs` 行数 | 775 行 | 棘轮上限 **776 行**（余 1 行） | 仅在 610 行 `fields.record_decide` 数组内同行追加 `'answer'`，**0 行数增长**。 |
| `src/studio/discovery_view.mjs` 行数 | 663 行 | 硬上限 **700 行**（余 37 行） | **新建 `src/studio/decision_cards.mjs`** 抽取公共决策卡解析、排序、文案与选项渲染（并登记到 `server.mjs` `assets` 表，0 `node:*` 导入），`discovery_view.mjs` 净减行数。 |
| `src/studio.rs` 行数 | 582 行 | 硬上限 **600 行**（余 18 行） | `studio::project()` 已原样透传 `h.record`，**无需修改 `src/studio.rs`**。 |
| Core 10 工具紧凑 JSON | 7,471 B | 硬上限 **7,500 B**（余 29 B） | **0 新增 Core 工具、不改 Core 工具入参 Schema**，增量 **0 B**。 |
| 标准工具总数 & Full JSON | 41 / <34 KB | 硬断言 **41 工具** & ≤ 34,000 B | 0 新增工具；`changes_prepare` >1,500 B 自动折叠嵌套对象，增量 ≈ 0 B。 |
| `SKILL.md` + `workflow.md` | 4,430 + 10,570 = **15,000 B** | 硬上限 **15,000 B**（余 **0 B**） | 在 `SKILL.md` 加 1 行 `[autopilot.md](references/autopilot.md)` 指针（~45 B），同步精简 `SKILL.md` / `workflow.md` 冗余措辞 ≥60 B，确保总字节 **≤ 15,000 B**。 |
| 安装器分发白名单 | `setup.mjs:269-270` | 缺项会导致项目安装漏文件 | 将 `references/autopilot.md` 加入 `setup.mjs` 的 `skillFiles` 数组。 |
| 构建纪律 | 单 target | 复用 `target/`，禁 `cargo clean` | 所有 Rust 代码改完后集中编译与验证；`--locked`。 |

---

## 三、分模块详细设计

### 3.1 A 面数据模型与校验（`src/memory/decision.rs` + `src/memory.rs`）

#### 1. `KnowledgeRecord` 扩展（`src/memory.rs`）

在 `KnowledgeRecord`（`src/memory.rs:89-110`）新增唯一可选字段（`schema_version` 仍为 `1`）：

```rust
/// 可选结构化决策卡元数据（v5.1 WP1）；老记录缺省为 None，完全兼容。
#[serde(default, skip_serializing_if = "Option::is_none")]
pub decision_card: Option<decision::DecisionCard>,
```

同步补齐仓库内全部 7 处 `KnowledgeRecord { ... }` 结构体字面量（添加 `decision_card: None`）：
- `src/memory.rs`（3 处：约 L206、L1186、L1215）
- `src/memory/experience.rs`（2 处：约 L104、L127）
- `src/workspace/migration.rs`（2 处：约 L48、L102）

并在 `src/memory.rs` 顶部声明 `pub mod decision;`，重新导出 `pub use decision::{DecisionCard, DecisionCardStatus, DecisionImpactScope, DecisionLevel, DecisionOption, record_decide, record_decide_with_answer};`（保证旧签名 `memory::record_decide(root, id, decision, rationale)` 100% 兼容既有调用方与测试）。

#### 2. `src/memory/decision.rs` 类型定义

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum DecisionLevel {
    L1,
    L2,
    L3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DecisionCardStatus {
    Open,
    Logged,
    Answered,
    Superseded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionOption {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionImpactScope {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
}

impl DecisionImpactScope {
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty() && self.sections.is_empty() && self.rules.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, rmcp::schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DecisionCard {
    pub level: DecisionLevel,
    pub question: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<DecisionOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rationale: String,
    #[serde(default, skip_serializing_if = "DecisionImpactScope::is_empty")]
    pub impact_scope: DecisionImpactScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proceeded_with: Option<String>,
    #[serde(default)]
    pub blocking: bool,
    pub status: DecisionCardStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<u64>,
}
```

提供辅助方法：
- `DecisionCard::diverged_from_proceeded(&self) -> bool`：当 `self.level == DecisionLevel::L2 && self.status == DecisionCardStatus::Answered` 且 `self.answer.as_deref() != self.proceeded_with.as_deref()` 时为 `true`。

#### 3. 校验函数 `validate_decision_card(record, existing, enforce_upsert_guards)`

在 `src/memory.rs` 的 `prepare_records_with_guards` 中调用：

1. **通用结构校验**（无论 `enforce_upsert_guards` 真假均执行，违规返回 `INVALID_DECISION_CARD`）：
   - `question.trim()` 不能为空（≤ 500 字符）；`rationale.trim()` 不能为空；
   - 每个 `option.id` 非空（≤ 32 字符，不能等于 `"custom"`，且选项内 `id` 不重复），`option.label.trim()` 非空；
   - `recommended` 若为 `Some(ref id)`，必须命中 `options` 中某项的 `id`；
   - `proceeded_with` 若为 `Some(ref id)`，必须命中 `options`（L1 无 `options` 时允许非空简短结论或 `None`，推荐 L1 在有选项时指向选项、无选项时填 `None` 并将结论写在 `rationale`/正文）；
   - 按 `level` 的硬约束：
     - `L3`：`blocking` 必须为 `true`；`proceeded_with` 必须为 `None`；`options.len() >= 2`。
     - `L2`：`blocking` 必须为 `false`；`options.len() >= 2`；`recommended.is_some()`；`proceeded_with.is_some()`。
     - `L1`：`blocking` 必须为 `false`（允许 `options` 为空，或提供可选方案）。
   - `status == Answered` 时，`answer` 必须非空且 `answered_by.as_deref() == Some("human")`。
2. **Agent 写路径防伪校验**（仅 `enforce_upsert_guards == true`，违规返回 `DECISION_ANSWER_REQUIRES_HUMAN`）：
   - 判别是否已有磁盘人类作答：`let prev = existing.and_then(|e| e.record.decision_card.as_ref());`
   - 若 `prev.is_some_and(|p| p.answered_by.as_deref() == Some("human"))`：
     - 仅允许**原样保留**整个 `decision_card`（`card == prev`），或允许将 `card.status` 改为 `Superseded` 且保持 `answer`/`answer_note`/`answered_by`/`answered_at`/`question`/`options` 完全不变；任何篡改人类作答或覆盖问题的行为一律拒绝 `DECISION_ANSWER_REQUIRES_HUMAN`。
   - 否则（新建或更新尚未作答的卡）：
     - 严禁 `card.status == DecisionCardStatus::Answered`；
     - 严禁 `card.answer.is_some()`、`card.answer_note.is_some()`、`card.answered_by.is_some()`、`card.answered_at.is_some()`；
     - 且按级别限制初始/更新状态：`L1` 只能为 `Logged | Superseded`，`L2 / L3` 只能为 `Open | Superseded`（否则报 `INVALID_DECISION_CARD`）。
3. **模板门禁兼容**（`src/memory.rs:501-532` `validate_record_template`）：
   - 当 `template == "decision-card"` 时：若 `record.decision_card.is_some()`，直接以 `validate_decision_card` 为准（不再强求正文手写 `- 方案 ...` 行）；若 `record.decision_card.is_none()`，保持原有 `- 方案 ...` 正文解析门禁不变。

#### 4. 人类作答函数（迁入 `src/memory/decision.rs`）

保留原签名并新增扩展入口：

```rust
pub fn record_decide(
    root: &std::path::Path,
    id: &str,
    decision: &str,
    rationale: Option<&str>,
) -> StudioResult<serde_json::Value> {
    record_decide_with_answer(root, id, decision, None, rationale)
}

pub fn record_decide_with_answer(
    root: &std::path::Path,
    id: &str,
    decision: &str,
    answer: Option<&str>,
    rationale: Option<&str>,
) -> StudioResult<serde_json::Value>
```

行为规范：
- **兼容模式（`decision == "accept" | "supersede" | "reject"`）**：
  - 完整保留原 `record_decide` 对 `KnowledgeRecord.status` 与 `rationale` 的行为；
  - 若该记录恰好带 `decision_card`：
    - `accept`：若 `answer` 未传且存在 `recommended`，自动填 `answer = recommended`；否则 `"accept"`；写入 `status = Answered`、`answered_by = Some("human")`、`answered_at = Some(now_ms())`、`answer_note = note`。
    - `supersede | reject`：若传了 `answer`（或 `"custom"`）同样结构化写入 `status = Answered`、`answer`、`answer_note = note`、`answered_by = Some("human")`、`answered_at = Some(now_ms())`；若为 L1/L2/L3 明确作答，推荐前端优先传 `decision = "answer"`。
- **结构化作答模式（`decision == "answer"`）**：
  - 要求记录存在 `decision_card`（若无则返回 `INVALID_INPUT`，提示使用 `accept` 或 `supersede`）；
  - `answer` 必填：要么命中 `card.options` 中某项 `id`，要么等于 `"custom"`（此时 `rationale` 必填且非空）；
  - 更新 `card.status = DecisionCardStatus::Answered`、`card.answer = Some(ans)`、`card.answer_note = note`、`card.answered_by = Some("human")`、`card.answered_at = Some(now_ms())`；
  - 更新 `updated.status = RecordStatus::Accepted`，并在 `updated.rationale` 追加 `人工拍板：...`；
  - 经 `prepare_records_with_guards(&workspace, vec![updated], false)` + `workspace.prepare` + `workspace.commit` 原子提交（M1 事务）。
  - 返回 JSON：
    ```json
    {
      "id": "<id>",
      "status": "accepted",
      "rationale": "...",
      "decision_card": { "...": "..." },
      "diverged_from_proceeded": false,
      "operation_id": "...",
      "revision": "..."
    }
    ```

---

### 3.2 开局摘要、示例与存量入口接线

1. **`src/api/summary.rs`（`project_open(initialize:null).summary`）**：
   - 扫描项目内 `memory::records(workspace)` 中**非 `personal-*` 且 `record.decision_card.is_some()`** 的记录（解析失败不阻断 `project_open`）。
   - 按 `L3 open → L2 open → L2 diverged → L3 answered → L2 answered → L1 logged → superseded` 排序，截断最多 32 条写入 `summary["decisions"]`（当项目有至少 1 张 `decision_card` 时才附加该键，老项目输出保持干净不变）：
     ```json
     {
       "open_l3": 1,
       "open_l2": 2,
       "logged_l1": 3,
       "answered": 1,
       "diverged": 1,
       "items": [
         {
           "id": "dec-auth",
           "level": "L3",
           "status": "open",
           "blocking": true,
           "question": "...",
           "recommended": "A",
           "proceeded_with": null,
           "answer": null,
           "diverged_from_proceeded": false,
           "impact_scope": { "pages": ["login"], "sections": ["sec-auth"], "rules": ["R01"] }
         }
       ]
     }
     ```
2. **`src/api/examples.rs`**：
   - 在 `"changes_prepare"` 样例列表中追加 1 条合法的 L2 决策卡创建样例（经 `Request` 反序列化单测校验，确保 `pm_tool_search(names:["changes_prepare"], include_schema:true)` 一步教准 Agent）。
3. **`src/studio_worker.rs:88-92` & `src/main.rs:185-196`**：
   - 在存量 `"studio-record-decide"` 分支读取可选 `let answer = input["answer"].as_str();`，改为调用 `pm_studio::memory::record_decide_with_answer(&root, id, decision, answer, rationale)`。
   - **零新增 `studio-*` 命令**。

---

### 3.3 随包协议、模板与安装白名单

1. **新建 `.agents/skills/pm-studio/references/autopilot.md`**：
   - 说明 WP1 决策分级表（L0/L1/L2/L3 判定边界与典型反例：严禁把方向/范围/合规降格成 L2，严禁把微末措辞升格成 L2）；
   - 给出 `changes_prepare(auto_apply:true)` 创建 L1/L2/L3 决策卡的最小 JSON 模板与字段说明；
   - 说明接续时先读 `project_open(initialize:null).summary.decisions`：
     - 存在 `open_l3 > 0`：只推进无关分支，暂停受 `impact_scope` 影响的分支；
     - 存在 `diverged > 0`（L2 改选）：以 `impact_scope` 调 `change_impact`，按影响范围更新 PRD/原型；
     - 人类已答 L3：恢复对应暂停分支并推进交付；
   - 明确红线：严禁写 `status:"answered"` 或伪造 `answered_by:"human"`。
2. **更新 `.agents/skills/pm-studio/references/templates/decision-card.md`**：
   - 在 frontmatter 中补充 `decision_card:` 结构示例（保持 `template: decision-card` 与正文 `- 方案 A（推荐）：...` 同步，确保新旧解析器双轨兼容）。
3. **更新 `.agents/skills/pm-studio/scripts/setup.mjs:269-270`**：
   - 将 `'references/autopilot.md'` 加入 `skillFiles` 数组。
4. **更新 `.agents/skills/pm-studio/SKILL.md`（与 `workflow.md` 合计必须 ≤ 15,000 B）**：
   - 在「懒加载导航」加 1 行：`决策分级与自主运行：[autopilot.md](references/autopilot.md)`；
   - 同步收紧 `SKILL.md` 与 `workflow.md` 中等量冗词（如重复空格/重复描述），用 `wc -c` 实测确认总字节 `≤ 15,000 B`。

---

### 3.4 B 面改动（`decision_cards.mjs` + `overview_view.mjs` + `discovery_view.mjs` + `projects.mjs` + `studio_verify.css`）

1. **新建 `src/studio/decision_cards.mjs`**（纯浏览器模块，0 `node:*` 导入；在 `src/studio/server.mjs` `assets` 表中注册 `"/decision_cards.mjs": "text/javascript"`）：
   - `normalizeDecisionEntry(entry)`：
     - 读取 `record.decision_card`（若存在）并标准化为统一视图模型 `{ record, structured, level, status, blocking, question, rationale, options, recommended, proceededWith, answer, answerNote, diverged, impactScope }`；
     - 若无 `record.decision_card`（老项目记录）：仅当 `record.status === 'proposed'` 且 `(confidenceOf(record) === 'inference' || record.kind === 'decision')` 时归入兼容待拍板（视为 L2，`options` 走现有 `parseDecisionOptions(record)`）；普通 `observation`/`source` 草稿不再误入待拍板区。
   - `partitionDecisionEntries(records)`：返回
     - `open`：待拍板列表，严格按 **`L3 (blocking) → L2 → 老格式兼容`** 排序；
     - `l1Logs`：`level === 'L1'` 的决策日志（含 `logged` 与已作答的 L1），供概览默认折叠展示；
     - `answered`：已作答的 L2/L3 决策（供简报计数与调研页展示）。
   - `levelBadge(card)`（全中文 L1 净度，**不出现 `L1/L2/L3` 字样**）：
     - L3 open → `{ text: '需要你拍板 · 已暂停该分支', tone: 'red' }`
     - L2 open → `{ text: '已按推荐推进 · 待你确认', tone: 'amber' }`
     - L1 logged → `{ text: 'AI 已自决 · 可随时推翻', tone: '' }`
     - answered → `{ text: '你已拍板', tone: 'green' }`
   - `shouldEnqueueCartOnAnswer(card, chosenId)`（落实 **3A** 规则）：
     - L3 任一选择 / 自定义 → `true`（解除暂停分支）
     - L2 选择非 `proceededWith` 或自定义 → `true`（触发按 `impact_scope` 返工）
     - L2 选择等于 `proceededWith` → `false`（直接落盘，不入变更篮）
     - L1 推翻改选 → `true`；L1 点「认可」→ `false`
   - `impactScopeText(scope)`：仅输出中文友好摘要（如 `影响 2 个页面 · 1 条规则`，不裸露原始 `R01-xxx` 或路径；原始锚点进 `<details>` 折叠区）。
2. **更新 `src/studio/overview_view.mjs`**：
   - 使用 `partitionDecisionEntries(records)` 替代原 `records.filter(({ record }) => record.status === 'proposed')`；
   - 「待你拍板」按 `L3 → L2` 渲染：
     - L3 卡带 `.overview-decision-card.is-blocking`（红色左边框/顶标提示），展示问题、推荐理由、影响摘要与选项按钮 + 「改用其他方案」入口；
     - L2 卡标明「当前已按【方案 X】继续推进」，点击与 `proceeded_with` 一致项直接提交 `record_decide({ decision: 'answer', answer: opt.id })`；点击其他项或自定义方案时提交 `record_decide` **并自动调 `review_cart_add`**（附 `record_id`、`choice`、`proceeded_with`、`impact_scope`）；
   - 「待你拍板」下方渲染默认折叠的 `<details class="overview-decision-log">`：**「AI 自决决策日志（N 项）」**，展开后列出每条 L1 自决的问题、采用方案与理由，提供「认可」与「推翻并改选」操作；
   - 「本轮简报」补充阻塞/待确认计数（如 `阻塞待拍板 1 项 · 待确认 2 项`）。
3. **更新 `src/studio/discovery_view.mjs`**：
   - 导入 `decision_cards.mjs` 统一选项渲染与 `record_decide({ decision: 'answer' })` 提交逻辑（确保 `discovery_view.mjs` 行数 ≤ 700）；
   - 已作答卡片显示「你已拍板：...」。
4. **更新 `src/studio/projects.mjs:610`**：
   - `record_decide: ['key', 'id', 'decision', 'answer', 'rationale'],`（0 行数增量）。
5. **更新 `src/studio/studio_verify.css`**：
   - 新增 `.overview-decision-card.is-blocking`（红框/浅红底）、`.overview-decision-meta`、`.overview-decision-log`（折叠日志列表样式），确保 1440×900 与 390×844 无横向溢出。

---

## 四、测试与验收计划

### 4.1 新增自动化测试

1. **Rust 单元测试 / 集成测试**（`src/memory/decision.rs` 或 `tests/studio.rs`）：
   - 老项目兼容：不含 `decision_card` 的历史 YAML frontmatter 正常解析、序列化不写空字段；旧 `template: decision-card` 正文门禁仍有效。
   - L1/L2/L3 校验矩阵：L3 漏 `blocking:true` 或填 `proceeded_with` 报 `INVALID_DECISION_CARD`；L2 缺 `recommended`/`proceeded_with` 或选项 `<2` 报 `INVALID_DECISION_CARD`；L1 合法写入 `status: logged` 且 `RecordStatus::Proposed` 通过。
   - 防伪红线：Agent 经 `changes_prepare` 试图写 `status:"answered"` 或 `answered_by:"human"` 报 `DECISION_ANSWER_REQUIRES_HUMAN`；已被人类作答的卡，Agent 试图改写 `answer`/`question` 报 `DECISION_ANSWER_REQUIRES_HUMAN`，原样重保存或新建替代则放行。
   - 人类作答与分歧判定：`record_decide_with_answer` 选推荐项 `diverged_from_proceeded == false`，L2 改选项 `diverged_from_proceeded == true`，自定义方案缺 `rationale` 拒绝；`project_open(initialize:null).summary.decisions` 计数与 `diverged` 准确。
   - 预算门禁：Core = 10 工具且紧凑 JSON `≤ 7,500 B`，Full = 41 工具且 `≤ 34,000 B`，0 悬空 `$ref`；`changes_prepare` 新 `example` 通过 `Request` 反序列化单测；`SKILL.md + workflow.md ≤ 15,000 B`。
2. **Node / Chrome 测试**（`tests/project_studio.mjs` / `tests/project_studio_views.mjs`）：
   - `decision_cards.mjs` 单元测试：L3 → L2 排序、L1 归入折叠日志、老项目无 `decision_card` 降级兼容、3A 变更篮入篮判定（L2 选推荐不入篮 / L2 改选入篮 / L3 任选入篮 / L1 推翻入篮）。
   - 真实 Chrome 浏览器测试：概览页 L3 置顶标红、L2 展示已推进提示、L1 默认折叠展开可推翻、作答后回写 A 面并按 3A 规则更新变更篮角标、L1 界面无 `L1/L2/L3` 裸露、1440×900 与 390×844 无横向溢出。

### 4.2 交付前必跑门禁命令（严禁跳过）

```sh
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -- --test-threads=1
python3.11 -m unittest tests.test_post_generation_hook tests.test_repository_contract -q
node scripts/check_architecture_guard.mjs
wc -c .agents/skills/pm-studio/SKILL.md .agents/skills/pm-studio/references/workflow.md
node --test tests/project_studio.mjs tests/project_studio_views.mjs tests/workbench.mjs
```

（若本机有 Playwright + Chrome，按 `README.md` 传入 `PM_STUDIO_PLAYWRIGHT` 与 `PM_STUDIO_BROWSER=chrome` 跑真实浏览器测试，并按 `AGENTS.md` 执行同基线 RQG `audit` / `verify`。）

### 4.3 真实需求试跑验收（代码通过门禁后由用户/宿主执行）

按 [pm-studio-v5-1-autopilot-direction.md](pm-studio-v5-1-autopilot-direction.md#L58) 验收标准：
- 用 1 个真实产品需求让 PM Agent 按 `references/autopilot.md` 产出 **≥ 5 张** 涵盖 L1/L2/L3 的决策卡；
- 在 B 面 Studio 检查展示、作答与变更篮联动；
- 人工逐张核对分级是否合理并记录误判率，确认后再推进 WP2 / WP3。
