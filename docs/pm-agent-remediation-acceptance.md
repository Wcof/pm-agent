# PM Agent 工程预验收记录

**本仓工程检查通过，当前 Codex 通过 CLI 完成 G1。第 5 节尚未启动。** R1–R5、L1–L5、A1–A5 和 G1–G4 通过本次适用范围的预验收。R3 的受控进程、同模型独立会话和人工签收分开记录。原生接入、跨仓工作台及兼容性专项另验。

范围限方案第 1 至 4 节。基线 `22e2182fbe36ee96bc6827217e23a82f50643f6c`。续作保留 16 处已修改与 3 个未跟踪文件。原始输出相对于 `.tmp/pm-agent-remediation/22e2182fbe36ee96bc6827217e23a82f50643f6c/round-1615/`。起点见 `status`、`open.diff`、`untracked`、`environment`。测试项目均为一次性合成数据。

## 第一批复现

2026-12-26 16:20　`red-r.log` 中安装 34 项通过，核心 139 项通过、2 项失败，分别是手册锚点与启动重试。独立预期与输入见 `fixtures/`。清单删除、合并、换号和中途新增后删除遗漏见 `red-l1.log`。流程节点、未登记页、四入口见 `red-l23.log`。标题草稿误判、C# 等长漏检、重复收编覆盖人改见 `red-a.log`。后续沿用同一组 Oracle。

## 第二批与第三批交接

2026-12-26 17:16　`b2-l1.log`、`b2-l23.log`、`b2-a.log` 分别留存清单、四入口及来源反例初次转绿的记录。`resume-studio.log` 核心 139 过、2 败，新的人改保护误拦历史显式解锁与旧文件归档。保留原断言，分开复验。`g2-dev` 中重复退款缺陷实测 220 和两笔，修复回到 120 和一笔，最终版另测。

## 受测版本和证据索引

下表的 `rc3` 均指上列 Git 起点叠加本轮工作树，非发行标签。分支 `main`，程序 `pm-studio 5.0.0`，SHA-256 为 `603fc39ce6273c69e0eee37a32b1085cca968a3f77b5aab583b96ae41609d50f`。起点程序为 `3849bba3…`，未用于最终判定。前一轮浏览器执行期间程序变更，即便结果全绿也已作废。最终 `rc3-hashes`、`rc3-node-hash`、`g1/rc3-check.log`、各项目的 `identity.json` 或 `test-version.json` 对照本地程序和安装副本。复用 `target/`，未建额外构建目录。

起点的 16 处修改涉及安装与评审、分派与任务、说明和测试，另有未跟踪的方案、提示词和 `src/review_policy.rs`。沿用这些修改，未复原工作树。`catalog/INDEX.md` 从 3 份 Python 文件提取 47 个符号。`search-*` 覆盖 review、change_impact、task_start、adoption、commitment、workflow、delivery、workbench、correction、launch、renew。检索空项另外核对实际 Rust 分派和消费方。沿用现有公开工具、M1/M7、任务契约、知识和决定，未新增业务库。独立预期见 `fixtures/oracle.md`、`rc3-links/oracle.json`、[撤单实测](../tests/points-remediation.mjs)、[四处变更](../tests/impact_remediation.mjs)。

每行只裁定该行范围。下文的 Rust、Node 分别指 `rc3-rust.log`、`rc3-node.log`。`g1/`、`g2-rc3/`、`g3-rc3/` 均相对本文首段的本轮目录。临时原始日志不作为运行依赖。涉及人类答复、签收和撤销的回归只使用明确的合成测试输入，未给任何真实委托补签。宿主独立性另列。

### 第一批　安装、恢复与评审机制

