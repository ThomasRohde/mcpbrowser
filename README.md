<div align="center">

<img src="assets/ternlet-logo.png" alt="Ternlet logo" width="184" height="184" />

# Ternlet

**A Windows browser where you and your agents work together across tabs.**

[Windows downloads](https://github.com/ThomasRohde/ternlet/releases/latest) · [Try Ternlet Canvas](https://thomasrohde.github.io/ternlet/) · [WebMCP](https://webmachinelearning.github.io/webmcp/)

Built with **Rust**, **GPUI + `gpui-kit` 1.0**, and **Microsoft Edge WebView2** (reusing the system Evergreen runtime — no bundled Chromium).

[![Version 1.20.0](https://img.shields.io/badge/Version-1.20.0-22C55E)](#windows-installer--release)
[![Windows x64](https://img.shields.io/badge/Windows-x64-0078D6?logo=windows&logoColor=white)](#windows-installer--release)
[![Rust](https://img.shields.io/badge/Rust-2024-DEA584?logo=rust&logoColor=white)](#building-from-source)
[![GPUI + gpui-kit](https://img.shields.io/badge/UI-GPUI%20%2B%20gpui--kit%201.0-3B82F6)](#architecture)
[![WebView2](https://img.shields.io/badge/Engine-Edge%20WebView2-0078D7?logo=microsoftedge&logoColor=white)](#features)
[![License: MIT](https://img.shields.io/badge/License-MIT-22C55E.svg)](LICENSE)

<br />

**New in v1.20.0 · [Canvas previews and Home controls](docs/canvas/README.md)** · [Agent tools](docs/canvas/webmcp.md)

**Parallel Agents** · [Take the tour](https://thomasrohde.github.io/ternlet/parallel-agents/) · [How it works](docs/agent-tasks.md)

<img src="site/parallel-agents/reviews.png" alt="Two agents waiting for separate tool approvals and two more working while a fourth site stays open" width="100%" />

<small>Ternlet for Windows with local sample sites and a simulated provider.</small>

</div>

---

## Parallel Agents

Ask Codex to compare Saturday trains in one tab and Claude to check museum opening times in another. Let a third agent propose an itinerary in Canvas. You can keep reading a harbor guide while they work.

Open **Agents** in the toolbar or press **Ctrl+Shift+K**. Review a proposed action on its original tab, visit a result or stop an individual task. A separate confirmation protects **Stop all agents**. Every tab keeps its own draft and conversation, including two copies of the same website.

[See the queue](site/parallel-agents/queue.png) · [See restored conversations](site/parallel-agents/restart.png) · [Permissions and recovery](docs/agent-tasks.md)

## Why Ternlet?

Ternlet is an everyday Windows browser built from the ground up for **AI-assisted browsing and WebMCP**:

- **Continue seamlessly from Microsoft Edge:** Built-in Windows Primary Account SSO, 1-click Edge Bookmarks / History / DPAPI Cookie migration, JSON & Netscape `cookies.txt` import, plus a bundled Manifest V3 **Edge Companion Extension** (`extensions/edge-handoff/`) that transfers any live Edge tab — including `HttpOnly` and Edge 127+ App-Bound Encrypted (`v20`) sessions — into Ternlet in one click.
- **Universal AI browsing & AI-Synthesized Custom WebMCP Tools:** Built-in `browser_read_page`, `browser_inspect_dom`, `browser_get_selection`, `browser_extract_links`, and `browser_capture_screenshot` tools, native right-click **"Ask AI Agent about selection"** / **"Summarize page with AI Agent"**, `@tab` multi-tab context chips, links in agent replies that open in a new Ternlet tab, and **on-demand Custom WebMCP Tools** — ask any embedded agent to analyze a non-WebMCP site (like `play2048.co`), build & cache CSP-proof custom (including **batch**) tools per origin with mandatory code review, evolve **two-layer Global + Per-Site Skills**, and keep them as a fallback when a site adds native WebMCP tools.
- **First-class WebMCP support:** Native `document.modelContext.registerTool(...)`, declarative `<form toolname="...">`, schema-generated Form Runner, Conformance Scorecards, and multi-tab MCP exposure for **Antigravity, GitHub Copilot, Claude Code, OpenAI Codex, the native Claude API, Direct OpenAI-compatible APIs (Gemini / OpenAI / Ollama), and Custom ACP agents**.
- **Real daily-driver ergonomics:** Native GPUI New Tab / Start Page, Smart Omnibox (URL vs. Google / DuckDuckGo / Bing / Perplexity / Kagi), Session Restore, `Ctrl+Shift+T` closed-tab recovery, real Favicons, Audio/Mute tabs, Pinned Tabs, Per-Tab Zoom, Find in Page (`Ctrl+F`), Download Manager (`Ctrl+J`), Multi-Profile & InPrivate tabs (`Ctrl+Shift+N`).

---

## Screenshots

### Continue from Microsoft Edge & Settings
Import Edge bookmarks, browsing history, and cookies directly from your local Edge profiles, paste JSON / `cookies.txt`, or pair the bundled **Edge Companion Extension** for 1-click live `v20` & `HttpOnly` tab handoff.

If another instance is already listening on the default port, use **Copy Server URL** in the instance you want to pair.

![Continue from Microsoft Edge Settings](docs/screenshots/edge-import.png)

### `Ctrl+K` Command Palette & Synced Light / Dark Themes
Fuzzy-search open tabs, bookmarks, browsing history, saved AI chats, WebMCP tools, search engines, and browser actions with `Ctrl+K`, or switch seamlessly between Dark and Light themes across GPUI chrome, Windows DWM border, and WebView2 `prefers-color-scheme`.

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

### Developer-Grade WebMCP Tools Inspector & Schema Form Runner
Open **Page tools** with `Ctrl+Shift+I`. Drag the left edge of the right panel to change its width. Drag the divider above **Page tools** and **Trace** to give the drawer more room. Double-click the divider or use the maximize button to fill the panel, then repeat to restore chat. Each profile remembers the panel width, drawer height, selected tab and whether the drawer was open. Maximizing is temporary.

Inspect imperative and declarative WebMCP tools on any site (or open the bundled test fixture via `Ctrl+K → Open Built-in WebMCP Test Fixture`), run tools via an auto-generated **Schema Form** or **Raw JSON**, highlight declarative `<form>` elements in-page, and export Markdown / JSON conformance reports.

In **Tools → Form**, enter a value in each field. For a **JSON array** such as `partIds`, paste `["pump","candle"]`. For a **JSON object**, paste the object itself, for example `{"offset":[1,2],"enabled":false}`. Use **JSON** to inspect or edit the complete argument object. If a property has no matching form field, the editor keeps the original JSON and tells you which property needs attention.

The runner fills in required samples and schema defaults. Leave other optional fields blank or choose **Unset** to omit them. Enter `[]`, `{}`, `0` or `false` when you intend to send that value. Form checks JSON syntax and the declared array or object shape before calling the tool. The page checks nested constraints and tool-specific rules.

Switching browser tabs keeps an unfinished Form or JSON draft in memory for its original tool. Closing the tab, replacing the document or changing the tool definition discards that draft. Declarative tools leave password inputs out of the generated schema. Complete sensitive fields on the page yourself.

**Using an MCP client.** Some sites register tools only after you grant access in the current tab. In RG Machines, open **Site tools** and choose **Allow site tools**. A tool with an `outputSchema` now returns its JSON object as `structuredContent` alongside text. If a write times out, check the page state before retrying. A cancelled request can no longer be approved, but a completed edit may already be visible.

![WebMCP Tools Inspector](docs/screenshots/tools-inspector.png)

---

## Features

### Continue from Microsoft Edge (`edge-import` + `extensions/edge-handoff`)
- **Automatic Windows OS Primary Account SSO:** Enabled at WebView2 environment creation (`AllowSingleSignOnUsingOSPrimaryAccount = true`) so Microsoft 365, Entra ID, Azure, and enterprise SSO portals sign in seamlessly.
- **1-Click Local Edge Profile Migration:** Discovers Edge profiles (`Default`, `Profile 1`, …) from `%LOCALAPPDATA%\Microsoft\Edge\User Data\Local State`, imports Bookmarks (preserving folders), shadow-copies SQLite `History` safely, decrypts DPAPI `v10` cookies into `ICoreWebView2CookieManager`, and transparently reports any Edge 127+ `v20` App-Bound Encrypted cookies.
- **Bundled Edge Companion Extension (Live Session Handoff):** Load `extensions/edge-handoff/` once in `edge://extensions` (Developer Mode → Load unpacked), paste the pairing URL & token from **Settings → Continue from Microsoft Edge**, and click **Continue Tab in Ternlet** to hand off any signed-in tab (including `HttpOnly` & `v20` cookies) over an authenticated localhost `POST /handoff` endpoint.
- **Clipboard / File Cookie Import:** Paste Cookie-Editor JSON or Netscape `cookies.txt` directly into Settings to inject cookies immediately into your WebView2 profile.

### Everyday Browser Capabilities
Read the [guide to favorites, site information and tabs](docs/browser/README.md) or try the [isolated Windows preview](tests/chrome/README.md#interactive-preview). The [verification report](docs/browser/verification.md) includes native before-and-after screenshots.

- **Favorites bar.** Save with the star or `Ctrl+D`. Complete items fit the window and **»** opens the remaining bar items in order. **All favorites** searches the entire profile. Drag to reorder, or drag a link onto the bar to save it.
- **Site information.** Select the icon beside the address to check the current origin, connection, available certificate details, website permission exceptions and WebMCP access. Dropping text or a link into the address field prepares an edit. Press Enter to submit it.
- **Tab search.** Press `Ctrl+Shift+A` to find a page by title or site. Use `Ctrl+H` inside the finder for recently closed tabs. Drag to move a live page or right-click its tab to pin, mute or manage it. Bulk close keeps pins and busy tabs open.
- **Per-profile storage** lives under `%LOCALAPPDATA%\Ternlet\Profiles\<name>\`. Existing installations using the `mcpbrowser` folder keep their data there. See [Profile storage](docs/storage.md) for the file layout and recovery steps.
- **InPrivate** excludes the tab from MCP clients, automatic agent context, trace reports and session restore. Text you type into chat still goes to the selected agent and can appear in the saved transcript.
- **Playground bookmarks** use `ternlet://playground` so they reopen when the local port changes. If you have an older bookmark to an expired loopback port, reopen the built-in fixture from `Ctrl+K` and bookmark it again.
- **Native New Tab / Start Page & Smart Omnibox:** Fast GPU-rendered Start Page with time-of-day greeting, Smart Omnibox distinguishing URLs / `localhost` / IPv4 vs. web search (**Google, DuckDuckGo, Bing, Perplexity, Kagi**), inline URL completion and a suggestion dropdown ranked by visit frequency and recency from local history (clear it in Settings), Bookmarks & Top Sites speed dial, and Recently Closed Tabs quick restore.
- **Favorites Page with Agent Tools (`ternlet://favorites`):** Import favorites from Edge, Chrome, Brave, Vivaldi, Opera, Firefox and other browsers on this PC, or from an exported bookmarks HTML file. Favorites show their site icons on the bar and on the page. Search, edit, move and delete favorites by folder, find duplicates and dead links, and undo changes. The page exposes 21 WebMCP tools (`list_favorites`, `import_favorites`, `search_favorites`, `analyze_favorites`, `find_duplicate_favorites`, `get_prune_candidates`, `suggest_new_favorites`, `suggest_folders`, `check_favorite_links`, `add_favorite`, `update_favorite`, `move_favorites`, `sort_favorites`, `delete_favorites`, `undo_favorites_change` and more), so an agent can clean up and organize your favorites. Delete tools always need your approval.
- **Tabs & Browsing Controls:** Real tab Favicons (`ICoreWebView2_15::GetFavicon`), live Audio indicator & click-to-mute (`ICoreWebView2_8`), Pinned Tabs, middle-click close, Duplicate / Close Other Tabs, Session Restore, `Ctrl+Shift+T` reopen closed tabs, Per-Tab Zoom (`Ctrl+`/`Ctrl-`/`Ctrl+0` + zoom reset pill), Find in Page (`Ctrl+F`), Download Manager (`Ctrl+J`) with Open, Show in Folder, Delete (to the Recycle Bin) and a choice of download folder, Multi-Profile switcher, and ephemeral **InPrivate Tabs** (`Ctrl+Shift+N`).

### Ternlet Canvas

[Open Ternlet Canvas](https://thomasrohde.github.io/ternlet/) or [run it locally](docs/canvas/README.md). The public editor lets you explore and customize all five designs. Live browser connections and installation require [Ternlet for Windows](https://github.com/ThomasRohde/ternlet/releases/latest). The WebMCP Playground remains available inside Ternlet through **Ctrl+K** or Settings.

In Ternlet, choose **Ctrl+K → Open Canvas** or enter `ternlet://canvas`. With no session or installations, Ternlet opens Search and the built-in editor. Public Canvas bookmarks keep opening your web documents.

Already have a web dashboard? In a compatible Ternlet tab, choose **Open in Ternlet Canvas**, review the requested data and choose **Connect**. The built-in copy is editable and your original stays in the web library. To find an older design, choose **Your canvases → Open web library**. See [opening a saved web canvas](docs/canvas/handoff.md) for the local preview and other browsers.

Try **Build a personal start page** in the Agent panel. Review the proposal and its connections, then install a copy for new tabs, a pinned dashboard or a resizable sidebar. **Ctrl+T** opens your chosen page. Private tabs always skip these placements. [Try the isolated local build](docs/canvas/living.md) · [See the five working examples](docs/canvas/walkthrough.md) · [Understand permissions](docs/canvas/connections.md)

The Canvas start page lets you try a live example, create a page, import JSON or choose **Your canvases**. The welcome page keeps your last document closed. Links with `#doc=` still open that specific document in the browser where you saved it.

A human and a WebMCP agent can work on the same live document. Try **The island line**, change the fare, select a month on the profit chart and ask a connected agent to explain it. The agent can test a change without saving, propose a revision or make an attributed edit. In an ordinary browser you can work directly with the page, its data and the formulas.

![A working ferry budget with live inputs and linked charts](docs/canvas/screenshots/ferry.png)

The website is static and needs no account or build. Documents, revisions, snapshots and proposals stay in that browser’s IndexedDB. Export editable JSON or an interactive standalone HTML copy. Host permission prompts depend on the browser. Enable **Review all agent edits** in the page for a separate review step.

[Authoring and gallery](docs/canvas/README.md) · [Agent tools and capabilities](docs/canvas/webmcp.md) · [How to test](docs/canvas/verification.md) · [Design decisions](docs/canvas/decisions.md)

### Universal AI Browsing & Embedded Multi-Agent Workspace (`agent-host` + `mcp-hub`)

Choose the default provider for new chats under **Settings → Parallel Agents**. Each regular tab keeps its own provider and available model and reasoning choices. The profile also keeps a menu of choices for each provider. You can pick from the saved menu while offline. For a new agent, open the model menu in the composer and choose **Connect to load models**. You can also choose **Refresh models** to update a saved menu. Neither action sends a chat message.

When you start a chat, Ternlet checks the saved model against the agent’s current options, then checks the available effort levels for that model. If the agent rejects a choice, your message stays unsent so you can review the new options and retry. The cache excludes permission settings and session modes. The available controls depend on the agent.

| Agent Backend | Transport | Notes |
|---|---|---|
| **Antigravity** | Native ACP (`agy acp --stdio`) + `--mcp-stdio-bridge` | Live Model, Thinking Level & Mode dropdowns inside the composer |
| **GitHub Copilot** | Native ACP (`copilot --acp`) | Connects automatically to the local MCP hub |
| **Claude Code** | `claude-agent-acp` (ACP) or direct `claude -p --input-format stream-json --output-format stream-json --mcp-config` | Uses your Claude subscription. The CLI mode resumes the conversation with a fresh browser connection per turn, streams text live, and has saved Model & Effort pickers. Limited to the Ternlet tools: no shell, file edits or other MCP servers |
| **OpenAI Codex** | `codex-acp` (ACP) or direct `codex exec --json` | Multi-turn `resume` support with MCP server config |
| **Direct LLM API** | In-process tool loop: native Claude Messages API when the base URL is `https://api.anthropic.com/v1`, else OpenAI-compatible `/v1/chat/completions` | Claude (default `claude-opus-5-5`, key from Settings or `ANTHROPIC_API_KEY`): streamed text and thinking summaries, adaptive thinking, prompt caching, refusal fallbacks, retries. Also works with Gemini, OpenAI, OpenRouter, or local Ollama |
| **Custom ACP** | User-configured executable, args, env & extra system context | Bring any ACP-compatible agent binary |

Direct API reads `ANTHROPIC_API_KEY`, `OPENAI_API_KEY` and `GEMINI_API_KEY` only for their respective HTTPS origins on the standard port (`api.anthropic.com`, `api.openai.com` and `generativelanguage.googleapis.com`). Changing the server origin clears the previous key in Settings. For other servers, enter a key explicitly if required and use the final endpoint URL. Direct API does not follow redirects.

- **Universal Web Tools (Every Website):** `browser_read_page` (clean Markdown extraction), `browser_get_selection`, `browser_extract_links`, and `browser_capture_screenshot` work on any open tab, whether or not the site implements WebMCP.
- **Native Webpage Right-Click AI Menu:** Right-click any text selection or webpage to choose **Ask AI Agent about selection** or **Summarize page with AI Agent**.
- **Multi-tab context and saved chats.** Attach tabs from the composer `+` menu. The agent can read attached tabs without selecting them. Reopening a saved chat restores the transcript and starts a fresh agent session on the next prompt. Include any earlier details the agent will need.
- **Human-in-the-Loop (HITL) Safety & Origin Memory:** Mutating WebMCP tools show inline approval cards (**Allow Once**, **Always Allow Origin**, **Deny**, **Block Origin**) persisted per profile, with optional auto-approval for `readOnlyHint: true` tools.

### Browse while your agents work

- **Settings → Parallel Agents** starts with three simultaneous tasks. Pick one to eight, set the idle timeout and choose when to receive notifications. Extra prompts wait in order. A task waiting for review normally frees a slot, then rejoins the queue after you answer.
- **Active Tab Only** gives the agent its original regular tab plus tabs you explicitly attach. **All Tabs (Namespaced)** also allows explicit requests to other regular tabs. External MCP clients follow the visible tab. InPrivate pages stay hidden.
- **Review** opens the requesting conversation. Check the target site on the card, especially for attachments. Changing site scope pauses access until you choose whether to continue. Confirming a new destination grants no tool approval.
- **Restore previous tabs on startup** brings back conversations, drafts and interrupted status. Review the current page before retrying. No request or approval runs automatically.

See [browser task isolation](docs/agent-tasks.md) for provider behavior, lifecycle and security details.

### Where generated tools are saved

Each profile stores one readable JSON file per site scope under `tools/sites/`, alongside the matching Markdown guidance under `skills/sites/`. For example, Google Docs and Sheets use `https_docs.google.com_document.json` and `https_docs.google.com_spreadsheets.json`. Editing one scope leaves the other files untouched.

The first time you open a profile after upgrading, Ternlet automatically splits `custom-tools.json`, verifies each pack, then renames the original to `custom-tools.json.bak`. Existing backups are kept. If a site file conflicts with the original, Ternlet preserves both and retries at the next launch. See [migration and recovery](docs/storage.md#migration-and-recovery).

### When a site has tools but the agent cannot see them

1. Open the site in the tab you want the agent to use. Some sites register tools only after you grant access in that tab. On RG Machines, open **Site tools** and choose the level you need. Reloading or switching projects ends that grant.
2. Native registrations take priority. Saved tools still work as a fallback on pages without native tools or a recognized Site tools button. Saving a pack used to select custom tools automatically, so older packs now follow this fallback rule. **Tools → Use custom** explicitly selects the saved pack for the displayed site scope. **Use native tools** archives that pack without deleting it.
3. If the browser shows the right count and the agent has an old list, click **Rescan page WebMCP tools**. This asks connected MCP clients to refresh without reloading the page or ending a grant.
4. Ask the agent to call `browser_get_page_info`. Check `toolMode`, `nativeToolCount`, `toolHint` and `webmcpTools`. Detecting a Site tools button does not grant access.
5. After a reload, pass `{"waitForReady":true}`. To wait for a particular registration, use `{"waitForTool":"rg_get_context","timeoutMs":5000}`. The wait lasts up to 15 seconds and returns the current inventory with `waitTimedOut`. Refresh the client's tool list when access changes.
6. Send arrays and objects as JSON values. An array argument such as `{"parts":[{"id":"ball"}]}` must retain its JSON type.

`browser_capture_screenshot` returns the local PNG path and byte count for websites. MCP clients also receive the PNG as an inline image unless they pass `{"includeImage":false}`. The text-only Direct LLM API loop receives file information only.

On built-in Canvas, use [`canvas_capture`](docs/canvas/webmcp.md) for a PNG of saved content in the editor or Present. Pass an element ID to check a single block. Live browser data stays private. Use `canvas_inspect` with `{"literal":true,"query":"**"}` to find markers in authored fields. Before proposing edits, check `canvas_edit` in validate mode for rendered text and Markdown warnings.

### Using Codex

Ternlet prefers `codex-acp` and points it at your installed Codex CLI. Set `CODEX_PATH` to an absolute path to the native executable to override discovery. With only the adapter installed, its bundled runtime is used. With only Codex installed, `codex exec` runs in a read-only sandbox and cannot request elevated local access. Browser tools have their own approval policy.

Check the CLI version and sign-in method in the agent header and select a model in the composer. If Codex rejects a model, select another and use **Restore prompt** to review the request before sending it again. **Reconnect** starts a fresh session. Neither action replays previous tool calls.

ACP permission cards apply to one request. Closing the session or stopping the turn declines outstanding cards. Website approval preferences are separate.

To run the opt-in integration checks, install both tools, sign in with Codex, then run the following command. The tests use your account and consume model usage. They start a local MCP hub with a synthetic tab, check a greeting, retrieve the random tab title, verify recall and stop a running turn.

```sh
cargo test -p agent-host live_codex -- --ignored --nocapture --test-threads=1
```

### Dual-Mode WebMCP Runtime (`webmcp-bridge-js` + `webview-host`)
- **Current W3C Draft Imperative API:** `document.modelContext.registerTool(..., { signal })`, `waitForToolsUntil`, `outputSchema`, `annotations.readOnlyHint`, and `client.requestUserInteraction(...)` HITL callbacks.
- **Toggleable Legacy Compatibility:** `navigator.modelContext` (`registerTool`, `unregisterTool`, `provideContext`, `clearContext`).
- **Declarative HTML Form Discovery:** Zero-JS `<form toolname="..." tooldescription="..." toolautosubmit>` scanning via `MutationObserver`, `toolparamdescription`, `SubmitEvent.agentInvoked`, `event.respondWith(...)`, and one-click in-page highlight.
- **Native Chromium Flag & Built-in Test Fixture:** Optional `--enable-features=WebMCPTesting` toggle, CDP probing, and a bundled WebMCP Test Fixture accessible anytime via `Ctrl+K → Open Built-in WebMCP Test Fixture` or Settings.

---

## Keyboard Shortcuts

Browser shortcuts work in the native window and when focus is inside a WebView2 page. Editor and menu shortcuts apply to the focused control.

| Shortcut | Action |
|---|---|
| `Ctrl+K` | Open Command Palette (tools, tabs, bookmarks, history, saved chats, agents, actions) |
| `Ctrl+L` / `Alt+D` | Focus & select Smart Omnibox |
| `Ctrl+D` | Save the current page or edit its favorite |
| `Ctrl+Shift+B` / `Alt+Shift+B` | Show or hide the favorites bar / Focus it |
| `Ctrl+Shift+O` | Manage favorites |
| `Ctrl+T` / `Ctrl+W` | Open new tab / Close active tab |
| `Ctrl+Shift+T` | Reopen recently closed tab |
| `Ctrl+Shift+N` | Open new InPrivate tab |
| `Ctrl+Tab` / `Ctrl+PageDown` | Next tab |
| `Ctrl+Shift+Tab` / `Ctrl+PageUp` | Previous tab |
| `Ctrl+1` – `Ctrl+8` / `Ctrl+9` | Jump to tab 1–8 / Last tab |
| `Ctrl+Shift+A` | Search open tabs |
| `Ctrl+Shift+F10` | Open the active tab’s context menu |
| `Alt+Left` / `Alt+Right` | Navigate Back / Forward |
| `Ctrl+R` / `F5` | Reload active tab |
| `Ctrl+F` | Find in Page |
| `Ctrl+J` | Toggle Downloads bar |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Zoom In / Zoom Out / Reset Zoom |
| `Ctrl+I` | Focus Agent Chat composer |
| `Ctrl+Shift+K` | Open Agents. Use ↑ and ↓ to choose a task, Enter to visit and Esc to dismiss. |
| `Ctrl+Shift+I` | Open the Page tools drawer (WebMCP Tools Inspector) |
| `Ctrl+B` | Toggle AI side panel |
| `F12` | Open Edge DevTools |
| `Enter` / `Shift+Enter` | Send prompt / Insert newline in Agent composer |
| `Esc` | Cancel a drag, dismiss a panel or restore the address. With no overlay, existing find, downloads and agent cancellation shortcuts apply. |

---

## Architecture

```mermaid
flowchart LR
    subgraph App["Ternlet (GPUI + gpui-kit 1.0)"]
        UI["Chrome, New Tab, Tabs, Omnibox,\nCommand Palette, Inspector, Agent Chat"]
        WV["webview-host\n(Edge WebView2 COM, SSO, Cookies,\nFavicons, Audio, Downloads, CDP)"]
        EDGE["edge-import\n(Edge Bookmarks, History, DPAPI v10,\nJSON & cookies.txt)"]
        HUB["mcp-hub\n(rmcp HTTP, --mcp-stdio-bridge,\n/handoff endpoint)"]
        SESS["Per-tab sessions + FIFO queue"]
        AGT["agent-host\n(ACP / CLI / Direct API)"]
    end

    subgraph Ext["Microsoft Edge"]
        EXT["extensions/edge-handoff\n(Manifest V3 Companion)"]
    end

    subgraph Page["Any Webpage / WebMCP Site"]
        JS["webmcp-bridge-js\ndocument.modelContext &\n<form toolname> observer"]
    end

    EXT -->|"POST /handoff\n(Bearer token + live cookies)"| HUB
    UI <--> WV
    UI <--> EDGE
    WV <-->|"PostWebMessageAsJson /\nWebMessageReceived"| JS
    UI <--> HUB
    HUB <-->|"Streamable HTTP or\nstdio-bridge"| AGT
    UI <--> SESS
    SESS <-->|"Owner + turn"| AGT
    SESS <-->|"Private snapshots"| HUB
```

### Workspace Layout

```text
ternlet/
├── assets/                    # App icon (.ico) & TitleBar logo (.png)
├── crates/
│   ├── webmcp-protocol/       # Shared WebMCP descriptors, CookieSpec, bridge messages & trace types
│   ├── webmcp-bridge-js/      # Injected JS WebMCP runtime & bundled test fixture
│   ├── webview-host/          # Windows Edge WebView2 COM host (SSO, CookieManager, Favicons, Audio, Downloads, Context Menu, CDP)
│   ├── edge-import/           # Microsoft Edge profile discovery, Bookmarks, History, DPAPI v10 & Netscape/JSON cookie parsers
│   ├── mcp-hub/               # Local rmcp Streamable HTTP, universal web tools, --mcp-stdio-bridge & /handoff server
│   ├── agent-host/            # ACP, Claude/Codex CLI, Claude API & OpenAI-compat LLM runners
│   └── app/                   # GPUI + gpui-kit browser UI, Start Page, Omnibox, Profile Storage, Agent Chat & Settings
├── extensions/edge-handoff/   # Bundled Manifest V3 Microsoft Edge Companion Extension
├── docs/screenshots/          # README screenshots
├── fixtures/playground/       # Bundled WebMCP test fixture (accessible via Ctrl+K or Settings)
├── site/                      # GitHub Pages for Ternlet Canvas (site/canvas/)
├── installer/                 # Lightweight Inno Setup 6 Windows installer script
└── .github/workflows/         # Windows CI & tag-triggered GitHub Release workflows
```

---

## Windows Installer & Release

Ternlet uses the **Microsoft Edge WebView2 Evergreen Runtime** on your PC. The per-user installer includes the Edge companion extension and requires no administrator privileges.

### Download from GitHub Releases
Get the latest published build from [GitHub Releases](https://github.com/ThomasRohde/ternlet/releases/latest). For Ternlet, choose `Ternlet-Setup-<version>-x64.exe` or the standalone **ternlet.exe**. Verify the download against **SHA256SUMS.txt**.

### Upgrading from MCP Browser

Install Ternlet over the previous version. The installer keeps the same Windows application ID and replaces the old shortcuts. If you pinned the old executable to the taskbar, pin Ternlet again. Versions through 1.13.1 only accept automatic downloads from the old repository. Open **Release Notes** in the update bar and download the Ternlet installer manually for this upgrade.

Fresh installations store profiles under **%LOCALAPPDATA%\Ternlet**. Existing installations continue using **%LOCALAPPDATA%\mcpbrowser** for profiles, WebView2 data and Edge pairing. Keep that folder. Existing `mcpbrowser://` bookmarks for Favorites, New Tab and the Playground still work. Update any external launch commands to use **ternlet.exe**. Canvas now lives at [thomasrohde.github.io/ternlet/](https://thomasrohde.github.io/ternlet/). Ternlet redirects restored tabs and saved bookmarks for the old site. In other browsers, replace the first **/mcpbrowser/** in the address with **/ternlet/** and keep the rest of the link. Open **Your canvases** in the same browser profile to find your local documents.

### Build the Windows Installer Locally
Prerequisites: Rust toolchain (edition 2024), Windows SDK (`rc.exe`), and [Inno Setup 6](https://jrsoftware.org/isinfo.php).

```powershell
# Builds stripped release binary, Inno Setup installer, and SHA256SUMS.txt into dist/
.\installer\build-installer.ps1
```

Optional flags:
- `-Version "1.0.0"` — override the installer version string
- `-CleanTarget` — run `cargo clean` before building (disabled by default to keep Cargo incremental caches warm)

---

## Building from Source

```powershell
# Run all workspace unit tests
cargo test --workspace

# Test WebMCP registration, cancellation and forms using Node.js
node --test tests/webmcp/bridge.test.mjs

# Launch Ternlet
cargo run --bin ternlet
```

---

## License

Licensed under the [MIT License](LICENSE).
