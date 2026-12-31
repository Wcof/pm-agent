# PM Studio

**PM Studio（PM Agent）** 是可在任意通用 Bot、桌面智能体或编程 Agent 中使用的独立产品经理助手。把原始想法或需求交给它，你可以讨论方案取舍、梳理功能清单与业务流程、编写可追溯的 PRD、制作可点击的静态 HTML 原型（含内置画布编辑与演示），并在需求变更后精准反查影响范围与复验交付。

> 模型推理与联网工具由你使用的宿主提供；PM Studio 提供按需加载的产品方法库（52 项方法、113 份参考）、受版本保护的本地项目核心、内置原型画布与结果门禁。

[快速开始](#快速开始) · [实战案例](#实战案例) · [安装与接入](INSTALL.md) · [通用 Bot / Alma 配置](INSTALL.md#bot-setup) · [内置画布](#内置画布) · [方法目录](methods/README.md) · [任务协议](.agents/skills/pm-studio/references/workflow.md) · [项目进度](ROADMAP.md) · [English](README.en.md)

---

## 一分钟看懂怎么选

| 你想做什么 | 推荐入口 | 是否需要初始化项目 |
| --- | --- | --- |
| **只做需求研讨 / 方案评审 / 挑刺** | 直接加载 [pm-studio Skill](.agents/skills/pm-studio/SKILL.md) 对话 | 不需要，零配置直接聊 |
| **在 Alma 等通用 Bot 中做完整产品项目** | 全局装 Skill + Bot `SOUL.md` + 目标目录 `--hosts standalone` | 需要（自动安装到你指定的产品目录） |
| **在 Claude Code / Codex / Cursor 等编程 Agent 中使用** | `npx skills add` + `setup.mjs --hosts <宿主>` | 需要（生成项目级 Skill、CLI/MCP 与 Hook） |
| **仅用本地命令行或自建 Bot 进程调用** | `setup.mjs --hosts standalone` 或 `--hosts cli` | 需要（不修改任何宿主全局配置） |

---

<a id="快速开始"></a>
<a id="使用方式"></a>

## 快速开始

> **环境要求**：安装 Skill 需要 Node.js 22.20+；首次从源码构建本地程序需要 Git 和 Rust 1.89+（已有预编译二进制时可直接 `--binary` 复用）。

### 方式一：在 Alma 等通用 Bot 中使用（推荐给仅支持基础创建 + SOUL/系统提示词的客户端）

很多桌面/聊天型 Agent（例如 **Alma**）新建机器人时只提供「名称、头像、职责」等基础表单，不内置 PM 专用工作区配置。正确接入只需要 **3 步**：

#### 第 1 步：把 `pm-studio` Skill 安装到本机全局 Skill 目录

```sh
# 正常用户（从 GitHub 安装到客户端自动扫描的 Skill 目录，如 ~/.claude/skills/）
npx skills add Wcof/pm-agent --skill pm-studio --agent claude-code -g
```

#### 第 2 步：在客户端创建基础 Bot，并在 `SOUL.md` / 系统提示词中绑定协议与目录规则

在客户端点「新建机器人」（可选“产品经理”模板）后，打开该 Bot 的 **`SOUL.md`**（或系统提示词设置），填入以下核心规则（完整可直接复制模板见 [INSTALL.md 通用 Bot 配置指南](INSTALL.md#bot-setup)）：

- **纯讨论不建目录**：只问方案、反例或评审意见时直接按 `pm-studio` 方法回答。
- **落盘必先锁目标文件夹**：绝不把 PRD 和原型写进 Bot 客户端的默认杂物目录，先确认你要工作的本地绝对路径 `<TARGET_DIR>`（如 `/Users/you/Projects/shop-pm`）。
- **按目标目录独立初始化并走 CLI**：
  ```sh
  # 目标目录未初始化时执行一次（正常用户自动从 GitHub Wcof/pm-agent 构建；已安装则直接复用）
  node "$HOME/.claude/skills/pm-studio/scripts/setup.mjs" --root "<TARGET_DIR>" --hosts standalone

  # 后续所有项目读写均通过目标目录内的 CLI 执行
  "<TARGET_DIR>/.pm-studio/runtime/bin/pm-studio" --root "<TARGET_DIR>" call project_open --input '{}'
  ```
- **正式交付收尾前跑显式检查**：通用 Bot 无原生 Stop Hook，长任务交付前执行一次 `hook.mjs`（见 [显式检查说明](INSTALL.md#独立安装)）。

> **本地开发者提示**：如果你正在开发本地未推送到 GitHub 的 PM Studio 源码，请勿省略来源参数——初始化目标文件夹时改用本仓路径和已编译二进制：
> ```sh
> cargo build --release --locked
> node /path/to/pm-agent/.agents/skills/pm-studio/scripts/setup.mjs \
>   --root "/你的/目标产品文件夹" \
>   --hosts standalone \
>   --binary /path/to/pm-agent/target/release/pm-studio
> ```

#### 第 3 步：直接发一句话开始用

打开该 Bot 的对话，直接说：

> “在 `/Users/you/Projects/refund-demo` 目录下用 PM Studio 初始化一个项目：帮我做一个电商订单退款需求，先梳理退款规则与边界异常，确认后输出 PRD 和可点击的桌面端 HTML 原型。”

---

### 方式二：在编程 Agent 宿主中使用（Claude Code / Codex / WorkBuddy / ZCode / DeepSeek Harness / AtomCode）

进入你的产品项目根目录，执行两步：

```sh
# 1. 安装 Skill 到当前项目
npx skills add Wcof/pm-agent --skill pm-studio

# 2. 初始化项目并接入指定宿主（示例为 codex；可换成 claude-code / workbuddy / zcode / deepseek-harness / atomcode / all）
node .agents/skills/pm-studio/scripts/setup.mjs --root "$PWD" --hosts codex
```

按终端输出与 `.pm-studio/START.md` 完成宿主的信任确认并重新加载会话，然后即可直接自然语言触发：

- **自然语言入口**：在项目新会话中说“帮我做一个需求：……”或“用 PM Studio 讨论商城成熟方案”。
- **显式入口**：Claude Code / CodeBuddy / WorkBuddy 用 `/pm-studio` 或 `/PM Studio`；Codex 用 `/skills` 选择 PM Studio 或输入 `$pm-studio`。

完整宿主差异（WorkBuddy 用户级 MCP、DeepSeek Harness 桌面组合包等）见 [安装说明](INSTALL.md#指定宿主) 与 [宿主说明](.agents/skills/pm-studio/references/hosts.md)。

---

### 方式三：纯本地命令行 / 无宿主独立安装（`standalone` / `cli`）

如果你不需要改写任何宿主的 MCP、Hook 或 `AGENTS.md`，只想在目标文件夹里安装完整可用的 Skill、本地程序与检查脚本：

```sh
# 在目标产品目录下安装 Skill
npx skills add Wcof/pm-agent --skill pm-studio

# 独立初始化（不写入任何宿主配置；也可用 --hosts cli）
node .agents/skills/pm-studio/scripts/setup.mjs --root "$PWD" --hosts standalone

# 校验安装与协议可用性
node .agents/skills/pm-studio/scripts/setup.mjs --root . --hosts standalone --check

# 打开项目并检索方法步骤
.pm-studio/runtime/bin/pm-studio --root . call project_open --input '{}'
.pm-studio/runtime/bin/pm-studio --root . call method_search --input '{"query":"写撤单的产品需求文档","limit":3,"include_steps":true}'
```

---

<a id="实战案例"></a>

## 实战案例

### 案例 1：零安装需求研讨（不建项目直接聊）

适用场景：还在头脑风暴，不想新建目录或跑安装脚本。

- **你对 Agent 说**：
  > “撤单后退积分，有哪些异常场景和财务边界需要先定规则？先别建项目，直接给建议、依据和取舍。”
- **PM Studio 会怎么做**：
  直接按 [SKILL.md](.agents/skills/pm-studio/SKILL.md) 拆解已知事实、推断与未知，给出关键分歧点、推荐方案与代价，不创建多余文件或空任务。

### 案例 2：在指定文件夹从零交付「PRD + 可交互原型 + 内置画布预览」

适用场景：需要落盘做一份真正可体验、可评审、可迭代的产品方案。

1. **发需求**：
   > “在 `/Users/you/Projects/room-booking-demo` 目录下用 PM Studio 做一个会议室预约系统：先梳理角色、功能清单和核心冲突规则，我确认后写 PRD 并生成桌面端可点击原型。”
2. **查看与试用原型（内置画布）**：
   生成完成后，在产品根目录一键打开内置画布：
   ```sh
   .pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype
   ```
   浏览器会自动打开本机画布：总览看全部页面编排，双击进入单页像 Figma 一样拖移/改字/加标注，点「试用」直接真实点击操作原型 HTML。
3. **不想从零跑？先直接体验仓库自带的会议室预约样例**：
   直接用浏览器打开 [examples/room-booking/index.html](examples/room-booking/index.html)，对照 [PRD](examples/room-booking/prd.md) 和 [共享规则](examples/room-booking/rules.json)；构建后也可用内置画布打开体验：
   ```sh
   cargo build --locked
   ./target/debug/pm-studio canvas examples/room-booking
   ```

### 案例 3：中途改规则与跨会话接续

适用场景：产品经理隔天回来改核心口径，或者换了一个新会话接着干。

- **变更规则反查影响**：
  > “把退货期限从 7 天改成 15 天，先帮我查哪些文档章节、共享规则、页面和验收用例受影响，再同步更新并重测边界。”
  PM Studio 会通过 `change_impact` 反查受影响的规则、原稿、原型页面与正反用例，避免“只改了 PRD 忘了改原型”或“漏测旧边界”。
- **跨会话接续上次任务**：
  > “接续上次的退款需求任务，告诉我当前卡在哪些未决问题、哪些产物已失效、下一步该做什么。”
  PM Studio 通过 `task_list` 和 `task_resume({id, view:"brief"})` 找回当前承诺、失效来源、评审状态与待确认项，不依赖翻找漫长的历史聊天记录。

---

## 核心能力与协作模式

PM Studio 将每次工作的策略拆成三个独立维度，按你的话术自动适配，也可显式指定：

| 维度 | 选项 | 影响 |
| --- | --- | --- |
| **参与方式** | 研讨 / 直接交付 | 控制关键节点的提问确认与自主推进范围 |
| **交付形态** | Demo / 持续项目 | 控制产物规模、维护关系与版本留痕 |
| **研究顺序** | 模型主导 / 搜索主导 | 控制先展开推演还是先做外部竞品/资料检索（新产品研究不因模型主导而省略） |

### 关键工程保障（不靠口头自觉）

- **单源真值与规则绑定**：PRD 原稿、共享规则契约（`rule_contract`）与可交互原型绑定内容摘要；改了原稿或规则，旧验收证据与旧签收自动失效，防止“过期通过”。
- **按需加载，不撑爆上下文**：MCP 默认直出 **10 个核心工具**（紧凑 JSON 约 7.5 KB），其余工具通过 `pm_tool_search` 按意图检索、再用 `pm_tool_call` 调用；52 项产品方法与 113 份参考内置在程序中按需切片读取。
- **过程自由、结果强校验**：简单问答和局部小改无需套重型任务流；跨会话长程交付可用 `task_*` 账本接续；涉及正式交付时，浏览器实测、规则一致、证据诚实与独立人工签收（`human_signoff`）不降级。
- **人类主权红线**：模型提交的布尔值或工具参数**不能**替代人工决定或签收。支持 MCP 表单的可信宿主可启用 [会话人工确认](INSTALL.md#会话人工确认)（`serve --human-review`）；缺少可信通道时保留待确认状态，绝不伪造签收。

| 核心模块 | 职责 |
| --- | --- |
| `workspace` | 项目配置、路径边界、文件锁、内容修订、崩溃恢复事务与 V1 导入 |
| `workflow` | 可选长程任务账本、承诺追踪、失效检测、跨会话接续与评审门禁 |
| `knowledge` | 内外部研究记录、来源区分（用户原话 / 项目文件 / 联网观察 / 模型推断） |
| `delivery` | 产物登记、共享规则一致性、浏览器观察重算、影响域分析与独立签收 |
| `memory` | 项目知识库、决定与更正历史追溯、可选本地个人资料授权检索 |
| `capabilities` | 52 项方法与 113 份参考（含 Web/H5/小程序/App 设计基线）按需检索 |
| `design` | 内置画布的画板、元素树编辑事务、布局测量、标注与导出 |
| `workbench` | 兼容协议层：工作台首页聚合、插件清单、人的待办与统一派单总线 |

---

<a id="内置画布"></a>

## 内置画布

PM Studio 自带零第三方依赖的本地交互画布（`src/canvas/` 编入程序，安装时同步落盘，仅监听本机回环地址）。同一份静态 HTML/CSS 原型源码同时驱动**总览编排、单页编辑、翻页演示与真实交互试用**：

- **总览视图**：按分组展示所有画板，拖动调整位置；双击任一画板进入单页编辑。
- **单页编辑**：左侧常驻图层树，支持矩形/文字绘制、拖动移位、8 控制点缩放、双击改字、撤销/重做、Ctrl/⌘D 复制、⌘K 命令面板；修改自动带修订校验写回原稿。
- **演示与试用**：「演示」按顺序翻页；「试用」全屏运行原稿 HTML，真实点击、输入、跳转。
- **导出能力**：内置导出交互 ZIP；本机有 Playwright + Chromium 时支持 PNG、PDF 与图片式 PPTX。

```sh
# 在已安装的产品项目根目录启动
.pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype

# 只打印本机地址不自动拉起浏览器 / 查看待处理反馈
.pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype --no-open
.pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype --feedback
```

画布交付默认同时维护**可独立查看的单页**与**可编辑的整体总览**，详见 [画布手册](.agents/skills/pm-studio/references/canvas.md) 与 [画布交付规则](.agents/skills/pm-studio/references/workflow.md#canvas-delivery)。

---

<a id="project-memory"></a>

## 项目记忆、交接与资产保护

- **项目结构清晰可读**：配置在 `.pm-studio/project.json`，任务记录在 `.pm-studio/runs/`，业务原稿默认在 `pm/`（Markdown + YAML frontmatter + 有版本 JSON）。不保存整段聊天流水，只沉淀需求原话、决定、更正与未决问题。
- **检索与追溯**：
  ```sh
  .pm-studio/runtime/bin/pm-studio --root /absolute/product call context_search --input '{"query":"优化退款流程","limit":8,"budget":4000}'
  .pm-studio/runtime/bin/pm-studio --root /absolute/product call context_read --input '{"id":"refund-source"}'
  ```
- **防止误删与找回项目**：可在项目外显式开启本机资产保护（版本存在 `~/.pm-studio/protection/`），原目录失联时可核验并恢复到新目录。操作见 [启用本机项目资产保护](INSTALL.md#启用本机项目资产保护) 与 [接管已有文件与找回项目](INSTALL.md#接管已有文件与找回项目)。
- **版本管理范围**：共享给团队的业务文件与仅留在本机的运行时目录区分清晰，详见 [项目文件与版本管理](INSTALL.md#项目文件与版本管理)。

---

<a id="本地运行"></a>

## 本地运行与构建

需要 Rust 1.89 或更新版本：

```sh
cargo build --locked --release
./target/release/pm-studio --version
./target/release/pm-studio tools
./target/release/pm-studio --root /absolute/path/to/project serve
```

- CLI 与 stdio MCP 共用完全一致的类型化接口：`call <TOOL> --input '<JSON>'`（也支持 `@request.json` 文件或 `-` 从标准输入读入）。
- 本地运行探针：`pm-studio --root /absolute/product diagnostics`（或按任务/执行查 `diagnostics --task <task_id> --run <run_id>`），仅记录元数据、耗时与门禁摘要，不保存提示词正文或密钥、不上传网络，详见 [运行观测](docs/pm-studio-runtime-observation.md)。
- 可选工作台说明：`pm-studio studio` 仅转交独立安装的 Persons Studio（通过 `PERSONS_STUDIO_DIR` 指向），安装 PM Agent 不会安装或依赖工作台，详见 [安装说明](INSTALL.md#打开本地工作台)。

---

<a id="验证与开发"></a>

## 验证与开发

GitHub `main` 自动同步到 Gitee 的配置、凭据边界与停用方式见 [Gitee 同步说明](docs/gitee-sync.md)，实际启用状态见 [ROADMAP.md](ROADMAP.md)。

构建与验证复用仓库同一份 `target/` 与增量缓存；更新已安装项目时直接替换 `.pm-studio/runtime/bin/pm-studio`。

```sh
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -- --test-threads=1
node scripts/check_architecture_guard.mjs
node --test --test-concurrency=1 tests/codex_review.mjs tests/project_memory.mjs tests/recovery.mjs tests/standalone.mjs tests/session_continuity.mjs
node evals/check-method-search.mjs
bash evals/run-evals.sh --dry-run
python3.11 -m unittest tests.test_post_generation_hook tests.test_repository_contract -q
```

本机已有 Playwright 和 Chrome 时，可追加浏览器实测与样例评测（先由 `cargo test` 构建 debug CLI）：

```sh
PM_STUDIO_PLAYWRIGHT=/absolute/path/to/playwright PM_STUDIO_BROWSER=chrome PM_STUDIO_BIN="$PWD/target/debug/pm-studio" node --test --test-concurrency=1 tests/browser_verification.mjs tests/canvas.mjs tests/canvas-interactions.mjs tests/points-remediation.mjs tests/impact_remediation.mjs
PM_STUDIO_PLAYWRIGHT=/absolute/path/to/playwright PM_STUDIO_BROWSER=chrome node evals/room-booking.mjs
```

专项性能与行为对照评测：
- 文档读取基准：`node scripts/bench_doc_reads.mjs /path/to/before/pm-studio target/release/pm-studio 20`
- 跨会话连续性：`node evals/agent-continuity.mjs /path/to/before/pm-studio target/release/pm-studio`
- 决定变更影响：`node evals/agent-decisions.mjs /path/to/before/pm-studio target/release/pm-studio`
- 完整任务复查：`node evals/agent-task.mjs /path/to/before/pm-studio target/release/pm-studio 10`

---

## 详细设计、协议与版本演进

- **核心文档**：[产品共识与独立使用边界](docs/pm-studio-product-consensus.md#standalone) · [项目进度 ROADMAP](ROADMAP.md) · [领域术语 CONTEXT](CONTEXT.md) · [实施清单](docs/implementation.md) · [2.0 完整设计](docs/pm-studio-v2-design.md) · [A/B 面架构图](docs/pm-studio-architecture.html#architecture)
- **专项指南**：[独立执行](docs/pm-agent-independent-execution.md) · [会话接续](docs/pm-agent-session-continuity.md) · [可复算验收](.agents/skills/pm-studio/references/verification.md) · [跨平台设计研究](docs/pm-studio-design-research.md) · [独立评审 B](.agents/skills/pm-studio/references/review.md) · [Codex 评审适配器](adapters/codex/README.md) · [工作台插件协议](.agents/skills/pm-studio/references/workbench.md)

<details>
<summary>展开查看历史版本演进与工作台兼容说明（4.0 → 5.0+）</summary>

### 近期独立化交付摘要

- **独立入口与接续**：`project_open({query, context_budget})` 返回 `focus` 依据与首选方法步骤；`method_search({include_steps:true})` 同时返回候选与首选业务步骤；`task_resume({id, view:"brief"})` 返回紧凑契约、失效依据与展开入口；`task_list` 支持状态筛选与分页（默认 50 项）。
- **变更反查与决策追踪**：`change_impact` 支持从新决定、功能、流程节点、文档章节或页面反查规则与正反用例；`task_revise` 核对初始及中途新增承诺的移出依据；文档正文、编辑历史与可同步规则契约经同一 M1 事务提交。
- **跨项目派单与独立评审**：多项目派单经 `workbench_requests` 核对 `project_root` 与 `expected_project_id`；重大需求按整次委托走独立评审 B 与项目外受信启动器回执（详见 [hosts.md](.agents/skills/pm-studio/references/hosts.md#最小启动器)）。
- **5.0 架构解耦与守卫**：MCP 默认 10 核心工具（约 7.5 KB）+ 41 标准目录 + 18 兼容别名（54 历史工具名全受理）；模块化拆分 `src/api/`、`src/doc/`、`src/workbench/`；`scripts/check_architecture_guard.mjs` 强制文件体量棘轮与前后端隔离。
- **4.9.0 / 4.8.x / 4.6–4.7 / 4.1–4.5**：Scrum 用户故事与多端功能清单、独立 Mermaid 流程视图、画布选区直改、两层渐进披露 MCP 与自解释 Schema、精准影响域与三档变更分流、零闪烁画布与轻量骨架门禁、单实例工作台与独立 `human_signoff`。详见 [ROADMAP.md](ROADMAP.md) 与 `docs/pm-studio-v*-plan.md`。

<a id="工作台首页"></a>

### 工作台首页与插件兼容说明

当前 `pm-studio studio` 仅转交外部已配置的 Persons Studio，安装 PM Agent 不会安装工作台。PM 核心的 `workbench-data` 每次刷新在同一项目内共用知识目录与受修订保护的产物摘要，逐份核对来源、规则、报告与签收，读取前后各按文件内容核对一次完整项目修订。人的待办（`workbench_todo_create` / `workbench_todo_update`）与 Agent 任务分开维护；工作台插件支持声明式 JSON、stdio JSON-RPC 进程插件及 Protocol v2 的标准 MCP / 沙箱插槽视图，示例位于 [examples/workbench-plugins](examples/workbench-plugins/README.md)。

</details>

---

## 参考来源

设计借鉴 PM Brain、phuryn PM Skills、Anthropic Product Management、Dean Peters Product Manager Skills、EthanSMC PM Skills、ChatPRD、LLM Wiki 与 Obsidian 的工作流和文件组织。固定修订、许可和采用方式见完整设计第 13 节。MCP 使用官方 Rust SDK。

## V1 迁移对照

以下链接保留原有业务材料和检查基线。当前入口通过 MCP 或 CLI 按需读取方法，安装时用 `--skill pm-studio` 选择前置入口，迁移对照用于查阅旧能力来源。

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
| [/pm-pricing](skills/discovery/pm-pricing/SKILL.md) | [pricing-analysis](methods/pricing-analysis/method.md) |
| [/pm-gtm](skills/delivery/pm-gtm/SKILL.md) | [go-to-market](methods/go-to-market/method.md) |
| [/pm-battlecard](skills/delivery/pm-battlecard/SKILL.md) | [competitive-brief](methods/competitive-brief/method.md) |
| [/pm-legal](skills/utility/pm-legal/SKILL.md) | [compliance-review](methods/compliance-review/method.md) |
| [/pm-summary](skills/utility/pm-summary/SKILL.md) | [summary](methods/summary/method.md) |
| [/pm-handoff](skills/delivery/pm-handoff/SKILL.md) | [handoff](methods/handoff/method.md) |
| [/pm-skillauthor](skills/discovery/pm-skillauthor/SKILL.md) | [method-maintenance](methods/method-maintenance/method.md) |

</details>

## 许可

PM Studio 采用 MIT 许可证，历史作者归属保留在 [LICENSE](LICENSE) 中。随仓库提供的 Repository Quality Guard 工程技能遵循其目录内的 [Apache-2.0 许可证](.agents/skills/repository-quality-guard/LICENSE)。