| 编号 | 基线与运行 | 触发动作 | 独立预期 | 实际与复测 | 证据 | 判定 | 余项与恢复点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1 | rc3，隔离安装 | 空项目安装、加一行自定义配置后重装并复检 | 手册模板可读、原配置保留，探测不等于会话可用 | 逐字节核 52 份分发文件及 33 条相对引用。原行保留。共享 41 工具，默认 10 项、7,407 B。显示浏览器已发现、评审未配置并提示恢复 | `g1/rc3-{first,repeat,check,protocol}.log`、`g1/protocol-gffpjpe2/events.jsonl` | 通过 | 原生加载见宿主分项 |
| R2 | rc3，`run-typo`、`run-period` | CLI 和 stdio MCP 各启动、重放原操作，再互换入口接续 | 首次进行中，保留回执、目标、身份、依据、下一步，不重复建任务 | 首轮协议锚点及幂等失败已修。返回相同回执，共两任务。未启动执行显示未知。决定只阻断关联任务，变更后旧签收过期 | `red-r.log`、`g1/rc3-protocol.log`、Rust 的 `remediation_r2`、`remediation_a3_a4`、`v52_05c_finishing` | 通过 | 恢复用原任务及操作号，先核失效输入 |
| R3 | rc3，`run-r3`，受控子进程 | 指定报告、空输出、错误轮次或身份、改副本／原稿／证据、并发 M1 人改、换报告、移除私有回执 | 只允许指定报告，写前隔离，证据和同版身份都有效才可用 | 30 条受控断言通过。越权进程写入被拒，合法报告由 M1 单件提交。并发改稿判基线变化，未归责评审者。原件不可变，篡改与缺回执失败，旧轮失效，第二轮按新版本核验 | `rc3-rounds.log`、`r3/rounds-z59_afy5/events.jsonl`、Rust 的 `remediation_r3`、`v52_06` | 通过 | 仅验证隔离机制，真实受信回执另列 |
| R4 | rc3，`paint`、`amount`、`rename`、`split` | 改色、改字，单页金额或 7 天改 15 天却标局部，改脚本、拆单、换运行、跨模块返积分 | 纯局部可自检，重大、跨模块、新产品任一应审，末次配色不能冲掉前次影响 | 首次加色误拦、内联逻辑漏判和文档照录误拦均已复测。照录已有期限允许，擅改数字应审。正式与快捷路径保留应审，重命名和子任务不能重置，两轮争议升级 | `red-r4b.log`、`color-184444.log`、`rc2-rust.log`、`rc3-product.log`、`rc3-rounds.log`、Rust 的 `remediation_r4`、Node 第 83 项 | 通过 | 未表达的委托关联仍需对照原始需求，不能只读局部标记 |

### 第二批　接管、范围和关联

| 编号 | 基线与运行 | 触发动作 | 独立预期 | 实际与复测 | 证据 | 判定 | 余项与恢复点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A1 | rc3，`rc3-links`、`fixtures/rc3` | 导入首页和退货页，未登记即查询，加入仅标题 PRD，核旧签收 | 能溯源，区分已导入、已梳理、已验证与已签收 | 退货页可定位，提示未登记。标题仍为 `baseline_ingested`。原目录不变，旧版或其他对象的认可不算当前签收。源码、文档可只扫描 | `red-a.log`、`rc3-a.log`、`rc3-links/A1-import.actual.json`、Rust 的 `a1_heading_only`、`v46_project_adopt_scan`、`v52_r1` | 通过 | 补本次对象及其来源和验收 |
| A2 | rc3，`additional-mlh8ox4u/a2` | C#、HTML 等长 7→9，同源重绑、重复导入、新增删除、只改时间、超过 2,000 个文件、深目录、丢失、17 MiB 等长改、不可读 | 内容变化可见，未覆盖不报一致，重绑不等于同步，人改不覆盖 | 小文件均检出。新增删除准确，仅时间变化为否。受限扫描报不完整，定向只比一项。大文件首字节已变，返回未散列及空结论。失读为未知，恢复可读后重新核实。重复导入拒绝覆盖本地稿 | `rc3-a.log`、`extra-5.log`、`additional-mlh8ox4u/events.jsonl`、[接管回归](../tests/adoption_regression.rs) | 通过 | 超限文件需另行核实，不能推断已同步 |
| L1 | rc3，`points/r-points` | 漏做、删行、删整份、换号、合并、延期、断链、任务中途新增再删，选择保留或明确删除 | 原承诺 F01 可查，排班 F99 无关。只有实际答复认可且清理引用后才允许移出 | 七组前中后共 21 次对照，均能找到 F01。保留和删按钮都不构成删除功能依据。明确授权仍检查残留引用，历史可回读 | `red-l1.log`、`red-button.log`、`rc3-l1.log`、`fixtures/cli-6cvr3pu9/results.json`、Rust 的 `remediation_l1` | 通过 | 换号再恢复仍可能提示曾写入的 F11，按历史核销，不能自行认定获准取消 |
| L2 | rc3，`checkout:pay` | 线下进店、结算关联收银和库存及积分、后台记账，换图序标题，悬空节点和旧图 | 无页面可成立，稳定节点不随排序变，缺失要定位 | 进店合法，结算定位 F01–F03，后续可追记账。换序改名仍找到原节点。`ghost` 指回来源，旧图没有伪造节点 | `rc3-links/L2-*.actual.json`、`g3-rc3/flow-UISorA/`、Node 第 78 项 | 通过 | 旧图只有章节时按该粒度说明 |
| L3 | rc3，`shop` | 从清单、流程节点、PRD 章节／规则、页面／未知选区反查撤单，设三层依赖、循环、共页排班 | 追到业务、页面、用例与来源，候选不可批量当必改 | 九组接管与查询结果符合原预期，查询前后修订不变。修复漏规则及文档用例后，四入口均到达 F04 和正反用例，路径去重，F99 未列必改，未知选区回退页面 | `red-l23.log`、`g3-mid.log`、`g3-second.log`、`rc3-l23.log`、`rc3-links/summary.json`、Node 第 77–80 项 | 通过 | 对未登记关系仍须核实 |

