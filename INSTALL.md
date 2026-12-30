# 安装 PM Studio

## 先选接入方式

| 使用场景 | 推荐做法 | 适用对象 |
| --- | --- | --- |
| **通用 Bot / 桌面智能体（如 Alma）** | 全局装 Skill + Bot `SOUL.md` 绑定目录 + `--hosts standalone` | 仅提供基础建 Bot（名称/头像/职责）与系统提示词的客户端 |
| **编程 Agent 宿主** | `npx skills add` + `setup.mjs --hosts <宿主>` | Claude Code、Codex、CodeBuddy、WorkBuddy、ZCode、DeepSeek Harness、AtomCode |
| **纯本地命令行 / 自建脚本** | `setup.mjs --hosts standalone` 或 `--hosts cli` | 不改写任何宿主配置，只用本地 CLI 或按需启动 stdio MCP |
| **本机源码开发者（未推送 GitHub）** | 从本仓运行 `setup.mjs` 并显式传 `--binary` 或 `--source` | 正在本地开发/验证未发布改动的贡献者 |

> **环境要求**：运行 Skills CLI 与 `setup.mjs` 需要 Node.js 22.20+；首次从源码构建 `pm-studio` 需要 Git 和 Rust 1.89+（已有编译好的程序可直接用 `--binary` 复用）。

<a id="bot-setup"></a>

## 在通用 Bot 中配置（如 Alma）

市面上许多个人 Agent / Bot 客户端（如 **Alma**）在「新建机器人」界面只提供模板、头像、名称和职责等基础字段，没有专门的“产品工作区”或原生 Hook 表单。要保证这个 Bot **稳定按 PM Studio 协议工作，且把产物建在你指定的本地文件夹里**，按下面 3 步配置：

### 1. 安装全局 `pm-studio` Skill

让 Bot 客户端能自动发现 `pm-studio`（包含同级 `references/` 与 `scripts/setup.mjs`）：

```sh
# 正常用户（从 GitHub 安装到客户端扫描的全局 Skill 目录，如 ~/.claude/skills/）
npx skills add Wcof/pm-agent --skill pm-studio --agent claude-code -g
```

> 若使用本地未推送源码开发，把 `Wcof/pm-agent` 换成你的本地仓库绝对路径，或跳过全局复制、直接在 `SOUL.md` 里指向本地仓库的 `scripts/setup.mjs` 与 `--binary`。

### 2. 在 Bot 的 `SOUL.md` / 系统提示词中绑定协议与目标目录

创建基础 Bot 后，打开它的 **`SOUL.md`**（例如 Alma 可在界面编辑，或运行 `alma bot soul <slug> set ...`），写入以下核心规则：

```markdown
# PM Agent

## 身份与职责
我是基于 PM Studio 协议工作的产品经理智能体，负责在用户指定的产品文件夹中完成需求讨论、调研、功能清单、业务流程、PRD、可交互原型与交付核验。

## 执行协议
1. **先判是否需要落盘**：
   - 纯需求讨论、方案对比、边界挑刺：直接按 PM Studio 方法回复，不创建文件夹、不初始化项目。
   - 需要落盘（PRD / 调研 / 清单 / 流程 / 原型 / 接续迭代）：先确认目标产品目录 `<TARGET_DIR>`（绝对路径），绝不写入客户端默认目录。
2. **检查并初始化目标目录**：
   - 若 `<TARGET_DIR>/.agents/skills/pm-studio/SKILL.md` 与 `<TARGET_DIR>/.pm-studio/runtime/bin/pm-studio` 已存在，先读取该目录下的 `SKILL.md` 与 `references/workflow.md`。
   - 若尚未初始化，获用户确认后执行独立安装（不修改全局宿主配置）：
     `node "$HOME/.claude/skills/pm-studio/scripts/setup.mjs" --root "<TARGET_DIR>" --hosts standalone`
     （若为本机未推送的开发源码，改为指向本地仓库并附 `--binary /path/to/target/release/pm-studio`。）
3. **受管调用与收尾检查**：
   - 所有项目读写统一走 `"<TARGET_DIR>/.pm-studio/runtime/bin/pm-studio" --root "<TARGET_DIR>" call <tool> --input '<json>'`。
   - 优先使用 `project_open`、`method_search(include_steps:true)`、`doc_read` / `doc_edit`、`design_read` / `design_edit`、`change_impact`、`task_resume`。
   - 正式长程任务完成前，必须执行显式收尾检查：
     `node "<TARGET_DIR>/.pm-studio/runtime/hook.mjs" --root "<TARGET_DIR>" --binary "<TARGET_DIR>/.pm-studio/runtime/bin/pm-studio" --host cli --task <task-id>`

## 不可逾越的红线
- 不伪造 `human_signoff` 或代用户作答决策卡；无受信人工交互通道时保留待确认状态。
- 不把机器规则 ID、内部文件路径或未实测内容混入面向用户的正文或原型。
- 严格区分「已知事实 / 推断 / 未知」以及「离线内置规范 / 联网真实观察」。
```

