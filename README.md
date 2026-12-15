<div align="center">

<img src="assets/mcpbrowser-logo.png" alt="mcpbrowser logo" width="84" height="84" />

# mcpbrowser

**A Windows-native, GPU-accelerated developer browser for testing [WebMCP](https://webmachinelearning.github.io/webmcp/)-enabled websites with embedded AI agents.**

Built with **Rust**, **GPUI + `gpui-kit` 1.0**, and **Microsoft Edge WebView2** (reusing the system Evergreen runtime — no bundled Chromium).

[![Windows x64](https://img.shields.io/badge/Windows-x64-0078D6?logo=windows&logoColor=white)](#windows-installer--release)
[![Rust](https://img.shields.io/badge/Rust-2024-DEA584?logo=rust&logoColor=white)](#building-from-source)
[![GPUI + gpui-kit](https://img.shields.io/badge/UI-GPUI%20%2B%20gpui--kit%201.0-3B82F6)](#architecture)
[![WebView2](https://img.shields.io/badge/Engine-Edge%20WebView2-0078D7?logo=microsoftedge&logoColor=white)](#features)
[![License: MIT](https://img.shields.io/badge/License-MIT-22C55E.svg)](LICENSE)

<br />

<img src="docs/screenshots/hero-dark.png" alt="mcpbrowser Dark Theme showing the built-in WebMCP Playground and embedded Agent Workspace" width="100%" />

</div>

---

## Why `mcpbrowser`?

WebMCP lets websites declare structured, schema-validated tools directly in the browser (`document.modelContext.registerTool(...)` and declarative `<form toolname="...">`), so AI agents can interact with web apps cleanly instead of scraping fragile DOM trees.

`mcpbrowser` gives web developers and agent builders an **all-in-one Windows desktop testbed today**:

- Browse any local or remote WebMCP site with native **Edge WebView2** performance
- Inspect schemas, run tools via an **auto-generated Schema Form**, and audit **WebMCP conformance** live
- Talk directly to the active webpage using **Antigravity, GitHub Copilot, Claude Code, OpenAI Codex, Direct OpenAI-compatible APIs (Gemini / OpenAI / Ollama), or any Custom ACP agent**—with human-in-the-loop safety gates

---

## Screenshots

### Developer-Grade WebMCP Tools Inspector & Schema Form Runner
Live **Conformance Scorecard**, imperative & declarative tool discovery, **Form / JSON runner**, in-page declarative `<form>` highlighting, and `tree-sitter-json` syntax-highlighted schemas and results.

![WebMCP Tools Inspector](docs/screenshots/tools-inspector.png)

### `Ctrl+K` Command Palette & Synced Light / Dark Themes
Fuzzy-search active WebMCP tools, tabs, bookmarks, AI agents, and developer actions with `Ctrl+K`, or switch between Dark and Light mode seamlessly across GPUI chrome, Windows DWM border, WebView2 `prefers-color-scheme`, and the built-in Playground.

<table>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/command-palette.png" alt="Ctrl+K Command Palette" />
      <p align="center"><sub><b>Command Palette (<code>Ctrl+K</code>)</b></sub></p>
    </td>
    <td width="50%">
      <img src="docs/screenshots/hero-light.png" alt="Synced Light Theme" />
      <p align="center"><sub><b>Synced Light Theme (GPUI + WebView2)</b></sub></p>
    </td>
  </tr>
</table>

---

## Features

### Dual-Mode WebMCP Runtime (`webmcp-bridge-js` + `webview-host`)
- **Current W3C Draft Imperative API:** `document.modelContext.registerTool(..., { signal })`, `waitForToolsUntil`, `outputSchema`, `annotations.readOnlyHint`, and `client.requestUserInteraction(...)` HITL callbacks.
- **Toggleable Legacy Compatibility:** `navigator.modelContext` (`registerTool`, `unregisterTool`, `provideContext`, `clearContext`) for testing early prototypes.
- **Declarative HTML Form Discovery:** Zero-JS `<form toolname="..." tooldescription="..." toolautosubmit>` scanning via `MutationObserver`, `toolparamdescription`, `SubmitEvent.agentInvoked`, `event.respondWith(...)`, and one-click in-page highlight.
- **Native Chromium Flag & CDP Diagnostics:** Optional `--enable-features=WebMCPTesting` toggle plus one-click CDP `Runtime.evaluate` probing.

### Embedded Multi-Agent Workspace (`agent-host` + `mcp-hub`)
| Agent Backend | Transport | Notes |
|---|---|---|
| **Antigravity** | Native ACP (`agy acp --stdio`) + `--mcp-stdio-bridge` | Live Model, Thinking Level & Mode dropdowns inside the composer |
| **GitHub Copilot** | Native ACP (`copilot --acp`) | Connects automatically to the local MCP hub |
| **Claude Code** | `claude-agent-acp` (ACP) or direct `claude -p --output-format stream-json --mcp-config` | Multi-turn `--resume` session support |
| **OpenAI Codex** | `codex-acp` (ACP) or direct `codex exec --json` | Multi-turn `resume` support with MCP server config |
| **Direct LLM API** | In-process OpenAI-compatible `/v1/chat/completions` tool loop | Works with Gemini, OpenAI, OpenRouter, or local Ollama |
| **Custom ACP** | User-configured executable, args, env & extra system context | Bring any ACP-compatible agent binary |

- **Spacious Composer UX:** `Enter` to send / `Shift+Enter` for newline, **zero-friction auto-connect** on first prompt, upward composer menus for Model/Thinking/Mode/Safety, virtualized auto-scrolling `MessageScroller`, spring-animated `Collapsible` tool-call cards with JSON args/output/latency, and **Multi-Chat Session History**.
- **Human-in-the-Loop (HITL) Safety & Origin Memory:** Mutating tools surface inline approval cards (**Allow Once**, **Always Allow Origin**, **Deny**, **Block Origin**) persisted in `.mcpbrowser-settings.json`, with configurable auto-approval for `readOnlyHint: true` tools.
- **Multi-Tab Context Policy:** Expose tools from the **Active Tab Only** or **All Tabs (Namespaced as `tab<N>__<tool>`)** with live `notifications/tools/list_changed` updates.
- **External IDE Interop:** The local Streamable HTTP MCP endpoint (`http://127.0.0.1:<port>/mcp`) can also be copied from **Settings → Advanced** to attach external MCP clients.

### Built-in WebMCP Playground & Conformance Reports
- Launches directly onto the bundled **Nordic Audio Studio** fixture (`fixtures/playground/index.html`) exercising imperative catalog/cart tools, `AbortSignal` registration/removal, legacy `navigator.modelContext`, declarative `<form toolname="search_support_tickets" toolautosubmit>`, and in-page `client.requestUserInteraction()` confirmation modals.
- Export timestamped **WebMCP Conformance & Trace Reports** as Markdown or JSON from the Tools Scorecard or Trace tab.

---

## Keyboard Shortcuts

All browser and AI shortcuts work globally **and** when keyboard focus is inside Edge WebView2 (via `ICoreWebView2Controller::add_AcceleratorKeyPressed` forwarding):

| Shortcut | Action |
|---|---|
| `Ctrl+K` | Open Command Palette (tools, tabs, bookmarks, agents, actions) |
| `Ctrl+L` / `Alt+D` | Focus & select URL bar |
| `Ctrl+T` / `Ctrl+W` | Open new tab / Close active tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / Previous tab |
| `Ctrl+1` – `Ctrl+9` | Jump to tab 1–9 |
| `Alt+Left` / `Alt+Right` | Navigate Back / Forward |
| `Ctrl+R` / `F5` | Reload active tab |
| `Ctrl+I` | Focus Agent Chat composer (opens side panel automatically) |
| `Ctrl+Shift+I` | Open WebMCP Tools Inspector |
| `Ctrl+B` | Toggle side panel |
| `F12` | Open Edge DevTools |
| `Enter` / `Shift+Enter` | Send prompt / Insert newline in Agent composer |
| `Esc` | Close Command Palette or cancel streaming agent turn |

---

## Architecture

```mermaid
flowchart LR
    subgraph App["mcpbrowser (GPUI + gpui-kit 1.0)"]
        UI["Chrome, Tabs, Command Palette,\nTools Inspector, Agent Chat"]
        WV["webview-host\n(Edge WebView2 COM + CDP)"]
        HUB["mcp-hub\n(rmcp HTTP + --mcp-stdio-bridge)"]
        AGT["agent-host\n(ACP / CLI / Direct API)"]
    end

    subgraph Page["WebMCP Page (in WebView2)"]
        JS["webmcp-bridge-js\ndocument.modelContext &\n<form toolname> observer"]
    end

    UI <--> WV
    WV <-->|"PostWebMessageAsJson /\nWebMessageReceived"| JS
    UI <--> HUB
    HUB <-->|"Streamable HTTP or\nstdio-bridge"| AGT
    UI <--> AGT
```

### Workspace Layout

```text
mcpbrowser/
├── assets/                    # App icon (.ico) & TitleBar logo (.png)
├── crates/
│   ├── webmcp-protocol/       # Shared WebMCP descriptors, bridge messages & trace types
│   ├── webmcp-bridge-js/      # Injected JS WebMCP runtime & bundled Playground fixture
│   ├── webview-host/          # Direct Windows Edge WebView2 COM host, CDP, shortcuts & theme sync
│   ├── mcp-hub/               # Local rmcp Streamable HTTP & stdio-bridge MCP server
│   ├── agent-host/            # ACP, Claude/Codex CLI & Direct OpenAI-compat LLM runners
│   └── app/                   # GPUI + gpui-kit browser UI, Inspector, Agent Chat, Settings & Reports
├── docs/screenshots/          # README screenshots
├── fixtures/playground/       # Bundled Nordic Audio Studio WebMCP test page
├── installer/                 # Lightweight Inno Setup 6 Windows installer script
└── .github/workflows/         # Windows CI & tag-triggered GitHub Release workflows
```

---

## Windows Installer & Release

`mcpbrowser` reuses the **system Microsoft Edge WebView2 Evergreen Runtime** (pre-installed on Windows 11 and modern Windows 10), keeping the installer around **~11 MB** instead of bundling Chromium.

### Download from GitHub Releases
Grab the latest `mcpbrowser-Setup-<version>-x64.exe` (installer) or standalone portable `mcpbrowser.exe` plus `SHA256SUMS.txt` from the **Releases** page.

### Build the Windows Installer Locally
Prerequisites: Rust toolchain (edition 2024), Windows SDK (`rc.exe`), and [Inno Setup 6](https://jrsoftware.org/isinfo.php).

```powershell
# Builds stripped release binary, Inno Setup installer, and SHA256SUMS.txt into dist/
.\installer\build-installer.ps1
```

Optional flags:
- `-Version "0.2.0"` — override the installer version string
- `-CleanTarget` — run `cargo clean` before building (disabled by default to keep Cargo incremental caches warm)

### Automated GitHub Releases
Pushing a version tag automatically runs [`.github/workflows/release.yml`](.github/workflows/release.yml) on `windows-latest`, runs `cargo test --workspace`, compiles `mcpbrowser.exe` + `mcpbrowser-Setup-<version>-x64.exe` + `SHA256SUMS.txt`, and publishes a GitHub Release:

```powershell
git tag v0.1.0
git push origin v0.1.0
```

---

## Building from Source

```powershell
# Run all workspace unit tests
cargo test --workspace

# Launch mcpbrowser directly onto the built-in WebMCP Playground
cargo run --bin mcpbrowser
```

---

## License

Licensed under the [MIT License](LICENSE).
