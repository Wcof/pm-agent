# PM Studio v5.1 实施方案：单一实用模式融合 + WP0 双目录纳管与全路径逆向（A 面优先）

> **基线 Commit**：`2a8c857`（`main`，WP1 决策分级及 3 项小修已完成；**不要重复修改 WP1 已修复项**）
> **状态**：方案已由用户拍板，交由执行 Agent 按 Milestone 1 → 2 → 3 顺序实施与验收。
> **核心原则**：
> 1. **A 面优先、A-to-A 先跑通**：所有纳管、只读扫描、HTML 无损收编、漂移检测、运行态抓快照、三态防幻觉逆向协议，必须 100% 在 A 面（Rust 领域核 + 公共 CLI/MCP + Skill 协议）闭环；不开 B 面浏览器，两个独立 Agent 接力即可零歧义走通全链路。
> 2. **B 面极薄投影**：双目录立项弹窗与概览纳管状态条只是 A 面公共入口的薄壳，严禁在 B 面重写复制/扫描逻辑，严禁新增任何 `studio-*` Rust 私有命令。
> 3. **单一实用模式（3 留、3 放、1 收口）**：合并 `fast` 与 `strict` 为唯一默认模式——留住权责安全、轻量物理渲染检查、诚实与引用一致三条底线；放掉强制过程打卡、庞大 JSON 填表式硬门槛与粗暴 Stop Hook 拦停；业务语义与审美把关交由 WP1 决策卡 + WP5 外部独立评审 + B 面人工签收。

---

## 0. 仓库硬约束与当前预算基线（执行前必核）

| 约束项 | 硬上限 | 当前基线（`2a8c857`） | 本方案控制策略 |
| --- | --- | --- | --- |
| 标准工具总数 | **41**（0 新增） | 41 | **0 新增工具**；扩展现有 `project_adopt_scan`（Catalog 工具） |
| Core 10 工具 compact JSON | **≤ 7,500 B** | 7,471 B（剩 29 B） | **0 字节增量**：不改 `ProjectConfig` 与 Core 10 入参 Schema；纳管契约落独立 `.pm-studio/adoption.json`，摘要走 `project_open` 输出（不占 Schema） |
| Full 41 工具 compact JSON | **≤ 34,000 B** | 26,648 B（剩 7,352 B） | `project_adopt_scan` 新增可选参数约 +350–500 B，远低于上限 |
| `SKILL.md + workflow.md` | **≤ 15,000 B** | 14,997 B（剩 3 B） | 合并双模式删除重复分支预计**净减 400–600 B**，加入 `reverse.md` 一行入口后稳守 **≤ 14,600 B** |
| Rust 领域模块单文件 | **≤ 800 行** | `src/adoption.rs` 634 行 | 拆为 `src/adoption/{mod.rs, scan.rs, ingest.rs}`，每文件 ≤ 550 行 |
| Rust 门面/入口单文件 | **≤ 600 行** | `src/studio.rs` 582 行、`src/api/schema.rs` 502 行、`src/api/dispatch.rs` 474 行 | `studio.rs` 仅 +2 行（≤ 585）；`schema.rs` +12 行（≤ 520）；`dispatch.rs` 净 +0 行 |
| JS 棘轮天花板 | `app.mjs` ≤ 879、`projects.mjs` ≤ 776 | `app.mjs` 878、`projects.mjs` 775 | `app.mjs` 删 `gateControl()` 净减 ~40 行再接弹窗；`projects.mjs` 删 `setGateMode` 净减 ~12 行，新宿主编排拆到独立 `src/studio/onboarding_host.mjs` |
| 浏览器资产隔离 | `server.mjs` `assets` 表 **0 处 `node:*`** | 30 assets | 新增 `src/studio/onboarding_dialog.mjs` 为纯浏览器模块（0 `node:*`）；`onboarding_host.mjs` 为纯 Node 模块**不加入 `assets` 表** |
| CSS 单文件 | **≤ 900 行** | `studio_verify.css` 719、`studio_workbench.css` 714 | 纳管状态条与立项弹窗样式放 `studio_workbench.css`（≤ 830 行） |
| L1 界面净度 | 严禁裸露工程术语/工具名/路径 | 守卫 + 测试通过 | 概览纳管条与弹窗默认可见文案全中文，路径/工具名/技术明细折叠进 `<details>` 或指令复制框 |
| 源目录安全红线 | **100% 只读、拒符号链接逃逸、不执行源项目脚本** | — | 仅读取源目录文件，绝不写源目录一字节；拒绝 `/`、用户主目录根、符号链接穿越 |

---

## 1. Milestone 1：单一实用模式融合（合并 `fast` 与 `strict`）

