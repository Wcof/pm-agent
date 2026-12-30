# PM Studio

**PM Studio (PM Agent)** is a standalone product management agent that works inside any general-purpose Bot, desktop agent app, or coding agent. Bring an idea or requirement to discuss trade-offs, structure feature lists and business flows, write traceable PRDs, build clickable HTML prototypes with a built-in canvas, and verify changes against original decisions.

> Your host supplies model reasoning and web/browser tools. PM Studio provides on-demand product methods (52 methods, 113 references), a revision-protected local project core, a built-in prototype canvas, and verifiable delivery gates.

[Quick Start](#quick-start) · [Examples](#examples) · [Installation](INSTALL.md) · [Bot / Alma Setup](INSTALL.md#bot-setup) · [Built-in Canvas](#built-in-canvas) · [Methods](methods/README.md) · [Project Status](ROADMAP.md) · [中文](README.md)

---

## Quick Start

> **Prerequisites**: Node.js 22.20+ for the Skills CLI and installer; Git and Rust 1.89+ for the first source build (or pass `--binary` to reuse a built binary).

### Option A: General Bots & Desktop Agents (e.g., Alma or any SOUL / System Prompt Bot)

Apps like **Alma** only ask for basic identity fields (name, avatar, role) when creating a bot. To wire PM Studio cleanly into a bot and bind it to your target product folder:

1. **Install the global skill** (into a skill folder your client scans, such as `~/.claude/skills/`):
   ```sh
   npx skills add Wcof/pm-agent --skill pm-studio --agent claude-code -g
   ```
2. **Add operating rules to the bot's `SOUL.md` / system prompt** (full copy-paste template in [INSTALL.md#bot-setup](INSTALL.md#bot-setup)):
   - Pure product discussion: answer directly using `pm-studio` without creating files.
   - Project delivery: always confirm the target product folder `<TARGET_DIR>` first (never write into the app's default scratch folder).
   - If `<TARGET_DIR>/.pm-studio/runtime/bin/pm-studio` does not exist, initialize it in standalone mode:
     ```sh
     node "$HOME/.claude/skills/pm-studio/scripts/setup.mjs" --root "<TARGET_DIR>" --hosts standalone
     ```
     *(When testing an unpublished local checkout, pass `--binary /path/to/pm-agent/target/release/pm-studio` or `--source /path/to/pm-agent`.)*
   - Run all managed reads/writes via `"<TARGET_DIR>/.pm-studio/runtime/bin/pm-studio" --root "<TARGET_DIR>" call <tool> --input '<json>'`, and run the explicit check (`hook.mjs`) before closing formal long-running tasks.
3. **Start with one message**:
   > "Initialize a PM Studio project in `/Users/you/Projects/refund-demo`: help me design an e-commerce refund flow, clarify edge-case rules first, then write the PRD and generate a clickable desktop HTML prototype."

### Option B: Coding Agent Hosts (Claude Code, Codex, WorkBuddy, ZCode, DeepSeek Harness, AtomCode)

Run inside your product directory:

```sh
npx skills add Wcof/pm-agent --skill pm-studio
node .agents/skills/pm-studio/scripts/setup.mjs --root "$PWD" --hosts codex
```

Replace `codex` with `claude-code`, `codebuddy`, `workbuddy`, `zcode`, `deepseek-harness`, `atomcode`, or `all`. Follow `.pm-studio/START.md` to approve trust and reload the session, then start naturally (e.g. "Help me scope a new feature...") or explicitly (`/pm-studio`, `$pm-studio`).

### Option C: Standalone Local CLI Only (`standalone` / `cli`)

```sh
npx skills add Wcof/pm-agent --skill pm-studio
node .agents/skills/pm-studio/scripts/setup.mjs --root "$PWD" --hosts standalone
node .agents/skills/pm-studio/scripts/setup.mjs --root . --hosts standalone --check
.pm-studio/runtime/bin/pm-studio --root . call project_open --input '{}'
.pm-studio/runtime/bin/pm-studio --root . call method_search --input '{"query":"write refund PRD","limit":3,"include_steps":true}'
```

---

## Examples

- **Zero-setup discussion**: Ask *"What edge cases and finance rules should we decide before refunding points on order cancellation?"* — the agent replies directly using `pm-studio` without creating a project.
- **Try the bundled Room Booking sample**: Open [examples/room-booking/index.html](examples/room-booking/index.html) alongside [examples/room-booking/prd.md](examples/room-booking/prd.md) and [examples/room-booking/rules.json](examples/room-booking/rules.json), or open it in the built-in canvas after building:
  ```sh
  cargo build --locked
  ./target/debug/pm-studio canvas examples/room-booking
  ```
- **Change rules & resume across sessions**: Update an accepted decision and call `change_impact` to trace every affected PRD section, shared rule, prototype screen, and verification case. Resume a long-running task in a fresh session via `task_list` and `task_resume({id, view:"brief"})`.

---

## Core Capabilities

- **Focused MCP & CLI surface**: Default `serve` exposes **10 core tools** (~7.5 KB compact JSON); 41 standard catalog tools (+ 18 legacy aliases) are discoverable via `pm_tool_search` and callable via `pm_tool_call` (or direct `tools/call`). CLI and stdio MCP share the exact same typed API.
- **Shared rules & honest evidence**: PRDs and prototypes share a `rule_contract` file bound by content digests. Editing source files invalidates stale verification and sign-off automatically.
- **Human authority**: Model-submitted booleans or tool arguments never count as human approval. Trusted hosts with native MCP elicitation forms can opt into `serve --human-review` (see [INSTALL.md#会话人工确认](INSTALL.md#会话人工确认)); otherwise formal decisions and sign-offs stay explicitly pending.
- **Project memory & local protection**: Keep sources, decisions, corrections, and open questions in readable Markdown and versioned JSON under `pm/` and `.pm-studio/`. Opt in to out-of-project snapshots and recovery via `protect --input -` (see [INSTALL.md#启用本机项目资产保护](INSTALL.md#启用本机项目资产保护)).

---

## Built-in Canvas

PM Studio bundles a local-only HTML/CSS prototype canvas (`src/canvas/`) requiring only Node.js. A single prototype directory drives overview arrangement, single-page Figma-style editing (layers, drag/resize, inline text edit, undo/redo), slide demo, and live interactive trial:

```sh
.pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype
.pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype --no-open
.pm-studio/runtime/bin/pm-studio canvas pm/artifacts/prototype --feedback
```

See the [canvas manual](.agents/skills/pm-studio/references/canvas.md) and [canvas delivery rules](.agents/skills/pm-studio/references/workflow.md#canvas-delivery).

---

## Build & Verification

```sh
cargo build --locked --release
./target/release/pm-studio --version
./target/release/pm-studio tools
./target/release/pm-studio --root /absolute/path/to/project serve
```

Run checks (reuse the repository's single `target/` cache):

```sh
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -- --test-threads=1
node scripts/check_architecture_guard.mjs
```

For full architecture details, optional Persons Studio workbench compatibility, evaluation suites, and the 52-item V1 migration mapping, see [README.md](README.md), [INSTALL.md](INSTALL.md), and [ROADMAP.md](ROADMAP.md).

PM Studio is licensed under MIT (see [LICENSE](LICENSE)). The bundled Repository Quality Guard skill uses [Apache-2.0](.agents/skills/repository-quality-guard/LICENSE).
