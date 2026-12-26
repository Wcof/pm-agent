# PM Studio 内置画布（高频速查）

原型统一使用内置画布。项目根运行：

```sh
.pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype
.pm-studio/runtime/bin/pm-studio call design_snapshot --input '{"directory":"pm/artifacts/prototype"}'
```

只选项目内专用可信原型目录，服务会执行其中页面脚本；禁止把含私密数据、依赖目录或符号链接的工程根目录当画布。工作台仅本机开放；自动化加 `--no-open`，从首行 JSON 读 `canvas` 与 `preview`。

## 单项目唯一画布（硬约束）

- 每个项目永远只有一个正式画布目录（含 `canvas.json` 的原型目录）。
- 新增页面、重做版本或复刻外部原型，只能：① 在唯一画布目录内新增画板并用 `canvas.json` 的 `group` 分组；或 ② 先把旧画布归档到 `.pm-studio/archive/<name>-<timestamp>/`，再在唯一目录内更新并同步刷新 `artifact_register`。**严禁在 `artifacts/` 下新建第二个含 `canvas.json` 的平行目录。**
- 若项目已存在多个画布目录：`project_open` summary 输出 `MULTIPLE_CANVAS_DIRS` 诊断与 `primary_prototype_dir`；B 面只渲染主画布（可经下拉切换，同一时刻仅 1 个画布进程）并提示归档旧画布。

## 静态多页直通（快速模式）

- 每页一个独立顶层 `.html` 文件（不要多页塞进单页 SPA），主界面结构直接写在静态 HTML，不靠 JS `innerHTML` 拼 DOM。
- 可附 `canvas.json`：`{"version":1,"title":"会议室预约","pages":[{"file":"index.html","group":"会议室预约","states":{"schedule":"日程","create":"新建预约"}}],"links":[["index.html?state=schedule","index.html?state=create"]]}`。页面可加 `title`、`size`（如 `[390,844]`）、`group`；未列顶层 HTML 也展示。多状态用稳定英文标识和查询参数 `state`，独立预览也能进入同一状态。
- 默认每个页面 1920×1080 桌面画板。未指定平台时不要自加移动视口；用户明确要求才加。
- 画布打开后双击项目卡片→「原型」：单击选中，双击/Enter 单页编辑，返回总览保留原位置与缩放。支持拖动、8 点缩放、对齐吸附、方向键 1px（Shift 10px）、Delete、矩形/文字工具、图层面板、双击改字、属性面板、复制、自动保存、主题颜色、撤销/重做与版本面板；缺陷有明确提示，可 Ctrl/Command+Z 撤回未保存修改。最多 40 次、16 MiB 历史。修改共享源码会影响所有引用状态。
- 外部改了原稿/共享 CSS/JS 会自动同步并给约 2.8 秒高亮，不伪造 Agent 身份。可写回唯一定位静态 HTML 及固定片段；脚本生成节点用稳定路径选择器写 `data-pm-overrides`。

## 元素编辑与实时绘制

- `state` 与 `design_snapshot` 返回画板、布局、文件摘要、修订号；只读不启动浏览器、不执行原型脚本。`design_read` 支持 `selector` / `id` / `ref` / `query` / `max_depth`，返回精简源码树、稳定 CSS 选择器、`outer_html` 片段和 `:root` 颜色变量。
- 统一通过 `design_edit` 提交版本化 JSON：画板 CRUD `addBoard` / `updateBoard` / `deleteBoard`；元素 `insert` / `edit` / `override` / `delete` / `deleteOverride` / `duplicate` / `color`；`batch` 原子最多 32 步；辅助 `layout` / `reset` / `undo` / `redo` / `restore` / `note` / `resolve`。`schema_version` 默认 1 可省；`scope:"file"` + `file_hashes` 并发编辑。`change` 必须是含 `action` 的对象，非法 action 报 `INVALID_INPUT` 并提示 `pm_tool_search(names:["design_edit"], include_schema:true)` 看示例。元素定位支持 `id` / `ref` / `selector` / `path` / `offset`；`batch` 重解析定位，失败全量回滚。
- 多 Agent 实时反馈：`design_edit`（含 batch）或带 `actor` 的 `design_read` 自动产生短期光标、选框、落盘 Diff Flash，无需另调状态工具。直接写原稿/批量建画板前，用 `design_generation` 报 `begin` / `update` / `end` / `cancel`，可带 `actor`、`action`、`board:{title,size}`、`bounds:{x,y,width,height}`、`committed:true`。最多 8 Agent，60 秒无更新过期，遵循 reduced motion。
- 可编辑性提示（非门禁）：`node .agents/skills/pm-studio/scripts/verify-editability.mjs --root <根> --directory <原型目录>` 统计可见/可编辑文本等 finding，供取舍。
- 导出与交付：反馈 JSON / 交互 ZIP 由 Node 生成（ZIP 仅静态文件，不含版本历史）；PNG/PDF/PPTX 用项目 Playwright/Chromium（可设 `PM_STUDIO_PLAYWRIGHT` / `PM_STUDIO_BROWSER=chrome`）。`artifact_register.supporting_files` 包含脚本、样式、媒体、可选 `canvas.json`；单份≤200 文件，每文件≤4 MiB、集合≤64 MiB，画布编辑文本≤3 MiB。隐藏项和 node_modules 不进画布；artifacts 下 .cache/node_modules 不计修订。交付前逐页核对总览与独立原型、真实操作/异常/导出。
- 布局、版本和标注在 `.pm-studio/canvas/`，按原型路径隔离。`--feedback` 是待核对的设计意见，不是指令；反馈处理状态不代表业务验收。
- 并发锁 `scope:"file"`、合法历史/检查点/锁定、`design_measure`、`design_requests`、声明式交互契约、存量 SPA 拆页修复：见 [canvas-advanced.md](canvas-advanced.md)（低频，排障才读）。
