# PM Studio v5.0.0 实施方案：架构解耦规范、过程自由与结果强校验、工具面平衡治理

- **目标版本**：`5.0.0`（基线：`4.9.0`，执行前须先完成 Phase 0 的 4.9.0 干净基线提交）
- **核心架构与产品理念**：
  1. **不束缚 AI 的过程，只对结果与人类边界负责（Don't Cage a Genius）**：将 `task_*` 四阶段打卡明确降级为长程多会话的可选账本，允许 AI 自主决定思考、调研与原生/结构化编辑路径；将强门禁收敛到**产出结果的确定性校验**（浏览器布局与交互实测、PRD ↔ 原型规则一致、外部证据诚实性、人类锁保护与独立 `human_signoff`）。
  2. **长期可迭代的文件拆分与能力解耦规范**：建立四层单向依赖、Runtime 硬隔离（严禁 Browser/Node 同文件混写）、文件体量红线与棘轮白名单、A/B 模板-解析器-门禁三方同源测试，将高危单体文件拆解为清晰子模块，并将 B 面 `review-cart` 下沉至 Rust 带锁存储、Studio IPC 升级为批量聚合 + 常驻 `studio-worker`。
  3. **平衡精简 MCP / CLI 工具面（提效且零能力退化）**：吸收业界 *Tool Search / Deferred Loading* 与 *MCP-Bench* 经验，**绝不强行构造高参数幻觉的超级多态工具**；Core 从 11 收敛至 **10 个**（移出 `design_generation`、折叠 `project_open.initialize`，紧凑 JSON ≤ 7,500 B），Catalog 消除双轨冲突与对称 CRUD 碎片（54 → **~35 个高辨识度标准工具** + 全部 54 个历史名保留隐藏兼容别名），`api::tools()` 增加 `OnceLock` 缓存。
  4. **彻底修补 4.9.0 审计发现的 P0/P1 硬伤**：修复 `decision-card.md` 模板吞选项 A 且误标 B 为推荐、`PRD_BOARD_UNBOUND` 对 `page_id != 文件名` 误杀及重登记重复计入旧清单、`business-flow.md` 注释与 UI 提示推荐未支持图类型、`hook.mjs` 在 `fast` 模式的旧任务误拦截与状态未刷新、生产首页假数据 `mockPanel()`、视图 `dispose` 泄漏、并发进程风暴与 L1 技术词裸露。

---

## 一、A/B 双轨评估、解耦规范与硬门禁红线

### 1.1 四层单向依赖与文件体量规范（本方案生效后写入 `AGENTS.md` 并受自动化守卫约束）

1. **四层单向依赖**：
   - `L0 领域真值核心`（`workspace / workflow / knowledge / delivery / memory / capabilities / design / doc / workbench`）
   - `L1 应用编排与门面`（`src/api/* / src/studio.rs / studio-worker`）
   - `L2 传输与宿主适配`（`src/mcp.rs / src/main.rs / src/studio/server/* / hook.mjs`）— 薄转发、鉴权、超时、限流，**零业务规则、零业务文件直写**
   - `L3 表现与交互层`（`src/studio/ui/* / src/canvas/ui/* / CSS`）— 仅经 HTTP JSON / `postMessage` 通信
2. **Runtime 硬隔离**：Browser 代码（`window`/`document`）与 Node 代码（`node:*`）**严禁同文件混写**（`src/studio/plugin_host.mjs` 必须拆离）。
3. **文件体量红线与棘轮白名单**：
   - Rust 领域模块：软上限 500 行 / 硬上限 **800 行**
   - Rust 门面与入口：软上限 400 行 / 硬上限 **600 行**
   - Browser/Node JS：软上限 450 行 / 硬上限 **700 行**（按 `model / actions / view` 分离）
   - CSS 样式表：软上限 600 行 / 硬上限 **900 行**
   - 单个函数体：软上限 60 行 / 硬上限 **120 行**
   - 存量超标文件记入白名单，实施**棘轮机制（只允许减少，单次变更净增不得超过 +20 行）**。
4. **A/B 契约三方同源单测**：所有“官方模板（`references/templates/`）↔ B 面解析器 ↔ A 面门禁”共享格式，必须由同一份真实模板文件驱动自动化测试。
5. **视图生命周期与 L1 净度铁律**：
   - 所有 B 面视图统一返回 `{ element, dispose }`，由 `app.mjs` 唯一 `activeView` 托管销毁；模态 `<dialog>` 关闭即自清理。
   - L1/L2 人类界面严禁裸露 MCP 工具名（`project_adopt_scan`、`workbench_requests`、`context_search`）、隐藏路径（`.pm-studio/...`）、内部 ID（`cp.group_id`、`[R01-xxx]` 默认展示）与工程术语（`Prompt Token`、`Diff`、`action=claim`）；全站唤醒口令唯一收口于 `handoff_bar.mjs`。

