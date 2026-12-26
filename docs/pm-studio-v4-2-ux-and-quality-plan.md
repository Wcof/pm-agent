# PM Studio 4.2 整改实施方案：人机分层、原型净化、真实调研与人工验收闭环

- **目标版本**：`4.2.0`（基于 `4.1.0` 全绿基线演进）
- **基线参照**：
  - `cargo test --locked`：105 passed / 0 failed
  - Node/Chrome 三套件：60 passed / 0 failed（`workbench.mjs` 7 + `project_studio.mjs` 18 + `canvas.mjs` 35）
- **编写目的**：本方案将实测 `/Users/ldh/Downloads/project/demo`（4.1.0）暴露出的 **17 项真实问题**（用户直报 5 项 + 首次深查 4 项 + 截图/日志深挖 8 项）拆解为 **WP0 → WP7** 可执行工程契约，供研发工程师按序落地，并在交付后由 Review 逐项核验。

---

## 一、17 项问题与 WP 映射总表（100% 覆盖追踪）

| 编号 | 来源 | 问题描述 | 承接 WP | 核心验收标志 |
|---|---|---|---|---|
| P01 | 用户 #1 | 原型页面里直接画了「流程演示条」「来源标识」「评审关注」等非产品内容 | WP4 / WP2 | `design_measure` 拦截；规范明确演示脚本归 PRD |
| P02 | 用户 #2 | 单 PRD 需按「公共章节 + 分页章节」组织，阅读时缺页面定位悬浮窗，缺「人看 / AI 看」双视图 | WP2 | PRD 双视图切换 + 当前章节画板联动悬浮卡 |
| P03 | 用户 #3 | 调研页《外部实证观察》和《模型先验推断》两栏为空；AI 未做外部检索、拿本地文件充数并自审 `accepted` | WP3 | `confidenceOf()` 修复 + Rust 防自审/防冒充门禁 |
| P04 | 用户 #4 | 顶栏「任务」Tab 暴露内部状态机看不懂，未区分给人看 vs 给引擎/AI 看 | WP1 | 主导航收敛为 `调研 / 文档 / 原型 / 验收`，`任务/诊断` 收入右上角引擎入口 |
| P05 | 用户 #5 | 验收页只有「待你复核」提示，缺少人怎么验、验什么、怎么签收/打回交付的闭环 | WP5 | 独立 `human_signoff` 签收存储 + 逐项通过/打回自动派单 + 交付总签收 |
| P06 | 隐藏 #1 | 视觉自评 24 条套同一模板，且同页多状态复用同一张默认截图 | WP4 | Rust `DUPLICATE_STATE_SCREENSHOTS` + `BOILERPLATE_VISUAL_REVIEW` |
| P07 | 隐藏 #2 | `[Rxx]` 规则锚点事后硬堆在 PRD 文末附录，脱离业务章节 | WP2 | 协议禁止文末堆积，要求就近嵌在业务/页面章节 |
| P08 | 隐藏 #3 | 规则编号错序（R04 在 R02 前）且与 FR-xx 平行无映射 | WP2 | `spec-plan` 与 `workflow.md` 强制规则与 FR 映射及有序锚点 |
| P09 | 隐藏 #4 | `verify_view.mjs` 计算失败数遍历全部 `artifacts`，导致跨产物错算 | WP5 | 失败数仅统计当前规则所属 `artifact` |
| P10 | 审计 #1 | `elements.mjs` 的 `markdown()` 不渲染 Mermaid、有序列表、引用块、链接、嵌套列表 | WP2 | 离线 `mermaid_lite.mjs` SVG 渲染 + 完整安全 Markdown |
| P11 | 审计 #2 | 工作台所有派单提交后静默悬空，用户不知道如何唤醒外部宿主认领 | WP1 | 统一派单唤醒条（含 request_id + 一键复制宿主指令） |
| P12 | 审计 #3 | 验收矩阵「查看原型」不区分规则对应页面，永远跳第一页 | WP5 | 按规则关联的 page/case 精准跳转到对应画板 |
| P13 | 审计 #4 | 原型把子页平铺成一级菜单、满屏「示例/占位」文案、跨页头像字变幻、留白逼近 45% | WP4 | `measure.mjs` 新增 3 项设计警告 + `EMPTY_VIEWPORT_RATIO` 收紧至 35% |
| P14 | 审计 #5 | 增量修复拆成 7 页后，PRD 正文仍残存“单文件 HTML”过时断言 | WP2 | 增量修复协议要求同步刷新 PRD 过时形态描述 |
| P15 | 审计 #6 | `verify-browser.mjs` 强迫把输出建在原型源码目录里，导致 50 个 `.check-*` 垃圾目录污染原型 | WP6 | 证据输出移至 `pm/artifacts/.evidence/<artifact-id>/` 并支持自动清理 |
| P16 | 审计 #7 | AI 单次 demo 报错 65 次（`INVALID_EVIDENCE` 16 次），手拼验证 JSON 摩擦过高 | WP6 | `verify-browser.mjs --all` 一键汇聚 + Rust 自解释字段级报错 |
| P17 | 审计 #8 | 截图墙长路径被裁切；调研底部清单显示 `decision · accepted` 英文枚举 | WP3 / WP5 | 截图墙显示友好名/标题；调研清单全中文化 |

---

## 二、不可违背的工程红线（Hard Guardrails）

1. **零新增外部依赖**：`Cargo.toml` / `Cargo.lock` 不得引入任何新 crate，必须通过 `cargo build --locked` / `cargo test --locked`；前端 Studio（含 Mermaid 渲染）必须 **100% 本地离线运行，严禁加载任何外网 CDN 脚本或字体**。
2. **向后兼容既有项目**：不破坏 `ArtifactManifest` `schema_version: 3`（带 `#[serde(deny_unknown_fields)]`）；历史 `pm/` 数据、旧 manifest、旧 PRD 仍可只读打开，不强制破坏性迁移。
3. **人/AI 权限边界不可混淆**：
   - AI 不得通过任何 MCP 工具伪造人工签收（`human_signoff`）或自审 `model_inference` 为 `accepted`；
   - `studio-artifact-signoff` 与 `studio-record-decide` 一样，仅作为 Studio 本地 UI 专用 CLI 子命令，不注册为 MCP 工具。
