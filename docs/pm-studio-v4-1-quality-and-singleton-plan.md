# PM Studio 4.1：实测问题根治、全系统单实例与增量修复升级方案

> **背景来源**：基于 DeepSeek Harness（DSH）在真实业务项目 `/Users/ldh/Downloads/project/demo`（作业看护任务类型）上的端到端实测排查结果制定。
> **基线版本**：PM Studio `4.0.0`（50 个共享 CLI/MCP 工具，98 个 Rust 测试 + 55 个 Node/Chrome 测试全绿）。
> **目标**：根治实测暴露的 5 类产品与门禁缺陷，补齐**全系统单实例工作台 + 锁并发治理**，并打通**既有项目无损升级安装 → AI 增量拆页/换肤修复旧原型**的闭环能力（完成后直接以 `/Users/ldh/Downloads/project/demo` 做真实升级与增量修复验收）。
> **执行方式**：严格按 `WP0 → WP6` 串行推进；每个 WP 通过退出门禁后再进入下一个 WP；严禁修改 `Cargo.lock` 引入新的外部 crate（全程 `--locked`）。

---

## 第 0 章：实测问题与根治映射总览

| 实测问题 | 已查明的根因 | 根治方案 | 对应 WP |
| :--- | :--- | :--- | :--- |
| **1. 只输出 1 个 HTML，画布里只有 1 块「原型画板」** | `prototype_pages` 把 7 页全指向同一无状态 `index.html` 且无 `canvas.json`；M4 门禁放行了 7 张 SHA-256 完全相同的 `layout` 截图与复制粘贴的 `prototype_plan` | M4 新增硬门禁（多页独立文件或 `canvas.json` 独立 `?state=`、禁止跨页截图 SHA-256 完全重复、禁止跨页套话 `prototype_plan`）；协议强制多页画板交付 | **WP2** |
| **2. 「演示」出现两个 title，不像正常访问网页** | 嵌入态点「演示/试用」只隐藏了画布 iframe 内部 `<header>`，外层 PM Studio 顶栏与 `.canvas-heading` 仍占在上方，叠加原型自带导航形成多层套娃 | 外层 Studio 监听画布 `view === 'demo' \| 'trial'`，将 `.canvas-host` 切为**视口全屏沉浸态（`position: fixed; inset: 0`）**，隐藏外层顶栏与标题栏，仅留右下角可淡出的极轻退出入口 | **WP3** |
| **3. 样式怪异/丑（像没参考规范直接裸写）** | AI 虽读了设计方法，但在 UI 中硬塞 180px 流程调试条、裸写 `FR-xx` / `mock 占位` / `待确认` 注释、缺 B 端导航壳层致 65% 白屏、SVG 地图比例失控被底部截断、导航高亮失效、AI 自评直接标绿 | 协议与 `design-reuse.md`/`visual-review.md` 增加硬反模式红线 + B 端壳层基线；`design_measure` 增加截断/空白率/文本污染告警；UI 把 `lead-model-self-review` 显式标为「AI 自评（待人确认）」 | **WP2 + WP4** |
| **4. 「交付验收」看不懂 + 四个旧子 Tab 重复混乱** | `src/studio.rs` 未投影 `verification_cases` / `limitations` / `rule_contract`；`view.mjs` 直接堆 JSON 文件路径；4.0 新增「调研/验收」后，旧「任务」下仍留着重复的 4 个子 Tab | 收口导航为 `任务 / 调研 / 文档 / 原型 / 验收` 五个干净一级 Tab（合并 `研究与决策→调研`、`交付验收→验收`，`执行记录` 下沉为任务详情折叠诊断）；重构「验收」为人类可读的规则白话验收卡 + 实拍截图 + 依据来源 | **WP4** |
| **5. 「规则覆盖矩阵」显示没有 PRD** | AI 未走 `doc_compile_contract` 而是手写无 `[Rxx]` 锚点的 PRD + 独立手写 `rules.json`；`verify_view.mjs` 只查 `doc.body.includes('[id]')`，未回退到同 `rule_contract` 绑定的文档产物 | `src/studio.rs` 补传 `rule_contract`，`verify_view.mjs` 自动回退关联共享契约的 PRD（并提示补锚点）；Skill/协议强制新写与更新 PRD 走单源 `[Rxx]` + `doc_compile_contract` | **WP4 + WP5** |
| **6. 多项目启动多个 PM Studio 浪费资源 + `WORKSPACE_BUSY` 误锁** | 每次 `pm-studio studio` 都另起新 Node 进程与随机端口；`src/workspace.rs` 对纯读接口也抢独占 `try_lock()` 且零等待 | 全系统单实例 `pm-studio studio`（复用端口与进程、按项目注册、新版原地无缝接管）；工作区锁区分共享读锁与有界等待写锁，消除浏览与 MCP 碰撞；`setup.lock` 增加死 PID 回收 | **WP1** |
| **7. 更新安装 + 用技能增量修复既有 `demo` 原型** | `setup.mjs` 最低版本门禁停在 3.0.0、未校验 4.0 新工具、无 `setup.lock` 死锁回收；Skill 缺少“既有单文件 SPA + 旧格式 PRD 增量拆页重构”明确规程 | 升级 `setup.mjs` 支持 4.1 无损原地升级（保留全部 `pm/` 业务数据）并校验 50 工具；在 `workflow.md`/`canvas.md`/`prototype-plan` 补齐「既有原型增量拆页与换肤修复」协议，并以 `demo` 实测闭环 | **WP5 + WP6** |