### 1.2 A/B 双轨防回归红线

| 方向 | 风险点 | 防回归硬防线 |
|---|---|---|
| **A → B** | 1. 工具面精简破坏既有宿主、脚本或测试调用<br>2. `doc_edit` / `design_edit` 紧凑描述删过头导致 `INVALID_INPUT` 重试暴涨<br>3. `studio-worker` 异常退出拖垮 B 面工作台 | 1. 全部 **54 个历史工具名**在 `tools/call` 与 `pm_tool_call` 中 100% 继续受理（隐藏兼容别名机制），旧项目零破坏。<br>2. **严禁删减 `doc_edit` / `design_edit` 的核心枚举与必填提示**；所有标准工具 `examples` 必须通过 `Request` 反序列化单测，0 悬空 `$ref`、0 枚举损坏。<br>3. `studio-worker` 具备单请求超时、崩溃自动重启（有限退避）与错误透传，不挂死 HTTP 请求。 |
| **B → A** | 1. 放松过程管控后 AI 敷衍产出低质量 PRD/原型<br>2. 拆分 `doc.rs` / `workbench.rs` 破坏 M1 事务或文件锁语义<br>3. 移除 `mockPanel()` 或修改变更篮分组破坏既有 Chrome 测试 | 1. 过程自由但**结果校验不降级**：浏览器实测、版式体检、规则一致、证据诚实、人类锁与独立 `human_signoff` 全部保持硬校验。<br>2. 拆分均为纯结构重构，严格复用 `Workspace::commit` 与 PID 锁，Rust 全量单测与集成测试逐一过关。<br>3. 同步更新并扩充 Node/Chrome 真实浏览器测试，1440×900 与 390×844 均无横向溢出。 |

### 1.3 全局构建与测试纪律（执行 Agent 必须遵守）

- **单 Target 增量构建**：全程复用仓库根目录 `target/`，**严禁 `cargo clean`**，严禁新建第二 target，cargo 全程 `--locked`（仅 WP2/版本升级涉及自身版本号时按需更新 `Cargo.toml`/`Cargo.lock` 的 `pm-studio` 版本）。
- **单实例工作台纪律**：若需启停本地工作台验证，先检查已有实例并复用或原地重启，不遗留冗余进程。
- **阶段留痕**：每个工作包完成后，在 `.tmp/v5-0-verify/<wp>/summary.md` 写入变更文件、关键指标与命令实测输出摘要，**严禁虚报未跑过的命令**。

---

## 二、工作包拆解（严格按 Phase 0 → WP0 → WP1 → WP2 → WP3 → WP4 顺序执行）

> **执行节奏**：每完成一个阶段（Phase 0、WP0、WP1、WP2、WP3、WP4）必须跑通本阶段验证命令并打一个干净的独立 Git Commit，然后输出《阶段交付回执》供架构审查者（大脑）核查。

---

### Phase 0：4.9.0 积压工作区收口与干净基线提交

**目标**：先将当前工作区积压的 4.1–4.9 变更提交为干净的 `4.9.0` 基线，再把本方案文档单独提交，确保后续所有重构有清晰可回滚的 Git 起点与 RQG 基线。

1. **逐项核查 `git status`（以下变更已核实为预期内容，直接纳入 0a）**：
   - 确认 `.tmp/`、`.test-fixtures/`、个人本地运行态未被纳入暂存区；
   - 已核实 `.agents/skills/repository-quality-guard/tests/cases/qg-evidence-lookup-git-snapshot.tar.gz` 被 `MANIFEST.sha256`、`test_evidence_workflow_cli.py` 与 `debt-scoped-history.json` 引用，随 `quality-guard-profile/` 一起纳入 0a；
   - 已核实已暂存删除的 `evals/results.json`、`evals/results.tsv`、`.workbuddy/memory/2026-12-10.md` 与精简为指针的 `.atomcode.md` 均为预期变更，纳入 0a。
2. **基线门禁实测与留痕（写入 `.tmp/v5-0-verify/phase0/summary.md`）**：
   - Rust：`cargo fmt --check && cargo check --locked && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked -- --test-threads=1`
   - Node / Chrome：`PM_STUDIO_PLAYWRIGHT=<本机路径> PM_STUDIO_BROWSER=chrome node --test tests/browser_verification.mjs tests/canvas.mjs tests/project_studio.mjs tests/workbench.mjs`（无 Playwright/Chrome 时记录环境缺失并跑纯 Node 用例）
   - Python V1 回归：`python3 -m unittest tests.test_post_generation_hook tests.test_repository_contract -v`
   - **失败处理规则（防卡死、防混改）**：若 4.9.0 积压基线上存在既有失败项，**严禁在 0a 中擅自修代码或改测试**；将实测失败项原样记录进 `.tmp/v5-0-verify/phase0/summary.md` 并原样完成 Commit 0a / 0b，在回执中列出失败项交由架构审查者决定单开 `0a-fix` 还是并入 WP0；若基线全部通过则直接继续执行 WP0。