### 3. 配合客户端的项目目录使用（可选）

如果客户端支持把会话绑定到文件夹（如 Alma 的 `alma project create <产品名> --path <指定文件夹>`），为每个真实产品建一个项目并把对话放进去，可避免跨产品串目录。开始时只需说：

> “在 `/Users/you/Projects/my-product` 目录下初始化 PM Studio，先帮我梳理本次需求的核心规则与异常边界。”

## 独立安装

### 正常用户（从 GitHub 安装）

在目标产品目录执行：

```sh
npx skills add Wcof/pm-agent --skill pm-studio
node .agents/skills/pm-studio/scripts/setup.mjs --root "$PWD" --hosts standalone
node .agents/skills/pm-studio/scripts/setup.mjs --root . --hosts standalone --check
.pm-studio/runtime/bin/pm-studio --root . call project_open --input '{}'
```

### 本地开发版（未推送到 GitHub 时）

从本地仓库运行安装器，并用 `--binary` 指定刚构建好的程序（或用 `--source` 指定本地源码目录），避免安装器回退拉取 GitHub 旧版：

```sh
cargo build --release --locked
node .agents/skills/pm-studio/scripts/setup.mjs --root /absolute/product --hosts standalone --binary "$PWD/target/release/pm-studio"
cd /absolute/product
node .agents/skills/pm-studio/scripts/setup.mjs --root . --hosts standalone --check
.pm-studio/runtime/bin/pm-studio --root . call project_open --input '{}'
```

独立模式安装共享 Skill、项目程序、显式检查脚本和项目资料，维护忽略项。它保留现有宿主配置，不注册 MCP 服务或原生 Hook。Bot 可直接按 `.pm-studio/setup.json` 的 `standalone.command` 和 `standalone.args` 启动 stdio MCP。`verification.method_steps` 表示实际探测到首选方法步骤。`hosts:[]` 表示本次未配置宿主。长任务按[随包协议](.agents/skills/pm-studio/references/install.md)显式检查。已有独立安装重复运行时使用项目中的安装器，更新版本时指定新程序。

## 会话人工确认

默认 `serve` 不发起人工确认。只有在用户信任的宿主确实会向本人展示 MCP elicitation 表单、禁止模型自动作答时，才由用户在该宿主的 stdio 配置中将启动参数设为 `["--root", "/absolute/product", "serve", "--human-review"]`。不需要更改业务目录或重新安装。不要对自动应答客户端启用。服务信任宿主的人机交互实现，无法自行核实屏幕前的身份。

先展示当前决策或原稿。用 `pm_tool_search` 查询 `human_review`，通过 `pm_tool_call` 传入对象。决策卡示例为 `{"name":"human_review","arguments":{"kind":"decision","id":"refund-policy"}}`。产物使用 `kind:"artifact"` 和已登记的编号，`scope` 默认整件，可指定已登记的 `check:名称` 或 `rule:编号`。单项认可不会签收整件。表单中选自定义方案或打回时必须填写意见。

CLI、默认服务和不支持表单的客户端返回 `HUMAN_CHANNEL_REQUIRED`。用户取消、拒绝、超时或回复无效都不写入决定。等待期间项目变化须重新阅读。已作答的决定和同版已认可的范围直接返回现有结果。协议测试使用模拟客户端，具体宿主的人工交互仍需单独验证。

## 先安装通用入口

使用 Node.js 22.20 或更新版本，在产品项目目录执行以下命令，按提示选择当前 Agent。

```sh
npx skills add Wcof/pm-agent --skill pm-studio
```

`--skill pm-studio` 选择单个前置入口，随包携带安装脚本、宿主说明与任务协议。该命令只安装 Skill，不自动注册 MCP 或 Hook。安装后对 Agent 说“用 PM Studio 初始化这个产品，配置当前宿主，先讨论商城需求”，Agent 必须执行随包安装器。