### 1.1 目标与边界
将原有“快速迭代 / 严格交付”二态切换融合成**唯一默认模式（轻过程、守底线、靠评审）**：
- **不破坏老项目**：`ProjectConfig.gate_mode` 字段与 `studio-set-gate-mode` CLI 命令在 Rust 层**保留反序列化与静默兼容**（老项目 `project.json` 无论写 `"fast"` 还是 `"strict"` 均可正常打开，不报错）。
- **彻底解决“老项目卡死在 strict”风险**：`hook.mjs` **不再**依据 `project.json` 的历史 `gate_mode: "strict"` 切入重阻塞模式；所有项目统一执行单一轻量 Hook 行为（仅显式 `--task <id>` 核验指定任务；若测试需演练旧式阻断协议，仅经显式环境变量 `PM_STUDIO_STRICT_HOOK=1` 触发）。
- **不删除已有交付验收工具**：`artifact_register` / `artifact_check` / `verify-browser.mjs` / `design_measure` / `task_*` 全部保留在工具目录，但从“强制填表关卡”降格为“按需调用 + 轻量物理检查默认生效”。

### 1.2 逐文件改动清单

1. **A 面协议与 MCP 说明合并**：
   - `.agents/skills/pm-studio/SKILL.md`：
     - 删除 `## 双速路由` 与 `### 仅严格交付模式红线` 两段分裂结构，合并为单一 `## 工作方式与底线`：
       - **过程自由**：不强制 `task_*` 四阶段打卡，不强制大表单 `PrototypePlan`/`verification_cases` 登记；
       - **三条默认底线**：① 权责安全（不伪造 `human_signoff` 与决策卡人类作答、不破坏 `--pm-locked`、不写只读源目录、不绕 M1 写受管状态）；② 轻量物理真实性（原型改动后默认跑 `design_measure` 或 `verify-browser.mjs --preview` 检查渲染、溢出、白屏与外链，原稿改后旧签收自动 `stale`）；③ 诚实与结构整洁（外部调研给真实出处或标离线/推断，拿不准的落 WP1 L2/L3 决策卡，保持唯一画布、一页一 `.html`、零机器 ID/`FR-xx`/`HTTP 200` 泄漏）。
     - 在 `## 懒加载导航` 加入逆向协议入口：`逆向与存量接入：[reverse.md](references/reverse.md)`。
   - `.agents/skills/pm-studio/references/workflow.md`：
     - 删除 `## 0. 双速分流（gate_mode）`，改为简短 `## 0. 统一工作契约`（说明单一默认模式、轻量物理检查优先、显式 `--task` / `artifact_check` 按需使用）；
     - 第 1 节标题 `1. 开局、接续与存量建档` 正文补 1 句存量/逆向路由指针（指到 `references/reverse.md` 与 `project_adopt_scan`）；
     - 确认合并后 `wc -c .agents/skills/pm-studio/SKILL.md .agents/skills/pm-studio/references/workflow.md` 总字节 **≤ 14,600 B**（严格 ≤ 15,000 B）。
   - `src/mcp.rs`（line 21）：
     - 将 `.with_instructions(...)` 更新为单一实用模式描述，并修正其中的过期文案 `"首屏提供 11 个高频核心工具"` → `"首屏提供 10 个高频核心工具"`。
   - `.agents/skills/pm-studio/references/hosts.md`（line 51）：
     - 同步更新 Hook 说明为单一轻量模式（去掉 `fast`/`strict` 双分流描述，注明显式 `--task` 按需核验）。

2. **Hook 单模式收口（`.agents/skills/pm-studio/scripts/hook.mjs`）**：
   - 统一默认行为（忽略 `project.json` 的历史 `gate_mode` 字段，防止历史项目在 UI 去掉开关后被永久锁死在 strict）：
     - `UserPromptSubmit`：<2 ms Node 轻量快照；首轮 / 待处理变更篮增加 / 本轮新增或变更 `running` 的 `full_delivery` 任务时注入 1 行中文提示（前缀统一为 `[PM Studio]`，不再区分快速/严格模式）；静默轮写回快照并输出 `{}`（0 子进程）。
     - `Stop`：仅核验本轮新建或 `status/revision/stage` 变动的 `full_delivery` 任务；历史未触碰任务不拦截；`waiting_input` / `waiting_capability` 正常放行。
     - 显式 `--task <id>`：永远完整核验指定任务并返回 `passed` / exit code 2。
     - 仅当环境变量 `PM_STUDIO_STRICT_HOOK=1` 时保留全量基线对比分支，供多宿主 Hook 阻断协议回归测试复用。

3. **B 面顶栏移除双模式胶囊**：
   - `src/studio/app.mjs`：删除 `gateControl()` 函数及顶栏插入点、删除无用变量 `gateSwitching`（净减 ~42 行，释放棘轮空间）。
   - `src/studio/projects.mjs`：移除 `fields.gate_mode`、`request()` 中 `gate_mode` 分支与 `setGateMode`（净减 ~12 行，为 WP0-B 的 `onboarding_host` 转发腾出棘轮余量）。
   - `src/studio/studio_verify.css`：清理 `.gate-mode-pill` 相关孤立样式（约 ~25 行），保持 CSS 干净。
   - *(注：`src/workspace.rs` 的 `GateMode` / `set_gate_mode`、`src/main.rs` 的 `studio-set-gate-mode` 与 `src/studio.rs` 的 `gateMode` 字段保留静默兼容，避免破坏既有 Rust CLI 兼容测试。)*

