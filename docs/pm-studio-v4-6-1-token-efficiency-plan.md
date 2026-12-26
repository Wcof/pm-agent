# PM Studio v4.6.1 实施方案：Token 消耗深度瘦身专项（不砍功能、零破坏兼容）

> **状态**：定稿可执行方案（WP0 → WP5 顺序推进，以实测字节数 / Token 降幅为硬验收指标）  
> **目标版本**：`4.6.1`（当前基线 `4.6.0`；保持 **51 个共享 CLI/MCP 工具总数与入参签名 100% 兼容**，B 面体验零退化）  
> **实测痛点基线**（源自 `/Users/ldh/Downloads/project/demo` 真实观测）：
> - `pm-studio tools` Schema：**124,001 字符**（compact 仍达 **61,294 字符**，其中 51 个工具各重复塞了完整 `RunTrace` `$schema`）
> - `artifact_status`（`proto-work-watch`）：**78,710 字符**（被调用 118 次，其中 `verification_cases` 31.4 KB + `reports` 12.3 KB 占 82%）
> - `doc_read(mode: "outline")`：**71,250 字符**（`outline` 与 `sections` 重复输出两份 26.7 KB + pretty-print 空白 18 KB）
> - `SKILL.md` + `references/*.md`：**133,872 字节**（`workflow.md` 单文件 32.1 KB）
> - `demo` 工具调用失败重试率：**18.7%**（895 次调用中 167 次报错重试，每次报错连带触发 `project_open` / `task_resume` / `artifact_status` 三连查询）

---

## 0. A/B 双轨与零破坏红线（必守）

1. **A 面协议零破坏**：
   - 51 个共享 CLI/MCP 工具名、必填参数、错误码枚举与 `setup.mjs` 校验逻辑 **100% 保持一致**（CLI 与 MCP 工具名集合完全相等）；
   - `artifact_status` 仅新增**可选**入参 `verbose?: bool`（默认 `false` 返回摘要态，`verbose: true` 返回全量 `manifest` 供排错或完整审计）；
   - JSON Schema 精简仅剔除冗余元数据（`$schema`、`title`、重复 `_trace` 嵌套、`format: "uint64"` 等），**严禁放松 Rust 端 `serde` 反序列化校验**（运行时校验严格度 100% 不变）。
2. **B 面零退化**：
   - Studio Web UI 读取的内部命令（`studio-data`、`studio-doc-bundle` 等）保留完整 UI 所需数据，不受 `artifact_status` 摘要裁剪影响；
   - `doc_read(mode: "outline")` 去掉重复数组字段后，确保 `studio-doc-bundle`、`prd_view.mjs` 与 `tests/doc.rs` 全部无缝适配。
3. **唯一 Target 与磁盘空间红线**：
   - 全程复用 `/Users/ldh/Downloads/project/PMStudio/target` 增量编译，严禁 `cargo clean`、严禁新建第二个 target；
   - 原地 `--binary` 升级 `demo`，确认 `demo/.pm-studio` < 50 MB、`recent.json` 纯净、单实例 `61907` 升级至 `4.6.1`、不创建 git commit。

---

## 1. 量化瘦身目标（硬门禁指标）

| 观测项 | 4.6.0 实测基线 | 4.6.1 硬目标 | 预期降幅 |
| :--- | :--- | :--- | :--- |
| MCP `tools/list`（compact JSON 总字节） | 61,294 chars | **≤ 30,000 chars** | **≥ 50%** |
| CLI `pm-studio tools` 输出字节 | 124,001 chars | **≤ 30,000 chars** | **≥ 75%** |
| `artifact_status("proto-work-watch")` 默认输出 | 78,710 chars | **≤ 8,000 chars** | **≥ 89%** |
| `doc_read(mode: "outline")`（`demo` 83 节 PRD） | 71,250 chars | **≤ 18,000 chars** | **≥ 74%** |
| `SKILL.md` + `references/workflow.md` 合计 | 42,953 bytes | **≤ 19,000 bytes** | **≥ 55%** |