3. **两笔独立提交**：
   - **Commit 0a**：暂存除 `docs/pm-studio-v5-0-decoupling-and-autonomy-plan.md` 之外的全部 4.9.0 变更，提交说明在 body 中列出对应的 `docs/pm-studio-v4-1` 至 `v4-9` 方案文档：`feat: 收口 PM Studio 4.1-4.9 工作台、单源双读与渐进披露基线`
   - **Commit 0b**：单独提交 `docs/pm-studio-v5-0-decoupling-and-autonomy-plan.md`：`docs: 新增 PM Studio 5.0 架构解耦与过程自由结果强校验实施方案`
4. **验收标准**：`git status --short` 为空，`.tmp/v5-0-verify/phase0/summary.md` 已落盘且包含全部基线命令原始结果。

---

### WP0：P0 硬伤止血（5 项高优先级缺陷根治）

**修改文件**：`src/studio/discovery_view.mjs`、`src/delivery.rs`、`.agents/skills/pm-studio/references/templates/business-flow.md`、`src/studio/flows_view.mjs`、`.agents/skills/pm-studio/scripts/hook.mjs`、`.agents/skills/pm-studio/references/hosts.md`、`src/studio/workbench.mjs`、`ROADMAP.md` 及对应 Rust/Node 测试文件。

