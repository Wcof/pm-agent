# PM Studio v4.8.1 实施方案：A 面自解释契约、JSON 化查书与调用链路压缩

- **目标版本**：`4.8.1`（基线：`4.8.0`）
- **定位**：纯 **A 面工程质量加固**（不改 B 面界面、不破坏任何既有 CLI/MCP 接口与老项目数据），解决三类核心问题：
  1. **Schema 缺陷**：消除 6 处悬空 `$ref` 与 2 处枚举被篡改成 `{"type":"object"}` 的 Bug，补齐 11 核心工具真实 `enum`。
  2. **工具契约 JSON 化 & 报错一步纠偏**：`pm_tool_search` 支持按 `names` 批量查书，返回**未折叠完整 Schema + 由 Rust 单测锁死的最小合法 JSON `examples`**；参数错误统一 `INVALID_INPUT` 并直接列合法枚举与示例。
  3. **高频链路压缩、按需切片与文档去噪**：把开局定位、改 PRD 同步契约、画布微调、认领评审变更篮、写入知识/决定、**A 面按页切 PRD（`doc_read(mode:"slice")`）**、**内置方法切片（`method_read` 防 74 KB 爆仓）**、**manifest 增量改用例（告别 91 KB 全读）** 全部打通，消除 `SKILL.md` 内部红线打架与 `references/` 冗余噪音。

---

## 一、硬门禁与 A/B 双轨防回归红线

1. **Schema 零缺陷硬门禁（新增单测永久锁死）**：
   - 全量 **54 个工具**（`tools()` 与 `mcp_tools(Core)`）：**0 处悬空 `$ref`**、**0 处枚举类型被折叠为 `{"type":"object"}`**。
   - MCP 默认核心 11 工具紧凑 JSON 体积 **≤ 9,000 B**（保留真实 `enum` 与极简核心提示，仍比 v4.7 的 27.6 KB 降 ≥ 67%）；全量 54 工具紧凑 JSON **≤ 33,000 B**。
   - `pm_tool_search` 返回的每条最小 JSON `example` 必须经单元测试实际通过 Rust 端反序列化/校验（**防止示例漂移**）。
2. **A/B 双向兼容铁律**：
   - `project_open` 新增 `summary` 字段为只读附加字段，原 `config`/`root`/`revision` 保持完全不变。
   - `doc_edit` 新增 `sync_contract: Option<bool>`（默认 `None` → 当变更生效且文档含 `[Rxx]` 或已有同目录 `.rules.json` 时自动静默同步，不改 M4 验收状态）；老调用方不传 `sync_contract` 自动受益，`doc_compile_contract` 保留兼容。
   - `design_edit` 的 `schema_version` 增加默认值 `1`（旧调用方传 `1` 仍有效，不传也不再报错）；传错 `change.action` 返回 `INVALID_INPUT` 而非误导性的 `DESIGN_CONFLICT`。
   - `changes_prepare` 新增可选 `auto_apply: Option<bool>`（默认 `false`，保持既有两步契约不变；显式传 `true` 时直接走 M1 事务原子提交，省去二次往返）。
   - B 面不新增界面元素、不破坏 390px 响应与 99/99 Node/Chrome 套件。
3. **规则文档硬门禁**：
   - `SKILL.md` **≤ 4,200 B**，明确区分「全局红线」与「仅严格交付模式红线」，彻底消除第 16 行与底部红线的自相矛盾；
   - `SKILL.md + references/workflow.md` 合计 **≤ 14,500 B**；
   - `references/canvas.md` 拆分为高频速查 `canvas.md`（**≤ 6,500 B**）+ 低频进阶 `canvas-advanced.md`（**≤ 7,500 B**，并在 `setup.mjs` 随包文件清单同步注册）；`references/verification.md` 去除版本编年史与重复字段表，压至 **≤ 10,500 B**。

---

## 二、工作包拆解（严格按 WP0 → WP5 顺序执行）

### WP0：基线与构建纪律确认
1. 核对当前工作区为 `4.8.0`，全程只复用 `/Users/ldh/Downloads/project/PMStudio/target` 增量构建；**禁止 `cargo clean`**、禁止新建第二份 `target`、禁止改动第三方未锁定依赖（`Cargo.lock` 仅允许 `pm-studio` 自身升至 `4.8.1`）。

---

### WP1：修复 `compact_schema()` 缺陷 + 补齐核心枚举 + `pm_tool_search` 完整查书与单测 JSON 示例