---

## 第 1 章：三大新增硬契约（实施前锁死）

### 1.1 契约 D：全系统单实例工作台与锁并发治理

#### D.1 全系统单实例 `pm-studio studio`（解决多项目重复启动浪费资源）
1. **全局实例登记文件**：`<workbench_dir>/studio-instance.json`（即 `$PM_STUDIO_HOME/workbench/studio-instance.json` 或 `~/.pm-studio/workbench/studio-instance.json`，文件权限 `0o600`），并发锁 `<workbench_dir>/studio-instance.lock`（非阻塞 PID 锁：死 PID 立即回收，30 秒损坏回退，2 秒等待上限）。
2. **登记结构**：
   ```json
   {
     "schema_version": 1,
     "pid": 12345,
     "port": 61907,
     "origin": "http://127.0.0.1:61907",
     "version": "4.1.0",
     "binary_sha256": "<64-hex>",
     "instance_token": "<32-hex>",
     "started_at": 1797560000000
   }
   ```
3. **启动判定流程（在 `src/studio/bootstrap.mjs` 拷贝二进制前先检查，命中复用时零磁盘拷贝、零新进程！）**：
   - 若环境变量 `PM_STUDIO_SINGLETON=0`，跳过单例检查（仅供极端调试；常规测试通过各自独立 `PM_STUDIO_HOME` 天然隔离，互不干扰）。
   - 计算当前 `pm-studio` 二进制的 `binary_sha256` 与 `version`。
   - 持有 `studio-instance.lock` 后读取 `studio-instance.json`：
     - **探活**：向 `GET <origin>/api/health` 发回环请求（超时 800ms），核对返回 `{ ok: true, pid, version, binary_sha256, origin }` 且 `pid` 存活。
     - **分支 A（同版本健康存活）**：
       - 若命令行传入了项目目录参数，携带 `X-PM-Studio-Instance-Token: <instance_token>` 调用 `POST <origin>/api/register_roots`（将新项目路径注册进运行中 Studio 的项目列表与最近路径，仅接受合法已安装项目路径）；
       - 向 stdout 输出 `{"studio":"<origin>/","reused":true,"pid":<pid>}`；
       - 若未传 `--no-open`，调用系统浏览器打开 `<origin>/`（如传了单个项目路径则附 `#open=<project_key>` 直达该项目，同步在 `src/studio/app.mjs` 的 `initialize()` 中解析 `#open=<project_key>` 并自动打开对应项目）；
       - 释放锁并**立即 `exit(0)`**，绝不起第二个工作台进程。
     - **分支 B（异版本/旧构建健康存活，例如刚升级完 PM Studio）**：
       - 记住旧实例的 `port`（若用户未显式指定 `PM_STUDIO_PORT`，自动继承该 `port`，保证用户浏览器里已打开的标签页刷新即用）；
       - 向旧 `pid` 发 `SIGTERM` 并等待最多 3000ms 退出（超时发 `SIGKILL`）；
       - 删除旧 `studio-instance.json`，在原端口启动唯一新实例并写回新登记文件。
     - **分支 C（PID 已退出或 `/api/health` 不可达）**：
       - 立即回收过期 `studio-instance.json`，启动唯一新实例并登记。
4. **退出清理**：`server.mjs` 在 `SIGINT` / `SIGTERM` / `exit` 时，仅当 `studio-instance.json` 中的 `pid === process.pid` 才删除登记文件，避免误删已接管的新实例记录。
5. **安全边界**：
   - `GET /api/health` 只返回 `{ ok: true, pid, version, binary_sha256, origin }`，不暴露 `instance_token`、项目正文或路径；
   - `POST /api/register_roots` 必须同时满足 `Host === 127.0.0.1:<port>` 且请求头 `X-PM-Studio-Instance-Token` 恒定时间比对一致（拒绝任意浏览器页面跨站调用）。