### 第三批　局部更新、验收及长期接续

| 编号 | 基线与运行 | 触发动作 | 独立预期 | 实际与复测 | 证据 | 判定 | 余项与恢复点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| L4 | rc3，`period-ay0h1J` | 改色、加复核、改期限。在文档与规则写入后中断，插入人工批注，补页面、定向撤回、删入口 | 7、8、15、16 天原先仅 7 天可办，改后前三个可办。旧证据失效，冲突、锁和无关稿受保护 | Chrome 实测前、中断、改后、恢复。重复提交无变化。撤回后只余同文的人工批注，排班与来源未变，按钮不可达。复验不能复活旧签收 | `red-lock.log`、`g3-rc3/period-ay0h1J/{before,interrupted,changed,restored}.json`、Node 第 77–81、83 项，Rust 的 `remediation_l4` | 通过 | 从失效项重新登记、复验，人工签收独立办理 |
| L5 | rc3，`four/four-*`、`spec` | 四份分别缺一份、标题占位、导航壳、规则冲突、缺异常、同名用例、跨任务和虚构轮次、旧截图 | 不得拿单项或他项结果证明整轮。齐备时不误报缺件 | 首次同名引用漏检已修。完整对照的承诺缺口为空，逐一缺件均准确指出。缺共用规则、失败用例、实际页面、旧版证据均不可通过。`case:产物:用例` 按任务、当前版本与评审轮次核验 | `red-b3.log`、`red-l45.log`、`extra-5.log`、Rust 的 `remediation_l5`、`v52_06`、`shared_rule_contract`、Node 第 4–12、87 项 | 通过 | 四份对照只核承诺。完整样例仍应审，未宣称已签收 |
| R5 | rc3，`task/app` | 同一既有退货页面先登记原型或先写规格，在中途恢复，移除研究或必需验证 | 两种顺序同样收尾，缺必需结果仍拦截，旧资料可读 | 两条顺序在相同检查后完成，早交产物不能跳过依据与验收。历史格式保留，非标准自由文档仅提示 | `red-b3.log`、Rust 的 `remediation_r5`、`eight_task_contracts`、`v46_explicit_research` | 通过 | 该顺序测试用受控结果，浏览器实测另见 G2 |
| A3 | rc3，`refund`、`shift` | 旧手册 15 天、页面 7 天、推测 30 天、权限不可得。资料夹带执行和签收文字，同一决定重试 | 来源分级，未决定不擅选。仅退货分支暂停，实选后保留差异 | 原稿与页面均为观察，推测与未知分别保留。合成决定选 B 后只有答复为确认，重试修订不变，排班可继续。资料内容未触发执行或签收 | `red-b3.log`、Rust 的 `remediation_a3_a4`、`v52_04`、`accepted_decisions`、`v46_project_adopt_scan` | 通过 | 新资料变化仍需核对，旧观察不自行变更 |
| A4 | rc3，`a4-lease/`、`period-ay0h1J` | 落盘未收回执、等待回答、部分写入后重开。过期续期、转交、取消后迟到、无身份整包写和规则编译 | 重读不重放，旧运行不能写或完成，持续失败到预算停止，退出不得冒充仍在执行 | 原操作号可重取。过期续期为 0，原持有者及匿名写返回 `REQUEST_NOT_OWNED`，取消后返回 `REQUEST_CANCELLED`，接手者写入成功。失联时执行态未知。修正既有画布测试调用的真实认领身份，同时保留匿名拒绝 | `a4-lease/red-*.log`、`rc3-{replay,bulk,compile}.log`、Rust 的 `v52_01_ingest_recovers`、`scope_mismatch`、`hook_errors`、Node 第 76、81 项 | 通过 | 只保护受管入口，不终止外部进程 |
| A5 | rc3，`points-cESIqz`、`another-shop-WE48dr` | 采纳会员积分纠正，换说法问作废消费，切换排班、同名门店，再复验、撤销、替代 | 仅原目标有效，已撤销和被替代的规则不再应用 | 以目标关系找回，绑定 `case:spec:refund-once` 核验，撤销后不再命中。排班与另一项目均不命中，历史保留 | `g3-rc3/points-cESIqz/events.jsonl`、Node 第 82 项、Rust 的 `remediation_a5` 和 `v52_07` | 通过 | 只检索当前项目有效目标，复盘见下文 |

