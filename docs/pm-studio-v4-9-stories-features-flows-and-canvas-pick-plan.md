# PM Studio v4.9.0 实施方案：Scrum 用户故事 × 多端功能清单、独立流程视图与画布选区直改

- **目标版本**：`4.9.0`（基线：`4.8.1`）
- **核心架构升级（打通 L0 → L1 → L2 渐进上下文漏斗与 B 面专注工作台）**：
  1. **L0 业务总图（单源零双写）**：引入 Scrum **用户故事（User Story，1 对 N 关联多端功能点）× 多端功能清单（端 / 模块 / 功能 / 子功能 / 一句话说明 / 优先级 / 关联性 / 状态）** 与 **业务流程图（Mermaid 泳道/主流程/状态图）**。
  2. **A 面按端/按故事/按功能精准加载**：`project_open` 只带轻量统计摘要（~150 B）；AI 做 H5 端时先调 `doc_read(mode:"features", platform:"H5")` 跳过无关端，再调 `doc_read(mode:"slice", story_id / feature_id)` 一键切出该故事/功能的 PRD 章节、规则 JSON、全局公共约束与跨端上下游依赖摘要。
  3. **B 面独立专注 Tab**：通过 3.0 内置插件槽位（`contributes.views`）新增两个独立一级 Tab——**「清单」**（Scrum 故事视图 ↔ 多端功能表 + 0-Token 直编 + 中文关联胶囊）与**「流程」**（离线 Mermaid 大屏缩放/拖拽/节点批注入变更篮），顶栏保持 7 个 2 字中文 Tab（`概览 · 调研 · 清单 · 流程 · 文档 · 原型 · 验收`）。
  4. **画布「选中元素直改」闭环**：画布选中元素直接浮出 **「✨ 让 AI 改这里」气泡条**（免记 `⌘I`），支持单点派发并自动复制 1 行极短唤醒口令或加入全局评审变更篮；A 面 `workbench_requests(claim)` 认领 `canvas` 派单直接附带目标文件最新 `current_file_hash` 与选区上下文，AI 2 步 `design_edit` 落地。

---

## 一、A/B 双轨评估与硬门禁红线

| 方向 | 风险点 | 防回归硬防线 |
|---|---|---|
| **A → B** | 1. 原始 `board:`/`rules:`/`story:`/`prev:` 关联微语法裸露到人类界面<br>2. 新增 2 个顶栏 Tab 导致 390px 移动端溢出或破坏插件槽位<br>3. `doc_read` 新增参数导致核心 11 MCP 工具超体积或破坏 Schema 零缺陷 | 1. B 面「清单」Tab 必须将全部关联微语法翻译为中文彩色可点击胶囊（页面缩略图 Lightbox、规则跳转、上下游跳转），绝不裸露 `board:`/`rules:` 源码。<br>2. 「清单」「流程」严格经 `src/workbench.rs` 内置插件 `contributes.views` 注册（`builtin:pm-features`、`builtin:pm-flows`）；390px 移动端 `.primary-nav` 启用横向平滑滚动，强制验收 `scrollWidth === innerWidth === 390`。<br>3. 不增加新 MCP 工具（总工具数保持 **54**，核心保持 **11**）；核心 11 紧凑 JSON **≤ 9,500 B**，全量 54 **≤ 34,000 B**，**0 悬空 `$ref`、0 枚举损坏**。 |
| **B → A** | 1. 清单 0-Token 编辑绕过文档事务或破坏 Markdown 表格对齐<br>2. 用户故事与功能清单拆成两份独立文件导致双写漂移<br>3. 功能清单漏记 PRD 新增 `[Rxx]` 导致按 `feature_id` 切片漏规则<br>4. 画布浮出气泡遮挡元素或干扰拖拽 | 1. 「清单」与「流程」所有 0-Token 编辑全部复用 `doc_edit_ui` / 原子文档写入口，经 M1/文档锁写回原始 Markdown。<br>2. 用户故事与功能清单同存于同一份 `feature-list.md` 单源文档（`## 用户故事` + `## 功能清单`），零跨文件双写。<br>3. `doc_read(mode:"slice", feature_id/story_id)` 除解析清单显式关联外，自动通过 `board_bindings()` 兜底扫描目标页面绑定章节下的全部 `[Rxx]` 规则，漏记则附 `index_warnings`。<br>4. 画布选区浮条在拖拽/缩放期间自动隐藏，松手重算位置；不修改 `source.mjs` 元素树，不写任何临时属性进 HTML 原稿。 |