#### D.2 工作区文件锁读写分离与有界等待（根治 `WORKSPACE_BUSY` 误锁）
- **根因**：`src/workspace.rs:668-684` 的 `acquire_lock` 仅调用一次 `lock.try_lock()` 零重试，且 `src/api.rs` 对 `project_open`（只读）、`context_search`、`context_read`、`task_list`、`task_resume`、`artifact_status`、`delivery_status` 全部走 `Workspace::open` 抢独占写锁，与 Studio 浏览的 `Workspace::inspect`（共享读锁）或并发只读 MCP 调用极易碰撞。
- **改造规则**：
  1. **只读接口改走共享读锁**：新增 `Workspace::open_readonly(root)`（内部使用 `try_lock_shared`，有未恢复事务时平滑退回 `Workspace::open` 走恢复，不绕过事务一致性），供 `project_open(initialize: None)`、`context_search`、`context_read`、`task_list`、`task_resume`、`artifact_status`、`delivery_status`、`alignment_check` 使用——多方并发只读**零阻塞、零冲突**（同时保留所有写操作及 `Workspace::initialize` / `Workspace::open` 独占写锁语义）；
  2. **有界重试退避**：`acquire_lock` 与 `try_lock_shared` 在遇到短暂争抢（`WouldBlock`）时，按 `15ms` 步长有界重试最多 `400ms`（既彻底消除 Studio 刷新与 MCP 瞬时碰撞，又不拖慢 `workspace_lock_and_prepared_revision_protect_concurrent_writes` 单元测试，仍准确返回 `WORKSPACE_BUSY`）。

---

### 1.2 契约 E：多页原型画板与 M4 防作弊硬门禁

1. **多页独立呈现硬约束（`src/delivery.rs` + `src/delivery/prototype.rs`）**：
   - 当 `prototype_plan.pages.len() >= 2` 时，**禁止**所有页面指向同一个无状态 HTML 文件而无多画板声明：
     - **推荐路径（多文件画板）**：每个页面对应独立顶层 HTML（如 `dispatch-list.html`、`create.html`、`map.html`…），共享 `styles.css` 与 `app.js`；
     - **允许路径（单文件多状态画板）**：若确实复用同一 HTML 文件，原型目录内**必须存在合法 `canvas.json`**，其 `pages[]` 声明的画板数量 >= `prototype_plan.pages.len()` 且每块画板带唯一 `state`（对应 `index.html?state=<id>`），并在 `prototype_pages` 登记或 `canvas.json` 映射中覆盖每个页面（同时检查 HTML/JS 确实读取 `state` 查询参数切换视图）。
     - 若不满足以上任一条件，`artifact_register` 直接拒绝并返回 `SINGLE_BOARD_COLLAPSE`（提示：拆为多页 HTML 或补充带 `?state=` 的 `canvas.json`）。
2. **`prototype_plan` 防套话校验（`src/delivery/prototype.rs`）**：
   - 当 `plan.pages.len() >= 2` 时，禁止出现全部页面 `primary_job` 完全相同且 `required_text` 完全相同的情况（直接拒绝并返回 `INVALID_DESIGN_PLAN`，要求逐页填写差异化的核心任务、必填文案与页面动作）。
3. **多页 `layout` / `visual` 截图去重防作弊（`src/delivery/verification.rs`）**：
   - 当 `plan.pages.len() >= 2` 时，在 `verify_report` 校验 `layout` 和 `visual` 报告阶段，按 `(page, viewport)` 汇总截图字节的 SHA-256：
     - 若同一 `viewport` 下**全部页面截图 SHA-256 完全相同**（即连拍同一画面充数，如本次 demo 的 7 张 `31a79e73...`），或不同 `page` 引用同一张截图文件，直接判定失败并返回 `DUPLICATE_PAGE_SCREENSHOTS`！
