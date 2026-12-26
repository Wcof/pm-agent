# PM Studio v5.1 方向交接：单 PM Agent 自主运行（Autopilot）

> **方向记录**　保留原始讨论和第 7 节进展。后续按 [v5.2 DSH 执行方案](pm-studio-v5-2-dsh-execution.md) 接续，跳过已完成的工作包。
> 来源：2026-12-25 用户与 Claude 的架构讨论。执行 Agent 接手前先读 `AGENTS.md`、`ROADMAP.md`、`.agents/skills/pm-studio/SKILL.md`、`.agents/skills/pm-studio/references/workflow.md`。

## 0. 一句话目标

用户丢一句需求后离开；PM Agent 自主完成 调研 → 功能清单/业务流程 → PRD → 原型 → 自检 → **外部独立评审** → 修复，小问题自决、大问题挂成选择题；用户回来只在 B 面**做选择题 + 对比验收**。

## 1. 已达成的共识（执行时不要推翻）

1. **A 面是核心，B 面是可视化与决策入口**。单仓库按模块推进，**暂不拆仓库**；未来多引擎时再把 B 拆为总控台。
   - 约束：新增功能时 B 只通过公开查询/工具读写 A，**不再往 Rust 内核里新增 `studio-*` 私有命令**（存量不强制清理）。
2. **PM Agent 保持一体**，不拆成调研/写稿子 Agent；**评审角色剥离到外部**（不同模型、只读、不共享 PM Agent 思考过程）。
3. **Harness 可互换**：上下文存在项目目录（`pm/` + `.pm-studio/`），不存在对话里。每次会话以 `project_open(initialize:null).summary` + `task_resume` 接续。
4. **不做 AI 对话界面**：B 面展示业务状态（决策卡、产物、评审报告、运行状态），**不解析、不渲染 Harness 的输出流**。无头启动的适配成本只允许是“每个 Harness 一行命令模板”。
5. **不内置大模型 Runtime**：启动外部 Harness CLI 进程不违反此原则；模型、计费、登录归 Harness。
6. 范围收敛：工作台首页/待办/消息/插件市场**冻结**，不再投入；知识库 wiki、Agent 间通信、IM **暂不做**，只坚持知识存可读 Markdown。
7. 遵守 `AGENTS.md` 全部铁律：M1 事务、`human_signoff` 只能由人产生、新增字段带默认值兼容老项目、L1 不裸露工程术语、文件体量棘轮、少构建复用 target、单实例 Studio。

## 2. 待解决的核心问题：40% 不确定性的分类

剩余不确定性分五类，**处理方式不同**，所有后续设计围绕它：

| 类 | 含义 | 处理 |
| --- | --- | --- |
| ① 信息缺口 | 缺业务约束/历史决定 | 不猜，转选择题或标“待确认” |
| ② 判断取舍 | 方向、范围、方案选择 | 给推荐方案+理由，由人拍板 |
| ③ 方法缺陷 | 方法/模板教得不对 | 改 `methods/` 与模板 |
| ④ 执行偏差 | 模型没按协议、偷懒、跳步 | 加结果侧门禁或判定模型不适用 |
| ⑤ 质量品味 | 视觉、文风 | 偏好样例 + 人工复审 |

目标不是把 40% 降为 0，而是**让它全部可见**；最危险的是对①②“自信地答错”。

## 3. 工作包（按顺序执行，每包独立可验收）

### WP1 决策分级协议 + 决策卡数据（A 面，最高优先级）

**分级规则**（维度：可逆性 × 影响范围）：

| 级别 | 例 | Agent 行为 | 用户可见 |
| --- | --- | --- | --- |
| L0 自决 | 措辞、字段顺序 | 直接做，不记录 | 否 |
| L1 自决并记录 | 交互方式、提示文案 | 做并记入决策日志，可推翻 | 验收时扫决策日志 |
| L2 推荐先行 | 业务规则、模块划分 | 按推荐方案继续推进，标记待确认，生成选择题卡；用户改选则回滚相关部分 | 选择题 |
| L3 阻塞停靠 | 方向、范围、目标用户、成本、合规 | **该分支暂停**，不相关部分继续 | 置顶标红选择题 |

