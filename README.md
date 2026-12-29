# PM Studio

PM Studio 是可在通用 Agent 或 Bot 会话中使用的产品经理助手。把原始需求交给它，可以讨论取舍、编写和修改 PRD、制作可操作原型，或按原需求核对交付。模型推理和外部工具调用由宿主负责。

- **只想讨论**　直接使用 [Skill](.agents/skills/pm-studio/SKILL.md)。例如“撤单后退积分，哪些异常需要先定规则？”可以在会话中得到建议和反例，无须建项目。
- **要改项目**　用 [独立安装](INSTALL.md#独立安装) 接入本地 CLI 或 stdio MCP。先核对原话和已采纳决定，改动后重测受影响的用例。浏览原型可用[内置画布](#内置画布)。
- **要接着做**　按任务编号找回当前依据、承诺、验证与未决项。会话里的修改意见按对象和版本处理。缺少受信确认通道时，正式决策卡作答和人工签收仍待处理。详见[确认边界](docs/pm-studio-product-consensus.md#standalone)。

[安装与接入](INSTALL.md) · [使用方式](#使用方式) · [方法目录](methods/README.md) · [任务协议](.agents/skills/pm-studio/references/workflow.md) · [当前进度](ROADMAP.md) · [English](README.en.md)

**产品方向与接续**　PM Studio 的目标是让 PM Agent 帮助用户把想法做成能体验、能判断、能修改的原型。延续讨论先读[产品共识与决策记录](docs/pm-studio-product-consensus.md#decisions)，查问题依据看[产品与工程审查](docs/pm-studio-v5-2-product-review.md)，既有工程安排见 [v5.2 DSH 执行方案](docs/pm-studio-v5-2-dsh-execution.md)。首次实测前参阅 [PM Agent 整改方案与双项目验收](docs/pm-agent-remediation-plan.md) 和[执行提示词](docs/pm-agent-remediation-prompt.md)。本轮结果见[工程预验收记录](docs/pm-agent-remediation-acceptance.md)与[维护进度](ROADMAP.md)。 第 2.1 版独立运行与能力复用见[验收记录](docs/pm-agent-independent-reuse-acceptance.md)。

## 当前交付与接续

已有项目可用 `project_open({query:"写订单退款的产品需求文档",context_budget:2000})` 同时读取当前依据和首选方法步骤。结果在 `focus`，不自动采纳或创建任务。摘要标明未读范围，正式收尾仍需检查对应任务。

支持 MCP 表单的可信宿主可按[会话人工确认](INSTALL.md#会话人工确认)启用 `human_review`。决策卡、整件签收、单项认可与打回共用原有记录。默认启动方式保留待确认状态。

独立会话接续可用 `task_resume({id,view:"brief"})`，先读当前契约、失效依据、交付状态与未决事项，再按返回入口展开历史和来源。来源正文默认 2000 个 Unicode 字符，可用 `context_budget` 调整。`task_list` 支持状态筛选与分页，默认每页 50 项，按 `next_offset` 继续读取；损坏记录单独提示。完整视图仍是 `task_resume({id})` 的默认行为。详见[会话接续](docs/pm-agent-session-continuity.md)。

用户更正已采纳决定后，用新决定或新原话的编号查 `change_impact({changed_files:["refund-15"]})`。可以回查旧版依赖、任务、原稿及正反用例。仅共用旧材料的规则单独列为待核对。查页面时，系统会提示无法定位的操作入口。详见[更正已采纳决定](.agents/skills/pm-studio/references/ingest.md#decision-changes)与[增量核对](.agents/skills/pm-studio/references/verification.md#增量核对)。

默认 MCP 的 10 个工具包含 `method_search`。传入 `include_steps:true` 同时获取候选和首选的业务步骤。遇到截断、改选或旧程序缺少该参数时，用 `method_read` 补读。其余工具按名查询 `pm_tool_search` 后用 `pm_tool_call` 调用。明确点名的方法 ID 或历史别名优先。仅有相似字词不能证明用户意图，同一问题有多个合理解释时请结合项目决定核实。参见[方法目录](methods/README.md)。

长程任务用 `task_start` 或 `task_resume` 查看 `request_trace`。它从契约直接引用的原话和已采纳决定的直接来源，找出待核对的功能编号及其来源关联的规则、正反用例和产物状态。截断或无关联时查[原话与项目记忆](.agents/skills/pm-studio/references/ingest.md#原话核对)。编号可能来自排除项，不能自动转成承诺。单件产物通过也不能推导用户已经签收。

使用任务账本时，`task_revise` 后会核对初始和中途新增的验收承诺。自主任务从 `task_resume.autopilot.scope_removed_without_basis` 查看缺口。恢复原条款或用 `basis` 引用明确处置整条承诺的已答决策卡。例如「撤单明细导出延期到二期」只适用于明细导出。重新纳入的条款再次移出时需重新核对依据。

同一套 PM 可处理多个项目的派单。接入前从工具输入定义或 `workbench_protocol.request_features` 只读确认能力。明确指定项目时，向 `workbench_requests` 传入已核对的绝对路径 `project_root` 和原先登记的 `expected_project_id`。项目身份变化后停止操作。普通派单创建可携带 `operation_id`，回执丢失后在原范围以相同输入核对原编号。画布与旧端缺少恢复依据时保留输入待核对，禁止自动重建。成员权限和会话由工作台与宿主核实。详见[派单协议](.agents/skills/pm-studio/references/workbench.md#统一派单总线-workbench_requests)。

新建正式项目维护本期功能清单、业务流程、PRD 和可操作原型，可交错制作。流程可包含线下节点、跨角色处理和无页面规则。接管存量先核实本次涉及的页面与来源，只补相关内容。`project_adopt_scan` 的 `check_drift` 支持用 `files` 点名复核依赖。扫描未覆盖的内容保持未知，重新绑定同源不会把未同步页面变成已核实。

用 `change_impact` 从功能、流程节点、文档章节或规则、页面反查关系与用例。检查直接引用、候选路径和未建立的关联。清单删行或更换编号需对照原承诺，删除按钮不能代替用户取消业务。文档编辑走 M1，画布编辑走 M7。受管派单写回需带当前认领的运行身份，过期或冲突后先重读。已观察、已推断和未知均不代表用户确认。

普通局部改字、配色由作者自查并执行适用检查，无需专门建任务。新产品、重大需求或跨模块变更按整次委托执行[评审 B](.agents/skills/pm-studio/references/review.md)。用 `parent_id` 或同一请求记录关联拆分任务，按真实差异复核风险。程序只能核查已表达的关联。应审时须有独立会话、固定副本和[受信启动器](.agents/skills/pm-studio/references/hosts.md#最小启动器)的项目外回执。两轮用尽仍有争议交人决定。缺评审时保留待评审，禁止从项目材料读取并执行启动命令。

具备独立会话和会话读取权限的本地 Codex 宿主可用[文字评审适配器](adapters/codex/README.md)。由宿主核实启动和完成事件，直接传递独立会话的唯一最终答复。适配器在待审项目外单独选择，安装 Skill 不会自动授权评审。

`task_start` 返回操作回执、任务、上下文及下一步。重试沿用原操作号，换会话用 `task_resume({id})` 复核 `basis`、实际状态及失效输入。`artifact_status` 仅判断单项，`whole_delivery`、`review_policy` 与人工签收分别核对。修改原稿后须重新登记、复验，旧签收不能自动恢复。

用户可在本机启用项目资产保护，先保留点名的原件，再接管已有项目。启用后，受管写入触发项目外版本保存，原目录失联时可找出指定版本并恢复到新目录。操作见[启用本机项目资产保护](INSTALL.md#启用本机项目资产保护)。

以下各版本小节为历史记录。当前使用见[安装](#使用方式)、[内置画布](#内置画布)和[本地运行](#本地运行)。

## 5.0 架构解耦、过程自由结果强校验与工具面平衡治理

按 [v5.0 实施方案](docs/pm-studio-v5-0-decoupling-and-autonomy-plan.md) 完成 WP0→WP4：

- **工具面平衡精简**：MCP 默认直出 **10 个核心工具**（紧凑 JSON **7,471 B**），标准 Catalog **41 个工具** + **18 个隐藏兼容别名**（全部 54 个历史工具名 100% 受理），12 个核心方法标 `core` tier 优先排序；`pm_tool_search` 支持中文分词与同义词（15/15 Top-1 命中）。
- **过程自由、结果强校验**：`task_*` 明确为长程跨会话可选账本，允许无重任务直接走结果校验闭环，同时保持浏览器实测、规则一致、证据诚实、人类锁与独立签收门禁不降级。
- **模块化拆分与性能**：拆分 `src/api/`、`src/doc/`、`src/workbench/`、`prd_view`、`verify_view`、`studio.css`；`review-cart` 下沉至 Rust PID 带锁存储；Studio 前后端硬隔离（浏览器资产 0 处 `node:*` 导入）；引入常驻 `studio-worker`（`studio-project-summary` **4.9×**、`studio-review-cart read` **19.4×** 提速）。
- **架构守卫**：新增 `node scripts/check_architecture_guard.mjs` 强制校验文件体量棘轮、Runtime 硬隔离与 L1 净度；根目录 V1 资产（`skills/`、`hooks/post_generation.py`、`修改说明.md`）保持只读迁移基线状态。

## 4.9.0 Scrum 用户故事 × 多端功能清单、独立流程视图与画布选区直改

按 [4.9.0 实施方案](docs/pm-studio-v4-9-stories-features-flows-and-canvas-pick-plan.md) 完成 WP0→WP5：

- **A 面单源模型**：新增 `references/templates/feature-list.md`（`## 用户故事` Scrum 6 列 + `## 功能清单` 8 列，`F01`/`F01.1` 扁平层级）与 `business-flow.md`（Mermaid 泳道/主流程/状态图）。`doc_read` 增 `mode:"features"`（`platform` 默认含 `通用`，`include_shared`/`module`/`priority`/`story_id` 过滤与关联微语法）、`mode:"slice"`（`story_id`/`feature_id` 返回故事、切片、规则、`dependency_context` 与 `index_warnings` 兜底）与 `mode:"flows"`；`project_open(initialize:null).summary` 附 `features`/`flows` 紧凑摘要。
- **B 面独立 Tab**：`pm-documents` 经 `contributes.views` 注册「清单」（order 14，`builtin:pm-features`）与「流程」（order 17，`builtin:pm-flows`），顶栏 7 个 2 字 Tab；`features_view.mjs` 双视角筛选 / 0-Token 原地直编 / 中文胶囊；`flows_view.mjs` 离线 Mermaid 缩放平移 / 全屏 / 源码编辑 / 节点批注直入变更篮；390×844 七 Tab 横滑零溢出。
- **画布选区直改**：单选或多选浮出「✨ 让 AI 改这里」气泡，原地展开 1 行输入，派发并复制唤醒口令或加入变更篮，不写 HTML 属性；`workbench_requests(action:"claim")` 对 `kind:"canvas"` 返回 `current_file_hash`/`stale`/`target_context`。
- **门禁**：全量 54 工具 0 悬空 `$ref`、0 枚举损坏，核心 11 紧凑 JSON 9,138 B（≤9,500）/全量 54 30,807 B（≤34,000）；`SKILL.md` 4,485 B + `workflow.md` 10,514 B = 14,999 B；Rust 与四套 Node/Chrome 测试全验。

## 4.8.1 A 面自解释契约、JSON 化查书与调用链路压缩

按 [4.8.1 实施方案](docs/pm-studio-v4-8-1-a-side-contract-and-chain-compression-plan.md) 完成 WP0→WP5：

- **Schema 零缺陷**：`compact_schema()` 对 `$defs` 枚举与 ≤240 B 短定义原地内联，递归清理 `anyOf`/`oneOf`/`allOf`/`items`/`properties`；全量 54 工具 0 悬空 `$ref`、0 枚举损坏，核心 11 工具紧凑 JSON 8,906 B（≤9,000），全量 54 工具 30,575 B（≤33,000）。核心枚举补齐 `doc_read.mode`、`doc_edit.action`、`workbench_requests.action/kind/scope/status`、`design_edit.scope/change.action`、`pm_tool_search.category`；`design_edit.schema_version` 默认 1。
- **JSON 化查书与一步纠偏**：`pm_tool_search` 新增 `names`（≤12）批量查书，`include_schema:true` 返回未折叠完整 Schema，10 个高频/复杂工具带 1–3 条经 `Request` 反序列化单测锁死的 `examples`；`design_edit` 非法 `change.action`、`doc_edit` 未知 action、serde 顶层错误都返回 `INVALID_INPUT` 并直接给出合法值与 `pm_tool_search(names:[...])` 指引。
- **9 条链路**：`project_open(initialize:null)` 只读 `summary`；`doc_edit` 默认同步可编译且与原稿一致的规则（`sync_contract:false` 跳过）；`workbench_requests(claim)` 内联 `.pm-studio/handoffs/*.md` `handoff_content`（≤16 KiB）；`changes_prepare(auto_apply:true)` 一步 M1 原子提交；`doc_read(mode:"slice")` 按页返回 `matched_sections`/`matched_rules`/`available_boards` 与 ≤4,000 字符 `global_sections`；`method_read` `outline`/`section` 切片且大 reference 默认截 12,000 字符但 `digest` 仍按完整原文；`artifact_register(refresh_digests:true)` 增量 `upsert_verification_cases`/`remove_verification_case_ids`。
- **文档与门禁**：`SKILL.md` 4,199 B、`SKILL.md + workflow.md` 14,459 B；`canvas.md` 4,620 B + `canvas-advanced.md` 7,490 B 二拆并注册 `setup.mjs`；`verification.md` 9,170 B 去编年史。全量 Rust 145 + Node/Chrome 99 测试通过。

## 4.8 渐进披露、MCP 工具目录与双速工作流

按 [4.8 实施方案](docs/pm-studio-v4-8-progressive-disclosure-and-dual-speed-plan.md) 完成 WP0→WP6：

- **A 面两层 MCP**：`pm-studio serve` 默认 `tools/list` 仅 11 个核心工具（紧凑 JSON 7,449 B，较 4.7 的 27,640 B 降约 73%）；新增 `pm_tool_search`（空查询分类统计 + 单行清单 ≤1.5 KB；精确/≤3 命中带 schema）与 `pm_tool_call`（拒绝递归、透传 `_trace`、observability 解包为真实业务工具名且不双记）；`tools/call` 仍原生受理全部 54 个工具名，`PM_STUDIO_MCP_PROFILE=full` 可回到 54 工具全量暴露（28,512 B）。
- **B 面项目级双速**：`ProjectConfig.gate_mode` 带 `#[serde(default)]` 默认 `fast` 兼容老项目；仅本地 CLI `studio-set-gate-mode` 经 M1 `commit()` 写 `project.json`，不暴露为 MCP 工具；项目顶栏「引擎 / 调试」左侧新增唯一二态胶囊（快速迭代 / 严格交付），`POST /api/gate_mode` 原地切换并 toast，390×844 用短标签且无横向溢出。
- **Hook 四层渐进披露**：修复 `duration_ms` 计时；`fast` 下非首轮无新增变更篮且无活跃 `full_delivery` 时 `UserPromptSubmit` / `Stop` 返回 `{}` 且 0 Rust 子进程；首轮/模式变化/新增 `pending` 派单只注入 1 行轻提示；`strict` 与显式 `--task` 保持完整门禁，阻断摘要 Top 3 + 折叠计数 + 下一步精准工具提示。
- **规则与验证**：`SKILL.md` 4,185 B（≤4,200），`SKILL.md + workflow.md` 14,977 B（≤15,000），固化快速模式静态多页 HTML（一页一 `.html`、主结构勿纯 `innerHTML`）直通画布 0-Token 拖拉；`setup.mjs` 双口径探测（CLI 54 / MCP 11 核心 / `pm_tool_search` 真探活）。全量 Rust 134 + Node/Chrome 99 测试通过，demo 原地升级、61907 单实例与 `pm/` 摘要一致。

## 4.6 极速丝滑 B 面、轻量骨架门禁与存量项目接入

按 [4.6 实施方案](docs/pm-studio-v4-6-silkiness-schema-and-adoption-plan.md) 完成 WP0→WP8：

- **WP0 全链路提速**：PRD 打开由 10 趟串行读取变为单次 `studio-doc-bundle` + 同 `file_digest` 内存复用；`isPrototypeEnabled` 只缓存极轻的 5 秒 `pluginEnabled` 布尔映射（并发去重，`workbench_action`/刷新立即失效），不缓存任何业务数据。
- **WP1 零闪烁画布**：图层显隐/锁定走 `patchStyle` 原地 DOM 更新 → 异步 `inPlace` 写盘 → 服务端返回重解析 `path -> offset` 映射 → `syncOffsets` 原地回填 `data-pm-source`，iframe 零 `load`；图层树中文语义命名，原始 tag 仅悬停可见，未动 `source.mjs` 的 AI 语义树。
- **WP2–WP3 阅读与调研**：PRD 页面章节正文内嵌 `.evidence/` 预览卡、点击缩略图即 Lightbox、可折叠目录与 50/50 真双屏活原型；调研 Markdown 真渲染、业务/UI 双分区、参考图画廊、0-Token 上传（仅 PNG/JPG/WebP，字节魔数校验、拒 SVG），上传/删除走 `Workspace::commit` M1 事务。
- **WP4–WP6 骨架与存量接入**：5 套 `references/templates/` 轻量骨架（3 PRD + 2 调研）；4 条结构门禁只对显式 `template:` 生效，旧记录自由写入仅 `structure_warnings`；第 51 个共享只读工具 `project_adopt_scan`（源码 / Axure HTML 纯静态 / 纯 PM 文档）；概览冷启动双路径引导卡。
- 仍守 A/B 分轨：`.evidence/` 不写进 Markdown 原稿，不在用户项目 `git init`，不执行 Axure `document.js` 或项目脚本。

## 4.7 精准影响域与三档变更分流

按 [4.7 实施方案](docs/pm-studio-v4-7-impact-and-fast-iteration-plan.md) 完成 WP0→WP6：

- **WP0 性能止血**：`[profile.dev.package.sha2]` 与 `png` 的 dev 优化、`task_resume` 每产物只算一次状态、`hook.mjs` 15s/30s 超时并跳过已通过产物复验、工作区锁等待 2000ms/25ms。
- **WP1–WP2 影响域与分流**：第 52 个只读工具 `change_impact`；`TaskContract.change_tier` 支持 `ui_local` / `scoped_change` / `full_delivery`，默认全域严格门禁不变。
- **WP3 快速闭环**：`verify-browser.mjs --preview --page` 预检与 `observe` 多元素警告；`artifact_check` 拒收 preview 报告；`artifact_register(refresh_digests: true)` 增量摘要；`doc_edit` 重复标题自动去重。
- **WP4–WP6**：Skill/工作流协议对齐、全量门禁、`demo` 原地升级与 61907 单实例验收。

## 4.5 B 面产品经理工作台与空间治理

按 [4.5 实施方案](docs/pm-studio-v4-5-b-side-workbench-plan.md) 完成 WP0→WP7：

- **空间治理**：`setup.mjs` 的 `--binary` 始终优先并直接安装实传文件；源码构建把 `CARGO_TARGET_DIR` 指向本机共享编译目录（或显式环境值），仅复用 clean 且 `version + HEAD` 完全匹配的共享版本缓存，dirty 源码不碰旧缓存；升级成功清理项目内 `runtime/source`。`.tmp/` 与系统临时目录的夹具不再进入最近项目或会话发现。
- **概览与变更篮**：新增默认「概览」Tab（本轮简报、选择题待拍板卡、待你验收、页面快捷地图）与顶栏「变更篮 (N)」抽屉；拍板、PRD Diff、批注、原型标注与验收打回统一入篮，一次打包生成 `.pm-studio/handoffs/<id>.md` 结构化交接单、单条 `workbench_requests` 并推进文档基线。
- **调研与 PRD**：调研页改为「调研对象 → 核心结论 → 本次做法」决策卡，L3 原始 URL 与抓取校验默认折叠；PRD 按 H2/H3/H4 嵌套，点击块原地编辑，保存后按规则来源同步契约并更新快照 Diff 竖条；右侧支持放大 Lightbox 与纯页面预览的分屏活原型对照（页面切换/销毁释放画布引用）。
- **验收**：全中文规则短标题与内联 PRD 原句，机器健康摘要一行展示；全屏可缩放 Lightbox 支持 50/100/150/适应屏幕与同产物切换；打回使用快捷问题标签并自动入变更篮，不再即时弹遮挡条，也不改 M4 机器验证状态。
- **4.5 当时的行为**：仅 `doc_edit_ui` 保存后自动编译规则契约（失败只 warning 不回滚保存）、`studio-doc-diff` / `studio-doc-baseline-reset` 本地 UI 命令与 `/api/review_cart_*` 本地侧车；4.5 时为 **50 个共享工具**（4.6 增至 51）。旧版调研记录、PRD 和任务格式无需迁移。

## 4.2 人机分层、原型净化与人工验收闭环

4.2 按 [4.2 实施方案](docs/pm-studio-v4-2-ux-and-quality-plan.md) 落地：项目主导航收敛为 `调研 / 文档 / 原型 / 验收`，任务状态机退居右上角「引擎 / 调试」入口，所有派单提交后出现可复制的宿主唤醒指令条；PRD 提供「阅读视图 / AI 契约视图」双视图、完整安全 Markdown 与本地离线 Mermaid、当前章节→画板联动悬浮卡；调研页按来源类型三栏归类并守住人/AI 权限边界（`INFERENCE_REQUIRES_HUMAN_APPROVAL` / `INVALID_EXTERNAL_LOCATOR`）；`design_measure` 扩充设计警告并收紧 35% 留白阈值，视觉自评新增 `DUPLICATE_STATE_SCREENSHOTS` / `BOILERPLATE_VISUAL_REVIEW` 反作弊；验收页新增独立 `human_signoff` 人工签收、逐项通过/打回派单与总签收导出；`verify-browser.mjs --all` 一键汇聚并把证据隔离到 `pm/artifacts/.evidence/<artifact-id>/`。

## 4.1 质量与单实例修复

4.1 落地全系统单实例 `pm-studio studio`（同版本复用、异版本原端口原地接管、死 PID 回收）、工作区共享读锁与 400ms 有界重试、多页原型防作弊门禁与 `design_measure` 设计体检、演示/试用全屏沉浸态、人类可读验收三层视图与五个一级 Tab 收口，以及 4.1 无损原地升级与既有原型增量拆页修复协议。详见 [4.1 质量与单实例方案](docs/pm-studio-v4-1-quality-and-singleton-plan.md)；历史 4.0 工作台说明见下文。

## 工作台首页

此节和下节记录拆分前的工作台交互。当前 `pm-studio studio` 仅转交外部工作台，需要已配置的 Persons Studio。安装 PM Agent 不会安装工作台。

PM 核心的 `workbench-data` 每次刷新只汇总首页所需字段。同一项目在本次读取中共用知识目录和受修订保护的产物摘要，逐份核对来源、规则、报告与签收。已完成任务引用相同产物时，复用本次的验收结果，仍逐项核对各自的承诺、用例归属和评审轮次。读取前后各按文件内容核对一次完整项目修订，期间发生变更时提示刷新。跨项目、跨请求和写入操作均不沿用这批结果。

- **消息与通知**：任务等待输入、受阻/失败、产物待复核和插件消息；支持已读、归档，不复制任务或消息正文，不保存提示词或密钥。
- **我的待办**：人的行动，可快速添加、设置优先级/截止、勾选完成；与 Agent 任务分开，勾选待办不会修改任务状态。
- **Agent 任务**：PM Studio 原有任务，由 Agent 宿主按阶段执行与验收；工作台只展示状态、下一步和入口，不能在待办中勾选完成。
- **统计指标**：活跃项目、待我处理的 Agent 任务、文档、原型等，由各插件贡献定义并汇总。
- **项目与插件**：查看项目概览、进入原有项目工作区，或启用/禁用/安装/移除工作台插件。

顶部导航的「项目」进入原有项目列表。从 Codex、Claude Code、DeepSeek Harness、ZCode、WorkBuddy 与 AtomCode 的本地会话记录提取目录与时间，按真实目录合并。只列出完整安装 PM Studio 的项目。检索与安装依据见[项目工作空间](docs/implementation.md#项目工作空间)。

- 项目列表按最近活动排序，可搜索项目、路径或宿主，筛选进行中、待处理和已完成。状态取自任务和当前验收，来源表示目录有对应宿主会话。需要继续开发时回到原宿主，完成后刷新项目。
- 找不到会话时，用「打开本地项目」补充已安装的目录。最近记录只保存目录。`--no-open` 只打印本机地址。
- 单击选中项目卡片，双击打开。用键盘聚焦后按 Enter，触屏轻点即可进入。点击左上角返回首页更换项目。
- 从「概览」查看待决事项，在「调研」核对依据，通过「清单」「流程」「文档」查看和编辑需求，在「验收」核对交付结果。执行记录位于「引擎 / 调试」。用 ⌘ K 或 Ctrl K 搜索项目内的内容。
- 进入「原型」查看全部画板。拖动画板调整编排，双击进入单页编辑，点「返回总览」回到原来的视角。单页编辑用「矩形」「文字」工具在画布直接画出元素，再改字、拖动、缩放或调整样式；切换到「交互」可操作原型。保存编辑会修改原稿。
- 项目缩略图优先使用登记的验收截图。无截图时，可在可信原型上点「生成封面」，通过 Playwright 和 Chromium 截取入口画板。封面仅在本次运行期间保留。
- 支持 Service Worker 的浏览器首次加载成功后，同一地址服务中断可显示静态首页。重新启动时使用新的本机地址。浏览器不离线缓存项目内容。

## 工作台插件与接入

工作台插件协议见 [工作台与插件协议](.agents/skills/pm-studio/references/workbench.md)，示例在 [examples/workbench-plugins](examples/workbench-plugins/README.md)：

- 声明式插件：只需 `plugin.json` 与 `todos.json` / `messages.json` / `metrics.json` / `tasks.json` / `cards.json`，不执行代码。
- 进程插件：`runtime.kind = process`，通过 stdio JSON-RPC 提供 `snapshot` / `action` / `tool`，3 秒超时。
- 人的待办使用 `workbench_todo_create` / `workbench_todo_update`；Agent 任务只读展示，不能通过待办工具修改。

AI 可通过 `workbench_protocol` 读取清单与数据格式，写插件目录后调用 `workbench_plugin_install` 安装，再用 `workbench_home` / `workbench_plugin_call` 验证。CLI 提供 `workbench-data` 与 `workbench-action`，不写项目运行日志：

```sh
./target/debug/pm-studio workbench-data --input '{}'
./target/debug/pm-studio workbench-action workbench_protocol --input '{}'
./target/debug/pm-studio workbench-action workbench_todo_create --input '{"title":"写周报"}'
```

DeepSeek Harness 的「我的工作台」由 Persons Studio 提供。PM Agent 通过项目级 MCP 和原生 Hook 接入宿主。

- 在目标项目运行 `node .agents/skills/pm-studio/scripts/setup.mjs --root . --hosts deepseek-harness`。
- 桌面版从安装回执的 `desktop_bundle` 安装本地组合包。Web 和 headless 分别加载各自的 `--patch` 文件。使用方式见[接入与切换](.agents/skills/pm-studio/references/install.md#deepseek-harness)，真实模型的 Stop 续跑见[宿主验收记录](docs/pm-studio-runtime-observation.md#deepseek-harness-030-rc5)。

个人工作台数据位于 `PM_STUDIO_HOME`（默认 `~/.pm-studio`）下的 `workbench/`；项目修订只覆盖项目内容，个人资料能力见[项目记忆](#project-memory)。当前安装器分别核对 CLI 工具与 MCP 核心工具，数量见安装回执中的 `verification`。

## PM Studio 4.0 标准工作台

- 插件协议 v2：`protocol: 2` 支持 `runtime.kind: "mcp" | "slot"`、标准 MCP 懒启动/连接池、Skill 渐进披露（`workbench_plugin_skill_read`）与 `contributes` 的 `home-card` / `project-tab` / `sidebar-panel` 插槽；沙箱 iframe 无 `allow-same-origin`，经 `pm-studio-plugin-v2` 白名单桥接。5 个旧内置插件 ID 保持，新增 `pm-discovery` 与 `pm-verify`。
- 统一派单总线：`workbench_requests` 支持 list/create/claim/renew/release/force_release/complete/reject/cancel，5 分钟租约、`run_id` 归属与 `kind: canvas` 透明桥接。首页「向 Agent 派单」一句话入口提交后进入 Agent 任务列表。
- 单源双读 PRD：`doc_read` 有界读 outline/section/contract/comments/history；`doc_edit` 支持章节、规则、表格、批注、batch、锁护栏、同文件跨章节自动 rebase 与人/AI 隔离撤销；`doc_compile_contract` 从 Markdown 生成 M4 `rule_contract`。先预览并核对目标，确认要替换已有契约后再传 `write:true`。无规则或校验失败时返回 `written:false` 和诊断，保留已有文件。
- 0-Token 人工直操：文档视图双击改段/改表自动保存、锁条款、Comment Pin、⌘I 局部派单与 AI 审阅浮条；调研视图按 SourceKind 分三级置信度并确认/驳回/补研；验收视图聚合规则覆盖矩阵、双向跳转与复盘回流 Memory。
- 示例：`examples/workbench-plugins/weekly-brief/`（非 PM 周报插槽）与 `examples/workbench-plugins/mcp-reference/`（零依赖标准 MCP 连接器模板）。实现方案见 [标准工作台实施总方案](docs/pm-studio-standard-workbench-plan.md)。

## 使用方式

会话研讨使用通用 [pm-studio Skill](.agents/skills/pm-studio/SKILL.md)。项目读写需要实际可用的 CLI 或 MCP。

安装入口需要 Node.js 22.20 或更新版本。首次构建 PM Studio 程序需要 Git 和 Rust 1.89 或更新版本，Agent 会按安装指引检查环境。

```sh
npx skills add Wcof/pm-agent --skill pm-studio
```

上面的命令只安装 Skill。使用本地开发版时，从本仓运行安装器并指定构建好的程序。使用已安装的同版 Skill 初始化独立项目后，可以直接执行以下查询。

```sh
node .agents/skills/pm-studio/scripts/setup.mjs --root "$PWD" --hosts standalone
.pm-studio/runtime/bin/pm-studio --root . call project_open --input '{}'
.pm-studio/runtime/bin/pm-studio --root . call method_search --input '{"query":"写撤单的产品需求文档","limit":3,"include_steps":true}'
```

只使用本地命令行时，单独指定 `--hosts cli`。安装器会安装项目内程序、Skill 和显式检查脚本，不生成宿主配置。用 `--hosts cli --check` 复检。`all` 仍表示七种宿主。

独立模式不注册宿主或原生 Hook，有任务时按[安装协议](.agents/skills/pm-studio/references/install.md)执行显式检查。指定宿主时可把 `standalone` 换成 `codex` 等对应名称。安装器支持 Codex、Claude Code、WorkBuddy／CodeBuddy、ZCode、DeepSeek Harness 和 AtomCode，安装项目内程序、初始化并验证实际 MCP 调用。其他服务器、Hook 与权限配置保留。按安装回执完成项目级信任、插件启用和宿主重新加载。加 `--check` 可检查安装状态。

AtomCode 使用 `--hosts atomcode`，生成项目 `.mcp.json` 与共享 Skill，完成前使用显式任务检查。原型统一使用项目自带画布。

画布型原型默认交付“单页设计＋整体总览”：保留可独立查看的单页，完成后将全部业务界面与关键状态汇集到同一可编辑总览画布，后续修改同步更新。用户可明确选择其他组织方式，详见 [画布交付规则](.agents/skills/pm-studio/references/workflow.md#canvas-delivery)。

可用 `--agent codex`、`--agent claude-code`、`--agent codebuddy` 等选择 Skill 安装目标。WorkBuddy 桌面使用 `.workbuddy` 项目入口，MCP 还需用户级登记；使用 `--hosts workbuddy` 后按回执导入，或显式提供 `--workbuddy-config`。DeepSeek Harness 默认使用随包原生 Hook，既有桥接项目可加 `--deepseek-native` 切换。安装位置与权限步骤见 [安装说明](INSTALL.md)。

在产品目录的新会话里直接说“帮我做一个需求：……”，即可由已发现的 Skill 接入产品流程。显式入口：Claude Code、CodeBuddy、WorkBuddy 使用 `/pm-studio` 或安装器提供的 `/PM Studio`；Codex 使用 `/skills` 选择 PM Studio 或 `$pm-studio`。其他宿主的 `/PM Studio` 仅在能够作为文本送达模型时生效。两种入口都遵循宿主权限，详细触发条件和重装验收见 [安装协议](.agents/skills/pm-studio/references/install.md)。

安装后可直接告诉 Agent “用 PM Studio 讨论商城成熟方案”“根据当前规则直接生成一页 Demo”或“将退货期限改为 15 天，更新相关规格与页面”。Agent 按需检索项目知识、方法和检查点。

| 选择 | 对行为的影响 |
| --- | --- |
| 研讨 / 直接交付 | 控制用户参与节点与自主完成的范围 |
| Demo / 持续项目 | 控制交付范围与后续维护关系 |
| 模型主导 / 搜索主导 | 控制知识展开与外部研究顺序 |

三种选择独立保存。模型知识、用户声明、项目材料、互联网观察和实现证据分别记录来源。当前项目中的决定、引用关系与产物摘要供后续会话继续使用。

### 恢复上次任务

先用 `task_list` 确认任务，再用 `task_resume` 核对当前依据。`completed` 保留历史结果。若 `invalidated_inputs` 或 `completion_issues` 非空，按提示复核来源、文件和验收条款。同一委托的后续工作通过 `task_start` 的 `contract.parent_id` 建立关联，保留原历史。修订中的任务会在上下文阶段重新绑定显式来源和依赖。

接续结果中的 `delivery_status` 列出各产物状态，`unverified_artifacts` 标明待核对项，`rule_consumers` 给出共享规则的引用关系。未登记的产物会返回 `ARTIFACT_UNREGISTERED`。原型的布局与视觉截图都须完整解码并符合登记尺寸。只有 PNG 文件头、像素损坏或缺少结束块时，需要重新采集有效截图。程序仍需审阅者核对画面内容。详见 [验收协议](.agents/skills/pm-studio/references/verification.md)。

## 内置画布

八个模块的协作关系见 [架构与工作流](docs/pm-studio-architecture.html#architecture)。M7 设计工作台负责可编辑原型和反馈，M4 负责交付验收，3.0 新增的 workbench 负责首页、插件协议与人的待办。任务接续时，`task_resume.delivery_status` 给出独立原型的 `design_snapshot` 参数。CLI 和 MCP 可在不启动浏览器时读取画板、流程和待处理反馈。

2.5.0 的 [画布源码](src/canvas/) 在构建时编入 pm-studio 程序，并随安装落到项目的 Skill 目录，使用 Node.js 和浏览器，无需另装设计插件。项目内的 HTML、CSS 和脚本同时驱动总览、单页、演示与试用。先在仓库体验 [会议室预约](examples/room-booking/README.md)。

```sh
cargo build --locked
./target/debug/pm-studio call design_snapshot --input '{"directory":"examples/room-booking"}'
./target/debug/pm-studio canvas examples/room-booking
```

通过 MCP 绘制时，Agent 用 `design_generation` 报告开始、每批写入和结束，画布局部刷新并显示目标描边、柔光和轻粒子。普通文件变化只刷新内容。用户操作会隐藏当前批次反馈。并行运行分别结束，60 秒无更新自动过期。详见 [绘制实时反馈](.agents/skills/pm-studio/references/canvas.md#元素编辑与实时绘制)。

独立打开画布时，左侧按分组列出全部画板，右侧大画布展示所有页面。在画布上拖动画板调整位置与排布，点击画板可选中聚焦，双击画板进入单页编辑。单页中左侧常驻「图层」悬浮窗列出当前画板元素层级，点击可选元素、悬停可预览；用「矩形」「文字」工具直接拖动画出元素，拖动元素移位，拖 8 个控制点缩放大，双击纯文本改字。右侧可精确调整坐标、宽高与样式，修改会在短暂停顿后自动写回原型，选中后可「复制元素」或按 Ctrl/Command+D 复制。支持撤销、重做、Delete 删除和版本对照。按 ⌘ K 或 Ctrl K 查找命令。左侧「新增画板」可新建空白画板并直接进入单页编辑。「演示」按画板顺序翻页；旁边的「试用」直接打开当前画板的原稿 HTML，可点击、输入和跳转，底部可重新开始或退出。安装后从产品项目根目录运行以下命令，将示例路径换成实际原型目录。

```sh
.pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype
.pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype --feedback
```

每套原型使用独立子目录。该目录中的网页、脚本、样式表、JSON 和支持的媒体文件会随 ZIP 导出，并参与交付复核。请把截图、报告和私人材料放在目录外。交付目录内的 `.cache/` 和 `node_modules/` 为本地缓存，不计入修订或项目容量，业务写入会拒绝这两类路径。旧项目直接存放在 `artifacts/` 根的原型仍按显式文件和同层 `canvas.json` 核对。

工作台只监听本机。加 `--no-open` 获取两个本地入口，停止前台进程后用相同命令重开。ZIP 可导出交互演示与网页原稿。PNG、PDF 和图片式 PPTX 需要 Playwright 与 Chromium。多状态配置、导出范围与文件摘要见 [画布手册](.agents/skills/pm-studio/references/canvas.md)。

## 本地运行

需要 Rust 1.89 或更新版本。

```sh
cargo build --locked --release
./target/release/pm-studio --version
./target/release/pm-studio tools
./target/release/pm-studio --root /absolute/path/to/project serve
```

CLI 与 MCP 使用同一接口。CLI 的 `call TOOL --input JSON` 返回 JSON，`@FILE` 读取输入文件，`-` 从标准输入读取。首次初始化的示例见安装文档。

2.3.2 增加本地运行探针：`pm-studio --root /absolute/product diagnostics` 汇总实际 MCP／CLI 调用、原生 Hook、显式检查与门禁结果，区分安装探测和真实使用。日志最多保留 3 份、每份 2 MiB，不记录提示词、参数正文或密钥，不上传网络。修复旧任务缺文件导致新会话 Hook 起点丢失，以及 Buddy 的阻断输出。诊断不代替宿主信任或续跑验收，详见 [运行观测](docs/pm-studio-runtime-observation.md)。

2.3.4 支持按项目、任务与本次执行查询：内部 MCP 调用 `runtime_diagnostics`，或 CLI 使用 `diagnostics --task <task_id> --run <run_id>`。工具 `_trace` 关联执行，时间线记录阶段前后状态、方法读取及逐项 Check；Hook 保留检查任务与调用关联。阶段汇报复用任务结果，外部工具使用标为模型声明，缺少关联、保留窗口与宿主执行边界明确显示，不规定模型的工具顺序或设计选择。

## 核心模块

A 面让宿主通过 CLI 或 MCP 读取原稿、提交修改、核验证据。B 面让产品经理通过概览、调研、清单、流程、文档、原型和验收处理同一项目。两面共用下面的领域模块。详见 [领域术语](CONTEXT.md)。

批量意见先加入评审变更篮，再打包成一条派单。画布选区也可直接派单。宿主认领后执行并回写。交付时分别核对人工签收与机器检查，正式验收按严格流程执行。详见 [任务协议](.agents/skills/pm-studio/references/workflow.md)。

**交付前请核对版本。** 工作台的显示需在对应版本另验。请让宿主用 `artifact_status` 核对当前文件和检查结果。若文件已变更，重新登记、复验并核对新版签收。详见 [签收与版本对照](docs/implementation.md#人工签收和当前文件的版本)。

| 模块 | 实际职责 |
| --- | --- |
| workspace | 项目配置、路径约束、锁、修订、恢复事务、V1 导入与范围转换 |
| workflow | 任务契约、知识失效、阶段检查点、等待、接续与逐条验收 |
| knowledge | 内求、外求与综合结果的结构和来源校验 |
| delivery | 产物登记、内容检查、证据摘要、影响分析、原型与实现对齐 |
| memory | 项目知识、决定与纠正、按业务关系检索、可选个人资料和经验导出 |
| capabilities | 52 项方法与 113 份参考（含设计规范及许可）的按需读取、版本校验、工具匹配和具体接入计划 |
| design | 原型画板、静态资源、编辑历史、标注、导出与只读设计快照 |
| workbench | 3.0 工作台核心：首页聚合、个人作用域、插件清单/协议、人的待办与通知展示状态、声明式与进程插件 |

<a id="project-memory"></a>

### 项目记忆与资料检索

项目可独立交接和接续。配置位于 `.pm-studio/project.json`，任务与事务记录位于 `.pm-studio/`。默认业务目录为 `pm/`，知识使用 YAML frontmatter 与 Markdown，产物登记、回执及任务使用有版本的 JSON。宿主负责提炼必要的需求、决定、纠正与未决问题，不保存整段对话。先制作原型再初始化时，需另行接管存量文件。项目列表与来源关联都不能恢复误删的原稿，详见[接管与恢复](INSTALL.md#接管已有文件与找回项目)。

```sh
pm-studio --root /absolute/product call context_search --input '{"query":"优化退款流程","limit":8,"budget":4000}'
pm-studio --root /absolute/product call context_read --input '{"id":"refund-source"}'
pm-studio --root /absolute/product memory-local --input - <<'JSON'
{"action":"preview"}
JSON
```

将示例目录和记录编号换成实际值。查询结果的 `navigation` 给出关联对象、依据、缺口与未读范围。旧决定通过 `include_history:true` 追溯，采用后再登记正式依赖。普通查询不读个人库，打开、保存和计算项目修订不遍历个人目录。个人库只在本机授权后按需补查。固定采纳的摘录独立可用，要求最新原文的依据逐条复核。详见[使用与交接](.agents/skills/pm-studio/references/ingest.md)、[安装与迁移](INSTALL.md)和[分项验收](docs/pm-agent-project-memory-acceptance.md)。

产物登记必须提供生成时的 `input_digests`，记录直接来源与传递依赖的摘要。来源变更后旧产物和旧检查自动标记过期。单文件上限 4 MiB，变更集 8 MiB，项目数据和每次个人笔记查询各限 64 MiB。个人目录至多 16 个，仅授权时要求存在且独立。

多文件交付通过 `supporting_files` 绑定源码和资源，`prototype_pages` 将页面 ID 对应到实际 HTML 或浏览器导出的 DOM 快照。任一声明文件变化会使检查过期。`import_discover` 识别 V1 规则块和 setup 凭据，返回配置冲突、文件盘点及导入批次。`import_prepare` 省略旧个人目录字段，保留业务原文，映射事实、规则、验收、决定和假设，重复摄入保留首次来源及已有核对状态。

2.1 的综合阶段要求结构化研究依据。`model_first` 只改变顺序；新产品与原型默认研究相似产品的流程、信息架构和设计，保存实际观察及采用取舍。已有研究可复用，用户明确离线或局部修改可引用真实依据记录例外。检索工具由宿主提供，Rust 核心校验研究记录，不自动代替宿主浏览网页。

2.2 内置 Web、H5、微信小程序、iOS／Android 设计基线和视觉复审方法，随程序打包，读取不依赖第三方网站。只有前置 Skill 时也有简版设计基线。断网或研究工具不可用时使用 `bundled` 模式记录内置规范的版本、摘要与完整来源，继续不依赖实时资料的设计；当前竞品仍标未核验，用户明确要求的实时研究与实际页面检查不被豁免。第三方方法采用范围、固定修订与许可见 [设计研究](docs/pm-studio-design-research.md)。

2.3.3 将设计研究、资产复用与视觉证据接到生成链。新设计与视觉重做按 [设计研究与资产复用](.agents/skills/pm-studio/references/design-reuse.md) 自主选择相关产品和主设计体系，核对并复用真实组件与 Token，先查看代表页面再扩展全部范围。指南同时随 `prototype-plan` 的 `design-reuse.md` 分发。视觉报告需绑定实际 PNG、页面状态、视口、设计来源与具体观察，存在未解决阻断问题时不能通过；画布和 HTML 分别复审，几何检查不替代画面验收。

原型不预设页数，按角色、需求、完整流程与信息架构规划，必要页面随需求增加。重做时重新评估旧页面划分，旧产物页数不自动成为本轮约束。2.2.1 移除单份计划的页面、旅程与步骤数量上限；文件及证据容量保护仍适用，容量不足时按流程分批交付并保留全部验收要求。先验证代表页面后继续完成约定范围，不能将样页当完整交付。

默认目标为桌面 Web、1920×1080 CSS px，不自动增加手机适配。明确要求其他尺寸、H5、小程序或 App 时，在原型计划登记目标视口及需求来源；布局门禁仅检查这些尺寸。

2.3.1 登记协议要求 `business_rules` 明确决定、角色、条件、成功后果、失败处理和正反用例；未决关键规则不能通过。`verification_cases` 保存断言、实际操作及覆盖范围。随 Skill 分发的浏览器执行器采集同一对象的跨页状态、权限后果、下载文件、请求示例和目标视口截图，核心从独立观察日志重算，拒绝矛盾的 passed。产物与验收契约分别绑定摘要，改预期也须重验。文档与对应原型还须引用同一 `rule_contract` 文件，登记核对完整规则定义；业务证据不能只有布尔结论，文档引文必须来自已登记文件，浏览器执行记录须对应登记步骤，时间边界可用隔离时钟验证。文档业务复审与视觉判断仍需真实审阅，机器检查不证明规则无遗漏或审美满意。协议和执行命令见 [可复算验收](.agents/skills/pm-studio/references/verification.md)。旧产物保留可读，需按 manifest 3／报告 2 重新登记并实际验证，不会自动改写原有 PRD 或 Demo。

## 会议室预约示例

直接打开 [桌面 Demo](examples/room-booking/index.html)，按 [操作说明](examples/room-booking/README.md) 核对 [PRD](examples/room-booking/prd.md) 与 [共享规则](examples/room-booking/rules.json)。假数据刷新后恢复。浏览器检查按固定时区和时刻执行，失败时查看 `failures` 的断言及证据位置。样例和 [跨模型研究](docs/pm-studio-harness-research.md) 说明已验证范围与局限。

## 验证与开发

阅读长 PRD 时，按页面或功能用 `doc_read(mode:"slice")` 获取正文与相关规则。项目检索和改动分析在同一次读取中共用原稿的功能、流程与章节解析结果。工作台一次打开文档时，大纲、章节、规则和差异取自同一版正文。下次读取会重新核对文件。单次按锚点查正文仍限 16 个章节。

对照两个本地发布版可运行 `node scripts/bench_doc_reads.mjs /path/to/before/pm-studio target/release/pm-studio 20`。脚本在 `.tmp/evals/doc-reads/` 建立隔离样例，交替测量两版 CLI 启动到输出完成的耗时，逐字节核对结果。报告保留每次用时、按顺序排列的 P50、P75、P95（毫秒）和中位数倍数。普通样例与大量重复标题、表格的压力样例分列，测量范围限本地读取。

用 `node evals/agent-continuity.mjs /path/to/before/pm-studio target/release/pm-studio` 对照门店撤单的 8 个状态，涵盖重大变更评审、跨会话追加承诺和部分恢复。结果写入 `.tmp/evals/agent-continuity/`。方法选择、交付检查及[本轮实测](docs/pm-agent-optimization-acceptance.md)分别核算。

用 `node evals/agent-decisions.mjs /path/to/before/pm-studio target/release/pm-studio` 对照退款期限变更的 12 个结果，检查旧称检索、跨会话接续、排班隔离、首页版本保留及订单详情复验。结果写入 `.tmp/evals/agent-decisions/`。传递依赖与历史追溯另见 [决定变更回归](tests/decision_changes.mjs)。

运行 `node evals/agent-task.mjs /path/to/before/pm-studio target/release/pm-studio 10`，交替测量两版从读取已有委托到换 MCP 会话复查交付的过程。对照门店校对的原稿、方法步骤、证据与改稿失效，结果写入 `.tmp/evals/agent-task/`。合成文本与预期预先给定，不包含模型推理、人工签收或视觉评价。

编辑文档时，正文、编辑历史和可同步的规则在同一个 M1 事务内保存。只有章节锚点的普通正文不会生成规则。正文含完整的七个规则字段，且目标不存在或内容与编辑前的规则一致时，保存会自动生成或更新契约。若目标已与新稿一致，则保留文件原字节。缺字段、删除最后一条规则或同名文件由他人独立修订时，正文仍可保存。核对 `contract_sync.warning` 后再决定是否显式编译，勿用空数组替换原契约。

改稿后先查 `artifact_status`，旧证据与签收失效。若规则、来源和用例仍适用，可用 `artifact_register` 的 `refresh_digests:true` 刷新登记。历史报告仍会保留，需用新稿完成正文和业务检查，再由人重新签收。清单和流程编辑会核对读取时的版本，发生冲突后请保留草稿，刷新并核对其他人的修改。

结构评测结果写入 `.tmp/evals/`，会议室示例的浏览器证据保存在 `.tmp/booking-eval/run-*/artifacts/.evidence/schedule/`。已安装项目的本地状态与共享文件范围见 [安装说明](INSTALL.md#项目文件与版本管理)。

```sh
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -- --test-threads=1
node scripts/check_architecture_guard.mjs
node --test --test-concurrency=1 tests/codex_review.mjs tests/project_memory.mjs tests/recovery.mjs tests/standalone.mjs tests/session_continuity.mjs
# 历史题、同问异标和独立自然语言题分列，输出首选、前五、空结果及每条候选
node evals/check-method-search.mjs
bash evals/run-evals.sh --dry-run
python3.11 -m unittest tests.test_post_generation_hook tests.test_repository_contract -q
# 已有 Playwright 模块和 Chrome 时；先由 cargo test 构建 CLI
PM_STUDIO_PLAYWRIGHT=/absolute/path/to/playwright PM_STUDIO_BROWSER=chrome PM_STUDIO_BIN="$PWD/target/debug/pm-studio" node --test --test-concurrency=1 tests/browser_verification.mjs tests/canvas.mjs tests/canvas-interactions.mjs tests/points-remediation.mjs tests/impact_remediation.mjs
PM_STUDIO_PLAYWRIGHT=/absolute/path/to/playwright PM_STUDIO_BROWSER=chrome node evals/room-booking.mjs
```

Rust 行为测试覆盖实际 CLI、stdio MCP、八种任务契约、重试、锁、修订冲突、中断恢复、知识替代、原型完成门禁、V1 导入与个人库沉淀。Python 命令执行保留的 V1 回归。宿主与真实模型的实测范围、未完成验收和质量报告状态统一记录在 ROADMAP。

构建与验证复用仓库同一份 `target/` 和增量缓存，仅在源码变化时增量编译，不新建多个 target 或反复构建新包。项目内已安装程序更新时直接替换正在使用的 `.pm-studio/runtime/bin/pm-studio`，不再额外保留多份新构建副本。

## 参考来源

设计借鉴 PM Brain、phuryn PM Skills、Anthropic Product Management、Dean Peters Product Manager Skills、EthanSMC PM Skills、ChatPRD、LLM Wiki 与 Obsidian 的工作流和文件组织。固定修订、许可和采用方式见完整设计第 13 节。MCP 使用官方 Rust SDK。

## V1 迁移对照

以下链接保留原有业务材料和检查基线。2.0 入口通过 MCP 或 CLI 按需读取方法，安装时用 `--skill pm-studio` 选择前置入口，迁移对照用于查阅旧能力来源。

<details>
<summary>查看全部 52 项来源映射</summary>

| V1 材料 | PM Studio 方法 |
| --- | --- |
| [/pm-setup](skills/setup/pm-setup/SKILL.md) | [workspace-setup](methods/workspace-setup/method.md) |
| [/pm-need](skills/discovery/pm-need/SKILL.md) | [task-orchestration](methods/task-orchestration/method.md) |
| [/pm-parallel](skills/discovery/pm-parallel/SKILL.md) | [task-collaboration](methods/task-collaboration/method.md) |
| [/pm-conflict-resolver](skills/utility/pm-conflict-resolver/SKILL.md) | [conflict-recovery](methods/conflict-recovery/method.md) |
| [/pm-collect](skills/discovery/pm-collect/SKILL.md) | [context-intake](methods/context-intake/method.md) |
| [/pm-refine](skills/discovery/pm-refine/SKILL.md) | [knowledge-expansion](methods/knowledge-expansion/method.md) |
| [/pm-grill](skills/discovery/pm-grill/SKILL.md) | [assumption-review](methods/assumption-review/method.md) |
| [/pm-assumption](skills/discovery/pm-assumption/SKILL.md) | [assumption-analysis](methods/assumption-analysis/method.md) |
| [/pm-ideation](skills/discovery/pm-ideation/SKILL.md) | [option-generation](methods/option-generation/method.md) |
| [/pm-interview](skills/discovery/pm-interview/SKILL.md) | [interview-design](methods/interview-design/method.md) |
| [/pm-market](skills/discovery/pm-market/SKILL.md) | [market-research](methods/market-research/method.md) |
| [/pm-persona](skills/discovery/pm-persona/SKILL.md) | [persona](methods/persona/method.md) |
| [/pm-businessmodel](skills/discovery/pm-businessmodel/SKILL.md) | [business-model](methods/business-model/method.md) |
| [/pm-strategy](skills/discovery/pm-strategy/SKILL.md) | [strategy](methods/strategy/method.md) |
| [/pm-vision](skills/discovery/pm-vision/SKILL.md) | [product-vision](methods/product-vision/method.md) |
| [/pm-positioning](skills/discovery/pm-positioning/SKILL.md) | [positioning](methods/positioning/method.md) |
| [/pm-pestle](skills/discovery/pm-pestle/SKILL.md) | [macro-analysis](methods/macro-analysis/method.md) |
| [/pm-ost](skills/discovery/pm-ost/SKILL.md) | [opportunity-map](methods/opportunity-map/method.md) |
| [/pm-metrics](skills/discovery/pm-metrics/SKILL.md) | [metrics-design](methods/metrics-design/method.md) |
| [/pm-northstar](skills/discovery/pm-northstar/SKILL.md) | [north-star-review](methods/north-star-review/method.md) |
| [/pm-prd](skills/delivery/pm-prd/SKILL.md) | [spec-plan](methods/spec-plan/method.md) |
| [/pm-aiprd](skills/delivery/pm-aiprd/SKILL.md) | [engineering-spec](methods/engineering-spec/method.md) |
| [/pm-humanprd](skills/delivery/pm-humanprd/SKILL.md) | [review-spec](methods/review-spec/method.md) |
| [/pm-stories](skills/delivery/pm-stories/SKILL.md) | [stories](methods/stories/method.md) |
| [/pm-sketch](skills/visualization/pm-sketch/SKILL.md) | [prototype-plan](methods/prototype-plan/method.md) |
| [/pm-ia](skills/visualization/pm-ia/SKILL.md) | [information-architecture](methods/information-architecture/method.md) |
| [/pm-flow](skills/visualization/pm-flow/SKILL.md) | [process-flow](methods/process-flow/method.md) |
| [/pm-state](skills/visualization/pm-state/SKILL.md) | [state-model](methods/state-model/method.md) |
| [/pm-journey](skills/visualization/pm-journey/SKILL.md) | [journey-map](methods/journey-map/method.md) |
| [/pm-wireframe](skills/visualization/pm-wireframe/SKILL.md) | [wireframe](methods/wireframe/method.md) |
| [/pm-align](skills/delivery/pm-align/SKILL.md) | [implementation-alignment](methods/implementation-alignment/method.md) |
| [/pm-premortem](skills/delivery/pm-premortem/SKILL.md) | [delivery-risk-review](methods/delivery-risk-review/method.md) |
| [/pm-prioritize](skills/delivery/pm-prioritize/SKILL.md) | [prioritization](methods/prioritization/method.md) |
| [/pm-roadmap](skills/delivery/pm-roadmap/SKILL.md) | [outcome-roadmap](methods/outcome-roadmap/method.md) |
| [/pm-sprint](skills/delivery/pm-sprint/SKILL.md) | [iteration-plan](methods/iteration-plan/method.md) |
| [/pm-triage](skills/delivery/pm-triage/SKILL.md) | [issue-triage](methods/issue-triage/method.md) |
| [/pm-release](skills/delivery/pm-release/SKILL.md) | [release-material](methods/release-material/method.md) |
| [/pm-retro](skills/delivery/pm-retro/SKILL.md) | [retrospective](methods/retrospective/method.md) |
| [/pm-meeting](skills/delivery/pm-meeting/SKILL.md) | [meeting-synthesis](methods/meeting-synthesis/method.md) |
| [/pm-stakeholder](skills/delivery/pm-stakeholder/SKILL.md) | [stakeholder-plan](methods/stakeholder-plan/method.md) |
| [/pm-okr](skills/delivery/pm-okr/SKILL.md) | [objective-plan](methods/objective-plan/method.md) |
| [/pm-experiment](skills/delivery/pm-experiment/SKILL.md) | [experiment-plan](methods/experiment-plan/method.md) |
| [/pm-abtest](skills/delivery/pm-abtest/SKILL.md) | [experiment-evaluation](methods/experiment-evaluation/method.md) |
| [/pm-cohort](skills/delivery/pm-cohort/SKILL.md) | [cohort-analysis](methods/cohort-analysis/method.md) |
| [/pm-sql](skills/delivery/pm-sql/SKILL.md) | [query-design](methods/query-design/method.md) |
| [/pm-pricing](skills/delivery/pm-pricing/SKILL.md) | [pricing-analysis](methods/pricing-analysis/method.md) |
| [/pm-gtm](skills/delivery/pm-gtm/SKILL.md) | [go-to-market](methods/go-to-market/method.md) |
| [/pm-battlecard](skills/delivery/pm-battlecard/SKILL.md) | [competitive-brief](methods/competitive-brief/method.md) |
| [/pm-legal](skills/utility/pm-legal/SKILL.md) | [compliance-review](methods/compliance-review/method.md) |
| [/pm-summary](skills/utility/pm-summary/SKILL.md) | [summary](methods/summary/method.md) |
| [/pm-handoff](skills/delivery/pm-handoff/SKILL.md) | [handoff](methods/handoff/method.md) |
| [/pm-skillauthor](skills/discovery/pm-skillauthor/SKILL.md) | [method-maintenance](methods/method-maintenance/method.md) |

</details>

## 许可

PM Studio 采用 MIT 许可证，历史作者归属保留在 [LICENSE](LICENSE) 中。随仓库提供的 Repository Quality Guard 工程技能遵循其目录内的 [Apache-2.0 许可证](.agents/skills/repository-quality-guard/LICENSE)。