1. **WP0.1 修复 `decision-card.md` 模板与 B 面决策卡解析器打架**
   - 在 `src/studio/discovery_view.mjs` 的 `parseDecisionOptions(record)` 中：
     - 选项正则改为支持可选括号标注（如 `（推荐）` / `(推荐)`）：`/^(?:方案\s*)?([A-D])(?:\s*[（(]([^）)]*)[）)])?\s*[：:、.\）)]\s*(.+)$/`；
     - **推荐标识优先级（明确无歧义）**：① 优先采用选项自身括号标注含 `推荐` 的项（如 `方案 A（推荐）：比方案 B 更稳`，命中 A 而不被正文中的“方案 B”误导）；② 无括号标注时，再回退匹配正文 `推荐(?:方案|选项)?[^\n]{0,16}?方案\s*([A-D])`；
     - **移除静默误标兜底**：删除 [discovery_view.mjs#L239](file:///Users/ldh/Downloads/project/PMStudio/src/studio/discovery_view.mjs#L239) 的 `if (recommended && options.length && !options.some((item) => item.recommended)) options[0].recommended = true;`——当推荐值未命中任何已解析选项时，绝不静默把 `options[0]` 误标为推荐。
   - **三方契约联动单测**：① 直接读取磁盘上的 `.agents/skills/pm-studio/references/templates/decision-card.md` 喂给 `parseDecisionOptions`，断言解析出 `A`（`recommended: true`）和 `B`（`recommended: false`）两项且描述非空；② 覆盖干扰用例 `方案 A（推荐）：比方案 B 更稳`，断言仅 `A` 为推荐；③ 覆盖推荐不存在的 `方案 C` 时，断言无选项被误标为 `recommended: true`。

2. **WP0.2 修复 PRD 模板门禁 `PRD_BOARD_UNBOUND` 误杀与重登记重复计入**
   - 在 `src/delivery.rs` 的 `prd_template_diagnostics_for` 中：
     - **去重覆盖同 ID 清单**：合并 `extra` 时，先校验 `extra.kind == ArtifactKind::Prototype`，并先 `prototypes.retain(|m| m.id != extra.id)` 再推入 `extra.clone()`，防止重登记删页后磁盘旧清单仍要求绑定已删除页面；
     - **防御性大小写统一**：`bindings` 集合同时保留完整相对路径（如 `proto-a/index.html`）和 basename（如 `index.html`），并统一 `.to_ascii_lowercase()`；
     - **按页分组的别名匹配**：对每个原型清单的 `prototype_pages` 每项 `(page, page_path)`，生成单页检查组 `(canonical = basename(page_path), aliases = [normalized(page_path), basename(page_path), format!("{page}.html")])`（全小写）；只要 PRD 的 `bindings` 命中该页**任意一个别名**即通过；均未命中时只报真实文件名 `canonical`；
     - `prototype_pages` 为空时沿用 `prototype_plan.pages` 回退逻辑。
   - **Rust 单测（PRD 必须显式带 `template: prd-feature` 或 `prd-full` frontmatter，避免空跑假通过）**：
     - ① `prototype_pages: {"home": "pm/artifacts/proto/index.html", "detail": "pm/artifacts/proto/detail.html"}`，PRD 带 `template: prd-feature` 且仅写 `<!-- pm:board=Index.html -->` 和 `<!-- pm:board=detail.html -->`，断言返回空（0 报错）；
     - ② 删掉 `Index.html` 注释时，断言只报缺少 `index.html`（不报不存在的 `home.html`）；
     - ③ 磁盘已有旧清单含 `legacy.html`，重登记传入同 `id` 的 `extra` 移除 `legacy.html` 后，断言不再报 `legacy.html` 缺失。

3. **WP0.3 收口 `business-flow.md` 与 `flows_view.mjs` 图类型契约（纯 P0 止血；离线时序图渲染功能移入 WP1）**
   - 在 `.agents/skills/pm-studio/references/templates/business-flow.md` 第 34 行注释与 `src/studio/flows_view.mjs` 第 266 行“复制生成指令给 AI”中，去掉尚不支持离线渲染的 `sequenceDiagram` 引导，统一明确推荐离线原生支持的 `flowchart TD/LR`（含跨端 `subgraph` 泳道）与 `stateDiagram-v2`（完整离线 `sequenceDiagram` 渲染器作为新功能放在 WP1 实施）。
   - **纯 Node 契约联动单测（不依赖 Playwright）**：直接读取 `.agents/skills/pm-studio/references/templates/business-flow.md` 中所有 ` ```mermaid ` 块，调用 `parseMermaid(code)` 与 `layoutMermaid(code)`，断言全部 `supported === true`、`kind` 为 `'flowchart'` 或 `'state'` 且 `layout.nodeCount > 0`、`layout.edgeCount > 0`。

4. **WP0.4 修复 Hook `fast` 残留任务误拦截与状态刷新（保持兼容历史记录、与 WP2 过程自由定位一致）**
   - 在 `.agents/skills/pm-studio/scripts/hook.mjs`：
     - 新增轻量快照 `snapshotFullDeliveryTasks(root)`：只读 `.pm-studio/runs/*.json`，**严格沿用历史兼容条件 `(task.contract?.change_tier ?? 'full_delivery') === 'full_delivery'`**，按任务 ID 记录语义快照 `{ status: task.status, revision: task.revision, stage: task.stage }`（**不以 `mtimeMs` 作为唯一/主判据**，避免 `inspect()` 自身或无关读取引发误判）；
     - **`fast` 模式 `UserPromptSubmit`**：每轮都计算当前 `full_tasks` 快照；即使走 L0 静默退出路径（0 Rust 子进程、输出 `{}`），只要 `full_tasks` 与 `state.full_tasks` 不一致或 `pendingCount !== previousPending`，**必须原子写回最新状态文件**，保证后续 `Stop` 永远对比的是本轮真实起点；仅在首轮、模式切换、待处理派单数增长、或本轮新增/变更了 `running` 的 `full_delivery` 任务时输出 1 行轻提示（若有新增/变化的 `full_delivery` 任务，在提示中明确列出任务 ID）；
     - **`fast` 模式 `Stop`**：对比当前 `full_tasks` 与 `state.full_tasks`——**仅检查本轮新建或本轮发生 `status`/`revision`/`stage` 变化的 `full_delivery` 任务**（含本轮刚标记 `completed` 的任务）；历史遗留未触碰的旧 `running` 任务不再阻断日常快速改图；若某任务本轮已通过 `task_status` 标记为 `waiting_input`/`waiting_capability` 则正常放行；
     - **`strict` 模式 `Stop`**：保留既有基线对比逻辑（`JSON.stringify(current[id]) !== JSON.stringify(baseline.tasks[id])`，已天然覆盖本轮新建/推进的任务以及本轮原稿改动后导致 `completed` 任务产物过期的情况），**不新增“对所有历史 `running` 任务无条件每轮阻断”的逻辑**（以免与 5.0 长程任务自由定位冲突）；若 `strict` 模式下存在 `running` 任务且本轮某已登记产物的摘要已过期，在诊断里只校验已变更的受影响任务，交由 WP2 统一演进为面向结果的出口校验；
     - 同步更新 `.agents/skills/pm-studio/references/hosts.md` 中关于 `fast` 模式 Hook 行为的说明，并确认 `setup.mjs` 分发最新 `hook.mjs`。
   - **Hook 回归测试**：覆盖 4 个场景——① 旧遗留无 `change_tier` 字段的 `running` 任务在 `fast` 模式连续两轮 `UserPromptSubmit` 静默（且刷新快照）+ `Stop` 放行；② `fast` 模式本轮新建 `full_delivery` 任务未完成且未设等待状态，触发 `Stop` 阻断；③ `fast` 模式本轮把新建 `full_delivery` 任务改为带失效产物的 `completed`，触发 `Stop` 复核阻断；④ `fast` 模式本轮对新建 `full_delivery` 任务调用 `task_status(waiting_input)` 后，`Stop` 放行。

5. **WP0.5 移除首页写死假数据 `mockPanel()`**
   - 删除 `src/studio/workbench.mjs` 中的 `mockPanel()` 及其在 `wb-grid` 中的挂载；
   - 调整 `wb-grid` 布局使其自然饱满（1440×900 与 390×844 无空白残缺与横向溢出），不在主工作区展示假日程和假柱状图；
   - 同步更新 `tests/workbench.mjs` 断言首页不包含示例假数据且布局正常。

6. **WP0 质量流程与文档同步**：
   - 按 `AGENTS.md` 规范：新增接口/导出函数前先核对目录，完成后执行同基线 RQG `audit` / `verify --profile quality-guard-profile`（若环境支持），并同步 `ROADMAP.md` 记录进度。

**WP0 验收与提交**：全量 Rust + Python + Node/Chrome 测试通过、`.tmp/v5-0-verify/wp0/summary.md` 落盘 → 独立提交 `fix(wp0): 修复决策卡模板解析、PRD 绑定误杀、流程模板契约、Hook 快照分流与首页假数据`。

---

### WP1：B 面性能止血、生命周期闭环与 L1 净度净化

**修改文件**：`src/api.rs`、`src/observability.rs`、`src/main.rs`、`src/studio.rs`、`src/doc.rs`、`src/studio/projects.mjs`、`src/studio/app.mjs`、`src/studio/overview_view.mjs`、`src/studio/features_view.mjs`、`src/studio/flows_view.mjs`、`src/studio/verify_view.mjs`、`src/studio/prd_view.mjs`、`src/studio/review_cart.mjs`、`src/studio/handoff_bar.mjs`、`src/studio/workbench.mjs`、`src/canvas/selection-review.mjs`、`src/studio/studio.css`。

1. **核心性能止血**
   - **`api::tools()` 静态缓存**：在 `src/api.rs` 使用 `std::sync::OnceLock` 缓存 `raw_tools()` 与 `tools()`，并导出 `pub fn is_known_tool(name: &str) -> bool`（静态集合查表，零分配）；将 `src/observability.rs:255` 与 `src/api.rs:1335,1666` 全部改为调用 `is_known_tool`。
   - **`project_open_summary` 轻量化**：读取 `.md` 时跳过 >512 KiB 超大文件的全量正文扫描（或按文件名/`doc_type` 定向扫描，仅在需要时扫 Mermaid 块），避免开局大 IO。
   - **`runCoreInput` 防挂死**：在 `src/studio/projects.mjs` 为 `runCoreInput` 补齐 `timeout = 30000`（超时 kill 子进程并释放 `running` 槽位）与 `maxBuffer = 32 * 1024 * 1024`。
   - **新增 3 个批量聚合命令**（经 `src/main.rs` + `src/studio/projects.mjs` 接入，消灭 `O(N)` 子进程风暴）：
     - `studio-project-summary`：仅返回 `{ status_data, updated, cover_candidates, dataRoot }`（不读任何 Markdown 正文），供项目列表页 `summary(key)` 调用；
     - `studio-doc-diffs`：一次 Rust 调用返回项目全部文档的 Diff 列表；`review_cart_read` 使用该批量接口，`overview_view.mjs` 复用或监听 `review_cart` 结果，不再各自并发发起 N 次 `studio-doc-diff`；
     - `studio-docs-meta`：一次调用返回全部文档的 `contracts`（规则清单）与 `flows`（Mermaid 清单），供 `verify_view.mjs` 与 `flows_view.mjs` 一步加载。

2. **B 面生命周期、交互缺陷与数据同步修复**
   - **`app.mjs` 统一销毁**：用单一 `activeView` 变量托管 `overviewView` / `discoveryView` / `featuresView` / `flowsView` / `prdView` / `verifyView`，每次 `draw()` / 切页前调用 `activeView?.dispose()`。
   - **`flows_view.mjs` DOM 泄漏修复**：`annotationDialog` 绑定 `dialog.addEventListener('close', () => dialog.remove(), { once: true })`。
   - **`features_view.mjs` 状态同步**：表格原地保存 / 新增故事或功能成功后，同步刷新或更新 `data.docs` 中对应文档内容，确保立即切换「文档」或「概览」看到最新内容。
   - **`overview_view.mjs` Lightbox 打回体验一致化**：点击打回改为弹出与验收页一致的快捷问题标签 + 理由输入，提交后加入评审变更篮，不再写死 `"需要修改"` 直接打回。
   - **变更篮分类语义纠正**：在 `projects.mjs` 与 `review_cart.mjs` 新增 `feature_note`（「功能清单意见」）与 `flow_note`（「业务流程意见」），`features_view.mjs` 与 `flows_view.mjs` 使用对应 `kind`，不再错归入「原型标注」。
   - **统一全站唤醒口令 & 修复画布气泡**：
     - 将 `handoff_bar.mjs` 的 `handoffPrompt(id, summary, options)` 作为唯一口令构造器，统一 `workbench.mjs`、`projects.mjs`（变更篮打包）、`handoff_bar.mjs` 与画布选区派单话术；
     - 修复 `src/canvas/selection-review.mjs`：剪贴板写入失败时明确提示手动复制（绝不谎报“已复制口令”）；点击“加入变更篮”成功后清空输入框并收起气泡；指令列表的“复制指令”按钮复制完整带 `item.id` 的唤醒口令。

3. **L1 术语净度清理 + 自动化静态守卫**
   - 清理面向人（L1/L2）文案中裸露的工具名、路径与技术词：
     - `review_cart.mjs`：`详细 Diff 已写入 ... Prompt Token` → 改为自然业务中文（如“已打包为结构化交接单，复制下方口令发给 AI 即可按清单逐项处理”），文件路径收进 L3 折叠详情；
     - `overview_view.mjs`：`调用 project_adopt_scan 的...` → 改为“5 分钟轻量扫描并建立现状档案”（指令文本框内可保留给 AI 看的工具调用，界面说明文字不裸露）；
     - `workbench.mjs`：去掉 `workbench_requests` / `action=claim` / `run_id=<你的 run id>` 等面向用户的原始字段说明；
     - `verify_view.mjs`：去掉 `context_search 可检索`；`.verify-tech-tag`（`[R01-xxx]`）与 `prd_view.mjs` 中的 `cp.group_id` 默认移入 `title` 悬停提示或 L3 折叠区，不在 L1/L2 主标题旁裸露。
   - **新增 L1 净度回归测试**：在 `tests/project_studio_views.mjs` 中校验首页、概览、变更篮、验收、PRD 默认可见文本（不含 `<details>` 折叠区与只读复制 `<textarea>`）不包含 `project_adopt_scan`、`workbench_requests`、`context_search`、`Prompt Token`、`.pm-studio/handoffs/`、`action=claim` 等内部标识。

4. **离线 `sequenceDiagram` 渲染增强（从 WP0 移入本阶段作为功能增强）**
   - 在 `src/studio/mermaid_lite.mjs` 新增轻量离线 `parseSequenceDiagram` 与 `drawSequence`（支持 `participant`/`actor`、`->>`/`-->>`/`->`/`-->` 消息、`Note` 与基础分组），`parseMermaid` 返回 `kind: 'sequence'`，`renderMermaid` 徽章显示 `时序图` 且节点带 `.actor` 供 `flows_view.mjs` 批注；
   - 纯 Node 单测测 `parseMermaid` + `layoutMermaid`，Chrome 测试测 `renderMermaid` 输出含 `.actor` 的 SVG；完成后恢复 `business-flow.md` 与 `flows_view.mjs` 对时序图的说明。

**WP1 验收与提交**：全量 Rust + Node/Chrome 测试通过，记录优化前后 `studio-data` / 概览加载子进程数对比 → 独立提交 `perf(wp1): 缓存 Schema 与批量聚合 IPC，修复 B 面生命周期泄漏与 L1 净度`。

---

### WP2：MCP / CLI 平衡精简 + “过程自由、结果强校验”协议升级

**修改文件**：`src/api.rs`、`src/observability.rs`、`src/workflow.rs`、`src/delivery.rs`、`src/capabilities.rs`、`.agents/skills/pm-studio/SKILL.md`、`.agents/skills/pm-studio/references/workflow.md`、`.agents/skills/pm-studio/references/hosts.md`、`.agents/skills/pm-studio/scripts/setup.mjs`、`evals/` 及相关测试。

1. **MCP Core 平衡瘦身（11 → 10，目标 ≤ 7,500 B）**
   - 将 `design_generation` 移出 `CORE_TOOL_NAMES`（仍可通过 `tools/call` 直调或 `pm_tool_call` 调用）；
   - `project_open` 在 `compact_schema` 中将 `initialize` 折叠为 `{ "type": "object", "description": "仅首次初始化时填写；已有项目传 null。完整字段可 pm_tool_search(names:[\"project_open\"], include_schema:true)" }`；
   - **严格保护 `doc_edit` / `design_edit` 的核心 enum 与必填提示**，不做激进删减。

2. **Catalog 语义消歧与对称合并（54 → ~35 个标准工具 + 100% 隐藏兼容别名）**
   - 在 `src/api.rs` 建立标准工具与隐藏兼容别名机制（`DEPRECATED_ALIASES`）：
     - **消除双轨冲突**：`design_requests` → 隐藏别名指向 `workbench_requests`（自动补 `kind:"canvas"`）；`impact` → 隐藏别名指向 `change_impact`（给 `change_impact` 补齐 `changed_files` 知识摘要影响模式，零能力损失）；`doc_compile_contract` → 并入 `doc_edit(action:"compile_contract")`，旧名作隐藏别名；`changes_apply` → 并入 `changes_prepare(apply_id: ...)`，旧名作隐藏别名；`experience_apply` → 并入 `experience_commit(mode/apply_id)`，旧名作隐藏别名。
     - **对称轻 CRUD 合并**（严格控制单工具 ≤5 个清晰参数，避免超级多态）：
       - `workbench_todo`（合并 `workbench_todo_create` / `workbench_todo_update`，`action: "create" | "update"`）；
       - `workbench_inbox`（合并 `workbench_message_add` / `workbench_notification_action`，`action: "add" | "read" | "unread" | "archive"`）；
       - `v1_import`（合并 `import_discover` / `import_prepare`，`action: "discover" | "prepare"`）；
       - `workbench_plugin_manage`（合并 `plugins` / `install` / `set_enabled` / `remove`，`action` 仅 4 项、字段极简）+ `workbench_plugin_use`（合并 `tools` / `call` / `skill_read`，`action` 仅 3 项）。
     - **向后兼容铁律**：`tools/call` 与 `pm_tool_call` **100% 受理全部 54 个历史工具名 + 新标准工具名**；`pm_tool_search` 默认只展示 ~35 个标准工具（传 `include_deprecated: true` 才列出旧别名）；`setup.mjs` 同步双口径探活（核对 Core 10 + 紧凑字节 ≤ 7,500 B + 全部标准工具及关键历史别名兼容）。

3. **方法库检索分层权重**
   - 在 `src/capabilities.rs` 标记 ~12 个核心交付方法为 `core` tier（`prototype-plan`、`spec-plan`、`engineering-spec`、`review-spec`、`stories`、`process-flow`、`state-model`、`information-architecture`、`task-orchestration`、`workspace-setup`、`implementation-alignment`、`delivery-risk-review`），`method_search` 同分或近分时优先排序 `core` 方法并在结果附 `tier`，不删任何已有方法。

4. **“过程自由 + 结果强校验”协议与能力升级**
   - 更新 `.agents/skills/pm-studio/SKILL.md` 与 `references/workflow.md`（总字节严格 ≤ 15,000 B）：
     - 显式声明**“过程自由、结果负责”**：不限制 AI 的思考顺序、调研手段或编辑工具（原生文件读写与 `doc_edit`/`design_edit` 均可，唯不可破坏人类锁与受管状态）；
     - 明确 `task_start` / `task_checkpoint` 是**长程跨会话的可选进度账本**，非强制过程打卡；
     - 允许在未建重任务时直接对交付物执行**结果校验闭环**（`artifact_register` + `verify-browser.mjs` + `design_measure` + `artifact_check` + B 面人工签收），并在 `workflow.md` 把该路径作为正式交付的首选快捷闭环；
     - 保持全部结果侧红线不变（不伪造 `human_signoff`、不冒充外部证据、不破锁、不泄机器噪声、浏览器真实实测）。

5. **防能力退化量化对照（写入 `.tmp/v5-0-verify/wp2/report.md`）**
   - 对比 WP2 前后：Core 字节数、Catalog 工具数、0 悬空 `$ref` / 0 枚举损坏、全部 `examples` 反序列化、`pm_tool_search` 15 组典型产品经理意图查询的 Top-3 命中率与冲突率（对比 WP1 基线与 WP2 结果）、全部 54 历史别名兼容单测。

**WP2 验收与提交**：全部回归 + 对照报告达标 → 独立提交 `feat(wp2): 平衡精简 MCP/CLI 工具面并升级过程自由结果强校验协议`。

---

### WP3：巨型文件模块化拆分、变更篮下沉 Rust 与常驻 `studio-worker`

**目标**：按第一章工程规范拆解最重的单体模块，彻底消除 B 面短命子进程开销与无锁侧车风险。**按子批次提交，每批纯重构先保测试全绿**。

1. **WP3a：Rust 巨型模块拆目录（纯内部重构，对外 `pub` 签名零变动）**
   - `src/doc.rs`（3,814 行）→ `src/doc/{mod, parse, contract, features, flows, read, edit, diff, scaffold}.rs`（每文件 ≤ 800 行）；
   - `src/workbench.rs`（3,499 行）→ `src/workbench/{mod, types, home, plugins, todos, notifications, protocol, review_cart, mcp_client, requests}.rs`（每文件 ≤ 800 行）；
   - `src/api.rs`（1,717 行）→ `src/api/{mod, types, schema, catalog, examples, dispatch, summary}.rs`（每文件 ≤ 600 行）；
   - 顺势将 `review-cart` 的持久化读写与交接单打包逻辑从 `src/studio/projects.mjs` 迁入 `src/workbench/review_cart.rs`（加 PID 文件锁 + 原子写 + 统一推进基线）。

2. **WP3b：Studio 前后端硬隔离与大视图/样式拆分**
   - 将 `src/studio/plugin_host.mjs` 拆为纯浏览器的 `src/studio/plugin_frame.mjs` 与纯 Node 的 `src/studio/canvas_host.mjs`（`server.mjs` 不再向浏览器下发含 `node:child_process` 的文件）；
   - 将 `src/studio/prd_view.mjs`（1,540 行）与 `src/studio/verify_view.mjs`（1,287 行）按 `model / actions / view` 拆分为 ≤ 700 行的模块；
   - 将 `src/studio/studio.css`（2,935 行）按 `tokens / shell / workbench / prd / verify / views` 拆分（保持单请求合并或静态路由加载，零闪烁、零样式回归）；
   - 同步更新 `build.rs` 与 `src/studio/server.mjs` 的资产清单，确保随包编译与 `studio-assets` 完整无缺。

3. **WP3c：Studio ↔ Rust 常驻 `studio-worker` IPC**
   - 在 `src/main.rs` 新增内部子命令 `pm-studio studio-worker`（stdio 行分隔 JSON-RPC 2.0，复用线程池与 `OnceLock` 缓存，单进程承接原 14 个 `studio-*` / `doc-edit-ui` / `workbench-*` 请求；旧 CLI 子命令保留兼容）；
   - 在 `src/studio/projects.mjs` 的 `core_client` 中改由 1 个常驻 `studio-worker` 处理请求（带每请求超时、队列隔离、子进程异常退出自动重建、关闭工作台时优雅退出）；
   - 实测记录打开项目、切 Tab、保存 PRD、刷变更篮的响应耗时对比。

**WP3 验收与提交**：每子批独立回归并提交（`refactor(wp3a/3b/3c): ...`）。

---

### WP4：工程守卫上线、标杆样例升级与收尾验证

1. **工程规范落地与自动化守卫**：
   - 将第一章的“四层单向依赖、Runtime 硬隔离、文件体量红线与棘轮白名单、三方契约联动、L1 净度”精炼写入 `AGENTS.md`；
   - 新增校验脚本 `scripts/check_architecture_guard.mjs`（校验：新建文件不超硬上限、白名单超标文件不净增长、浏览器下发资产禁止引用 `node:*`、L1 禁用词净度）并纳入开发验证清单；
   - 运行同基线 RQG `audit` 与 `verify --profile quality-guard-profile`，确保静态 Critical / Error / Warning 均为 0。
2. **标杆示例与文档同步**：
   - 更新 `ROADMAP.md`、`README.md`、`README.en.md`、`docs/implementation.md` 记录 5.0 架构规范、工具面精简与性能数据；
   - 在 `docs/` 或 `AGENTS.md` 中明确标注根目录 V1 历史资产（`skills/`、`hooks/post_generation.py`、`修改说明.md`）的只读迁移基线状态与退役条件（不破坏旧 Python 回归测试）。
3. **最终全量验收**：
   - `cargo fmt --check && cargo check --locked && cargo clippy --locked --all-targets -- -D warnings`
   - `cargo test --locked -- --test-threads=1`
   - `node scripts/check_architecture_guard.mjs`
   - `node evals/check-method-search.mjs`
   - Python 回归 + 全部 Node/Chrome 浏览器测试（含 1440×900 与 390×844 截图核验）
   - 若本机存在运行中的 `pm-studio studio` 实例，按单实例规则同端口原地重启并确认新版本生效。

---

## 三、阶段交付回执契约（执行 Agent 提交给架构审查者的必需材料）

每完成一个阶段（Phase 0 / WP0 / WP1 / WP2 / WP3a-c / WP4），执行 Agent **必须**按以下模板输出回执（禁止省略或口头宣称“全部通过”）：

```markdown
### 阶段回执：<Phase 0 / WPx>
- **Git Commit**：`<commit hash>` + `<commit subject>`（`git status --short` 是否为空）
- **改动清单与体量**：新增/修改/拆分的路径及关键文件行数变化
- **核心指标**：（如 Schema 字节数、子进程调用次数、关键响应耗时、工具数变化）
- **实测命令与原始结果**：逐条列出实际执行的命令、退出码、通过/失败用例数
- **未覆盖项与风险说明**：任何因环境受限跳过或新发现的问题
- **证据路径**：`.tmp/v5-0-verify/<wp>/...`
```