4. **测试同步**：
   - `tests/setup.rs`：
     - 将依赖旧 `set_strict` 的多宿主阻断协议测试改为传 `PM_STUDIO_STRICT_HOOK=1` 验证阻断契约；
     - **新增单测**：验证老项目 `project.json` 残留 `"gate_mode": "strict"` 时，在默认单一模式下 `UserPromptSubmit` / `Stop` 不再触发重阻塞，而显式 `--task` 依然完整检查。
   - `tests/project_studio_views.mjs`：
     - 将原 `v4.8 WP2: gate mode pill toggles through /api/gate_mode` 更新为断言：顶栏**不再渲染** `.gate-mode-pill` 双模式按钮（即使老项目 `project.json` 含 `gate_mode: "strict"` 也正常打开无报错，且 390px 移动端不溢出）。

---

## 2. Milestone 2：WP0-A —— A 面双目录纳管 + 全路径逆向底座 + A-to-A 协议（核心）

### 2.1 Rust 模块拆分（守住 800 行红线）

将现有 634 行的 `src/adoption.rs` 替换为模块目录 `src/adoption/`：
- `src/adoption/mod.rs`（≤ 350 行）：
  - `ProjectAdoptScanInput`、`AdoptionRecord`（`.pm-studio/adoption.json` 结构）、`IngestedBoard`、`ExternalDepWarning`；
  - 安全路径解析 `resolve_source_root(workspace_root, explicit_source, relative_path)`；
  - 统一分发入口 `handle(root: &Path, input: &ProjectAdoptScanInput) -> StudioResult<Value>`；
  - `bind()`、`check_drift()`、`summary_for_workspace(ws: &Workspace)`、`studio_summary(root: &Path)`。
- `src/adoption/scan.rs`（≤ 550 行）：
  - 目录遍历（拒符号链接、跳过依赖/缓存/隐藏目录；**当 `source_root == workspace_root` 时自动跳过 `data_root`（默认 `pm/`）、`.pm-studio/`、`.agents/` 防止自循环**）；
  - 4 类自动识别：`html_prototype`、`source`、`axure`、`pm-docs`（以及兜底 `unknown`）；
  - `scan_html_prototype`：HTML 页面清单、`<title>`、`<h1>`、表单/交互控件计数、页间 `.html` 链接、内联及本地 CSS Token、**外链依赖体检（`<script src="https?://...">`、`<link href="https?://...">`、`url(https?://...)`、`<img src="https?://...">`、`@import` 外链）**、单文件 SPA 风险信号（如仅 1 个 HTML 且内含大量 `innerHTML` / 前端路由关键字或超大 `<script>`）；
  - `scan_source`（增强）：支持根目录 + 常见 Monorepo 子目录（`frontend/`、`web/`、`client/`、`apps/*`、`packages/*`）的 `package.json` 识别；提取前端页面/路由/CSS Token；**新增 `backend_clues`**（只读扫描 OpenAPI/Swagger 文件、`prisma/schema.prisma`、`*.sql` 迁移/建表文件、以及 Rust/Go/Python/Java/TS 后端路由/控制器/模型文件清单，最多 40 条，不读全量源码避免撑爆）；继续探测 `.codegraph/`；
  - 保留并迁移 `scan_axure`、`scan_docs`；
  - 确定性 `compute_source_digest(target, &files)`：基于排序后的相对路径 + 文件字节数 + mtime（或小文件 sha256；为避免 `touch` 假漂移，对 ≤ 2 MiB 的源码/HTML/CSS/JS/MD 文本文件直接计 sha256，大二进制计 `len`），算出稳定 `source_digest` 及每文件指纹表 `file_fingerprints`（上限 2,000 项）。
- `src/adoption/ingest.rs`（≤ 400 行）：
  - `ingest_html(workspace: &mut Workspace, input: &ProjectAdoptScanInput)`（**必须持有 `Workspace::open(root)?` 独占锁**）：
    - 必须先有绑定（`.pm-studio/adoption.json`），读取已绑定的只读 `source_root`；
    - 目标画布目录默认 `<data_root>/artifacts/prototype`（可通过 `target_dir` 指定项目内 `artifacts/` 下子目录，严格经 `checked_path` 校验，遵守唯一画布约束）；
    - **防误覆盖**：若目标目录已存在 `.html/.htm` 文件且 `overwrite != true`，返回 `CANVAS_NOT_EMPTY`（提示先归档旧画布或传 `overwrite: true`）；
    - **安全复制白名单**：只复制静态原型资产（`.html`, `.htm`, `.css`, `.js`, `.mjs`, `.json`, `.png`, `.jpg`, `.jpeg`, `.webp`, `.gif`, `.avif`, `.svg`, `.woff`, `.woff2`, `.ttf`, `.otf`），自动跳过隐藏文件/目录、符号链接、`node_modules`、`.git`、`.pm-studio`、以及与目标目录重叠的路径；
    - **容量硬限与原子落盘**：最多 200 文件、单文件 ≤ 4 MiB、总计 ≤ 64 MiB；先复制到工作区 `.pm-studio/tmp/` 临时暂存目录，全部校验通过后在工作区独占锁保护下原子替换/迁入目标画布目录（超限或失败时立即清理暂存目录，不留脏文件，且避免触发单次 JSON ChangeSet 8 MiB 上限）；
    - **自动生成 `canvas.json`**（若源目录未自带合法 `canvas.json`）：按顶层 `.html` 列表生成 `{version: 1, title, pages: [{file, title, size: [1920, 1080]}], links: [...]}`；若源目录自带合法 `canvas.json` 则原样保留；
    - **原子更新 `.pm-studio/adoption.json`**（同目录临时文件 + `rename`）：记录 `stage: "baseline_ingested"`、`canvas_dir`、`ingested_boards: [{board_file, source_file, source_sha256, title, external_dep_count}]`、`external_dep_warnings`，**绝不写源目录一字节**。