使用已分发且支持独立安装的版本，可以在产品目录运行以下命令。未发布的本地改动需从本仓安装。

```sh
node .agents/skills/pm-studio/scripts/setup.mjs --root "$PWD" --hosts standalone
```

只使用本地命令行时，单独指定 `--hosts cli`。安装器会安装项目内程序、Skill 和显式检查脚本，不生成宿主配置。用 `--hosts cli --check` 复检。`all` 仍表示七种宿主。

## 指定宿主

需要宿主注册时，将 `standalone` 替换为指定宿主。`all` 配置 Codex、Claude Code、WorkBuddy／CodeBuddy、ZCode、DeepSeek Harness 和 AtomCode；单个或多个宿主用 `--hosts codex` 或 `--hosts claude-code,zcode`。安装器复用或构建项目内程序，保留其他 MCP、Hook 与权限配置，通过真实 stdio 调用后写出 `.pm-studio/setup.json`。可以用 `--source /absolute/PMStudio` 提供本地源码，或用 `--binary /absolute/pm-studio` 提供现有程序；默认首次初始化为持续项目，独立 Demo 用 `--mode demo`。

配置生成后读取 `.pm-studio/START.md` 并完成宿主的项目级信任和重新加载。WorkBuddy 桌面还需导入 `.pm-studio/workbuddy-mcp.json`，或显式指定用户级目录执行注册：

```sh
node .agents/skills/pm-studio/scripts/setup.mjs --root "$PWD" --hosts all --workbuddy-config "$HOME/.workbuddy"
```

只有显式指定该选项才写用户级 MCP 配置，服务名包含项目摘要并绑定当前项目，其他服务原样保留。安装器保留宿主信任设置。具体位置和依据见[宿主说明](.agents/skills/pm-studio/references/hosts.md)。

### DeepSeek Harness

