---
doc_type: feature-list
doc_id: feature-list
template: feature-list
---
# 用户故事与功能清单

节点可写 `node:checkout:B`，规则可独立于页面。用稳定 ID 标明本期、提议、延期、替代或取消。删除、移出本期和合并应有明确选择该处置的人工决定，并处理失效依赖。选项直接说明对象和处置，如「删除 F01」「F02 延期到二期」。只删按钮或撤销延期不等于取消功能。

> 单一真源：Scrum 用户故事与多端功能清单同存这一份文档，不另建第二份清单。多端/中大型需求优先维护本文件。

## 用户故事

| 故事 ID | 角色 | 用户故事 | 验收标准（AC） | 优先级 | 状态 |
| --- | --- | --- | --- | --- | --- |
| US01 | 调度员 | 作为调度员，我希望快速创建并派发作业看护任务，以便现场人员按时接单执行 | 1. 选票与等待点后可提交 2. 现场端实时收到任务 | P0 | 进行中 |

## 功能清单

| ID | 端 | 模块 | 功能 / 子功能 | 一句话说明 | 优先级 | 关联 | 状态 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F01 | Web | 作业看护 | 创建作业看护任务 | 选择票与等待点后提交 | P0 | story:US01; board:create.html; rules:R01,R02; prd:#sec-create | 待开始 |
| F01.1 | Web | 作业看护/创建 | 等待点选择 | 在地图上选择等待点 | P1 | story:US01; board:create.html | 待开始 |
| F02 | H5 | 现场接单 | 现场接单与打卡 | 现场人员接单并提交回执 | P0 | story:US01; board:h5-checkin.html; prev:Web:F01 | 待开始 |

<!-- 填写说明（仅供 AI 阅读，不会显示在界面）：
- 端标准值：Web / H5 / 小程序 / App / 客户端 / 通用；层级用 F01、F01.1，不合并单元格。
- 关联微语法分号分隔：story:US01; board:create.html; rules:R01,R02; prd:#sec-create; prev:Web:F01; next:H5:F08
- story / board / rules / prd / prev / next 均可选；改完清单请运行 doc_read(mode:"slice", story_id/feature_id) 核对是否漏记规则。 -->