### 2.2 `.pm-studio/adoption.json` 机器纳管契约（版本化 JSON）

```json
{
  "schema_version": 1,
  "source_root": "/abs/canonical/path/to/upstream",
  "same_directory": false,
  "detected_kind": "html_prototype",
  "stage": "bound | baseline_ingested | reverse_drafted | verified",
  "bound_at": "2026-12-25T14:50:00Z",
  "last_scanned_at": "2026-12-25T14:50:00Z",
  "source_digest": "<sha256>",
  "codegraph_available": false,
  "summary": {
    "text": "静态 HTML 原型：6 个页面，18 个设计 Token，2 处外链依赖",
    "frameworks": [],
    "ui_libraries": [],
    "page_count": 6,
    "token_count": 18,
    "doc_count": 1,
    "backend_clue_count": 0,
    "external_dep_count": 2,
    "spa_risk": false
  },
  "canvas_dir": "pm/artifacts/prototype",
  "ingested_boards": [
    {
      "board_file": "index.html",
      "source_file": "index.html",
      "source_sha256": "<sha256>",
      "title": "控制台首页",
      "external_dep_count": 1
    }
  ],
  "external_dep_warnings": [
    {
      "file": "index.html",
      "line": 7,
      "kind": "script",
      "url": "https://cdn.tailwindcss.com"
    }
  ],
  "file_fingerprints": {
    "index.html": "<sha256>"
  }
}
```

### 2.3 `project_adopt_scan` 扩展契约（0 新增工具，0 Core 10 字节增量）

`ProjectAdoptScanInput`（全部新增字段 `#[serde(default)]`，旧调用 100% 兼容）：

```rust
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectAdoptScanInput {
    /// scan（默认，纯只读）| bind（绑定源目录写 .pm-studio/adoption.json）| ingest_html（HTML 0-Token 无损收编到画布）| check_drift（对比上游变化）
    #[serde(default)]
    pub action: Option<String>,
    /// 项目内相对子目录（兼容旧参数；与 source_root 二选一）
    #[serde(default)]
    pub path: Option<String>,
    /// 外部只读源目录绝对路径（支持跨目录纳管，仅只读访问，拒绝 / 与主目录根）
    #[serde(default)]
    pub source_root: Option<String>,
    /// auto | html_prototype | source | axure | pm-docs
    #[serde(default)]
    pub mode: Option<String>,
    /// ingest_html 的目标画布相对路径（默认 <data_root>/artifacts/prototype）
    #[serde(default)]
    pub target_dir: Option<String>,
    /// ingest_html 当目标画布非空时是否允许覆盖（默认 false，Fail-Closed）
    #[serde(default)]
    pub overwrite: Option<bool>,
    #[serde(default)]
    pub max_pages: Option<usize>,
    #[serde(default)]
    pub max_files: Option<usize>,
}
```

- **并发锁与安全边界（`resolve_source_root` + 锁分级）**：
  1. **读写锁分级（防并发竞态）**：`action: "scan"` 纯只读不要求工作区已初始化（支持立项前预检）；`action: "check_drift"` 只读打开工作区（`Workspace::open_readonly(root)?`）；`action: "bind"` 与 `action: "ingest_html"` **必须获取 `Workspace::open(root)?` 独占写锁**后再落盘 `.pm-studio/adoption.json` 与画布基线（写操作不得在无锁状态直接落盘）；
  2. 若传 `source_root`：必须为绝对路径、不能含 `\0`、规范化后必须存在且为目录；拒绝文件系统根（`/` 或盘符根）和用户主目录根（`$HOME`）本身，防止误扫全盘；
  3. 若传 `path`：沿用现有 `checked_path(&workspace_root, relative)`，严格限定在项目内；
  4. 两者皆空：若 `.pm-studio/adoption.json` 存在则自动读取其 `source_root`，否则退回 `workspace_root`（完全兼容旧单测）；
  5. **防本机路径泄露到 Git**：在 `.agents/skills/pm-studio/scripts/setup.mjs` 的 `localState`（`.gitignore` 生成列表）加入 `'adoption.json'`，确保含本机绝对路径的 `.pm-studio/adoption.json` 默认不入用户 Git 仓库。