---

## 2. 分阶段实施包（WP0 → WP5）

### WP0：CLI 默认紧凑 JSON 输出（消灭 30%–50% 纯空白 Token）

1. **[src/main.rs](file:///Users/ldh/Downloads/project/PMStudio/src/main.rs)**：
   - 将所有 Agent 高频 CLI 出口（`call <tool>`、`tools`、`workbench-home`、`workbench-action`、`studio-doc-*`、`diagnostics` 等）的 `serde_json::to_string_pretty` 改为紧凑 `serde_json::to_string`；
   - 保留可选全局参数 `--pretty`（供人类终端排查时手动开启格式化输出）；
   - **注意**：落盘到 `pm/` 下的真值文件（如 `manifest`、`task`、`rules.json`、`signoff`）**仍保持 pretty-print 人类可读**，只压缩 CLI stdout 输出（MCP 在 `src/mcp.rs:59` 已是紧凑输出）。
2. **单测**：验证 `pm-studio call` 与 `pm-studio tools` 默认输出无多余缩进换行，且传 `--pretty` 时输出缩进 JSON。

---

### WP1：MCP / CLI 工具 Schema 深度瘦身（每轮对话立省 50%+ 固定 Token 税）

**实查根因（[src/api.rs](file:///Users/ldh/Downloads/project/PMStudio/src/api.rs#L271-L315)）**：
- 第 288 行对 **51 个工具逐一注入**完整的 `schemars::schema_for!(RunTrace)`（含 `$schema`、`title`、嵌套描述），单此一项重复浪费 ~30 KB；
- 每个工具的 `inputSchema` 还携带大量 `schemars` 自动生成的 `$schema`、`title`、`format: "uint64"/"int64"`、`minimum: 0` 以及冗长描述。

**实施项**：
1. 在 `src/api.rs` 实现 `compact_schema(value: &mut Value)` 清洗器（仅作用于对外输出的 JSON Schema，不影响运行时 `serde` 严格校验）：
   - 将 `_trace` 统一替换为极简 1 行对象 Schema：`{"type":"object","properties":{"task_id":{"type":"string"},"run_id":{"type":"string"}}}`；
   - 递归删除所有层级的 `$schema`、`title` 字段，删除整数类型上冗余的 `format`（`"uint64"` / `"int64"` / `"uint32"` / `"uint"`）与默认 `minimum: 0`；
   - 将 `["string", "null"]` 保持合法 JSON Schema，但不附加多余重复 `description`；
   - 精简 `Request` 各枚举变体的工具顶层 `description`（每个控制在 1 句 ≤ 36 字内，讲清何时用、不写大段协议废话，细节留给 `SKILL.md` / `method_read`）。
2. **强约束校验**：
   - 51 个工具全部保留、`setup.mjs` 的 CLI/MCP 工具名一致性校验 100% 通过；
   - 新增 Rust 单测断言：`serde_json::to_string(&api::tools()?).len() <= 30_000` 且每个工具仍包含合法 `name`、`description`、`inputSchema.type == "object"` 及 `_trace` 属性。

---

### WP2：砍掉两大巨无霸返回体（`doc_read(outline)` 与 `artifact_status`）

1. **瘦身 `doc_read(mode: "outline")`（[src/doc.rs](file:///Users/ldh/Downloads/project/PMStudio/src/doc.rs#L633-L649)）**：
   - **移除重复数组**：删除 `"outline": sections` 重复拷贝，只保留单一 `"sections": sections`（直接砍半！）；
   - **精简每节默认字段**：在 `mode: "outline"` 下，每节去掉冗余零值/默认布尔键（例如仅在 `locked == true` 时输出 `"locked": true`，仅在 `effective_locked == true` 时输出 `"effective_locked": true`，仅在 `is_rule == true` 时输出 `"is_rule": true` 与 `"rule_status"`，仅在 `comment_count > 0` 时输出 `"comment_count"`，省略冗余 `explicit` 布尔当与 `is_rule` 一致时）；
   - **B 面零破坏适配**：核对 `studio_doc_bundle`、`src/studio/prd_view.mjs` 与 `tests/doc.rs`，确保缺失的默认布尔字段按 `Boolean(...)` / `|| 0` 正常读取（前端与 `studio_doc_bundle` 零异常）。
2. **瘦身 `artifact_status`（[src/api.rs](file:///Users/ldh/Downloads/project/PMStudio/src/api.rs) + [src/delivery.rs](file:///Users/ldh/Downloads/project/PMStudio/src/delivery.rs)）**：
   - 为 `ArtifactStatusInput` 增加可选参数 `#[serde(default)] pub verbose: bool`（默认 `false`）；
   - **`verbose: false`（默认摘要态，目标 ≤ 8 KB）**：
     - 完整保留顶层关键状态：`id`、`passed`、`current`、`stale_inputs`、`missing_or_failed_checks`、`verification_issues`；
     - `manifest` 保留核心轻量字段：`id`、`kind`、`path`、`schema_version`、`artifact_digest`、`required_checks`、`rule_contract`、`prototype_pages`、`prototype_plan`（仅保留 `pages` 与核心元信息，裁剪冗长描述）、`business_rule_count`、`verification_case_count`；
     - 用轻量 `report_summary` 替代 12 KB 完整 `reports`（每项仅含 `{ check, status, executor, evidence_count }`，**不吐出完整 `evidence_digests` 哈希字典**），且**不吐出 31 KB 的完整 `verification_cases` 步骤数组**（附提示 `"hint": "传 verbose: true 查看完整 verification_cases 与 reports 明细"`）；
   - **`verbose: true`（排错明细态）**：返回完整原始 `manifest`（含全部 `verification_cases`、`reports`、`evidence_digests`、`business_rules`），100% 保留完整可观测性。
   - **测试兼容核对**：运行全量 `tests/studio.rs`，确认所有读取 `passed`/`current`/`manifest.prototype_plan.pages`/`manifest.prototype_pages` 的既有测试零破坏；若有个别测试明确核对 `manifest.reports` / `verification_cases` 明细，显式传 `"verbose": true` 并新增一条默认摘要态字节上限断言（`<= 8000` 字节）。

---

### WP3：减少 18.7% 报错重试风暴（一次说清 `next_action` 与当前最新 `revision`）

**实查根因**：`demo` 中 `REVISION_CONFLICT`（25 次）、`STAGE_CONFLICT`（9 次）、`INVALID_EVIDENCE`（40 次）报错后，Agent 被迫再调 `project_open` → `task_resume` → `artifact_status` 三连查现场，白烧大量轮次与 Token。

**实施项**：
1. **`REVISION_CONFLICT` 附带当前最新 `revision`**：
   - 在 [src/workspace.rs](file:///Users/ldh/Downloads/project/PMStudio/src/workspace.rs)、[src/workflow.rs](file:///Users/ldh/Downloads/project/PMStudio/src/workflow.rs)、[src/delivery.rs](file:///Users/ldh/Downloads/project/PMStudio/src/delivery.rs) 中返回 `REVISION_CONFLICT` 时，在错误消息或 `next_action` 中直接给出当前真实 `current_revision`（例如：`当前最新 revision 为 <rev>，请核对冲突后直接带该值重试，无需重复调用 project_open`）。
2. **`STAGE_CONFLICT` 附带当前阶段与允许流转目标**：
   - 报错时直接标明 `当前 stage=<cur>，允许流转的下一阶段为 [...]`，省去重调 `task_resume`。
3. **`INVALID_EVIDENCE` 附带精确缺失项与单行示例**：
   - 报错时直接列出具体缺失的 `check` / `pointer` / 路径前缀（如 `必须位于 pm/artifacts/.evidence/<id>/`），避免 Agent 盲猜重试 3–5 次。
4. **单测**：在 `tests/studio.rs` 补充上述 3 类错误返回自解释字段断言。

---

### WP4：Skill 与工作流文档瘦身去重（开局立省 ~2 万 Tokens）

**实查基线**：`SKILL.md` 10.9 KB、`references/workflow.md` 32.1 KB、全套 Skill 文档 134 KB，其中大量 2.0/3.0/4.0/4.1/4.2/4.5/4.6 历史补丁层层叠叠、多处重复。

**实施项（只合并去重与删历史废话，严禁丢失任何现行核心规则与安全红线）**：
1. **瘦身 `.agents/skills/pm-studio/SKILL.md`（目标 ≤ 4.5 KB）**：
   - 只保留：① 定位与 A/B 分轨一句总纲；② 快速路由表（什么时候读哪份 reference，明确**按阶段懒加载，严禁开局一口气读完所有 references**）；③ 工具使用省 Token 铁律（优先 `doc_read(outline)` + 切片 `section`、存量接入先跑 1 次 `project_adopt_scan`、`artifact_status` 默认摘要态、改原型优先 `design_edit` + `design_generation`）；④ 完成前强制核验入口。
   - 删除所有历史版本变更流水（如“4.2 人机分层补充…”“4.1 既有原型…”的历史叙事重复），全部收拢为当前统一规则。
2. **瘦身 `.agents/skills/pm-studio/references/workflow.md`（目标 ≤ 14 KB）**：
   - 按真实执行顺序重整为 6 个紧凑小节（开局与存量建档 → 调研与决策骨架 → 两段式 PRD 与 3 套模板 → 原型画布与实时绘制 → 验收与人工签收 → 完成门禁），合并所有重复段落；
   - 明确**分段按需读取**指引：`canvas.md`、`verification.md`、`design-reuse.md`、`workbench.md`、`hosts.md`、`install.md` 仅在进入对应环节时再读。
3. **自检**：确保 `.agents/skills/pm-studio/SKILL.md` 保留有效 frontmatter（`name: pm-studio`）且通过 `setup.mjs` 全部校验；实测 `SKILL.md + workflow.md` ≤ 19,000 字节。

---

### WP5：版本升至 `4.6.1`、增量验证、原地升级 `demo` 与实测对比报告

1. `Cargo.toml` 与 `Cargo.lock`（仅改 `pm-studio` 自身版本，严禁改第三方依赖）升至 `4.6.1`；同步更新 [README.md](file:///Users/ldh/Downloads/project/PMStudio/README.md)、[ROADMAP.md](file:///Users/ldh/Downloads/project/PMStudio/ROADMAP.md)、[docs/implementation.md](file:///Users/ldh/Downloads/project/PMStudio/docs/implementation.md)。
2. 仅复用 `/Users/ldh/Downloads/project/PMStudio/target` 执行全套门禁：
   - `cargo fmt --check`
   - `cargo clippy --locked --all-targets -- -D warnings`
   - `cargo test --locked`（全绿，含 WP0–WP3 新增单测）
   - `cargo build --locked`
   - Node / Chrome 四套测试（独立 `PM_STUDIO_HOME`）全绿，确认 B 面 Studio UI 零退化。
3. 原地 `--binary` 升级 `/Users/ldh/Downloads/project/demo` 并通过 `--check`（51 工具、`pm-studio 4.6.1`、`demo/pm/` 无损、`demo/.pm-studio` < 50 MB）。
4. **产出前后实测对比表**（写入 `.tmp/v4-6-1-verify/README.md`，< 2 MB）：
   - 在真实 `demo` 上重新实测并列出 5 项硬指标的前后字节对比（`tools` compact、CLI `tools`、`artifact_status`、`doc_read(outline)`、`SKILL.md + workflow.md`），全部达标；
   - 在 `PM_STUDIO_PORT=61907` 原地重启单实例 `pm-studio studio` 4.6.1 并校验 `/api/health`；提醒用户重连 DSH MCP 即可生效。
   - 不创建 git commit。
