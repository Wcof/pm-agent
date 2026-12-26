---
doc_type: prd
doc_id: full-prd
template: prd-full
rule_contract_path: pm/artifacts/full-prd.rules.json
---
# 产品名称

## 背景与目标

说明用户问题、业务目标与衡量标准。

## 角色、流程与状态机

列出角色、主流程和关键状态；必要时用 Mermaid 绘制状态机。

## 全局规则与数据口径

### [R01] 全局业务规则
- **status**: decided
- **source_refs**: source-id
- **actor**: 适用角色
- **precondition**: 触发前提
- **decision**: 规则决定
- **effect**: 规则生效后的结果
- **failure**: 不满足时的反馈

## 页面规格

### 页面名称
<!-- pm:board=page-name.html -->

**用户故事**：作为……我希望……以便……

**交互与字段**：说明页面入口、操作和字段。

**规则与异常**：说明本页规则和异常反馈。

## 演练与验收路径

写明真实入口、关键动作、状态变化与失败路径。