- **在 `src/api/schema.rs` 补枚举提示**：为 `project_adopt_scan` 的 `action`（`["scan","bind","ingest_html","check_drift"]`）与 `mode`（`["auto","html_prototype","source","axure","pm-docs"]`）添加枚举校验，并在 `src/api/examples.rs` 添加 3 条精简示例（`bind`、`ingest_html`、`check_drift`）。

### 2.4 首屏 A-to-A 交接面：`project_open(initialize:null).summary.adoption` 与 `studio.rs`

- 在 `src/api/summary.rs` 的 `project_open_summary()` 中：若 `.pm-studio/adoption.json` 存在，附加精简 `summary["adoption"]`（无该文件的老项目**不附加**，100% 兼容旧输出）：
  ```json
  "adoption": {
    "source_root": "/abs/path/to/upstream",
    "detected_kind": "html_prototype",
    "stage": "baseline_ingested",
    "source_exists": true,
    "source_drifted": false,
    "page_count": 6,
    "ingested_boards": 6,
    "canvas_dir": "pm/artifacts/prototype",
    "external_dep_warnings": 2,
    "spa_risk": false,
    "codegraph_available": true,
    "next_action": "清理 2 处外链 CDN，再基于画布基线反推 feature-list / business-flow / 现状 PRD 与缺口决策卡"
  }
  ```
- **智能 `stage` 推断（零额外维护成本）**：
  - 读取 `adoption.json` 的基础阶段，并结合工作区实际文件自动推进显示：若已有 `docs`（含 PRD/feature-list）则展示 `reverse_drafted`；若相关产物已签收则展示 `verified`；
  - `source_drifted` 在 `project_open` 时做轻量指纹比对（文件数 ≤ 2,000 时毫秒级完成；若源目录已不存在则 `source_exists: false`，不报错阻塞打开项目！）。
- 在 `src/studio.rs` 的 `project()` 返回体增加 1 行 `"adoption": crate::adoption::studio_summary(ws.root()),`（文件行数 582 → 584 ≤ 600）。

### 2.5 运行态 Demo / 前端快照抓取脚本（`.agents/skills/pm-studio/scripts/capture-snapshot.mjs`）

- 与 `verify-browser.mjs` 同级随包分发，**必须在 `.agents/skills/pm-studio/scripts/setup.mjs` 的 `skillFiles` 数组中注册**；
- 复用 `verify-browser.mjs` 相同的本机 Playwright / Chrome 探测约定（支持 `PM_STUDIO_PLAYWRIGHT`、`PM_STUDIO_BROWSER=chrome`）；缺 Playwright 时优雅输出 `{ ok: false, code: "CAPTURE_UNAVAILABLE", hint: "..." }` 并退出非零，不崩溃；
- CLI 接口（与 `verify-browser.mjs` / `verify-editability.mjs` 一致，安装后位于 `.agents/skills/pm-studio/scripts/capture-snapshot.mjs`）：
  ```sh
  node .agents/skills/pm-studio/scripts/capture-snapshot.mjs \
    --root <工作区根> \
    --url http://127.0.0.1:3000 \
    --routes /,/orders,/settings \
    --out pm/sources/captured \
    [--viewport 1920x1080] \
    [--to-canvas pm/artifacts/prototype]
  ```
- **安全与确定性约束**：
  1. `--url` **默认仅允许回环地址**（`http://127.0.0.1:*` / `http://localhost:*`），防止 SSRF；
  2. `--out` / `--to-canvas` 必须严格在 `--root` 内部且不含符号链接逃逸；
  3. 单路由硬超时 20s，总路由上限 20 页；
  4. 每页输出：`screenshots/<slug>.png`（全页实拍图）、`tokens.json`（聚合后的高频颜色/字体/字号/圆角/间距计算样式）、`pages/<slug>.html`（剥离 `<script>` 与敏感 runtime 节点、内联关键计算样式后的静态 DOM 快照），以及总索引 `capture-manifest.json`（记录源 URL、时间、视口、每页摘要）；若传 `--to-canvas` 则自动写入目标画布并生成/合并 `canvas.json`。

### 2.6 A-to-A 逆向认知协议（`.agents/skills/pm-studio/references/reverse.md`）

新建按需加载的 `.agents/skills/pm-studio/references/reverse.md`（≤ 6,500 B，注册进 `setup.mjs` 的 `skillFiles`），定死 4 块硬规则：

1. **开局判断与双目录纳管**：
   - 先看 `project_open(initialize:null).summary.adoption`；若尚未绑定且用户给了外部 HTML/Demo/代码目录，先调 `project_adopt_scan(action:"bind", source_root:"<绝对路径>")` 建契约；
   - **源目录绝对只读红线**：绝不往 `source_root` 写任何文件、不执行其构建/启动脚本（除非用户显式要求本地启动预览）。
