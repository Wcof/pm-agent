# PM Studio 任务协议

按用户原话和已采纳纠正逐条核对约束、规则、实现和实测。明示漏项、冲突和未决项。写入核对重复、失败与重试的副作用。开局和接续看[原话核对](ingest.md)的 `request_trace`，先核实范围。

## 0. 统一工作契约

- 默认在会话中协作。按目标选研讨、局部修改或正式交付。短任务无需 `task_*`。局部改先查 `change_impact` 或 `design_snapshot`。原型用静态 HTML 和 CSS，一页一 `.html`，可选 `canvas.json`。
- 新建正式项目维护清单、流程、PRD 和原型，存量只补影响范围。先核实际差异。新产品、重大需求、跨模块任一命中走[独立评审 B](review.md)，按整次委托合并，快捷入口同责。仅边界明确的普通局部改动免审。单项通过不代表整轮完成或人工签收。

## 1. 开局、接续与存量建档

1. **打开**：`project_open`（已有项目可传 `query,context_budget` 读依据和方法；首次单独传 `initialize`）。其只读 `summary` 附 `docs`、`prototype_dirs`、`pending_requests`、`active_tasks`（纯文件扫描），先看它。找任务用 `task_list` 按 `status` 筛选，以 `next_offset` 翻页并核对 `read_issues`。旧任务用 `TaskContract.parent_id` 关联，`task_resume({id,view:"brief"})` 看 `delivery_status`/`invalidated_inputs`/`completion_issues`；按[来源协议](ingest.md)补读摘要。旧版用原参数。已有外部 HTML / Demo / 源码 / Axure / 历史文档时，先读 [reverse.md](reverse.md)：`project_adopt_scan` 只读纳管（`bind`→`ingest_html`→`check_drift`），分清已发现、已导入、已梳理、已验证与已签收。
2. **需要持久任务时**：`interaction`（`discuss`|`deliver`）、`scope`（`demo`|`project`）、`strategy`（`model_first`|`search_first`）独立填。`task_start` 传 `{operation_id,expected_revision,input:{id,contract}}`，自主交付加 `contract.autopilot=true`、`contract.run_id` 与同身份的顶层 `_trace`。读取 `task/context/next_action/project_revision`。只有回执或换会话时用 `task_resume({id})`，按 `basis` 复核。[项目记忆](ingest.md)仅将正式输入填入 `context_refs`。
<a id="run-observation"></a>
3. **运行观测**：顶层带 `_trace:{task_id,run_id}`（CLI 可设 `PM_STUDIO_TASK_ID`/`PM_STUDIO_RUN_ID`）；外部工具在 `StageResult.activities` 声明 `tool`/`outcome`/`evidence_refs`。排障 `runtime_diagnostics` 或 `diagnostics --task <id> --run <run>`；未观察到 ≠ 未调用。
4. **写入与冲突**：写操作用 `{operation_id, expected_revision, input}`；`changes_prepare` 预览→`changes_apply({input:{id}})` 提交（公开文件仅限 `artifacts/`）。`changes_prepare` 可选 `auto_apply:true`：校验后同一 M1 事务原子落盘，返 `applied:true`/`receipt`/`revision`/`structure_warnings`，不残留 prepared；默认 false 两步，`experience_prepare` 仍两步。`REVISION_CONFLICT` 用最新 revision；`STAGE_CONFLICT` 按 `current_stage`/`allowed_next_stages` 修正。
5. **增量修改**：先 1 次只读 `change_impact`（`feature_id`、`flow_id`/`node_id`、`anchor`、页面或规则）看章节、规则、上下游页、资产、`verification_cases` 与 `change_tier`。① `ui_local`：核实仅视觉差异后改目标页→`verify-browser.mjs --preview --page <id>`→`artifact_register(refresh_digests:true)`；② `scoped_change`：只改受影响 PRD 章节、页面与用例；③ `full_delivery`：可先保存已登记试作的 `delivery`，研究、综合与验收仍须满足。用 `artifact_register(refresh_digests:true, upsert_verification_cases:[...], remove_verification_case_ids:[...])` 按 `id` 增量增改删单条，未提及不变；同传全量 `verification_cases` 会 `INVALID_INPUT`。选择器 `#id`/`[data-testid]`；`--preview` 仅预检。

## 2. 调研与决策骨架