---

## 二、工作包拆解（严格按 WP0 → WP5 顺序执行）

### WP0：基线体检与构建纪律
1. 核对当前工作区为 `4.8.1`，全程只复用 `/Users/ldh/Downloads/project/PMStudio/target` 增量构建；**严禁 `cargo clean`**、严禁新建第二 target、严禁改动第三方依赖（`Cargo.lock` 仅 `pm-studio` 升至 `4.9.0`，cargo 全程 `--locked`）。

---

### WP1：A 面单源模板 + Scrum 用户故事/多端功能清单/流程图解析 + `doc_read` / `project_open` 增强

**修改文件**：`src/doc.rs`、`src/api.rs`、`src/workspace.rs`（只读 summary 辅助）、`.agents/skills/pm-studio/references/templates/feature-list.md`（新增）、`.agents/skills/pm-studio/references/templates/business-flow.md`（新增）、`.agents/skills/pm-studio/scripts/setup.mjs`

1. **新增 2 套轻量单源模板（并注册进 `setup.mjs` 的 `skillFiles`）**：
   - **`references/templates/feature-list.md`**（`doc_type: feature-list`, `template: feature-list`）：
     - `## 用户故事`（Scrum 标准 6 列表）：
       `| 故事 ID | 角色 | 用户故事 | 验收标准（AC） | 优先级 | 状态 |`
       （示例：`US01` | 调度员 | 作为调度员，我希望快速创建并派发作业看护任务，以便现场人员按时接单执行 | 1. 选票与等待点后可提交 2. 现场端实时收到任务 | P0 | 进行中）
     - `## 功能清单`（固定 8 列表，扁平层级编码 `F01` / `F01.1`，不合并单元格）：
       `| ID | 端 | 模块 | 功能 / 子功能 | 一句话说明 | 优先级 | 关联 | 状态 |`
       - `端` 标准值：`Web` / `H5` / `小程序` / `App` / `客户端` / `通用`（解析器同时容错归一化 `web`→`Web`、`h5`→`H5`、`app`→`App`、`desktop`→`Web`、`shared`→`通用`）；
       - `模块` 支持 `一级模块/二级模块`；
       - `关联` 轻量微语法（分号或空白分隔，全部键均可选）：`story:US01; board:create.html; rules:R01,R02; prd:#sec-create; prev:Web:F01; next:H5:F08`。
   - **`references/templates/business-flow.md`**（`doc_type: business-flow`, `template: business-flow`）：
     - 含 `## 主业务流程图`（Mermaid `flowchart TD/LR` 或跨端泳道 `subgraph Web端 ... subgraph H5端`）与 `## 异常与状态流转`（Mermaid `stateDiagram-v2` / `sequenceDiagram`），并允许章节注明 `<!-- pm:stories=US01 -->` / `<!-- pm:boards=create.html,h5-checkin.html -->`。