**执行 Agent 要做的**：
1. 源码核对：现有决定/假设/模型推断如何存储——`src/memory.rs`（`RecordKind`、`supersedes`）、`src/knowledge.rs`（模型推断 `proposed` 与 `INFERENCE_REQUIRES_HUMAN_APPROVAL`）、B 面已有的“选择题决策卡”解析（`src/studio/overview_view.mjs` 中 `parseDecisionOptions`）。**优先复用现有决定记录，不另建平行存储**。
2. 设计决策卡字段（建议，按核对结果调整，新增字段均带 `#[serde(default)]`）：`level`(L1/L2/L3)、`question`、`options[]`、`recommended`、`rationale`、`impact_scope`（受影响的章节/页面/规则 ID）、`proceeded_with`（L2 已按哪个方案推进）、`blocking`（L3=true）、`status`(open/answered/superseded)、`answer`、`answered_by`（必须是人，复用 human 签收的防伪思路）。
3. 暴露读写：Agent 创建/更新决策卡的工具（可合入现有工具，避免工具面膨胀——遵守核心 10 工具预算）；人的作答只能来自 B 面（同 `human_signoff` 规则）。
4. 把分级规则写进随包协议：`SKILL.md` 只加一行指针（注意 `SKILL.md + workflow.md ≤ 15,000 B` 预算），细则放 `references/` 新文件（如 `autopilot.md`）。
5. B 面概览：按 L3 → L2 → L1 排序展示；L1 默认折叠为“决策日志”。作答后状态回写 A。

**验收**：Rust 单测覆盖新字段兼容老数据；用 1 个真实需求让 Agent 产出 ≥5 张卡，人工判断分级是否合理（记录误判率）。

### WP2 交付物“不确定清单” + 产物溯源

1. 每次交付附带不确定清单：哪些是猜的、缺什么信息、哪些待拍板（可直接由 WP1 的 L2/L3 卡 + `[待确认]` 汇总生成，避免双写）。
2. 产物溯源：PRD 章节、规则、页面能追到来源（用户声明 / 项目材料 / 外部观察 / 模型推断 / 方法版本）。现状只有 `rule_contract.source_refs` 与 `external_observation` 有来源。执行 Agent 评估最小改法（例如 PRD 章节 HTML 注释锚点 + 规则 `source_refs` 扩展），**不得把 `.evidence/` 路径写进 Markdown 原稿**。

### WP3 打回标签改为五类归因（B 面小改，高价值）

1. 现有打回快捷标签位于 `src/studio/verify_cards.mjs` / `verify_signoff.mjs` / `overview_view.mjs` / `review_cart.mjs`（执行 Agent 核对）。改为或增加五类：**缺信息 / 判断不对 / 方法问题 / 没按要求做 / 质量不行**。
2. 标签随变更篮进入交接单与 `workbench_requests`，并可被统计（为方法迭代提供数据）。L1 界面全中文，不裸露分类代码。

### WP4 全自动运行协议（Autopilot，先在交互式 Harness 验证）

1. 在 `references/autopilot.md` 定义一次运行：需求 → 调研 → feature-list/business-flow → PRD → 原型 → 自检门禁 → 外部评审（WP5）→ 修复 → 交付包。终止条件：全部完成，或剩余只有 L3 阻塞项。
2. 交付包内容：原型、PRD、不确定清单、决策卡、评审报告、本次运行摘要。
3. **先不做无头**：在用户现用的交互式 Harness 里说“全自动做这个需求”验证协议是否可执行。
4. 接续：再次进入时 Agent 读取已作答的卡，L2 改选则按 `impact_scope` 回滚/重做相关部分（可复用 `change_impact`）。

### WP5 外部独立评审（需要最小启动器）

1. 评审协议 `references/review.md`：只读工具（`project_open`、`doc_read`、`design_snapshot`、`artifact_status`），对照需求与规则挑刺，输出结构化评审报告文件到项目（建议 `.pm-studio/reviews/<id>.json|md`），问题同样按五类归因并给严重度。
2. 评审结果进入 B 面待处理（复用 `workbench_requests` 或变更篮），PM Agent 先自修一轮，有争议的转 L2/L3 卡。
3. **最小启动器**（Rust 或 Node 均可，按分层放 L2）：项目配置中的命令模板，如
   - `claude -p "{prompt}" --max-turns N ...`
   - `codex exec "{prompt}" ...`
   只负责：起进程、记录 运行中/完成/失败 + 退出码 + 日志文件路径；**不解析输出**。需设单次运行上限（轮数/时长）。
4. 已知风险：无头模式权限/沙箱（ROADMAP 记录 Codex `approval policy is never` 导致工具调用被拒）。先逐个 Harness 跑通权限配置并记录到 `references/hosts.md`。