4. **视觉与设计反模式自动化体检（`src/canvas/measure.mjs` + `design_measure`）**：
   - 在 `design_measure` 空间测量结果中补充 4 项轻量可计算提示（`design_warnings[]`，供 AI 立即自修、人验收可见）：
     - `EMPTY_VIEWPORT_RATIO`：主内容区底部大片留白超过视口高度 45% 时告警；
     - `BOTTOM_CLIPPED_ELEMENT`：可见关键卡片/SVG 节点底部超出 1920×1080 首屏且容器不可滚动裁切时告警；
     - `DEBUG_ANNOTATION_LEAK`：页面可见文本中出现 `对应 FR-`、`数据来源：mock`、`本原型不引用任何外部图片`、`待确认：` 等工程批注泄漏时告警；
     - `STALE_NAV_ACTIVE`：切换页面/画板后顶部或侧边主导航的 `.active` / `[aria-current]` 文本与当前页面标题/路由明显不匹配时提示检查。

---

### 1.3 契约 F：人类可读的验收报告与项目导航收口

1. **后端投影补全（`src/studio.rs:66-106` `artifact()`）**：
   - 在现有字段基础上，向下游 UI 补齐 4 个只读字段（纯向后兼容增量）：
     - `rule_contract`: `m.rule_contract`（如 `"pm/artifacts/work-watch.rules.json"`）
     - `cases`: `m.verification_cases`（每条用例的 `id`、`check`、`procedure`、`covers`、`expected`、`step_count`）
     - `reports[]` 内补齐 `limitations`、以及按 `executor` 判定的 `trust_tier`: `"machine"`（`pm-studio` / `pm-studio-browser`）vs `"ai_self_review"`（其他含 `model` / `self` / `lead` 或 `limitations` 声明非用户验收的执行者）
     - `case_results`: 从各 report 的首份 `ExecutionEvidence` JSON 只读解析出逐条 `{ case_id, check, passed, executor, trust_tier, summary, quotes[], screenshots[] }`（每项有界截断、解析失败静默降级不阻塞项目打开）
2. **项目一级导航收口（消除 4.0 与 2.x/3.0 的重复子 Tab）**：
   - 项目顶栏统一收敛为 5 个平级主入口（仍全部由 `slots.mjs` 根据已启用插件 `contributes.views` 动态装配，零硬编码）：
     1. **任务**（`pm-tasks`）：需求/迭代主线列表（**移除**原 `任务列表 / 交付验收 / 研究与决策 / 执行记录` 二级子导航栏！）；任务详情页顶部清晰串联该任务的「调研结论 · PRD · 原型画板 · 验收摘要 · 待确认项」，「执行记录」下沉为任务详情底部的「运行诊断（折叠，面向排错）」。
     2. **调研**（`pm-discovery`）：合并原「研究与决策」——上方为三级置信度看板（已确认事实 / 外部实证观察 / 模型先验推断），下方增加「已拍板决策与来源清单」（保留点进单条记录详情的能力）。
     3. **文档**（`pm-documents`）：PRD 列表与 0-Token 轻直操编辑视图。
     4. **原型**（`pm-prototypes`）：多画板总览、单页直编、**全屏沉浸式演示/试用**。
     5. **验收**（`pm-verify`）：合并原「交付验收」——以**产品经理视角**分为 3 层：
        - **第一层（验收总览卡）**：明确拆开展示 **「机器实测项（内容 / 交互 / 布局 / 无障碍）」** 与 **「AI 自评项（待人工复核：业务审阅 / 视觉自评）」**，绝不把 AI 自评伪装成最终通过绿灯；同时列出每个产物的实拍截图画廊（点击可放大查看）。
        - **第二层（业务规则白话覆盖矩阵）**：每条规则卡片/表格行展示：
          - 规则 ID 与白话业务决定；
          - **PRD 定位**：优先按 `[rule.id]` 精准跳转章节；若旧 PRD 未写 `[rule.id]` 锚点，**自动回退关联共享同一 `rule_contract` 的 `kind === 'document'` 产物**（显示「查看 PRD（旧格式未标锚点）」而非误报「未找到 PRD」）；
          - **原型定位**：优先跳转该规则关联页面画板；
          - **验了什么 & 依据**：白话列出关联的正/反用例 `procedure`、实际通过状态、引用的需求来源（`source_refs`，可点开看原文）；
          - **一键发起修复派单**。
        - **第三层（复盘沉淀 + 折叠技术证据）**：复盘回流 `Memory` 表单；最底部折叠展示原始 JSON 证据路径与 SHA-256 摘要（不再铺满首屏）。

---

## 第 2 章：串行工作包（WP0 → WP6）详细实施与门禁

### WP0：绿灯基线确认
- 运行 `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked`（确认 98/98 基线），记录当前工作区干净状态；不修改 `Cargo.lock`。

---

