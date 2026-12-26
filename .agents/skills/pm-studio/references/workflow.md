# PM Studio 任务协议

共享 **41** 个标准 CLI/MCP 工具；其余用 `pm_tool_search` 查书、`pm_tool_call` 调用。**过程自由、结果负责**：不限思考顺序与编辑工具，`task_*` 为长程可选账本；交付**快捷结果闭环**（`artifact_register` + `verify-browser.mjs` + `design_measure` + `artifact_check` + B 面人工签收）。

## 0. 统一工作契约

- 单一实用默认模式（无 fast/strict 开关）：直接写静态多页 HTML + CSS（可选 `canvas.json`），一页一 `.html`，主结构静态；过程自由，不强制 `task_*` 打卡或大表单。局部改先 `change_impact`/`design_snapshot`；B 面 `workbench_requests` list→claim→改→complete。
- 三条底线：权责安全、轻量物理检查（`design_measure` 或 `verify-browser.mjs --preview`）、诚实与引用一致。正式评审按需读 `verification.md`，走完整浏览器实测、`artifact_check` 与显式 `--task` 核验。

## 1. 开局、接续与存量建档

1. **打开**：`project_open`（已有项目传 `null`；首次 `initialize` 填名称/模式/数据目录等）。其只读 `summary` 附 `docs`、`prototype_dirs`、`pending_requests`、`active_tasks`（纯文件扫描），先看它。随后 `task_list`；旧任务用 `TaskContract.parent_id` 关联，`task_resume` 看 `delivery_status`/`invalidated_inputs`/`completion_issues`。已有外部 HTML / Demo / 源码 / Axure / 历史文档时，先读 [reverse.md](reverse.md)：`project_adopt_scan` 只读纳管（`bind`→`ingest_html`→`check_drift`），按三态分离协议产出轻量现状底座。
2. **创建任务**：`interaction`（`discuss`|`deliver`）、`scope`（`demo`|`project`）、`strategy`（`model_first`|`search_first`）独立填。`task_start` 提交 `{id, contract}`（目标、产物 ID、验收、授权依据、`context_refs`）；**直接使用已返回的 `task`/`context`/`next_action`/`project_revision`，不要再调 `task_resume`**。先查内部知识 `context_search`/`context_read`。
<a id="run-observation"></a>
3. **运行观测**：顶层带 `_trace:{task_id,run_id}`（CLI 可设 `PM_STUDIO_TASK_ID`/`PM_STUDIO_RUN_ID`）；外部工具在 `StageResult.activities` 声明 `tool`/`outcome`/`evidence_refs`。排障 `runtime_diagnostics` 或 `diagnostics --task <id> --run <run>`；未观察到 ≠ 未调用。
4. **写入与冲突**：写操作用 `{operation_id, expected_revision, input}`；`changes_prepare` 预览→`changes_apply({input:{id}})` 提交（公开文件仅限 `artifacts/`）。`changes_prepare` 可选 `auto_apply:true`：校验后同一 M1 事务原子落盘，返 `applied:true`/`receipt`/`revision`/`structure_warnings`，不残留 prepared；默认 false 两步，`experience_prepare` 仍两步。`REVISION_CONFLICT` 用最新 revision；`STAGE_CONFLICT` 按 `current_stage`/`allowed_next_stages` 修正。
5. **增量修改**：先 1 次只读 `change_impact`（目标页/规则/变更类型至少一项）看章节、规则、上下游页、资产、`verification_cases` 与 `change_tier`。① `ui_local`：免改 PRD/调研，改目标页→`verify-browser.mjs --preview --page <id>`→`artifact_register(refresh_digests:true)`；② `scoped_change`：只改受影响 PRD 章节、页面与用例；③ `full_delivery`：四阶段。用 `artifact_register(refresh_digests:true, upsert_verification_cases:[...], remove_verification_case_ids:[...])` 按 `id` 增量增改删单条，未提及不变；同传全量 `verification_cases` 会 `INVALID_INPUT`。选择器 `#id`/`[data-testid]`；`--preview` 仅预检。

