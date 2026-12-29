# workspace-setup

为独立 Agent 或 Bot 接入项目。

## 适用与输入

先识别本次任务是否需要持久化，再核对宿主可用工具、用户授权和目标目录。

## 业务步骤

1. 仅研讨或在会话中起草时，直接处理。需要项目文件时，先用已有 CLI 或 MCP 调 project_open 核对根目录与配置。绑定不符时停止该项目写入。
2. 首次初始化需有明确授权。从通用 Skill 目录运行 node scripts/setup.mjs --root /absolute/product --hosts standalone。使用项目内程序和共享 Skill。只有指定宿主需要时才配置宿主适配。
3. 持续项目沿用原稿和历史，Demo 单独建目录。确需迁移时用 v1_import 的 discover 盘点，再预览导入映射，确认后提交。个人资料仅依本机授权按需检索，旧路径不能授予访问权。
4. 回读项目编号、模式、数据目录和修订，确认与本次委托相符。分清本地协议探测与宿主会话实测。

## 参考材料

需要具体公式、字段或示例时，使用 method_read 的 reference 参数读取下列材料。参考原文中的 V1 调度、固定交付集合和路径约定属于历史版本。按当前委托和随包任务协议执行。

- `v1-source.md`。V1 业务原文与历史流程。当前执行协议在 method.md 中。
- `setup-walkthrough.md`。业务结构、字段或示例参考 setup-walkthrough

## 结果与持续更新

短任务直接交付。使用任务账本时保存实际结果、引用和阻塞项。新会话先复核当前版本。

## 来源

升级自 `V1:skills/setup/pm-setup/SKILL.md@4e87e95`。本目录保留原始参考供业务核对，方法通过 MCP 按需读取。
