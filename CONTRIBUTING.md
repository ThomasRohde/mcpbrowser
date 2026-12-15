# Contributing to `mcpbrowser`

Thank you for your interest in contributing to `mcpbrowser`!

## Prerequisites (Windows)

- **Rust toolchain** (edition 2024, `rustc` 1.88+ via `rustup`)
- **Microsoft Edge WebView2 Evergreen Runtime** (pre-installed on Windows 11 and modern Windows 10)
- **Windows 10/11 SDK** (`rc.exe` for embedding the Windows application icon via `winresource`)
- **Inno Setup 6** (optional — only needed to build the Windows `.exe` installer locally)

## Workspace Architecture

| Crate | Purpose |
|---|---|
| `crates/webmcp-protocol` | Shared WebMCP tool descriptors, JSON bridge messages, and protocol trace types |
| `crates/webmcp-bridge-js` | Injected JavaScript WebMCP runtime (imperative + declarative `<form>` + legacy compat) and bundled Playground HTML |
| `crates/webview-host` | Direct Windows Edge WebView2 COM host (`webview2-com`), CDP bridge, shortcut forwarding, DWM/theme sync |
| `crates/mcp-hub` | Local `rmcp` Streamable HTTP MCP server + `--mcp-stdio-bridge` adapter with multi-tab exposure policies |
| `crates/agent-host` | Embedded ACP (`agent-client-protocol`), Claude/Codex CLI, and Direct OpenAI-compatible LLM tool loop |
| `crates/app` | GPUI + `gpui-kit` 1.0 native desktop UI, Command Palette, Tools Inspector, Agent Chat, Settings, and Conformance Reports |

## Development Workflow

```powershell
# Run unit tests across all workspace crates
cargo test --workspace

# Run the browser locally (opens the built-in WebMCP Playground)
cargo run --bin mcpbrowser

# Build the release executable and lightweight Windows installer
.\installer\build-installer.ps1
```

## Guidelines

- **Windows WebView2 Z-Order:** WebView2 renders as a native Win32 child `HWND` above GPUI's DirectX surface. Any full-window overlay (such as the `Ctrl+K` Command Palette) must hide the viewport via `WebViewHost::set_viewport_visible(false)` while open and restore it on close. Right-dock popups stay inside the GPUI dock with no HWND overlap.
- **No Bundled Chromium:** Always reuse the system Evergreen WebView2 Runtime (`PCWSTR::null()`).
- **Keep Zero Warnings:** Ensure `cargo test --workspace` compiles cleanly without compiler warnings before opening a PR.