### WP6 B 面「继续」按钮

复用 WP5 启动器：用户在 B 面答完选择题点「继续」→ 以固定 prompt（“继续处理本项目已作答的决策与待办派单”）唤起主力 Harness。B 面只展示运行状态与日志链接（日志放「引擎 / 调试」L3 折叠区）。

### WP7 黄金案例回归集（与 WP1 起并行积累）

1. 现 `evals/*.json` 是 V1 写法（如 `pm-prd.json` 检查 `/pm-aiprd`、PMContext），与 5.0 协议不符，**不要修补旧集**，新建 `evals/golden/`（V1 旧集按只读迁移基线保留）。
2. 用户提供 3–5 个历史真实需求 + 其认可的最终 PRD/原型作参考答案；若暂无，用接下来的真实需求边做边沉淀。
3. 评分：机器门禁可判部分自动；语义完整性由 WP5 外部评审对照参考答案打分。
4. 归因技巧：同一案例跑 2–3 个模型/Harness——全错同处≈方法缺陷③，个别错≈执行偏差④。

## 4. 建议执行顺序

```
WP1 决策分级 ─┬─▶ WP2 不确定清单 ─▶ WP4 Autopilot（交互式验证）─▶ WP5 外部评审+启动器 ─▶ WP6 继续按钮
WP3 打回五类 ─┘
WP7 黄金案例：从 WP1 开始并行积累
```

WP1 是最大不确定点（分级判断准不准），必须先用真实需求验证再往后走。

## 5. 执行 Agent 第一步要交付的东西（先研究，不急着改代码）

1. 源码核对报告：WP1/WP3 涉及的现有数据结构、工具、B 面文件的真实位置与可复用点；与本方案冲突之处。
2. WP1 详细设计：字段定义、工具入参出参、是否新增工具或合入现有工具（附对核心工具预算与 Schema 体积的影响）、B 面改动点、兼容老项目方式。
3. 风险与待用户拍板的问题清单（用选择题形式）。

用户确认后再实施；实施后按 `AGENTS.md` 跑 Cargo fmt/check/clippy/test、Node 测试、`node scripts/check_architecture_guard.mjs` 与 RQG，并同步 `ROADMAP.md`。

## 5.5 补充：从“独立交付一个需求”到“独当一面”的缺口（2026-12-25 追加）

WP1–WP7 只解决**单个需求内的自主交付**。要成为独当一面的个人 PM Agent，还缺三块，列入后续：

- **WP0 信息摄取（优先级与 WP1 同级）**：PM 工作质量取决于输入。Agent 需能自己拿到上下文，而非只靠用户喂：钉钉文档/听记/群消息（本机已有 `dingtalk-*` Skill 与 `dws` CLI，由 Harness 调用，PM Studio 只规定摄取结果落为带来源的 `context_intake`/外部观察记录）、代码仓库（有 `.codegraph/` 优先复用，`project_adopt_scan` 只读）、联网竞品研究。执行 Agent 先评估：摄取协议写进 `references/`，不在 Rust 内核接第三方 API。
- **WP8 偏好与经验学习闭环**：用户每次打回（WP3 五类）、L2 改选、签收意见，定期汇总为可读的偏好/经验 Markdown（复用 `memory` 与 `experience_prepare`），下次运行开局读取；③ 类问题汇总成方法修改建议，由人确认后改 `methods/`。
- **WP7 冷启动改法**：用户暂无历史参考答案。改为**评分标准驱动**：每个新真实需求开始前，用户只写 5–10 条“好结果应满足”的验收要点（成本远低于写参考 PRD），外部评审按要点打分；`examples/room-booking` 作为第一个固定回归样例。

暂不做：主动触发（事件/定时自动开工）、代替用户与干系人沟通——属于“独当一面”的最后阶段，待单需求自主交付稳定后再议。

## 6. 明确不做

- 不做 B 面 AI 对话界面、不解析各 Harness 输出流。
- 不拆仓库、不拆 PM Agent 为多个子 Agent。
- 不继续投入工作台首页/待办/插件市场。
- 不做知识库 wiki、Agent 间通信、IM（仅保持 Markdown 知识格式）。
- 不让 AI 产生 `human_signoff` 或代人作答决策卡。

## 7. 实施进展（2026-12-25）