**修改文件**：`src/api.rs`、`src/doc.rs`、`src/design.rs`、`src/workbench/requests.rs`

1. **彻底修复 `src/api.rs::compact_schema()`**：
   - **区分两种输出场景**：
     - `tools_compact()`（供 `mcp_tools(Core)` 与 `pm-studio tools` 列表使用）：紧凑输出，但**绝不破坏合法性**。
     - `tool_full_schema(name)`（供 `pm_tool_search(..., include_schema: true)` 查书使用）：保留完整展开字段与真实 `$defs`（仅去除 `$schema`、`title`、`additionalProperties` 冗余键，**绝不把 `verification_cases.items` / `result` / `business_rules.items` 折叠成空 `{"type":"object"}`**）。
   - **修复 `compact_schema()` 的两大 Bug**：
     1. 折叠超过 1500 B 的大 Schema 时，**先查目标 `$defs[key]` 是否为 `enum`（如 `GenerationAction`、`Stage`、`ArtifactKind`、`ChangeKind`）或体积 ≤ 240 B 的小结构**：若是，**直接原地内联真实定义**（绝不变成 `{"type":"object"}`）；
     2. 仅对大对象引用折叠为 `{"type":"object"}`，并且**递归遍历 `anyOf` / `oneOf` / `allOf` / `items` / `properties` 全部层级**；移除顶层 `$defs` 后，确认整棵 Schema 树 **0 悬空 `$ref`**！
     3. 对少量关键无类型字段（如 `design_edit.change`）保留精准 `description`（仅在明确标注的白名单字段上保留 1 行短说明，避免 `strip_schema_noise` 误删，同时维持总字节数在预算内）。

2. **补齐核心 11 工具（及高频目录工具）的真实枚举**：
   - 将或映射为明确 `enum`（通过 Rust `enum` 或 schema 后处理，**保持 serde 反序列化 100% 向后兼容**）：
     - `doc_read.mode`: `["outline", "section", "slice", "contract", "comments", "history"]`
     - `doc_edit.action`: `["replace_section", "insert_section", "delete_section", "upsert_rule", "edit_table_cell", "upsert_table_row", "delete_table_row", "set_lock", "comment_add", "comment_resolve", "comment_delete", "batch", "undo", "redo", "undo_group", "accept_group"]`
     - `workbench_requests.action`: `["list", "create", "claim", "renew", "release", "force_release", "complete", "reject", "cancel"]`
     - `workbench_requests.kind`: `["workbench", "project", "doc", "canvas"]`
     - `workbench_requests.scope`: `["project", "personal", "all"]`
     - `workbench_requests.status`: `["pending", "claimed", "done", "rejected", "cancelled"]`
     - `design_edit.scope`: `["global", "file"]`
     - `design_edit.change`: 增加一行精炼 Schema 约束 `{ "type": "object", "required": ["action"], "properties": { "action": { "type": "string", "enum": ["edit", "insert", "delete", "duplicate", "override", "deleteOverride", "color", "editToken", "editRule", "deleteRule", "syncComponent", "reorder", "reparent", "group", "ungroup", "addBoard", "updateBoard", "deleteBoard", "batch", "layout", "reset", "undo", "redo", "undoGroup", "restore", "note", "resolve"] } } }`（注意：不设 `additionalProperties: false`，因为各 `action` 带有额外字段！这样 AI 一眼就知道必填字段叫 `change.action` 及全部合法动作名！）。
     - `pm_tool_search.category`: `["all", "core", "delivery", "knowledge", "design", "workbench"]`
   - `design_edit.schema_version` 改为 `#[serde(default = "default_design_schema_version")]`（默认 `1`，从 `required` 中移除，旧调用传 `1` 仍合法）。

3. **升级 `pm_tool_search` 为真正的“结构化 JSON 字典”**：
   - `ToolSearchInput` 新增可选字段 `names: Option<Vec<String>>`（最多 12 个工具名，支持严格交付模式 **1 次批量查书** 拿齐 `["task_start","task_checkpoint","artifact_register","artifact_check","task_finish"]`）。
   - 当 `include_schema == Some(true)`，或传入 `names`，或精确命中某工具名，或 `matched <= 3` 时：
     - 返回**未折叠完整展开 Schema**（通过 `tool_full_schema(name)`，零空 `object` 占位）；
     - 对高频/复杂工具附带 `examples: [...]`（1–3 个极简合法 JSON 参数样例，覆盖 `design_edit`、`doc_edit`、`design_generation`、`workbench_requests`、`change_impact`、`task_start`、`task_checkpoint`、`artifact_register`、`artifact_check`、`changes_prepare`）。
   - **单元测试铁律**：写单元测试遍历全部 `examples`，逐条构造 `{"tool": name, "arguments": example}` 并用 `serde_json::from_value::<Request>(...)`（以及 `design_edit` 的 `change.action` 白名单）验证 **100% 反序列化通过**，防止代码演进与示例漂移！

