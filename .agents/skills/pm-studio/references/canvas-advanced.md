# PM Studio 内置画布 · 进阶与排障（低频）

平时不读。遇到并发锁/历史检查点/声明式交互/存量 SPA 拆页修复时按需查本节。

## 并发事务与并发锁

- `design_edit` / `project.save` 支持 `scope:"file"` + `file_hashes:{file:sha256}`：只校验本次目标 HTML/CSS 摘要（全局 `revision`/`fingerprint` 兼容）。`addBoard`/`updateBoard`/`deleteBoard` 在持锁临界区重读 `canvas.json` 后按目标 `file` 条目级合并，`board-N.html` 锁内分配，多 Agent 并发建页互不冲突。
- `writing.lock` 是 JSON `{pid,started_at,token}`。HTTP 用异步 `saveAsync()`（15→30→60ms 退避，总 3000ms，不阻塞 SSE）；Rust 用同步 `save()` 的 `Atomics.wait`。死 PID 立即回收；锁损坏且 mtime>30s 才回收；PID 复用看 `started_at>120s`。回收前比对 `token` 未变。
- 浏览器遇 `409 WORKSPACE_BUSY` 提示「正在排队保存…」并自动退避重试 4 次。人工编辑（`before_fields`+稳定 `selector`）遇同页 AI 改动只能所有触及字段仍等于基线时锁内重放（`rebased:true`），否则 `EDIT_CONFLICT`，不静默覆盖；`path` 仅作界面降级重选。

## 合法编辑历史、检查点与锁定

- `history[]` 每条 `{id,file,before,after,at,owner:"human"|"ai",actor_id,group_id,summary,undone}`；人工/AI 各 40 条、总 16MiB。`undo`/`redo` 按 owner 隔离并做同页字段级反向重放，冲突 `UNDO_CONFLICT`；AI 强制 owner=ai。人工 addBoard/deleteBoard 可 ⌘Z。
- `group_id` 检查点存 `.pm-studio/canvas/<hash>/checkpoints/<group_id>.json`：仅显式 `group_id` 或 `batch`/`syncComponent`/`addBoard`/`deleteBoard` 创建（单步 AI 不占 16 槽）；同 group 绑定 owner+actor（`GROUP_OWNERSHIP_MISMATCH`）；同轮改同文件须核对上次 after 摘要，被其他修改插入则 `interrupted:true` → `rollback_available:false`。`undoGroup` 按 `board_entries` 条目级恢复 `canvas.json`，不动人后来新建/改名的其他画板。超 16 轮/单轮16MiB/总32MiB 置 `rollback_available:false` 与 `rollback_reason`。
- 锁定是协议护栏：`effectiveLocked` 沿祖先读最近 `--pm-locked`（`0` 显式解锁）；破坏性动作还递归检查锁定后代（`delete`、`inner_html`、`deleteBoard`、`syncComponent`、`group`/`ungroup`、`reorder`/`reparent`、`insert` 父容器、`override` 路径前缀等）→ `ELEMENT_LOCKED`。`editRule`/`editToken` 禁写 `--pm-locked`；不直接命中被锁 `#id` 的共享类规则与全局 `editToken` 放行。`project.save` 默认拦截，仅同源浏览器显式解锁或 `force_locked:true` 例外。
- 样式白名单支持 `var(--token)` 颜色/阴影、`width`/`height` 的 `100%`/`auto`/`fit-content`/`max-content`/`min-content`、`hidden` 属性；6 类 Token 在 `source.mjs`/`catalog.mjs` 由单测锁一致。新增 `editToken`、`editRule`、`deleteRule`、`syncComponent`（`components/<name>.html` 同步未锁定 `data-pm-component` 实例）、`reorder`、`reparent`、`group`、`ungroup`。

## design_measure（只读空间自检）

`design_measure {directory,file,state?,viewport?=[w,h],selectors?<=64,actor?,run_id?,screenshot_path?}` 用本机 Playwright 真实 Chrome 测量，返回 `viewport`、`scroll_size`、`horizontal_overflow`、`elements[]`（rect/计算样式/visible/clipped）、`issues[]`（HORIZONTAL_OVERFLOW / CLIPPED / SIBLING_OVERLAP / OUT_OF_BOUNDS / UNNAMED_CONTROL / SMALL_FONT <11px）。缺 Playwright `MEASURE_UNAVAILABLE`；硬超时 15s `MEASURE_TIMEOUT` 并清临时端口；`page.route` 封锁非本机请求。`screenshot_path` 只许 `.tmp/` 或 `.pm-studio/tmp/` 相对路径。`design_measure.design_warnings` 扩展：`DEBUG_ANNOTATION_LEAK` 覆盖「流程演示」「来源标识」「评审关注」「评审原型」「规则基线」「示例读数」「仅作占位演示」「当前会话内示例」「P1 预留」等及 `.flow-bar`/`.review-strip`/`[data-trace-ref="flow-demo"]`；`DEMO_COPY_DENSITY` 单页≥3 次示例/mock 告警；`SUBPAGE_IN_PRIMARY_NAV` 拦主导航子页；`EMPTY_VIEWPORT_RATIO` >35%；多页 layout 比对 `.avatar` 与 `.brand`/`header h1`，不一致 `INCONSISTENT_GLOBAL_CHROME`。这些是体检信号，不代替实拍审阅。