4. **M7 / M4 边界不变**：画布操作、派单创建、查看反馈不得篡改 M4 机器验证状态；人工签收独立保存并与 `artifact_digest` 绑定，产物一旦变更，旧人工签收自动标记 `stale`。
5. **安全基线**：前端 Markdown / Mermaid 渲染全部通过 DOM API（`createElement` / `createElementNS` / `textContent`）构造，**严禁 `innerHTML` 拼接用户/文档文本**；链接协议仅允许 `https:`、`http:`、`#` 锚点，拒绝 `javascript:` / `data:`。
6. **单 Cargo Target & 单例工作台**：复用仓库唯一 `target/` 目录；验证期间复用全系统单例 `pm-studio studio`，不遗留孤儿进程。
7. **如实报告**：若本机 RQG 因既有 Python 环境问题（3.9 缺 `tomllib` / 3.11 `mappingproxy`）无法跑通，须如实保存日志并说明，严禁伪造通过。

---

## 三、分阶段实施清单（请严格按 WP0 → WP7 顺序执行）

### WP0 — 基线核验与变更范围锁定

1. 在动手修改前，记录当前基线：
   - `cargo test --locked`（应为 105 passed）
   - `node --test tests/workbench.mjs tests/project_studio.mjs tests/canvas.mjs`（应为 60 passed）
2. 明确本轮不涉及修改的模块：不重构画布双交互事务（M7）、不改变单例锁协议（v4.1 WP1 已稳固）、不新增外部 MCP 协议版本。

---

### WP1 — 人看 vs AI 看分层：项目导航收敛 + 引擎入口退场 + 派单唤醒闭环

