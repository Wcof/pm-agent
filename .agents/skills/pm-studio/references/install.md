# 安装与接入

安装或复检回执的 `capabilities` 区分浏览器文件发现、宿主外部评审配置和实际运行。按 `recovery` 处理缺项。项目自带命令不能授予信任。原生发现、会话调用与工作台分别核实。

先核对已有程序、项目和宿主工具。安装与产品工作可在同一请求中推进，复用用户已有授权。

## 独立 Agent 和 Bot

独立安装按项目、知识、任务、文档、原型和验收等通用能力核对 CLI 与 MCP 目录。两端目录须一致，工作台扩展无需存在。指定宿主的原有兼容性检查另行保留。

只讨论需求、评估方案或起草会话内文案时，直接使用 Skill。需要读取或更新受管项目时，先复用已连接的 MCP 或已有 CLI。没有程序且用户授权初始化时，从 Skill 所在目录运行安装器。

```sh
node scripts/setup.mjs --root /absolute/product --hosts standalone
node scripts/setup.mjs --root /absolute/product --hosts standalone --check
```

独立模式单独选择。它安装共享 Skill、项目内程序、显式检查脚本和项目资料，维护本地文件忽略项。它不修改 `AGENTS.md`、宿主设置、MCP 注册或原生 Hook。已有宿主配置仍保留。安装回执的 `hosts` 为空，`standalone` 给出可直接执行的程序、参数和 Skill 路径。探测成功不代表任何宿主已加载。

让 Agent 读取项目的 `.agents/skills/pm-studio/SKILL.md`。Bot 进程用参数数组启动程序，通过标准输入传 JSON，核对退出码和项目编号。持续会话可用同一程序的 `--root /absolute/product serve` 启动 stdio MCP。接续时按项目和任务编号读取现状。未接原生 Hook 时按下文执行显式检查。

<a id="bot-setup"></a>

### 仅提供基础创建的通用 Bot（如 Alma）

如果客户端新建机器人时只填名称、头像和职责，应在创建后编辑该 Bot 的 `SOUL.md` 或系统提示词，固定三条约束：

1. **目录绑定**：纯需求研讨不创建文件；涉及落盘时必须先确认目标产品目录 `<TARGET_DIR>`（绝对路径），严禁把项目文件写入客户端默认目录。
2. **按目标目录独立初始化**：若 `<TARGET_DIR>/.pm-studio/runtime/bin/pm-studio` 不存在，获用户确认后执行 `node "<skill_dir>/scripts/setup.mjs" --root "<TARGET_DIR>" --hosts standalone`（本地未推送开发版须显式附 `--binary` 或 `--source` 指向本地仓库，避免拉取 GitHub 旧版）。
3. **受管调用与显式收尾**：所有受管读写经 `"<TARGET_DIR>/.pm-studio/runtime/bin/pm-studio" --root "<TARGET_DIR>" call <tool> --input '<json>'` 执行；无原生 Stop Hook 时，正式长程任务完成前执行 `hook.mjs --host cli --task <task-id>` 核验。

## 配置指定宿主

`npx skills add` 只分发 Skill 文件。需要接入指定宿主时显式选用对应适配，以下示例使用 Codex。

```sh
node "/absolute/skill/pm-studio/scripts/setup.mjs" --root "/absolute/product" --hosts codex
```

只使用本地命令行时，单独指定 `--hosts cli`。安装器会安装项目内程序、Skill 和显式检查脚本，不生成宿主配置。用 `--hosts cli --check` 复检。`all` 仍表示七种宿主。

`--hosts` 支持 `codex`、`claude-code`、`codebuddy`、`workbuddy`、`zcode`、`deepseek-harness`、`atomcode`，可用逗号组合。`all` 生成七种宿主的项目配置。AtomCode 仅生成项目 MCP 与共享 Skill，任务完成前使用显式 CLI 检查；不配置未经验证的原生 Hook。WorkBuddy 桌面与 CodeBuddy CLI 使用不同目录，不能互作别名。未指定宿主时明确报错。

安装器获取官方源码并使用 Cargo 构建项目内程序，也可用 `--source "/absolute/PMStudio"` 指定本地源码，或用 `--binary "/absolute/pm-studio"` 复制已验证程序。首次构建需要 Git 和 Rust 1.89+；已安装程序可直接复用。Node 使用安装 Skill 时的现有环境，无额外 npm 依赖。

安装器要求候选程序至少为 4.2.0。指定宿主时先核对 CLI 必需工具、名称唯一性和 MCP 默认列出的 10 个核心工具，通过 `pm_tool_search` 比对完整目录，再验证实际调用。探测通过后才替换项目内程序。安装器从程序提取画布资源，前置包提供操作手册、工作台协议、业务验收协议、浏览器执行器、设计研究与资产复用指南。

