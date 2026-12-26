---
doc_type: business-flow
doc_id: business-flow
template: business-flow
---
# 业务流程图

## 主业务流程图
<!-- pm:stories=US01 -->
<!-- pm:boards=create.html,h5-checkin.html -->

```mermaid
flowchart LR
  subgraph Web端
    A[创建作业看护任务] --> B{提交校验}
  end
  subgraph H5端
    C[现场接单与打卡] --> D[提交回执]
  end
  B -->|派发| C
```

## 异常与状态流转
<!-- pm:stories=US01 -->

```mermaid
stateDiagram-v2
  [*] --> 待接单
  待接单 --> 执行中: 接单
  执行中 --> 已完成: 打卡
  执行中 --> 已取消: 取消
```

<!-- 可选：跨端泳道用 subgraph Web端 / subgraph H5端；异常也可用 sequenceDiagram。章节可注明 pm:stories=US01、pm:boards=create.html,h5-checkin.html 绑定元信息。 -->