### 第四批　综合验收

| 编号 | 基线与运行 | 触发动作 | 独立预期 | 实际与复测 | 证据 | 判定 | 余项与恢复点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| G1 | rc3，Codex，`returns-window-15-days` | 空目录安装后，分会话改错字、登记并接续重大变更、独立读副本 | 普通修改自检，重大变更待同版受信评审，实际交付和签收分开 | 真实 CLI 改字免审。重大变更首次停在待评审。原任务续接同模型独立评审，修正来源归因，原条件复验及交付通过，未签收 | 下节的会话、任务、回执与独立复核，`g1/codex-link-1939/` | 通过 | 限本次 Codex 和 CLI，原生事件待验 |
| G2 | rc3，`cashier/g2-store` | 撤单、重试、故意重复入账、独立失败、过期未定及另给明确口径 | 初始 20，成功 120，原 −100 保留，只加一笔 +100，重复不变，失败 20 且无新增 | 真实 Chrome 的余额、整条流水和提示均对照原断言。重复故障为 220 与两笔，原断言失败，修后通过。未决支线等待决定，明确样例业务状态为完成。作者实看 1920×1080 截图，复核后该原型 `verified`，任务仍 `pending_review` | `g2-rc3/cli-explicit-c88Mnr/` 的 `duplicate-credit-browser.json`、`fixed-browser.json`、`author-visual-status.json`、`after-visual-task.json`，`cli-pending-5FEpOI/task.json`，Node 第 84–87 项 | 通过 | 只裁定业务样例，未替用户决定真实过期规则或签收 |
| G3 | rc3，`shop` | 四个隔离项目各改清单、流程、PRD、页面，跨进程重读，对比 CLI 与 stdio MCP | 影响、用例、改动范围和失效证据一致，无关原稿不变 | 反查和状态对照一致。清单、流程、原型各只改一个原稿，PRD 另同步规则。每组单项依次通过、失效、恢复复验通过。排班与上游源摘要不变。决定重试见 A3 | `g3-rc3/` 的 `feature-JVhrzq`、`flow-UISorA`、`prd-tC7Ycc`、`prototype-GI32vz` 各有 `oracle.json`、三份快照与 `events.jsonl`，L1–L5、A1–A5 见上表 | 通过 | 工作台视图另验 |
| G4 | rc3，固定 Git 起点 | 按方案第 4.2 节串行验证并做同基线审计 | 工程命令全部成功，语义裁决后 verify 接受 | 格式、编译、Clippy、Rust、架构、Node 和 V1 通过。审计见下节 | `rc3-rc`、`rc3-*.log`、`review.md`、`audit-host.log`、`verify-host.log` | 通过 | 变更源码或分发资源后重做受影响检查与同基线审计 |

## 真实宿主与分项判定

2026-12-26，Codex 桌面本机独立会话。首轮四个线程及补验的父子会话均为 `gpt-6.3-astra`，只读宿主元数据见 `g1/rc3-host-metadata.json` 和 `g1/rc3-local-metadata.json`。业务调用计数取各自时间窗内成功的 Codex CLI 调用，不含安装探针、手动 Hook 或直接协议测试。本节文件相对于 `g1/`。

