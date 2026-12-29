# 逆向与存量接入

> 按需加载。适用于已有 HTML 原型、可运行 Demo、真实工程、Axure 包与历史文档。

## 1. 开局判断与双目录纳管

- 开局先看 `project_open(initialize:null).summary.adoption`（存在才返回）。
- 尚未绑定时：若用户给了外部 HTML / Demo / 源码目录，调 `project_adopt_scan(action:"bind", source_root:"<绝对路径>")` 建契约（写 `.pm-studio/adoption.json`）；项目内目录可用 `path`；同目录纳管传 `source_root:<项目根>`（自动跳过 `data_root/`、`.pm-studio/`、`.agents/`）。
- **源目录绝对只读**：绝不往 `source_root` 写任何文件、不执行其构建/启动脚本（除非用户显式要求本地启动预览）。
- 4 类自动识别：`html_prototype`（静态 HTML 原型）、`source`（源码工程）、`axure`（Axure 包）、`pm-docs`（历史文档）。
- 动作：`scan`（默认，纯只读，可立项前预检）→ `bind` → `ingest_html` → `check_drift`。`bind`/`ingest_html` 独占写锁；`check_drift` 只读。
- `summary.adoption` 的 `source_drifted:true` 时先 `check_drift` 只增量刷新变化部分；`source_exists:false` 不阻塞打开项目，但要告知用户源目录已不在。

## 2. 三类起点的确定性流水线

### 路径 A｜AI 画的 HTML / 静态原型（`html_prototype`）

1. `project_adopt_scan(action:"ingest_html")` 0-Token 原样收编进唯一画布（默认 `<data_root>/artifacts/prototype`，可用 `target_dir`）；**严禁擅自重写推倒原设计**。收编走 M1 事务（`ingested_boards[].operation_id` 可核），旧画布在 `overwrite:true` 前自动归档到 `.pm-studio/archive/`。已有画布且非空会 `CANVAS_NOT_EMPTY`：先归档旧画布或显式 `overwrite:true`。目标画布含人工锁定（`--pm-locked` 非 0）→ `CANVAS_LOCKED`；已有指向该画布的有效签收 → `CANVAS_SIGNED`（Fail-Closed，无绕过参数）。单次提交上限为序列化后 8 MiB、单文件 4 MiB，超限 `INGEST_LIMIT_EXCEEDED`：只收编本轮要改的页面。
2. `external_dep_warnings > 0` 时做最小离线化修复（内联/本地化外链 CSS/字体/占位图），跑 `design_measure` 确认离线不白屏、无溢出；`spa_risk:true` 按 `canvas-advanced.md` 拆多页。
3. 逐页读画布 HTML，逆向产出 `feature-list.md`、`business-flow.md`、现状 PRD（每页绑 `<!-- pm:board=<file>.html -->` 与 `[Rxx]`）。
4. 页面里没画清楚的异常态、权限、边界规则、mock 假数据口径，按三态分离落成 WP1 L2/L3 决策卡。

### 路径 B｜可运行 Demo（`source` 且小规模前端原型）

1. `scan`；`codegraph_available:true` 时先用 `codegraph explore` 摸清路由与核心组件。
2. 本机已有运行地址时，优先用 `capture-snapshot.mjs` 抓截图 + Token + 静态 DOM 快照（≤8 页可全收编，>8 页只把本轮要改的 1–3 页收编进画布）；跑不起来退回源码静态分析 + 按需复刻。
3. 产出三件套与缺口决策卡。

### 路径 C｜真实工程项目 / Axure / 历史文档（`source` / `axure` / `pm-docs`，OpenSpec 增量式）

1. 结合 `project_adopt_scan`（前端路由 + `backend_clues` 后端 API/Schema）+ `.codegraph/`（如有），只建轻量现状底座落 `pm/sources/`：**产品现状地图**（`domain: business`）、**存量设计 Token 基线**（`domain: ui`）、**文档与代码冲突卡**（0–3 张 WP1 决策卡）。
2. **严禁全量重写老 PRD 或重画不改的老页面**。
3. 后续新需求走 Delta 模式：用 `prd-feature` 显式区分「现状复用」与「本次新增/变更」，仅把受影响的 1–3 页拉进画布改造；`source_drifted:true` 时先 `check_drift` 只增量刷新。

## 3. 三态分离防幻觉铁律

