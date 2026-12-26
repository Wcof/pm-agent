# PM Studio v4.6.0 实施方案：极速丝滑 B 面、轻量骨架门禁与存量项目接入

> **状态**：定稿可执行方案（WP0 → WP8 分三阶段推进，每个 WP 均为独立可验证绿灯检查点）  
> **目标版本**：`4.6.0`（当前基线 `4.5.0`；共享 CLI/MCP 工具由 50 个精准增至 **51 个**，新增 1 个只读存量扫描工具 `project_adopt_scan`，既有 50 个工具签名 100% 兼容）  
> **前置基线**：[v4.5 方案](pm-studio-v4-5-b-side-workbench-plan.md)、[AGENTS.md](../AGENTS.md)

---

## 0. 版本目标与分阶段架构总览

v4.6.0 同步解决 v4.5.0 真实体验暴露出的 **6 项丝滑度/交互缺陷** 以及产品化落地的 **2 项核心能力缺口（内部结构防漂移 + 存量老项目接入）**，按三阶段严格分层：

| 阶段 | 包含 WP | 核心目标 | 独立验收口径 |
| :--- | :--- | :--- | :--- |
| **第一阶段：极速与丝滑 B 面** | WP0 – WP3 | 解决进页慢、画布显隐闪烁、图层满屏 `div`、PRD 三栏拥挤与缩略图跳转、调研 Markdown 裸露、业务/UI 混杂无图 | 老 `demo` 项目直接打开即可感受到秒开、零闪烁、真双屏与清晰图文 |
| **第二阶段：框架收敛与存量接入** | WP4 – WP6 | 落地 3 PRD + 2 调研轻量骨架与 4 条 A 面结构体检红线；落地 3 类存量项目只读前置扫描（源码 / Axure HTML / 纯 PM 目录）与冷启动双路径 | 坏结构在 A 面被拦截；老项目 5 分钟轻量建档、按需懒接入不烧 Token |
| **第三阶段：同步与真机验收** | WP7 – WP8 | 文档与版本升至 4.6.0；全量 Rust + Node/Chrome 回归；无膨胀升级 `demo`；8 张真实 Chrome 截图与磁盘门禁 | 所有门禁全绿、`demo/.pm-studio` < 50 MB、单实例 4.6.0 运行 |

---

## 1. 全局工程与构建红线（必须逐条遵守）

1. **A/B 严格分轨与零破坏**：
   - 既有 50 个共享 CLI/MCP 工具入参/出参 100% 向后兼容；`KnowledgeRecord` 新增可选字段必须带 `#[serde(default, skip_serializing_if = ...)]`，确保 `#[serde(deny_unknown_fields)]` 仍可无损读取所有历史 `pm/sources/*.md`；
   - **严禁**把 `.evidence/` 图片路径写死进 Markdown 原稿（正文内嵌预览卡仅在 B 面渲染层由 `<!-- pm:board=... -->` 注入）；
   - **严禁**在用户项目执行 `git init`；**严禁**执行任何被扫描项目的脚本或对 Axure `document.js` 做 `eval`；
   - **严禁**允许上传 `.svg` 到调研参考图（防同源 XSS），仅允许光栅图 PNG/JPG/WebP 并做字节魔数校验。
2. **唯一 Target 与磁盘空间红线**：
   - 全程只能复用 `/Users/ldh/Downloads/project/PMStudio/target` 增量编译；**严禁** `cargo clean`、**严禁**新建第二个 `CARGO_TARGET_DIR`、**严禁**在项目或测试目录执行新的 `cargo install --path`。
   - 升级 `/Users/ldh/Downloads/project/demo` 必须且只能使用 `--binary /Users/ldh/Downloads/project/PMStudio/target/debug/pm-studio`。
   - 所有测试与截图脚本必须使用独立 `PM_STUDIO_HOME=<临时目录>`，排除 `runtime/source`/`target` 拷贝，验收后清理临时项目副本：
     - `du -sh /Users/ldh/Downloads/project/demo/.pm-studio` **< 50 MB**；
     - `du -sh /Users/ldh/Downloads/project/PMStudio/.tmp/v4-6-verify` **< 20 MB**；
     - `~/.pm-studio/recent.json` 不含 `.tmp/` 路径。
3. **质量流程**：新增对外接口 `project_adopt_scan` 前按 `AGENTS.md` 核对接口目录与能力检索；交付时不创建 git commit。

### 1.1 A 面 ↔ B 面双向耦合暗线与防回归隔离清单（6 颗必拆暗雷）