---

### WP2：报错一步纠偏（消除误导性错误码与无提示报错）

**修改文件**：`src/design.rs`、`src/doc.rs`、`src/api.rs`

1. **`src/design.rs` 修正 `design_edit` 误报 `DESIGN_CONFLICT`**：
   - Node 桥接脚本里，参数结构非法或 `change.action` 不在 `allowed` 列表时，抛出以 `INVALID_INPUT：` 开头的错误，明确写出：`INVALID_INPUT：不支持的画布操作（change.action 须为 edit/insert/delete/duplicate/override/editToken/editRule/addBoard/updateBoard/deleteBoard/batch/undoGroup 等）`。
   - Rust 侧错误前缀匹配把 `"INVALID_INPUT"` 加入白名单，且当匹配为 `"INVALID_INPUT"` 时，`next_action` 改为 `"核对 change.action 与参数结构，或调 pm_tool_search(names:[\"design_edit\"], include_schema:true) 查看最小 JSON 示例"`（不再误导 AI 去重读 `design_read`！）。
2. **`src/doc.rs` 修正 `doc_edit` 未知 action 报错**：
   - 报错 `next_action` 直接列出全部合法 `action` 值（`replace_section / insert_section / delete_section / upsert_rule / edit_table_cell / upsert_table_row / delete_table_row / comment_add / comment_resolve / comment_delete / batch / undo / redo / undo_group / accept_group`），并提示可调 `pm_tool_search(names:["doc_edit"])` 查看示例。
3. **`src/api.rs` 优化 serde 顶层反序列化错误提示**：
   - 当 `Request` 反序列化失败返回 `INVALID_INPUT` 时，若目标工具名有效，`next_action` 提示 `"核对参数类型与枚举值，或调 pm_tool_search(names:[\"<tool>\"], include_schema:true) 获取完整 Schema 与 JSON 示例"`。

---

### WP3：6 条高频调用链路压缩（向后兼容，实打实减少轮次）

**修改文件**：`src/api.rs`、`src/workspace.rs`、`src/doc.rs`、`src/workbench/requests.rs`

1. **链路 1：`project_open` 返回紧凑 `summary`（开局 4 步 → 1 步）**：
   - 常规 `project_open(initialize: null)` 返回体在保留原 `{ config, root, revision }` 的同时，附加只读紧凑字段 `summary`（总增量 < 400 B，单次纯文件扫描，不执行任何脚本）：
     ```json
     {
       "docs": ["pm/artifacts/work-watch-prd.md"],
       "prototype_dirs": ["pm/artifacts/work-watch-prototype"],
       "pending_requests": 1,
       "active_tasks": [{ "id": "task-xxx", "stage": "delivery", "change_tier": "scoped_change" }]
     }
     ```
   - 规则：`docs` 最多列前 12 个 `artifacts/` 下 `.md` 文件（排除 `.evidence/`、`.cache/`、`node_modules/`）；`prototype_dirs` 最多列前 8 个含 `.html` 或 `canvas.json` 的 `artifacts/` 子目录（排除 `.evidence/`）；`pending_requests` 统计 `.pm-studio/workbench/requests.json` 中 `status == "pending"` 数量；`active_tasks` 仅列 `status == "running"` 任务（最多 8 个）。
2. **链路 2：`doc_edit` 自动静默同步 `.rules.json`（改 PRD 少 1–2 轮）**：
   - `DocEditInput` 增加可选字段 `#[serde(default)] pub sync_contract: Option<bool>`。
   - 在 `doc_edit`（AI 入口）中，当非评论动作且 `changed == true` 且 `input.sync_contract != Some(false)` 时：若当前文档内容包含 `[R\d+]` 锚点，或同目录已存在对应 `<stem>.rules.json`，自动调用与 `doc_edit_ui` 相同的静默同步逻辑，并在返回 JSON 中附带 `"contract_sync": { synced, path, rule_count, warning }`（不改变 M4 验收状态）。
   - `doc_compile_contract` 保持 100% 兼容。