2. **`src/doc.rs` 新增确定性解析器与 `doc_read` 模式扩展（不增新 MCP 工具，总工具数仍为 54）**：
   - **`DocReadInput` 新增可选字段**（全带 `#[serde(default)]`，100% 向后兼容）：
     - `mode` 合法枚举扩展为：`["outline", "section", "slice", "features", "flows", "contract", "comments", "history"]`
     - `platform: Option<String>`（按端过滤，如 `"H5"` / `"Web"`）
     - `include_shared: Option<bool>`（`mode:"features"` 按端过滤时默认 `true` 自动包含 `通用` 端）
     - `module: Option<String>`（按模块前缀/子串过滤）
     - `priority: Option<String>`（如 `"P0"`）
     - `story_id: Option<String>`（如 `"US01"`）
     - `feature_id: Option<String>`（如 `"F01"`）
     - `feature_doc: Option<String>`（`mode:"slice"` 时可选显式指定功能清单路径；不传则自动探测同目录 `feature-list.md` / `doc_type: feature-list` 文档或当前 PRD 内嵌 `## 功能清单` 表）
   - **`doc_read(mode: "features")`**：
     - 解析文档内的 `## 用户故事` 表与 `## 功能清单` 表（容错中英文列名：如 `ID`/`功能ID`、`端`/`终端`、`关联`/`关联性`、`故事 ID`/`Story ID`）；
     - 解析每条功能的 `links: { stories: [...], boards: [...], rules: [...], prd_anchors: [...], prev: [...], next: [...] }`；
     - 按 `platform`（默认含 `通用`）、`module`、`priority`、`story_id` 过滤，返回：
       `{ path, file_digest, total_stories, total_features, matched_features, by_platform, modules, stories: [...], features: [...] }`（过滤后体积极紧凑，无关端 0 字节）。
   - **`doc_read(mode: "slice")` 增强（支持 `story_id` / `feature_id` / `platform`）**：
     - 当传入 `story_id` 或 `feature_id`（可叠加 `platform` 进一步限定单端）时：
       1. 自动定位对应故事对象（含 Scrum 用户故事正文与验收标准 AC）与命中的功能列表；
       2. 合并提取这些功能声明的 `boards`、`prd_anchors`、`rules`；
       3. 对目标 PRD 文档执行切片，返回：`story` / `matched_features`、`global_sections`（≤ 4,000 字符）、`matched_sections`、`matched_rules`、`available_boards`；
       4. **跨端/上下游依赖摘要**：若命中功能声明了 `prev` / `next`（如 `H5:F08` 声明 `prev:Web:F01`），仅抽取出上游/下游那 1–2 个功能的精简元数据与关联规则摘要进 `dependency_context`（不加载整个 Web 端 PRD！）；
       5. **防漂移自动兜底**：若目标页面在 PRD 中通过 `<!-- pm:board=... -->` 绑定了新 `[Rxx]` 规则而功能清单漏记，自动并入 `matched_rules` 并在 `index_warnings` 提示清单待同步。
   - **`doc_read(mode: "flows")`**：
     - 扫描文档内所有 ` ```mermaid ... ``` ` 代码块，提取 `{ id, index, title, anchor, heading_line, line_start, line_end, diagram_type, code, boards, stories }`，供 A 面与 B 面共用唯一真值解析。

3. **`project_open(initialize: null)` 紧凑 `summary` 扩展**：
   - 在 `summary` 中增加只读紧凑字段（无对应文档时省略或为 `null`，增量 < 180 B）：
     - `features`: `{ doc: "pm/artifacts/feature-list.md", total_stories: N, total_features: M, by_platform: { Web: ..., H5: ..., 通用: ... } }`
     - `flows`: `{ docs: ["pm/artifacts/business-flow.md"], total_diagrams: K }`

4. **`src/api.rs` Schema 与 `pm_tool_search` 同步**：
   - 更新 `doc_read.mode` 枚举，并在 `pm_tool_search` 内置 `examples` 中新增 `doc_read`（`mode:"features"` 按端查清单、`mode:"slice"` 按 `story_id`/`feature_id` 切 PRD、`mode:"flows"` 查流程图），由现有全量反序列化单测与 0 悬空 `$ref` / 0 枚举损坏测试永久锁死。