单独安装时用 `node .agents/skills/pm-studio/scripts/setup.mjs --root . --hosts deepseek-harness`。桌面版从回执中的 `desktop_bundle` 安装本地组合包。Web 使用 `dsh web --patch .pm-studio/deepseek.cordis.yml`，命令行使用 `dsh headless --patch .pm-studio/deepseek.headless.cordis.yml`。默认启用随包原生 Hook。旧项目如需从官方桥接切回原生适配，加 `--deepseek-native` 重新安装。加载、模型选择和验收见[接入手册](.agents/skills/pm-studio/references/install.md#deepseek-harness)。

检查当前状态：

```sh
node .agents/skills/pm-studio/scripts/setup.mjs --root "$PWD" --hosts all --check
```

此检查验证配置和直接 MCP 调用；只有宿主内的实际调用才能证明该会话已接入。

AtomCode 单独安装使用 `--hosts atomcode`，读取项目 `.mcp.json` 和共享 Skill；本适配使用显式 CLI 任务检查，不生成原生 Hook。原型统一使用 PM Studio 内置画布，由程序在本机启动。安装探针实际读取 `prototype-plan` 的 `canvas.md`。

已有源码时可从本地路径安装。当前分发与验证状态见 [ROADMAP](ROADMAP.md)。

```sh
npx skills add /absolute/path/to/PMStudio --skill pm-studio
```

以下为固定目标的项目级安装示例，本地源码和 GitHub 来源都可使用这些参数。

```sh
npx skills add Wcof/pm-agent --skill pm-studio --agent codex
npx skills add Wcof/pm-agent --skill pm-studio --agent claude-code
npx skills add Wcof/pm-agent --skill pm-studio --agent codebuddy
npx skills add Wcof/pm-agent --skill pm-studio --agent universal
```

WorkBuddy 桌面的实际项目目录为 `.workbuddy`，与 CodeBuddy CLI 分开；安装器会建立其 Skill 链接、命令和 Hook。使用 DeepSeek 的工具按实际宿主选择目标。`universal` 将文件写入共享的 `.agents/skills/`。其他宿主可原生导入整个 Skill 文件夹，或让 Agent 读取已安装的 `SKILL.md`。

## 打开本地工作台

在宿主会话中处理需求、直接查看文件或使用[内置画布](#画布与宿主升级)时，可以跳过本节。

`pm-studio studio` 需要另行安装 Persons Studio。可用 `PERSONS_STUDIO_DIR` 指向其目录。从本仓库运行 `./target/debug/pm-studio studio /absolute/product` 启动默认的「工作台」首页（消息通知、人的待办、Agent 任务、统计指标、项目概览与插件管理），通过顶部「项目」进入原有项目列表。在已安装新版程序的项目中也可直接执行 `.pm-studio/runtime/bin/pm-studio studio`。旧安装的目录、Skill 和程序摘要仍与安装回执一致时，无需为浏览升级。仅初始化目录或复制 Skill 不会进入项目列表。工作台使用 Node.js 标准库，仅监听本机，按 Ctrl C 停止服务。最近项目路径保存在 `~/.pm-studio/recent.json`，工作台个人数据保存在 `~/.pm-studio/workbench/`，可用 `PM_STUDIO_HOME` 指定单独目录。浏览、普通保存和修订不扫描个人库。明确登记的实时依赖在核对有关结果时按需读取原件。打开画布会运行相应的网页，请选择可信项目。旧项目若把多个文件放在同一原型目录，导出 ZIP 前请核对文件清单。工作台插件协议见 [工作台参考](.agents/skills/pm-studio/references/workbench.md)。DeepSeek Harness 的工作台面板随 Persons Studio 提供。

## 画布与宿主升级

当前安装器要求候选程序至少为 4.2.0，还需通过工具目录和协议探测。更新 Skill 文件后，使用 `--source /absolute/path/to/PMStudio` 从已更新源码重新安装，或用 `--binary /absolute/path/to/pm-studio` 提供新版程序。随后以同一宿主参数运行 `--check`。安装器发现旧程序会明确失败，不将新协议与旧程序混用。普通重跑会复用已有程序，不等于更新源码。安装器从候选程序提取内置画布资源，写入项目的 `.agents/skills/pm-studio/canvas/`。前置包提供操作手册、工作台协议、验收协议、浏览器执行器和设计研究指南。升级时从新版入口执行安装器，避免沿用旧版分发清单。

安装器核对通用 CLI 必需工具、名称唯一性和 MCP 默认列出的 10 个核心工具，再用 `pm_tool_search` 取得完整目录，逐一比对两端工具名。两种模式都要读取方法和参考文档，并检查运行诊断。独立模式探测 `task_list`，指定宿主时另查完整的必需能力和兼容接口。探测失败时保留当前程序、配置和安装回执。探测后的配置写入按文件备份，若在这个阶段中断，核对安装器提示与备份后重试。原有版本 1 的 `canvas.json` 和画布工作区沿用原路径。旧项目首次复核时，如新发现资源，请重新登记并复验。

默认原型目录示例为 `pm/artifacts/prototype`。准备好该目录中的静态 HTML 后运行 `.pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype`。工作台使用 Node.js 标准库。PNG、PDF、PPTX 导出和浏览器验收复用已有 Playwright 与 Chromium。布局、标注和版本记录保存在 `.pm-studio/canvas/`，安装器将其加入项目的 `.gitignore`。详见 [画布手册](.agents/skills/pm-studio/references/canvas.md)。

旧任务与文件保留。旧产物 manifest 可以读取，但不会继续显示检查通过；按新任务协议补齐研究、旅程、business_rules、目标视口和带断言的 verification_cases，复核后重新登记，并生成独立观察日志。旧报告不能改版本或复制 passed。MCP 服务进程和 Skill 缓存可能仍在旧会话中，升级后重新加载宿主会话并核对程序版本及 method_read 返回的版本。未指定适配时，默认仅验收桌面 1920×1080。

## 开始使用与验收

在目标项目的新会话直接说“帮我做一个需求：……”。显式启动则在 Claude Code、CodeBuddy、WorkBuddy 输入 `/PM Studio` 或 `/pm-studio`；Codex 使用 `/skills` 选择 PM Studio 或 `$pm-studio`。其他宿主若拦截 `/PM Studio`，使用技能菜单或“启动 PM Studio”。

先检查 Skill 可见，再检查 MCP 服务与绑定目录，按宿主提示由用户完成信任，最后实际调用 `project_open`、`method_search`、`method_read`，分别测试两种入口与真实 Hook 事件。没有弹窗不等于故障或已授权：本地 stdio MCP 没有 OAuth 登录，Hook 也不保证单独弹窗。完整步骤见 [安装协议](.agents/skills/pm-studio/references/install.md)。本地未推送的修复需要从本地源码安装，不能通过重复安装 GitHub 旧版本获得。

Skill 本身是轻量指引。Agent 发现程序缺失时，按 [随包安装协议](.agents/skills/pm-studio/references/install.md) 复用源码、构建项目内程序或报告具体缺口。Skills CLI 的 Node 需求以其当前 `engines` 为准，PM Studio 程序构建需要 Rust 1.89 或更新版本。

## 构建

使用 Rust 1.89 或更新版本，在仓库根执行。

```sh
git clone https://github.com/Wcof/pm-agent.git
cd PMStudio
cargo build --locked --release
./target/release/pm-studio --version
```

程序位于 `target/release/pm-studio`。方法和参考内容已打包，可将程序放入用户指定目录。路径包含空格时使用引号。

重复开发与验证复用仓库同一份 `target/` 和增量缓存，仅在源码变化时增量构建，不新建多个 target 或反复复制新包。更新项目内已安装程序时，直接替换正在使用的 `.pm-studio/runtime/bin/pm-studio`。

## 初始化产品项目

将下面命令的根路径替换为实际产品项目。运行前确认该目录是本次工作区。

```sh
/path/to/pm-studio --root /path/to/product call project_open --input '{"initialize":{"schema_version":1,"id":"shop","name":"商城","mode":"demo","data_root":"pm","personal_roots":[]}}'
```

已有项目用 `project_open --input '{}'` 打开。`mode` 可选 `demo` 或 `project`，`data_root` 是项目内普通相对目录。`personal_roots` 省略或留空。旧调用方若传目录，只能与本机已有授权一致，共享配置仍为空。个人库无需安装，选择接入时参阅[个人参考与换机](.agents/skills/pm-studio/references/ingest.md#local-memory)。

为独立 Demo 创建单独目录。对已有产品继续迭代时，绑定原产品目录。V1 材料先通过 `import_discover --input '{}'` 发现配置和文件。双规则文件或 setup 凭据冲突时，核对返回内容后指定 `rules_file` 或 `artifact_root`。按返回的 `import_batches` 调用 `import_prepare` 生成完整预览，再用 `changes_apply` 提交。导入目标 `data_root` 与 V1 原目录分别保存。

发现与导入时保留语言和未知业务字段，省略旧规则与安装记录中的个人库路径。原件留在原地。历史产物保留为来源，随后按本次任务重新登记与检查。

## 接入宿主

[通用前置 Skill](.agents/skills/pm-studio/SKILL.md) 是自然语言使用入口。安装后按需读取 [任务推进协议](.agents/skills/pm-studio/references/workflow.md)，有命令执行能力的宿主可以直接使用 CLI。

需要 MCP 时，[适配目录](adapters/README.md) 提供 Codex 和 Claude Code 配置模板。替换程序及项目绝对路径后，合入目标项目已有配置。其他宿主使用其官方支持的 stdio 配置，启动同一程序和 `--root PRODUCT_PATH serve` 参数。

Codex 使用项目 `.codex/config.toml` 中的 `mcp_servers.pm-studio`。Claude Code 使用项目 `.mcp.json` 中的 `mcpServers.pm-studio`。宿主需要完成自身的项目信任、MCP 工具授权和模型认证。配置加载后先调用 `method_search`、`method_read` 和 `project_open` 核对连接。

## CLI 调用

```sh
/path/to/pm-studio tools
/path/to/pm-studio --root /path/to/product call method_search --input '{"query":"商城需求","limit":5}'
/path/to/pm-studio --root /path/to/product call method_read --input '{"id":"knowledge-expansion"}'
/path/to/pm-studio --root /path/to/product call task_list --input '{}'
```

写接口使用唯一 `operation_id`、当前项目 `expected_revision` 和类型化 `input`。任务检查点同时提交 `task_revision`。变更预览、来源和证据都需按对应工具 schema 提供。工具结果返回稳定回执后，通过读取接口取得最新状态。

## 数据与恢复

`.pm-studio/project.json` 是配置发现位置，业务文件默认保存在 `pm/`。项目文件可用普通编辑器维护，外部修改进入内容修订。并发写入检测修订冲突，只读浏览发现未完成事务时提示先恢复，下一次受控写入会检查并恢复未完成事务。恢复遇到外部修改返回具体冲突，需要保留双方内容并核对。

### 接管已有文件与找回项目

- **先做了原型，后来才初始化。** 核对原型与进度记录的真实位置，同一个会话可能修改多个目录。初始化只建立项目结构。用 [存量接管](.agents/skills/pm-studio/references/reverse.md) 关联来源，按需收编 HTML 和必要资源，核对原件与受管副本。单文件超过 4 MiB 或序列化变更集超过 8 MiB 时，收编会拒绝。原始文件需单独备份，保留原件后再处理编辑版本。根据可核实材料补记需求、决定和待确认事项。仅存在于旧对话里的理由不能从成品推断为已确认。
- **列表中找不到项目。** 先找旧目录和配置，指定实际目录只读调用 `project_open`。若原目录已移动，核对名称、业务原稿与任务再接续。先查原件和备份，避免在空目录按同名项目初始化后误认成恢复。
- **需要防止误删。** 可在本机启用项目资产保护。先预览项目范围，并点名未收编的原件及依赖。恢复后核对 `revision`，抽查原型、决定、任务与验证状态。若要防整盘损坏，另备一份在独立介质上。

### 启用本机项目资产保护

已安装的项目也可在 Persons Studio 的项目「概览」打开「项目保护」，预览并启用保护。在「我的项目」打开「找回项目」，选择版本、核验并确认恢复到新目录。未初始化目录的原件保护、重新关联与永久清除使用下方本机入口。

使用项目外的受信 `pm-studio` 程序，由用户在终端检查和确认范围。以下示例假定 `demo.html` 和 `ROADMAP.md` 位于项目根，`pm-studio` 已在 `PATH` 中。

```sh
printf '%s\n' '{"action":"preview","files":["demo.html","ROADMAP.md"]}' | pm-studio --root /absolute/project protect --input -
printf '%s\n' '{"action":"enable","files":["demo.html","ROADMAP.md"],"product":"巡检"}' | pm-studio --root /absolute/project protect --input -
printf '%s\n' '{"action":"status"}' | pm-studio --root /absolute/project protect --input -
```

- 未初始化的目录只保存点名原件。初始化后，重新预览并明确启用，才纳入业务目录、任务和配置。各版本保存在项目外的 `PM_STUDIO_HOME/protection/`。成功提交业务写入或画布原稿编辑后会尝试保存。直接用外部编辑器改稿后，可显式执行 `save`。`pause` 暂停保存并保留历史。`status` 会核对当前文件，普通项目打开只显示上次保存摘要。
- 原目录失联时，在任意现存目录运行 `protect --input -`，传 `{"action":"list","query":"巡检"}` 找到 `archive`。传 `{"action":"history","archive":"ARCHIVE"}` 查看版本。用 `{"action":"verify","archive":"ARCHIVE","version":"VERSION"}` 核对所选版本，再传 `{"action":"restore","archive":"ARCHIVE","version":"VERSION","destination":"/absolute/new-project"}` 恢复到尚不存在的目录。移动原目录后可选用 `relink`，显式提交 `archive` 和当前版本，程序核对新位置与版本内容后才重新关联。
- 本机授权、运行环境和私有评审回执需按需重新接入。已保存的业务证据随版本恢复，实时来源和当前签收仍按各自规则复核。暂停、失联、重建索引和从最近项目移除都保留历史。永久清除须另行预览并明确确认。

实现范围与验收见[项目资产保护方案](docs/pm-agent-unified-memory-recovery-plan.md)及[验收记录](docs/pm-agent-unified-memory-recovery-acceptance.md)。

### 项目文件与版本管理

安装器在现有 `.gitignore` 末尾补齐本地规则，保留已有条目。重新运行安装命令可补齐旧项目的规则。已被 Git 跟踪的文件不会自动移出索引。

- 经核对可共享的内容包括实际 `data_root`（默认 `pm/`）内的业务材料和证据、`.pm-studio/project.json` 和 `.pm-studio/runs/`。先在原机通过 `memory-local --input -` 传 `{"action":"preview"}` 检查旧配置、引用与导出计划。历史和私人内容仍须人工检查。锁、私有回执、授权和待恢复事务不随项目交接。
- 默认仅保留在本机的内容包括程序及安装回执、DeepSeek Harness 绑定本机目录的两份启动配置、画布状态、文档历史与批注、变更篮、派单与交接单、写锁、预览和事务恢复日志。跨机器继续编辑前，另行备份需要保留的本地记录。不要直接清空 `.pm-studio/`。

用户分别备份项目和私人资料。跨库经验导出的待执行计划与迁移备份只保存在本机 `PM_STUDIO_HOME/memory/`。目标提交后项目保存最小回执。原目标、权限和版本仍可核实时，用相同经验 ID 重试。授权变化或旧计划须先在原机核对，不能直接重放。