- **已证实事实（Confirmed）**：页面/代码中确凿存在的字段、路由、状态枚举、交互 → 写进现状地图与 PRD，每条标注来源文件或页面名。
- **推断口径（Inferred）**：从命名/UI 合理猜出的规则、Demo 里写死的 mock 是否算正式规则 → **禁止静默写死成既定规则**，必须落 WP1 L2 推荐先行决策卡（带 `impact_scope`）。
- **缺失/盲区/冲突（Unknown / Conflict）**：未画出的异常态/空态/权限模型、代码与老文档冲突、方向/范围/合规不明 → 必须落 WP1 L2/L3 决策卡。

## 3.1 渐进接管状态与来源复核

- `baseline_ingested` 只表示已发现并收编当前静态页面。未登记页面仍可按文件名和来源查询，须显示「已导入，尚未梳理规则或验收」，不得伪造正式登记或签收。
- `reverse_drafted` 仅在功能清单、业务流程和现状 PRD 三份材料都含来源锚点与实质正文时出现。只有标题、空模板或其他模块的旧签收不能推进阶段。
- `check_drift` 比较受纳管范围内的实际内容摘要。等长修改、C# 等源码、删除分别显示变化或删除。源目录丢失、扫描截断或深度限制时返回 `coverage: unknown|incomplete` 与具体未知项，不能以空变化当作已核实，也不会退回扫描项目根目录。
- 大型文件只保留长度摘要时同样标为 `coverage: incomplete`，不能据此宣称内容未变。只复核受影响文件可传 `files:["src/Refund.cs","refund.html"]`，路径必须是源目录内普通相对路径，返回只限该范围的变化或删除。
- 收编前会核对已收编页面和资源的来源摘要。未经锁定的本地 M7 改稿、新增资源也不能被 `overwrite` 覆盖，返回 `ADOPTION_LOCAL_EDIT_CONFLICT` 并保留画布。先在工作台通过 M7 合并或明确取舍，再重新收编。

## 4. 运行态快照：capture-snapshot.mjs

```sh
node .agents/skills/pm-studio/scripts/capture-snapshot.mjs --root <工作区根> \
  --url http://127.0.0.1:3000 --routes /,/orders,/settings \
  --out pm/sources/captured [--viewport 1920x1080] [--to-canvas pm/artifacts/prototype]
```

- `--url` 仅允许回环地址；`--out`（默认 `<data_root>/sources/captured`）/ `--to-canvas` 必须在 `--root` 内、位于 data_root 下且无符号链接逃逸。`--binary` 指定程序（缺省复用 `.pm-studio/runtime/bin/pm-studio` 或 `PM_STUDIO_BINARY`）。
- 单路由硬超时 20s、最多 20 页；输出 `screenshots/<slug>.png`、`tokens.json`、`pages/<slug>.html`、`capture-manifest.json`，全部经 `changes_prepare(auto_apply:true)` 同一个 M1 事务写入（返回 `operation_id`，journal 可核）。传 `--to-canvas` 时同事务写画布并合并 `canvas.json`；含 `--pm-locked` 的页跳过并列入 `skipped_locked`，有效签收页跳过并列入 `skipped_signed`，单张截图 >4 MiB 跳过并列入 `skipped_oversize`，损坏 `canvas.json` 报 `INVALID_CANVAS_CONFIG`。
- `changes_prepare.artifacts` 在 `sources/` 下只接受上面的快照文件（`screenshots/*.png`、`pages/*.html`、`tokens.json`、`capture-manifest.json`）；普通来源笔记须走 `changes_prepare.records`，直写 `.md` 等其它文件返回 `PATH_REJECTED`。
- 缺 Playwright 时返回 `{ok:false, code:"CAPTURE_UNAVAILABLE", hint}` 并非零退出。

## 5. A-to-A 交接验收清单（自检与 WP5 外部只读评审共用）

- 保真度：画布基线与 `adoption.json` 的 `ingested_boards[].source_sha256` 可核验，未擅自重画；
- 离线物理实测：`external_dep_warnings` 已处理，`design_measure` 确认无白屏/严重溢出；
- 三态诚实度：现状事实有出处，推断与盲区已落 L2/L3 决策卡，无 mock 假数据冒充正式规则；
- 锚点闭环：已收编画板 ↔ PRD `<!-- pm:board=... -->` ↔ `[Rxx]` 对齐。

收编只在原始内容与最近一次收编事务一致时刷新。已导入的页面、资源或配置有本地改稿时，先按 M7 合并。显式覆盖仍保留旧版归档语义，未纳管的旧文件和单独追加的显式解锁标注随旧版归档。阶段按纳管页面逐项复核，未知或过期来源不能计为已验收。
