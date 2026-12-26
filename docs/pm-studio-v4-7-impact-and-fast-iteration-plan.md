# PM Studio v4.7.0 实施方案：A 面精准影响域分析、三级变更分流与迭代全链路提速

> **状态**：定稿可执行方案（WP0 → WP6 顺序推进，以端到端耗时、步数与回归全绿为硬验收口径）  
> **目标版本**：`4.7.0`（当前基线 `4.6.1`；共享 CLI/MCP 工具由 51 个精准增至 **52 个**，新增 1 个只读影响域分析工具 `change_impact`，既有 51 个工具签名与旧任务/旧项目 100% 兼容）  
> **问题溯源**（来自真实 `demo` 60+ 步迭代日志与本机实测）：
> 1. 无「影响域分析 + 变更分级」：局部 UI/控件改造被迫走完整 4 阶段瀑布流（强改 PRD、强补验收字符串、连跑两遍全量登记+15 张截图+视觉报告）；
> 2. 旧 `verification_cases` 绑架迭代：无 `--preview` 预检、无 `artifact_register` 增量刷新、`observe` 遇 `count > 1` 静默返回 `visible:false`；
> 3. 性能死锁：`task_resume` 在 `demo` 上实测纯 CPU 耗时 **5.45 秒**（3 次重复校验 + debug 未优化 `sha2`），而 `hook.mjs` 硬编码 **5.0 秒**超时，每次必撞 `ETIMEDOUT` 死循环；
> 4. `doc_edit` 插入/替换章节时未剥离 `content` 首行重复标题；`workspace.rs` 锁等待仅 400ms 易与画布碰撞。

---

## 0. A/B 双轨与零破坏红线

1. **向后兼容**：
   - `TaskContract` 新增可选字段 `#[serde(default)] pub change_tier: ChangeTier`（默认 `FullDelivery`），既有 120+ Rust 单测与所有历史 `.pm-studio/runs/*.json` 100% 兼容；
   - `artifact_register` 新增可选 `refresh_digests?: bool`（默认 `false`），既有调用方式完全不变；
   - 保持 `api::tools()` compact Schema **≤ 31,500 chars**（延续 4.6.1 低 Token 税纪律）；
   - `Cargo.lock` 仅更新 `pm-studio` 自身版本号至 `4.7.0`，**严禁**新增或修改任何第三方 crate 依赖（`[profile.dev.package.sha2]` 的 `opt-level = 3` 不影响 `Cargo.lock`，完全兼容 `--locked`）。
2. **禁止放松正式验收底线**：
   - `verify-browser --preview` 仅用于开发调试期秒级预检（输出带 `"preview": true`），`artifact_check` 严禁接受 preview 报告冒充正式验收；
   - `Tier 1 (ui_local)` 虽免改 PRD 与调研四阶段，但受影响页面的真实浏览器检查、设计反作弊检查与人工签收独立性仍严格保持。
3. **唯一 Target 与空间红线**：
   - 全程复用 `/Users/ldh/Downloads/project/PMStudio/target` 增量编译；严禁 `cargo clean`、严禁新建第二份 target；
   - 使用 4.7 新版 `setup.mjs` + `--binary` 原地升级 `/Users/ldh/Downloads/project/demo`（52 工具、`demo/.pm-studio` < 50 MB、`recent.json` 无 `.tmp/` 污染、单实例 61907 运行 `4.7.0`、不创建 git commit）。

---

## 1. 分阶段实施包（WP0 → WP6）

### WP0：根治 `task_resume` 5.45s 性能死锁与 `hook.mjs` 超时（最急止血）