3. **链路 3：`design_edit` 默认 `schema_version = 1`**：
   - 已在 WP1 落实；结合既有 `design_read` 返回的 `{ file, hash, revision, fingerprint }`，AI 读完即可直接 `design_edit(directory, scope:"file", file_hashes:{...}, change:{action:...})`（2 步完成）。
4. **链路 4：`workbench_requests(action:"claim")` 内联变更篮 handoff 正文（接 B 面派单少 1–2 轮）**：
   - 在 `src/workbench/requests.rs` 的 `claim` 分支中：当 `request["target"]["file"]` 指向 `.pm-studio/handoffs/<name>.md`（严格路径校验：无 `..`、非符号链接、位于 `root` 内、文件 ≤ 1 MiB）时，自动在返回体中内联：
     - `handoff_content`（≤ 16 KiB 的 UTF-8 内容，超出则按字符边界截断并置 `handoff_truncated: true`）。
5. **链路 5：`changes_prepare` 支持可选 `auto_apply: true`（写知识/决定 2 步 → 1 步）**：
   - `ChangesInput` 新增可选字段 `#[serde(default)] pub auto_apply: Option<bool>`（默认 `None`/`false`，**100% 兼容原两步流程**）。
   - 当 `auto_apply == Some(true)` 时，校验完 `records`/`artifacts` 后直接执行原 `changes_apply` 相同的 M1 事务提交逻辑，返回包含 `applied: true`、`receipt`、`revision`、`structure_warnings` 的结果（不残留无用的 `prepared` 临时文件）。`experience_prepare` 跨个人库仍保留两步审阅，不合并。
6. **链路 6：消除 `task_start` 后多余 `task_resume`**：
   - 在 WP4 的 `workflow.md` 中删除“`task_start` → `task_resume`”冗余指令，改为直接使用 `task_start` 已返回的 `task`/`context`/`next_action`/`project_revision`；并说明严格交付模式用 `pm_tool_search(names:[...])` 1 次批量查书。
7. **链路 7：A 面 PRD 按页/按规则动态切片包（`doc_read(mode: "slice")`，零物理双写）**：
   - `DocReadInput` 新增可选字段 `board: Option<String>`、`boards: Option<Vec<String>>`、`rule_ids: Option<Vec<String>>`、`include_global: Option<bool>`（默认 `true`）。
   - `doc_read(mode: "slice")` 复用 `src/doc.rs::board_bindings()` 与 `[Rxx]` 锚点，**不产生任何物理衍生文件**，在内存毫秒级返回只与目标页面/规则相关的 A 面微型数据包：
     - `global_sections`（当 `include_global != Some(false)` 时，仅提取无页面绑定的公共规则/状态机/数据模型章节摘要或前段，总量上限 4,000 字符并标 `global_truncated`）；
     - `matched_sections`（仅命中 `<!-- pm:board=... -->` 或目标 `rule_ids` 的页面章节完整正文）；
     - `matched_rules`（仅与命中章节/目标 `rule_ids` 关联的结构化 `rule_contract` 规则对象，不再全量倒出所有规则）；
     - `available_boards`（本文档绑定的所有页面名列表，方便 AI 发现上下游页）。
   - 同时让 `doc_read(mode: "contract")` 支持可选 `rule_ids` / `board` 过滤（不传则保持原全量兼容）。
8. **链路 8：`method_read` 按目录/小节切片（拆掉 74 KB 爆仓炸弹）**：
   - `MethodRead`（`src/api.rs` & `src/capabilities.rs`）新增可选字段 `mode: Option<String>`（`"full" | "outline" | "section"`，默认 `"full"` 保持老调用兼容）、`heading: Option<String>`、`line_range: Option<Vec<u64>>`、`max_chars: Option<usize>`。
   - `mode: "outline"`：仅返回该 `method` / `reference` 的 Markdown 标题目录（`level` / `title` / `line_start` / `line_end` / `char_count`，< 1.5 KB），不吐全文；
   - `mode: "section"`：按 `heading`（模糊/前缀匹配标题）或 `line_range` 精准切取对应小节正文；
   - 默认 `mode: "full"` 读取超过 16,000 字符的超大 reference（如 74 KB `prototype-templates.md` 或 58 KB `v1-source.md`）时，若未显式设 `max_chars`，默认安全截断至 12,000 字符并附带 `truncated: true`、`total_chars` 与 `outline` 提示 AI 用 `mode: "section"` 按需取节（传入大 `max_chars` 或老测试需求可通过明确参数取全量，**不破坏 `bundled` 哈希校验——`digest` 仍基于完整原始字节计算**！）。