安装探针核对两端目录、项目、方法、运行诊断和原型参考。独立模式实测任务查询，不调用工作台服务。配置指定宿主时另查既有兼容接口。支持旧版核心工具列表，安装回执的 `verification.method_steps` 标记是否实际读到业务步骤。[内置画布](canvas.md) 使用 Node.js 标准库。浏览器执行器按实际环境复用 Playwright 和浏览器。旧报告保留，按[验证协议](verification.md)重新验收。

安装过程会初始化未初始化的项目（默认 `project` 模式、目录名作为项目名、数据目录 `pm`；独立 Demo 指定 `--mode demo`），合并 MCP 和 Hook 配置，并通过实际 stdio 握手和上述探测验证程序。已有项目配置沿用。其他服务器、Hook 和权限设置保留；同名冲突、无效 JSON 或指向其他位置的符号链接明确拒绝。被修改配置的原文备份位于 `.pm-studio/runtime/backups/`。

结果写入 `.pm-studio/setup.json`，操作提示保存到 `.pm-studio/START.md` 并显示在终端。`configuration: written` 只表示文件生成；`registration` 区分项目配置、用户级登记、待导入和待加载 overlay；`session: not_verified` 和 `activation_ready: false` 表示尚无宿主会话验收。`--check` 退出 0 只表示本地核验通过，不检测或批准宿主信任。安装器不修改任何信任记录。

WorkBuddy 桌面的自定义 MCP 管理读取用户目录的 `mcp.json`。默认只生成项目内 `.pm-studio/workbuddy-mcp.json` 供导入；已获用户授权时，可显式指定真实用户配置目录：

```sh
node "/absolute/skill/pm-studio/scripts/setup.mjs" --root "/absolute/product" --hosts workbuddy --workbuddy-config "/absolute/user/.workbuddy"
```

该选项仅合并命名为 `pm-studio-<项目路径摘要>` 的服务，保留其他服务，原文备份仍在产品项目内。后续重装保留登记位置，但没有显式选项时不改写用户级注册；`--check` 会沿回执核对此位置。JSON 排版与字段顺序变化不影响该注册核验。服务绑定该项目，不可在其他产品会话中误用。桌面可能缓存列表；在 MCP 编辑器重新保存配置或重启宿主后审核新增服务。不要修改 `mcp-approvals.json` 来消除提示。

<a id="deepseek-harness"></a>

### DeepSeek Harness

在项目根目录运行 `node .agents/skills/pm-studio/scripts/setup.mjs --root . --hosts deepseek-harness`。新项目默认使用随包的原生 Hook。按实际入口选一种方式加载。

- **桌面版**　从安装回执复制 `desktop_bundle` 的绝对路径，在 Harness 的「插件」里选择「安装第三方插件」，输入该本地目录并启用组合包（项目下的 `.pm-studio/runtime/deepseek-desktop`）。核对包名、项目目录和程序路径后再信任。组合包会向 MCP 管理器注册项目服务。已有手动登记的同名服务时，先核对归属并消除重复登记。项目迁移或升级后重新运行安装器，刷新插件并在对应目录新建会话。
- **Web**　在项目根目录运行 `dsh web --patch .pm-studio/deepseek.cordis.yml`。该配置通过 `mcp-manager` 加载服务。
- **命令行**　在项目根目录运行 `dsh headless --patch .pm-studio/deepseek.headless.cordis.yml --json "请调用本项目的 project_open 读取项目状态"`。该配置直接挂载 MCP 客户端。模型由宿主选择。遇到 `MISSING_CREDENTIAL` 时核对当前 profile 的提供方、模型和登录方式，桌面与命令行可能使用不同的默认模型。

在新会话中确认工具名包含回执里的 `server_name`，核对 `project_open` 返回的项目。原生适配器在主会话收到用户输入时建立任务基线，停止时将未完成反馈送入同一轮的下一步。它按当前本机工作目录限制项目工具和 Hook，跳过其他项目、嵌套的独立 PM 项目及远程工作目录。同一项目内切换子目录仍会检查本轮任务。切换项目、会话或轮次后，过期的检查结果会被丢弃。仅在 MCP 管理中手动添加服务时，完成前执行下方显式检查。

已安装官方 `@deepseek-ai/dsh-hooks-claude-code` 的 Web 或命令行环境可用 `--deepseek-hooks` 选择兼容桥接。重装和 `--check` 沿用回执中的选择。切回原生适配时，重跑安装命令并加 `--deepseek-native`，随后重新加载配置。桌面组合包始终使用原生适配。每个项目在同一宿主中只加载一份 Hook。

