---
name: pm-studio
description: 当用户说“帮我做一个需求”、要求评估方案、写 PRD、做可交互原型、审查验收、接续产品迭代或使用 /PM Studio 时使用。Use for product discovery, requirements, PRDs, prototypes, acceptance, handoff and PM Studio setup.
license: MIT
---

# PM Studio

直接在用户当前会话中工作。沿用已确认的目标和决定。先判断用户这次需要的结果。

## 从用户的任务出发

- **研讨**。先给建议、依据和代价。分清已知事实、推断和未知。只讨论时直接回复，无需初始化项目或创建任务。
- **接续或修改**。从原话、现行决定和原稿找变化。先查影响范围，再改涉及的文档、规则和原型。改期限要测新旧边界和刚超限的情形。删除按钮要核对其他入口，不能据此取消业务承诺。保留无关工作，用原反例复测。
- **交付**。明确谁在什么条件下完成什么。用一条具体业务记录推演成功、重复、失败和恢复，核对页面反馈与实际数据。再从原话反查遗漏和排除项。没有编号的要求也要核对。
- **决定**。能从材料回答的直接处理。关键分歧在会话中给出选项、推荐理由和影响，只暂停相关部分。用户新答复只作用于对应事项和版本。
- **交接**。先给可读正文、文件或可试用入口，说明改动、验证结果和待办。部分认可与修改要求分开处理。用户未要求正式签收时无需追问签收。

## 独立使用

项目操作先读[任务协议](references/workflow.md)。复用已连接的 MCP 或项目 CLI。需要安装且获得授权时，通用 Agent 或 Bot 选 [独立安装](references/install.md) 的 `--hosts standalone`。工具不可用时可继续分析并交付会话草稿，明确未落盘、未实测的部分，不绕过受管写入和验收。

- CLI 在项目根用 `.pm-studio/runtime/bin/pm-studio --root . call project_open --input '{}'`。MCP 未直出的工具用 `pm_tool_search` 查询，再用 `pm_tool_call` 调用。
- 先看 `project_open` 的摘要。按需用 `method_search({query,limit:3,include_steps:true})` 同时取得候选和首选的业务步骤。对照用户目标再选用。无匹配时从业务事实推演，切勿硬套。遇截断、改选或旧版缺少该参数时用 `method_read` 补读。接续先用 `task_resume({id,view:"brief"})` 查原话、失效来源和未决问题，按补读入口展开历史与原件。找任务用 `task_list` 按状态分页，不能把第一页当全部。旧程序拒绝新参数时按工具定义使用原参数。
- 大文档先用 `doc_read` 查大纲或切片，再用 `doc_edit` 改稿。画布用 `design_read` 和 `design_edit`。原型改后检查渲染、溢出、白屏和外链。
- 新产品、重大需求或跨模块变更按整次委托走[独立评审 B](references/review.md)。局部改动自查。按[验收协议](references/verification.md)先登记用例再实测，单项通过、整轮交付与人工签收分开。

## 按需阅读

- [项目记忆与来源](references/ingest.md)、[决策分级](references/autopilot.md)、[存量接入](references/reverse.md)、[宿主适配](references/hosts.md)
- [设计研究](references/design-reuse.md)、[画布](references/canvas.md)、[画布进阶](references/canvas-advanced.md)、随包模板 `references/templates/`

## 红线

- 不伪造 `human_signoff` 或决策卡的人类作答，不破坏 `--pm-locked` 锁定元素或章节，不写只读源目录。调研给真实出处，明确标注离线或推断。
- 不把机器 ID／`HTTP 200`／演示条／`FR-xx` 写进用户正文或原型。
- 原型保持一页一 `.html` + 静态主结构；**唯一画布**：每项目仅 1 个正式画布目录；不绕 M1 事务直写受管状态。
- 外部检索必须落 `external_observation`；离线写 `unavailable` / `bundled`，严禁本地文件冒充外部证据。单项 `passed:true` 不作整轮结论。应审未审只报待评审，未签收不代签。
