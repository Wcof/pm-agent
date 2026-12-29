# PM Agent

## 独立 Agent 的现行边界

- 本仓库的产品身份为 PM Agent：以宿主会话为默认入口，按 Agent Skills 分发方法与协议，通过 MCP 或 CLI 复用本地领域核心。`pm-studio` 包名、命令名、Skill 目录与 `.pm-studio/` 数据格式保留兼容。下文 PM Studio 的历史设计只在不违背本节时适用。
- 核心安装、需求分析、研究、文档、原型、结果验证、决定和签收不得依赖 Persons Studio 或某个宿主。既有工作台与适配器仅为兼容入口，不作为新增能力的设计对象或验收前置。
- 人类决定与签收只接受可信的人类交互通道；模型提交的布尔值、身份声明、工具参数或本地推断不构成人类授权。不支持交互通道时明确等待，保留已完成工作，不伪造确认。阅读不确认，原稿或验收契约变化使旧签收失效，所有入口复用同一领域事务。
- 按需加载方法与参考，简单咨询无需安装、初始化项目或创建任务。需要持久状态时才接入运行程序；跨会话或多产物交付使用任务账本。领域校验与真实证据要求不因入口或宿主不同而降低。
- 独立化实施与验收以 [目标计划](goals/20261229-1515-standalone-agent.md) 为入口。不得把文案改名、工具数量或静态检查通过当作能力提升倍数。

