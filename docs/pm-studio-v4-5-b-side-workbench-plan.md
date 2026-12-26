# PM Studio v4.5.0 实施方案：A/B 分轨原则下的 B 面产品经理工作台整体升级与构建膨胀治理

> **状态**：定稿可执行方案（供 Engineer 按 WP0 → WP7 顺序实施，完成后由架构与产品侧逐项核验）  
> **目标版本**：`4.5.0`（当前基线 `4.2.0`，共享 CLI/MCP 工具保持 50 个零破坏兼容）  
> **前置基线**：[v4.2 方案](pm-studio-v4-2-ux-and-quality-plan.md)、[标准工作台方案](pm-studio-standard-workbench-plan.md)、[AGENTS.md](../AGENTS.md)

---

## 0. 核心定位与 A/B 分轨铁律

### 0.1 为什么要做 v4.5 整体升级
在真实项目（`/Users/ldh/Downloads/project/demo`）实测 v4.2 后暴露出两个本质问题：
1. **B 面范式错位**：当前 `调研 / 文档 / 原型 / 验收` 本质上是底层 4 组文件（`sources/*.md`、`artifacts/*.md`、`artifacts/*.html`、`manifest/rules.json`）的直出浏览器，大量 A 面机器细节（`R01-new-task-scene`、`web_fetch HTTP 200`、规则契约编译按钮、分散的派单条）直接泄露到给人看的界面，迫使 PM 自己跨 Tab 拼上下文。
2. **构建与空间膨胀**：`setup.mjs` 缺省会把完整源码拷入 `<项目>/.pm-studio/runtime/source` 并独立编译，导致每个接入项目永久残留 **416 MB** Rust `target/`；验收脚本整目录拷贝 `demo` 又将其放大为 **481 MB** 临时垃圾，且污染了用户真实 `~/.pm-studio/recent.json`。

### 0.2 A/B 严格分轨原则（本版最高纪律）

| 维度 | A 面（Agent-to-Agent 真值与协议层） | B 面（产品经理人类认知与决策工作台） |
| :--- | :--- | :--- |
| **服务对象** | 外部 AI 宿主（DSH / Claude Code / Codex）与自动化验收脚本 | 产品经理（角色：**主编 + 决策拍板官**） |
| **v4.5 改动策略** | **克制、向后兼容、零破坏**：既有 50 个 CLI/MCP 工具、`pm/` 真值目录、`manifests/`、`.rules.json`、`.evidence/`、M7/M4 边界全部保持稳定 | **整体完整升级**：重构信息架构、三层渐进披露、异步「评审变更篮」交接闭环与 5 个工作区交互 |
| **允许改动范围** | 仅 4 处外科手术式增强：① `setup.mjs` 空间治理；② `.evidence/` 截图通道与 `recent.json` 隔离；③ `src/doc.rs` 保存后自动静默编译规则契约 + 轻量快照 Diff 侧车；④ `workflow.md` 轻引导（老格式 100% 兼容） | `src/studio/*` 前端工作台与对应只读/UI 适配接口全量升级 |
| **红线约束** | **严禁**删除或破坏已有 MCP 工具入参/出参；**严禁**在用户项目执行 `git init`；**严禁**让 B 面批注/签收越权篡改 M4 机器验证通过状态 | **严禁**在 L1 默认视图暴露英文代码 ID（如 `R01-*`）、HTTP 状态码、JSON 键名、文件系统相对路径 |

### 0.3 全站 B 面信息披露三层铁律（L1 / L2 / L3）

| 层级 | 受众与认知目标 | 默认展现 | 允许出现的内容 | 禁止出现的内容 |
| :--- | :--- | :--- | :--- | :--- |
| **L1 决策与结论层** | PM 3 秒扫一眼即可判断下一步 | **默认展开** | 中文业务标题、一句话结论、采纳/创新摘要、业务状态徽章（`待拍板` / `已签收` / `有变更`）、页面缩略图 | 英文规则 ID、文件路径、HTTP 状态码、JSON 字段、技术错误码 |
| **L2 业务详情层** | PM 30 秒细读、对照与 0-Token 精修 | **正文区 / 点击展开 / 浮层** | 两段式 PRD 正文（全局层 + 页面级 User Story）、调研对比与取舍理由、全屏可缩放原型 Lightbox、分屏活原型对照 | 爬虫原始抓取日志、Playwright 原始 JSON 指标 |
| **L3 A 面证据与调试层** | 防幻觉溯源、AI 协议核对、排错 | **默认折叠进抽屉 / 右上「引擎 / 调试」** | `R01-*`、`.rules.json`、原始 URL 与 `HTTP 200` 抓取时间、DOM 选择器、任务状态机与运行诊断 | 严禁直接裸露在 L1 主卡片上 |

---

## 1. 全局硬性构建与磁盘空间红线（Engineer 必须逐条遵守）

> 实测基线：`PMStudio/target` = 4.5 GB、`demo/.pm-studio` = 473 MB（其中 `runtime/source/target` = 416 MB）、`.tmp/v4-2-verify` = 481 MB。本轮必须彻底根治，并杜绝再次复发。