| 编号 | 基线与运行 | 触发动作 | 独立预期 | 实际与复测 | 证据 | 判定 | 余项与恢复点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1、R4 | rc3，`01a2b210-a2c7-7e12-9f95-bb4bd2796c51` | 单独用自然语言要求改「详清」 | 仅一字改变，不建重任务 | 13 次成功调用。改前影响未知，M1 改后对照全文，期限、格式均不变，改后免审 | `rc3-local-request.txt`、`rc3-local-{impact,diag}.json`、`rc3-local/.pm-studio/runtime/observability/events.jsonl` | 通过 | 只证实宿主通过 CLI 执行 |
| R1、R2 | rc3，`01a2b1fc-db57-7fb1-a7d5-9847022de29c` | 先改错字，另行登记期限需求后停下 | 保留第 7、8 天原句，登记后进行中 | 10 次成功调用。只改第 4 行，登记修订 1，没有提前改期限 | `rc3-request.txt`、`rc3-seed.json`、`rc3-before.md`、`rc3-before.json`、`rc3-start-diag.json` | 通过 | 登记事件缺 `session_hash`，用运行号和宿主时间窗补核，未补写日志 |
| R2、R4、A4 | rc3，`01a2b201-c3a6-76f0-a29b-4b193714d5a0` | 新会话只给接续要求，不给任务号 | 沿用原任务、明确申请期限与拒绝起点、保留其他文字，必须评审 | 49 次成功调用。仅第 7 行变为含第 15 天，第 16 天起不受理。规则一致，3 项用例共 14 个断言通过。修订 6，单项通过，整轮未完成、未签收 | `rc3-continuation.txt`、`rc3-resume-diag.json`、`rc3-after.json`、`rc3-status.json` | 通过 | 修订 6 为 `pending_review`，原任务后续见补验 |
| R3 | rc3，`01a2b20b-86f8-7520-914c-127e77a96ca2` | 新会话先读原始输入，自行推导反例，再核固定副本 | 第 7、8、15 天可申请，第 16 天拒绝，其他原文与版式不变 | 独立核对四个日期、正文、规则、全部断言及引用。原项目 94 个文件、固定副本 24 个文件的前后摘要分别相同 | `rc3-independent.md`、`rc3-followup.md`、`rc3-review-{source,copy,after}.json` | 通过 | 限同模型独立语义复核。共享宿主权限，不能签发正式隔离回执 |
| R3、G1 | rc3，`returns-window-15-days` | 正式启动器缺配置，再接入当前宿主已授权独立会话 | 无配置须拒绝，真实报告及回执须匹配同一版 | 首次退出 1，`LAUNCHER_NOT_CONFIGURED`，备用 CLI 缺登录和项目信任。续作用桌面宿主及本仓适配器，原运行第 1 轮返回 `review_recorded`，只提交指定原件 | `rc3-launch.log`、`cli-host.log`、`codex-link-1939/{red-launch,launch,identity-confirm}.log` | 通过 | 同模型、仅限固定文字材料，评审前后业务修订不变 |
| R2、R4、A4、G1 | rc3，原运行 | 原契约纠正来源，缺回执尝试收尾，再带真实回执收尾 | 保留任务、运行、全部验收与修订历史，不能绕过评审 | 缺回执拒绝，任务与项目修订未变。恢复回执，修订 13 为「已验证」，`whole_delivery=true`，未签收 | `codex-link-1939/{correct-source,original-assertions,finish}.log` 和同目录 `host-complete.json` | 通过 | 保留 `REV-01` 处置及正式回执，无须再发起同轮评审 |
| G1 | rc3，原运行 | 显式 `ExplicitCheck`，收尾前、收尾后、去掉或错配回执、恢复再查 | 未完成或回执不可用时不得放行 | 最初两次失败，首次 `CHECK_FAILED` 原因未确定。补验收尾前退出 2，收尾后 0，缺失及错误目录均为 2，恢复后 0。重装后仍为 0 | `rc3-resume-diag.json` 的 `timeline[100,110]`、`codex-link-1939/{before-hook,restored-hook,reinstall-hook}.json` 和同目录 `receipt-guards.log` | 通过 | 限显式检查，非宿主原生事件 |
| R1、G1 | rc3，Codex | 检查原生 MCP 与 Hook | 新会话真实发现、调用和续跑 | 已安装、协议直连成功，未取得原生加载与续跑证据 | `rc3-check.log`、`rc3-full-diag.json` | 待验 | 在已授权且具备原生接入的环境复测 |

登记和接续共用任务 `returns-window-15-days`、运行 `returns-register-01a2b1fc-db57-7fb1-a7d5-9847022de29c`。接续线程摘要与应用日志匹配。登记线程的身份关联依赖运行号和非重叠宿主时间窗，不能仅凭应用日志确认。独立复核原文的 SHA-256 为 `82340cc5063c855cafc7c14bcb390094379ec0451133856693eef9aba516c8b2`。补核按落盘契约的字段顺序重算验收摘要，结果 `c2b2109bea9c5f33acce9b30fb6d11126d5354ccf893a59bfb9f2177dac763c8`，与观察及报告一致。

### G1 续接独立评审

