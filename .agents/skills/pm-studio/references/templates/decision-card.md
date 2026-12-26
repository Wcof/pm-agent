---
schema_version: 1
id: decision-card-sample
title: 待拍板决策问题
kind: source
status: proposed
source_refs: []
relations: []
rationale: ''
revisit_when: null
source:
  kind: model_inference
  locator: model://decision-card
  captured_at: 2026-12-20
  published_at: null
  access_status: obtained
domain: business
template: decision-card
decision_card:
  level: L2
  question: 用一句话写清需要用户拍板的问题。
  options:
    - id: A
      label: 方案 A（推荐）
      summary: 说明方案内容与适用条件。
    - id: B
      label: 方案 B
      summary: 说明备选方案内容与代价。
  recommended: A
  rationale: 说明推荐理由、依赖和风险。
  impact_scope:
    pages: []
    sections: []
  proceeded_with: A
  blocking: false
  status: open
---
## 决策问题

用一句话写清需要用户拍板的问题。

## 可选方案

- 方案 A（推荐）：说明方案内容与适用条件。
- 方案 B：说明备选方案内容与代价。

## 推荐理由与依据

说明推荐理由、依赖和风险。

## 拍板结果

待拍板：由用户选择方案或加入下轮补研清单。
