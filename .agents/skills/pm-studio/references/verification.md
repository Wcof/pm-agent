# 业务契约与可复算验收

## 增量核对

`change_impact` 接受 `feature_id`、`flow_id` 与可选 `node_id`、`doc_path` 与 `anchor`、`rule_ids`、`target_pages`。选区传 `selector`，缺少映射时退回页面。`paths` 仅列明示关系，间接、共页和未登记的关联需核实。按清单维护已改、核实无需改、待处理，保留原始用例。文档由 M1、画布由 M7 带修订编辑。用户同意撤回单条规则时只恢复相应条款，保留后续人改并重新验证。`artifact_status.passed` 仅代表单项。报告内同名用例使用 `case:<artifact-id>:<case-id>`。缺失或不唯一的裸引用不接受。

决定被替代时先查[更正影响](ingest.md#decision-changes)。规则的 `decision` 为空时，按警告核实原稿和输入版本，不能照搬旧登记。以 7 天延至 15 天为例，先查期限从哪一刻起算、是否含当天，再用第 7、8、15、16 天核对成功和拒绝路径。撤回延期只回改期限，保留期间独立新增的内容。

`control_gaps` 核对指定单页的简单 `#id` 和单页用例中的操作控件。`missing_in_source`、`duplicate_in_source`、`unreadable` 分别表示静态原稿中缺失、重复和无法读取。空列表不保证可操作。核对其他入口、角色权限和动态状态，重新执行原旅程。入口移除本身不能作为用户同意取消功能的依据。

登记前读取本文件。字段以当前 `artifact_register` schema 为准。本协议适用 manifest 3、执行报告 2。旧报告可读，但需真实复核后重新登记，不能修改版本号继承通过。

## 范围与规则

未指定平台时默认桌面 Web，`viewports` 为 `[{"id":"desktop","width":1920,"height":1080,"source_ref":null}]`（CSS px）；不自动添加移动导航或 390px 验收。用户明确要求其他尺寸、H5、小程序或 App 时登记实际目标与 `source_ref`。

`business_rules` 逐条含 `id`/`source_refs`/`decision`/`status`（decided 或有依据的 assumed）/`actor`/`precondition`/`effect`/`failure`/`success_case`/`failure_case`。`unresolved` 不得作为交付规则；无拒绝分支只读规则可 `failure_case:null` + `no_failure_reason`（权限、状态迁移、必填、数据变更不得略过负例）。正反用例分别 `rule:<id>`。PRD、原型与验证共用同一角色、对象 ID、状态、作用域与口径。不能为过门禁删规则或负例。

## 观察与断言

- 把需求改写为现场可判断的问题：用户第一屏比较什么、动作后哪个对象变、失败后哪些值保持？首屏可见文案放 `required_text`；切换角色/弹窗/异步后才出现的用对应状态 `observe` 断言。不要为结构命中把无权限操作放首屏。
- 首个 `open` 可设 `fixed_time_ms`（Unix 毫秒）与 `timezone_id`（如 `Asia/Shanghai`），作用域单条用例；固定时钟与 `advance_time` 分开。`observe` 读 `in_viewport`/`enabled`/`focused`/`value`；要看图设 `screenshot:true` 并在复审引用原文件。断言用 JSON Pointer：`operand.literal/value` 或 `operand.observation/pointer`；支持 `equal`/`not_equal`/`contains`/`at_least`/`at_most`；缺路径、类型错均失败。不要写死时间或随机 ID。
- 每条 `verification_cases` 含 `id`/`check`/`procedure`/`covers`/`assertions`/`expected`/`steps`；`expected` 是断言 id→true 的对象。业务用例至少一条断言读具体值（状态码、ID、数值、正文），不能只有 `completed:true` 或自比较。`browser_interaction` 必须登记从 `open` 开始的可执行 `steps`，断言引用其采集观察；执行器把实际步骤存 `observations._execution`，核心对比步骤与执行记录，错误或中断不得通过。

```json
{"id":"application-roundtrip","check":"browser_interaction","procedure":"创建应用后沿 UI 返回列表并刷新，核对同一个应用","covers":["rule:application-create","journey:onboarding"],"expected":{"visible":true,"same-id":true},"assertions":[{"id":"visible","pointer":"/returned/visible","operator":"equal","operand":{"kind":"literal","value":true}},{"id":"same-id","pointer":"/returned/attributes/data-app-id","operator":"equal","operand":{"kind":"observation","pointer":"/created/attributes/data-app-id"}}],"steps":[{"action":"open","page":"apps"},{"action":"fill","selector":"#name","value":"验收应用"},{"action":"click","selector":"#create"},{"action":"observe","id":"created","selector":"#application","storage_key":null},{"action":"reload"},{"action":"observe","id":"returned","selector":"#application","storage_key":null}]}
```

观察日志 `evidence[0]` 为独立 JSON：`schema_version:1`、`target_digest`、`verification_digest`、`executor`、`case_id`、`observations`、`errors`、`attachments`。报告 `schema_version:2` 含上述摘要及 `check`/`results`。摘要直接取登记结果：前者绑产物字节，后者绑规则/用例/计划/来源。核心从原始观察重算 `actual` 并比较，不信任抄写；`errors` 非空失败，`observations:null` 得 `actual:null`，整体 unavailable；失败优先。任何报告须绑当前摘要，契约变后不能重放旧观察；附件与观察文件也绑摘要。机器不能证明完全自洽的伪造或审阅解释质量。

## 规则契约与业务审阅

先保存 `rule_contract` JSON 到 artifacts：字段等于 `business_rules` 去掉 `success_case/failure_case/no_failure_reason`。文档和对应原型登记同一路径；核心要求完整 ID 集和定义逐字段一致，各产物只绑自己的用例。修改规则后关联产物重新登记、验证。`business_review` 的观察必须含 `citations:[{path,quote}]` 与非空 `rationale`，引已登记文件真实原文并解释。机器只检查引文/摘要，不证明审阅正确。

## 随包浏览器执行器

优先 `scripts/verify-browser.mjs`（复用宿主/项目 Playwright 与浏览器，缺失可报告并授权安装；仅起临时本地服务、独立浏览器存储、网络限登记文件，运行期间产物变动拒绝结果；每次新证据目录）：

```sh
node "<Skill目录>/scripts/verify-browser.mjs" --root "<产品目录>" --manifest "pm/manifests/prototype.json" --all
```

默认写 `pm/artifacts/.evidence/<manifest.id>/<check>-<timestamp>/`；`--output` 也必须在 artifactsRoot 下且不能落原型源码目录（`pm/artifacts/.evidence/` 唯一许可），否则报 `Evidence outputDir must NOT be inside the prototype source directory; use pm/artifacts/.evidence/<artifact-id>/<check>-<run>`。`--all`/`--check all` 顺序执行已登记 `browser_interaction`/`business_content`/`accessibility`/`layout` 子集，复用同一浏览器；stdout 与 `.../summary.json` 给每项 `check/status/evidence/report/failed_assertions/design_warnings`。成功输出后默认清理未被当前 manifest 引用且超过最近 2 次的旧目录（`--no-prune` 关闭）。可选 `--playwright <abs path>` / `--channel chrome`。生成 `submission.json`，由 Agent 经正常写入封套提交 `artifact_check`。退出 0 断言通过，1 观察失败，2 环境/协议错误。`visual` 与文档业务判断不能由脚本自动批准。失败先按 `failures` 定位用例、断言、指针、证据；`errors` 空仍可能断言不符。原始规则查看、修产物、重跑原用例；边界同时试允许/越界；导出核对全部记录与顺序。

步骤 action：`open(page)` / `click|check(selector)` / `fill|select(selector,value)` / `press(selector,key)` / `wait_for(selector)` / `reload` / `advance_time(milliseconds)`（只验证本地模拟等待、记录前/后，不可替代真实服务时间）/ `observe(id,selector,storage_key?)`（记录 URL、匹配数、可见性、文本、属性、指定本地 JSON 状态；只本地演示）/ `download(id,selector)`（真下载，记录文件名/字节/文本，仅 toast 会超时）/ `request_example(id,selector,language)`。不接受任意 `evaluate` 或直接写存储。`request_example` 支持 curl、python、node/javascript；curl/Python 仅解析单次字面量，不执行不联网，动态表达式报错；JS 在空白隔离浏览器执行实际示例、请求均被截获模拟，不访问真实 API。每接口/语言分别验必填 body/query/path、headers、scope。

`layout` 必查：用一个覆盖全页面的用例断言 `/measured` 等于计划页面×视口数，执行器逐页产 PNG 与 `observations.layout`。核心独立核对 page/viewport 全覆盖、实际尺寸、`document_width`、对应截图，不只相信布尔断言；默认仅 1920×1080，显式移动才加视口。

`visual` 的独立观察保存 `visual_reviews`：每项 `page`/`state`/`viewport`/`screenshot`/`design_ref`/`observation`/`blockers`。page/state/viewport 来自当前 `PrototypePlan`，`design_ref` 属 `design_refs`，截图是实际查看的 PNG 且列 `attachments`。`observation` 对照选定方向写具体画面，`blockers` 未解决项；没有时 `[]`。同页同视口≥2 状态同截图路径或 SHA-256 相同 → `DUPLICATE_STATE_SCREENSHOTS`；≥3 条 observation 去 page/state/viewport 与标点空白后剩 1 模板或同模板 >80% → `BOILERPLATE_VISUAL_REVIEW`。逐状态实拍、逐屏具体观察。视觉用例用 `covers: ["page:<id>"]` 关联并共同覆盖全部页状态/视口。布局/视觉 PNG 须逐行解码到结束块，单张最多 33,177,600 像素（7680×4320），布局截图尺寸与视口一致；有 blocker 报告失败。核心另核覆盖、来源、附件、PNG 完整性。旧观察缺信息须重看重报。

## 必查的业务后果

按当前需求择要，非给所有产品加开放平台：创建后返回/刷新同对象、合法状态可下一步；状态改变影响后续且无效/无权限被拒（角色切换显式、越权无副作用）；审核通过/驳回原因/修改重提围绕同对象；调用、日志、用量、账单、导出同口径且核失败计数；导航往返覆盖全产品及关联分区。涉及以下能力由规则派生：同一应用两权限/状态密钥分别验证传入调用；访客/非运营尝试变更核零副作用；密钥提示关闭/刷新后明文不可见；轮换宽限期内/到期边界/到期后分别调用；参数格式、范围、资源不存在、幂等键同参重放与异参冲突；限流等待后恢复；失败响应与日志同一 `request_id`。不能用空字段代替格式/范围，也不能只“触发 429”不验恢复成功。本地模拟不豁免已承诺规则。

正式新产品核对本期功能清单、业务流程、有规则正文的 PRD 与可交互原型，核对同一规则契约及成功、异常用例。原稿与验收依据更改后重新登记、实测，人工签收另行处理。报告引用 `case:<artifact_id>:<case_id>`，旧式 `case:<case_id>` 仅在项目内唯一且属于本轮时有效。`review:<run_id>-r1` 或 `-r2` 需有对应原件和隔离回执。单项 `passed` 不授权整轮完成。
