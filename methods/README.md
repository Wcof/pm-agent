# PM Studio 方法库

登记文件为 `registry.json`，正文位于各目录的 `method.md`。构建时打包进入程序，查询默认仅返回摘要。选填 `include_steps:true` 时，仅首个候选附 `steps`，对应 `method_read` 的「业务步骤」切片，最多 2400 字符。按 `truncated` 和实际选择补读。`digest` 仍对应完整方法正文。新增方法应同时更新登记、独立行为用例与来源。

各方法从用户委托和已有材料开始。短咨询可直接给出建议、依据和限制。受管项目走随包任务协议，使用任务账本时才写入阶段和调用 `task_finish`。原型实测、版本核对和独立评审按实际交付要求执行。方法更新后按新版本读取，已固定旧版本的研究引用需要核对全文和摘要。

`method_search` 优先返回明确点名的现行方法 ID 和历史 `pm-*` 别名。登记摘要首句写方法的业务名称或主要产出，后文说明适用情境与判断依据。检索优先匹配名称和完整领域词，结合摘要、输入输出与随包 V1 元数据，通用词降权。只借用检索词，任务执行仍按现行协议。分数只用于同次排序。无匹配时返回空列表。

构建调试版 CLI 后运行 `node evals/check-method-search.mjs`，检查首选、前五、空结果及逐题排序。历史题保留原始标签，同问异标单列。`evals/method-intents.json` 是开发中使用的自然语言题，`evals/method-paraphrases.json` 是本轮未用于调整排序的换说法题。两组分开计分，预期方法仅用于对照。可用 `PM_STUDIO_BIN` 指定程序。

设计约束由 `prototype-plan` 按需提供：`design-style.md` 为入口，`platform-web.md`、`platform-mobile.md` 和 `visual-review.md` 提供可离线执行的正文；`third-party-skills.md` 及许可文件记录改编来源。外部链接只作追溯和更新，读取规范不需要联网。

原型统一使用自研画布。通过 `method_read` 读取 `prototype-plan` 的 [canvas.md](../.agents/skills/pm-studio/references/canvas.md)，按手册启动、复核并交付。M4 管理原型计划和验收，M7 通过 `design_snapshot` 提供画板与反馈。

| 方法 | 模块 | V1 来源 |
| --- | --- | --- |
| [workspace-setup](workspace-setup/method.md) | M1 | pm-setup |
| [task-orchestration](task-orchestration/method.md) | M2 | pm-need |
| [task-collaboration](task-collaboration/method.md) | M2 | pm-parallel |
| [conflict-recovery](conflict-recovery/method.md) | M2 | pm-conflict-resolver |
| [context-intake](context-intake/method.md) | M3 | pm-collect |
| [knowledge-expansion](knowledge-expansion/method.md) | M3 | pm-refine |
| [assumption-review](assumption-review/method.md) | M3 | pm-grill |
| [assumption-analysis](assumption-analysis/method.md) | M3 | pm-assumption |
| [option-generation](option-generation/method.md) | M3 | pm-ideation |
| [interview-design](interview-design/method.md) | M3 | pm-interview |
| [market-research](market-research/method.md) | M3 | pm-market |
| [persona](persona/method.md) | M3 | pm-persona |
| [business-model](business-model/method.md) | M3 | pm-businessmodel |
| [strategy](strategy/method.md) | M3 | pm-strategy |
| [product-vision](product-vision/method.md) | M3 | pm-vision |
| [positioning](positioning/method.md) | M3 | pm-positioning |
| [macro-analysis](macro-analysis/method.md) | M3 | pm-pestle |
| [opportunity-map](opportunity-map/method.md) | M3 | pm-ost |
| [metrics-design](metrics-design/method.md) | M3 | pm-metrics |
| [north-star-review](north-star-review/method.md) | M3 | pm-northstar |
| [spec-plan](spec-plan/method.md) | M4 | pm-prd |
| [engineering-spec](engineering-spec/method.md) | M4 | pm-aiprd |
| [review-spec](review-spec/method.md) | M4 | pm-humanprd |
| [stories](stories/method.md) | M4 | pm-stories |
| [prototype-plan](prototype-plan/method.md) | M4 | pm-sketch |
| [information-architecture](information-architecture/method.md) | M4 | pm-ia |
| [process-flow](process-flow/method.md) | M4 | pm-flow |
| [state-model](state-model/method.md) | M4 | pm-state |
| [journey-map](journey-map/method.md) | M4 | pm-journey |
| [wireframe](wireframe/method.md) | M4 | pm-wireframe |
| [implementation-alignment](implementation-alignment/method.md) | M4 | pm-align |
| [delivery-risk-review](delivery-risk-review/method.md) | M4 | pm-premortem |
| [prioritization](prioritization/method.md) | M4 | pm-prioritize |
| [outcome-roadmap](outcome-roadmap/method.md) | M4 | pm-roadmap |
| [iteration-plan](iteration-plan/method.md) | M4 | pm-sprint |
| [issue-triage](issue-triage/method.md) | M4 | pm-triage |
| [release-material](release-material/method.md) | M4 | pm-release |
| [retrospective](retrospective/method.md) | M4 | pm-retro |
| [meeting-synthesis](meeting-synthesis/method.md) | M4 | pm-meeting |
| [stakeholder-plan](stakeholder-plan/method.md) | M4 | pm-stakeholder |
| [objective-plan](objective-plan/method.md) | M4 | pm-okr |
| [experiment-plan](experiment-plan/method.md) | M4 | pm-experiment |
| [experiment-evaluation](experiment-evaluation/method.md) | M4 | pm-abtest |
| [cohort-analysis](cohort-analysis/method.md) | M4 | pm-cohort |
| [query-design](query-design/method.md) | M4 | pm-sql |
| [pricing-analysis](pricing-analysis/method.md) | M4 | pm-pricing |
| [go-to-market](go-to-market/method.md) | M4 | pm-gtm |
| [competitive-brief](competitive-brief/method.md) | M4 | pm-battlecard |
| [compliance-review](compliance-review/method.md) | M4 | pm-legal |
| [summary](summary/method.md) | M5 | pm-summary |
| [handoff](handoff/method.md) | M5 | pm-handoff |
| [method-maintenance](method-maintenance/method.md) | M6 | pm-skillauthor |