**实查根因**：
- [src/workflow.rs](file:///Users/ldh/Downloads/project/PMStudio/src/workflow.rs#L142-L169) 的 `resume()` 中，`completion_issues()` → `validate_delivery()` → `delivery::ensure_delivered()` 已校验并哈希全量产物，紧接着 L151 `delivery::progress()` 又全量重哈希一遍，而 [hook.mjs](file:///Users/ldh/Downloads/project/PMStudio/.agents/skills/pm-studio/scripts/hook.mjs#L54-L61) 紧接着再调 `artifact_status` 算第三遍；叠加 Debug 模式未优化 `sha2`，单次 `task_resume` 耗 **5.45s**，必撞 `hook.mjs:34` 硬编码 `5000ms` 超时。

**实施项**：
1. **`Cargo.toml` 为加密哈希开启 dev 优化**（零依赖变化、不改 `Cargo.lock`）：
   ```toml
   [profile.dev.package.sha2]
   opt-level = 3
   ```
2. **消除 `src/workflow.rs` 的重复产物校验**：
   - 在 `resume()` 中对每个 `artifact` 只计算一次 `delivery::status`（或共享已计算的检查结果给 `completion_issues` 与 `delivery_status`），消除同一进程内重复读盘与重复 SHA-256。
3. **优化 `.agents/skills/pm-studio/scripts/hook.mjs`**：
   - 单次子进程超时上限由 `5000ms` 放宽至 `15000ms`（总 deadline 同步放宽至 `30000ms`）；
   - `task_resume` 已返回 `delivery_status`（且 `completion_issues` 已核验所有产物），仅对 `delivery_status` 显示异常或缺失的产物补调 `artifact_status`，不再无条件对已通过产物做第三遍全量校验。
4. **放宽瞬时锁等待（[src/workspace.rs](file:///Users/ldh/Downloads/project/PMStudio/src/workspace.rs#L750-L753)）**：
   - 将 `LOCK_RETRY_LIMIT` 从 `400ms` 调整为 `2000ms`（步进 `25ms`），减少画布打开期间的偶发 `WORKSPACE_BUSY`。
5. **硬性能验收**：在 `demo` 真实任务 `task-work-watch-4-6-1-ui` 上实测 `task_resume` 耗时从 **5.45s 降至 < 0.8s**，且 `hook.mjs` 一次退出码 0 通过。

---

### WP1：A 面新增精准影响域分析工具 `change_impact`（第 52 个共享工具，借鉴人类 PM 思考模型）

**目标**：让 Agent 在动手改任何原型或功能前，像资深 PM 一样 **1 次调用**摸清目标页面的全部上下游依赖、关联 PRD/规则/用例，并拿到明确的变更分级建议，彻底告别盲读全仓或盲走瀑布流。

1. **工具契约（只读、零写入、有界紧凑输出）**：
   - 工具名：`change_impact`（注册到 CLI + MCP，总工具数 **51 → 52**；同步更新 `setup.mjs:147` 与 `tests/setup.rs:131` 为 `52`，并保持 `api::tools()` compact Schema ≤ 31,500 chars）。
   - 入参：`{ target_pages?: string[], rule_ids?: string[], doc_path?: string, change_kind?: "ui_only" | "interaction" | "logic_data" | "new_feature" }`（均为可选，至少提供 `target_pages`、`rule_ids` 或 `change_kind` 之一）。
   - **纯本地确定性分析（不依赖大模型推理）**：
     1. **关联 PRD 章节与规则**：扫描主 PRD 中 `<!-- pm:board=<file> -->` 绑定与 `[Rxx]` 锚点，以及 `manifests/*.json` 的 `verification_cases[].covers`，精确列出与目标页关联的 PRD 章节锚点/标题与业务规则列表；
     2. **上下游联动页面**：扫描画布 `canvas.json` 链接、目标 HTML 与其他 HTML 间的 `href`/`data-pm-goto`/路由引用，以及共享 `.css`/`.js` 依赖，输出 `upstream_pages`、`downstream_pages`、`shared_assets`；
     3. **受影响验证用例**：从原型 manifest 提取所有 `steps` 中 `open` 命中目标页或 `covers` 命中关联规则的 `verification_cases` ID 与选择器清单（特别标出过时/脆弱的裸标签选择器如 `table`）；
     4. **自动判定变更分级与最小动作路径**：
        - `ui_local`（Tier 1）：`change_kind == "ui_only"` 且未命中跨页逻辑规则 → 建议「**免改 PRD、免走调研四阶段**，直接改目标页 → `--preview --page` 预检 → `artifact_register(refresh_digests: true)` 封板」；
        - `scoped_change`（Tier 2）：`change_kind` 为 `interaction`/`logic_data` 或命中业务规则/上下游页面 → 建议「只更新受影响 PRD 章节 + 受影响页面 + 同步更新受影响用例 → 局部验证后封板」；
        - `full_delivery`（Tier 3）：`change_kind == "new_feature"` 或无现有原型/涉及全局架构重构 → 建议走完整四阶段。
2. **单测**：在 `tests/studio.rs` 新增 `change_impact` 单元测试，验证页面→PRD 章节/规则/上下游页面/用例/分级判定准确且输出紧凑（≤ 6 KB）。

---

### WP2：A 面任务状态机原生支持三档变更分流（`ChangeTier`）

**目标**：把 Tier 1 / Tier 2 从口头文档变成 Rust 状态机的一等公民，彻底终结“改个弹窗也被迫走 4 阶段 + 补研究依据 + 补 9 条全量验收级联”的官僚空转。

1. **在 [src/workflow.rs](file:///Users/ldh/Downloads/project/PMStudio/src/workflow.rs) 扩展 `TaskContract`**：
   - 新增枚举 `ChangeTier { UiLocal, ScopedChange, FullDelivery }`（`snake_case`：`ui_local` / `scoped_change` / `full_delivery`），在 `TaskContract` 增加 `#[serde(default = "default_change_tier", skip_serializing_if = "is_full_delivery")] pub change_tier: ChangeTier`（默认 `FullDelivery`，旧任务 100% 不受影响）。
   - **分级门禁规则**：
     - **`ui_local`（Tier 1：局部界面/交互微调）**：
       - `task_start` 创建后初始阶段直接设为 `Stage::Delivery`（跳过 `knowledge` / `synthesis`）；
       - `validate_delivery` 不要求 `synthesis.assessment.research`、不强制要求修改 PRD 产物、仅校验本任务声明的受影响原型产物通过当前检查（含浏览器实测与设计检查），不因历史全量调研字段阻断。
     - **`scoped_change`（Tier 2：跨页联动/逻辑增量迭代）**：
       - 若项目已有有效已确认事实/调研基线（`memory::records` 非空），`task_start` 允许从 `Stage::Delivery` 起步（或快速通过 `synthesis` 复用已有调研，不强制每轮重新联网调研）；
       - 仅校验本任务声明的 `artifacts` 与 `acceptance`，允许随新需求同步替换过时用例。
     - **`full_delivery`（Tier 3：默认，0→1 新建/大重构）**：
       - 100% 保持既有 4 阶段严格门禁不变。
2. **单测**：在 `tests/studio.rs` 覆盖 `ui_local` 直通 `delivery → validation → finish`（无 `synthesis` 调研记录即可完成）、`scoped_change` 复用基线、`full_delivery` 保持原有严格阻断。

---

### WP3：打通快速迭代闭环——`verify-browser --preview --page`、`artifact_register` 增量刷新与 `doc_edit` 去重标题

1. **`.agents/skills/pm-studio/scripts/verify-browser.mjs` 升级**：
   - 新增 `--preview`（开发期预检）：跳过磁盘文件哈希一致阻断（L124-L131），直接按最新磁盘 HTML/CSS 运行浏览器检查并输出结果（明确带 `"preview": true`；**不放松**正式模式哈希校验，且 `artifact_check` 拒绝 `"preview": true` 报告）；
   - 新增 `--page <page_id>`（可多次传入或逗号分隔）：预检时只跑命中指定页面（`steps` 中 `open` 到该页）的用例与视口，单页调试提速 5 倍；
   - 优化 `observe`（L251-L260）：当 `locator.count() > 1` 时明确返回 `warning: "selector matched N elements; use a unique #id selector"`，彻底消灭静默 `visible:false, text:null` 猜谜。
2. **`artifact_register` 增量摘要刷新与局部补丁（[src/delivery.rs](file:///Users/ldh/Downloads/project/PMStudio/src/delivery.rs) + [src/api.rs](file:///Users/ldh/Downloads/project/PMStudio/src/api.rs)）**：
   - 为 `ArtifactRegisterInput` 增加可选字段 `#[serde(default)] pub refresh_digests: bool`；
   - 当 `refresh_digests == true` 且目标 `id` 的 manifest 已存在时，允许仅传入 `{ id, refresh_digests: true }` 加上本次需要更新的可选字段（如 `prototype_pages`、`verification_cases`、`prototype_plan`、`input_digests`），其余未传字段自动继承当前已登记 manifest，并自动重算最新 `file_digests` / `artifact_digest` / `verification_digest`；彻底告别改 1 行 HTML 重拼 50KB JSON。
3. **`doc_edit` 自动去重重复标题（[src/doc.rs](file:///Users/ldh/Downloads/project/PMStudio/src/doc.rs#L1580-L1595)）**：
   - 在 `replace_section` / `insert_section` 拼接 `heading` 与 `content` 时，若 `content` 首个非空行与生成的 `heading`（或剥离 `[anchor]` 后的同级 Markdown 标题）一致，自动剥离该重复首行，杜绝双标题返工。
4. **单测**：覆盖 `verify-browser --preview --page` 与 `count > 1` 警告、`artifact_check` 拒收 preview 报告、`artifact_register(refresh_digests: true)` 增量刷新不丢旧字段、`doc_edit` 重复标题自动去重。

---

### WP4：A 面 Skill 协议对齐人类 PM 迭代范式（零转嫁给用户）

- 更新 `.agents/skills/pm-studio/SKILL.md` 与 `.agents/skills/pm-studio/references/workflow.md`（继续严守 `SKILL.md + workflow.md ≤ 19,000 bytes`）：
  1. **增量修改标准四步（先查影响域，再按级分流）**：
     - 收到用户对已有原型的白话修改要求 → **先调 1 次 `change_impact`** 明确关联 PRD/规则/上下游页与推荐分级；
     - `ui_local`（Tier 1）直改目标页（**免改 PRD、免建重型四阶段立项**）→ `verify-browser --preview --page <id>` 快速自测 → `artifact_register(refresh_digests: true)` 增量封板；
     - `scoped_change`（Tier 2）只更新受影响 PRD 章节与页面；
     - `full_delivery`（Tier 3）走完整四阶段。
  2. **旧测试绝不绑架新需求**：明确要求按用户白话需求改 UI 并同步用 `artifact_register(refresh_digests: true, verification_cases: ...)` 更新受影响用例（优先 `#id` / `[data-testid]`，禁用裸 `table`/`button`），**严禁为了迁旧测试保留僵尸页、塞回废弃输入框或拆坏业务表格**。

---

### WP4.5：B 面 URL Hash 路由持久化（刷新不再跳回主页）

- **现状根因**：[src/studio/app.mjs](file:///Users/ldh/Downloads/project/PMStudio/src/studio/app.mjs#L131-L134) 所有 `history.pushState(route, '')` 未写入 URL，且启动时 `#open=<key>` 会把 `page` 清空，导致刷新（`⌘R`）直接回到主页/默认页、且无法复制直达链接。
- **推荐方案：纯 Hash 路由（零改动 `server.mjs` 与 `offline.mjs`，不暴露本机绝对路径）**：
  - 路由格式：
    - 工作台首页：`#/workbench`（或 `#/`）
    - 项目列表：`#/projects`
    - 项目工作区：`#/p/<24位key>/<page>`（`overview` / `discovery` / `docs` / `designs` / `verify` / `tasks`），可选查询串 `?id=<encoded>&board=<encoded>&anchor=<encoded>`（仅传相对标识，严禁写本机绝对路径）；
  - 同步写入：`go()`、`enter()`、`showWorkbench()`、`showProjects()` 调用 `history.pushState(route, '', routeHash(route))` / `replaceState`；
  - 刷新与兼容：启动时优先解析新 Hash 路由（`#/...`），继续 100% 兼容旧 `#open=<24位key>` 深链，无 Hash 时回退 `history.state`；非法或已移除项目优雅回退工作台首页；支持浏览器前进/后退与 `hashchange`。
- **单测**：在 `tests/project_studio.mjs` 新增断言：进入项目「文档 / 调研 / 验收 / 原型」后地址栏 Hash 同步更新，执行 `page.reload()` 后仍精准停留在原项目的原 Tab/原文档，且 `#open=<key>` 旧测试保持通过。

---

### WP5–WP6：版本升至 `4.7.0`、全量门禁、原地升级 `demo` 与实测性能对比

1. `Cargo.toml` / `Cargo.lock` 升至 `4.7.0`，同步更新 `README.md`、`ROADMAP.md`、`docs/implementation.md`。
2. 仅复用 `/Users/ldh/Downloads/project/PMStudio/target` 增量构建；跑通 `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked`、`cargo build --locked`、全部 `.mjs` `node --check` 与四套 Node/Chrome 测试（独立 `PM_STUDIO_HOME`），全部 **0 failed**。
3. 使用 4.7 新版 `setup.mjs` + `--binary` 原地升级 `/Users/ldh/Downloads/project/demo` 并 `--check` 通过（52 工具、`pm-studio 4.7.0`、`demo/pm/` 无损、`demo/.pm-studio` < 50 MB、`recent.json` 零 `.tmp/` 污染）。
4. **实测性能与体积门禁写入 `.tmp/v4-7-verify/README.md`（< 2 MB）**：
   - `demo` 真实任务 `task_resume` 耗时从 `5.45s` → **`< 0.8s`**；
   - `demo` 上运行 `hook.mjs` 退出码 `0` 一次通过（无 `ETIMEDOUT`）；
   - `demo` 上实测 `change_impact({"target_pages":["create","detail"]})` 返回准确关联 PRD/规则/上下游与分级；
   - `api::tools()` compact JSON **≤ 31,500 chars**，`SKILL.md + workflow.md` **≤ 19,000 bytes**；
   - 在 `PM_STUDIO_PORT=61907` 原地重启单实例 `pm-studio studio` 4.7.0 并校验 `/api/health`；不创建 git commit。