### WP1：全系统单实例 `pm-studio studio` + 工作区锁并发治理
- **核心改动文件**：
  - `src/studio/bootstrap.mjs` & `src/studio/server.mjs` & `src/studio/projects.mjs`：
    - 实现契约 D.1：`<workbench_dir>/studio-instance.json` + `studio-instance.lock`（PID 存活检测与死锁回收）；
    - `server.mjs` 新增 `GET /api/health` 与带 `X-PM-Studio-Instance-Token` 校验的 `POST /api/register_roots`（动态将新传入的项目路径并入运行中 Studio 的 `roots` 列表并持久化到最近项目）；
    - `bootstrap.mjs` 启动前先检活：同 `binary_sha256` 直接注册项目、输出 `{"studio":"...","reused":true,"pid":...}` 并退出 0；异版本优雅 `SIGTERM` 旧进程并继承原端口原地接管；支持 `PM_STUDIO_SINGLETON=0` 与 `PM_STUDIO_HOME` 完整隔离；
    - 退出时仅清理属于自身 `pid` 的 `studio-instance.json`。
  - `src/workspace.rs` & `src/api.rs`：
    - 实现契约 D.2：新增 `Workspace::open_readonly(root)`（共享锁 `try_lock_shared`，有未恢复事务时自动切回独占恢复）；`project_open(initialize: None)`、`context_search`、`context_read`、`task_list`、`task_resume`、`artifact_status`、`delivery_status`、`alignment_check` 走只读共享锁；
    - `acquire_lock` 与 `try_lock_shared` 增加 15ms 步长、最长 400ms 的有界重试。
- **WP1 退出门禁**：
  - `tests/project_studio.mjs` 新增单例 E2E 测试（同一 `PM_STUDIO_HOME`）：启动第 1 个 `pm-studio studio projA` → 再启动第 2 个 `pm-studio studio projB` → 第 2 次立即返回 `reused: true`、复用同一端口且不留第 2 个常驻进程、`projB` 自动出现在工作台项目列表；模拟不同 `binary_sha256` 升级启动 → 自动接管同一端口并终止旧进程；模拟残留死 PID `studio-instance.json` → 自动回收启动；
  - `tests/studio.rs` 新增并发测试：两个线程同时 `open_readonly` 均成功不报 `WORKSPACE_BUSY`；独占写锁释放后在 200ms 内等待的读取自动成功；长持有写锁仍准确返回 `WORKSPACE_BUSY`；
  - `cargo test --locked` + `tests/workbench.mjs` + `tests/project_studio.mjs` 全绿。

---

### WP2：多页原型画板与 M4 防作弊硬门禁 + `design_measure` 设计体检
- **核心改动文件**：
  - `src/delivery.rs`、`src/delivery/prototype.rs`、`src/delivery/verification.rs`：
    - 落地契约 E.1（多页原型不得全部指向同一无状态 HTML 而不提供合法多态 `canvas.json`，否则返回 `SINGLE_BOARD_COLLAPSE`）；
    - 落地契约 E.2（多页 `prototype_plan` 禁止全页 `primary_job` 与 `required_text` 完全雷同，返回 `INVALID_DESIGN_PLAN`）；
    - 落地契约 E.3（`verify_report` 对多页 `layout` / `visual` 校验同视口跨页截图 SHA-256 不得全部重复，返回 `DUPLICATE_PAGE_SCREENSHOTS`）；
    - **兼容既有测试**：检查 `tests/studio.rs`（尤其是 `Project::report` 夹具在 L145-160 为多页生成全 0 单色 PNG，以及既有单页/多页回归的 `prototype_plan` / `prototype_pages`）：将测试夹具 `Project::report` 改为按 `page` 索引写入不同首字节以区别每页夹具截图（并同步校验既有测试多页字段），绝不削弱生产门禁本身。
  - `src/canvas/measure.mjs` & `src/design.rs`：
    - 落地契约 E.4：在 `design_measure` 输出中新增 `design_warnings[]`（`EMPTY_VIEWPORT_RATIO`、`BOTTOM_CLIPPED_ELEMENT`、`DEBUG_ANNOTATION_LEAK`、`STALE_NAV_ACTIVE`），只增不减，不破坏既有几何字段。
