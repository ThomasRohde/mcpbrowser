# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

`Ternlet` is a Windows-only desktop browser written in Rust. The UI is GPUI + `gpui-kit` 1.0; pages render in the system Microsoft Edge WebView2 Evergreen runtime (never bundle Chromium). It exposes WebMCP page tools to embedded and external AI agents through a local MCP server.

## Commands

```powershell
cargo test --workspace                       # what CI runs (windows-latest); must build with zero warnings
cargo check --release --bin ternlet       # second CI step
cargo run --bin ternlet                   # launch Ternlet with Search and Canvas on a fresh profile
cargo test -p mcp-hub <test_name>            # one test in one crate
.\installer\build-installer.ps1              # release exe + Inno Setup installer + SHA256SUMS.txt into dist/
```

On Linux/macOS only the non-UI crates build: `cargo test -p webmcp-protocol -p webmcp-bridge-js -p edge-import -p mcp-hub -p agent-host -p webview-host`. The `ternlet` app crate needs Windows. Off Windows you will see unused-import warnings from `#[cfg(windows)]` code; they are expected there, but the zero-warning rule applies to the Windows build. `webview-host` tests are `#[cfg(all(test, windows))]`.

## Architecture

Workspace crates (dependency order):

- `webmcp-protocol`: shared serde types. `ToolDescriptor`, `CustomToolSpec`, `BridgeConfig`, `CookieSpec`, `TraceEvent`, and the two JSON message enums `BridgeToHostMessage` / `HostToBridgeMessage` that form the page-to-host wire protocol.
- `webmcp-bridge-js`: `bridge.js` is injected at document creation. It implements `document.modelContext` (current draft), legacy `navigator.modelContext`, and declarative `<form toolname>` discovery, and talks to the host over `window.chrome.webview.postMessage` / `"message"` events. `build_init_script` prepends `window.__TERNLET_INITIAL_CONFIG__`. It also embeds `fixtures/playground/index.html` via `include_str!`.
- `webview-host`: direct WebView2 COM host (`webview2-com`). All real code is in the `#[cfg(windows)] mod win`; `WebViewHost` owns one WebView2 controller per `TabId` as native child HWNDs and reports back through an `mpsc` channel of `HostEvent`. Also CDP calls, cookies, taskbar badge, shortcut forwarding.
- `edge-import`: reads local Edge profiles (bookmarks, SQLite history via a shadow copy, DPAPI `v10` cookies) and parses JSON / Netscape cookie files into `CookieSpec`.
- `mcp-hub`: local `rmcp` Streamable HTTP MCP server plus the `/handoff` endpoint for the Edge companion extension (`extensions/edge-handoff/`). It cannot touch the UI directly. It reads a `BrowserSnapshot` (tabs, tools, exposure policy) that the app pushes with `McpHubHandle::update_snapshot`, and sends `McpCommand` values (each with a `oneshot` reply sender) to the app. `run_stdio_bridge` is a stdio-to-TCP adapter for agents that only speak stdio.
- `agent-host`: runs embedded agents. ACP agents via `agent-client-protocol` (Antigravity, Copilot, Claude/Codex ACP adapters, custom), direct `claude -p` / `codex exec` CLI modes, and an in-process OpenAI-compatible tool loop that calls `McpHubHandle::execute_tool_direct`. Emits `AgentEvent`s; controlled through `AgentSessionHandle`.
- `app` (binary `ternlet`): GPUI UI. `main.rs` starts the playground HTTP server, the MCP hub, and the GPUI window. If the first arg is `--mcp-stdio-bridge <addr>`, the same exe runs only the stdio bridge and exits; ACP agents spawn it that way.

### The central loop

Almost all UI and orchestration lives in `crates/app/src/browser.rs` (~12.7k lines, one `BrowserApp` struct). The key entry points are:

- `handle_host_event`: reacts to WebView2 events (navigation, bridge messages with tool registrations and results, downloads, etc.).
- `handle_mcp_command`: executes `McpCommand`s from the hub (invoke a page tool, navigate, run CDP, save/delete custom tools, skills). Mutating tool calls go through HITL approval cards (`PendingApproval`) before running.
- `sync_mcp_hub` builds the public snapshot from the visible tab. `browser/task.rs` captures the prompt's targets before connection, then publishes a separate filtered snapshot to a per-turn `AgentChannel` in `mcp-hub/src/turn.rs`. All embedded transports must use that channel. Pass the resolved tab ID through to WebView2, never look it up from view selection at dispatch time.
- The embedded command envelope carries a turn and document stamp. Validate it on receipt and again on approval. Release the channel on every exit path. See [browser task isolation](docs/agent-tasks.md) for security boundaries and verification.

A page tool call therefore flows: agent → `mcp-hub` → `McpCommand::InvokePageTool` → `BrowserApp` (approval) → `WebViewHost::send_bridge_message` → `bridge.js` → `BridgeToHostMessage` → `HostEvent` → reply on the `oneshot`.

AI-authored custom tools (`CustomToolSpec`) run through CDP `Runtime.evaluate`, not the bridge, so they work under strict CSP. They are stored per site scope (origin plus optional path prefix, see `url_matches_approval_scope` and `CustomToolStore::match_url`). The authoring guidance that agents receive is a Markdown string built in `storage.rs`.

### Persistence

`storage.rs` owns the [profile layout](docs/storage.md) under `%LOCALAPPDATA%\Ternlet\Profiles\<profile>\`. Existing installations continue using the mcpbrowser folder via `mcp_hub::data_root`. `storage/site_tools.rs` stores each custom tool pack in `tools/sites/<slug>.json`, using the same scope slugs as `skills/sites/<slug>.md`. Route mutations through `ProfileTools`. Startup verifies each migrated pack before moving the legacy combined file to `custom-tools.json.bak`. Keep migrations idempotent.

## Rules from CONTRIBUTING.md and the PR template

- WebView2 is a native child HWND drawn above GPUI's DirectX surface. Any full-window GPUI overlay (for example the `Ctrl+K` palette) must call `WebViewHost::set_viewport_visible(false)` while open and restore it on close. Right-dock popups stay inside the GPUI dock so they never overlap the HWND.
- Always use the system Evergreen WebView2 runtime (`PCWSTR::null()` browser path).
- Update `README.md` / `CHANGELOG.md` (Keep a Changelog format) for user-facing changes.

## Releases

The version is set in several places that must match: `Cargo.toml` (`workspace.package.version`), `Cargo.lock`, `installer/build-installer.ps1` (`$Version` default), `installer/ternlet.iss` (`MyAppVersion`), `extensions/edge-handoff/manifest.json`, and the README badge. Pushing a `v*` tag runs `.github/workflows/release.yml`, which builds the installer and publishes a GitHub Release with `SHA256SUMS.txt`. The in-app updater (`updater.rs`) only downloads installers from this repo's release URLs and checks them against `SHA256SUMS.txt` when the release has one, so keep that asset in every release.