### 诊断与任务检查

诊断命令只核验，不补写缺失配置；还调用可用的 `codex mcp get`、`claude mcp get`，报告原生发现状态。其他宿主需界面核验，不能从配置推断已授权：

```sh
node "/absolute/skill/pm-studio/scripts/setup.mjs" --root "/absolute/product" --hosts all --check
```

原生 Hook 记录本轮开始时的任务状态，在结束时检查本轮新增或变化的任务，以及完成记录的输入、产物和证据是否失效。等待用户、等待能力、失败和取消状态不会伪装成完成；无关旧任务不会阻止普通问答。相同失败最多要求继续 3 次，随后保留未完成状态和诊断，避免 DeepSeek 桥接层无限继续。Hook 不替代任务 API 的完成门禁，也不等同于尚在迁移中的 V1 原型检查器。

旧完成任务缺少产物登记时，错误保留在该任务的基线中，不中断其他任务检查；该任务本轮发生变化或显式检查时仍失败。`pm-studio --root /absolute/product diagnostics` 只读汇总实际调用与 Hook，安装输出的 `runtime_observation` 为当时快照。日志位于 `.pm-studio/runtime/observability/`，最多 3 份、每份 2 MiB，记录元数据和摘要，不收集正文或凭据、不远传。`setup_probe`、`usage`、`hook_check`、`verification` 分开；宿主／会话为声明信息，`block_requested` 不证明实际续跑。日志失败提示 `PM_STUDIO_OBSERVATION_FAILED`，不改写已成功的业务提交。

宿主还未加载原生 Hook 时，对当前任务执行显式检查：

```sh
node "/absolute/product/.pm-studio/runtime/hook.mjs" --root "/absolute/product" --binary "/absolute/product/.pm-studio/runtime/bin/pm-studio" --host cli --task task-id
```

退出码 0 且 `passed: true` 才表示任务已完成并且当前证据通过。没有真实业务任务时，不创建假任务来证明安装成功。

## 配置宿主后的两种入口与重装验收

自然语言入口：在产品目录打开新会话，直接说“帮我做一个需求：……”。宿主必须发现 `pm-studio` Skill，且允许模型调用；安装器向已有 `AGENTS.md` 追加路由，不覆盖原规则。Skill 的描述包含中文触发语，Codex 元数据允许隐式调用。模型选择本身仍需真实会话验证，不能靠匹配文案就宣布成功。

显式入口：Claude Code、CodeBuddy、WorkBuddy 用 `/pm-studio`；安装器提供 `/PM` 命令，让 `/PM Studio` 进入同一流程。Codex 用 `/skills` 选择显示名 PM Studio，或 `$pm-studio`。不支持自定义斜杠命令的宿主，只有把 `/PM Studio` 当文本送达模型时才走项目路由；否则使用技能菜单或“启动 PM Studio”。两种入口共用同一工作流和权限要求。

1. 核对安装来源。尚未发布的源码修改需要从本地源码安装；再次从 GitHub 安装不会获得未推送修复。
2. 在目标目录安装 Skill 并运行本脚本，阅读终端与 `START.md` 的宿主动作。WorkBuddy 显式登记或导入；DeepSeek 显式加载配置。
3. 在宿主打开目标目录的新会话，检查技能菜单与 MCP 列表。由用户确认宿主要求的项目、服务或 Hook 信任；本地 stdio 服务没有 OAuth 登录流程，Hook 也不保证单独弹窗。
4. 会话实际调用 `project_open` 确认绑定目录，再调用 `method_search`、`method_read`。安装器自带探针与这个检查分开记录。
5. 分别发送自然语言需求和显式入口，确认读取本 Skill、内部知识和任务协议。缺少真实模型调用时标为未验证。
6. 用真实产品会话验证 `UserPromptSubmit`、`Stop`；未完成任务应要求继续，等待输入允许返回。缺少原生 Hook 时必须执行显式 CLI 检查，不宣称原生 Hook 已工作。

## 复用可用入口

若宿主已暴露 PM Studio 工具，先调用 `project_open` 核对项目。MCP 服务由启动参数绑定目录，需要匹配本次产品目录。

若有命令工具，先检查 `pm-studio --version` 和 `pm-studio tools`。也检查用户提供的程序绝对路径、项目中记录的安装位置及已有源码的 `target/release/pm-studio`。Windows 程序名为 `pm-studio.exe`。

发现可用程序后用绝对路径调用，CLI 的每次操作都显式传入产品目录。MCP 和 CLI 共用当前程序的参数 schema，可直接使用其中可用的一条路径。

