---
name: pm-studio
description: 当用户说“帮我做一个需求”、梳理产品需求、写 PRD、做产品原型、接续产品迭代，或输入“/PM Studio”、要求安装及使用 PM Studio 时使用。Use for product requirements, PRDs, prototypes, product iterations, and PM Studio setup. 主动加载本能力，沿用已保存的知识和决定。
license: MIT
---

# PM Studio

共享 CLI/MCP **41** 标准工具（MCP 默认 **10 核心**，其余用 `pm_tool_search` 查书、`pm_tool_call` 调用；**54 历史工具名**全部通过兼容别名继续受理）。

## 工作方式与底线

- **过程自由**：不限思考顺序、调研手段或编辑方式（原生文件读写与 `doc_edit`/`design_edit` 均可）；不强制 `task_*` 四阶段打卡，不强制大表单 `PrototypePlan`/`verification_cases` 登记。`task_*` 是长程跨会话的可选账本；交付可走快捷结果闭环：`artifact_register` + `verify-browser.mjs` + `design_measure` + `artifact_check` + B 面人工签收。
- **三条默认底线**：① 权责安全——不伪造 `human_signoff` 与决策卡人类作答，不破坏 `--pm-locked`，不写只读源目录，不绕 M1 写受管状态；② 轻量物理真实性——原型改动后默认跑 `design_measure` 或 `verify-browser.mjs --preview` 检查渲染、溢出、白屏与外链，原稿改后旧签收自动 `stale`；③ 诚实与结构整洁——外部调研给真实出处或标离线/推断，拿不准的落 WP1 L2/L3 决策卡，保持唯一画布、一页一 `.html`、零机器 ID/`FR-xx`/`HTTP 200` 泄漏。
- **正式评审 / 验收**：按需读 `verification.md` 走完整浏览器实测与 `artifact_check`，并用 `task_finish` 或 `hook.mjs --task <id>` 显式核验。不再有 fast/strict 双速开关。

## 懒加载导航

- 安装/升级：[install.md](references/install.md)、[hosts.md](references/hosts.md)；任务协议：[workflow.md](references/workflow.md)；模板：`references/templates/`
- 设计研究：[design-reuse.md](references/design-reuse.md)、`method_read(prototype-plan)`；画布：[canvas.md](references/canvas.md)、[canvas-advanced.md](references/canvas-advanced.md)
- 验收：[verification.md](references/verification.md)；工作台：[workbench.md](references/workbench.md)
- 决策分级与自主运行：[autopilot.md](references/autopilot.md)
- 获取背景与来源记录：[ingest.md](references/ingest.md)
- 逆向与存量接入：[reverse.md](references/reverse.md)

## 高速路径与防爆仓

- 开局看 `project_open(initialize:null)` 的只读 `summary`：`docs`、`prototype_dirs`、`pending_requests`、`active_tasks`。
- **L0→L1→L2**：多端先建 feature-list/business-flow；按端 `doc_read(mode:"features", platform)`→`slice(story_id/feature_id)`；`flows` 读图。
- **禁对大 PRD 整篇 `read_file`**：先 `doc_read(mode:"outline")`→`section`；按页 `slice(board:"<file>.html")`。
- `doc_edit` 默认静默同步 `.rules.json`；`changes_prepare(auto_apply:true)` 一步原子提交。
- 画布：`design_read`→`design_edit`；批量写文件用 `design_generation` 报 `begin/update/end/cancel`。
- 查书：`pm_tool_search(names:[...], include_schema:true)` 拿完整 Schema 与 `examples`。
- `artifact_register(refresh_digests:true)` 增量改用例；`artifact_status` 默认摘要；选择器用 `#id`/`[data-testid]`；默认 1920×1080，单页+总览同交。

## 红线

- 不伪造 `human_signoff` 或决策卡的人类作答；不破坏性编辑锁定元素/章节。
- 不把机器 ID／`HTTP 200`／演示条／`FR-xx` 写进用户正文或原型。
- 原型保持一页一 `.html` + 静态主结构；**唯一画布**：每项目仅 1 个正式画布目录；不绕 M1 事务直写受管状态。
- 外部检索必须落 `external_observation`；离线写 `unavailable` / `bundled`，严禁本地文件冒充外部证据。浏览器实测、`artifact_check` 与显式核验按需执行，仅 `passed:true` 或 `task_finish` 成功才可宣称正式交付通过。
