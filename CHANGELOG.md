# Changelog

All notable changes to Ternlet are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.20.0] - 2026-12-19

### Added

- Canvas agents can capture a saved viewport or block as a PNG without CDP, search authored properties literally, and preview rendered text with Markdown warnings during validation. Browser bindings use disconnected previews.
- Customize Home hides or restores built-in Canvas templates. Each saved canvas now has a delete button in Your canvases, including when opened from Home.

### Fixed

- Task lists and tiles now apply the same search and row limit to their dependent formulas, keeping failure warnings in sync with displayed tasks.

## [1.19.0] - 2026-12-19

### Added

- **Parallel Agents** gives each regular tab its own conversation, provider, draft, model choices and activity indicator. Run several sessions with the same provider or mix providers, then open **Agents** (`Ctrl+Shift+K`) to check progress, review requests, retry, stop one task or confirm stopping them all.
- **Settings → Parallel Agents** sets a limit of one to eight simultaneous tasks (three by default), an idle timeout, the default provider and background notifications. Prompts wait in order. Blocked requests can give up a slot and rejoin the queue.
- Tab restoration now reconnects conversations by a durable ID. Interrupted work stays stopped. Older messages move into chat history with a recoverable backup.

### Changed

- Each embedded turn has an isolated browser connection. Requests, responses, diagnostics and approvals stay with the requesting tab across selection changes. The Canvas handoff offers a fresh draft in the destination editor.
- Saving a stale tool definition or deleting a tool another agent changed requires a fresh review. Site and global skill updates preserve concurrent lessons. InPrivate chat content stays out of session and chat files.

## [1.18.0] - 2026-12-19

### Added
- [Everyday browsing](docs/browser/README.md) adds a searchable overflow menu and native favorite editor. Save or edit with `Ctrl+D`. Open the full collection with `Ctrl+Shift+O`.
- Site information beside the address shows connection evidence from WebView2, available certificate details, website permissions and WebMCP access. Drop a link, text or a supported local document onto the address to edit it before opening.
- Search open and recently closed tabs with `Ctrl+Shift+A`. Drag tabs to reorder them, drop links into the strip or onto the bar, and use the tab menu for pinning, audio, page tools and guarded close commands.

### Fixed
- Favorites beyond the first ten and items in large folders remain reachable. Imports preserve existing entries and the management page, agent tools and native bar reflect the same saved changes.
- Session writes run off the UI thread and retry temporary Windows file locks. Reopened tabs recover their position and pin state. Multi-tab close protects pinned and busy tabs and respects page prompts.

## [1.17.0] - 2026-12-19

### Added
- [Open in Ternlet Canvas](docs/canvas/handoff.md) opens an editable copy of a saved web canvas in a new built-in tab. The original, its history and snapshots stay in the web library. The copy starts without access. Reopening the same revision keeps your built-in edits.
- Agents can check the current editor, transfer support and connection status. On a compatible website they can invite you to open the document in Ternlet. You decide whether to move, connect and continue the conversation.

### Changed
- Connections puts the next step first, labels requested and granted access separately and keeps actions optional. Older versions, other browsers and private tabs get instructions for saving a copy. The built-in library links to your saved web canvases.

## [1.16.1] - 2026-12-19

### Fixed
- The address bar selects its contents when it gains focus. Click again to position the caret.
- The title-bar update button downloads the offered version or starts **Install & Restart** when its installer is ready. A missing or outdated installer now offers a fresh download.

## [1.16.0] - 2026-12-19

### Added
- Open the built-in Canvas with **Ctrl+K → Open Canvas** or `ternlet://canvas`. Customize [five editable designs](docs/canvas/walkthrough.md) by hand or with an agent. Install a reviewed copy as your new tab, a pinned dashboard or a sidebar.
- Connect a canvas to tabs, favorites, agent activity, settings or a website's WebMCP tools. Review read access and actions separately, revoke access at any time and confirm each website call. Private tabs stay separate. See [connections and permissions](docs/canvas/connections.md).
- Agents can use `ternlet_describe` to discover browser features, settings and Canvas capabilities.