开发全程按两条暗线双向隔离——**改 B 面绝不破坏 A 面真值/协议/偏移，改 A 面绝不破坏 B 面实时性/老测试/历史项目**：

| 方向 | 暗线耦合点 | 潜在回归风险 | 强制拆雷方案 |
| :--- | :--- | :--- | :--- |
| **B → A 暗雷 1** | WP1 画布 `inPlace` 零闪烁更新 vs `data-pm-source` 字节偏移 | 给元素内联写入 `visibility:hidden` 会改变 HTML 字节长度，若不重载 iframe，后续元素的 `data-pm-source` 偏移全部过期，下一次编辑会报错或改错节点 | `inPlace` 仅修改单元素样式，写盘后由服务端返回受影响文件的新 `offset` 映射并由 `bridge.js` 原地回填 `dataset.pmSource`（或后续 `inPlace` 编辑统一按 `path`/`selector` 定位），保证零重载且偏移永不漂移 |
| **B → A 暗雷 2** | WP3 调研参考图上传 vs M1 事务修订与索引 | 若由 Node `projects.mjs` 直接 `fs.writeFileSync` 写 `pm/sources/assets/` 与 `.md`，会绕过 Rust M1 `Workspace::commit`，导致下一次 AI 调用 `record_update` 触发修订冲突或索引漂移 | 参考图上传/删除必须走 Rust 内部事务命令（`studio-source-asset-upload` / `studio-source-asset-remove`），通过 `Workspace::commit` 原子落盘并推进项目修订 |
| **B → A 暗雷 3** | WP1 图层树中文化 vs AI `design_read` 元素树 | [src/canvas/source.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/canvas/source.mjs#L709) 也构造元素 `name` 供 AI 使用，若误改 `source.mjs` 会导致 AI 读到泛化的「容器区块」丢失 HTML 语义 | 硬性边界：图层中文化**只允许改 `bridge.js` 与 `studio.mjs`**；**严禁改动 `source.mjs` 给 AI 返回的 `tag`/`selector`/`name`**；图层搜索框保留同时匹配 `[item.name, item.tag]` |
| **A → B 暗雷 4** | WP5 工具数 50 → 51 vs `setup.mjs:147` 硬编码检查 | [setup.mjs](file:///Users/ldh/Downloads/project/PMStudio/.agents/skills/pm-studio/scripts/setup.mjs#L147) 与 [tests/setup.rs](file:///Users/ldh/Downloads/project/PMStudio/tests/setup.rs#L131) 写死了 `50`，不改会直接阻断安装；且老项目内置的 4.5 `setup.mjs` 升级 4.6 二进制会报错 | 同步更新 `setup.mjs:147` 与 `tests/setup.rs:131` 至 `51`，并明确从 4.5 升 4.6 必须执行新版 4.6 `setup.mjs` |
| **A → B 暗雷 5** | WP4 4 条结构门禁 vs 既有 114 Rust / 88 Node 测试及自由记录 | 若 `record_create` 无条件硬拦截不含中文小节的 `external_observation` / `model_inference`，会直接炸掉既有单测与外部 Agent 自由记录能力 | 采用**显式 `template:` 契约触发 Fail-Closed**（PRD/调研记录声明 `template:` 时强阻断）；未声明 `template:` 的老记录、测试夹具与自由记录仅返回 `structure_warnings` 绝不阻断 |
| **A → B 暗雷 6** | WP0 性能缓存 vs 工作台首页/插件/变更篮实时性 | 若对完整 `workbenchData()` 做 5 秒缓存，会导致待办、派单、变更篮与插件状态在 5 秒内读到旧数据，破坏 B 面即时反馈与测试 | **严禁缓存完整 `workbenchData()`**；只单独缓存极轻的 `pluginEnabled: Map<id, bool>`（5s TTL），且任何 `workbench_action` 或 `workbench` 刷新立即同步刷新/失效 |

---

## 2. 第一阶段：极速与丝滑 B 面（WP0 → WP3）

### WP0：全链路性能提速（消灭进页卡顿与分屏慢）

**实查根因**：
1. [src/studio/prd_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/prd_view.mjs#L492-L509) 每次打开 PRD 串行发 8–10 个 `doc_read` / `studio-doc-diff` 请求，每趟冷启一次 `pm-studio` 子进程；
2. [src/studio/projects.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/projects.mjs#L431-L443) 每次开画布/分屏前由 `isPrototypeEnabled()` 触发全量 `workbenchData()` 扫盘；
3. 画布分屏未预热，首次点击才冷启 `canvas/server.mjs`。

**实施项**：
1. **单次聚合 PRD 读取命令（内部 UI 命令，不新增 MCP 工具）**：
   - 在 [src/doc.rs](file:///Users/ldh/Downloads/project/PMStudio/src/doc.rs) 与 [src/main.rs](file:///Users/ldh/Downloads/project/PMStudio/src/main.rs) 新增 `studio-doc-bundle`（入参 `{ path }`），一次 Rust 调用返回 `{ file_digest, outline, sections, contract, comments, history, diff }`；
   - 在 [src/studio/projects.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/projects.mjs) 暴露内部白名单接口 `doc_bundle`；
   - [src/studio/prd_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/prd_view.mjs) 改用单次 `api('doc_bundle', { key, path })`，并对相同 `file_digest` 做内存命中复用（不再重复串行 10 趟请求）。
2. **插件启用态专用轻量缓存（不缓存业务数据）**：
   - **严禁缓存完整 `workbenchData()`**（避免首页待办、派单、Agent 任务读到陈旧数据）；
   - 仅在 `src/studio/projects.mjs` 为 `isPrototypeEnabled()` 维护极轻的 `pluginEnabled` 布尔映射缓存（5 秒 TTL + 并发去重），任何 `workbench_action` 或 `workbench` 刷新请求返回时立即同步更新或清空该缓存。
3. **测试验收**：补充 `studio-doc-bundle` Rust 单测与 `projects.mjs` 缓存失效单测；在 `demo` 83 节 PRD 上验证打开请求数由 ≥ 9 次降为 1 次。

---

### WP1：画布零闪烁显隐操作 + B 面中文化图层树

**实查根因**：
1. [src/canvas/studio.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/canvas/studio.mjs#L830-L865) 中 `save()` 写盘后会触发 `paint()` 或 `cell.frame.src = ...` 整页重载 iframe，导致切换图层显示/隐藏或锁定时整块画板白屏闪烁；
2. [src/canvas/bridge.js](file:///Users/ldh/Downloads/project/PMStudio/src/canvas/bridge.js#L122-L136) 的 `layerName(node)` 无直接文本时回退 `node.localName`，导致侧边栏满屏 `div`。

**实施项**：
1. **画布原地无刷新样式更新路径（Zero-Flicker In-Place Patch）**：
   - 在 [src/canvas/bridge.js](file:///Users/ldh/Downloads/project/PMStudio/src/canvas/bridge.js) 新增 `postMessage({ type: 'patchStyle', path, style })` 处理：直接对目标 DOM 节点原地应用/移除内联样式（如 `visibility`、`--pm-locked` 及单元素常用样式），并立即回传增量 `layers` 状态；
   - 在 [src/canvas/studio.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/canvas/studio.mjs#L1045-L1056) 对图层显隐（`visibility`）与锁定（`--pm-locked`）切换启用 `inPlace: true` 乐观路径：
     1. 先发送 `patchStyle` 瞬时更新画板与图层按钮状态（0ms 响应）；
     2. 后台异步调用 `save({ ..., inPlace: true })` 写盘并更新 `data`、`data.hashes`、撤销历史，**成功后绝不重载 `cell.frame.src`**；同时由服务端返回该文件重解析后的最新元素 `path -> offset` 映射（或后续编辑优先按 `selector`/`path` 解析），通过 `postMessage({ type: 'syncOffsets', offsets })` 原地刷新 DOM `dataset.pmSource`，彻底杜绝偏移漂移（拆解 B → A 暗雷 1）；
     3. 若后端写入失败（如并发冲突或被锁拒绝），自动提示错误并重载一次该画板回滚，保证与 HTML 唯一内容源 100% 一致。
2. **图层树人类语义命名（严格限定 B 面，不碰 `source.mjs`）**：
   - **仅修改** `src/canvas/bridge.js` 的 `layerName(node)` 与 `src/canvas/studio.mjs`（**严禁修改 `src/canvas/source.mjs` 给 AI `design_read` 返回的 `tag`/`selector`/`name`**，拆解 B → A 暗雷 3），按以下优先级生成 B 面可读名称：
     1. 显式业务名：`data-pm-name` / `aria-label` / `placeholder` / `alt` / `title`；
     2. 自身直属文本或首个可见标题/按钮/标签文字（`h1..h6`, `button`, `label`, `th`, `strong`，裁剪至 ≤ 24 字）；
     3. 中文组件角色映射：`nav` → `导航栏`、`header` → `顶部栏`、`aside` → `侧边栏`、`main` → `主内容区`、`footer` → `底部栏`、`table` → `数据表格`、`thead/tbody/tr` → `表头/表体/表格行`、`form` → `表单区`、`button` → `按钮`、`input/textarea/select` → `输入框/文本域/下拉框`、`ul/ol` → `列表`、`li` → `列表项`、`a` → `链接`、`img/svg` → `图片/图标`、`section/article` → `内容区块`、`div` → 若仅含单个直接子容器标为 `分组`，否则标为 `容器区块`；
   - `row.title`（鼠标悬停提示）保留 `<tag>#id.class` 供技术排错（L3），图层行正文严禁再裸露 `div`/`span`/`section`。
3. **测试验收**：在 [tests/canvas.mjs](file:///Users/ldh/Downloads/project/PMStudio/tests/canvas.mjs) 新增断言：① 图层显隐切换后 iframe `load` 事件计数为 **0**（零重载无闪烁）且刷新页面后磁盘持久化生效；② 无标签 `<div>`、`<nav>`、`<table>` 在图层树中显示中文语义名而非裸 `div`。

---

### WP2：PRD 体验再升级——正文内嵌页面预览卡 + 缩略图直点 Lightbox + 可折叠目录 + 真双屏

**设计定稿（解决三栏拥挤与点击跳转割裂）**：
1. **正文内嵌紧凑「页面预览卡」（不改写 Markdown 原稿）**：
   - 在 [src/studio/prd_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/prd_view.mjs) 渲染每个绑定了画板的页面级章节（由 `resolveBoardForSection` 命中 `<!-- pm:board=... -->` 或页面映射）时，在章节标题正下方自动注入一条紧凑横式「页面预览卡」（`.prd-inline-board-card`）：
     - 左侧：16:9 精致页面实拍缩略图（走 `.evidence/` 通道），**直接点击缩略图即原地弹出全屏可缩放 Lightbox 遮罩预览**（悬停显示放大提示，**删除**多余的独立「放大预览」文字按钮）；
     - 右侧：页面中文名、所属画布分组 + 2 个直达动作：`分屏看活原型`、`去画布微调`。
   - 底层 Markdown 源码保持纯文本干净，**绝不写入图片路径**。
2. **移除右侧常驻「当前页面联动」栏（释放正文宽度）**：
   - 页面级章节已就地内嵌预览卡，不再在右侧常驻占用 240px 宽度的 `.prd-side` 栏；默认桌面态由拥挤三栏变为清爽两栏：**「可折叠目录（220px） + 宽正文区（自适应居中）」**。
3. **左侧目录栏桌面端可折叠 + 分屏自动折叠成真双屏**：
   - 在 `.prd-toc` 顶部与 PRD 顶栏增加显式「收起目录 / 展开目录」开关（状态记入视图 `memory.tocCollapsed`）；
   - 当 PM 点击任意页面预览卡的 `分屏看活原型` 时：**自动收起左侧目录栏**（仅在左上保留轻量「展开目录」按钮），将整个视口彻底释放给 **「左 50% PRD 正文 + 可拖拽分隔线 + 右 50% 纯页面活原型」** 真双屏；收起分屏时自动恢复用户之前的目录展开态。
4. **测试验收**：更新与新增 [tests/project_studio.mjs](file:///Users/ldh/Downloads/project/PMStudio/tests/project_studio.mjs) 断言：页面章节内嵌预览卡存在且缩略图 `naturalWidth > 0`；直接点击缩略图打开 Lightbox；点击折叠目录切换状态；开分屏时目录自动折叠且 `scrollWidth === innerWidth`。

---

### WP3：调研 Markdown 渲染修复 + 业务 / UI 双分区 + 0-Token 参考图粘贴上传

1. **修复 Markdown 原始语法裸露（[src/studio/discovery_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/discovery_view.mjs#L392-L407)）**：
   - `调研对象`、`核心结论`（每条 list item）、`本次做法（复用 / 创新与理由）` 全部改走 `elements.mjs` 的 `markdown()` 渲染（支持加粗、行内代码、列表、换行），彻底消灭 `**复用**：` 等星号原样打印。
2. **A 面向后兼容扩展 `KnowledgeRecord`（[src/memory.rs](file:///Users/ldh/Downloads/project/PMStudio/src/memory.rs#L78-L93)）**：
   - 新增枚举 `RecordDomain { Business, Ui }`（`snake_case`：`business` / `ui`）；
   - 在 `KnowledgeRecord` 增加三个带默认值的可选字段（保留 `deny_unknown_fields` 安全校验）：
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub domain: Option<RecordDomain>`
     - `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub assets: Vec<String>`（限定为 `pm/sources/assets/<record_id>/<file>` 相对路径，单条最多 6 张）
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub template: Option<String>`（供 WP4 显式 Opt-in 门禁使用，如 `research-external` / `decision-card`）
   - 同步在 `record_create` / `record_update` 接受可选 `domain`、`assets` 与 `template`（不传则保持 100% 兼容行为）；旧版无 `domain` 的记录在 B 面自动按关键词与来源启发式归类（如含 `Design System` / `Ant Design` / `Carbon` / `UI` / `组件规范` / `样式` / `配色` / `Token` / `布局` 归入 `ui`，其余归入 `business`）。
3. **0-Token UI 参考图上传与安全展示（必须走 M1 事务，拆解 B → A 暗雷 2）**：
   - **安全同源静态路由**：在 [src/studio/server.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/server.mjs) 新增 `GET /source-asset/:key/:recordId/:filename`（校验 `sec-fetch-site === 'same-origin'`）；在 `projects.mjs` 严格校验 `recordId` 合法 ID、文件名无穿越/无符号链接、仅允许 `.png`/`.jpg`/`.jpeg`/`.webp`（**严禁 `.svg`**）、单张 ≤ 4 MiB、校验文件头魔数（PNG / JPEG / RIFF-WEBP）。
   - **M1 原子上传/删除接口**：在 Rust 核心新增内部命令 `studio-source-asset-upload` 与 `studio-source-asset-remove`（由 `projects.mjs` 的 `source_asset_upload` / `source_asset_remove` 调用，**严禁 Node 直接裸写 `pm/sources/*.md`**），经 `Workspace::commit` 原子落盘 `pm/sources/assets/<record_id>/<sanitized>`、同步更新该记录 frontmatter `assets` 并推进项目修订与索引。
   - **调研页 B 面重构**：
     - 顶部一级分组胶囊：`全部` / `业务调研 (N)` / `UI 与样式 (N)` / `待拍板 (N)`；
     - 每张卡片左上角轻标领域标签（`业务` / `UI 样式`）+ 可信度标签；
     - `UI 与样式` 卡片展示参考图画廊（点击任意参考图直接调用 `lightbox.mjs` 全屏放大），并提供轻量「+ 粘贴 / 上传参考图」入口（支持文件选择与 `Ctrl/⌘+V` 剪贴板贴图）；若某条 UI 规范暂无外部参考图但项目已有引用该规范的原型实拍，自动展示关联原型小图作为落地示意。
4. **测试验收**：Rust 单测验证 `KnowledgeRecord` 旧格式兼容、`domain`/`assets` 读写、非法路径/SVG 拒绝；Node/Chrome 测试验证调研 Markdown 渲染无 `**` 裸露、业务/UI 分区筛选、上传 PNG 并在卡片中点击放大 Lightbox。

---

## 3. 第二阶段：轻量骨架门禁与存量项目接入（WP4 → WP6）

### WP4：3 PRD + 2 调研轻量骨架模板与 4 条 A 面结构体检红线

1. **内置 5 套极简标准骨架（纯 Markdown，写入内置方法/参考目录，AI 按需读取不猜格式）**：
   - **PRD 骨架（3 套，Frontmatter `template:` 标识）**：
     1. `prd-feature`（**日常功能迭代主力**）：`背景与改动范围` / `受影响页面规格（带 <!-- pm:board=... -->、User Story、改动点、[Rxx]）` / `兼容影响与验收路径`；
     2. `prd-full`（**0→1 新产品主力**）：`背景与目标` / `角色、流程与状态机（Mermaid）` / `全局规则与数据口径` / `页面规格（按画板 H2 嵌 H3：用户故事 / 交互与字段 / 规则与异常）` / `演练与验收路径`；
     3. `prd-logic`（**无 UI 纯策略/规则兜底**）：`问题与目标指标` / `策略与规则定义（流程图 + [Rxx] + 口径）` / `边界场景与验证用例`。
   - **调研与决策骨架（2 套）**：
     1. `research-external`（调研参考卡）：`## 调研对象` / `## 核心结论` / `## 本次做法` / `## 原始依据`（L3）；
     2. `decision-card`（待拍板决策卡）：`## 决策问题` / `## 可选方案`（`- 方案 A（推荐）：...` / `- 方案 B：...`）/ `## 推荐理由与依据` / `## 拍板结果`。
2. **A 面 4 条精准 Fail-Closed 结构门禁（显式 `template:` 契约触发，拆解 A → B 暗雷 5）**：
   - **触发边界铁律**：`record_create` / `record_update` 对**未声明 `template:`** 的老记录、测试夹具及自由记录一律保持宽容写入（仅在返回体附 `structure_warnings: [...]`），**严禁破坏既有 114 个 Rust 测试与外部 Agent 自由记录能力**；仅当文档或记录显式声明对应 `template:` 时执行以下 4 条 Fail-Closed 门禁：
     1. **门禁 1（PRD ↔ 画板映射完整）**：当 PRD 声明 `template: prd-feature | prd-full` 且项目存在关联原型交付物时，检查原型清单中的每个画板（或本轮改动画板）在 PRD 中均有 `<!-- pm:board=<file>.html -->` 显式绑定；缺失则 `artifact_register` / `artifact_verify` 阻断并指出缺哪页。
     2. **门禁 2（`[Rxx]` 规则锚点合法）**：规则编号不重复、必填字段齐全（复用现有 `doc_compile_contract` 诊断升级为标准 PRD 门禁项）。
     3. **门禁 3（调研参考卡 A/B 分离）**：当记录声明 `template: research-external`（且 `source.kind === external_observation`）时，检查「调研对象 / 核心结论」中**不得裸露 `web_fetch` 或 `HTTP 200` / 裸 `https://` 爬虫流水**，且必须存在「原始依据」槽位保存真实 URL/引文；违规则在 `record_create` / `record_update` 阻断并给出改写提示。
     4. **门禁 4（待拍板推断卡必含选项）**：当记录声明 `template: decision-card`（且 `source.kind === model_inference`、`status === proposed`）时，检查正文包含至少 2 个 `- 方案 ...` 可选方案，确保 B 面能直接渲染选择题决策卡；缺失则阻断提示补齐选项。
   - **向后兼容逃生舱**：所有未声明 `template:` 的历史旧项目、旧 `demo` 记录及用户自由 `.md`，仅在诊断中给 `warning`，**绝不阻断**既有项目打开、编辑与交付。
3. **测试验收**：在 `tests/doc.rs`、`tests/studio.rs` / Rust 单元测试覆盖 4 条门禁的正反例 + 旧文档兼容放行。

---

### WP5：3 类存量项目只读前置扫描工具 `project_adopt_scan`（第 51 个共享工具）

**目标**：让外部 AI 宿主在接入老项目时，**1 次工具调用**即可拿到高压缩度的结构地图（省去 90% 盲扫源码/Axure 垃圾 HTML 的 Token）。

1. **工具契约（Rust 共享 CLI/MCP，只读零写入）**：
   - 工具名：`project_adopt_scan`（登记进 CLI + MCP 工具表，总工具数 **50 → 51**，同步 `observability` 与 `setup.mjs` 探测期望）。
   - 入参：`{ path?: string, mode?: "auto" | "source" | "axure" | "pm-docs", max_pages?: number, max_files?: number }`（`path` 默认项目根，严格 `checked_path` 防越界逃逸，单次扫描文件数与输出字节设硬上限防撑爆上下文）。
   - 公共跳过目录：`.git`、`node_modules`、`target`、`dist`、`build`、`.next`、`.nuxt`、`.cache`、`.pm-studio`、`.tmp`。
   - **三类输入专用只读提取逻辑**：
     1. **前端项目源码（`source`）**：
        - **CodeGraph 优先探测**：检查 `<root>/.codegraph/` 是否存在；若存在，在返回体中明确标出 `codegraph_available: true` 及推荐的 `codegraph explore` 切入符号（路由入口 / 页面目录），引导宿主用 CodeGraph 做深层跨页依赖分析；
        - 读取 `package.json` 识别框架与 UI 组件库（Vue / React / Next / Ant Design / Element Plus / Carbon / Tailwind 等）；
        - 扫描路由配置与页面目录（`src/router*`、`src/routes*`、`src/pages/`、`src/views/`、`app/`），提取页面路径清单；
        - 扫描全局样式与 Token 文件（`tokens.css`、`variables.css`、`tailwind.config.*`、`theme.*`），提取 CSS 自定义变量（`--*`）与主色/字体摘要。
     2. **Axure 导出的 HTML 原型包（`axure`）**：
        - 自动识别特征文件（`start.html` / `index.html` + `data/document.js` / `resources/scripts/axure/`）；
        - **纯静态安全词法/正则解析（严禁执行 JS / `eval`）**：从 `data/document.js`（或 sitemap JSON 片段）提取完整页面树（中文页面名、对应 `.html` 文件、父子层级）；从各页面 `.html` 提取 `data-label` 控件语义名、可见标题文本与页间跳转链接，**彻底剥离 `u123` 绝对定位噪音与 `resources/scripts/` 运行时垃圾**。
     3. **纯 PM 本地文件夹（`pm-docs`）**：
        - 扫描目录内 `.md` / `.txt`（提取每个文档的 H1/H2 目录大纲与字数）以及 `.png`/`.jpg`/`.webp` 截图清单；对 `.docx`/`.pdf`/`.xlsx` 列出文件名并标注「需由宿主转换或读取」，不引入重型 Office/PDF 解析依赖。
   - 输出结构：`{ detected_kind, codegraph_available, summary, pages: [...], design_tokens: [...], docs_outline: [...], screenshots: [...], suggested_next_steps: [...] }`。
2. **测试验收**：新增 Rust 单元测试覆盖 3 类夹具（模拟 Vue/Tailwind 源码仓含 `.codegraph/`、模拟 Axure `data/document.js` + `data-label` HTML 含恶意 `<script>` 确保不执行、模拟纯 PM 散装文档与截图目录）及越界路径拒绝。

---

### WP6：存量轻量建档协议 + B 面冷启动双路径引导

1. **A 面协议补充（`.agents/skills/pm-studio/references/workflow.md`）**：
   - 增加「存量项目接入（轻量建档 + 按需懒接入）」标准流程：
     1. 调用 `project_adopt_scan` 1 次摸清存量资产（源码 / Axure / 纯 PM 目录）；若 `codegraph_available: true`，优先调用 CodeGraph 查清与本次需求相关的路由/组件依赖；
     2. 仅产出 3 份高密度基线进入 `pm/sources/`：**产品现状地图**（`implementation_evidence`/`project_document`，`domain: business`）、**存量设计 Token 基线**（`domain: ui`）、**文档与现状冲突拍板卡**（`decision-card`，0–3 张）；**严禁全量重写所有老页面 PRD 或重画不改的老页面**；
     3. 之后提需求按 `prd-feature` 仅把受影响的 1–2 页拉进原型画布改造；严禁修改原项目业务代码、严禁覆盖原 `docs/`。
2. **B 面「概览」冷启动双路径引导卡（[src/studio/overview_view.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/overview_view.mjs)）**：
   - 当项目尚无 PRD 且无原型（冷启动空项目）时，不再仅展示一排 `0`，而是在顶部展示清晰的双入口冷启动引导卡：
     - **路径 A：从 0 到 1 启动新产品**（一句话输入框 + 一键复制给外部宿主的开局指令）；
     - **路径 B：接入已有存量项目（源码 / Axure HTML / 历史文档）**（可选填写相对子目录，一键复制调用 `project_adopt_scan` 做 5 分钟轻量建档的指令）。
3. **测试验收**：在 [tests/project_studio.mjs](file:///Users/ldh/Downloads/project/PMStudio/tests/project_studio.mjs) 新增冷启动空项目测试，验证双路径引导卡渲染与指令生成。

---

## 4. 第三阶段：文档同步、全量门禁与真实 Chrome 验收（WP7 → WP8）

### WP7：版本升至 `4.6.0` 与文档同步
- `Cargo.toml` 与 `Cargo.lock`（仅更新 `pm-studio` 包自身版本，**严禁**新增/改动任何第三方 crate 依赖）升至 `4.6.0`；
- 更新 [README.md](file:///Users/ldh/Downloads/project/PMStudio/README.md)、[ROADMAP.md](file:///Users/ldh/Downloads/project/PMStudio/ROADMAP.md)、[docs/implementation.md](file:///Users/ldh/Downloads/project/PMStudio/docs/implementation.md)、`.agents/skills/pm-studio/SKILL.md` 及相关测试里的共享工具数量断言（50 → 51）。

### WP8：增量构建、原地升级 `demo` 与 8 张真实 Chrome 截图验收
1. **代码与测试全绿门禁（唯一 `target/`，独立 `PM_STUDIO_HOME`）**：
   - `cargo fmt --check`
   - `cargo clippy --locked --all-targets -- -D warnings`
   - `cargo test --locked`（含 WP0–WP5 全部新增单测）
   - `cargo build --locked`
   - 全部修改/新增 `.mjs` 与 `bridge.js` 通过 `node --check`
   - 全量四套 Node/Chrome 测试（`project_studio.mjs`、`workbench.mjs`、`canvas.mjs`、`browser_verification.mjs`）**0 failed**。
2. **原地无膨胀升级 `/Users/ldh/Downloads/project/demo`**：
   - `node .agents/skills/pm-studio/scripts/setup.mjs --root /Users/ldh/Downloads/project/demo --hosts deepseek-harness --binary /Users/ldh/Downloads/project/PMStudio/target/debug/pm-studio`
   - `--check` 通过（验证工具数 `51`、`version: "pm-studio 4.6.0"`、`demo/pm/` 无损）。
3. **8 张真实 Chrome 截图（存 `.tmp/v4-6-verify/`，逐张 `read_file` 目视检查后清理一切临时项目副本）**：
   - `01-overview-and-cold-start.png`（1440×900）：空项目冷启动双路径引导卡（`0→1` vs `存量项目接入`）；
   - `02-prd-inline-preview-card-and-collapsed-toc.png`（1440×900）：`demo` PRD 正文内嵌页面预览卡（无右侧常驻浮窗、目录可折叠、缩略图清晰无裂图）；
   - `03-prd-thumbnail-click-lightbox.png`（1440×900）：直接点击 PRD 内嵌预览缩略图弹出的全屏 Lightbox 遮罩；
   - `04-prd-true-dual-split-view.png`（1440×900）：点击「分屏看活原型」后目录自动折叠、呈现宽敞「左 PRD + 右纯页面活原型」真双屏；
   - `05-discovery-business-vs-ui-markdown-fixed.png`（1440×900）：新版调研页，展示 `业务调研 / UI 与样式` 分组切换、Markdown 正确渲染（零 `**` 裸露）及 UI 卡片内嵌参考图；
   - `06-canvas-chinese-layers-zero-flicker.png`（1440×900）：原型画布单页视图，左侧图层树展示中文语义名称（零裸 `div`）与显隐无闪烁切换；
   - `07-verify-and-review-cart.png`（1440×900）：验收页与变更篮抽屉回归确认无破坏；
   - `08-mobile-390-responsive.png`（390×844）：移动端 `scrollWidth === innerWidth === 390` 无溢出。
4. **磁盘、干净度与单实例核验**：
   - 输出 `du -sh /Users/ldh/Downloads/project/demo/.pm-studio`（< 50 MB）与 `du -sh .tmp/v4-6-verify`（< 20 MB）；
   - 输出 `cat ~/.pm-studio/recent.json`（零 `.tmp/` 污染）；
   - 如实记录 RQG 运行结果（环境缺 `tomllib` 不伪造通过）；
   - 在 `PM_STUDIO_PORT=61907` 原地重启单实例 `pm-studio studio` 4.6.0 并校验 `/api/health`；不创建 git commit。

---

## 5. 验收核对矩阵

| 序号 | 验收项 | 通过标准 |
| :--- | :--- | :--- |
| 1 | PRD 与分屏提速 | 打开 PRD 走单次 `doc_bundle`（1 请求替代 9+ 串行）；插件态有缓存且启停立即失效 |
| 2 | 画布显隐零闪烁 | 切换图层显隐/锁定时 iframe `load` 次数为 0，刷新后原稿已落盘 |
| 3 | 图层树去 HTML 标签 | B 面图层树显示中文语义名称（导航栏/表格/按钮/容器/文本），原始标签仅悬停可见 |
| 4 | PRD 正文内嵌预览 + 真双屏 | 预览卡直接嵌在页面章节下、点图即弹 Lightbox、右侧不再常驻浮窗、目录可折叠且开分屏自动折叠 |
| 5 | 调研 Markdown 与业务/UI 分区 | 零 `**` 裸露；支持 `业务调研 / UI 与样式` 切换；支持 0-Token 上传 PNG/JPG/WebP 参考图（拒 SVG） |
| 6 | 3 PRD + 2 调研骨架与 4 门禁 | 4 条结构红线对新标准产物 Fail-Closed；历史旧项目与自由文档仅 Warning 兼容放行 |
| 7 | 3 类存量扫描 `project_adopt_scan` | 源码（含 `.codegraph/` 探测）、Axure HTML（零 `eval` 纯静态解析）、纯 PM 目录全通过单测 |
| 8 | 空间与单实例红线 | `demo/.pm-studio` < 50 MB、`.tmp/v4-6-verify` < 20 MB、`recent.json` 纯净、单实例 4.6.0 在 61907 运行 |