## 2. 调研与决策骨架

- **外求**：新产品、新原型与关键流程变更默认至少 1 轮真实外部检索并打开一手页面，落盘 `external_observation`（真实 URL/出处、日期、`access_status`）。只列网址或凭记忆不算；无联网写 `access_status:"unavailable"`，**严禁本地文件或提示词冒充外部观察**。
- **模型推断**：`model_inference` 只能 `proposed`，由用户拍板（AI 自审 `accepted` 报 `INFERENCE_REQUIRES_HUMAN_APPROVAL`）。可写 `可选方案（方案 A / 方案 B）` 与 `推荐方案及理由`。
- **检查点**：`knowledge` 提交来源；`synthesis` 的 `Assessment`（含 `research`）：`conducted`/`reused` 需 `external_sources` 为 `obtained` 并逐项 `comparisons`；`bundled` 绑定 `method_read` 的 `prototype-plan`（`method_id`/`version`/`reference`/`digest`）与 `search_limitations`；`user_offline`/`bounded_change` 用 `basis_refs`+`rationale`。

## 3. 两段式 PRD、模板与单源双读

- **模板**：PRD 用 `prd-feature` / `prd-full` / `prd-logic`；调研用 `research-external` / `decision-card`（`references/templates/`）。仅显式 `template:` 触发 4 条结构门禁；`domain` / `assets` / `template` 可选。
- **两段式与锚点**：前半写全局业务 / 规则 / 状态机 Mermaid / 数据与接口；后半按画板/页面写 User Story、交互、字段与规则引用，附 `<!-- pm:board=<file>.html -->`。`[Rxx]` 锚点就近有序，禁堆文末。演练脚本只写 PRD，**严禁把演示条、评审关注、来源标识或 `FR-xx` 画进原型**。形态变化须同步 PRD。
- **单源双读**：先 `doc_read(mode:"outline")`，再按 `anchors`（≤16）或 `line_range` 调 `mode:"section"`；另支持 `contract`/`comments`/`history`。**`doc_read(mode:"slice")` 零物理双写**：可选 `board`/`boards`（≤16）/`rule_ids`/`include_global`（默认 true），返回 `global_sections`（≤4,000 字符，超限 `global_truncated`）、`matched_sections`、`matched_rules`、`available_boards`；`mode:"contract"` 也支持 `board`/`rule_ids`。`rule_contract` 用 `[Rxx]`+7 字段（`status`/`source_refs`/`actor`/`precondition`/`decision`/`effect`/`failure`）；`doc_compile_contract({path,write:true})` 投影 8 字段 JSON。**`doc_edit` 非评论写成功默认静默同步 `.rules.json`**（含 `[Rxx]` 或同目录已有），返回 `contract_sync`，不改 M4 状态；`sync_contract:false` 跳过。动作：`replace_section`/`insert_section`/`delete_section`/`upsert_rule`/表格行格/`comment_*`/`batch`≤32/`undo`/`redo`/`undo_group`/`accept_group`；`expected_digest` 自动 rebase。`allow_locked=false` 碰锁报 `CLAUSE_LOCKED`，`set_lock` 仅 `doc_edit_ui`。
- **L0→L1→L2**：多端先建 feature-list.md 与 business-flow.md；按端先 doc_read(mode:"features", platform) 再 doc_read(mode:"slice", story_id/feature_id)；doc_read(mode:"flows") 读 Mermaid。画布选区 claim 拿 current_file_hash 等直接 design_edit。
- **派单总线**：`workbench_requests` 的 `kind: workbench|project|doc|canvas`；`list` 找 `pending`→`claim`（`id+actor+run_id`，5 分钟租约）→`renew`→`complete`/`reject`。`kind:"doc"` 的 `claim` 返 `scoped_content`/`current_digest`；认领 `target.file` 为 `.pm-studio/handoffs/*.md` 时严格路径与非符号链接校验后内联 `handoff_content`（≤16 KiB，超长按字符边界截断并 `handoff_truncated:true`）。`doc_edit`/`design_generation` 带 `run_id` 自动续租。