### Changed
- Present fills the viewport. Press **Esc** or use the upper-right control to return to editing.
- The [public editor](https://thomasrohde.github.io/ternlet/) includes all five designs. Transfer editable work with Canvas JSON. Imported copies start without browser access.

## [1.15.0] - 2026-12-19

### Added
- Agents can keep reading, capturing screenshots, invoking tools and saving site-specific tools and skills on their original tab while you browse elsewhere. The working-tab link and activity dot show where the task runs.

### Changed
- Embedded browser access is scoped to one turn. Site changes require confirmation and closing the working tab stops the task. Explicit attachments work without switching tabs. External MCP clients retain their own visible-tab context.

## [1.14.1] - 2026-12-19

### Changed
- Generated tools now live in individual `tools/sites/<scope>.json` files per profile. Ternlet automatically migrates and verifies `custom-tools.json` before renaming it to `custom-tools.json.bak`. Existing backups and conflicting files are preserved. See [storage and recovery](docs/storage.md).

### Added
- Resize the split between chat and Page tools or Trace. Double-click the divider to maximize or restore the drawer. Ternlet remembers the panel width, split position and open drawer tab per profile across restarts.

## [1.14.0] - 2026-12-19

### Changed
- Renamed MCP Browser to Ternlet across the Windows app, installer, Edge companion, embedded agents and documentation. The repository is now [ThomasRohde/ternlet](https://github.com/ThomasRohde/ternlet).
- Added the Arctic tern logo, including small Windows icons and a matching Canvas favicon. New installations use the Ternlet folder. Upgrades keep previous profiles, pairing tokens and built-in page links.
- Moved [Ternlet Canvas](https://thomasrohde.github.io/ternlet/) to the new Pages path. Ternlet recognizes links to the old site in saved tabs and bookmarks.

### Upgrading
- Download [Ternlet Setup](https://github.com/ThomasRohde/ternlet/releases/download/v1.14.0/Ternlet-Setup-1.14.0-x64.exe) manually. Earlier versions only allow automatic downloads from the previous repository path.

## [1.13.1] - 2026-12-18

### Fixed
- Kept InPrivate pages and their popups out of automatic agent context, shared traces, reports and session history. Leaving a private tab also clears its Find text and undo history.
- Restricted automatic Direct API credentials to their provider origins, cleared stale keys when changing servers and kept echoed credentials out of error notices. Stop now interrupts stalled requests, and retries omit failed turns.
- Made WebMCP honor cancellation, replacement and withdrawal while waiting for tools. Declarative forms omit passwords. Favorites changes invalidate pending approval previews, and agent permission questions appear even when Settings covers the chat.
- Prevented stale WebView2 callbacks from reviving closed tabs or opening an earlier address. Downloads keep the source page and tools, and reopening a session no longer repeats an initial download. Failed addresses remain available for retry.
- Preserved distinct bookmark fragments, pinned tab order, search engine labels and the active profile’s theme. Playground bookmarks and restored tabs follow the new local port. Profile write errors are visible, and failed history deletions can be retried.
- Restored keyboard navigation after closing overlays or switching away from a form. Reopened chats use a fresh agent session and show interrupted tools accurately.

### Changed
- Crowded tab strips keep the selected tab, new-tab button and window controls reachable. Agent choices, Settings, page actions and inspector exports fit a narrow sidebar. New Tab disables unavailable page actions.
- Form Runner keeps unfinished Form and JSON edits in memory when switching tabs. Page feedback follows its tab, and the downloads bar scrolls to older items.

## [1.13.0] - 2026-12-18

### Changed
- The chat composer remembers each agent’s model and effort in your browser profile. Choose from the saved menu before connecting, or use **Connect to load models** to see a new agent’s options without sending a greeting. If a saved choice is unavailable, the browser holds your first message for review.
- On fresh starts, the second tab now opens [Canvas home](https://thomasrohde.github.io/ternlet/canvas/). Try the ferry fare slider, explore five more examples, import JSON or reopen saved work from **Your canvases**. Visiting the introduction leaves your library unchanged.
- Restored document links still open the saved canvas. To return to the introduction, press **Esc** to leave Present, then choose **Canvas → Home**.

## [1.12.0] - 2026-12-18

### Changed
- On a fresh start, MCP Browser selects **Search** in the first tab and loads [WebMCP Canvas](https://thomasrohde.github.io/ternlet/) in the second. This also applies when session restore is off or the only saved tab is a blank New Tab. Restored pages keep their order and the active tab. **Ctrl+T** still opens a single Search tab.
- The GitHub Pages site and old Playground bookmarks open Canvas directly. The built-in WebMCP test fixture remains available through **Ctrl+K** and Settings.

### Added
- Build interactive documents, dashboards and presentations with Canvas. Edit directly or work with an agent through 14 WebMCP tools. Preview proposed changes, keep unrelated edits and export an interactive HTML file. Documents are saved locally in the browser.
- Links to examples and saved documents open in Present mode. Press **Esc** to return to the editor.

## [1.11.0] - 2026-12-18

### Added
- Choose where downloads are saved. In **Settings > General & Omnibox**, the **Download folder** row shows the current folder. Click **Change...** to pick a folder, or **Use default** to go back to the system Downloads folder. The system Downloads folder is the default.
- A bin icon on each finished or failed download in the downloads bar. It moves the file to the Recycle Bin and removes it from the bar. You can restore the file from the Recycle Bin. If Windows cannot recycle the file (for example on a drive with no Recycle Bin), Windows asks before it deletes the file for good.

## [1.10.1] - 2026-12-18

### Changed
- Links in the agent chat now open in a new MCP Browser tab, not in the system default browser. This also applies to links in tool results, tool code and skills. If the active tab is the New Tab page, the link opens in that tab. `mailto:` and `tel:` links still go to the app that Windows uses for them. mcpbrowser does not change your default browser.

## [1.10.0] - 2026-12-18

### Changed
- New layout for the right side panel. The agent chat now fills the panel.
  - Agent chips at the top show each agent. Click a chip to switch to that agent, or click the current agent to connect it. A dot shows if it is connected. The **+** button opens the agent profiles in Settings.
  - **Page tools** and **Trace** are in a drawer at the bottom of the panel. The drawer starts closed. Click a tab to open or close it.
  - **Settings** opens as a sheet over the chat, from the gear in the drawer. Press **Esc** or click outside the sheet to close it.

## [1.9.0] - 2026-12-18

### Added
- Favicons on the Favorites bar and the Favorites page. A favorite shows the icon of its site when the site has one. mcpbrowser saves the icon when you open the site, and for imported favorites it also reads the icons that Edge, Chrome, Brave, Vivaldi or Chromium on this PC already have. Favorites with no icon keep the star (bar) or the letter (page). InPrivate tabs never save icons.

## [1.8.0] - 2026-12-18

### Added
- Import favorites from other browsers. On the Favorites page (`mcpbrowser://favorites`), click **Import** (or **Import from another browser** when the list is empty). The page finds Microsoft Edge, Google Chrome, Brave, Vivaldi, Opera, Opera GX, Chromium, Firefox, LibreWolf and Waterfox profiles on this PC and shows how many favorites each holds. Folders and the favorites bar stay as they were in the other browser. Favorites you already have are not added again, and **Undo** removes an import.
- Import a bookmarks HTML file that any browser can export (for example Safari or a browser on another PC).
- Two new Favorites page tools for agents: `list_favorite_import_sources` and `import_favorites`. An import from an agent needs your approval.

## [1.7.0] - 2026-12-17

### Added
- `browser_capture_screenshot` sends MCP clients an inline PNG alongside the saved path and byte count. Set `includeImage` to `false` for file information only. The text-only Direct LLM API loop retains file information.
- `browser_get_page_info` reports site access hints and the native tool count. It can wait for a page load or a named tool for up to 15 seconds.

### Fixed
- Saved custom packs no longer hide a site's own WebMCP tools by default. Existing packs stay saved. Choose **Tools → Use custom** to explicitly use a pack, or **Use native tools** to switch back.
- A batch of registrations now produces one list update. **Rescan page WebMCP tools** refreshes connected clients without reloading the page or ending a site's temporary grant.
- Obsolete inspector results clear when tools disappear. A queued call is rejected if its tool descriptor changes before approval. An array or object sent as a string now produces a field-specific error.

## [1.6.1] - 2026-12-17

### Fixed
- MCP clients now receive `structuredContent` alongside text when a WebMCP tool declares an output schema. This fixes catalog and inspection calls that worked in the Inspector but failed in the agent. The fix covers HTTP, stdio and namespaced tabs.
- When a client cancels a call or the browser's approval timer expires, the browser removes the abandoned approval. A late click cannot start that pending action. Cancellation cannot undo an action that has already run.

## [1.6.0] - 2026-12-17

### Added
- **Structured input in Tools → Form.** Array and object arguments have labelled multiline JSON fields. Paste a list of IDs or a nested object directly into its field. Syntax errors identify the field, line and column before the page receives a call.

### Fixed
- Form sends arrays, objects and typed choices as their original JSON values. Text that resembles JSON stays text.
- Optional arguments without defaults start unset. You can distinguish omission from an explicit `false`, `0`, `[]` or `{}`.
- Switching between Form and JSON preserves nested values. If Form cannot represent an argument, the editor retains the complete JSON so nothing is silently dropped.

## [1.5.4] - 2026-12-17

### Added
- **Address Bar Predictions from History:** As you type in the address bar, mcpbrowser completes the address inline from sites you visited (typing `git` completes to `github.com`; type past the host to complete the full URL) and shows a dropdown of up to 8 matches. Sites rank by how often and how recently you visited them, and by how well the address or page title matches. Use **↑ / ↓** to pick a row, **Enter** to open it, **Escape** to close the list, and **Backspace** to remove the completed part. Click **×** on a row to remove that site from history. The page is hidden while the list is open, because WebView2 draws above the browser UI.
- **Clear Browsing History:** **Settings → General & Omnibox** shows how many pages are in history (max 5,000 per profile, InPrivate tabs are never saved), has a **Clear history** button, and a switch to turn address bar predictions off.
- **Favorites Page with Agent Tools:** Open `mcpbrowser://favorites`, choose **Manage favorites** in the All Favorites menu, or search "Manage Favorites" in `Ctrl+K`. The page lists your favorites by folder, with search, edit, move, delete, duplicate finder, dead-link check and undo. It also registers 19 WebMCP tools, so an agent can list, search, add, edit, move, sort and delete favorites, rename or remove folders, find duplicates and dead links, suggest favorites to prune, suggest new favorites from your browsing history, suggest folders, and undo its last change.
- **Safer Favorites Changes:** Favorites tools that delete something always ask for your approval, even when the page is allowed. The approval card names the favorites that will change. CDP and custom tools do not work on the Favorites page, and only that page can read or change favorites.

### Changed
- Favorites now have a stable id and an added date. Existing favorites get an id when the app starts.

## [1.5.3] - 2026-12-17

### Added
- **Native Claude API Agent:** The **Direct LLM API** agent now talks to the Claude Messages API directly when the base URL is `https://api.anthropic.com/v1`. Click **Use Claude** under **Settings → Agent Profiles** to fill in the URL and the default model `claude-opus-5-5`. The API key comes from Settings or `ANTHROPIC_API_KEY`. Answers and thinking summaries stream into the chat as they arrive. The agent uses adaptive thinking, automatic prompt caching (each tool step reads the earlier conversation from cache), server-side fallbacks when a safety classifier declines a request, and retries on rate limits and overloads. One prompt can run up to 50 tool steps, and **Stop** cancels a stream at once.

### Changed
- **Direct LLM API Default:** New profiles start with the Claude API preset. Saved Direct API settings do not change.
- **Embedded Claude Code Uses Browser Tools Only:** Claude Code in the Agent panel can no longer run shell commands, edit or read files, or use MCP servers from your own Claude config. It gets only the mcpbrowser tools. The CLI fallback no longer runs with `bypassPermissions`, and the ACP session starts with no built-in tools.
- **Faster Claude Code CLI Agent (your Claude subscription):** When `claude-agent-acp` is not installed, Claude Code now runs as one long-lived `claude -p --input-format stream-json` process for the whole chat instead of a new process per prompt, so follow-up prompts skip the start-up and MCP handshake. **Stop** ends the process, and the next prompt resumes the same conversation with `--resume`.
- **Claude Code CLI Model & Effort Pickers:** The composer shows **Model** (Default, Opus, Sonnet, Haiku, Fable) and **Effort** (Default, Low to Max) pickers for the CLI agent. Your picks are saved and passed as `--model` / `--effort`; *Default* keeps your Claude Code settings.
- **Claude Code CLI Streaming & Guidance:** Text and thinking stream token by token (`--include-partial-messages`). Claude Code also gets a short system-prompt addition that explains the browser, the WebMCP tools, and the approval cards.
- **Clearer Claude Code Errors:** If Claude Code is not signed in, the chat says to run `claude` and sign in with `/login`.
- **Tool Names:** Claude Code tool chips show `browser_navigate` instead of `mcp__mcpbrowser__browser_navigate`.

### Fixed
- **Long agent tool sessions no longer freeze the page for good.** A custom (AI-authored) tool that runs longer than 30 s is now stopped with CDP `Runtime.terminateExecution`, and the agent gets a clear error. Only one custom tool call runs per tab at a time; a second call gets a "still running" error instead of queueing on the page's main thread.
- **Recovery from page crashes and hangs.** mcpbrowser now handles WebView2 `ProcessFailed`. When a page renderer crashes or stops responding, its waiting tool calls fail at once, the tab reloads (at most once a minute), and the chat shows a notice. When the WebView2 browser process exits, all waiting calls fail and a notice asks you to restart. Before, the tab stayed blank and calls waited forever.
- Custom tools that block the page for more than 2 s now return a note that tells the agent to use smaller batches and wait between steps. The authoring skill that agents read now lists these runtime limits.
- Chat history is now saved at most every 1.5 s during an agent run, in compact JSON, instead of rewriting the whole file on the UI thread for every chat entry.

## [1.5.2] - 2026-12-17

### Fixed
- Codex now uses the installed CLI with the ACP adapter when available. The agent panel shows the CLI version and sign-in method, and the composer lists available models.
- Model errors now offer recovery options. You can reconnect or restore a prompt without replaying tool calls. Failed turns stay marked as failed even after partial output.
- **Stop** and **Esc** now interrupt active ACP turns.

### Security
- ACP permission requests now require one-time consent. Stopping a turn or disconnecting dismisses pending requests.
- The direct Codex CLI fallback now runs in a read-only sandbox and receives prompts through standard input.

## [1.5.1] - 2026-12-17

### Added
- **Configurable Approval Wait Time:** Added **Settings → WebMCP Engine & Permissions → Approval Wait Time** (*2 min*, *5 min* default, *15 min*, *1 hour*, or *Never*). It controls how long WebMCP page tools, CDP tools, `browser_save_custom_tools`, `browser_delete_custom_tools`, and `browser_propose_skill_update` wait for you to approve them. Before, these calls gave up after a fixed 120–180 s. *Never* waits until you answer; the agent **Stop** button still cancels the call. A change applies to the next tool call without a restart.

### Fixed
- **Stale Approvals No Longer Run:** Approving a card whose tool call already timed out or was stopped no longer runs the page/CDP tool or saves the custom tools or skill. The card closes and a toast says nothing ran. Stopping a turn also clears its open approval cards.
- **Stop Cancels Direct API Tool Calls:** The Direct API agent now ends the turn at once when you press **Stop** or **Esc**, also while a tool call waits for approval.
- **Agent Switch Handoff:** Clean session handoff, auto-archive of the previous chat, and correct speaker attribution when you switch to a different agent.

## [1.5.0] - 2026-12-17

### Added
- **Agent Attention Sound & Windows Taskbar Feedback:**
  - Plays a subtle Windows system notification chime (`SystemNotification`, 1.5 s debounced) whenever an agent needs approval or finishes a response while `mcpbrowser` is unfocused.
  - Updates the pinned Windows taskbar icon via `ITaskbarList3` with a 16×16 antialiased amber count badge (pending approvals) or green completion dot (finished response), paired with an amber `TBPF_PAUSED` taskbar progress highlight and gentle `FlashWindowEx` pulse that clears automatically when you return to the window.
  - Added **Settings → Agent Notifications** toggles (*Play sound when agent needs attention* and *Show taskbar badge & flash when unfocused*, both ON by default).
- **Curated Color Themes & Collapsible Settings UI:**
  - Reorganized Settings into 8 collapsible sections with live right-aligned summaries (`Appearance & Theme`, `General & Omnibox`, `Agent Notifications`, `Microsoft Edge Import & Logins`, `WebMCP Engine & Permissions`, `Skills & Cached Custom Tools`, `Agent Profiles & External MCP Bridge`, and `Software Updates`).
  - Added 6 curated Light & Dark color themes (**Nordic** default, **Ocean**, **Sage**, **Lavender**, **Warm**, **Graphite**) that replace harsh near-black light-mode buttons with calm, cohesive palettes.

### Fixed
- **Post-Approval Scope Validation on Multi-App Sites:** Fixed `browser_save_custom_tools`, `browser_delete_custom_tools`, `browser_propose_skill_update`, and custom WebMCP tool approvals falsely cancelling with *"tab closed or navigated away"* on path-scoped multi-app URLs like `https://docs.google.com/spreadsheets/d/...` (including `/u/<n>/<app>` multi-account routes) by comparing apples-to-apples via `url_matches_approval_scope`.
- **Tab Bar & Settings Clipping at HiDPI:** Fixed bottom descender clipping on the top dock `Agent | Tools | Trace | Settings` tab bar and Settings segmented controls at 150% Windows scaling, and fixed horizontal text overflow and vertical card shrink-clipping inside Settings.

## [1.4.2] - 2026-12-17

### Added
- **Path-Aware Multi-App Site Scoping (Fixes `docs.new` vs `sheets.new` Collisions):**
  - Custom tool packs (`SiteCustomToolPack`) and Per-Site Skills now support optional `pathPrefix` scoping with longest segment-boundary matching (`CustomToolStore::match_url`).
  - Built-in automatic app scoping separates distinct web apps sharing one origin: `docs.google.com` (`/document`, `/spreadsheets`, `/presentation`, `/forms`, `/drawings`, `/videos`, including `/u/<n>/` multi-account paths), `outlook.office.com` / `outlook.live.com` (`/mail`, `/calendar`, `/people`, `/files`, `/to-do`, `/tasks`, `/bookings`), `*.atlassian.net` (`/wiki`, `/jira`, `/servicedesk`, `/projects`), and `google.com` (`/maps`, `/flights`, `/finance`, `/travel`).
  - Exposed `siteScope` in `browser_get_page_info` and added optional `pathPrefix` overrides to `browser_save_custom_tools`, `browser_delete_custom_tools`, and `browser_propose_skill_update` for any custom/enterprise multi-app host.
  - Added one-time startup migration for legacy unscoped `https://docs.google.com` tool packs and companion site skill files, plus live scope reconciliation on `HostEvent::SourceChanged` for redirects and SPA route transitions.

## [1.4.1] - 2026-12-17

### Fixed
- **WebView2 & canvas SPA resize on window maximize/restore:** Added a GPUI `observe_window_bounds` hook, invoked `ICoreWebView2Controller::NotifyParentWindowPositionChanged()` across bounds/visibility/tab-switch updates, and added a debounced post-resize settle pass (`sync_active_bounds` + `window.dispatchEvent(new Event('resize'))`) so pages like **Google Docs** reflow cleanly to the full maximized viewport.
- **Keep side inspector width fixed on maximize:** Marked the right-hand inspector panel `.fixed()` (still manually resizable via the divider) and added `.min_w_0()` / `.min_h_0()` flex guards so maximizing gives 100% of the newly exposed width to the webpage instead of stretching the sidebar proportionally.

## [1.4.0] - 2026-12-17

### Changed
- **Calmer, task-first Tools Inspector** (following the GPUI Kit Design Guides):
  - The **Run** form now opens directly under the selected tool, so it no longer scrolls away below a long tool list. Click the open tool again to fold its form.
  - Tool rows show one line of description; the open tool shows the full text. Badges are neutral and only appear when they add information: the source badge (for example **`Custom (AI)`**) shows only when the list mixes sources, and `readOnly` / `autoSubmit` now read **Read-only** / **Auto-submit**.
  - The amber custom-tools strip is now a quiet list header (**Custom tools by …**) with **Ask agent** and a **More actions** menu, where **Delete all custom tools** sits one deliberate step away.
  - The **Site skill** card is now one row under the tools, with its preview folded by default. **Input schema** and **JavaScript source** are folded too.
  - Form fields show their full help text under the control instead of a 38-character fragment. Enum choices use a segmented control (or a radio list for more than four choices), and **Form / JSON** uses a segmented control.
  - Results for the open tool appear under its **Run** button.

## [1.3.0] - 2026-12-16

### Added
- **GitHub Releases Auto-Updater:**
  - Periodically checks `https://api.github.com/repos/ThomasRohde/ternlet/releases` on startup and on a user-configurable interval (**1h · 6h · 24h · 7d**) with optional pre-release support, **Skip Version**, and optional background auto-download.
  - Verifies downloaded installers strictly from `https://github.com/ThomasRohde/ternlet/releases/download/...` against the release's `SHA256SUMS.txt` before allowing installation, and launches Inno Setup with `/SILENT /SP- /CLOSEAPPLICATIONS /RESTARTAPPLICATIONS` on **Install & Restart**.
  - Added a TitleBar update pill, an inline Update Bar above the WebView2 viewport, a **Settings → Software Updates (GitHub Releases)** panel, and a **Check for Updates** `Ctrl+K` Command Palette action.

### Fixed
- **Long tool-call approval cards no longer push Approve/Deny buttons off-screen:** Pinned action buttons right below the approval card header, capped payload previews (JSON args, JS tool code, and skill proposals) to a bounded scrollable `190px` viewport (with 16 KB display truncation for huge payloads), and made the approvals stack scrollable.

## [1.2.0] - 2026-12-16

### Added
- **Two-Layer Self-Improving Skill Architecture (Global + Per-Site):**
  - **Global Authoring Skill** (`Profiles/<profile>/skills/custom-webmcp-authoring.md`) for reusable cross-site patterns (selectors, React/Vue setters, Canvas/WebGL extraction, `window` keyboard events, conditional modals, and batch tool design).
  - **Per-Site Skills** (`Profiles/<profile>/skills/sites/<origin-slug>.md`) for origin-specific state schemas, DOM quirks, workflows, and strategy — isolated from InPrivate tabs.
  - New `browser_get_site_skill` MCP tool and `hasSiteSkill` flag on `browser_get_page_info` so agents automatically discover and load site playbooks during everyday browsing; `browser_get_authoring_skill` now returns both the Global Skill and active Per-Site Skill together.
  - Scoped `browser_propose_skill_update` (`scope: "site" | "global"`) with distinct **`SITE SKILL (<origin>)`** and **`GLOBAL SKILL`** approval cards.
  - Live **Site Skill** preview card in the **Tools Inspector** plus an inline **Per-Site Skill Editor** and **Per-Site Skills** manager in **Settings**.
- **Batch & Compound Tool Guidance:**
  - Updated the default authoring skill and **Generate Custom Tools with AI** prompts to proactively build safe, bounded batch tools (e.g., `play_moves({ directions, stopOnNoChange })`, `fill_form`, `bulk_action`) wherever sequential actions make sense.

## [1.1.0] - 2026-12-16

### Added
- **AI-Synthesized Custom WebMCP Tools (Site Tool Cache):**
  - Turn any non-WebMCP website (verified live on [`play2048.co`](https://play2048.co/)) into a WebMCP-enabled site: click **Generate Custom Tools with AI** in the Tools panel (or ask any embedded agent) to analyze the live DOM, synthesize reusable JS tools, verify them live, and cache them per origin under `%LOCALAPPDATA%\mcpbrowser\Profiles\<profile>\custom-tools.json`.
  - **CSP-Proof Execution:** Cached custom tools execute via WebView2 CDP `Runtime.evaluate` (`awaitPromise: true`, `userGesture: true`), working cleanly even on strict-CSP sites while remaining strictly isolated from InPrivate tabs.
  - **Mandatory Human Code Review:** `browser_save_custom_tools` always surfaces an in-app approval card displaying the target origin and full JS implementation before caching.
  - **Clear Custom vs. Native Distinction & 1-Click Native Revert:** Custom tools display a distinct amber **`N custom`** URL pill, **`Custom (AI)`** tool badges, and a collapsible JS code viewer with **Refine** / **Delete** controls. Whenever a site later ships native WebMCP tools, a prominent banner offers 1-click **Revert to Native Tools**, **Delete Custom Cache**, or **Keep Custom**.
- **Built-In Self-Improving Custom Tool Authoring Skill:**
  - Ships a curated Markdown playbook (`skills/custom-webmcp-authoring.md`) readable via `browser_get_authoring_skill` and editable in **Settings → Custom Tools Authoring Skill** (with live size indicator, **Reset to Default**, and a **Cached Custom Tool Sites** manager).
  - Agents can suggest reusable cross-site lessons via `browser_propose_skill_update`, surfaced as an explicit **[Add to Skill] / [Dismiss]** approval card.
- **New Built-In MCP Tools:** `browser_inspect_dom`, `browser_save_custom_tools`, `browser_delete_custom_tools`, `browser_get_authoring_skill`, and `browser_propose_skill_update`.

### Fixed
- Increased Windows main-thread stack reserve to 8 MB (`/STACK:8388608`) in `crates/app/build.rs` to prevent debug-build stack overflows on deep GPUI builder trees.

## [1.0.1] - 2026-12-16

### Fixed
- **Top-bar dropdown menus no longer clip behind the WebView2 viewport:** Switched the TitleBar (`...` Tab & Window Actions, Profile / InPrivate menu), NavBar **All Favorites**, and Favorites Bar **Favorites** menus to theme-aware native Win32 popup menus (`TrackPopupMenuEx` with Light/Dark theme sync via `uxtheme.dll`) that float cleanly above WebView2 child HWNDs without airspace clipping, with cascading folder submenus for Favorites.

## [1.0.0] - 2026-12-15

### Added
- **Real Daily-Driver Browser Foundation:**
  - Native GPU-rendered **New Tab / Start Page** (`mcpbrowser://newtab`) with time-of-day greeting, centered Smart Omnibox search card, dismissible **Continue from Microsoft Edge** banner, Bookmarks & Top Sites speed dial, and Recently Closed Tabs quick restore.
  - **Smart Omnibox** distinguishing URLs, `localhost`, IPv4 addresses, and web search queries across **Google, DuckDuckGo, Bing, Perplexity, and Kagi**.
  - Per-profile persistent storage under `%LOCALAPPDATA%\mcpbrowser\Profiles\<profile>\` (`settings.json`, `history.json`, `session.json`, `chats.json`, `webview-userdata/`) with automatic one-time migration from legacy `.mcpbrowser-settings.json`.
  - **Session Restore** on startup and **`Ctrl+Shift+T` Closed-Tab Recovery**.
- **Continue from Microsoft Edge (`edge-import` + `extensions/edge-handoff`):**
  - Automatic **Windows OS Primary Account SSO** (`AllowSingleSignOnUsingOSPrimaryAccount = true`) for seamless Microsoft 365 / Entra ID sign-in.
  - New `edge-import` crate discovering local Edge profiles (`Local State`), importing Bookmarks (preserving folders), shadow-copying SQLite History, decrypting DPAPI `v10` cookies into WebView2's `ICoreWebView2CookieManager`, and transparently reporting Edge 127+ `v20` App-Bound Encrypted cookies.
  - **Bundled Manifest V3 Edge Companion Extension** (`extensions/edge-handoff/`) + authenticated localhost `POST /handoff` endpoint (`Bearer` pairing token) for 1-click transfer of any live Edge tab — including `HttpOnly` and `v20` cookies — straight into `mcpbrowser`.
  - Clipboard / text importer supporting Cookie-Editor JSON and Netscape `cookies.txt` format.
- **Everyday Browser Superpowers:**
  - Real tab **Favicons** (`ICoreWebView2_15::GetFavicon`), live **Audio indicator & click-to-mute** (`ICoreWebView2_8`), **Pinned Tabs**, middle-click tab close, Duplicate / Close Other Tabs menu.
  - **Per-Tab Zoom** (`Ctrl+=`, `Ctrl+-`, `Ctrl+0`) with URL-bar zoom reset pill.
  - **Find in Page** (`Ctrl+F`) inline bar with Next / Prev / Esc.
  - **Download Manager** (`Ctrl+J`) hooked via `ICoreWebView2_4::add_DownloadStarting` with live progress, Open File, and Show in Folder.
  - **Multi-Profile Switcher** & ephemeral **InPrivate Tabs** (`Ctrl+Shift+N`) via `ICoreWebView2Environment10::CreateCoreWebView2ControllerOptions`.
- **Universal AI Browsing & Context Menu:**
  - Built-in universal web tools (`browser_read_page`, `browser_get_selection`, `browser_extract_links`, `browser_capture_screenshot`) so every embedded AI agent works on *any* website, not only WebMCP-enabled pages.
  - Native webpage right-click menu entries (**Ask AI Agent about selection** and **Summarize page with AI Agent**) via `ICoreWebView2_11::add_ContextMenuRequested`.
  - **`@tab` multi-tab context chips** in the Agent composer for cross-tab comparisons.
  - **Persistent AI Chat History** per profile (`chats.json`), searchable from `Ctrl+K`.
- **v1.0.0 Packaging:**
  - Lightweight Inno Setup 6 installer (`mcpbrowser-Setup-1.0.0-x64.exe`) bundling `extensions/edge-handoff/` while continuing to reuse the system Evergreen WebView2 Runtime.

### Changed
- Removed the `Playground` button from the TitleBar and switched startup from the demo Playground to the native New Tab / Start Page. The built-in WebMCP Test Fixture remains available under `Ctrl+K → Open Built-in WebMCP Test Fixture` and Settings.

## [0.1.0] - 2026-12-15

### Added
- Initial Windows-native GPU WebMCP test browser (`GPUI` + `gpui-kit` 1.0 + Edge WebView2), dual-mode WebMCP runtime, Tools Inspector & Schema Form Runner, embedded multi-agent workspace (Antigravity, GitHub Copilot, Claude Code, OpenAI Codex, Direct LLM API, Custom ACP), and lightweight Inno Setup 6 installer.