## 手动准备程序

无法运行安装器而需要手动准备时，源码构建需要 Git 和 Rust 1.89 或更新版本。优先使用用户提供的本地 PM Studio 源码，检查 `Cargo.toml` 的包名为 `pm-studio`，并存在 `Cargo.lock`、`build.rs`、`src/` 与 `methods/`。

需要取得源码时，从官方仓库克隆到本次产品的工具目录。以下路径需要替换为实际绝对路径，并遵循当前 shell 的引用方式。

```sh
git clone https://github.com/Wcof/pm-agent.git "/absolute/product/.pm-studio/runtime/source"
git -C "/absolute/product/.pm-studio/runtime/source" rev-parse HEAD
cargo install --path "/absolute/product/.pm-studio/runtime/source" --locked --root "/absolute/product/.pm-studio/runtime"
"/absolute/product/.pm-studio/runtime/bin/pm-studio" --version
"/absolute/product/.pm-studio/runtime/bin/pm-studio" tools
```

安装前核对实际源码和构建条件，记录来源、修订、程序路径与版本。已有源码目录先核对来源及工作区状态。用户提供了特定修订或本地工作副本时沿用该版本。目标已安装时先复用，并按用户要求处理升级。

如果取得的源码缺少 Rust 包或方法目录，明确报告源码与当前入口不匹配，请用户提供包含实现的工作副本或可用修订。缺少 Rust、网络或执行权限时说明具体缺口，按宿主规则取得所需条件后继续。

## 打开或初始化产品

先用读取操作检查已有项目。

```sh
"/absolute/path/to/pm-studio" --root "/absolute/product" call project_open --input '{}'
```

若用户要继续旧项目而原路径失联，先核实原目录或已保存的副本。同名空项目不能恢复原有数据。确定首次初始化后，根据用户目标准备 JSON 输入。已有原型和进度记录按[存量接管](reverse.md)核对实际位置，初始化不会自动收编文件或提取历史对话。

```json
{
  "initialize": {
    "schema_version": 1,
    "id": "shop",
    "name": "商城",
    "mode": "demo",
    "data_root": "pm",
    "personal_roots": []
  }
}
```

将输入写入本次项目的临时请求文件，例如 `.tmp/pm-studio/init.json`，再调用。`@` 与文件路径组成同一个参数，适合复杂 JSON 和不同 shell。

```sh
"/absolute/path/to/pm-studio" --root "/absolute/product" call project_open --input "@/absolute/product/.tmp/pm-studio/init.json"
```

MCP 直接将同一 JSON 对象作为 `project_open` 的参数。`mode` 为 `demo` 或 `project`，`data_root` 是项目内相对目录。`personal_roots` 留空或省略，配置保存于 `.pm-studio/project.json`。个人资料的目录与权限只由用户在项目外的本机环境管理，详见[个人参考与换机](ingest.md#local-memory)。

初始化后读取 `task_list`，通过 `context_search` 检索内部知识，再调用 `method_search` 和 `method_read`。使用安装后的 [任务协议](workflow.md) 推进工作。

```sh
"/absolute/path/to/pm-studio" --root "/absolute/product" call task_list --input '{}'
"/absolute/path/to/pm-studio" --root "/absolute/product" call method_search --input '{"query":"商城需求","limit":5}'
"/absolute/path/to/pm-studio" --root "/absolute/product" call method_read --input '{"id":"knowledge-expansion"}'
```

命令退出码、stdout JSON 和 stderr 错误共同决定执行结果。状态写入后重新读取项目修订。初始化失败、知识读取失败或 MCP 绑定其他项目时先处理具体原因。

## 选择 MCP 或 CLI

CLI 可直接完成全部业务调用。宿主支持 stdio MCP 且需要接入时，以程序绝对路径作为 `command`，参数数组为 `['--root', '/absolute/product', 'serve']`。宿主负责启动、停止和重新加载服务，stdout 用于 MCP 协议。

配置格式按 [宿主说明](hosts.md) 和当前宿主官方文档核对。合入用户授权范围内的配置后，实际调用 `project_open`、`method_search` 与 `method_read` 验证。

## 跨会话接续

在用户选择的项目说明或已有运行记录中保存程序位置和产品根路径，供后续会话发现。通过 `project_open` 和 `task_list` 了解项目后对未完成任务调用 `task_resume`，重新核对来源摘要。已完成任务的新需求通过 `TaskContract.parent_id` 建立后续任务。

旧 PMSkill 材料通过 `import_discover` 与 `import_prepare` 预览导入。具体写入、产物和验证规则见 [任务协议](workflow.md)。
