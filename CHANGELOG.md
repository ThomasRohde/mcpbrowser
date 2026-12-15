# Changelog

All notable changes to `mcpbrowser` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-15

### Added
- **Windows-Native GPU Browser Shell (`GPUI` + `gpui-kit` 1.0 + Edge WebView2):**
  - Multi-tab browser reusing the system Evergreen Microsoft Edge WebView2 Runtime (no bundled Chromium).
  - Custom frameless `TitleBar` with embedded app logo, Taskbar/Alt+Tab Win32 icon, and synced Dark / Light theme switching across GPUI, Windows DWM border, WebView2 `prefers-color-scheme`, and the built-in Playground.
  - Persistent Bookmarks (`Ctrl+K` + URL-bar star + slim bookmark bar) and a 3-region bottom `StatusBar`.
  - Global keyboard shortcuts (`Ctrl+K`, `Ctrl+L`/`Alt+D`, `Ctrl+T`, `Ctrl+W`, `Ctrl+Tab`, `Ctrl+1..9`, `Alt+Left/Right`, `Ctrl+R`/`F5`, `Ctrl+I`, `Ctrl+Shift+I`, `Ctrl+B`, `F12`, `Esc`) forwarded cleanly from WebView2 via `AcceleratorKeyPressed`.
- **Dual-Mode WebMCP Runtime (`webmcp-bridge-js` + `webview-host`):**
  - Current W3C draft `document.modelContext.registerTool(..., { signal })`, `waitForToolsUntil`, `outputSchema`, `annotations.readOnlyHint`, and `client.requestUserInteraction`.
  - Toggleable legacy `navigator.modelContext` compatibility (`provideContext`, `clearContext`, `unregisterTool`).
  - Zero-JS declarative `<form toolname="..." tooldescription="..." toolautosubmit>` scanner with `SubmitEvent.agentInvoked` and `event.respondWith(...)`, plus in-page form highlighting.
  - Optional `--enable-features=WebMCPTesting` native Chromium flag toggle and live CDP probing.
- **Developer-Grade WebMCP Tools Inspector & Bundled Playground:**
  - Bundled local **Nordic Audio Studio Playground** exercising imperative tools, declarative forms, `AbortSignal`, legacy compat, and in-page HITL confirmation modals.
  - Auto-generated **Schema Form Mode** (`Input`, `Switch`, enum chips) alongside **Raw JSON Mode**, `tree-sitter-json` syntax-highlighted schemas and results, live **Conformance Scorecards**, and Markdown / JSON report export.
- **Embedded Multi-Agent Workspace (`agent-host` + `mcp-hub`):**
  - Supports **Antigravity (`agy acp --stdio`)**, **GitHub Copilot (`copilot --acp`)**, **Claude Code**, **OpenAI Codex**, **Direct LLM API** (OpenAI-compatible `/v1/chat/completions`), **Gemini CLI**, and **Custom ACP** profiles.
  - Local `rmcp` Streamable HTTP MCP server (`127.0.0.1:<port>/mcp`) + built-in `--mcp-stdio-bridge` with `notifications/tools/list_changed` and Active-Tab / All-Tabs-Namespaced exposure policies.
  - Antigravity/Codex-inspired spacious Agent panel with upward composer menus (Agent, live ACP Model / Thinking Level, Mode / Tool Safety), `Enter`-to-send / `Shift+Enter` newline, zero-friction auto-connect, `MessageScroller` auto-scroll, spring-animated `Collapsible` tool-call cards, inline HITL approval cards with persistent Origin Permission Memory, and Multi-Chat Session History.
- **Lightweight Windows Packaging:**
  - Single stripped `mcpbrowser.exe` GUI binary (no console window) and ~11 MB Inno Setup 6 Windows installer (`mcpbrowser-Setup-0.1.0-x64.exe`) with SHA-256 checksums.