1. **全仓唯一 Cargo Target**：整个开发、测试、Clippy、构建全程只能复用 `/Users/ldh/Downloads/project/PMStudio/target` 增量缓存。**严禁**执行 `cargo clean`、**严禁**新建第二个 `CARGO_TARGET_DIR`、**严禁**在仓库外或测试目录里触发 `cargo install --path`。
2. **原地替换升级 `demo`**：升级 `/Users/ldh/Downloads/project/demo` 必须且只能使用 `--binary /Users/ldh/Downloads/project/PMStudio/target/debug/pm-studio`，直接原地替换 `demo/.pm-studio/runtime/bin/pm-studio`，并清理历史残留的 `demo/.pm-studio/runtime/source`。
3. **测试与截图脚本双隔离**：
   - 严禁整目录拷贝包含 `.pm-studio/runtime/source` 或 `target` 的项目到 `.tmp/`；构造测试夹具时必须排除 `runtime/source`、`target`、`node_modules`。
   - 所有测试与 Chrome 截图脚本必须显式注入独立 `PM_STUDIO_HOME=<临时目录>`，**绝对禁止**写入用户真实的 `~/.pm-studio/recent.json` 或接管用户真实监听端口。
   - 截图验收完成后，只保留最终 7 张 PNG 与 `README.md`，**必须删除** `.tmp/` 下的临时项目副本。
4. **交付磁盘门禁（写入验收报告）**：
   - `du -sh /Users/ldh/Downloads/project/demo/.pm-studio` 必须 **< 50 MB**；
   - `du -sh /Users/ldh/Downloads/project/PMStudio/.tmp/v4-5-verify` 必须 **< 20 MB**；
   - `~/.pm-studio/recent.json` 中不得包含任何 `.tmp/` 路径。

---

## 2. 分阶段实施包（WP0 → WP7）

### WP0：止血修复、构建膨胀根治与基线清理（前置必做）

**目标**：先解决已确认的 3 个硬伤（空间膨胀、`.evidence/` 裂图、`recent.json` 污染），建立干净的回归基线。

1. **根治 `.agents/skills/pm-studio/scripts/setup.mjs` 单项目 416 MB 膨胀（含缓存防陈旧规则）**：
   - 优先级顺序：`--binary`（**最高优先，始终按实传二进制 SHA256 安装并覆盖项目内 `bin/pm-studio`，绝不命中旧缓存**）→ 本机共享版本缓存（`~/.pm-studio/cache/bin/pm-studio-<version>-<source_rev_short>`，**仅当源码目录工作区干净且 `version + HEAD SHA` 完全匹配时才复用**；dirty 源码树绝不误复用旧缓存）→ `--source` / 自动源码构建。
   - 当必须从源码构建时：
     - 将 `CARGO_TARGET_DIR` 定向到本机共享编译目录（`~/.pm-studio/cache/cargo-target`，或若环境变量已显式指定则沿用），**严禁**在 `<project>/.pm-studio/runtime/source/target` 生成编译产物；
     - 安装完成后将编译出的单一可执行文件原子写入 `<project>/.pm-studio/runtime/bin/pm-studio`（约 33 MB），若源码树干净则同步写入本机共享版本缓存；
     - **安装成功后立即清理项目内临时目录 `<project>/.pm-studio/runtime/source`**（若为旧版残留的 `runtime/source` 也在非 `--check` 升级时一并清理），确保任意项目 `.pm-studio/` 稳定 < 50 MB。
   - 补充单测验证：升级时旧 `runtime/source` 被清理；同版本 clean 源码复用缓存不重编；显式 `--binary` 或 dirty 源码绝不被旧缓存污染。
