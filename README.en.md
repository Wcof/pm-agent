# PM Studio

PM Studio is an independent product management agent. Use the [Skill](.agents/skills/pm-studio/SKILL.md) for a discussion or draft. For project work, run the [standalone installer](INSTALL.md#独立安装) with `--hosts standalone` and use the CLI or stdio MCP. The host supplies model reasoning and external tools. Ask for a PRD, an interactive prototype, or a review against the original request. `method_search` can include the first match’s steps. `task_resume` links the current request to rules and test cases. Formal human approval remains pending without a trusted confirmation channel.

For an existing project, `project_open({query,context_budget})` returns relevant source excerpts and method steps in `focus`. A trusted host that presents MCP forms directly to the user can opt into `serve --human-review`. The `human_review` tool selects a decision card or artifact and its scope. Only the separate form response can supply the choice. See [setup and trust requirements](INSTALL.md#会话人工确认).

Use `task_resume({id,view:"brief"})` for a smaller handoff with the complete current contract and the same delivery, review and stale-input diagnostics. Follow the returned calls to read source records and history. The default source excerpt budget is 2000 Unicode characters. `task_list` supports status filters and pagination, defaults to 50 items and reports unreadable records separately. Follow `next_offset` to read remaining tasks. The existing `task_resume({id})` call still returns the full view. See [session continuity](docs/pm-agent-session-continuity.md).

The original PM Studio 5.0 milestone covered decoupling, autonomy and tool discovery as described in [v5.0 plan](docs/pm-studio-v5-0-decoupling-and-autonomy-plan.md): MCP exposes **10 core tools** (**7,471 B** compact JSON at that milestone) and **41 standard catalog tools** with **18 hidden compatibility aliases** (all 54 historical tool names remain 100% accepted); `pm_tool_search` achieves 15/15 Top-1 accuracy on PM intent queries; `src/api`, `src/doc`, `src/workbench`, `prd_view`, `verify_view`, and `studio.css` are modularized; `review-cart` runs in Rust with PID locking; Studio browser assets have zero `node:*` imports; a persistent `studio-worker` speeds up `studio-project-summary` by **4.9×** and `studio-review-cart read` by **19.4×**; and `node scripts/check_architecture_guard.mjs` enforces size ratchets, runtime isolation, and L1 UI cleanliness. Root V1 assets (`skills/`, `hooks/post_generation.py`, `修改说明.md`) remain read-only migration baselines preserving all 35 Python regression tests.

[Installation](INSTALL.md) · [Architecture](docs/pm-studio-architecture.html#architecture) · [3.0 workbench design](docs/pm-studio-v3-design.md) · [Workbench and plugin protocol](.agents/skills/pm-studio/references/workbench.md) · [Methods](methods/README.md) · [Design](docs/pm-studio-v2-design.md) · [Project status](ROADMAP.md) · [中文](README.md)

Side A exposes project files, revision checks and evidence to hosts through the CLI and MCP. Side B lets product managers edit those same files, make decisions and sign off. The review cart groups feedback into a request. A canvas selection can also create a request directly. A host claims the request and reports its result. Delivery checks and human sign-off are tracked separately.

**Check the version before delivery.** After an edit, the workbench may still show approval for the last registered version. Ask the host to check `artifact_status`. If the files changed, register the new version, rerun the checks and review the updated files before signing off. See the [sign-off and version comparison](docs/implementation.md#人工签收和当前文件的版本).

To open the optional workbench, install Persons Studio separately, set `PERSONS_STUDIO_DIR` to its directory, then run `./target/debug/pm-studio studio` after `cargo build --locked`. The project list groups local sessions from Codex, Claude Code, DeepSeek Harness, ZCode, WorkBuddy and AtomCode by canonical directory. It extracts directory and time metadata without retaining or displaying conversation text. Each project must have a matching PM Studio receipt, binary digest, Skill and configuration. Add an installed directory manually when a host index is unavailable. Use `--no-open` to print the local address.

The default home is the workbench: notifications, human todos, Agent tasks, metrics, projects and plugin management. Human todos are completed by people and use `workbench_todo_create` / `workbench_todo_update`; Agent tasks are executed and accepted by the host and are read-only in the workbench. Use the **Projects** navigation entry for the original project list.

Plugins use `plugin.json` with declarative JSON data, a stdio JSON-RPC process (`snapshot` / `action` / `tool`), or protocol 2 standard MCP / slot views. Protocol 2 adds lazy MCP (stdio or loopback HTTP), skill progressive disclosure via `workbench_plugin_skill_read`, `contributes` views (home-card / project-tab / sidebar-panel) and sandboxed iframes without `allow-same-origin` (pm-studio-plugin-v2 postMessage whitelist). Examples live in `examples/workbench-plugins/` (`weekly-brief`, `mcp-reference`). Persons Studio provides the DeepSeek Harness workbench panel. PM Agent provides project MCP tools and native Hooks.

- Search by project, path or host. Filter by active, needs attention or completed. Recent activity controls ordering. Current task and delivery evidence determines status.
- Double-click a project card, press Enter on a focused card, or tap on a touchscreen. Return home to switch projects. Start work in the original host.
- Project tabs cover Overview, Research, Features, Flows, Documents, Prototypes and Verification. Open Engine / Debug for execution details and logs. Use Command K or Ctrl K to search within a project.
- The Prototypes tab opens an overview of all boards, grouped by prototype directory. Drag boards to arrange them, double-click to edit a page, then return to the previous view. In single-page editing, a floating Layers sidebar on the left lists the page's element hierarchy; click a layer to select it, hover to preview its position, and copy a selected element with the Copy element action or Ctrl/Command+D. Use the Rectangle or Text tool to draw an element directly on the canvas, then edit its text, position, size or style. Saving a page changes its source. Generate a temporary cover only for a trusted prototype.
- After the first successful visit in a supported browser, offline fallback at the same address caches only static HTML and CSS.

The task contract independently selects discussion or delivery, demo or continuing project, and model-first or search-first research. Every route retrieves internal knowledge first. Sources distinguish user statements, project documents, external observations, model inference and implementation evidence.

Install the portable [pm-studio skill](.agents/skills/pm-studio/SKILL.md) from GitHub in your product directory.

The skill installer requires Node.js 22.20 or later. Building the PM Studio runtime requires Git and Rust 1.89 or later. The agent checks these requirements using the included installation guide.

```sh
npx skills add Wcof/pm-agent --skill pm-studio
```

This command installs Skill files only. On first use, ask your agent to initialize the product and configure its host; the Skill requires running the bundled installer. You can also run it directly:

```sh
node .agents/skills/pm-studio/scripts/setup.mjs --root "$PWD" --hosts all
```

For a local CLI installation, use `--hosts cli` on its own. This installs the runtime, Skill and explicit check script without writing host configuration. Run `--hosts cli --check` to verify the installation.

Use `all` for Codex, Claude Code, WorkBuddy/CodeBuddy, ZCode, DeepSeek Harness, and AtomCode, or a comma-separated host selection such as `codex,claude-code`. Setup installs the project runtime, preserves existing servers and hooks, initializes a new project, and verifies real MCP calls. Follow the receipt for host trust and reload steps. Add `--check` to diagnose configuration and runtime availability. A successful direct MCP probe does not establish that an agent session has loaded the configuration.

The skill includes setup instructions, host guidance and the shared task workflow. WorkBuddy desktop uses project `.workbuddy` paths and a user-level MCP registry; it is separate from CodeBuddy CLI. Import the generated JSON or explicitly supply `--workbuddy-config /user/.workbuddy`. For DeepSeek Harness, run setup with `--hosts deepseek-harness`. Install the local `desktop_bundle` in the desktop app, use `dsh web --patch .pm-studio/deepseek.cordis.yml` for Web, or use `dsh headless --patch .pm-studio/deepseek.headless.cordis.yml` for the CLI. Each entry includes native project Hooks by default. Existing bridge users can switch with `--deepseek-native`. See the [Harness setup guide](.agents/skills/pm-studio/references/install.md#deepseek-harness).

Version 2.3.2 adds local runtime observations. Run `pm-studio --root /absolute/product diagnostics` to distinguish setup probes, MCP/CLI calls, native Hooks, explicit checks and delivery gates. Logs retain three files of up to 2 MiB each, omit prompt/argument bodies and credentials, and are never uploaded. Hook inspection isolates missing historical artifacts; Buddy stop output now requests a blocking decision. A recorded block request does not establish that the host resumed. See [runtime observations](docs/pm-studio-runtime-observation.md).

Version 2.5.0 rechecks delivery files, evidence, research, and acceptance coverage on `task_resume`. Check both `invalidated_inputs` and `completion_issues` before reusing a completed task. Preserve history by starting follow-up work with `parent_id`. Revisions retain explicit context and its dependencies after the context checkpoint. Use `delivery_status`, `unverified_artifacts` and `rule_consumers` to check outstanding work and shared rules. Both layout and visual evidence require decodable PNGs at the registered dimensions. The [room booking example](examples/room-booking/README.md) includes a PRD and an interactive demo. Run `PM_STUDIO_PLAYWRIGHT=/absolute/path/to/playwright PM_STUDIO_BROWSER=chrome node evals/room-booking.mjs` to check the sample. Read `failures` for mismatched assertions and evidence paths. Use `node evals/check-method-search.mjs` after building the debug CLI to compare the first five suggestions against historical labels. These results measure discovery only.

Version 2.3.4 groups observations by project, task and execution. Use the internal MCP tool `runtime_diagnostics` or `diagnostics --task <task_id> --run <run_id>`. Tool `_trace` metadata links calls without shared active-task state. Timelines include stage snapshots, method reads, individual checks and Hook associations. Existing stage results carry the agent's account of external tools, explicitly marked as declarations. Missing links, retention limits and host enforcement remain visible; the protocol imposes no tool order or design style.

Start naturally with a product request such as “帮我做一个需求”. For explicit invocation, use `/pm-studio` or the installed `/PM Studio` command in Claude Code, CodeBuddy, and WorkBuddy. Codex uses `/skills` to select PM Studio or `$pm-studio`. A literal `/PM Studio` is a text alias only in hosts that forward it to the model. Reload the target project, review host permissions, and verify actual tool calls; the installation receipt and START.md distinguish written configuration from a working session. See INSTALL for acceptance steps and ROADMAP for publication and verification status.

Build with Rust 1.89 or later.

```sh
cargo build --locked --release
./target/release/pm-studio --root /absolute/path/to/project serve
```

The CLI and stdio MCP server share the same typed API. Use `pm-studio tools` to inspect schemas and `pm-studio call TOOL --input @request.json` to invoke an operation. Project data uses Markdown with YAML frontmatter and versioned JSON. All 52 methods and 113 references, including design baselines and license notices, are embedded in the binary and loaded on demand.

Use `--hosts atomcode` to install the shared Skill and project MCP configuration for AtomCode; task completion uses an explicit CLI check. Prototypes use [PM Studio's built-in canvas](.agents/skills/pm-studio/references/canvas.md).

Run `./target/release/pm-studio canvas examples/room-booking` from the repository after building. In an installed project, use `.pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype` with your own local prototype path. Add `--no-open` to print local URLs without opening a browser or `--feedback` to read review notes. Node.js serves the workspace and static HTML on separate loopback ports. Single pages open in edit mode. Drag to move, drag one of the 8 handles to resize, or double-click plain text. Use the Rectangle or Text tool to draw a new element on the canvas, then continue editing it in place. The inspector previews position, size, and style; changes auto-save after a short pause. Use undo and redo as before. Switch to interaction mode to operate the prototype. Annotate dynamic content without a unique source location. The New board button in the layers header creates a blank HTML board (name, width and height) and opens it for hand drawing in single-page edit mode. The Trial view next to Demo opens the current board as its original HTML page in a full-window view for direct use: real clicks, inputs and link navigation, without slide order; Restart and Exit are at the bottom. Export a ZIP for an interactive presentation with source files. PNG, PDF, and image-based PPTX exports require Playwright and Chromium.

During MCP drawing, `design_generation` reports begin, update, end or cancel for one run. The open canvas refreshes changed boards and highlights reported targets with an outline and subtle particles. User interaction dismisses the current batch. Independent runs clear separately and expire after 60 seconds without updates. Ordinary file changes refresh content without drawing effects. See the [canvas protocol](.agents/skills/pm-studio/references/canvas.md).

The design workspace (M7) provides a read-only `design_snapshot` tool for CLI and MCP. Run `pm-studio call design_snapshot --input '{"directory":"pm/artifacts/prototype"}'` to inspect boards, links, files and pending feedback. Each HTML prototype gets a dedicated subdirectory. Keep evidence and private files outside it. Under `artifacts/`, `.cache/` and `node_modules/` directories are excluded from project revision and size checks. Workspace writes into them are rejected. Delivery (M4) rechecks supported assets recursively. Files directly under the shared `artifacts/` root retain the previous explicit registration rules. Install the matching 2.5.x runtime and Skill together.

Canvas prototypes include individual screen designs and an editable overview by default. Keep the individual designs, collect all delivered screens and key states on one overview canvas, and refresh the overview after later changes. Explicit user preferences take precedence. See the [canvas delivery rules](.agents/skills/pm-studio/references/workflow.md#canvas-delivery).

Version 2.3.3 connects design research, asset reuse and visual evidence. For new designs and visual revisions, the bundled [design reuse guide](.agents/skills/pm-studio/references/design-reuse.md) connects actual product research, task-based design-system selection, real components and tokens, and screenshot review. Agents choose the direction and inspect representative screens before expanding the full scope. Visual evidence must bind PNG attachments, planned page states and viewports, design references and concrete observations; unresolved blockers prevent a pass. Review the canvas and runnable implementation separately. Geometry checks do not establish visual quality.

`import_discover` inventories V1 configuration and artifacts before import. The importer preserves original content, maps template fields, and retains reviewed decisions during repeated imports. Artifact registration accepts `supporting_files` and a `prototype_pages` map, binding declared source files, assets and rendered HTML snapshots to the validation digest.

```sh
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Version 2.1 requires structured research: actual observations and design decisions for new products, reusable references with applicability, or a documented user/offline or bounded-change basis. Model-first changes order, not the need for research. The host supplies search and browser tools.

Version 2.2 bundles offline design baselines for Web, H5, WeChat mini programs, iOS, and Android, plus visual review guidance and third-party notices. The bootstrap Skill also includes a compact baseline. When research tools or the network are unavailable, `bundled` research binds the actual local reference text, version, and digest; current competitor claims remain unverified. Explicit live-research requirements and actual UI checks are not waived. See [design research](docs/pm-studio-design-research.md).

Prototype size follows roles, requirements, complete journeys, and information architecture. Add pages as needed; a previous prototype's page count does not constrain a redesign. Version 2.2.1 removes page, journey, and step count caps from each plan. File and evidence capacity protections still apply: split delivery into batches when needed while preserving the full scope and acceptance criteria. Representative pages establish the direction before the remaining agreed pages are completed.

The default target is desktop Web at 1920×1080 CSS pixels. Additional desktop sizes, H5, mini programs and apps require an explicit requirement; layout checks cover only registered viewports and their source references.

Version 2.3.1 requires business_rules with decisions, actors, conditions, effects and positive/negative cases. Unresolved key decisions cannot pass. Verification cases contain executable steps and assertions; the bundled browser runner observes identity across pages, permission effects, downloads, request examples and layout screenshots. The core recomputes results from separate observation logs, binding both artifact bytes and the verification contract. Changed expectations require new observations. Old manifests remain readable but require manifest 3 / execution report 2 registration and actual re-verification. Documents and their prototypes must share a `rule_contract` file with identical rule definitions. Boolean-only business evidence, missing execution steps and unbound document quotations are rejected. The browser runner supports isolated clock advancement for expiry and recovery tests. Business completeness and visual judgement still require real review. See [verification protocol](.agents/skills/pm-studio/references/verification.md).

### Project memory

When a user changes an accepted decision, pass the new decision or source ID to `change_impact` in `changed_files`. Follow `rule_links` to the affected artifacts and test cases. Review `source_candidates` separately before changing anything. Page queries can flag missing or duplicated control IDs in the HTML. Verify the interaction in a browser and keep the feature in scope unless the user explicitly removes it.

Default search excludes records that depend directly or indirectly on superseded decisions. Use `context_read` to inspect the original content and check `basis.state` for `stale`. Review the affected dependencies in `knowledge_health` and verify the wording before reusing a rule. Run `node evals/agent-decisions.mjs /path/to/before/pm-studio target/release/pm-studio` to compare twelve outcomes for a change to the refund period.

The project keeps its own sources, decisions, corrections and open questions. Search with `context_search` using a business goal, `limit` and a body character `budget`. Check `navigation` for links, conflicts and unread items. Use `include_history` for superseded decisions. Record only inputs actually used by a task or artifact. For a handoff, review and share the configured business directory, `.pm-studio/project.json` and `.pm-studio/runs/`. The receiving user can edit and verify the project without a personal library. Initialization does not import past conversations or existing prototypes. Keep a versioned copy outside the project directory, including any original files that were never imported. Recent paths and source bindings cannot restore missing files.

Leave `personal_roots` empty. Optional access is local to a user and project. Use `memory-local --input -` with `{"action":"preview"}` to inspect legacy configuration before sharing. Local authorization, migration backups, pending export plans and private review receipts stay on the original machine. A fixed excerpt survives disconnection. A live reference requires a fresh match for the affected checks. See the [usage and handoff guide](.agents/skills/pm-studio/references/ingest.md#local-memory).

Users can opt in to local project protection with `protect --input -`. It saves named originals and managed project versions outside the working directory. To recover from a lost working directory, choose a saved version, verify it and restore it into a new directory. See the [protection and recovery guide](INSTALL.md#启用本机项目资产保护).

Tests exercise public task workflows, recovery, revisions, source provenance, artifact freshness, migration, personal knowledge export and actual stdio transport. Current host compatibility, model evaluation and remaining acceptance work are recorded in ROADMAP.

Document edits save the Markdown, edit history and validated rule contract in one recoverable workspace transaction. Incomplete rules leave the last contract intact and return a warning. Feature lists and flows check the version read by the editor before saving.

Run `bash evals/run-evals.sh --dry-run` for structural checks. Reports go to `.tmp/evals/`. The room booking example stores browser evidence under `.tmp/booking-eval/run-*/artifacts/.evidence/schedule/`.

Development and verification reuse the repository's single `target/` directory and incremental cache, rebuilding only when source changes; do not create multiple targets or repeatedly copy new binaries. Update an installed project's `.pm-studio/runtime/bin/pm-studio` in place rather than keeping extra build copies.

The `skills/` tree preserves V1 source materials. The public bootstrap lives in `.agents/skills/pm-studio/`, and the runtime uses the `methods/` catalog. See the Chinese README for every migration mapping. PM Studio is licensed under MIT with historical attribution preserved in LICENSE. The bundled Repository Quality Guard engineering skill retains its own [Apache-2.0 license](.agents/skills/repository-quality-guard/LICENSE).


PM Studio 4.1 adds a system-wide singleton studio, read-only workspace locks, multi-page anti-cheat gates, an immersive demo/trial stage, human-readable verification, and lossless in-place upgrades. See `docs/pm-studio-v4-1-quality-and-singleton-plan.md`.

PM Studio 4.2 adds a human/AI navigation split (调研 / 文档 / 原型 / 验收 plus a secondary 引擎 / 调试 entry), copyable host wake-up prompts for every dispatch, a dual human/AI PRD view with offline Mermaid and page-linked board cards, source-type discovery columns with inference/locator gates, stricter design_measure warnings and visual review anti-cheat gates, local human sign-off with per-item approve/reject and repair dispatch, and evidence-isolated verify-browser `--all` summaries. See `docs/pm-studio-v4-2-ux-and-quality-plan.md`.