---

### WP2：B 面插件槽位注册两个独立顶级 Tab（「清单」与「流程」）+ 390px 防溢出

**修改文件**：`src/workbench.rs`、`src/studio.rs`、`src/studio/slots.mjs`、`src/studio/app.mjs`、`src/studio/projects.mjs`、`src/studio/server.mjs`、`src/studio/studio.css`

1. **通过 3.0 插件协议注册独立一级 Tab（不硬编码）**：
   - `src/workbench.rs` 中 `pm-documents` 的 `contributes.views` 扩展为 4 个视图：
     - `overview`（`概览`, `order: 5`, `builtin:pm-overview`）
     - `features`（`清单`, `order: 14`, `builtin:pm-features`）
     - `flows`（`流程`, `order: 17`, `builtin:pm-flows`）
     - `docs`（`文档`, `order: 20`, `builtin:pm-documents`）
   - 顶栏完整 7 个一级 Tab（均为 2 字中文）：`概览 · 调研 · 清单 · 流程 · 文档 · 原型 · 验收`。
   - 同步更新 `src/studio/slots.mjs` 的 `FALLBACK_PROJECT_TABS` 与 `src/studio/app.mjs` 的 `sections`、Hash 路由（`#/p/<key>/features`、`#/p/<key>/flows`）和页面分发。
2. **Studio 数据与文档骨架创建接口**：
   - `src/studio.rs` 项目快照中，为每个 `docs` 项补充轻量的 `docType`（如 `prd` / `feature-list` / `business-flow`）和 `flowCount`（Mermaid 块数量），不塞大正文。
   - `src/studio/server.mjs` & `src/studio/projects.mjs` 增加极简接口：
     - `POST /api/doc_create_scaffold`（入参 `{ key, template: "feature-list" | "business-flow" }`）：当空态下用户点「一键创建空白骨架」时，复用 M1/原子文档写入在 `pm/artifacts/feature-list.md` 或 `pm/artifacts/business-flow.md` 生成标准模板（已存在则不覆盖并返回现有路径）。
     - 复用已有 `POST /api/doc_read`（支持透传 `mode: "features" | "flows"`）与 `POST /api/doc_edit`（走 `doc_edit_ui`）完成读写，不造第二套存储。
3. **390px 移动端防溢出**：
   - `src/studio/studio.css` 在 `@media (max-width: 720px)` 下为 `.primary-nav` 设置 `overflow-x: auto; scrollbar-width: none; flex-wrap: nowrap; -webkit-overflow-scrolling: touch;` 及适当紧凑内边距，确保 7 个 Tab 在 390×844 下平滑横滑，**页面级 `scrollWidth === innerWidth === 390`**。

---

### WP3：B 面「清单」工作台（`features_view.mjs`）与「流程」大屏工作台（`flows_view.mjs`）

**新增文件**：`src/studio/features_view.mjs`、`src/studio/flows_view.mjs`；**修改文件**：`src/studio/app.mjs`、`src/studio/studio.css`、`src/studio.rs`（随包资源清单加入两个新 `.mjs` 文件！）

> **关键检查**：务必确认 `src/studio.rs`（或构建打包脚本 `build.rs` / `include_str!` 清单）把 `features_view.mjs` 与 `flows_view.mjs` 编进 `studio-assets` 二进制资产中！