- **WP2 退出门禁**：
  - `tests/studio.rs` 新增 3 个定向单测：
    1. 复现本次 demo 场景（7 页全指同一 `index.html` 无 `canvas.json`）→ `artifact_register` 返回 `SINGLE_BOARD_COLLAPSE`；补齐多页 HTML 或合法多态 `canvas.json` → 登记通过；
    2. 复现 7 页套话 `prototype_plan` → 返回 `INVALID_DESIGN_PLAN`；
    3. 复现 7 页 `layout` 截图 SHA-256 全部相同 → `artifact_check` 返回 `DUPLICATE_PAGE_SCREENSHOTS`；
  - `tests/canvas.mjs` 新增单测：`design_measure` 对含 `对应 FR-01 | 数据来源：mock` 与 65% 空屏的页面准确产出 `DEBUG_ANNOTATION_LEAK` 与 `EMPTY_VIEWPORT_RATIO` 告警；
  - `cargo test --locked` + `tests/canvas.mjs` 全绿。

---

### WP3：「演示 / 试用」视口全屏沉浸态（干掉双 title）
- **核心改动文件**：
  - `src/studio/prototype.mjs`、`src/studio/app.mjs`、`src/studio/studio.css`：
    - 监听画布 iframe `postMessage` 的 `msg.view`：当 `msg.view === 'demo' || msg.view === 'trial'` 时，给外层 `document.body` 添加 `studio-immersive` 类并将当前 `.prototype-group` / `.canvas-host` 提升为 `position: fixed; inset: 0; z-index: 900; width: 100vw; height: 100dvh; background: #fff;`；
    - 沉浸态下隐藏 PM Studio 顶部 `.app-header` 与 `.canvas-heading`（彻底消除双 title / 三重标题栏）；退出「演示 / 试用」回到 `overview` / `single` 或离开页面时立即恢复；
  - `src/canvas/studio.css`、`src/canvas/index.html`、`src/canvas/studio.mjs`：
    - 优化「演示」与「试用」模式：默认**纯净页面铺满视口**（去掉多余深灰黑框与突兀大底条，单画板时不显示无意义的 `1 / 1` 翻页器；多画板时在右下角提供轻量化半透明悬浮胶囊：`< 上一页 | 2/7 页面名 | 下一页 | 退出>`，无鼠标移动 2.5 秒后自动淡出至低透明度，鼠标移近即显，按 `Esc` 立即退出）；
    - 保留既有 `#demo` / `#trial` / `#show-tools` / `#trial-tools` / `#leave` / `#trial-exit` DOM ID 与测试语义，保证 `tests/canvas.mjs` 既有交互测试无回归。
- **WP3 退出门禁**：
  - `tests/project_studio.mjs` 新增 Chrome E2E 用例：进入项目「原型」Tab → 在嵌入画布内点击「演示」→ 断言外层 `.app-header` 与 `.canvas-heading` 不可见（零双 title），`.canvas-frame` 铺满视口（`boundingBox().top <= 1` 且 `height >= 890`）；按 `Esc` 或点击「退出演示」→ 外层顶栏与画布总览恢复正常；「试用」模式同测；
  - `tests/canvas.mjs` 与 `tests/project_studio.mjs` 全绿。

---

### WP4：人类可读的「验收」报告 + 项目导航收口 + PRD 契约关联修复
- **核心改动文件**：
  - `src/studio.rs`：按契约 F.1 扩展 `artifact()` 输出 `rule_contract`、`cases`、`reports[].limitations`、`reports[].trust_tier`、`case_results`。
  - `src/studio/app.mjs`、`src/studio/view.mjs`、`src/studio/slots.mjs`：
    - 按契约 F.2 收口项目导航：移除「任务」页下重复的二级 `task-nav`（`任务列表 / 交付验收 / 研究与决策 / 执行记录`），项目顶栏干净展示 `任务 / 调研 / 文档 / 原型 / 验收`（+ 第三方插件 Tab）；
    - 保留旧路由兼容：若外部链接或按钮跳转 `go('review', id)` 自动路由至 `verify` 并定位到对应产物；跳转 `go('knowledge', ...)` 自动路由至 `discovery`；跳转 `go('events', taskId)` 在任务详情中自动展开「运行诊断」折叠区；
    - 升级「任务」列表与任务详情卡：每张任务卡直连“调研结论数 · PRD · 原型画板 · 机器实测/AI 自评状态 · 待确认项”，任务详情底部折叠展示「运行诊断（执行记录）」。
  - `src/studio/discovery_view.mjs`：
    - 吸纳原「研究与决策」能力：在三级置信度看板下方提供「已拍板决策与项目资料」列表（可点击查看完整 `recordPage` 详情），信息一处收口、不丢失任何原有查看能力。
  - `src/studio/verify_view.mjs` & `src/studio/studio.css`：
    - 彻底重构「验收」为产品经理一眼看懂的三层视图：
      1. **验收总览卡**：把「机器实测通过」与「AI 自评（待人工确认）」清晰拆开（例如 `visual / business_review` 标琥珀色「AI 自评 · 待你复核」，绝不标成绿色已验收），并展示实拍截图画廊（点击灯箱放大）；
      2. **业务规则白话覆盖矩阵**：
         - 修复 PRD 匹配逻辑：`docForRule(rule)` 先按 `[rule.id]` 匹配，**找不到时自动回退关联与该规则共享同一 `rule_contract` 的 `kind === 'document'` 产物**（显示「查看 PRD（待补锚点）」并可点击直达文档，不再误报「未找到 PRD」）；
         - 每条规则直接展示：业务决定、正/反用例白话测试过程（`procedure`）与结果、关联需求来源（`source_refs` 可点击）、PRD/原型双向跳转、以及一键修复派单按钮；
      3. **复盘沉淀 + 折叠技术细节**：复盘表单保持便捷，底层 JSON 路径和 SHA-256 全部收进底部折叠 `<details>`。