9. **链路 9：`artifact_register` 增量增改删单条 `verification_cases`（告别读取 91 KB manifest）**：
   - `delivery::RegisterInput` 在 `refresh_digests: true` 模式下新增可选字段：
     - `upsert_verification_cases: Option<Vec<VerificationCase>>`（按 `case.id` 存在则覆盖、不存在则追加）
     - `remove_verification_case_ids: Option<Vec<String>>`（按 `id` 删除废弃用例）
   - 允许在不传全量 `verification_cases` 的前提下，仅针对变更页面精准增删改 1–3 条用例，AI **彻底无需读取 91 KB 的 `pm/manifests/*.json`**！（同时保留传全量 `verification_cases` 的既有行为，两者不可同时传，冲突时返回 `INVALID_INPUT`。）

---

### WP4：文档去矛盾、去版本编年史 + `hook.mjs` 小边缘修复

**修改文件**：`.agents/skills/pm-studio/SKILL.md`、`.agents/skills/pm-studio/references/workflow.md`、`.agents/skills/pm-studio/references/canvas.md`、`.agents/skills/pm-studio/references/canvas-advanced.md`（新增）、`.agents/skills/pm-studio/references/verification.md`、`.agents/skills/pm-studio/scripts/hook.mjs`、`.agents/skills/pm-studio/scripts/setup.mjs`

1. **修复 `SKILL.md` 内部红线打架（≤ 4,200 B）**：
   - 将底部 `## 红线` 显式拆分为两条清晰分组：
     - **全局红线（快速与严格模式均须遵守）**：不伪造 `human_signoff`、不破坏性编辑锁定元素/章节、不把机器 ID/`HTTP 200`/演示条/`FR-xx` 写进用户正文或原型、原型保持一页一 `.html` + 静态主结构。
     - **仅严格交付模式（`gate_mode: "strict"` 或用户显式要求正式评审/验收）红线**：外部检索 `external_observation`、浏览器实测、`hook.mjs --task <id>` 与 `task_finish` 门禁。
   - 更新高速路径与防爆仓铁律：`project_open` 一次返回 `summary`；**严禁对大 PRD 用原生 `read_file` 整篇通读**，按页开发/改图直接调 `doc_read(mode:"slice", board:"<file>.html")`；`doc_edit` 自动静默同步 `.rules.json`；`method_read` 大参考先 `mode:"outline"` 再 `mode:"section"`；改单条验证用例用 `artifact_register(refresh_digests:true, upsert_verification_cases/remove_verification_case_ids)`，不读大 manifest；`pm_tool_search(names:[...])` 一次批量查书拿完整 Schema 与 JSON 示例。
2. **精简 `workflow.md`、`verification.md` 并二拆 `canvas.md`**：
   - `workflow.md`：删去 `task_start` 后多余 `task_resume`、同步 `doc_read(mode:"slice")`、`doc_edit` 自动同步、`changes_prepare(auto_apply:true)`、`method_read` 切片与 `artifact_register` 增量用例，`SKILL.md + workflow.md` 合计 **≤ 14,500 B**。
   - `canvas.md`（原 23.2 KB）按高频/低频二拆：
     - `references/canvas.md`（**≤ 6,500 B**）：只留日常画布交付、静态多页直通、编辑事务与实时绘制光标；
     - `references/canvas-advanced.md`（**≤ 7,500 B**）：并发锁/历史检查点、声明式交互契约、存量 SPA 拆页修复排障（平时不读）；并在 `scripts/setup.mjs` 的 `skillFiles` 清单中注册 `references/canvas-advanced.md` 同步分发。
   - `references/verification.md`（原 16.0 KB → **≤ 10,500 B**）：清除历史版本编年史叙事及与 `pm_tool_search` 重复的字段流水账，保留核心契约原则、浏览器脚本命令与锚点。
3. **修复 `hook.mjs#L228` `pending_count` 回落边缘边界**：
   - 在 `fast` 模式 `UserPromptSubmit` L0 分支中，若 `pendingCount < previousPending`（例如 B 面从 1 条清空为 0 条），静默原子写回更新 `pending_count: pendingCount` 后再返回 `{}`（仍不拉起 Rust 子进程、不注入上下文），保证后续再新增为 1 条时能正确再次触发 L1 轻提醒。

---