1. **「清单」Tab（`src/studio/features_view.mjs`）**：
   - **数据源**：自动定位项目中的 `feature-list` 文档（若有多份顶部提供文档选择器；若无但 PRD 内嵌了 `## 功能清单` 表则自动识别展示；若均无则显示清晰空态）。
   - **双视角切换**：
     - **「按用户故事（Scrum）」**（默认）：每张卡片展示故事编号（柔和次级标识）+ 角色标签 + 用户故事正文 + 验收标准（AC）+ 优先级/状态徽章，卡片下方嵌套归属该故事的多端功能列表（按端/模块清晰分组），一眼看懂“一个用户故事拆出的 Web / H5 / 客户端各端功能”。未归属故事的功能单独收进「独立功能 / 公共能力」组。
     - **「全部功能表」**：扁平化结构表，方便按端/模块/优先级批量审阅与排期。
   - **顶部筛选条**：端胶囊（`全部` / `Web` / `H5` / `小程序` / `App` / `客户端` / `通用`，自动附带条数）+ 模块下拉 + 优先级筛选 + 关键词搜索。
   - **L1 中文胶囊翻译（绝对禁止裸露 `board:`/`rules:`/`prev:`/`story:` 原始语法）**：
     - 关联页面 → 中文胶囊（如 `创建页`），点击直接调用现有 `lightbox.mjs` 预览对应页面真实截图（带「去画布编辑」按钮）；
     - 关联规则 → `2 条规则` 胶囊，点击跳转 PRD 对应锚点；
     - 上下游依赖 → `← 上游：创建作业看护任务` / `→ 下游：现场接单与打卡` 中文胶囊，点击滚到对应功能行高亮。
   - **0-Token 轻直操（全部经 `POST /api/doc_edit` 走 `doc_edit_ui` 落盘）**：
     - 点击任意功能行的「优先级」「状态」「一句话说明」即可原地修改保存；
     - 提供「+ 新增用户故事」和「+ 新增功能 / 子功能」简洁表单弹窗，提交直接通过 `upsert_table_row` 写入 Markdown 表并实时刷新；
     - 每条故事/功能提供「加入变更篮」按钮，方便产品经理勾出要改的功能打包交给 AI。
   - **空态体验（对老项目如 `demo` 友好）**：
     - 明确说明「当前项目还没有独立用户故事与功能清单」，提供两个按钮：① **「一键创建标准骨架」**（调 `/api/doc_create_scaffold` 立刻建好可编辑表格）；② **「复制提炼指令给 AI」**（复制一段中文指令，让外部 AI 从当前 PRD/原型反向生成 `pm/artifacts/feature-list.md`）。

2. **「流程」Tab（`src/studio/flows_view.mjs`）**：
   - **数据源**：自动收集项目内所有 `business-flow` 文档与 PRD 中的 Mermaid 流程图（调用 `doc_read(mode:"flows")`），左侧（≥ 2 张图时展示）列出所有流程卡片（中文标题 + 所属文档 + 流程类型中文标签：「业务流程图 / 泳道图 / 时序图 / 状态流转图」）。
   - **大屏交互流程图画布**：
     - 复用已有离线 Mermaid 渲染（零外网依赖，渲染失败时给出优雅中文错误提示与源码查看入口）；
     - 顶部工具栏：`−` / `100%` / `+` 缩放（50%–250%）、`适应画布`、`全屏预览`（Lightbox）、`编辑源码`（L3 折叠抽屉，0-Token 直接编辑 Mermaid 代码并实时保存回 Markdown 原稿）；
     - 支持画布内 **鼠标拖拽平移** 与 **Ctrl/⌘ + 滚轮缩放**；
     - **节点点击批注直入变更篮**：绑定渲染后 SVG 节点（`.node` / `.actor` / `.statediagram-state`）点击事件（区分拖拽与点击）以及顶部「对此流程提意见」按钮 → 浮出轻量批注框（自动带上被点节点的中文文案与所属流程标题），提交直接写入全局「评审变更篮（Review Cart）」（`review_cart_add`）！
   - **空态体验**：同上，提供「一键创建标准业务流程图骨架」与「复制生成指令给 AI」。

---

### WP4：画布「选中元素直改」浮出气泡 + A 面画布认领一步带齐上下文

**修改文件**：`src/canvas/studio.mjs`、`src/canvas/studio.css`、`src/canvas/index.html`、`src/workbench/requests.rs`