## design_requests（人 → AI 指令闭环）

`.pm-studio/canvas/<hash>/requests.json`（独立 `requests.lock`，≤200 条）字段 `{id,status:pending|claimed|done|rejected|cancelled,file,board_id,file_hash,targets[],prompt<=2000,snippet<=4096B,created_at,actor,run_id,lease_expires_at,group_id,resolution_note}`。

`design_requests {directory,action,id?,status?,actor?,run_id?,group_id?,note?,reason?}`：`list`/`claim`（id+actor+run_id 原子校验 pending 或过期 claimed，写 5 分钟租约，返 `request/stale/resolved_targets/subtree/file_hash/revision/fingerprint/tokens`）；`renew`/`complete`/`reject` 只当前认领者（否则 `REQUEST_NOT_OWNED`）；`complete` 已取消 `REQUEST_CANCELLED`；`release` 回 pending，`cancel` 置 cancelled。同 run_id 的 `design_generation` 自动续期。完成后审阅条是设计态，不改 M4 业务验收。内置 `pm-tasks` 插件把 pending/claimed 画布指令贡献为 Agent 任务（键 `pm-tasks:canvas:<project_key>:<request_id>`）。

## 声明式交互契约与 0-Token 快捷元件

- `data-pm-goto` 仅接受原型目录内相对 `.html/.htm` + 可选 `?state=[\w-]+` 或 `#back`；`data-pm-toggle="#id"` 切换 hidden；`data-pm-tab-group`/`data-pm-tab`/`data-pm-tab-panel` 切面板；`data-pm-toast` 提示。`server.mjs` 注入 `bridge.js` 在画布/演示/试用/独立预览执行；ZIP 导出由 `package.mjs` 注入 <2 KiB 无依赖解释器；裸 file:// 不注入。`catalog.mjs` 解析 `data-pm-goto` 成 `element_links`。
- 0-Token 快捷元件：`insert kind:"text"`→`<p data-pm-added="1" ...>`；`box`→`<div data-pm-added="1">`；`card`→`<section data-pm-added="1" aria-label="内容卡片">`；另有 button/input/badge/divider/image。`POST /upload` 只收光栅图 png/jpg/jpeg/webp/gif/avif（魔数校验、≤4MiB、assets/ 落盘），拒 SVG。`design_read` 每节点返 `human_draft`/`locked`。
- 双模拖拽：Flex/Grid 拖显蓝插入线→`reorder` 重排 DOM；自由定位按防连带跳位规则（父级 static 且未锁且无其他 absolute 后代可同批补 `position:relative`，否则按当前包含块，不碰父容器）。多选支持 6 对齐 2 分布、批量样式、`group`/`ungroup`、⌘C/⌘V（同页 16px 偏移、跨板去重 id）与图层拖拽。总览单板缩放≥0.45 可原位改字/拖动/调属性，Esc 返回编排；进阶属性有自由定位、锁定、尺寸模式、边框阴影、内边距/圆角、Token 色块、本地光栅图替换。

## 既有原型增量升级与拆页修复

旧单文件 SPA+旧格式无锚点 PRD 不推倒重来：① 先读并保留 `pm/sources/`、`pm/decisions/`、PRD 与 `rules.json` 业务事实；② `doc_edit` 为旧 PRD 补 `[Rxx]` 锚点再 `doc_compile_contract` 重投影（共享 `rule_contract`，旧无锚点 PRD 会显示「查看 PRD（待补锚点）」）；③ 拆独立多页 HTML + 共享 `styles.css`/`app.js`/`canvas.json`（或每页唯一 `?state=`），`design_generation` 报进度，`design_measure` 到 `design_warnings == []`；`SINGLE_BOARD_COLLAPSE`、`INVALID_DESIGN_PLAN`、`DUPLICATE_PAGE_SCREENSHOTS` 是硬门禁；④ 逐页重新登记验收、独立截图，报告明确 AI 自评待人工复核。