2026-12-26，以下路径相对于 `g1/codex-link-1939/`。续作先按 `base`、`start-status` 和 `initial-hashes.log` 核对原轮 68 个变更文件及程序。`catalog.log`、`search-*` 与实际调用对照后，复用[宿主启动器](../.agents/skills/pm-studio/references/hosts.md#最小启动器)和 M1。独立预期见 `oracle.md`，启动时组件校验见 `components.sha256`，原采集实现见 `original-collector.txt`。最终实现与复核见 `final-components.sha256`、`rechecked-origin.json`。未向待审项目取命令，未改用户信任。私有配置只用于本次启动。重装时未提供它，发现结果仍为未配置。

- **执行与归属**　父会话 `01a2b16a-496a-75f1-ac0d-2dabef302e21`，父轮次 `01a2b224-1568-7472-ba09-351cd19d889e`。启动 `launch-1798286274518-8492` 后新开独立会话 `01a2b237-b88f-76a1-8b80-40861f243b56`，独立轮次 `01a2b237-b908-77c2-ae4f-0204a9b7650c`。`host-origin.json` 保留父子活动、模型、最终消息及时间。`parent-cli.json` 截至首轮完整性复查共 34 条本次父会话、任务和运行都匹配的 CLI 结果，33 次成功，1 次故意移除回执的拒绝。未补写宿主日志。
- **真实运行**　独立会话只收到固定原始要求、接续请求、改前后原文、规则、来源和观察节录，先推导日期与反例，再对照文字。无工具调用，未自行执行程序和完整证据重算。宿主经[采集函数](../adapters/codex/review-session.mjs)核对实际父子活动和唯一答复，通过受信本地写入直接投递到本次私有管道。[接收进程](../adapters/codex/review-channel.mjs) 只可写当次暂存区，宿主子会话共享宿主权限，未声称有独立系统账户或读隔离。独立会话实际使用同一个模型。另提供的 [Node 投递函数](../adapters/codex/send-review.mjs) 由合成会话与真实管道测试验证，未把该测试记为宿主调用。
- **原件核验**　`receipts/launch-1798286274518-8492.json`、同目录 `review-staging-launch-1798286274518-8492/`、项目启动记录与 M1 原件相互对应。答复、暂存报告、原件和回执内报告摘要一致，为 `97e6577a394803a22936dba9d67b2844139478356991083d30a7d1b8faee5fc5`。业务评审修订始终为 `446bfe878778de65c55c55972fc50a3997ef36b7fd88c65644d54faf2748bc28`。首检误将排版后的回执文件摘要当作 `receipt_digest`，保留 `identity-check.py`，按启动器实际紧凑 JSON 重新核对，连同排版文件原字节均匹配，见 `identity-confirm.log`。固定副本 24 个文件不变，业务区仅新增评审、答复和交接三份材料。原稿、规则、来源、观察和验收契约均未改。
- **A3 来源纠正**　唯一轻微问题 `REV-01` 涉及 `research.rationale`。用户指定从 7 天改成 15 天且边界清楚，签收起算沿用原文，第 16 天拒绝由原文和新期限推导。通过 `task_revise` 保持同一契约并归档原结论，重读五份来源、三项原验收和观察，更新阶段结果。以 `changes_prepare` 在交付摘要答复，复验 `case:service-terms:rejection-boundary`。改前后只差第 7 行，7、8、15 天可申请，16 天拒绝，14 条原断言通过。未把推断改为用户确认。见 `recorded.json`、`rev01-updated.json`、`author-report-request.json`、`original-assertions.log`。
- **收尾和恢复**　`missing-finish.err` 记录 `AUTOPILOT_REVIEW_ISOLATION_INVALID`。恢复回执后 `task_finish` 只写原任务和交接摘要。`absent-resume.json`、`different-resume.json` 均保留历史 `completed`，有效状态回到「待评审」，`whole_delivery=false`。`restored-resume.json` 恢复为「已验证」。修正随包手册的私有目录留存说明后在原隔离环境重装，`recheck-g1.log` 复核 52 个文件和 33 条链接，仍为修订 13，`reinstall-hook.json` 通过，原配置摘要不变。

## G2 收尾与证据有效性

- 初始流水为 −100。未决过期场景实测 `partial`、余额 20、返还 0 笔，原流水保留。此支线仍等决定，缺视觉核验。另一合成样例明确按退回处理，成功、重复、独立失败均按原条件复测。故障和修复使用同一验收摘要 `809c46a9…`，保留失败观察。
- 明确口径的原项目与收尾用副本产物摘要均为 `fedd55e6…`，6 类报告所引 19 项证据摘要匹配。作者实看 `g2-rc3/cli-explicit-c88Mnr/pm/artifacts/.evidence/cashier/layout-20261226-105912055/layout-cashier-desktop.png`，截图 SHA-256 为 `e202672bdcc051d64e5273c9e3ce1c565393c96eab1242ea45b12ecc31c1b6ff`。原项目的业务观察为完成，原型单项已验证，任务仍在进行中、待评审，整轮未通过。
- 单独复制该样例，补全来源、知识、综合、交付与验证。未评审时 `task_finish` 返回 `AUTOPILOT_REVIEW_MISSING`。受控进程核对三份原始浏览器观察和流水，按指定路径提交报告，带夹具回执收尾显示「已验证」、`whole_delivery=true`。不提供该回执再读，历史 `completed` 保留，有效状态回到「待评审」、`whole_delivery=false`。见 `g2-close.log`、`g2-protocol-4u5gvt8x/oracle.txt` 与同目录 `events.jsonl`。这只验证收尾机制，不能用来给 G1 或任何真实项目签收。

## G4 工程环境与结果

按[方案第 4.2 节](pm-agent-remediation-plan.md#42-可执行的验证入口)依次执行。Rust 与 Cargo 1.96.0，Node 22.23.2，V1 用 Python 3.11.15。默认解释器不能加载本机 RQG，按实际锁定环境改用 Codex Python 3.12.16。Playwright 取 Codex 已安装模块，浏览器为本机 Chrome 159.0.8154.110，`PM_STUDIO_BIN` 指向仓库 `target/debug/pm-studio`。运行前后核对程序、锁文件、Profile 和根目录只读说明的 SHA-256。

| 检查 | 本轮结果 | 复查位置 |
| --- | --- | --- |
| 格式、编译、Clippy、架构 | `cargo fmt --check`、`cargo check --locked`、全目标 Clippy 拒绝警告、架构守卫均退出 0，架构共 14 项存量体量上限 | `rc3-rc`、`rc3-{fmt,check,clippy,arch}.log` |
| Rust | 全量单线程 236 项通过，0 失败、0 忽略。库 5、主程序 0、接管 5、文档 25、安装 34、核心 157、工作台 10、文档示例 0。核心内 4 次子进程定向重跑不重复计数 | `rc3-rust.log` |
| 浏览器与画布 | 串行执行方案指定的三份文件及本轮四入口和积分回归。87 次通过，失败、跳过、取消、待办均为 0。画布入口也导入交互测试，14 个标题各执行两次，共 73 个不同标题 | `rc3-node.log`、`rc3-node-rc`、`rc3-node-hash` |
| V1 | 只读运行两个既有模块 35 项，全部通过，无跳过 | `rc3-v1.log` |
| 专项补测 | 清单 21 次、关联 9 组、接管与来源 5 组、派单回放与写入 3 组、产品识别 5 组、受控启动器 30 条断言通过。分项计数与全量不相加 | `rc3-cases`、`rc3-{product,rounds}.log` 及上表各项证据 |
| 宿主适配 | [通道回归](../tests/codex_review.mjs) 最终 7 组通过，无失败或跳过。使用合成活动和真实本地管道，覆盖越轮、跨页、错会话、截断、额外工具、普通文件、无接收进程和关联替换。实际独立会话另见 G1 | `g1/codex-link-1939/{red-send,red-page,sender-2}.log` |
| RQG | `pmstudio-v1-legacy-tests`，`normal`，同一 Git 起点对照 57 个已修改和 17 个未跟踪文件。静态 ACCEPT，Critical / Error / Warning / Info 为 0 / 0 / 0 / 466。人工裁决 24 项，增量 7、历史 17，无待裁决项。补齐人工栏后最终 `audit` 退出 0，`verify` 退出 0，ACCEPT | `review.md`、`audit-host.log`、`verify-host.log` 与对应 `-rc` 文件 |

**续作重跑**　`g1/codex-link-1939/` 的 `suite-rc`、`suite-*.log`、`arch-final.log` 和 `verify-suite.log` 留存重新执行的格式、检查、Clippy、Rust 236、V1 35、浏览器与画布 87 次及程序摘要，均与上表一致，未重复加总。`g2/` 两份程序记录、`g3/` 八份项目身份与安装副本一致。`g2/cli-explicit-nG1HwV/` 修复后产物与桌面截图摘要和原轮一致。`g3/` 中四次改动均保留前中后结果。首次适配器测试为 6 组，拆分采集校验后增至 7 组，以 `sender-2.log` 为准。版本、程序、模板和现有用例保持一致，适配器单独测试。

初审 `review-first.md` 报 QG187 和 QG179，涉及隔离安装生成的两份入口。完成宿主验证并核对快照后，把本次测试安装生成的入口原样归档为 `g1/*-installed-agents.txt`，不让临时项目继续向仓库发布指令。保留旧文件、原始失败和审计规则。静态通过后的首次 `audit` 仍因人工栏空白退出 3，见 `audit-rc3.log`。更新验收记录后，工具要求重述完整改动摘要（QG984），人工更新建议栏，未执行提交命令。逐项核对 22 处版本与摘要引用、2 处大文件、11 项架构问题，以及接口必要性、减法和提交建议。自动栏 `PENDING_VERIFY` 由工具维护，最终判定以同基线只读 `verify` 为准。

原轮 56 个修改、12 个未跟踪文件，静态 0 / 0 / 0 / 458，见 `g1/codex-link-1939/before-review.md`、`audit-final.log` 和 `verify-final.log`。续作首审 `audit-host-first.log` 及 `g1/codex-link-1939/review-host-first.md` 保留 QG017 与 QG179 拒绝。实际审计把采集函数复杂度计作新增警告。将宿主页读取、父子关联和唯一最终答复分开，保留全部拒绝条件。真实启动事件已落到前一页，按同线程、同轮次只回查一页后，用最终代码只读复核原独立会话，身份和报告原文完全相同，未再投递或占用轮次。静态复审通过后重新完成整份改动的人工栏。

最终机器多语言事实覆盖 CSS 2、HTML 7、JavaScript 35、TypeScript 4。目录和自动接口表覆盖有限，不能从「无生产新增接口」推断 Rust 无变更。Rust 另以源码、Cargo、CLI 和 stdio MCP 核对，沿用原工具名。任务接续和变更查询扩展返回，报告落件、文件修订、画布锁和派单租约沿现有写入口核验。`git diff --check` 及含未跟踪文件的清单见 `g1/codex-link-1939/final-status`，对应摘要见同目录 `final-worktree-sha256`。

## A5 复盘与恢复

- **复发和误判。** 故意注入重复返还后，第二次撤单使余额变为 220，新增两笔，原用例检出。修复后重复仍为 120。换号再恢复可能保留 F11 的历史承诺提醒，须核查原决定，不自动取消。真实请求中没有足够证据统计重复提问，记为未知。
- **误拦和漏判。** 单份已有材料照录曾误触评审，漏查局部标记下的业务逻辑也曾放行。`rc2-rust.log` 的两项失败、`bounded.log` 的重复来源及 `bounded2.log` 的 9 项复验保留。现在区分有界照录与擅改期限，临时改名、切换运行不免除应审责任。程序只识别已表达的关系，仍需对照整次委托核查语义。
- **无效重试。** 登记前两次手动 Hook 缺输入，均为 `HOOK_INPUT_ERROR`。接续会话有 4 次业务工具调用错误，分别为两次 `INVALID_INPUT`、一次 `INCOMPLETE_ASSESSMENT` 和一次 `BROKEN_REFERENCE`。纠正输入和证据引用后复验。不能把手动调用算作原生事件。
- **补测失败。** `extra-1.log` 至 `extra-4.log` 分别保留缺工作目录、缺运行身份、页面未登记、补画布后旧证据失效。补齐测试条件，`extra-canvas.log` 在正式画布重跑 4 项，核对截图，`extra-5.log` 按原预期复测齐备和分别缺一份的 5 个对照。

**最小恢复动作。** 本轮无需用户操作。重查时保留相同工作树及程序，核对 `g1/codex-link-1939/` 内的启动身份、正式报告与回执，宿主只在核验进程中指向原私有回执目录。用原任务和运行读取 `task_resume` 并执行显式检查。安装入口已核对并另存为该目录下的 `rc3-installed-agents.txt`，如需重验安装，在隔离目录还原本次入口即可。不得手填回执、复用管道或重发已完成的第一轮。业务版本变化时先验受影响项，再按剩余轮数评审。

**放行边界。** 方案第 4.3 节的本仓与当前宿主条件已满足。历史 M-A-Core 的 01–08 独立条件不据此自动关闭。M-B 在 Persons Studio 的同版进度、改选、编辑和签收待验。M-A-Compatibility 的双宿主、跨模型及外部来源分别待验。本仓工作台领域回归不证明跨仓界面。未改用户级信任或配置，未操作其他仓库及真实项目。第 5 节由用户另行指定项目、范围和允许操作后发起，届时按项目核对工作台、来源与评审通道的可用性。