## 4. 原型画布与实时绘制

<a id="canvas-delivery"></a>

- **规模推导**：按角色、业务对象、主流程与异常分支推导，`design_basis` 记依据；代表页验证方向后补齐全部页面与状态。默认视口桌面 Web **1920×1080 CSS px**，明确要求才增加其它视口。
- **内置画布**（**唯一画布**：每项目仅 1 个正式画布目录；旧画布归档到 `.pm-studio/archive/<name>-<timestamp>/` 后原目录更新重登记；严禁新建第二个 `canvas.json` 平行目录）：原型放 `artifacts/` 下独立目录，`pm-studio canvas <目录>`；`prototype_pages` 登记页面，`supporting_files` 登记样式/脚本/资源与可选 `canvas.json`；同交**单页设计**与**整体总览**。详见 [canvas.md](canvas.md)；并发锁/历史检查点/声明式交互/存量 SPA 拆页排障读 [canvas-advanced.md](canvas-advanced.md)。
- **实时绘制**：改已有页面优先 `design_edit`（`schema_version` 默认 1 可省；`design_read` 后用其 `file/hash/revision/fingerprint`）；整页/批量改 HTML/CSS 前后成对 `design_generation`（`begin`/`update`/`end`/`cancel`）。画布指令走 `design_requests`；并发 `scope:"file"` + `file_hashes`；整轮撤回 `undoGroup`；交付前 `design_measure` 核对 `design_warnings == []`。
- **大参考切片**：`method_read` 支持 `mode:"full"|"outline"|"section"`、`heading` 或 `line_range`、`max_chars`。默认 full 对 >16,000 字符的 reference 截断至 12,000 并附 `truncated:true`、`total_chars`、`outline`（`level`/`title`/`line_start`/`line_end`/`char_count`）；先 outline 再 section。`digest` 按完整原始字节，bundled 校验不破。

## 5. 验收与人工签收

- 登记前读 [verification.md](verification.md)。`artifact_register` 绑定 `input_digests`、共享 `rule_contract`、`business_rules`、`verification_cases`、`PrototypePlan`（`design_basis`/`design_refs`/`tokens`/`state_model`/`pages`/`journeys`/`viewports`）；单集合 ≤200 项、≤64 MiB、单文件 ≤4 MiB。`refresh_digests:true` 时 `upsert_verification_cases` / `remove_verification_case_ids` 增量改单条，余者不变。
- 必需检查：文档 `business_review`；实现 `runtime_test`；原型 `browser_interaction`、`business_content`、`accessibility`、`visual`、`layout`。
- 证据与状态：`verify-browser.mjs --all` 写 `pm/artifacts/.evidence/<artifact-id>/<check>-<timestamp>/`（禁写原型源码）。`artifact_status` 默认摘要，排查 `verbose:true`。`INVALID_EVIDENCE` 按报错一次修齐。
- 视觉复审 `visual_reviews` 逐项绑定页面、状态、视口、实际截图、设计依据与具体观察。`human_signoff` 只由 Studio UI 产生（**AI 不能伪造**）。与登记摘要不符时为 `stale`。

## 6. 完成门禁与持续维护

- 全部阶段、验收与检查通过后 `task_finish`；`StageResult.acceptance` 逐条引契约原文并附 `evidence_refs`。未加载原生 Hook 时运行 `node "<产品目录>/.pm-studio/runtime/hook.mjs" --root "<产品目录>" --binary "<程序绝对路径>" --host cli --task "<任务 ID>"`，仅退出 0 且 `passed:true` 才可称通过；默认单一实用模式只做轻量物理检查，显式 `--task` 仍完整核验。
- 决定变更 `supersedes`+`change_impact(changed_files:...)`；规格对照 `alignment_check`；断链/冲突 `knowledge_health`；V1 导入 `v1_import`；Demo 转项目 `project_promote`；跨库沉淀 `experience_prepare`；缺工具上报 `capability_match`。