本仓库独立维护 PM Agent，产品名为 PM Studio。按标准 Agent、Bot 和 Agent Skills 设计、实施和验收。接手先读 [ROADMAP.md](ROADMAP.md) 获取实际进度，再读 [README.md](README.md) 获取当前可运行入口。[2.0 完整设计 D2](docs/pm-studio-v2-design.md) 与 [A 面与 B 面架构](docs/pm-studio-architecture.html#architecture) 保留已有能力的设计依据。

## 工程约定

- 产品名为 PM Studio，仓库名为 PMStudio，Rust 包和程序名为 `pm-studio`。历史格式中的 PMSkill 标识由导入器识别。
- Rust 核心按 workspace、workflow、knowledge、delivery、memory、capabilities、design 七个模块组织。CLI 与 MCP 共用领域实现，宿主负责模型推理和外部工具调用。
- [PM Agent 独立使用原则](docs/pm-studio-product-consensus.md#standalone)适用于所有宿主。默认从会话进入，核心能力通过通用 Skill、CLI 或 MCP 独立交付。不得为 Persons Studio 单独优化，不以其界面、安装、运行或验收作为本项目的设计前提或完成条件。下文的工作台约定仅维护已有接口兼容。所有入口共用项目原稿与领域校验，禁止模型代答、代签或把查看当作确认。会话确认能力以已验证的宿主支持为准。
- 3.0 新增 `workbench` 核心：默认首页为工作台，主体只保留首页、核心与插件协议；消息、待办、任务、文档、原型通过插件接入，人的待办与 Agent 任务分开。DeepSeek Harness 的工作台面板由 Persons Studio 维护。本仓的 `scripts/setup.mjs` 与 `scripts/deepseek-harness.mjs` 随 Skill 分发，负责项目级 MCP 与原生 Hook，三种入口及兼容桥接见 `references/install.md`。工作台协议参考位于 `.agents/skills/pm-studio/references/workbench.md`，示例位于 `examples/workbench-plugins/`。
- 4.x 的 **A 面与 B 面** 共用同一份项目原稿和领域规则。改动时同时评估宿主协议和人的操作，按领域职责确定写入入口。
  - **A 面（项目真值与协作协议）** 面向外部 AI 宿主（DSH / Claude Code / Codex）与自动化检查。CLI 与 MCP 复用领域实现，区分 Markdown／HTML 等原稿、`.rules.json` 规则契约和 `.evidence/` 验收证据。保持克制与向后兼容：新增可选字段必须带默认值兼容历史记录；结构强门禁仅对显式声明 `template:` 的标准交付物 Fail-Closed，老项目与自由文档仅 Warning 不阻断；不内置大模型 Runtime，不在用户项目执行 `git init`，不执行被扫描项目的脚本。
  - **B 面（产品经理的阅读、编辑与决策工作台）** 通过 Studio 和画布交互视图展示项目内容，人工操作调用对应领域入口。强制三层渐进披露：**L1 决策层**（默认展开，全中文业务标题与结论，严禁裸露 `R01-*` 英文规则 ID、`web_fetch HTTP 200`、文件路径、裸 `div` HTML 标签或内部编译按钮）、**L2 业务详情层**（两段式 PRD、正文内嵌页面预览卡、可缩放 Lightbox 与真双屏活原型、业务/UI 双分区调研与参考图）、**L3 A 面证据与调试层**（默认折叠进脚注抽屉与右上「引擎 / 调试」）。批量评审通过「评审变更篮（Review Cart）」打包交接，画布选区也可显式单独派单。两条路径都由宿主认领和回写。开放分歧走选择题决策卡，确定性交付走对比签收或问题标签打回。
  - **双向防回归铁律**：工作台的业务文档与人工签收必须走 M1 事务，画布原稿编辑须走 M7 带修订校验的画布事务。视图不得直接写业务文件、不得污染 A 面 `source.mjs` 元素树、不得留下过期的 HTML `data-pm-source` 偏移或把 `.evidence/` 路径写进 Markdown 原稿；改 A 面不得以整包缓存弄脏 B 面实时态、不得因新增工具/门禁破坏既有测试与旧项目平滑升级。
- 启用 Persons Studio 后，默认首页为工作台（消息通知、人的待办、Agent 任务、统计指标、项目概览与插件管理）；顶部「项目」入口用项目卡片展示全部已安装项目，双击进入。项目内提供概览、调研、清单、流程、文档、原型、验收主入口及次级「引擎 / 调试」入口。需求、迭代与执行留在原宿主。只从宿主会话元数据、最近路径和用户指定目录发现候选，按真实目录合并。所有入口都须核对项目级 PM Studio 安装回执、Skill、程序与项目配置。仅汇总来源和时间，不收集对话正文。最近项目只记路径。浏览不回放未完成事务，不执行项目内安装的脚本。最近活动、任务状态、当前验收和运行观测分别展示。画布随 PM Agent 打包，工作台由 Persons Studio 提供，两者仅监听本机。
- 通用前置入口位于 `.agents/skills/pm-studio/`，按 Agent Skills 格式分发。安装、宿主选择和任务协议随入口一起携带，任务协议只在该目录的 `references/workflow.md` 维护。宿主按实际能力选择 MCP 或 CLI，模型提供方与宿主分开识别。
- M7 设计工作台（design）拥有画板、静态资源范围、布局、标注和编辑历史。M4 拥有原型内容计划、交付登记和验收，读取 M7 的资源集合。M2 接续时返回设计查询入口。设计状态独立于交付证据，查看反馈和移动画板不改变业务通过状态。分发文件与静态类型以随包画布清单为准。
- M1 在业务目录的 `artifacts/` 下跳过 `.cache/` 和 `node_modules/` 两类目录，不将其纳入修订、容量统计或业务写入。其他隐藏文件仍受修订保护。交付所需资源放在普通目录。
- 原型统一使用 PM Studio 自研的内置画布。工作台、预览和编辑事务在 `src/canvas/` 独立实现（构建时编入程序并随安装落到项目 Skill 目录），不加载第三方设计台、插件或远程画布。单页、总览与交互预览共用原型源码，服务仅监听回环地址，限定项目内独立原型目录。随包手册见 `references/canvas.md`，业务和视觉验收仍须独立执行。
- 画布采用双交互层：HTML／CSS 原稿为唯一内容源，AI 通过有界元素树、显式定位和带修订的 JSON 事务读写；人的页面／图层、选择、拖动、属性和撤销操作投影到同一事务。界面参考 Figma 的工作区组织与操作习惯，保留 PM Studio 身份；不得另建与源码长期双写的设计文档。实施与验收见 [画布双交互设计](docs/pm-studio-canvas-interaction.md)。
- Skill 文件分发与运行环境接入是两个步骤。随包 `scripts/setup.mjs` 负责项目内程序、MCP、原生 Hook 配置及直接调用验证；`scripts/hook.mjs` 复用 CLI 检查本轮任务和证据。宿主配置以 `references/hosts.md` 为入口，安装回执必须区分配置生成、协议探测和宿主会话验收，不代替宿主信任。
- 运行观测由 Rust 的 `observability` 边界统一保存至项目内有容量上限的日志，MCP／CLI／Hook 复用同一写入口。仅保存调用身份、版本、耗时、错误码和门禁摘要；不保存提示词、参数正文、密钥或远传。安装探测与真实使用分开，宿主身份为声明值，Hook 请求阻断不等于宿主已续跑；观测失败不能改变已完成的业务写入结果。
- 每次执行以任务及显式 `run_id` 关联，不以项目全局活动任务推断归属；诊断复用现有任务结果和日志，区分 Studio 实际观测、模型声明与未知。外部 MCP 不在 Studio 的直接观测范围，日志保留窗口与缺失关联不能被解释为未执行。记录协议由随包任务协议维护，不增加固定工具顺序或设计约束。
- 独立 Agent 的任务发现与接续复用 workflow 只读入口。接续摘要按需展开历史和来源，失效依据、当前承诺、未决事项、评审与交付状态不得因摘要省略。列表分页必须说明未读范围，读取不保存第二份任务状态。协议与验收见 [会话接续](docs/pm-agent-session-continuity.md)。
- 需求开局的查询与方法选择复用现有领域读取，查询不代表采用或授权。完成检查须覆盖显式任务和分页后的相关任务，读取失败不能作为通过结论。范围见 [独立执行](docs/pm-agent-independent-execution.md)。
- 知识和决定保存为可读 Markdown，任务、配置和产物记录使用有版本的 JSON。索引可重建，检查绑定内容摘要，完成状态必须有实际证据。
- [项目保护与恢复](docs/pm-agent-unified-memory-recovery-plan.md)由用户在项目外显式开启。通用存储只处理选定文件、版本和完整性，PM 层维护业务入选范围与复验。索引、项目文件和同名副本均不授予权限。恢复只到新目录，备份失败不得回滚已提交的业务写入。
- 研究与验收协议由通用入口的 `references/workflow.md` 维护。新产品研究不能因 `model_first` 省略；产物完成由预先登记用例、实际结果和证据摘要共同判断，旧验证协议保留可读并要求重新验证。设计与旅程要求见 `methods/prototype-plan/`，根因与兼容边界见 [生成质量修复记录](docs/pm-studio-generation-quality.md)。
- 原型规模遵循任务协议的“按需求推导页面规模”：由需求与流程决定，随实际需要增加，不把旧产物页数或模型估计固化为约束；分批实施仍须覆盖完整交付范围。画布型原型默认同时交付单页设计与整体总览，完整规则在任务协议的“画布交付：单页设计与整体总览”维护。
- 文档与对应原型共享 `rule_contract` 规则文件，登记核对完整定义，文件摘要使变更后的证据失效。业务检查不能只提交布尔结论；原型保留实际步骤，文档保留绑定当前文件的引文及解释。门禁不替代自然语言语义与需求完整性的审阅。
- 未指定终端的原型默认桌面 Web、1920×1080 CSS px；仅在明确要求移动端或其他尺寸时登记额外视口与来源。业务契约、原始观察和断言共同决定验收，随包浏览器检查器负责可确定的路由、布局与交互采集；语义和审美审查不能冒充机器证明。
- 设计以随包规范为基础、联网研究为增强。Web／H5／小程序／App 规则和视觉复审由 M4 的 `prototype-plan` 按需分发，第三方改编保留固定来源与许可。网络不可用时按任务协议引用版本、摘要和全文匹配的内置材料，不冒充当前竞品核验；明确要求的实时研究仍保留未完成。采用边界见 [跨平台设计研究](docs/pm-studio-design-research.md)。
- 新设计和视觉重做通过随包 `design-reuse.md` 连接实际产品研究、主设计体系选用、真实组件／Token 复用及截图修正，模型按任务自主选择。研究与综合先于批量制作；画布和代码分别审阅，视觉证据合同见随包 `verification.md`，结构检查不证明画面质量。
- 本轮质量流程使用 [.agents/skills/repository-quality-guard/SKILL.md](.agents/skills/repository-quality-guard/SKILL.md)。新增接口前运行目录生成与能力检索，完成行为测试后执行相同基线的 audit 和 verify。Rust 额外使用 Cargo 的编译、测试、格式和 Clippy 检查，RQG 覆盖范围按实际报告声明。
- 开发不要频繁构建 Rust 包。复用仓库同一份 Cargo target 和增量缓存，仅在源码确实变化时增量构建，不新建多个 target 或无限复制新程序包；检查、测试、Clippy 与安装共用同一 target。工作台前端先直接验证源码，随包资源变更集中构建一次。项目内已安装程序需要更新时，直接替换正在使用的 `.pm-studio/runtime/bin/pm-studio`，不再额外构建或保留多份新包。只有旧构建产物确实无法复用时，先清理归属明确、可重建且已不用的对应产物，再重新生成。保留可复用缓存、运行中的程序和用户项目。
- 同一项目只保留一个本地工作台服务。启动前先检查该项目已运行的 `pm-studio studio` 实例与监听端口，已有服务直接复用该地址；更新代码或界面后在同一端口原地重启（可用 `PM_STUDIO_PORT` 固定端口），不另开新端口或重复启动。只关闭确认属于本项目的冗余实例，不停止其他项目服务、MCP 或宿主进程。
- 工程源码保留在 `src/` 等正式目录，`.agents/skills/pm-studio/` 保留可独立分发的入口、安装脚本、检查器与协议。宿主本地记忆、运行历史和可再生成的评测结果不入库，评测输出放在 `.tmp/evals/`。项目发现测试需要模拟非临时路径时，使用 `.test-fixtures/` 下每次独立创建的目录，只清理本次创建的子目录。
- 文档正文、可同步的规则契约和对应编辑历史经同一个 M1 事务提交，人工编辑携带读取时的文件摘要。文档历史保存在 `.pm-studio/docs/`，不参与业务修订。规则字段不完整时保留原契约并提示未同步。
- 新目录的职责见 [实施清单](docs/implementation.md)。各阶段完成后同步进度与当前使用说明，任何未完成能力保留明确状态。

## V1 迁移基线

以下规则用于尚在迁移中的 V1 方法和检查。`skills/`、`hooks/post_generation.py` 与 `修改说明.md` 等根目录 V1 资产保持**只读迁移基线**状态（不删除、不破坏既有 Python 35 项回归测试）。迁移一项能力时同步调用方、测试和文档，正式路径通过验收后退役该项旧入口。历史基线的业务过程位于各 Skill 的 `SKILL.md`，回归命令见 [CI 工作流](.github/workflows/ci.yml)。

## 5.0 架构解耦与守卫规范

1. **四层单向依赖**：`L0 领域真值核心`（`workspace / workflow / knowledge / delivery / memory / capabilities / design / doc / workbench`）← `L1 应用编排与门面`（`src/api/* / src/studio.rs / src/studio_worker.rs`）← `L2 传输与宿主适配`（`src/mcp.rs / src/main.rs / src/studio/server.mjs / core_client.mjs / hook.mjs`）← `L3 表现与交互层`（`src/studio/*.mjs / src/canvas/* / CSS`）。
2. **Runtime 硬隔离**：浏览器下发资产（`src/studio/server.mjs` 的 `assets` 表）严禁导入任何 `node:*` 模块；`plugin_frame.mjs` 与 `canvas_host.mjs` 永久物理分离。
3. **文件体量红线与棘轮白名单**：Rust 领域模块 ≤ 800 行、Rust 门面/入口 ≤ 600 行、JS ≤ 700 行、CSS ≤ 900 行；存量超标文件登记于 `scripts/check_architecture_guard.mjs` 棘轮白名单（只允许减少，禁止突破上限）。
4. **过程自由、结果强校验**：`task_*` 为长程跨会话可选账本，允许无重任务直接走结果校验闭环；结果侧红线（浏览器实测、规则一致、证据诚实、人类锁与独立 `human_signoff`）不降级。
5. **三方契约联动与 L1 净度**：官方模板 ↔ B 面解析器 ↔ A 面门禁由同一份真实模板驱动测试；L1 默认界面禁止裸露 MCP 工具名、内部路径与工程术语；交付前执行 `node scripts/check_architecture_guard.mjs`。

仅在维护 V1 迁移基线时沿用原有 PMContext 分片约定。持久化内容只含结构化结果，已冻结分片的局部冲突通过 `/pm-conflict-resolver` 处理。历史约定见 [宿主与 Skill 边界](docs/adr/0009-harness-skill-boundary.md)。

Skills are organized into bucket folders under `skills/`:

- `setup/` — 初始化配置（含知识库路径）
- `discovery/` — 需求发现（collect + refine → PMContext，支持逐维追问和自主推断）
- `delivery/` — 交付（PRD 生成 + Pre-Mortem 风险分析）
- `visualization/` — 可视化（草图生成）
- `utility/` — 通用支撑（汇总、合规、局部冲突修复）

Every skill must have a reference in the top-level `README.md`. Each bucket folder has a `README.md` that lists every skill with a one-line description, grouped into **User-invoked** and **Model-invoked**.

Every `SKILL.md` is either user-invoked (`disable-model-invocation: true`, reachable only by the human) or model-invoked (model- or user-reachable). A user-invoked skill may invoke model-invoked skills, but never another user-invoked one.

**Key change**: /pm-need supports dual refine modes. Default mode (追问模式): Agent asks PM one dimension at a time, each question with a 3-part recommended answer. `--auto` mode (自主推断模式): Agent auto-infers all 8 dimensions, zero PM involvement, advances straight to PRD + prototype + summary docs. PM's intervention points: per-dimension answers in default mode, audit gate in `--auto` mode.

## Domain docs

Single-context: `CONTEXT.md` + `docs/adr/` at repo root.


**Incremental change**: When PMContext already exists, /pm-need must use Argument-first incremental routing and default Downstream Fan-out to refresh PRD, stories, sketch prototype, and summary docs. Use `--context-only` only when the user wants to skip downstream views.

**Sketch anti-shell rule**: /pm-sketch --prototype must first create `sketch/prototype-content-plan.json`; all route pages must render business content with `data-trace-page` and `data-trace-ref`, not just navigation shells.

## Prototype Design Profile

`/pm-sketch --prototype` must read `skills/visualization/pm-sketch/references/design-style.md` and write `docs/pm-context/sketch/prototype-design-profile.json` before Pencil MCP / Simple / Scaffold implementation. Pencil MCP briefs and manifests must carry this profile; local prototypes must map it to CSS tokens, layout patterns, and UE checks.

## Runtime Completion Gate

`/pm-sketch --prototype` and `/pm-need --auto` must run `python3 hooks/post_generation.py` with their skill name and configured artifact root before claiming completion. A non-zero exit is fail-closed: report findings, keep the run incomplete, fix, and rerun the Hook.