- **WP4 退出门禁**：
  - 同步更新 `tests/project_studio.mjs`（约 L389-420 既有断言 `.task-nav` 的位置）改为验证收口后的 5 个一级 Tab（`任务 / 调研 / 文档 / 原型 / 验收`）与任务详情内折叠的「运行诊断」，不再强依赖已移除的 `.task-nav`；
  - `tests/project_studio.mjs` 新增 Chrome E2E（复现本次 `demo` 真实数据结构：旧格式无 `[Rxx]` 锚点的 PRD + 共享 `rules.json` + `lead-model-self-review` 报告）：
    - 断言项目顶栏无重复 `task-nav` 二级条；
    - 断言「验收」页清晰区分「机器实测」与「AI 自评（待人工复核）」，展示白话用例说明与截图，且规则矩阵能正确回退关联到 PRD 文件并跳转打开；
    - 断言「调研」页可查看决策记录详情，「任务」详情可展开运行诊断；
  - `cargo test --locked` + `tests/project_studio.mjs` 全绿。

---

### WP5：无损升级安装器 `setup.mjs` + 视觉设计硬规范 + 既有原型增量修复协议
- **核心改动文件**：
  - `.agents/skills/pm-studio/scripts/setup.mjs`：
    - 将 `requireRuntime` 更新为要求 `>= 4.1.0`（或当前 4.x），`toolNames` 补全 6 个 4.0 新工具校验（`workbench_plugin_tools`、`workbench_plugin_skill_read`、`workbench_requests`、`doc_read`、`doc_edit`、`doc_compile_contract`）；
    - 为 `.pm-studio/runtime/setup.lock` 增加**死 PID 自动回收**（防止上次异常退出后升级被锁死），同时核对 `setup.mjs` 内的 `skillFiles` 清单覆盖全部随包 Skill 与新增/修改的 reference；
    - 明确支持对已安装项目（如 `/Users/ldh/Downloads/project/demo`）执行 `node .agents/skills/pm-studio/scripts/setup.mjs --root <project> --hosts deepseek-harness --binary <new_bin>` 原地无损升级：替换 `.pm-studio/runtime/bin/pm-studio`、同步全部随包 Skill 与内置 `canvas/` 资源、更新 `setup.json`，**100% 保留项目既有 `pm/` 数据与业务产物**；
    - 升级完成后输出清晰提示：若本机运行着旧版 `pm-studio studio`，重新执行一次 `pm-studio studio` 将自动在原端口无缝替换。
  - `.agents/skills/pm-studio/references/design-reuse.md`、`methods/prototype-plan/method.md`、`methods/prototype-plan/references/visual-review.md`、`methods/prototype-plan/references/design-style.md`：
    - 写入**真实产品级原型硬反模式清单**（严禁在产品正文写 `FR-xx` / `数据来源：mock` / `待确认` 注释；严禁顶部强插巨型 12 步流程调试条；B 端后台必须具备真实侧栏+顶栏+筛选/KPI/内容合理屏效；SVG/图表必须有明确高度容器防截断；多页切换必须同步导航激活态）；
    - 明确把“演示状态切换”收进低调悬浮小切换器或独立画板，不污染产品主界面。
  - `.agents/skills/pm-studio/references/workflow.md`、`.agents/skills/pm-studio/references/canvas.md`、`.agents/skills/pm-studio/SKILL.md`：
    - 新增 **「既有原型增量升级与拆页修复协议」**：当用户要求修复或升级项目中已存在的旧原型（例如单文件 SPA + 旧格式无锚点 PRD）时，强制 AI 按 4 步执行：
      1. **保留业务事实**：先读既有 `pm/sources/`、`pm/decisions/`、PRD 与 `rules.json`，绝不推倒重来丢需求；
      2. **单源 PRD 对齐**：用 `doc_edit` 为既有 PRD 补入 `[Rxx]` 规则锚点，再用 `doc_compile_contract` 重新投影 `rules.json`；
      3. **多页画板拆分 + 设计体系重构**：拆成独立多页 HTML + 共享 `styles.css` + `app.js` + `canvas.json`，全程用 `design_generation` 报进度、用 `design_measure` 核对 `design_warnings == []`（零截断、零空屏、零 mock 注释泄漏）；
      4. **真实多页验收**：用新门禁重新登记与验收，输出各页独立截图，并在交付报告中明确标出哪些为 AI 自评待用户复核。