2. **三类起点的确定性流水线**：
   - **路径 A｜AI 画的 HTML / 静态原型（`html_prototype`）**：
     1. 调 `project_adopt_scan(action:"ingest_html")` 0-Token 原样收编进唯一画布（**严禁擅自重写推倒原设计**）；
     2. 若 `external_dep_warnings > 0`：仅做最小离线化修复（内联/本地化外链 CSS/字体/占位图），跑 `design_measure` 确认离线不白屏、无溢出；若 `spa_risk: true` 按 `canvas-advanced.md` 拆多页；
     3. 逐页读取画布 HTML，逆向产出 `feature-list.md`、`business-flow.md`、现状 PRD（每页绑 `<!-- pm:board=<file>.html -->` 与 `[Rxx]`）；
     4. 把页面里没画清楚的异常态、权限、边界规则、mock 假数据口径，按三态分离落成 **WP1 L2/L3 决策卡**。
   - **路径 B｜可运行 Demo（`source` 且小规模前端原型）**：
     1. `scan` + 若 `codegraph_available: true` 先用 `codegraph explore` 摸清路由与核心组件；
     2. 若本机已有运行地址，优先用 `capture-snapshot.mjs` 抓截图 + Token + 静态 DOM 快照（≤ 8 页可全收编，> 8 页只把本轮要改的 1–3 页收编进画布）；跑不起来时退回源码静态分析 + 按需复刻；
     3. 产出三件套与缺口决策卡。
   - **路径 C｜真实工程项目 / Axure / 历史文档（`source` / `axure` / `pm-docs`，OpenSpec 增量式）**：
     1. 结合 `project_adopt_scan`（前端路由 + `backend_clues` 后端 API/Schema）+ `.codegraph/`（如有），**只建轻量现状底座**落 `pm/sources/`：**产品现状地图**（`domain: business`）、**存量设计 Token 基线**（`domain: ui`）、**文档与代码冲突卡**（0–3 张 WP1 决策卡）；
     2. **严禁全量重写老 PRD 或重画不改的老页面**；
     3. 后续新需求走 **Delta 模式**：用 `prd-feature` 显式区分「现状复用」与「本次新增/变更」，仅把受影响的 1–3 页拉进画布改造；开局遇 `source_drifted: true` 时先调 `project_adopt_scan(action:"check_drift")` 只增量刷新变更部分。
3. **三态分离防幻觉铁律（阻断 A-to-A 幻觉传染）**：
   - **已证实事实（Confirmed）**：页面/代码中确凿存在的字段、路由、状态枚举、交互，写进现状地图与 PRD，每条必须标注来源文件或页面名；
   - **推断口径（Inferred）**：从命名/UI 合理猜出的规则、Demo 里写死的 mock 是否算正式规则 → **禁止静默写死成既定规则**，必须落 **WP1 L2 推荐先行决策卡**（带 `impact_scope`）；
   - **缺失/盲区/冲突（Unknown / Conflict）**：未画出的异常态/空态/权限模型、代码与老文档冲突、方向/范围/合规不明 → 必须落 **WP1 L2/L3 决策卡**。
4. **A-to-A 交接验收清单（供自检与 WP5 外部只读评审共用）**：
   - 保真度：画布基线与 `adoption.json` 的 `ingested_boards[].source_sha256` 可核验，未擅自重画；
   - 离线物理实测：`external_dep_warnings` 已处理、`design_measure` 确认无白屏/严重溢出；
   - 三态诚实度：现状事实有出处，推断与盲区已落 L2/L3 决策卡，无 mock 假数据冒充正式规则；
   - 锚点闭环：已收编画板 ↔ PRD `<!-- pm:board=... -->` ↔ `[Rxx]` 对齐。

---

## 3. Milestone 3：WP0-B —— B 面极薄双目录立项弹窗 + 概览纳管状态投影

> **前提**：Milestone 2（WP0-A）的全部单测与 A-to-A 真实接力验收通过后，再实施本阶段。

### 3.1 Node 宿主薄编排模块（`src/studio/onboarding_host.mjs`，纯 Node，不进浏览器 `assets`）

提供 2 个 RPC 处理函数，供 `src/studio/projects.mjs` 极薄转发（保持 `projects.mjs` 行数 **≤ 775**，不触 776 棘轮）：
1. **`onboardPreview({ source_root })`**：
   - 校验 `source_root` 为本机绝对目录路径；
   - 调用现有公共 CLI：`pm-studio --root <source_root> call project_adopt_scan --input '{"action":"scan","source_root":"<source_root>"}'`（纯只读、零副作用）；
   - 返回给弹窗的精简业务摘要：`{ detected_kind, summary, page_count, token_count, backend_clue_count, external_dep_count, spa_risk, codegraph_available, suggested_name }`。