#### 1.1 主导航只保留 4 个人类业务 Tab，引擎态「任务」退居次级入口
- **修改文件**：
  - [src/workbench.rs](file:///Users/ldh/Downloads/project/PMStudio/src/workbench.rs)（约 L1166–L1188）
  - [src/studio/slots.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/slots.mjs)
  - [src/studio/app.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/app.mjs)
  - [src/studio/studio.css](file:///Users/ldh/Downloads/project/PMStudio/src/studio/studio.css)
- **具体契约**：
  1. 在 `src/workbench.rs` 中将内置插件视图插槽调整为：
     - `pm-discovery`：`slot: "project-tab"`, `order: 10`, `title: "调研"`
     - `pm-documents`：`slot: "project-tab"`, `order: 20`, `title: "文档"`
     - `pm-prototypes`：`slot: "project-tab"`, `order: 30`, `title: "原型"`
     - `pm-verify`：`slot: "project-tab"`, `order: 40`, `title: "验收"`
     - `pm-tasks`：`slot: "project-engine"`, `order: 90`, `title: "引擎任务"`（**保留**其 `tasks / notifications / metrics` 能力不变，工作台首页的「Agent 任务」与通知卡片完全不受影响！）
  2. 在 `src/studio/slots.mjs` 中：
     - 更新 `FALLBACK_PROJECT_TABS` 为 `['调研', '文档', '原型', '验收']`（`discovery` / `docs` / `designs` / `verify`）。
     - 导出 `engineViews(plugins)` 读取 `slot === 'project-engine'` 的视图。
  3. 在 `src/studio/app.mjs` 中：
     - 打开项目且 URL 未指定子页时，默认落点改为 `docs`（若项目尚无文档，则落到 `discovery`）。
     - 顶栏 `.primary-nav` 仅渲染 `projectTabs`（4 个业务 Tab + 第三方 `project-tab` 插件）。
     - 在项目顶栏右侧放置低调的辅助入口按钮「**引擎 / 调试**」（带角标显示进行中或待处理的 Agent 任务数，如 `引擎 · 1`），点击进入 `#project/<key>/tasks`（即原任务状态机与运行诊断页），并保留 `#project/<key>/task/<id>` 与 `#project/<key>/events/<id>` 路由完全兼容（工作台首页点击「打开任务」仍直接打开对应任务详情）。
     - 在「引擎 / 调试」页面顶部加一行柔和说明条：「本页展示 PM Studio 编排状态机与 Agent 运行诊断，主要面向 AI 宿主与排错」。

#### 1.2 统一「派单唤醒宿主」闭环组件
- **新增文件**：`src/studio/handoff_bar.mjs`
- **接入点**：
  - [src/studio/prd_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/prd_view.mjs)（`⌘I` 章节派单提交成功后）
  - [src/studio/discovery_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/discovery_view.mjs)（点击「派单向外补研」成功后）
  - [src/studio/verify_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/verify_view.mjs)（点击「打回修改」或「一键发起修复派单」成功后）
  - [src/studio/workbench.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/workbench.mjs)（首页自然语言派单条提交成功后）
- **具体契约**：
  1. 提交 `workbench_requests`（`action: "create"`）成功后，从返回体取出 `request.id`（兼容返回结构 `res?.request?.id || res?.id`）。
  2. `handoff_bar.mjs` 渲染可关闭的浮条（class `handoff-wake-bar`）：
     - 清晰告知：「已写入待认领派单 `#<id>`。PM Studio 不内置大模型，请复制下方指令发送给你的 AI 宿主（DSH / Claude Code / Codex）即可开始执行：」
     - 自动生成一段简洁、精准的中文唤醒提示词（例如：`请调用 pm-studio 的 workbench_requests 工具认领并处理派单 <id>（目标：<target_summary>），完成后回写结果。`）。
     - 提供「**一键复制唤醒指令**」按钮（调用 `navigator.clipboard.writeText`，不可用时降级选中只读文本框提示 `⌘C`）及复制成功反馈「已复制，粘贴到宿主即可执行」。

---

### WP2 — 单 PRD 深度升级：完整 Markdown + 离线 Mermaid + 页面联动悬浮卡 + 双视图

#### 2.1 升级 `elements.mjs` Markdown 渲染 + 新增离线 `mermaid_lite.mjs`
- **修改/新增文件**：
  - [src/studio/elements.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/elements.mjs)
  - 新增 `src/studio/mermaid_lite.mjs`
  - [src/studio/studio.css](file:///Users/ldh/Downloads/project/PMStudio/src/studio/studio.css)
- **具体契约**：
  1. `elements.mjs` 的 `markdown(body)` 扩展支持（全 DOM API 构造，零 `innerHTML`）：
     - 有序列表 `1. xxx` → `<ol><li>`
     - 2 空格/4 空格缩进子列表（嵌套 `<ul>` / `<ol>`，至少支持 2 层）
     - 引用块 `> xxx` → `<blockquote>`（连续多行合并）
     - 分隔线 `---` / `***` → `<hr>`
     - 行内语法：`code`、`**bold**`、`*italic*`、`~~del~~`、安全链接 `[label](url)`（仅允许 `https://`、`http://`、`#`，带 `target="_blank" rel="noopener noreferrer"`，非法协议降级纯文本）
     - 代码块保留语言标识（```` ```mermaid ````、`json` 等）：当语言为 `mermaid` 时，调用 `renderMermaid(code)` 渲染交互式卡片。
  2. `src/studio/mermaid_lite.mjs`（零外部依赖、纯客户端 SVG）：
     - 支持两类 PRD 高频图：
       - **流程图**（`flowchart TD/LR/TB/RL` / `graph TD/LR`）：解析节点形状（`[方框]`、`(圆角)`、`{菱形判断}`、`([起止])`）、带标签有向边（`-->`、`-.-`、`-->|标签|`、`-- 标签 -->`）、以及 `subgraph ... end` 分组框。
       - **状态机图**（`stateDiagram` / `stateDiagram-v2`）：解析 `[*]` 起点/终点圆点、状态名与 `A --> B : 迁移条件`。
     - 采用确定性拓扑分层布局（BFS/DAG 分层 + 网格防重叠，横向或纵向），生成带箭头 `<marker>`、圆角矩形/菱形 `<svg>`，支持横向滚动与清晰中文标签自动换行。
     - 每张图顶部带小栏：「流程图 / 状态机」标签 + 「**查看源码 / 返回图形**」切换按钮；若解析不到任何有效边或遇到不支持的图类型（如 `gantt`），自动优雅降级展示格式化 `<pre>` 源码并标注「未支持的 Mermaid 图类型，已显示源码」，绝不抛未捕获异常。

#### 2.2 PRD 顶栏双视图切换：「阅读视图（给人看）」 / 「AI 契约视图（给 Agent/研发）」
- **修改文件**：[src/studio/prd_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/prd_view.mjs)、[src/studio/studio.css](file:///Users/ldh/Downloads/project/PMStudio/src/studio/studio.css)
- **具体契约**：
  1. 在 `.prd-toolbar` 中加入分段切换器 `.prd-mode-switch`：
     - `阅读视图`（默认选中，`aria-pressed="true"`，`data-mode="human"`）
     - `AI 契约视图`（`data-mode="ai"`）
  2. **阅读视图（`human`）行为**：
     - 章节标题剥离 `[Rxx-xxx]` 锚点原文，仅在章节角落以柔和圆角徽章展示业务状态（`已定` / `假设` / `待定`）；
     - 若章节为规则区块（正文含 `- **status**:` / `- **source_refs**:` / `- **decision**:` 等结构化字段），自动将其渲染为清爽的**人类可读业务规则卡片**（突出「业务决定」「适用角色」「前提」「结果」「异常兜底」），隐藏内部 `source_refs` 原始 ID 串（保留可展开的小字「来源引用」）；
     - 保留 0-Token 双击编辑、表格改值、锁定、`⌘I` 派单、AI 审阅浮条等全部既有能力不受影响。
  3. **AI 契约视图（`ai`）行为**：
     - 顶部展示本 PRD 的机器契约元信息条：`path`、`file_digest`、`rule_contract` 路径、已提取规则数、已锁定章节数；
     - 每个章节头部显式展示机器 `anchor`（等宽字体 `#[anchor]`）、`level`、`effective_locked`、`rule_status`、`source_refs` 列表；
     - 在主区顶部提供可折叠的「**编译规则契约 JSON 预览**」（调用既有 `doc_read mode="contract"` 渲染格式化 JSON，带一键复制按钮），便于研发或外部 AI Skill 直接检查/消费。

#### 2.3 PRD × 原型「当前页面联动悬浮卡」
- **修改文件**：[src/studio/prd_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/prd_view.mjs)、[src/studio/studio.css](file:///Users/ldh/Downloads/project/PMStudio/src/studio/studio.css)
- **具体契约**：
  1. 章节 → 画板解析函数 `resolveBoardForSection(section, data)`（纯函数，易于单测）：
     - **优先级 1（显式绑定）**：匹配章节正文或标题注释中的 `<!-- pm:board=xxx.html -->` 或 `board: xxx.html`；
     - **优先级 2（页面名/文件名匹配）**：在 `data.designs` 全部画板中，比对 `board.file`（去 `.html`）、`board.id`、`board.title`（按关键字分段如 `地图视图`、`驾驶舱`、`任务列表`、`现场端`、`结束返航`、`新建`、`任务详情`）与章节标题的重叠度，命中唯一最高分则绑定该画板；
     - **优先级 3（规则反查）**：若章节是 `[Rxx]` 规则，通过 `data.artifacts` 里对应规则的 `verification_cases` 所涉 `page` 映射画板；
     - 未命中任何特定页面时，判定为「**公共章节**」。
  2. **悬浮卡 UI（`.prd-page-float`）**：
     - 固定在右侧 sticky 栏顶部（位于 `本页目录` 上方，保证不遮挡正文阅读；移动端/窄屏自动收起为右下角可展开胶囊）。
     - 使用 `IntersectionObserver` 监听 `.prd-section` 滚动进入视口（同时点击右侧目录时立刻同步更新当前章节）。
     - **命中具体页面时**：展示画板标题、分组、文件名、对应实拍截图缩略图（若 `data.artifacts` 有该页 `/shot/<key>/<hash>` 则直接显示，无则显示「去画布查看」占位卡片），并提供两个动作按钮：
       - 「**打开该画板**」→ 调用 `options.go('designs', design.dir, board.id)` 直接跳到画布并定位该画板；
       - 「**浮窗预览**」→ 打开 `<dialog class="prd-board-preview-dialog">` 轻量预览该画板截图/详情（不离开 PRD 阅读位置）。
     - **公共章节时**：展示「公共章节 · 关联全部 N 个画板」及紧凑的画板快捷 chip 列表，点击任意 chip 可跳转对应画板。

#### 2.4 规范单 PRD 结构、锚点内嵌与增量更新同步（Skill 协议）
- **修改文件**：
  - [.agents/skills/pm-studio/references/workflow.md](file:///Users/ldh/Downloads/project/PMStudio/.agents/skills/pm-studio/references/workflow.md)
  - [.agents/skills/pm-studio/methods/spec-plan/method.md](file:///Users/ldh/Downloads/project/PMStudio/.agents/skills/pm-studio/methods/spec-plan/method.md)（如存在，以实际路径为准）
- **硬要求写入协议**：
  1. 单份 PRD 推荐结构：`公共章节（背景/目标/术语/主流程与状态机 Mermaid/数据与接口契约）` + `分页说明章节（每页首行附 <!-- pm:board=<file>.html --> 显式绑定）` + `演练与演示脚本章节（分步演示操作移入 PRD，严禁画在原型页面内）`。
  2. `[Rxx]` 业务规则锚点必须就近嵌在对应的业务需求/页面交互章节内并按编号有序排列，同时注明对应的 `FR-xx` 映射；**禁止**事后批量追加到文末当孤立附录。
  3. 增量修复时（如单页拆多页），必须同步刷新 PRD 中描述产物形态的过时语句，禁止出现“正文写单文件 HTML、实际已拆 7 页”的自相矛盾。

---

### WP3 — 调研看板三栏修正 + 外部实证与模型先验真实性门禁

#### 3.1 修复 `discovery_view.mjs` 三栏归类 Bug 与英文枚举
- **修改文件**：[src/studio/discovery_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/discovery_view.mjs)
- **具体契约**：
  1. 重写 `confidenceOf(record)`（**先按来源类型分栏，再按状态标徽章**）：
     ```js
     function confidenceOf(record) {
       const kind = record.source?.kind;
       if (kind === 'external_observation') return 'external';
       if (kind === 'model_inference') return 'inference';
       if (
         ['user_statement', 'project_document', 'implementation_evidence'].includes(kind) ||
         record.kind === 'decision' ||
         record.status === 'accepted'
       ) {
         return 'confirmed';
       }
       return 'other';
     }
     ```
  2. 卡片状态徽章按真实状态 + 来源组合展示：
     - 在「外部实证观察」栏：若 `record.source?.access_status === 'unavailable'`，显示琥珀色 `离线 / 未获取到`；否则按 `accepted`/`proposed` 显示 `外部实证 · 已引用` / `外部实证 · 待复核`。若 `locator` 以 `http://` 或 `https://` 开头，渲染为可点击外链。
     - 在「模型先验推断」栏：`proposed` 显示琥珀色 `待你确认` 并提供「确认采纳为事实」「标记驳回 / 替代」按钮；`accepted` 显示绿色 `你已确认采纳`；`superseded` 显示灰色 `已驳回 / 替代`。
     - 底部「已拍板决策与来源清单」第 189 行改为 `[label(record.kind), label(record.status)].join(' · ')`（导入 `label` from `./elements.mjs`），彻底消灭 `decision · accepted`、`source · accepted` 英文枚举。

#### 3.2 Rust 后端防自审与防冒充门禁
- **修改文件**：[src/memory.rs](file:///Users/ldh/Downloads/project/PMStudio/src/memory.rs)
- **具体契约**：
  1. 在 `record_upsert` 的校验逻辑中新增两条硬门禁（只拦截 AI/通用写入路径 `record_upsert`；Studio UI 专用 `record_decide` 仍允许人工将 `model_inference` 改为 `accepted`）：
     - **禁止 AI 自审 `model_inference` 为 `accepted`**：
       当 `record.source.as_ref().is_some_and(|s| s.kind == SourceKind::ModelInference)` 且 `record.status == RecordStatus::Accepted` 时（除非是修改已存在且原本就为 `Accepted` 的同一记录且正文未改），返回错误：
       - code: `INFERENCE_REQUIRES_HUMAN_APPROVAL`
       - detail: `&record.id`
       - action: `"模型先验推断写入时必须为 proposed，等待用户在工作台确认采纳，或基于用户明确原话另建已采纳决定"`
     - **禁止拿本机文件/会话提示词冒充 `external_observation`**：
       当 `record.source.as_ref().is_some_and(|s| s.kind == SourceKind::ExternalObservation && s.access_status == AccessStatus::Obtained)` 时，检查 `s.locator.trim()`：
       - 若以本机绝对路径开头（`/`、`~/`、Windows 盘符 `^[A-Za-z]:\\`）或含明显的会话自述词（`用户会话`、`提示词`、`本会话`），返回错误：
       - code: `INVALID_EXTERNAL_LOCATOR`
       - detail: `format!("{}: {}", record.id, s.locator)`
       - action: `"本地仓库资料请使用 project_document，用户原话请使用 user_statement；external_observation 须记录真实外部 URL、公开标准或竞品来源，无外网时请将 access_status 设为 unavailable"`
  2. **同步检查既有单测**：检索 `tests/` 中是否有构造 `ModelInference + Accepted` 或本机路径 `ExternalObservation + Obtained` 的测试夹具，若属于旧测试随意填值则按新契约修正夹具，并补写专门的拦截单测。

#### 3.3 调研协议明确「主次并重 + 外部必检」原则
- **修改文件**：[.agents/skills/pm-studio/references/workflow.md](file:///Users/ldh/Downloads/project/PMStudio/.agents/skills/pm-studio/references/workflow.md)
- **写入规则**：
  - 模型自主判断与外部检索的主次关系：**模型能够依据领域经验判断的，以模型判断为主、外部检索为佐证；模型无法确定或涉及行业标准/竞品最佳实践的，以外部实证为准**。
  - 新需求或重要视觉/流程重构任务，必须至少执行 1 轮真实外部检索并落盘 `external_observation`（附真实 URL/公开文档出处与采集时间）；若宿主无联网能力，必须显式写入 `external_observation`（`access_status: "unavailable"`，说明离线限制），**绝不得留空假装不需要或拿本机文件冒充外部观察**。

---

### WP4 — 原型净化、真实感检查与视觉自评反作弊硬门禁

#### 4.1 扩展 `src/canvas/measure.mjs` 设计体检警告
- **修改文件**：[src/canvas/measure.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/canvas/measure.mjs)
- **具体契约**：
  1. **扩展 `DEBUG_ANNOTATION_LEAK`**：
     - 可见文本关键词列表扩充为：
       `['对应 FR-', '对应FR-', '数据来源：mock', '数据来源: mock', '本原型不引用任何外部图片', '待确认：', '待确认:', '流程演示', '来源标识：', '来源标识:', '评审关注：', '评审关注:', '评审原型', '规则基线：', '规则基线:', '示例读数', '仅作占位演示', '当前会话内示例', '本页状态、进度与信号均为示例', 'P1 预留']`
     - 同时检查 DOM 选择器：若页面存在 `.flow-bar`、`.review-strip`、`[data-trace-ref="flow-demo"]`，同样计入 `DEBUG_ANNOTATION_LEAK` 并在 `matches` 中标出命中选择器。
  2. **新增 `DEMO_COPY_DENSITY`**：
     - 统计 `document.body.innerText` 中正则 `/(示例数据|（示例）|\(示例\)|占位演示|假定方案|mock)/gi` 命中次数；若单页 `>= 3` 次，输出 `code: 'DEMO_COPY_DENSITY'`、`count` 和样例片段，防止满屏“示例/占位”出戏文案。
  3. **新增 `SUBPAGE_IN_PRIMARY_NAV`**：
     - 检查左侧主导航（`aside nav a, .sidebar nav a`）的链接文本；若一级导航里同时包含明显属于子流程/动作页的词（如以 `新建`、`创建`、`编辑` 开头，或以 `详情` 结尾），发出 `code: 'SUBPAGE_IN_PRIMARY_NAV'` 并列出违规菜单项（提示：新建/详情/操作子页应由列表按钮或行点击进入，不应与一级模块平铺在左侧主导航）。
  4. **收紧 `EMPTY_VIEWPORT_RATIO`**：
     - 阈值从 `0.45` 收紧到 `0.35`（在 1920×1080 标准视口下，底部空屏超过 35% 即报警）。
  5. **跨页全局 Chrome 一致性检查**（在 `verify-browser.mjs` 跑多页 `layout` 检查时附带输出，或在 `design_measure` 支持多页比对）：
     - 比对同目录所有页面的顶部 `.avatar` 文本及品牌名（`.brand` / `header h1`）；若同一系统切换页面时用户头像文字发生跳变（如「调」「安」「图」「现」），输出 `INCONSISTENT_GLOBAL_CHROME` 警告。

#### 4.2 加固 `src/delivery/verification.rs` 视觉自评反作弊门禁
- **修改文件**：[src/delivery/verification.rs](file:///Users/ldh/Downloads/project/PMStudio/src/delivery/verification.rs)（L829–L898 附近）
- **具体契约**：
  1. **`DUPLICATE_STATE_SCREENSHOTS`（禁止同页多状态复用同一张截图）**：
     - 在 `report.check == "visual"` 校验中，按 `(row.page, row.viewport)` 分组收集 `(row.state, row.screenshot, sha256(bytes))`。
     - 若某个 `(page, viewport)` 声明了 **≥ 2 个不同状态**，且所有状态指向同一截图路径 **或** 所有截图文件 SHA-256 完全相同（去重后只有 1 个哈希），返回错误：
       - code: `DUPLICATE_STATE_SCREENSHOTS`
       - detail: `format!("页面 {} ({}) 的 {} 个状态全部复用同一张截图", page, viewport, state_count)`
       - action: `"为同一页面的不同状态先执行实际交互切换再分别截图，或只登记确实有独立视觉呈现的状态"`
  2. **`BOILERPLATE_VISUAL_REVIEW`（禁止模板复读机式视觉自评）**：
     - 当一份 `visual` 报告包含 **≥ 3 条** `visual_reviews` 时，对每条 `row.observation` 做归一化（去除其中的 `row.page`、`row.state`、`row.viewport` 及标点空白后取核心文本）。
     - 若去重后的唯一观察模板数 `== 1`（所有条目一字不差套同一句模板）或超过 80% 条目归一化后完全相同，返回错误：
       - code: `BOILERPLATE_VISUAL_REVIEW`
       - detail: `"visual_reviews 逐页观察文案高度模板化重复"`
       - action: `"请针对每个页面/状态的实际截图写出具体的视觉布局、信息密度、组件对齐与可读性观察，不得复制套话"`

#### 4.3 更新设计规范与反模式清单
- **修改文件**：
  - [.agents/skills/pm-studio/references/design-reuse.md](file:///Users/ldh/Downloads/project/PMStudio/.agents/skills/pm-studio/references/design-reuse.md)
  - [.agents/skills/pm-studio/references/canvas.md](file:///Users/ldh/Downloads/project/PMStudio/.agents/skills/pm-studio/references/canvas.md)
  - [.agents/skills/pm-studio/methods/prototype-plan/references/design-style.md](file:///Users/ldh/Downloads/project/PMStudio/.agents/skills/pm-studio/methods/prototype-plan/references/design-style.md)
  - [.agents/skills/pm-studio/methods/prototype-plan/references/visual-review.md](file:///Users/ldh/Downloads/project/PMStudio/.agents/skills/pm-studio/methods/prototype-plan/references/visual-review.md)
- **核心补充条款**：
  - **严格禁止在原型内绘制演示控制台**：禁止 `.flow-bar`、12 步演示条、`.review-strip`、`来源标识`、`评审关注`、`FR-xx` 外显标签；演示脚本统一写入 PRD。
  - **高保真内容密度**：列表至少 5–8 条真实感业务数据（禁止只放 2 行或全 `--`）；地图/监控页须具坐标网格、图层图例、工具条与状态面板，禁止两个空白虚线框；全站同一用户头像/导航框架必须跨页一致；新建/详情子页不得塞进左侧一级导航。

---

### WP5 — 人工验收闭环（Human Sign-off）+ 验收矩阵缺陷修复

#### 5.1 后端独立 `human_signoff` 存储与 Studio 专用签收命令
- **新增/修改文件**：
  - 新增 `src/delivery/signoff.rs`（并在 `src/delivery.rs` 导出 `pub mod signoff;`）
  - [src/main.rs](file:///Users/ldh/Downloads/project/PMStudio/src/main.rs)（新增 `studio-artifact-signoff` CLI 子命令，与 `studio-record-decide` 同级，**不暴露为 MCP 工具**）
  - [src/studio.rs](file:///Users/ldh/Downloads/project/PMStudio/src/studio.rs)（在 `artifact()` 返回中附加 `human_signoff` 及每个签收项的 `stale` 判定）
  - [src/studio/projects.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/projects.mjs)（新增白名单方法 `artifact_signoff`）
- **数据模型与落盘契约**：
  - 落盘路径：`pm/signoffs/<artifact_id>.json`（通过 `Workspace::open` 在写锁下原子写入，校验 `validate_id(artifact_id)`）。
  - 请求入参 `SignoffInput`：
    ```json
    {
      "artifact_id": "proto-work-watch",
      "scope": "artifact | check:visual | check:business_review | rule:R01-new-task-scene",
      "decision": "approved | rejected",
      "comment": "人写的验收意见（打回时必填）",
      "request_id": "可选，打回联动生成的派单 ID"
    }
    ```
  - 写入时自动读取当前 `pm/manifests/<artifact_id>.json` 的 `artifact_digest` 与 `verification_digest` 绑定存储；`scope == "artifact"` 时更新 `overall` 总签收，其他 `scope` 按 `scope` upsert 进 `items`（保留历史时间线或覆盖同 `scope` 最新决定并在 `history` 留痕）。
  - 读取时（`src/studio.rs`）：比对 `signoff.artifact_digest == manifest.artifact_digest`；不相等时返回 `stale: true`（前端显示「产物已变更，旧签收已失效，请重新复核」），**确保修改后不会假绿**。
  - 若 `decision == "rejected"` 且 `comment` 为空，返回 `INVALID_INPUT`（要求写明打回原因）。

#### 5.2 重构 `src/studio/verify_view.mjs` 实现完整人工验收交付闭环 + 修 3 个既有 Bug
- **修改文件**：[src/studio/verify_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/verify_view.mjs)、[src/studio/studio.css](file:///Users/ldh/Downloads/project/PMStudio/src/studio/studio.css)
- **具体契约**：
  1. **顶部「交付验收进度条与人工总签收卡」**（`.verify-signoff-banner`）：
     - 展示 3 步闭环状态：
       1. `机器实测`：显示通过/失败汇总（由 Studio 机器执行器产出，不可由人手改）；
       2. `人工复核`：显示「待复核 X 项 · 已通过 Y 项 · 已打回 Z 项」（统计所有 `ai_self_review` 报告 + 全部业务规则）；
       3. `交付签收`：显示当前产物总签收状态（`待人工签收` / `有打回待修改` / `已过期需重验` / `人工已验收 · 可交付`）。
     - 提供两个交付动作按钮：
       - 「**确认整包验收通过（可交付）**」：存在未处理机器失败或存在已打回项时提示风险确认；点击后写入 `scope: "artifact", decision: "approved"`；
       - 「**导出交付验收单（复制 Markdown）**」：生成人话版验收单（含机器实测结果、人工复核结论、打回意见、实拍截图清单与文档/原型路径），一键复制到剪贴板，便于发群/留档交付。
  2. **逐项人工操作面板（AI 自评项 & 规则矩阵每一行）**：
     - 对每条「AI 自评项（视觉自评 / 业务审阅）」与每条业务规则行，清晰呈现：
       - **验什么**：白话检查点（规则的 `decision` + 验收用例 `procedure`）；
       - **看哪里**：精准的「查看 PRD」和「查看对应画板」直达链接；
       - **我来判**：
         - 「`✓ 通过`」按钮 → 调用 `api('artifact_signoff', { key, artifact_id, scope, decision: 'approved', comment })`；
         - 「`✗ 打回修改`」按钮 → 展开内联轻量批注框（必填打回原因），提交后：
           1. 先调用 `workbench_requests`（`action: "create"`, `source_plugin: "pm-verify"`）生成针对该规则/检查项和对应画板/PRD 锚点的修复派单，拿到 `request_id`；
           2. 再调用 `api('artifact_signoff', { ..., decision: 'rejected', comment, request_id })` 持久化打回结论；
           3. 弹出 WP1 的「**复制宿主唤醒指令**」浮条！
     - 若某条已有签收记录：显示签收徽章（绿 `人工已通过` / 红 `已打回 · 派单 #xxx` / 灰 `已过期 · 产物已改`）及签收批注与时间，允许重新复核覆盖。
  3. **修复 3 个既有 Bug**：
     - **Bug 1（失败计数跨产物错算）**：[verify_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/verify_view.mjs#L286-L288) 改为只计算当前规则所属 `artifact`（或覆盖该 `rule.id` 的 `artifacts` 子集）中的失败报告数，不再遍历所有无关 `artifacts`。
     - **Bug 2（「查看原型」定位不精准）**：`prototypeTargetFor(artifact, rule)` 优先从该 `rule` 命中的 `allCases` 中提取关联 `page`（如 `covers` 里的 `page:<id>` 或 `steps` 里的 `open.page`），其次按 `rule.id` / `rule.decision` 关键词匹配 `artifact.pages` / `design.boards`，最后才回退第一个画板；点击后直达该规则对应的具体页面画板。
     - **Bug 3（截图墙长路径裁切）**：`screenshotGallery()` 卡片底部只显示友好名称（优先匹配画板中文标题，次选 `path.split('/').pop()`），完整相对路径放到 `button.title` 与放大灯箱标题中。

---

### WP6 — 底层卫生与 AI 减负（证据目录隔离 + 一键浏览器验收 + 自解释报错）

#### 6.1 隔离验收证据目录，彻底停止污染原型源码目录
- **修改文件**：
  - [.agents/skills/pm-studio/scripts/verify-browser.mjs](file:///Users/ldh/Downloads/project/PMStudio/.agents/skills/pm-studio/scripts/verify-browser.mjs)
  - [src/canvas/project.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/canvas/project.mjs)
  - [src/canvas/export.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/canvas/export.mjs)
- **具体契约**：
  1. 在 `verify-browser.mjs` 中修复 L66–L71：
     - 计算项目产物根目录 `artifactsRoot`（通过定位 `manifest.path` 里的 `/artifacts/` 段得到 `<root>/<data_dir>/artifacts`）；
     - 校验 `outputDir` 必须位于 `artifactsRoot` 下（满足 Rust `verification.rs:537` 要求），**且显式拒绝落在原型源码目录 `path.dirname(manifest.path)` 内部**（抛出明确报错：`Evidence outputDir must NOT be inside the prototype source directory; use pm/artifacts/.evidence/<artifact-id>/<check>-<run>`）；
     - 若调用方未传 `--out`，默认自动生成 `pm/artifacts/.evidence/<manifest.id>/<check>-<timestamp>`（自动 `fs.mkdir(..., { recursive: true })` 父目录）；
     - 新增 `--prune` 标志（默认开启，可 `--no-prune` 关闭）：成功输出新证据后，自动清理 `pm/artifacts/.evidence/<manifest.id>/` 下**未被当前 manifest 引用且超过最近 2 次的旧历史子目录**，防止垃圾无限堆积。
  2. 在 `src/canvas/project.mjs` 与 `src/canvas/export.mjs` 中：确保以 `.` 开头的隐藏子目录（如 `.evidence/`、`.check-*`）永远不被扫描成原型页面，也不被打包进 ZIP 导出包。

#### 6.2 `verify-browser.mjs --all` 一键汇聚模式 + 自解释报错
- **修改文件**：
  - [.agents/skills/pm-studio/scripts/verify-browser.mjs](file:///Users/ldh/Downloads/project/PMStudio/.agents/skills/pm-studio/scripts/verify-browser.mjs)
  - [src/delivery/verification.rs](file:///Users/ldh/Downloads/project/PMStudio/src/delivery/verification.rs)
  - [src/workflow.rs](file:///Users/ldh/Downloads/project/PMStudio/src/workflow.rs)
- **具体契约**：
  1. `verify-browser.mjs` 支持 `--all`（或 `--check all`）：
     - 自动检测 manifest 中已登记的浏览器检查项子集（`browser_interaction`、`business_content`、`accessibility`、`layout`），一次启动浏览器顺序执行，分别输出到 `pm/artifacts/.evidence/<manifest.id>/<check>-<ts>/`；
     - 顺带执行跨页 Chrome 一致性检查（WP4 `INCONSISTENT_GLOBAL_CHROME`）；
     - 在 stdout 末尾打印结构化 `summary.json`（含每一项可直接传入 `artifact_verify` 的 `check`、`status`、`evidence` 路径数组及任何 `failed_assertions` / `design_warnings` 明细），大幅降低 AI 手拼参数触发 `INVALID_EVIDENCE` 的摩擦。
  2. 增强 Rust 报错自解释度：
     - `src/delivery/verification.rs` 中凡调用 `invalid(...)` 的高频失败点（缺少 `case_id`、摘要不匹配、缺 `observations` 字段、断言未通过、截图尺寸/绑定不符），在 `detail` 中必须包含具体的 **`case_id` / 字段路径 / 期望值 vs 实际值**，不再仅返回笼统的一句话。
     - `src/workflow.rs` 中 `STAGE_CONFLICT` 在 `detail` 与 `action` 中显式给出 `current_stage` 以及允许流转的 `allowed_next_stages`。

---

### WP7 — 4.2.0 发版、回归测试、`demo` 无损升级与实证证据包

1. **版本与文档同步**：
   - `Cargo.toml` 版本升至 `4.2.0`（同步 `Cargo.lock` 本地包版本，零新增外部 crate）。
   - 同步更新 `README.md`、`ROADMAP.md`、`docs/implementation.md`、`.agents/skills/pm-studio/SKILL.md` 及相关 `references/*.md`。
2. **全量自动化测试要求**：
   - **Rust 新增测试**（`tests/studio.rs` / `tests/setup.rs` / `tests/workbench.rs` / `tests/doc.rs`）：
     - `v42_model_inference_cannot_be_self_accepted_by_ai_but_human_can_decide`
     - `v42_external_observation_rejects_local_path_and_prompt_spoofing`
     - `v42_visual_rejects_duplicate_state_screenshots_and_boilerplate_reviews`
     - `v42_human_signoff_approved_rejected_and_stale_on_artifact_change`
     - `v42_stage_conflict_and_invalid_evidence_include_actionable_details`
   - **Node / Chrome 新增与同步测试**：
     - 更新 `tests/project_studio.mjs` 中旧的 5 Tab 断言为 4 主 Tab（`['调研', '文档', '原型', '验收']`）+ 验证右上角「引擎 / 调试」入口可进入 `tasks` 视图且首页「打开任务」路由兼容；
     - 新增 PRD 离线 Mermaid 流程图/状态机 SVG 渲染 + 有序列表/引用/安全链接防 XSS 测试；
     - 新增 PRD「阅读视图 / AI 契约视图」切换 + 页面联动悬浮卡跳转测试；
     - 新增调研页三栏归类测试（已采纳的 `model_inference` 与 `external_observation` 不再被吞进「已确认事实」，且底部清单无英文枚举）；
     - 新增验收页人工逐项签收通过、打回修改自动生成派单 + 弹出唤醒指令条、失败数不跨产物错算、「查看原型」精准定位画板测试；
     - 新增 `tests/canvas.mjs` 对 `measure.mjs` 新警告（`DEBUG_ANNOTATION_LEAK` 扩充、`DEMO_COPY_DENSITY`、`SUBPAGE_IN_PRIMARY_NAV`、`EMPTY_VIEWPORT_RATIO > 0.35`）及 `verify-browser.mjs` 禁止写入原型源码目录的测试。
3. **`demo` 无损原地升级与目录卫生核查**：
   - 升级前对 `/Users/ldh/Downloads/project/demo/pm/`（不含临时目录）做 SHA-256 快照；
   - 使用 `setup.mjs --root /Users/ldh/Downloads/project/demo --hosts deepseek-harness --binary target/debug/pm-studio` 原地升级至 `4.2.0`；
   - 升级后验证 `setup.mjs --check` 通过且 `pm/` 业务资料无损；
   - 清理 `demo/pm/artifacts/work-watch-prototype/` 中未被当前 manifest 引用的历史废弃 `.check-*` / `.f2-*` / `.v2-*` / `.v4-*` / `.v5-*` / `.z-*` 目录（**注意**：当前 `proto-work-watch.json` 仍引用的那 4 个 `-4-1-007` 证据目录暂保留不删以免破坏现有 manifest 校验，并在证据报告中如实列明待下轮 demo 重跑时迁入 `.evidence/`）。
4. **真实 Chrome 验收截图（存放于 `.tmp/v4-2-verify/`，须附 `README.md` 汇总与门禁日志）**：
   - `01-project-4tabs-and-engine-entry.png`：4 个业务主 Tab（`调研 / 文档 / 原型 / 验收`）+ 右上角「引擎 / 调试」入口；
   - `02-prd-human-view-mermaid-and-board-float.png`：PRD 阅读视图（Mermaid 真实渲染为 SVG 图形 + 右侧当前页面联动悬浮卡）；
   - `03-prd-ai-contract-view.png`：PRD 切到「AI 契约视图」（展示 `anchor`、锁态、`file_digest`、规则契约 JSON 预览）；
   - `04-discovery-3columns-fixed-and-zh-ledger.png`：调研页三栏均有正确归类（外部实证与模型推断不再为空）+ 底部全中文清单；
   - `05-verify-human-signoff-and-reject-wake.png`：验收页人工签收进度条 + 逐项通过/打回按钮 + 打回后弹出的派单唤醒复制条；
   - `06-mobile-390-responsive.png`：390×844 移动端视口无横向溢出（`scrollWidth <= innerWidth`）。

---

## 四、Review 验收清单（交付后我方将逐项复核）

1. **门禁复跑**：`cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked`、Node/Chrome 三套件全绿，`Cargo.toml` 无新增外部 crate。
2. **代码防偷懒核查**：
   - `mermaid_lite.mjs` 与 `elements.mjs` 零 `innerHTML`、零外网 URL；
   - `studio-artifact-signoff` 未注册进 MCP 工具表；
   - `DUPLICATE_STATE_SCREENSHOTS` 与 `BOILERPLATE_VISUAL_REVIEW` 均在真实集成测试中验证拦截生效；
   - `INFERENCE_REQUIRES_HUMAN_APPROVAL` 与 `INVALID_EXTERNAL_LOCATOR` 均验证生效；
   - `verify-browser.mjs` 拒绝输出到原型源码目录，且 `--all` 可用。
3. **截图目视核查**：逐张审查 `.tmp/v4-2-verify/` 全部 6 张真实 Chrome 截图，核对无溢出、无双标题、无英文枚举残留、无路径截断、Mermaid 图形真实可读。
4. **`demo` 完整性核查**：`setup.mjs --check` 通过、`4.2.0` 就绪、业务数据零丢失。