### WP5：测试、构建、Demo 原地升级与 61907 单实例恢复

1. **新增/更新 Rust 测试（`src/`、`tests/studio.rs`、`tests/setup.rs`）**：
   - **Schema 健全性铁律测试**：遍历 `api::tools()` 全部 54 个工具与 `api::mcp_tools(Core)` 全部 11 个工具，递归断言 **0 处悬空 `$ref`**、`design_generation.phase` 与 `task_checkpoint.input.stage` 均为真实 `enum` 字符串（绝非 `object`）、核心工具关键字段（`doc_read.mode`、`doc_edit.action`、`workbench_requests.action/kind/scope/status`、`design_edit.scope/change.action`、`pm_tool_search.category`）均含完整 `enum`；
   - **`pm_tool_search` 完整查书与示例校验测试**：测试 `names` 批量查询返回未折叠 Schema（例如 `artifact_register` 含完整 `verification_cases` 子字段、`task_checkpoint` 含完整 `stage` 枚举），并遍历全部内置 `examples` 断言 **100% 通过 `Request` 反序列化校验**；
   - **报错一步纠偏测试**：`design_edit` 传无效 `change.action` 返回 `INVALID_INPUT`（不再是 `DESIGN_CONFLICT`）；`doc_edit` 传无效 `action` 返回含合法 action 列表的 `next_action`；
   - **链路压缩测试**：
     - `project_open` 返回 `summary`（`docs`、`prototype_dirs`、`pending_requests`、`active_tasks`）；
     - `doc_edit` 改含 `[R01]` 文档自动生成/更新 `.rules.json` 且返回 `contract_sync.synced == true`，`sync_contract: false` 可跳过；
     - `design_edit` 省略 `schema_version` 仍默认按 `1` 执行成功；
     - `workbench_requests(action:"claim")` 认领 `.pm-studio/handoffs/*.md` 变更篮自动返回 `handoff_content`；
     - `changes_prepare(auto_apply: true)` 1 步原子落盘知识记录并更新 revision，默认 `auto_apply: false` 保持原两步兼容；
     - `doc_read(mode: "slice", board: ...)` 精准返回目标页面章节 + 关联结构化规则 + 可选全局摘要（体积远小于全量 PRD），且 `mode: "contract"` 支持 `board` / `rule_ids` 过滤；
     - `method_read(mode: "outline")` 与 `mode: "section"` 精准切取 `prototype-templates.md`，默认读超大文件安全截断并保留完整原始 `digest`（不破坏 `bundled` 校验）；
     - `artifact_register(refresh_digests: true, upsert_verification_cases: [...], remove_verification_case_ids: [...])` 增量增删单条用例，保留未提及用例不变；
     - `hook.mjs` `fast` 模式 `pending_count` `1 → 0 → 1` 回落再递增可正确再次触发 L1 轻提示。
2. **版本号与文档同步**：
   - 版本升至 `4.8.1`（`Cargo.toml`、`Cargo.lock` 仅 `pm-studio` 自身、`README.md`、`ROADMAP.md`、`docs/implementation.md`）。
3. **全量门禁**：
   - `node --check` 全部 `.mjs` 源码；
   - `cargo fmt --check`；
   - `cargo clippy --locked --all-targets -- -D warnings`；
   - `cargo test --locked` 全绿；
   - `cargo build --locked`（复用同一 `target`）；
   - 四套 Node/Chrome 测试（`project_studio`、`workbench`、`canvas`、`browser_verification`，隔离 `PM_STUDIO_HOME`）全绿。
4. **Demo 原地升级与 61907 单实例恢复**：
   - 核对 `demo/pm/` 文件数与聚合摘要升级前后一致；
   - 运行 `setup.mjs --root /Users/ldh/Downloads/project/demo --hosts deepseek-harness --binary /Users/ldh/Downloads/project/PMStudio/target/debug/pm-studio` 并通过 `--check`；
   - 确认 `demo/.pm-studio` < 50 MiB、`~/.pm-studio/recent.json` 干净仅含 `demo`；
   - 在 `http://127.0.0.1:61907/` 原地拉起 `pm-studio 4.8.1` 单实例（`/api/health` 返回 `4.8.1` 且 SHA-256 与 `target/debug/pm-studio`、`demo/.pm-studio/runtime/bin/pm-studio` 三方一致，仅 1 个 LISTEN）。
   - **不创建 `git commit`**，验收报告写入 `.tmp/v4-8-1-verify/README.md`（目录 < 5 MiB）。