1. **B 面画布选区浮出气泡（`src/canvas/studio.mjs` / `studio.css`）**：
   - 当用户在单页画布中选中 1 个或多个元素（`inspector` 或 `multiSelection` 非空）时，根据选中元素在视口内的边界坐标自动定位一个轻量化悬浮气泡（默认贴合选区上方，空间不足自动翻到下方，始终钳制在视口安全区内）：
     - **收起态**：精简胶囊 `[✨ 让 AI 改这里]`（多选时显示 `✨ 让 AI 改这 N 处`）+ 锁定态图标提示；拖动/缩放元素或滚动时自动隐藏，结束后平滑复现；
     - **展开态**（点击按钮或按 `⌘I` 原地展开，替代笨重居中大弹窗作为主交互，保留原 `request-dialog` 兜底兼容）：
       - 顶部显示人类可读目标标签（中文元素名 + 所属画板名，不裸露 `div#xxx` 原始选择器）；
       - 1 行输入框（支持回车提交、`Esc` 收起）；
       - 两个操作按钮：
         1. **「派发并复制口令」**（主按钮）：调用既有派单接口写入队列（同时同步至统一 `workbench_requests` 队列），并**自动将 1 行极短中文唤醒口令写入剪贴板**（例：`请按 PM Studio 画布选区指令 req-xxx 修改「创建页」中的「等待点选择」区域`），弹出清晰状态提示；
         2. **「加入变更篮」**（次按钮，在嵌入 Studio 模式下通过 `postMessage` 或同源 API 调用 `review_cart_add`）：把当前选区 + 修改意见收进全局「评审变更篮」，支持连续点选多处后一键打包。
   - **安全与 A/B 红线**：绝不向原型 HTML 原稿写入任何气泡 DOM 或临时属性；不修改 `source.mjs` 元素树。

2. **A 面画布派单认领一步带齐上下文（`src/workbench/requests.rs`）**：
   - 在 `workbench_requests(action: "claim")` 处理 `kind == "canvas"` 派单时：
     - 解析 `target.directory`（若缺省则在项目 `artifacts/` 下定位含 `target.file` 的原型目录）与 `target.file`（严格路径与防符号链接校验，限定在 `root` 内）；
     - 计算目标 HTML 文件当前的 SHA-256 返回为 **`current_file_hash`**（可直接塞进 `design_edit(scope:"file", file_hashes:{[file]: current_file_hash})`！）；
     - 基于 `target.selector` / `target.snippet` 核对原稿是否已变化（返回 `stale: bool`）并附带 `target_context`（≤ 4 KiB 源码片段），让 AI 认领完直接 2 步 `design_edit` 落地，不再额外盲读整个画板。

---

### WP5：文档与协议同步 + 全量门禁 + 真实 Chrome 截图 + Demo 升级与 61907 单实例

1. **同步 A 面文档与安装清单**：
   - `.agents/skills/pm-studio/SKILL.md`（≤ **4,500 B**）与 `references/workflow.md`（合计 ≤ **15,000 B**）：写明 L0 → L1 → L2 分层加载协议（多端/中大型需求优先建 `feature-list.md` + `business-flow.md`；按端开发先 `doc_read(mode:"features", platform)` 再 `doc_read(mode:"slice", story_id/feature_id)`；画布选区派单 `workbench_requests(claim)` 直接拿 `current_file_hash` 调 `design_edit`）。
   - 更新 `README.md`、`ROADMAP.md`、`docs/implementation.md`、`CONTEXT.md`，版本号升至 `4.9.0`（`Cargo.toml`、`Cargo.lock` 仅 `pm-studio` 自身）。
