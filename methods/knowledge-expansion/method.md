# knowledge-expansion

重构内求、外求与综合。

## 适用与输入

从用户原话、现有资料和已确认的决定开始。短咨询可直接回答。使用项目记录时保留来源编号和版本。

## 业务步骤

1. 围绕用户所述领域展开成熟产品结构。商城覆盖买家、商家、运营、商品、SKU、库存、购物车、订单、支付、履约、售后。
2. 逐步说明实体关系和关键不变量，例如库存扣减时机、订单金额组成、支付幂等、退款与退货的状态区别。
3. 给出主流程和异常，包括支付失败、库存竞争、取消、部分发货、部分退款、超时和重复操作。
4. 按一页 Demo 或已有产品改造收敛，比较成熟方案的适用条件、收益和代价。推断以 model_inference 保存。
5. model_first 先展开再研究相似产品，search_first 先研究再补齐模型；两者都要检查成熟产品的任务结构与方案取舍，不能只在涉及时效事实时联网。读取 market-research，实际打开一手材料。
6. 综合结果写 Assessment，包括结构化 research、问题、领域模型、方案、推荐、冲突和限制。把观察与模型推断分开，说明研究具体改变了哪个决定。已有研究可复用，离线／局部修改按任务协议引用真实范围依据。

## 参考材料

需要具体公式、字段或示例时，使用 method_read 的 reference 参数读取下列材料。参考原文中的 V1 调度、固定交付集合和路径约定属于历史版本。按当前委托和随包任务协议执行。

- `v1-source.md`。V1 业务原文与历史流程。当前执行协议在 method.md 中。
- `decision-deps-tree.md`。业务结构、字段或示例参考 decision-deps-tree
- `inference-dimensions.md`。业务结构、字段或示例参考 inference-dimensions
- `pm-context-template.md`。业务结构、字段或示例参考 pm-context-template
- `priority-frameworks.md`。业务结构、字段或示例参考 priority-frameworks
- `v1-pinned.md`。V1 历史约束的迁移依据

## 结果与持续更新

用一笔业务解释角色、状态、规则和例外。标出资料能证明的环节，以及哪条假设会改变方案。

受管交付按任务协议核对证据。使用任务账本时保存阶段结果、来源和未决项。

## 来源

升级自 `V1:skills/discovery/pm-refine/SKILL.md@4e87e95`。本目录保留原始参考供业务核对，方法通过 MCP 按需读取。