2. **`onboardCreate({ mode, name, target_root, source_root, ingest_html, hosts })`**：
   - 校验参数：`target_root` 为合法绝对路径（若不存在则 `fs.mkdirSync(target_root, { recursive: true })`）；`mode === "adopt"` 时 `source_root` 必须为已存在的绝对目录；
   - **`setup.mjs` 确定性定位链**（因为 `build.rs` 仅自动打包 `src/studio/*.{html,mjs,css}`，不内嵌 `.agents/skills/pm-studio/scripts/setup.mjs`）：
     1. 环境变量 `PM_STUDIO_SKILL_DIR`（若设置）下的 `scripts/setup.mjs`；
     2. 相对当前运行二进制 `program` 向上探测：`<bin>/../../../.agents/skills/pm-studio/scripts/setup.mjs`（仓库 `target/{debug,release}/pm-studio`）或 `<bin>/../../../../.agents/skills/pm-studio/scripts/setup.mjs`（已安装项目 `.pm-studio/runtime/bin/pm-studio`）；
     3. 已有最近项目/当前打开项目中的 `.agents/skills/pm-studio/scripts/setup.mjs`；
     4. 若全部未找到，返回清晰中文错误（不抛原始 `ENOENT`）。
   - **长耗时防断连**：`setup.mjs` 含二进制拷贝与 MCP 探活，耗时可能达 5–15 秒；在 `src/studio/server.mjs` 对 `/api/onboard_create` 放宽超时（如 `req.setTimeout(60000)` / `res.setTimeout(60000)`），子进程 `runCore` / `setup.mjs` 超时设为 60s，避免被默认 10s HTTP 超时腰斩。
   - **全部复用 A 面公共链路（0 私有实现、0 新增 `studio-*` 命令）**：
     1. 若 `target_root` 尚无 `.pm-studio/project.json`，调用公共 CLI：`pm-studio --root <target_root> call project_open --input '{"initialize":{...}}'`；
     2. 调用定位到的 `setup.mjs`（`--root <target_root> --hosts <hosts || "codex,claude-code,deepseek-harness"> --binary <当前运行二进制>`）完成项目级 Skill、运行时与 MCP 挂载（若已安装则幂等校验更新）；
     3. 若 `mode === "adopt"`：
        - 调用公共 CLI：`pm-studio --root <target_root> call project_adopt_scan --input '{"action":"bind","source_root":"<source_root>"}'`；
        - 若 `ingest_html === true` 且扫描类型为 `html_prototype`：调用公共 CLI `pm-studio --root <target_root> call project_adopt_scan --input '{"action":"ingest_html"}'`；
     4. 将 `target_root` 写入 `recent.json` 并返回 `load(target_root)` 快照，浏览器直接进入新立项的项目页！

### 3.2 浏览器立项弹窗（`src/studio/onboarding_dialog.mjs`，注册进 `server.mjs` `assets` 表，0 `node:*` 导入）

- **入口**：`src/studio/library.mjs` 顶栏在「打开本地项目」左侧新增主按钮 **「新建 / 纳管项目」**；
- **弹窗内容（全中文 L1，简洁直观）**：
  - 顶部两档切换：**「纳管已有项目（HTML / Demo / 真实工程）」** / **「从 0 开始新建」**；
  - **字段 1｜源目录（对谁进行纳管，仅纳管模式显示）**：绝对路径输入框 + **「选择目录」按钮（直接复用现有 `api('pick')` 原生文件夹选择器）** + 提示语「只读纳管，绝不修改原目录任何文件」；
    - 选完/失焦后自动调用 `api('onboard_preview', { source_root })`，在下方即时渲染识别卡片：如「已识别：静态 HTML 原型 · 6 个页面 · 发现 2 处外链资源提醒」或「已识别：前端/全栈工程（React / Tailwind）· 18 个页面 · 检测到代码索引」。
  - **字段 2｜目标目录（纳管到哪里 / 存放在哪里）**：绝对路径输入框 + **「选择目录」按钮（复用 `api('pick')`）**；当用户填完源目录且目标目录为空时，自动建议 `<源目录父级>/<项目名>-pm` 独立目录（可自由修改，若与源目录相同则温和提示「仅在目录内写入 pm/ 与 .pm-studio/，不改业务源码」）；
  - **字段 3｜项目名称**：自动按源/目标目录名预填，可改；
  - **智能勾选项**：识别为 `html_prototype` 时默认勾选 **「立项时自动原样收编到原型画布」**；
  - 点击 **「确认立项并进入」** → 调用 `api('onboard_create', ...)` → 成功后自动打开项目首屏（若勾选了 HTML 收编，切到「原型」即可直接看到全部页面！）。

### 3.3 概览页纳管状态条与冷启动修复（`src/studio/overview_view.mjs`）

1. **L1 纳管状态条**（当 `data.adoption` 存在时展示在概览顶部，全中文，0 工程术语裸露）：
   - 展示：中文类型标签（`HTML 原型` / `源码工程` / `Axure 原型` / `历史文档`）、阶段标签（`已纳管待理解` / `画布基线已收编` / `已完成现状反推` / `已验收`）、已收编页数；
   - 若 `source_drifted === true`：显示琥珀色提醒「上游源目录有新变动，建议同步给 AI 做增量刷新」；
   - 若 `external_dep_warnings > 0`：显示提醒「发现 N 处外链资源，建议离线化处理以防验收白屏」；
   - 提供一键按钮 **「复制给 AI 的逆向建档指令」**（引导外部宿主读 `references/reverse.md`、基于 `summary.adoption` 完成三件套反推与 L2/L3 决策卡输出）；
   - 具体源目录绝对路径与外链明细折叠在 `<details><summary>查看纳管来源明细</summary>...</details>` 中（严格遵守 L1 净度红线）。