- **WP5 退出门禁**：
  - `tests/setup.rs` 新增升级回归测试：从旧安装项目原地升级到 4.1.0，验证 `pm/` 内所有已有 PRD/原型/来源/决定字节级无损保留、新二进制与 50 工具探针通过、死 PID `setup.lock` 自动回收；
  - `tests/studio.rs` 验证打包后的 `methods`（`prototype-plan` 等）与随包 Skill 链接便携性测试全绿。

---

### WP6：全量构建验收 + `/Users/ldh/Downloads/project/demo` 真实原地升级验证
- **任务**：
  1. 同步 `Cargo.toml` / `Cargo.lock` 根包版本至 `4.1.0`（零新增外部 crate）、更新 `ROADMAP.md` 与 `README.md`。
  2. 顺序执行全部自动化门禁：
     - `cargo fmt --check`
     - `cargo clippy --locked --all-targets -- -D warnings`
     - `cargo build --locked`
     - `cargo test --locked`
     - `node --check` 全部改动 `.mjs` / `.js` 文件
     - `node --test --test-concurrency=1 tests/workbench.mjs`
     - `node --test --test-concurrency=1 tests/project_studio.mjs`
     - `node --test --test-concurrency=1 tests/canvas.mjs`
     - RQG 按规程执行并如实记录输出。
  3. **真实环境冒烟（可由本轮收尾直接验证或供用户立即实测）**：
     - 对 `/Users/ldh/Downloads/project/demo` 执行 `setup.mjs --root /Users/ldh/Downloads/project/demo --hosts deepseek-harness --binary /Users/ldh/Downloads/project/PMStudio/target/debug/pm-studio` 完成无损原地升级，并运行 `--check` 验证通过；
     - 用单实例 `pm-studio studio` 打开 `/Users/ldh/Downloads/project/demo`，生成 4 张真实 Chrome 对比截图落盘到 `.tmp/v4-1-verify/`：
       1. `01-demo-immersive-presentation.png`：进入「演示」后的全屏沉浸画面（确认零双 title）；
       2. `02-demo-human-verify-view.png`：重构后的「验收」页（机器实测 vs AI 自评清晰分离 + 规则矩阵成功回退关联 `work-watch-prd.md` + 实拍截图画廊）；
       3. `03-demo-clean-nav-and-discovery.png`：收口后的 5 个一级 Tab（无重复二级子栏）+ 合并后的「调研与决策」页；
       4. `04-singleton-reuse-check.log`：连续两次对不同项目执行 `pm-studio studio` 仅保留 1 个常驻进程的实测日志。
     - **然后交由用户在 DSH 中对 `demo` 下达一句话指令**（例如“用最新 PM Studio 技能把当前作业看护原型拆成多页画板、按真实 B 端设计规范重做样式，并把 PRD 补齐单源规则锚点重新验收”），同步实测 PM Studio 4.1 的“既有原型增量修复”能力！

---

## 第 3 章：安全与工程红线清单

1. **零新增 Cargo 依赖**：全程 `--locked`，不引入任何新外部 crate。
2. **绝不删除或覆盖用户 `demo` 项目的既有 `pm/` 业务数据**：升级安装器只更新 `.pm-studio/runtime/`、`.agents/skills/pm-studio/`、`.pm-studio/setup.json` 和宿主配置。
3. **测试隔离**：所有测试必须使用临时 `PM_STUDIO_HOME`，绝不干扰用户正在使用的全局 `pm-studio studio` 单实例。
4. **诚实验收**：AI 自评项（`visual`、`business_review`）在 UI 上必须明确区分于机器实测，绝不标绿冒充用户验收；RQG 异常如实记录不伪造。