2. **修复 PRD 右侧「当前页面联动」与浮窗裂图（三重根因一次根治）**：
   - [src/studio.rs](file:///Users/ldh/Downloads/project/PMStudio/src/studio.rs#L173-L180)：取消 `screenshots` 的 `.take(24)` 截断（改为上限 128 并对当前最新 `reports` 中的 `.evidence/` 优先排序，避免旧报告挤掉新图）。
   - [src/studio/projects.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/projects.mjs#L229-L235) 与 `readShot`（[L293-L299](file:///Users/ldh/Downloads/project/PMStudio/src/studio/projects.mjs#L293-L299)）：
     - 将 `report.evidence_digests` 中全部合法 PNG 一并收录进 `shots` Map（不再漏掉超过前 24 张的图）；
     - 新增专用 `evidenceAsset(root, name)` 校验函数（替代直接复用 `catalog.mjs` 的 `asset`）：仍严格禁止 `..`、符号链接逃逸、越出 `<dataRoot>/artifacts/`、以及非 `.png` 文件，但**显式放行单一隐藏目录段 `.evidence`**（其余 `.git`、`.cache`、`.pm-studio` 等隐藏段仍全部拒绝）。
   - 补充测试：项目内 `pm/artifacts/.evidence/proto-xxx/shot.png` 经 `/shot/:key/:hash` 返回 `200 image/png` 且魔数校验通过；非法 `../` 或 `.git/x.png` 仍返回 400/403。
3. **修复 `recent.json` 污染与发现隔离（双出口同时拦截）**：
   - [src/studio/projects.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/projects.mjs#L18-L68)：在 `recent()`、`remember()`、`registerRoots()`、`projectList()` 中自动过滤位于 `/.tmp/` 或 `/tmp/` 临时路径且未显式通过命令行指定的残留项（保留真实项目路径）。
   - [src/studio/discovery.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/discovery.mjs)：在宿主会话发现归并路径时同样跳过 `/.tmp/` 与系统临时目录下的测试项目，防止曾打开过 `.tmp/` 夹具的宿主历史会话把假项目重新扫回控制台。
   - 清理本机当前残留：`~/.pm-studio/recent.json` 移除 `/Users/ldh/Downloads/project/PMStudio/.tmp/v4-2-verify/screenshot-project`；删除 `/Users/ldh/Downloads/project/PMStudio/.tmp/v4-2-verify`；删除 `demo/.pm-studio/runtime/source`。

---

### WP1：A 面克制增强——静默契约同步、快照 Diff 侧车与变更篮后端支撑

**目标**：在不破坏任何现有 50 个 MCP/CLI 工具契约的前提下，为 B 面提供「保存即编译契约」「无 Git 污染的精准增量 Diff」「项目级评审变更篮持久化」三大底层能力。

1. **保存 PRD 自动静默编译规则契约（[src/doc.rs](file:///Users/ldh/Downloads/project/PMStudio/src/doc.rs)）**：
   - 在 `doc_edit_ui`（仅人工工作台写入入口，不影响 AI 侧已有行为）成功写入 Markdown 后，自动检查该项目是否已有对应或可推导的 `.rules.json` 规则契约路径（或 PRD 正文含 `[Rxx]` 规则锚点）：
     - 若存在绑定规则契约，后台静默执行 `doc_compile_contract(write: true)`，在返回值中附带 `contract_sync: { synced: bool, path, rule_count, warning }`；
     - 若编译失败（例如用户临时把某条规则写残），**不回滚用户的 PRD 保存**，而是返回 `contract_sync.warning` 由 B 面轻量提示修复，绝不阻断人工编辑。
2. **轻量快照基线与精准 Diff（零 `git init`，复用 `.pm-studio/docs/<hash20>/` 侧车）**：
   - 在 `.pm-studio/docs/<hash20>/sync-baseline.json` 中记录上次同步给 AI（或首次由 B 面打开）时的文本快照 `{ schema_version: 1, captured_at, digest, text }`。
   - 新增 Studio 内部 UI 命令（仅供 `server.mjs`/`projects.mjs` 调用，**不增加**对外 MCP 工具数量）：
     - `studio-doc-diff`：对比当前 PRD 与 `sync-baseline.json`，按章节锚点输出结构化变更摘要 `{ changed_sections: [{ anchor, title, hunks: [{ before, after }] }], added_lines, removed_lines, has_diff }`；
     - `studio-doc-baseline-reset`：在用户完成「打包同步给 AI」或手动确认「忽略草稿差异」后，将当前文本推进为新基线。
3. **项目级评审变更篮侧车（`.pm-studio/review-cart.json`）**：
   - 存放位置：`<project>/.pm-studio/review-cart.json`（不进 `artifacts/`、不污染 M1 修订，且已在 `.gitignore` 忽略 `.pm-studio/` 或仅本地工作态）。
   - 存储 5 类由 PM 在 B 面产生的待同步条目（仅记录引用与意图，不修改 M4 验收状态）：
     - `prd_diff`（自动由 `studio-doc-diff` 实时投影，不重复存储大文本）；
     - `prd_comment`（来自 `doc_edit_ui` 批注或轻批注，含章节标题、锚点、批注正文）；
     - `decision_choice`（调研/概览中 PM 拍板的选择项、理由，或「加入下轮补研清单」的补研问题）；
     - `prototype_note`（画布待处理标注或原型审阅意见，含画板名与中文摘要）；
     - `verify_reject`（验收页勾选的快捷问题标签 + 修改意见，含关联规则/页面中文名）。
   - 新增 Studio UI 内部接口（挂载在 `src/studio/projects.mjs` 的 `fields` 白名单，走本地回环）：
     - `review_cart_read`、`review_cart_add`、`review_cart_remove`、`review_cart_clear`、`review_cart_pack`；
     - `review_cart_pack` 负责：
       1. 将勾选的全部条目拼装为一份**高密度、结构化、按 A 面定位索引（文件 + 锚点/选择器 + Diff + 决策结果 + 验收问题）组织的交接清单**；
       2. 写入 **1 条** 聚合的 `workbench_requests`（`kind: "workbench"`, `source_plugin: "pm-workbench"`, `target` 携带变更清单摘要与 `.pm-studio/handoffs/<id>.md` 完整变更单路径）；
       3. 自动推进已打包文档的 `sync-baseline.json` 并清空已打包条目；
       4. 返回 `{ request, handoff_file, prompt }`，供 B 面一键复制发给 DSH / Claude Code / Codex。
4. **内置项目 Tab 注册与静态资源白名单同步（[src/workbench.rs](file:///Users/ldh/Downloads/project/PMStudio/src/workbench.rs#L1170-L1190)、[src/studio/slots.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/slots.mjs#L7-L12)、[src/studio/server.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/server.mjs#L10-L30)）**：
   - 归属清晰：不新增可禁用导致空壳的冗余核心插件，直接在内置核心工作区视图中注册 `overview` 项目 Tab（`id: "overview"`, `title: "概览"`, `slot: "project-tab"`, `entry: "builtin:pm-overview"`, `order: 5`），置于 `调研(10) / 文档(20) / 原型(30) / 验收(40)` 之前；同步更新 `src/workbench.rs` 中 `pm-discovery` 的描述文案（去除旧版「三级置信度调研」措辞）。
   - **`src/studio/server.mjs` 白名单必改**：将新增的 `/overview_view.mjs`、`/review_cart.mjs`、`/lightbox.mjs` 显式加入 `assets` 路由表（否则即使 `build.rs` 打包也会返回 404）。
   - `defaultProjectPage(data)` 改为默认进入 `'overview'`（老路由 `docs` / `discovery` / `designs` / `verify` / `tasks` / `review` / `knowledge` / `events` 100% 兼容）。

---

### WP2：B 面全局骨架——「评审变更篮（Review Cart）」与「概览：本轮简报 & 待我拍板」

**目标**：让 PM 打开项目 3 秒内知道“AI 干了什么、哪几个分歧等我拍板、哪几个页面等我验收”，并将全站所有异步修改收口到一个统一的 PR-Review 式变更篮。

1. **新增 `src/studio/review_cart.mjs`（全局评审变更篮组件，取代散落各处的即时弹窗派单）**：
   - **顶栏常驻胶囊**：位于 `project-bar` 右侧工具区（「引擎 / 调试」左侧），显示 `变更篮 (N)`；当 `N > 0` 时高亮提示（无感呼吸态，不刺眼）。
   - **侧滑抽屉（Drawer）**：
     - 按类别分组展示当前待同步给 AI 的全部改动：`已拍板决策`、`PRD 改动与批注（可展开精确 Diff 预览）`、`原型标注`、`验收修改意见`、`待补研问题`；
     - 每条支持勾选/取消勾选、删除单条、或点击直达来源位置；
     - 底部单一主按钮：**「打包同步给 AI（生成交接单）」** → 调用 `review_cart_pack` → 在抽屉内直接展示清晰的一键复制指令（并标明详细 Diff 已写入 `.pm-studio/handoffs/<id>.md`，AI 按需读取，极大节省 Prompt Token）。
   - **保留并简化 `handoff_bar.mjs`**：仅用于第三方插件直接派单或打包后的非阻塞确认条，不再每点一次批注/打回/补研就弹遮挡条打断审阅流。
2. **新增 `src/studio/overview_view.mjs`（项目首屏：本轮简报 & 待我拍板）**：
   - **模块 1：本轮项目简报条（L1 一屏总览）**
     - 用纯中文呈现当前交付成熟度：调研结论数（含待拍板数）、PRD 规则覆盖率、原型页面数、验收签收进度（如 `待拍板 2 项 · 待签收 3 项 · 已通过 8 项`）；
     - 若存在相对上次基线的文档/原型变更，显示「本轮变更提示」与直达按钮。
   - **模块 2：待你拍板（Decision Inbox）**
     - 自动聚合所有 `status === 'proposed'` 的模型先验推断与待定决策；
     - 每条展示为**「选择题决策卡」**（详见 WP3），PM 在概览页即可直接点选方案完成拍板（直接落盘 `record_decide` 并可选记入变更篮，促使下轮 AI 同步更新 PRD 与原型）。
   - **模块 3：待你验收（Signoff Queue）**
     - 展示尚未签收的核心交付物与页面缩略图（走 `.evidence/` 修复通道），点击缩略图直接打开 **Lightbox 放大审阅**，无需跳转即可预览并签收/提意见。
   - **模块 4：页面快捷地图（Page Strip）**
     - 横向卡片列出当前原型的全部画板（中文画板名 + 真实缩略图），每张卡片提供两个直达入口：`看这页 PRD`（直接跳到 PRD 对应页面章节）与 `打开画布`。

---

### WP3：调研工作区 B 面重构（`src/studio/discovery_view.mjs`）

**目标**：彻底告别“三栏爬虫日志流水账”，用产品经理熟悉的「调研对象 → 核心结论 → 复用/创新及理由 + 论文脚注式溯源」呈现。

1. **主视图重构为「调研与设计决策卡」列表 + 顶部轻量筛选胶囊**：
   - 顶栏筛选：`全部` / `待拍板 (N)` / `参考外部规范` / `已确认事实`（默认优先置顶 `待拍板`，其次按主题展示，移动端与桌面端均自然流式布局，告别窄三栏挤压）。
   - **每张卡片的 L1/L2 结构（严格过滤爬虫日志）**：
     - **头部（L1）**：中文主题标题 + 语义可信度徽章（`已确认事实` 绿 / `参考外部规范` 蓝 / `AI 推断 · 待拍板` 琥珀）+ 状态；
     - **正文（L2 结构化提取 + 老数据智能清洗）**：
       - **调研对象**：从记录提取引用的产品/规范名（如 `Ant Design Table 规范`、`IBM Carbon DataTable`），自动剥离裸 URL 与 `经 web_fetch 实际打开 ... (HTTP 200)` 机器前缀；
       - **核心结论**：提炼给 PM 看的业务/交互要点（2–4 条短句，无代码腔）；
       - **本次做法（复用 / 创新与理由）**：突出显示本项目的落地取舍与 `rationale`；
     - **底部「论文脚注式」L3 抽屉（默认折叠）**：
       - 仅当 PM 点击 `查看原始依据（来源链接与抓取校验）` 时展开：显示完整来源 URL（可外链打开）、采集时间、原始正文全文与验证状态，**既彻底净化 B 面阅读体验，又 100% 保留 A 面防幻觉依据**。
2. **「AI 推断 · 待拍板」卡片升级为选择题决策卡**：
   - 若记录正文包含结构化选项（如 `方案 A / 方案 B / 推荐理由` 段落，见 WP6 轻引导），自动解析渲染为单选方案卡片，高亮显示 `AI 推荐` 标签与推荐理由；
   - 若为旧版无预设选项的记录（向后兼容 `demo` 现有记录），提供清晰的三选一决策卡：
     1. **采纳当前推荐方案**（直接写入 `record_decide: accept`）；
     2. **改用其他方案**（展开一行输入框写明 PM 决策，写入 `supersede` 并自动加入变更篮，驱动下轮 AI 按新决策更新 PRD 与原型）；
     3. **暂不拍板，加入下轮补研清单**（诚实加入右上角「变更篮」，明确说明“下次同步给 AI 时联网补研”，**移除**伪装成一键实时执行的「派单向外补研」按钮）。
3. **移除底部重复的「已拍板决策与来源清单」冗余表格**：通过顶部筛选胶囊即可查看全部记录，点击卡片内 `查看完整记录` 仍可进入 `record` 详情页。

---

### WP4：PRD 工作区 B 面重构（`src/studio/prd_view.mjs`）

**目标**：把 PRD 从“满屏按钮的表单切片工具”升级为“层级分明、点击即改、与活原型实时对照的连续产品规格书”。

1. **单 PRD 直达与多文档轻量切换（消除多余列表页）**：
   - 当项目只有 1 份主 PRD（或已明确主 PRD）时，点击顶栏「文档」**直接打开该 PRD 的阅读与编辑视图**，不再先经过只有 1 行卡片的“文档列表页”；
   - 若项目存在多份文档，在 PRD 顶栏左侧提供轻量的「切换文档 (N)」下拉菜单（并保留查看全部文档清单的入口），既满足“单 PRD 直达”又兼容多文档项目。
2. **视觉层级重构（真正体现大块套小块）**：
   - 解析 Markdown 标题级别 `H1` / `H2` / `H3` / `H4`：
     - `H2` 作为一级主章节容器卡片（区分「全局业务与规则」区与「页面级规格」区）；
     - `H3` 嵌套渲染在对应 `H2` 内部（带左侧引导竖线与微缩进），如某页面的 `用户故事 (User Story)`、`页面交互与字段`、`规则与异常边界`；
     - `H4` 作为轻量小节标题置于 `H3` 内；
   - 左侧目录树（Outline）同步缩进展示 `H2 > H3`，支持折叠展开、标注该章节关联的画板图标与未同步修改圆点。
3. **清理视觉噪音 & 隐藏 A 面编译操作**：
   - **彻底移除**顶栏「一键生成/更新规则契约」按钮；保存 PRD 后由 WP1 后台静默编译，仅在顶栏用轻量状态文字反馈（如 `规则契约已自动同步 · 10 条规则` 或异常提示）；
   - **彻底移除**每个章节常驻的 5 个操作按钮（`编辑 / 新增子节 / 锁定 / 批注 / ⌘I 派单给 AI`）；
   - 每个章节/段落默认干净无边框干扰；鼠标悬停或聚焦时，右上角仅浮现 2 个极轻图标按钮：`加批注`（写入批注并自动加入右上角变更篮）、`锁定（禁止 AI 改写）`；
   - 将当前「人类阅读视图 / AI 契约视图」切换保留在顶栏右上角极轻分段开关中（默认永远为人类阅读视图，AI 契约归属 L3 查阅态）。
4. **Typora 风格轻量「点击块原地编辑」（0-Token 连续精修）**：
   - 在文档正文区，PM **无需先点“编辑”按钮**——直接点击任意段落/章节正文区域（或双击，避免误触链接/折叠块），该块即刻原地切换为清爽的无框等宽/正文编辑态；
   - 支持 `⌘S` / `Ctrl+S` 或失焦自动保存（调用既有 `doc_edit_ui`），保存瞬间恢复富排版视图（含离线 Mermaid 渲染与规则标签着色）；
   - 规则锚点 `[R01]`、Mermaid 代码块、表格采用**显式保护提示**（点击表格/Mermaid 块弹出独立的小型源码/单元格编辑区，避免破坏语法）；
   - 任何与 `sync-baseline.json` 相比有改动的段落，左侧显示细蓝色变更竖条（类似 IDE Gutter Diff），同时右上角「变更篮」数字自动 `+1`。
5. **右侧「当前页面联动」修复与升级（支持 Lightbox + 分屏纯页面活原型）**：
   - 缩略图走 WP0 修复后的 `.evidence/` 通道，彻底消灭裂图；
   - 当左侧滚动到某个页面级章节（匹配画板名或 `data-board` / 文件名映射）时，右侧联动卡自动切换为该页面；
   - 提供两个真实好用的对照动作：
     1. **放大预览（Lightbox）**：弹出清晰大图浮层；
     2. **分屏对照活原型（Split-Pane Toggle）**：顶栏或联动卡点「分屏看原型」后，右侧展开可调节宽度的实时交互预览栏——**必须加载画布预览服务返回的纯页面预览 URL（即 `preview` 基址 + 当前 `board.file`，不含 Figma 式三栏编辑壳）**，避免窄分屏里被画布工具栏挤爆；同时在页面切换/销毁时严格调用 `releaseCanvas` 释放画布进程引用，并保持 `server.mjs` 的 `frame-src http://127.0.0.1:*` 仅放行本机回环。

---

### WP5：验收工作区 B 面重构（`src/studio/verify_view.mjs`）

**目标**：让 PM 在一个界面里全中文看懂“交付了什么、对照 PRD 对不对、页面长什么样”，直接放大看图、直接签收或提意见入篮。

1. **全中文业务主标题、短标题提取规则与旧文案清理**：
   - 规则覆盖矩阵、待验收列表、页面清单的主标题全部优先使用中文业务短标题：
     - **规则中文短标题优先级**：① PRD 中对应 `[Rxx]` 锚点所在标题行的中文文本（剥离 `[Rxx]` 前缀）；② 若无则提取 `rule.decision` 首句并裁剪至 ≤ 24 字；③ 仅前两者皆空时才回退 ID；
     - 页面优先展示画板中文名，产物优先展示文档/原型中文标题；
   - `R01-new-task-scene`、`proto-work-watch`、`final2-layout-001` 等机器 ID 全部退居 L3 灰底技术角标或折叠进「查看机器审计与用例详情」抽屉；
   - **清理历史残留文案**：同步替换 [src/studio/verify_view.mjs:781](file:///Users/ldh/Downloads/project/PMStudio/src/studio/verify_view.mjs#L781) 中「尚无 rule_contract 规则，先到 PRD 一键生成规则契约」等旧提示，改为「尚无已同步的业务规则，保存含规则条款的 PRD 后将自动同步」；
   - 机器自检结果（布局、可访问性、交互、视觉审计）浓缩为顶部的**一行健康摘要徽章**（如 `布局无溢出 ✓ · 交互链路 6/6 ✓ · 视觉反作弊 ✓`），点击才展开详细机器报告（L3）。
2. **零跳转内联对照 + 全屏可缩放原型 Lightbox（新增共用模块 `src/studio/lightbox.mjs`）**：
   - 每张验收卡片内部直接并排或折叠展开两块真实依据（**不再要求 PM 跳去 PRD Tab 或原型 Tab**）：
     - **关联 PRD 规格片段**：直接按规则锚点或页面名从当前 PRD 抽取对应中文条款与 User Story 原地展示；
     - **页面实拍 / 原型缩略图条**：直接展示关联页面的真实 PNG 缩略图（走 `.evidence/` 通道），点击任意缩略图拉起全屏 **Lightbox 审阅浮层**；
   - **Lightbox 审阅浮层能力**：支持鼠标滚轮/按钮缩放（50% / 100% / 150% / 适应屏幕）、左右键切换同产物各页面截图、一键「在画布中微调（0-Token 精修）」，且浮层底部直接可点 `通过` 或 `有问题，提意见`。
3. **清晰的确定性验收动作（不强塞伪选择题）**：
   - 每个待验收交付物/页面提供两类直接动作：
     - **「确认通过（签收）」**：直接调用 `artifact_signoff(decision: "approve")`；
     - **「需修改（打回）」**：展开轻量意见区，提供**快捷问题标签多选**（`布局/间距不对`、`文案/字段不符 PRD`、`缺少交互状态`、`视觉风格偏离`、`功能缺失`）+ 自由补充说明；提交后调用 `artifact_signoff(decision: "reject")` **并自动加入右上角「变更篮」**，不再每打回一条就强弹唤醒条打断连续审阅。

---

### WP6：A 面轻引导与文档同步（零破坏、向后兼容）

1. **更新 `.agents/skills/pm-studio/references/workflow.md`（仅增加轻引导，不破坏老格式）**：
   - **PRD 结构建议**：推荐 Agent 生成两段式 PRD（前半部「全局业务与核心规则/状态机」，后半部「按画板/页面组织的 User Story + 页面交互 + 规则引用」），让 B 面层级嵌套与页面联动达到最佳效果；
   - **调研与推断记录建议**：推荐 Agent 在 `sources/*.md` 正文开头用清晰中文小节写出 `调研对象`、`核心结论`、`本次做法（复用/创新及理由）`，将 `web_fetch` URL 与原文摘录放在 `原始依据` 小节；对 `model_inference` 建议给出 `可选方案（方案 A / 方案 B）` 与 `推荐方案及理由`，方便 B 面渲染为选择题决策卡；
   - 明确声明：旧版记录与文档仍 100% 兼容，不强制迁移历史项目。
2. **更新版本号与项目文档**：
   - `Cargo.toml`（及 `Cargo.lock` 仅更新 `pm-studio` 包自身版本号，**严禁**新增或变动任何第三方依赖，继续 `--locked`）升至 `4.5.0`；
   - 同步更新 [README.md](file:///Users/ldh/Downloads/project/PMStudio/README.md)、[ROADMAP.md](file:///Users/ldh/Downloads/project/PMStudio/ROADMAP.md)、[docs/implementation.md](file:///Users/ldh/Downloads/project/PMStudio/docs/implementation.md)，记录 v4.5.0 B 面升级与空间治理结果。

---

### WP7：增量构建、无膨胀升级 `demo` 与真实 Chrome 验收

1. **严格按第 1 节构建红线执行构建与测试**：
   - 仅使用主仓库唯一 `target/` 运行：
     - `cargo fmt --check`
     - `cargo clippy --locked --all-targets -- -D warnings`
     - `cargo test --locked`（覆盖 WP0–WP5 新增单测，含 `setup.mjs` 空间清理、`.evidence/` 通道、`doc_edit_ui` 自动编译契约、`sync-baseline` Diff、`review_cart_pack`）
     - `cargo build --locked`
   - Node / Chrome 测试套件全部运行并全绿（含新增 `overview`、`review_cart`、`lightbox`、`.evidence/` 缩略图、Typora 块编辑断言），全部使用独立 `PM_STUDIO_HOME=<tmp>`；
   - **明确同步历史测试断言**：[tests/project_studio.mjs](file:///Users/ldh/Downloads/project/PMStudio/tests/project_studio.mjs) 与 [tests/workbench.mjs](file:///Users/ldh/Downloads/project/PMStudio/tests/workbench.mjs) 中涉及旧 UI 的断言（如 `FALLBACK_PROJECT_TABS` 4 项、`.discovery-board`、`派单向外补研`、`一键生成/更新规则契约`）须按 v4.5 新交互同步更新，但**严禁删弱**任何安全边界、路径隔离、锁定保护或 A 面协议测试。
   - 对全部修改/新增的 `.mjs` 执行 `node --check`。
2. **原地无膨胀升级 `/Users/ldh/Downloads/project/demo`**：
   - 执行 `node .agents/skills/pm-studio/scripts/setup.mjs --root /Users/ldh/Downloads/project/demo --hosts deepseek-harness --binary /Users/ldh/Downloads/project/PMStudio/target/debug/pm-studio`；
   - 执行 `--check` 校验配置一致；确认 `demo/pm/` 业务文件零丢失；
   - 在原监听端口原地重启单实例 `pm-studio studio`（不另开新端口，不留冗余实例）。
3. **7 张真实 Chrome 截图与逐张目视检查（存放在 `.tmp/v4-5-verify/`，仅保留截图与 `README.md`，删除所有临时项目副本）**：
   - `01-overview-briefing-and-decision-inbox.png`（1440×900）：项目首屏「概览」，展示本轮简报、选择题待拍板卡、页面快捷地图（真实 `.evidence/` 缩略图无裂图）与右上角「变更篮」胶囊；
   - `02-discovery-synthesis-and-footnote-drawer.png`（1440×900）：新版「调研」工作区，展示「调研对象 → 核心结论 → 复用/创新及理由」+ 轻量化可信度徽章 + 展开一条论文脚注式 L3 原始依据抽屉（主卡片无 `web_fetch HTTP 200`）；
   - `03-prd-nested-hierarchy-and-inline-edit.png`（1440×900）：新版「PRD」工作区，展示 H2/H3/H4 视觉嵌套、点击块原地编辑态、无「一键生成规则契约」与无每段 5 按钮噪音、右侧联动缩略图正常加载；
   - `04-prd-live-prototype-split-view.png`（1440×900）：PRD 与活原型分屏对照视图；
   - `05-verify-chinese-titles-and-lightbox.png`（1440×900）：新版「验收」工作区，全中文主标题 + 内联 PRD 片段 + 打开全屏可缩放原型 Lightbox 浮层；
   - `06-review-cart-drawer-and-diff-pack.png`（1440×900）：展开右上角「变更篮」抽屉，展示聚合的拍板/PRD 增量 Diff/批注/验收打回，以及一键打包交接指令；
   - `07-mobile-390-responsive.png`（390×844）：移动端视口无横向溢出（`scrollWidth === innerWidth === 390`）。
4. **硬性磁盘与干净度核验**：
   - 输出 `du -sh /Users/ldh/Downloads/project/demo/.pm-studio`（要求 < 50 MB）；
   - 输出 `du -sh /Users/ldh/Downloads/project/PMStudio/.tmp/v4-5-verify`（要求 < 20 MB）；
   - 输出 `cat ~/.pm-studio/recent.json`（确认无 `.tmp/` 路径）；
   - 尝试按 `AGENTS.md` 执行 RQG，若本机 Python 环境仍缺 `tomllib` 则如实记录日志，不伪造通过。
   - **不创建 git commit**，保留工作树供复核。

---

## 3. 验收标准清单（Review 核对口径）

| 序号 | 验收项 | 通过标准 |
| :--- | :--- | :--- |
| 1 | A 面零破坏 | 50 个共享 CLI/MCP 工具签名与行为回归全绿；旧 `demo` 项目数据无需手工迁移即可完整打开 |
| 2 | `.evidence/` 缩略图根治 | PRD 联动卡、概览页、验收页全部正常加载 `.evidence/` 下 PNG，零裂图、零 500 |
| 3 | 控制台项目列表纯净 | `recent.json` 无 `.tmp/` 污染，控制台仅显示真实 `demo` 项目 |
| 4 | 空间与构建红线 | `demo/.pm-studio` < 50 MB；`.tmp/v4-5-verify` < 20 MB；全程仅复用主仓库单一 `target/` |
| 5 | B 面三层信息纪律 | 7 张截图 L1 默认卡片中零英文规则 ID 主标题、零 `web_fetch HTTP 200` 裸露、零「一键生成规则契约」按钮 |
| 6 | PRD 连续编辑与嵌套 | H2/H3/H4 层级清晰；点击块原地编辑后静默同步规则契约，左侧出现 Diff 竖条且计入变更篮 |
| 7 | 统一变更篮交接闭环 | 拍板、PRD Diff、批注、验收打回全部汇聚于右上「变更篮」，一键生成结构化交接单并推进基线 |
| 8 | 验收零跳转与分流 | 开放分歧用选择题决策卡；验收用内联 PRD + 可缩放 Lightbox + 快捷问题标签打回 |

---

## 4. 断点交接实查清单（2026-12-20，供接续引擎直接续跑）

> 前一引擎已完成 **WP0 → WP6 全部代码与文档修改**，并在 WP7 调试最后一个 Node/Chrome 测试时中断。接续引擎**禁止推倒重来或重做 WP0–WP6**，请直接按以下实查清单完成收尾闭环。

### 4.1 已验证完成项（勿重复改动）
- **Rust 全套门禁已通过**：`cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked`（**114 passed / 0 failed**），版本已升至 `4.5.0`，`target/debug/pm-studio` 已增量编出。
- **JS 语法已通过**：`src/studio/*.mjs`（含新增 `overview_view.mjs`、`review_cart.mjs`、`lightbox.mjs`、`evidence_asset.mjs`）及 `setup.mjs` 全部通过 `node --check`。
- **WP0 空间与路径止血已落地**：`demo/.pm-studio` 已降至 **43 MB**（`runtime/source` 已清）；`~/.pm-studio/recent.json` 仅含 `/Users/ldh/Downloads/project/demo`；`.tmp/v4-2-verify` 已删除。
- **WP6 文档已更新**：`workflow.md`、`README.md`、`ROADMAP.md`、`docs/implementation.md` 已同步 4.5.0 说明（但需等 WP7 真实截图与 `.tmp/v4-5-verify/README.md` 落盘后再核对数据一致）。

### 4.2 待接续完成的 6 项问题（按顺序逐项闭合）
1. **彻底修复 `prd_view.mjs` 连续编辑摘要竞态并清理临时调试代码**：
   - 失败用例：`tests/project_studio.mjs:1330`（`v4 WP5: PRD 0-token edit, lock, comment pin, command dispatch and AI review bar; discovery confidence board`）。
   - 实查根因（见 `.tmp/v4-5-work/run4/debug4.tap`）：受保护表格保存后紧接着点击编辑 `R02` 章节时，`doc_edit` 偶发携带过期 `expected_digest` 返回 `400 expected_digest 已过期`，导致 `.prd-section[data-anchor="R02"].prd-has-diff` 超时。前一引擎在中断前刚修改了 `src/studio/prd_view.mjs`（增加 `beginEdit` 等待 `!outline?.file_digest`），需验证并在必要时加固：`saveProtectedBlock`/`saveCell`/`saveEdit` 在保存前先 `await settled()`、保存成功后立刻同步 `outline.file_digest = result.file_digest`（或 `openEditor` 仅在无在途 `loadTask` 且 `outline.file_digest` 最新时打开）。
   - **必清残留**：移除 [tests/project_studio.mjs](file:///Users/ldh/Downloads/project/PMStudio/tests/project_studio.mjs#L1458-L1479) 中前一引擎遗留的临时 `DEBUG_TRACE` 调试代码。
2. **重新增量编译并全绿通过全部测试套件**：
   - 修改 `src/studio/*.mjs` 后必须重新 `cargo build --locked`（`build.rs` 会把 `src/studio/*` 编入二进制），复用唯一 `target/`（严禁 `cargo clean`）。
   - 使用独立 `PM_STUDIO_HOME=<临时目录>` 跑全量 `tests/workbench.mjs`、`tests/project_studio.mjs`、`tests/canvas.mjs`、`tests/browser_verification.mjs`，确保 **0 failed**；同时复核 `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked`。
3. **原地升级 `/Users/ldh/Downloads/project/demo` 至 `4.5.0`**：
   - 当前实测 `demo/.pm-studio/runtime/bin/pm-studio --version` 仍为 `4.2.0`。
   - 执行 `node .agents/skills/pm-studio/scripts/setup.mjs --root /Users/ldh/Downloads/project/demo --hosts deepseek-harness --binary /Users/ldh/Downloads/project/PMStudio/target/debug/pm-studio` 并运行 `--check` 校验，确认 `demo/pm/` 业务文件无损且 `demo/.pm-studio` < 50 MB。
4. **产出 WP7 全部 7 张真实 Chrome 截图与 `.tmp/v4-5-verify/README.md`**：
   - `.tmp/v4-5-verify/` 当前为空（0 B）。
   - 基于升级后的 `demo`（或隔离 `PM_STUDIO_HOME` 起的临时实例）真实拍摄 `01`–`07` 共 7 张截图（含 390×844 移动端 `scrollWidth === innerWidth`），逐张目视检查：零裂图、零重叠、L1 无英文规则 ID 主标题、无 `web_fetch HTTP 200` 裸露、无「一键生成规则契约」按钮，并写出 `.tmp/v4-5-verify/README.md`（附实测测试数、磁盘门禁结果与 RQG 如实记录）。
5. **彻底清理 52 MB 中间调试目录**：
   - 删除 `/Users/ldh/Downloads/project/PMStudio/.tmp/v4-5-work/`（当前 52 MB，含临时 `screenshot-project` 副本与调试日志）及其他本次新建的临时目录；确认 `.tmp/v4-5-verify` < 20 MB、`~/.pm-studio/recent.json` 无 `.tmp/` 路径。
6. **启动唯一本机 `pm-studio studio` 4.5.0 单实例**：
   - 当前实测无运行中的 `pm-studio studio` 进程；验收完成后启动单一 `pm-studio studio` 实例（建议固定原端口 `PM_STUDIO_PORT=61907`）供用户直接浏览器访问，不创建 git commit。

