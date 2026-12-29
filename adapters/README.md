# PM Studio 宿主适配

本目录保存宿主的项目级配置示例。通用前置 [pm-studio Skill](../.agents/skills/pm-studio/SKILL.md) 携带安装、宿主选择和任务协议，可通过 Skills CLI 选择安装。当前 Agent 按实际可见能力使用 CLI 或 stdio MCP，方法正文和参考材料随程序打包。

首次接入使用随 Skill 分发的 [安装器](../.agents/skills/pm-studio/scripts/setup.mjs)，以 `--hosts` 选择 Codex、Claude Code、CodeBuddy、WorkBuddy、ZCode、DeepSeek Harness 或 AtomCode。安装器生成对应配置，执行真实 MCP 探测并保存回执。WorkBuddy 桌面另需导入或显式指定用户级注册目录。DeepSeek Harness 按入口加载项目配置，默认使用随包的原生 Hook。下列模板仅供手动接入参考；宿主信任和会话重新加载仍按回执完成。

- [安装后的任务协议](../.agents/skills/pm-studio/references/workflow.md) 描述自然语言任务、知识、产物和接续流程，所有宿主共用这一内容源。
- [宿主接入说明](../.agents/skills/pm-studio/references/hosts.md) 覆盖 Codex、Claude Code、WorkBuddy、DeepSeek 宿主及其他 Agent 的能力选择。
- [Codex 独立会话评审](codex/README.md) 说明已授权宿主怎样将独立会话接入现有受限启动器。
- [Codex 配置示例](codex/config.example.toml) 放入用户选择项目的 `.codex/config.toml`，替换程序和项目绝对路径。
- [Claude Code 配置示例](claude-code/mcp.example.json) 合入用户选择项目的 `.mcp.json`。
- [DeepSeek Harness 安装与验收](../.agents/skills/pm-studio/references/install.md#deepseek-harness) 说明桌面本地组合包、Web 和 headless 的 MCP 与 Hook 加载方式。
- [原生适配器](../.agents/skills/pm-studio/scripts/deepseek-harness.mjs) 将主会话的开始和停止事件交给项目 Hook。工作台面板由 Persons Studio 提供。

宿主原生发现 Skill 时按其加载机制使用。需要显式指引时，让 Agent 读取已安装的 `SKILL.md`，或在已有项目说明中记录入口路径。宿主凭据和工具授权由宿主配置管理。