- **外求**：新产品、新原型与关键流程变更默认至少 1 轮真实外部检索并打开一手页面，落盘 `external_observation`（真实 URL/出处、日期、`access_status`）。只列网址或凭记忆不算；无联网写 `access_status:"unavailable"`，**严禁本地文件或提示词冒充外部观察**。
- **模型推断**：`model_inference` 只能 `proposed`，由用户拍板（AI 自审 `accepted` 报 `INFERENCE_REQUIRES_HUMAN_APPROVAL`）。可写 `可选方案（方案 A / 方案 B）` 与 `推荐方案及理由`。
- **检查点**：`knowledge` 提交来源；`synthesis` 的 `Assessment`（含 `research`）：`conducted`/`reused` 需 `external_sources` 为 `obtained` 并逐项 `comparisons`；`bundled` 绑定 `method_read` 的 `prototype-plan`（`method_id`/`version`/`reference`/`digest`）与 `search_limitations`；`user_offline`/`bounded_change` 用 `basis_refs`+`rationale`。

## 3. 两段式 PRD、模板与单源双读

- **模板**：PRD 用 `prd-feature` / `prd-full` / `prd-logic`；调研用 `research-external` / `decision-card`（`references/templates/`）。仅显式 `template:` 触发 4 条结构门禁；`domain` / `assets` / `template` 可选。
- **两段式与锚点**：前半写全局业务 / 规则 / 状态机 Mermaid / 数据与接口；后半按画板/页面写 User Story、交互、字段与规则引用，附 `<!-- pm:board=<file>.html -->`。`[Rxx]` 锚点就近有序，禁堆文末。演练脚本只写 PRD，**严禁把演示条、评审关注、来源标识或 `FR-xx` 画进原型**。形态变化须同步 PRD。
- **单源双读**：先 `doc_read(mode:"outline")`，再按 `anchors`（≤16）或 `line_range` 调 `mode:"section"`；另支持 `contract`/`comments`/`history`。**`doc_read(mode:"slice")` 零物理双写**：可选 `board`/`boards`（≤16）/`rule_ids`/`include_global`（默认 true），返回 `global_sections`（≤4,000 字符，超限 `global_truncated`）、`matched_sections`、`matched_rules`、`available_boards`；`mode:"contract"` 也支持 `board`/`rule_ids`。`rule_contract` 用 `[Rxx]`+7 字段（`status`/`source_refs`/`actor`/`precondition`/`decision`/`effect`/`failure`）；`doc_compile_contract({path,write:true})` 投影 8 字段 JSON。`doc_edit` 仅自动生成或更新与原稿一致的非空契约；独立契约保留，查 `contract_sync`。`sync_contract:false` 跳过。改稿须复验。动作：`replace_section`/`insert_section`/`delete_section`/`upsert_rule`/表格行格/`comment_*`/`batch`≤32/`undo`/`redo`/`undo_group`/`accept_group`；`expected_digest` 自动 rebase。`allow_locked=false` 碰锁报 `CLAUSE_LOCKED`，`set_lock` 仅 `doc_edit_ui`。
- **L0→L1→L2**：多端先建 feature-list.md 与 business-flow.md；按端先 doc_read(mode:"features", platform) 再 doc_read(mode:"slice", story_id/feature_id)；doc_read(mode:"flows") 读 Mermaid。画布选区 claim 拿 current_file_hash 等直接 design_edit。
- 仅收到受管派单时按[派单协议](workbench.md)认领、续期、带身份编辑并回写。普通会话直接处理用户委托。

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
- 视觉复审 `visual_reviews` 逐项绑定页面、状态、视口、实际截图、设计依据与具体观察。会话反馈按用户明确提及的对象和版本处理，分开记录认可和待改项。正式签收走[受信表单](hosts.md) `human_review` 或工作台，缺通道不代签，改稿后旧签收为 `stale`。

## 6. 完成门禁与持续维护

- `task_revise` 保留首版和后续追加的验收承诺。移出须用 `basis: "decision:<id>"` 引用明确同意该项变更的人类答案。重新承诺后须重新核对。
- 满足本轮承诺、验收和适用评审后 `task_finish`；`StageResult.acceptance` 逐条引契约原文并附 `evidence_refs`。未加载原生 Hook 时运行 `node "<产品目录>/.pm-studio/runtime/hook.mjs" --root "<产品目录>" --binary "<程序绝对路径>" --host cli --task "<任务 ID>"`，退出 0 且 `passed:true` 仅证明该项检查；默认单一实用模式只做轻量物理检查，显式 `--task` 仍完整核验。
- 决定变更 `supersedes`+`change_impact(changed_files:...)`；规格对照 `alignment_check`；断链/冲突 `knowledge_health`；V1 导入 `v1_import`；Demo 转项目 `project_promote`；跨库沉淀 `experience_prepare`；缺工具上报 `capability_match`。