2. **修复冷启动「路径 B」文案**：
   - 将原指向已删除协议的坏文案更新为覆盖「AI 画的 HTML / Demo 项目 / 真实工程 / 历史文档」，并指向新的 `references/reverse.md` 与 `project_adopt_scan(action:"bind")` 闭环；同时在冷启动卡片提供一个按钮直接唤起「新建 / 纳管项目」弹窗或复制最新指令。

---

## 4. 验收标准与实测矩阵（必须逐项通过）

### 4.1 机器门禁与预算检查（全部 exit 0）
1. `cargo fmt --check`
2. `cargo check --locked`
3. `cargo clippy --locked --all-targets -- -D warnings`
4. `cargo test --locked -- --test-threads=1`（含新增单测：单模式老项目兼容、`html_prototype` 识别+外链体检、Monorepo+后端线索、`bind` 只读跨目录、`ingest_html` 防自循环+防误覆盖+`source_sha256` 映射、`check_drift`、`project_open.summary.adoption`）
5. `python3.11 -m unittest tests.test_post_generation_hook tests.test_repository_contract -q`（V1 35 项基线零回归）
6. `node scripts/check_architecture_guard.mjs`（PASS：全部文件体量/棘轮/浏览器零 `node:*`/L1 净度）
7. 字节与工具数断言：
   - Core 10 工具 compact JSON **≤ 7,500 B**（且为 **7,471 B**，0 增量）；
   - Full 41 工具 compact JSON **≤ 34,000 B**，标准工具总数仍为 **41**；
   - `SKILL.md + workflow.md` **≤ 15,000 B**（预计 ≤ 14,600 B）。
8. `node --test tests/project_studio.mjs tests/project_studio_views.mjs tests/workbench.mjs tests/canvas.mjs`（含新增 B 面测试：顶栏无双模式胶囊、双目录立项弹窗预览与创建、HTML 自动收编进画布、概览 L1 纳管状态条净度）。
9. RQG：`audit` 与 `verify --profile quality-guard-profile` → `ACCEPT`。

### 4.2 A-to-A 真实跨会话接力实测（WP0-A 核心验收，必须产出证据日志）
不启动 B 面，用隔离临时目录（放 `.tmp/v5-1-verify/wp0-a2a/`）跑通以下 2 条真实 A-to-A 链路并留存命令与 JSON 输出证据：
1. **HTML 原型双目录纳管 → 跨会话接力**：
   - 准备外部只读目录 `src-html/`（含 3 个 `.html` 页、1 个 `styles.css`、1 处外链 CDN `<script src="https://cdn.tailwindcss.com">`、1 个软链接诱饵）；
   - **Agent 1 动作**：对空目标目录 `ws-html/` 调 `project_open(initialize)` → `project_adopt_scan(action:"bind", source_root:"<src-html>")` → `project_adopt_scan(action:"ingest_html")`；校验 `src-html/` 文件清单与哈希 **100% 未变更**、软链接未复制、`ws-html/pm/artifacts/prototype/canvas.json` 已生成、`external_dep_warnings` 准确检出 1 条；
   - **Agent 2（零上下文）动作**：仅调 `project_open(initialize:null)`，断言 `summary.adoption` 完整给出 `detected_kind="html_prototype"`, `stage="baseline_ingested"`, `source_drifted=false`, `ingested_boards=3`, `external_dep_warnings=1`, `next_action`；随后修改 `src-html/` 中 1 个文件，Agent 2 再次调 `project_open(initialize:null)` 断言 `source_drifted=true`，再调 `project_adopt_scan(action:"check_drift")` 精准列出该变更文件。
2. **源码工程双目录纳管（含 Monorepo + 后端线索 + `.codegraph`）**：
   - 准备外部只读目录 `src-repo/`（含 `web/package.json`、`web/src/pages/Orders.tsx`、`backend/openapi.yaml`、`prisma/schema.prisma`、`.codegraph/` 目录）；
   - `bind` 后校验 `detected_kind="source"`、`codegraph_available=true`、`pages` 识别出 `/orders`、`backend_clues` 识别出 `openapi.yaml` 与 `prisma/schema.prisma`、`src-repo/` 零写入。
3. **运行态快照脚本验证**：
   - 在本机启一个临时 `http://127.0.0.1:<port>` 静态测试页，运行 `capture-snapshot.mjs`（若本机有 Playwright/Chrome 验证真实落盘 `capture-manifest.json` + PNG + `tokens.json` + HTML；并测试非法非回环 URL `https://example.com` 被拒绝）。

---

## 5. 提交策略与文档同步

- 建议按 **3 个原子本地 Commit（均不 `git push`）** 提交，便于逐段审计：
  1. `refactor(v5.1): 融合快速与严格模式为单一实用默认模式`
  2. `feat(v5.1-wp0a): A面双目录只读纳管、4类深度扫描与HTML无损收编`
  3. `feat(v5.1-wp0b): B面双目录纳管立项弹窗与概览纳管状态投影`
- 同步更新 `ROADMAP.md` 与 `docs/pm-studio-v5-1-autopilot-direction.md` 的 WP0/单模式进展记录；
- 所有验证日志与截图归档到 `.tmp/v5-1-verify/wp0/`（不入 Git），最终 `git status --short` 保持干净。
