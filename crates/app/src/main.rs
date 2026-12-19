#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod browser;
mod favicon_cache;
mod favorites;
mod omnibox;
mod playground_server;
mod report;
mod settings;
mod storage;
mod theme;
mod tool_form;
mod updater;
mod url_suggest;
mod webview_element;

use std::sync::Arc;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

use crate::browser::BrowserApp;
use crate::settings::AppSettings;

fn main() {
    // Subprocess mode: tiny stdio-to-TCP MCP bridge spawned by ACP agents (e.g., Antigravity).
    let mut args = std::env::args().skip(1);
    if let Some(flag) = args.next() {
        if flag == "--mcp-stdio-bridge" {
            if let Some(addr) = args.next() {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("tokio runtime for mcp-stdio-bridge");
                if let Err(err) = rt.block_on(mcp_hub::run_stdio_bridge(&addr)) {
                    eprintln!("mcp-stdio-bridge error: {err}");
                    std::process::exit(1);
                }
                // A blocking stdin read can outlive a closed private socket.
                // This helper is done, so do not wait for the adapter's pipe.
                rt.shutdown_background();
                return;
            }
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    storage::migrate_legacy_settings_if_needed();
    let (profile, initial_settings) = AppSettings::load_active(storage::settings_path_for_profile);

    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("ternlet-tokio")
            .build()
            .expect("failed to build Tokio runtime"),
    );

    let playground_url = playground_server::start_playground_server()
        .expect("failed to start local WebMCP playground server");
    tracing::info!("WebMCP Playground running at {playground_url}");
    let favorites_base_url = playground_server::start_favorites_server()
        .expect("failed to start local Favorites page server");

    let (mcp_hub, mcp_cmd_rx) = runtime
        .block_on(mcp_hub::start_mcp_hub())
        .expect("failed to start local MCP hub");

    let mut mcp_cmd_rx = Some(mcp_cmd_rx);

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            browser::bind_browser_keys(cx);
            theme::apply_app_theme(
                initial_settings.theme_preset,
                initial_settings.dark_mode,
                cx,
            );

            let bounds = Bounds::centered(None, size(px(1480.0), px(920.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(800.0), px(500.0))),
                ..TitleBar::window_options()
            };

            let initial_url = playground_url.clone();
            let favorites_base = favorites_base_url.clone();
            let rt = runtime.clone();
            let hub = mcp_hub.clone();
            let cmd_rx = mcp_cmd_rx.take();

            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title("Ternlet");
                cx.new(|cx| BrowserApp::new(
                    profile, initial_settings, initial_url, favorites_base, rt, hub, cmd_rx, window, cx,
                ))
            })
            .detach_and_log_err(cx);
        });
}