2. **全量 Rust 与 Node/Chrome 测试**：
   - Rust 新增测试：
     - `doc_read(mode:"features")` 按端（含/不含通用）、按模块、按 `story_id`、按优先级过滤及中英文列名/端别名容错；
     - `doc_read(mode:"slice", story_id / feature_id)` 返回用户故事 + 关联功能 + 切片章节 + 关联规则 + 跨端 `dependency_context` + `board_bindings` 自动兜底与 `index_warnings`；
     - `doc_read(mode:"flows")` 准确提取 Mermaid 块与类型/绑定；
     - `project_open` `summary.features` 与 `summary.flows` 紧凑返回；
     - `workbench_requests(action:"claim")` 认领 `canvas` 派单返回 `current_file_hash` 与 `target_context`；
     - 全量 54 工具与核心 11 工具 Schema 健全性（0 悬空 `$ref`、0 枚举损坏、体积达标、全部 `examples` 100% 反序列化通过）；
     - 更新 `tests/workbench.rs` 对应 `pm-documents` 4 个内置视图的断言。
   - Node/Chrome 新增与更新测试（隔离 `PM_STUDIO_HOME`）：
     - 更新 `tests/project_studio.mjs` 中既有 5 Tab 断言为 7 Tab（`['概览','调研','清单','流程','文档','原型','验收']`）；
     - 新增 **「清单」Tab 端到端测试**：空态一键创建骨架 → 按用户故事视图与功能表切换 → 按 `H5`/`Web` 端筛选 → 0-Token 原地改状态并持久化 → 新增子功能 → 关联列渲染中文胶囊（无裸露 `board:`/`rules:`）且点页面胶囊打开 Lightbox；
     - 新增 **「流程」Tab 端到端测试**：渲染离线 Mermaid 流程图 → 缩放/适应画布操作 → 点击流程节点提意见写入全局评审变更篮 → L3 源码编辑保存实时重绘；
     - 新增 **`tests/canvas.mjs` 选区浮条测试**：选中元素浮出「✨ 让 AI 改这里」气泡 → 展开输入并派发 → 队列落盘且复制口令提示出现 → 拖动时隐藏、不污染 HTML 原稿；
     - 新增 **390×844 移动端 7 Tab 零溢出测试**（`scrollWidth === innerWidth === 390`）。
3. **全量门禁与真实交付**：
   - `node --check` 全部 `.mjs` 源码；
   - `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked`、`cargo build --locked`（注意：`cargo build --locked` 放最后一次构建，保证 `target/debug/pm-studio` 与安装到 `demo` 的二进制 SHA-256 严格一致！）；
   - 四套 Node/Chrome 测试全绿；
   - 原地升级 `/Users/ldh/Downloads/project/demo`（核对 `demo/pm/` 升级前后文件数与聚合摘要一致，`setup.mjs --check` 通过，`demo/.pm-studio` < 50 MiB，`~/.pm-studio/recent.json` 干净仅含 `demo`），原地重启 `http://127.0.0.1:61907/` 单实例（`/api/health` 为 `4.9.0`，target / demo / health 三方 SHA 严格一致，仅 1 个 LISTEN）；
   - 在独立临时副本项目（含真实用户故事、多端功能清单、跨端泳道 Mermaid 流程图及原型）上抓取 **4 张真实 Chrome 截图**（写入 `.tmp/v4-9-verify/`，总目录 < 10 MiB）并逐张目视检查：
     1. `01-features-scrum-and-platforms-1440.png`（1440×900 清单 Tab：用户故事分组 + 端筛选 + 中文关联胶囊）
     2. `02-flows-mermaid-canvas-1440.png`（1440×900 流程 Tab：大屏 Mermaid 泳道流程图 + 缩放工具栏 + 节点批注）
     3. `03-canvas-selection-bubble-1440.png`（1440×900 画布选区浮出「✨ 让 AI 改这里」气泡展开态）
     4. `04-mobile-390-7tabs-responsive.png`（390×844 移动端 7 Tab 零溢出）
   - **不创建 `git commit`**，完整验收记录写入 `.tmp/v4-9-verify/README.md`。