- **WP1 决策分级协议与决策卡数据**：已完成（提交 `d368f9b`、修复 `2a8c857`）。
- **单一实用默认模式（Milestone 1）**：已完成。合并 `fast`/`strict` 为单一实用默认模式；`hook.mjs` 不再读取历史 `gate_mode`，显式 `--task` 完整核验，`PM_STUDIO_STRICT_HOOK=1` 仅用于旧式阻断回归；B 面移除顶栏双模式胶囊；Rust `ProjectConfig.gate_mode` 与 `studio-set-gate-mode` 保留静默兼容。`SKILL.md + workflow.md` 14,575 B。
- **WP0 双目录纳管与全路径逆向（A 面优先）**：Milestone 2（WP0-A）已完成：`src/adoption/` 模块化、4 类扫描（新增 `html_prototype` 外链/SPA 体检与 `source` Monorepo/`backend_clues`）、4 个动作（scan/bind/ingest_html/check_drift）、`.pm-studio/adoption.json` 与 `summary.adoption`、`capture-snapshot.mjs`、`references/reverse.md`；真实 A-to-A 跨会话接力证据 `.tmp/v5-1-verify/wp0/a2a/`。**B 面薄壳**：Milestone 3（WP0-B）已完成：`onboarding_host.mjs` 薄编排（0 新增 `studio-*` 命令，复用 `project_open` / `project_adopt_scan` / `setup.mjs`）、`onboarding_dialog.mjs` 双目录立项弹窗（library 顶栏入口）、概览 L1 纳管状态条与冷启动路径 B 文案修复。
- **v5.2 R1 收编走 M1 事务**：`project_adopt_scan(action:"ingest_html")` 改走 `workspace.prepare` + `workspace.commit`（同事务 `operation_id`），`overwrite:true` 时对 `--pm-locked` 与有效签收 Fail-Closed（`CANVAS_LOCKED` / `CANVAS_SIGNED`），覆盖前归档到 `.pm-studio/archive/`；容量统一为序列化 ChangeSet ≤ 8 MiB、单文件解码后 ≤ 4 MiB；修 F3 `generated_canvas` 工作区根。
- **v5.2 R2 capture-snapshot 走 M1 事务**：截图/tokens/pages/manifest/`--to-canvas` 画布合并统一经 `changes_prepare(auto_apply:true)` 提交（`operation_id` 可核），锁定页 `skipped_locked`、大图 `skipped_oversize`，`--out` 默认 `pm/sources/captured`；`changes_prepare` 允许 `data_root/sources/` 文件（同 M1 校验）。
- **v5.2 R3 决策卡「已处理」**：`DecisionCard.applied_at/applied_note`、人类已答卡只补两字段的防伪放行、`needs_apply`/`summary.decisions.pending_apply` 排序，F5 修正与 `autopilot.md`「处理人类答案」。
- **v5.2 后续交接**　截至 `e65884c`，R1–R3 和 M-R 已完成。后续从 01 核对增量缺口。WP7 从真实任务积累案例，WP8 先验证项目内纠正复用。见[本轮决策记录](pm-studio-product-consensus.md#decisions)。
- **v5.2 DSH 01 来源与画布边界**：sources 公开文件写入只收快照受控文件；summary.decisions 区分 empty/read_error/ok 并可取回截断余项；ingest 早取修订、签收打回提示、损坏画布拒绝、记录失败恢复与同输入幂等；capture 提前取修订、`skipped_signed`、损坏 canvas 拒绝。
- **v5.2 DSH 02 认可/改选/部分成功**：L1 accept 是认可不是 diverged；summary 截断与 remaining_ids；B 面作答成功入篮失败提示与幂等重试（卡片+答案版本+操作 id）；autopilot 明确 diverged 只作历史、调度看 needs_apply。
- **v5.2 DSH 03 签收版本与证据**：签收必带阅读时 artifact/verification 摘要并核对登记+实际状态；概览复用 deliveryLabel，自评不计机器通过，截图文案/绑定按 artifact。
- **v5.2 DSH 04 A4 前移**：新增 references/ingest.md 并入 SKILL.md 导航、setup skillFiles 登记（来源类别/定位/获取状态/同址更新）。
- **v5.2 DSH 05a 检查点（未完成）**：TaskContract.autopilot 可选字段（默认 false 不序列化）；05b/05c 未做。
- **v5.2 补正 09:40**：签收并发 revision、reviewStatsFor 统一、调研作答重试对齐、per-card 重试保活、accept 限无选项 L1、签收画布+canvas.json 保护、04 真实来源待验、Clippy 修复。
