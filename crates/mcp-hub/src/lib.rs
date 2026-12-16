//! Local Streamable HTTP & stdio-bridge MCP server exposing WebView2 WebMCP tools
//! to both embedded agents and external MCP clients (e.g., Antigravity, Claude Desktop).

use std::borrow::Cow;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use rmcp::ErrorData as McpError;
use rmcp::ServiceExt as _;
use rmcp::handler::server::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    JsonObject, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
    SubscriptionFilter, Tool, ToolAnnotations, ToolsCapability,
};
use rmcp::service::{NotificationContext, RequestContext, RoleServer, SubscriptionContext};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc, oneshot};
use uuid::Uuid;
use webmcp_protocol::{CookieSpec, TabId, ToolContentBlock, ToolDescriptor, ToolInvocationResult};

/// Controls which open tabs' WebMCP tools are exposed to connected agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TabExposurePolicy {
    /// Expose only the active tab's WebMCP tools (clean unprefixed tool names).
    #[default]
    ActiveTabOnly,
    /// Expose active tab tools directly AND background tab tools namespaced as `tab<N>__<name>`.
    AllTabsNamespaced,
}

impl TabExposurePolicy {
    pub fn label(&self) -> &'static str {
        match self {
            Self::ActiveTabOnly => "Active Tab Only",
            Self::AllTabsNamespaced => "All Tabs (Namespaced)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabSummary {
    pub id: TabId,
    pub title: String,
    pub url: String,
    pub origin: String,
    pub tool_count: usize,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TabToolsSnapshot {
    pub id: TabId,
    pub title: String,
    pub url: String,
    pub origin: String,
    pub tools: Vec<ToolDescriptor>,
}

#[derive(Debug, Clone)]
pub struct BrowserSnapshot {
    pub active_tab: TabId,
    pub active_url: String,
    pub active_title: String,
    pub active_origin: String,
    pub active_tools: Vec<ToolDescriptor>,
    pub tabs: Vec<TabSummary>,
    pub all_tab_tools: Vec<TabToolsSnapshot>,
    pub exposure_policy: TabExposurePolicy,
}

impl Default for BrowserSnapshot {
    fn default() -> Self {
        Self {
            active_tab: TabId(1),
            active_url: String::new(),
            active_title: String::new(),
            active_origin: String::new(),
            active_tools: Vec::new(),
            tabs: Vec::new(),
            all_tab_tools: Vec::new(),
            exposure_policy: TabExposurePolicy::ActiveTabOnly,
        }
    }
}

/// Commands dispatched from an MCP client or Direct LLM runner into the GPUI browser UI.
pub enum McpCommand {
    InvokePageTool {
        call_id: String,
        tab_id: TabId,
        tool_name: String,
        arguments: Value,
        origin: String,
        read_only_hint: bool,
        response_tx: oneshot::Sender<Result<ToolInvocationResult, String>>,
    },
    Navigate {
        url: String,
        response_tx: oneshot::Sender<Result<String, String>>,
    },
    SwitchTab {
        tab_id: TabId,
        response_tx: oneshot::Sender<Result<String, String>>,
    },
    HandoffSession {
        url: String,
        cookies: Vec<CookieSpec>,
        response_tx: oneshot::Sender<Result<String, String>>,
    },
    SyncCookies {
        cookies: Vec<CookieSpec>,
        response_tx: oneshot::Sender<Result<String, String>>,
    },
    RunCdp {
        tab_id: TabId,
        tool_name: String,
        method: String,
        params_json: String,
        response_tx: oneshot::Sender<Result<String, String>>,
    },
}

struct SharedHubState {
    snapshot: RwLock<BrowserSnapshot>,
    cmd_tx: mpsc::UnboundedSender<McpCommand>,
    tools_changed_tx: broadcast::Sender<()>,
    handoff_token: String,
}

/// Lightweight OpenAI-compatible tool spec for Direct LLM API callers.
#[derive(Debug, Clone, Serialize)]
pub struct EffectiveToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

/// Handle held by the GPUI app to update live browser state and query the MCP endpoints.
#[derive(Clone)]
pub struct McpHubHandle {
    endpoint_url: String,
    handoff_url: String,
    handoff_token: String,
    stdio_bridge_addr: String,
    shared: Arc<SharedHubState>,
}

impl McpHubHandle {
    pub fn endpoint_url(&self) -> &str {
        &self.endpoint_url
    }

    pub fn handoff_url(&self) -> &str {
        &self.handoff_url
    }

    pub fn handoff_token(&self) -> &str {
        &self.handoff_token
    }

    /// Loopback TCP address for `mcpbrowser --mcp-stdio-bridge <addr>` (used by ACP agents
    /// that connect to MCP servers over stdio, such as Antigravity `agy acp`).
    pub fn stdio_bridge_addr(&self) -> &str {
        &self.stdio_bridge_addr
    }

    /// Ready-to-paste JSON configuration snippet for external MCP clients.
    pub fn mcp_json_snippet(&self) -> String {
        serde_json::to_string_pretty(&serde_json::json!({
            "mcpServers": {
                "mcpbrowser": {
                    "type": "http",
                    "url": self.endpoint_url
                }
            }
        }))
        .unwrap_or_default()
    }

    /// Replace the live browser snapshot and notify connected MCP clients if exposed tools changed.
    pub fn update_snapshot(&self, next: BrowserSnapshot) {
        let tools_changed = {
            let mut guard = self.shared.snapshot.write().expect("snapshot lock poisoned");
            let changed = guard.active_tab != next.active_tab
                || guard.active_origin != next.active_origin
                || guard.exposure_policy != next.exposure_policy
                || guard.active_tools != next.active_tools
                || (next.exposure_policy == TabExposurePolicy::AllTabsNamespaced
                    && guard.all_tab_tools != next.all_tab_tools);
            *guard = next;
            changed
        };
        if tools_changed {
            let _ = self.shared.tools_changed_tx.send(());
        }
    }

    /// Return the currently exposed tools (builtin + active/all-tab WebMCP tools) as OpenAI-compatible specs.
    pub fn list_effective_tools(&self) -> Vec<EffectiveToolSpec> {
        let snap = self
            .shared
            .snapshot
            .read()
            .expect("snapshot lock poisoned")
            .clone();
        collect_exposed_rmcp_tools(&snap)
            .into_iter()
            .map(|t| EffectiveToolSpec {
                name: t.name.into_owned(),
                description: t.description.map(|d| d.into_owned()).unwrap_or_default(),
                parameters: Value::Object((*t.input_schema).clone()),
            })
            .collect()
    }

    /// Execute any exposed tool directly through the same router & HITL gate as MCP clients.
    pub async fn execute_tool_direct(&self, name: &str, args: Value) -> Result<String, String> {
        execute_tool_shared(&self.shared, name, args).await
    }
}

/// Load or create a persistent pairing token stored in `%LOCALAPPDATA%\mcpbrowser\handoff-token`
/// so the Edge Companion Extension only needs to be paired once across restarts.
fn load_or_create_handoff_token() -> String {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let token_path = std::path::PathBuf::from(local_app_data)
            .join("mcpbrowser")
            .join("handoff-token");
        if let Ok(existing) = std::fs::read_to_string(&token_path) {
            let trimmed = existing.trim();
            if trimmed.len() >= 32 {
                return trimmed.to_string();
            }
        }
        let fresh = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        if let Some(parent) = token_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&token_path, &fresh);
        return fresh;
    }
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

/// Start the local Streamable HTTP MCP server AND stdio-bridge TCP listener on `127.0.0.1:0`,
/// plus the authenticated Edge Companion handoff/sync server (preferring `127.0.0.1:47891`).
pub async fn start_mcp_hub() -> Result<(McpHubHandle, mpsc::UnboundedReceiver<McpCommand>)> {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (tools_changed_tx, _) = broadcast::channel(32);
    let handoff_token = load_or_create_handoff_token();

    let shared = Arc::new(SharedHubState {
        snapshot: RwLock::new(BrowserSnapshot::default()),
        cmd_tx,
        tools_changed_tx,
        handoff_token: handoff_token.clone(),
    });

    let shared_for_factory = shared.clone();
    let service = StreamableHttpService::new(
        move || {
            Ok(McpHubHandler {
                shared: shared_for_factory.clone(),
            })
        },
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default(),
    );

    let router = Router::new()
        .nest_service("/mcp", service)
        .route("/health", get(handle_health_get).options(handle_handoff_options))
        .route(
            "/handoff",
            post(handle_handoff_post).options(handle_handoff_options),
        )
        .route(
            "/sync-cookies",
            post(handle_sync_cookies_post).options(handle_handoff_options),
        )
        .layer(DefaultBodyLimit::max(32 * 1024 * 1024))
        .with_state(shared.clone());

    // Prefer stable port 47891 so the Edge Companion Extension works with zero URL changes across restarts.
    let listener = match TcpListener::bind("127.0.0.1:47891").await {
        Ok(l) => l,
        Err(_) => TcpListener::bind("127.0.0.1:0")
            .await
            .context("failed to bind local MCP hub listener")?,
    };
    let addr = listener.local_addr()?;
    let endpoint_url = format!("http://127.0.0.1:{}/mcp", addr.port());
    let handoff_url = format!("http://127.0.0.1:{}", addr.port());

    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let meta_path = std::path::PathBuf::from(local_app_data)
            .join("mcpbrowser")
            .join("handoff.json");
        if let Some(parent) = meta_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let meta = serde_json::json!({
            "handoffUrl": handoff_url,
            "token": handoff_token,
            "mcpUrl": endpoint_url,
        });
        if let Ok(json) = serde_json::to_string_pretty(&meta) {
            let _ = std::fs::write(meta_path, json);
        }
    }

    tokio::spawn(async move {
        if let Err(err) = axum::serve(listener, router).await {
            tracing::error!("MCP hub HTTP server exited with error: {err}");
        }
    });

    let shared_for_tcp = shared.clone();
    let tcp_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .context("failed to bind local MCP stdio-bridge TCP listener")?;
    let stdio_bridge_addr = tcp_listener.local_addr()?.to_string();

    tokio::spawn(async move {
        loop {
            match tcp_listener.accept().await {
                Ok((stream, _peer)) => {
                    let handler = McpHubHandler {
                        shared: shared_for_tcp.clone(),
                    };
                    tokio::spawn(async move {
                        match handler.serve(stream).await {
                            Ok(running) => {
                                let _ = running.waiting().await;
                            }
                            Err(err) => {
                                tracing::debug!("MCP stdio-bridge session ended: {err}");
                            }
                        }
                    });
                }
                Err(err) => {
                    tracing::error!("MCP stdio-bridge accept error: {err}");
                    break;
                }
            }
        }
    });

    tracing::info!(
        "Local WebMCP MCP Hub listening at {endpoint_url} (stdio-bridge tcp://{stdio_bridge_addr})"
    );

    Ok((
        McpHubHandle {
            endpoint_url,
            handoff_url,
            handoff_token,
            stdio_bridge_addr,
            shared,
        },
        cmd_rx,
    ))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HandoffPayload {
    url: String,
    #[serde(default)]
    cookies: Vec<CookieSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncCookiesPayload {
    #[serde(default)]
    cookies: Vec<CookieSpec>,
}

fn cors_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Authorization, Content-Type"),
    );
    headers
}

async fn handle_health_get() -> impl IntoResponse {
    (
        StatusCode::OK,
        cors_headers(),
        Json(serde_json::json!({ "ok": true, "app": "mcpbrowser" })),
    )
}

async fn handle_handoff_options() -> impl IntoResponse {
    (StatusCode::NO_CONTENT, cors_headers())
}

async fn handle_sync_cookies_post(
    State(shared): State<Arc<SharedHubState>>,
    headers: HeaderMap,
    Json(payload): Json<SyncCookiesPayload>,
) -> impl IntoResponse {
    let cors = cors_headers();
    let expected = format!("Bearer {}", shared.handoff_token);
    let provided = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if provided != expected {
        return (
            StatusCode::UNAUTHORIZED,
            cors,
            Json(serde_json::json!({
                "ok": false,
                "error": "Invalid or missing Bearer pairing token"
            })),
        );
    }

    let (tx, rx) = oneshot::channel();
    if shared
        .cmd_tx
        .send(McpCommand::SyncCookies {
            cookies: payload.cookies,
            response_tx: tx,
        })
        .is_err()
    {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            cors,
            Json(serde_json::json!({
                "ok": false,
                "error": "mcpbrowser UI is not running"
            })),
        );
    }

    match tokio::time::timeout(Duration::from_secs(30), rx).await {
        Ok(Ok(Ok(msg))) => (
            StatusCode::OK,
            cors,
            Json(serde_json::json!({ "ok": true, "message": msg })),
        ),
        Ok(Ok(Err(err))) => (
            StatusCode::BAD_REQUEST,
            cors,
            Json(serde_json::json!({ "ok": false, "error": err })),
        ),
        _ => (
            StatusCode::GATEWAY_TIMEOUT,
            cors,
            Json(serde_json::json!({ "ok": false, "error": "Cookie sync timed out" })),
        ),
    }
}

async fn handle_handoff_post(
    State(shared): State<Arc<SharedHubState>>,
    headers: HeaderMap,
    Json(payload): Json<HandoffPayload>,
) -> impl IntoResponse {
    let cors = cors_headers();
    let expected = format!("Bearer {}", shared.handoff_token);
    let provided = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if provided != expected {
        return (
            StatusCode::UNAUTHORIZED,
            cors,
            Json(serde_json::json!({
                "ok": false,
                "error": "Invalid or missing Bearer pairing token"
            })),
        );
    }

    let url = payload.url.trim().to_string();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return (
            StatusCode::BAD_REQUEST,
            cors,
            Json(serde_json::json!({
                "ok": false,
                "error": "Handoff URL must start with http:// or https://"
            })),
        );
    }

    let (tx, rx) = oneshot::channel();
    if shared
        .cmd_tx
        .send(McpCommand::HandoffSession {
            url,
            cookies: payload.cookies,
            response_tx: tx,
        })
        .is_err()
    {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            cors,
            Json(serde_json::json!({
                "ok": false,
                "error": "mcpbrowser UI is not running"
            })),
        );
    }

    match tokio::time::timeout(Duration::from_secs(10), rx).await {
        Ok(Ok(Ok(msg))) => (
            StatusCode::OK,
            cors,
            Json(serde_json::json!({ "ok": true, "message": msg })),
        ),
        Ok(Ok(Err(err))) => (
            StatusCode::BAD_REQUEST,
            cors,
            Json(serde_json::json!({ "ok": false, "error": err })),
        ),
        _ => (
            StatusCode::GATEWAY_TIMEOUT,
            cors,
            Json(serde_json::json!({ "ok": false, "error": "Handoff timed out" })),
        ),
    }
}

/// Runs as a tiny stdio MCP server subprocess that bridges stdin/stdout directly
/// to the main `mcpbrowser` process's `rmcp` TCP listener.
pub async fn run_stdio_bridge(addr: &str) -> Result<()> {
    let stream = tokio::net::TcpStream::connect(addr)
        .await
        .with_context(|| format!("failed to connect to mcpbrowser stdio-bridge at {addr}"))?;
    let (mut tcp_read, mut tcp_write) = stream.into_split();
    let mut stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();

    let c2s = tokio::io::copy(&mut stdin, &mut tcp_write);
    let s2c = tokio::io::copy(&mut tcp_read, &mut stdout);

    tokio::select! {
        res = c2s => { let _ = res; }
        res = s2c => { let _ = res; }
    }
    Ok(())
}

#[derive(Clone)]
struct McpHubHandler {
    shared: Arc<SharedHubState>,
}

impl ServerHandler for McpHubHandler {
    fn get_info(&self) -> ServerConfig {
        let mut tools_cap = ToolsCapability::default();
        tools_cap.list_changed = Some(true);
        let mut capabilities = ServerCapabilities::default();
        capabilities.tools = Some(tools_cap);

        let mut info = Implementation::default();
        info.name = "mcpbrowser".to_string();
        info.version = env!("CARGO_PKG_VERSION").to_string();

        let mut cfg = ServerConfig::default();
        cfg.capabilities = capabilities;
        cfg.server_info = info;
        cfg.instructions = Some(
            "Connected to mcpbrowser (Microsoft Edge WebView2). \
             Use `browser_get_page_info` to see the active webpage and its WebMCP tools, \
             `browser_read_page` / `browser_get_selection` / `browser_extract_links` / `browser_capture_screenshot` to read and inspect ANY webpage, \
             `browser_list_tabs` / `browser_switch_tab` / `browser_navigate` to manage tabs, \
             and call any discovered webpage WebMCP tools directly."
                .to_string(),
        );
        cfg
    }

    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        let peer = context.peer.clone();
        let mut rx = self.shared.tools_changed_tx.subscribe();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(()) | Err(broadcast::error::RecvError::Lagged(_)) => {
                        if peer.notify_tool_list_changed().await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    fn accepted_subscription_filter(
        &self,
        requested: &SubscriptionFilter,
    ) -> Option<SubscriptionFilter> {
        let mut accepted = SubscriptionFilter::default();
        if requested.tools_list_changed == Some(true) {
            accepted.tools_list_changed = Some(true);
        }
        Some(accepted)
    }

    async fn listen(&self, subscription: SubscriptionContext) -> Result<(), McpError> {
        let mut rx = self.shared.tools_changed_tx.subscribe();
        let sink = subscription.sink();
        loop {
            tokio::select! {
                _ = subscription.cancelled() => break,
                recv = rx.recv() => {
                    match recv {
                        Ok(()) | Err(broadcast::error::RecvError::Lagged(_)) => {
                            if sink.notify_tool_list_changed().await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
        Ok(())
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let snap = self
            .shared
            .snapshot
            .read()
            .expect("snapshot lock poisoned")
            .clone();
        let mut result = ListToolsResult::default();
        result.tools = collect_exposed_rmcp_tools(&snap);
        Ok(result)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let name = request.name.as_ref();
        let args = request
            .arguments
            .map(Value::Object)
            .unwrap_or_else(|| serde_json::json!({}));

        match execute_tool_shared(&self.shared, name, args).await {
            Ok(text) => Ok(CallToolResult::success(vec![ContentBlock::text(text)]).into()),
            Err(err) => Ok(CallToolResult::error(vec![ContentBlock::text(err)]).into()),
        }
    }
}

fn collect_exposed_rmcp_tools(snap: &BrowserSnapshot) -> Vec<Tool> {
    let mut tools = builtin_browser_tools();
    for desc in &snap.active_tools {
        tools.push(to_rmcp_tool(desc, None));
    }

    if snap.exposure_policy == TabExposurePolicy::AllTabsNamespaced {
        for tab in &snap.all_tab_tools {
            if tab.id == snap.active_tab {
                continue;
            }
            for desc in &tab.tools {
                let namespaced_name = format!("tab{}__{}", tab.id.0, desc.name);
                let desc_prefix = format!("[Tab {} — {}] ", tab.id.0, tab.title);
                tools.push(to_rmcp_tool(desc, Some((namespaced_name, desc_prefix))));
            }
        }
    }

    tools
}

fn parse_namespaced_tool(name: &str) -> Option<(TabId, &str)> {
    let rest = name.strip_prefix("tab")?;
    let (digits, tool_name) = rest.split_once("__")?;
    let id: u64 = digits.parse().ok()?;
    if tool_name.is_empty() {
        return None;
    }
    Some((TabId(id), tool_name))
}

async fn execute_tool_shared(
    shared: &Arc<SharedHubState>,
    name: &str,
    args: Value,
) -> Result<String, String> {
    match name {
        "browser_get_page_info" => {
            let snap = shared.snapshot.read().expect("snapshot lock poisoned").clone();
            let payload = serde_json::json!({
                "activeTab": snap.active_tab,
                "title": snap.active_title,
                "url": snap.active_url,
                "origin": snap.active_origin,
                "exposurePolicy": snap.exposure_policy,
                "webmcpTools": snap.active_tools.iter().map(|t| serde_json::json!({
                    "name": t.name,
                    "description": t.description,
                    "source": t.source,
                    "readOnly": t.is_read_only(),
                })).collect::<Vec<_>>()
            });
            return Ok(serde_json::to_string_pretty(&payload).unwrap_or_default());
        }
        "browser_list_tabs" => {
            let tabs = shared
                .snapshot
                .read()
                .expect("snapshot lock poisoned")
                .tabs
                .clone();
            return Ok(serde_json::to_string_pretty(&tabs).unwrap_or_default());
        }
        "browser_switch_tab" => {
            let Some(tab_num) = args.get("tabId").and_then(|v| v.as_u64()) else {
                return Err("Missing required integer parameter 'tabId'".to_string());
            };
            let (response_tx, response_rx) = oneshot::channel();
            shared
                .cmd_tx
                .send(McpCommand::SwitchTab {
                    tab_id: TabId(tab_num),
                    response_tx,
                })
                .map_err(|_| "Browser UI is no longer running".to_string())?;
            return match tokio::time::timeout(Duration::from_secs(10), response_rx).await {
                Ok(Ok(Ok(msg))) => Ok(msg),
                Ok(Ok(Err(err))) => Err(err),
                _ => Err("Switch tab command timed out".to_string()),
            };
        }
        "browser_navigate" => {
            let Some(url) = args.get("url").and_then(|v| v.as_str()) else {
                return Err("Missing required string parameter 'url'".to_string());
            };
            let (response_tx, response_rx) = oneshot::channel();
            shared
                .cmd_tx
                .send(McpCommand::Navigate {
                    url: url.to_string(),
                    response_tx,
                })
                .map_err(|_| "Browser UI is no longer running".to_string())?;
            return match tokio::time::timeout(Duration::from_secs(15), response_rx).await {
                Ok(Ok(Ok(final_url))) => Ok(format!("Navigated active tab to {final_url}")),
                Ok(Ok(Err(err))) => Err(err),
                _ => Err("Navigation command timed out".to_string()),
            };
        }
        "browser_read_page" => {
            let tab_id = resolve_target_tab_id(shared, &args);
            let max_chars = args
                .get("maxChars")
                .and_then(|v| v.as_u64())
                .unwrap_or(16_000)
                .clamp(500, 80_000);
            let expr = format!(
                r#"(() => {{
  const root = document.querySelector('main, article, [role="main"]') || document.body;
  if (!root) return '';
  const skip = new Set(['SCRIPT','STYLE','NOSCRIPT','SVG','TEMPLATE','IFRAME']);
  const lines = ['# ' + (document.title || location.href), 'URL: ' + location.href, ''];
  const walk = (el) => {{
    if (!el || skip.has(el.tagName)) return;
    if (el.nodeType === 3) {{
      const t = (el.textContent || '').replace(/\s+/g, ' ').trim();
      if (t) lines.push(t);
      return;
    }}
    if (el.nodeType !== 1) return;
    const style = window.getComputedStyle(el);
    if (style && (style.display === 'none' || style.visibility === 'hidden')) return;
    const tag = el.tagName;
    if (/^H[1-6]$/.test(tag)) {{
      const txt = (el.innerText || '').trim();
      if (txt) lines.push('\n' + '#'.repeat(Number(tag[1])) + ' ' + txt);
      return;
    }}
    if (tag === 'PRE' || tag === 'CODE') {{
      const txt = (el.innerText || '').trim();
      if (txt && tag === 'PRE') {{ lines.push('```\n' + txt + '\n```'); return; }}
    }}
    if (tag === 'LI') {{
      const txt = (el.innerText || '').replace(/\s+/g, ' ').trim();
      if (txt) lines.push('- ' + txt);
      return;
    }}
    if (tag === 'P' || tag === 'BLOCKQUOTE') {{
      const txt = (el.innerText || '').replace(/\s+/g, ' ').trim();
      if (txt) lines.push((tag === 'BLOCKQUOTE' ? '> ' : '') + txt + '\n');
      return;
    }}
    for (const child of el.childNodes) walk(child);
  }};
  walk(root);
  let out = lines.join('\n').replace(/\n{{3,}}/g, '\n\n').trim();
  if (out.length > {max_chars}) out = out.slice(0, {max_chars}) + '\n\n...[truncated]';
  return out;
}})()"#
            );
            return run_cdp_eval_string(shared, tab_id, "browser_read_page", expr).await;
        }
        "browser_get_selection" => {
            let tab_id = resolve_target_tab_id(shared, &args);
            let expr = "(window.getSelection ? window.getSelection().toString() : '')".to_string();
            return run_cdp_eval_string(shared, tab_id, "browser_get_selection", expr).await;
        }
        "browser_extract_links" => {
            let tab_id = resolve_target_tab_id(shared, &args);
            let filter = args
                .get("filter")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(60)
                .clamp(1, 200);
            let filter_json = serde_json::to_string(filter).unwrap_or_else(|_| "\"\"".into());
            let expr = format!(
                r#"(() => {{
  const q = ({filter_json}).toLowerCase();
  const seen = new Set();
  const links = [];
  for (const a of document.querySelectorAll('a[href]')) {{
    const href = a.href || '';
    if (!href || href.startsWith('javascript:') || seen.has(href)) continue;
    const text = (a.innerText || a.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim();
    if (q && !text.toLowerCase().includes(q) && !href.toLowerCase().includes(q)) continue;
    seen.add(href);
    links.push({{ text: text || href, url: href }});
    if (links.length >= {limit}) break;
  }}
  return JSON.stringify(links, null, 2);
}})()"#
            );
            return run_cdp_eval_string(shared, tab_id, "browser_extract_links", expr).await;
        }
        "browser_capture_screenshot" => {
            let tab_id = resolve_target_tab_id(shared, &args);
            let params = serde_json::json!({ "format": "png" }).to_string();
            let raw = run_cdp_method(
                shared,
                tab_id,
                "browser_capture_screenshot",
                "Page.captureScreenshot",
                params,
            )
            .await?;
            let val: Value = serde_json::from_str(&raw).map_err(|e| format!("Invalid CDP screenshot JSON: {e}"))?;
            let Some(b64) = val.get("data").and_then(|v| v.as_str()) else {
                return Err("CDP Page.captureScreenshot returned no image data".to_string());
            };
            let shot_dir = std::env::var("LOCALAPPDATA")
                .map(|d| std::path::PathBuf::from(d).join("mcpbrowser").join("screenshots"))
                .unwrap_or_else(|_| std::env::temp_dir().join("mcpbrowser-screenshots"));
            let _ = std::fs::create_dir_all(&shot_dir);
            let file_path = shot_dir.join(format!(
                "tab{}-{}.png",
                tab_id.0,
                chrono::Utc::now().format("%Y%m%d-%H%M%S")
            ));
            let decoded = base64_decode_simple(b64).map_err(|e| format!("PNG decode failed: {e}"))?;
            std::fs::write(&file_path, &decoded)
                .map_err(|e| format!("Failed to save screenshot: {e}"))?;
            return Ok(serde_json::to_string_pretty(&serde_json::json!({
                "tabId": tab_id.0,
                "path": file_path.display().to_string(),
                "bytes": decoded.len(),
            }))
            .unwrap_or_default());
        }
        _ => {}
    }

    // Resolve target tab + WebMCP tool (either active tab or namespaced background tab)
    let (tab_id, actual_tool_name, origin, read_only_hint) = {
        let guard = shared.snapshot.read().expect("snapshot lock poisoned");
        if let Some(found) = guard.active_tools.iter().find(|t| t.name == name) {
            (
                guard.active_tab,
                found.name.clone(),
                found.origin.clone(),
                found.is_read_only(),
            )
        } else if guard.exposure_policy == TabExposurePolicy::AllTabsNamespaced {
            let Some((target_tab_id, raw_tool_name)) = parse_namespaced_tool(name) else {
                return Err(format!(
                    "WebMCP tool '{name}' is not registered on the active page ({}).",
                    guard.active_url
                ));
            };
            let Some(tab_snap) = guard.all_tab_tools.iter().find(|t| t.id == target_tab_id) else {
                return Err(format!("Tab {} is not open.", target_tab_id.0));
            };
            let Some(found) = tab_snap.tools.iter().find(|t| t.name == raw_tool_name) else {
                return Err(format!(
                    "WebMCP tool '{raw_tool_name}' is not registered on tab {}.",
                    target_tab_id.0
                ));
            };
            (
                target_tab_id,
                found.name.clone(),
                found.origin.clone(),
                found.is_read_only(),
            )
        } else {
            return Err(format!(
                "WebMCP tool '{name}' is not registered on the active page ({}).",
                guard.active_url
            ));
        }
    };

    let call_id = Uuid::new_v4().to_string();
    let (response_tx, response_rx) = oneshot::channel();

    shared
        .cmd_tx
        .send(McpCommand::InvokePageTool {
            call_id,
            tab_id,
            tool_name: actual_tool_name,
            arguments: args,
            origin,
            read_only_hint,
            response_tx,
        })
        .map_err(|_| "Browser UI is no longer running".to_string())?;

    match tokio::time::timeout(Duration::from_secs(120), response_rx).await {
        Ok(Ok(Ok(res))) => {
            let mut parts = Vec::new();
            for block in &res.content {
                match block {
                    ToolContentBlock::Text { text } => parts.push(text.clone()),
                    ToolContentBlock::Json { data } => {
                        parts.push(
                            serde_json::to_string_pretty(data).unwrap_or_else(|_| data.to_string()),
                        );
                    }
                }
            }
            if parts.is_empty() {
                if let Some(err) = &res.error {
                    parts.push(err.clone());
                } else if let Some(raw) = &res.raw_result {
                    parts.push(
                        serde_json::to_string_pretty(raw).unwrap_or_else(|_| raw.to_string()),
                    );
                } else {
                    parts.push("OK".to_string());
                }
            }
            let joined = parts.join("\n");
            if res.ok {
                Ok(joined)
            } else {
                Err(joined)
            }
        }
        Ok(Ok(Err(err))) => Err(err),
        Ok(Err(_)) => Err("Tool call was cancelled before completing".to_string()),
        Err(_) => Err("Timed out waiting for browser tool execution (120s)".to_string()),
    }
}

fn builtin_browser_tools() -> Vec<Tool> {
    let empty_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type": "object",
        "properties": {}
    })));
    let nav_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type": "object",
        "properties": {
            "url": {
                "type": "string",
                "description": "URL to navigate the active browser tab to"
            }
        },
        "required": ["url"]
    })));
    let switch_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type": "object",
        "properties": {
            "tabId": {
                "type": "integer",
                "description": "Numeric tab ID from browser_list_tabs"
            }
        },
        "required": ["tabId"]
    })));

    let mut read_only = ToolAnnotations::default();
    read_only.read_only_hint = Some(true);

    let mut page_info = Tool::default();
    page_info.name = Cow::Borrowed("browser_get_page_info");
    page_info.description = Some(Cow::Borrowed(
        "Inspect the active browser tab's URL, title, origin, and currently discovered WebMCP tools.",
    ));
    page_info.input_schema = empty_schema.clone();
    page_info.annotations = Some(read_only.clone());

    let mut list_tabs = Tool::default();
    list_tabs.name = Cow::Borrowed("browser_list_tabs");
    list_tabs.description = Some(Cow::Borrowed("List all open tabs in mcpbrowser."));
    list_tabs.input_schema = empty_schema;
    list_tabs.annotations = Some(read_only);

    let mut switch_tab = Tool::default();
    switch_tab.name = Cow::Borrowed("browser_switch_tab");
    switch_tab.description = Some(Cow::Borrowed(
        "Switch the active browser tab by numeric tabId.",
    ));
    switch_tab.input_schema = switch_schema;

    let mut navigate = Tool::default();
    navigate.name = Cow::Borrowed("browser_navigate");
    navigate.description = Some(Cow::Borrowed(
        "Navigate the active browser tab to a new URL.",
    ));
    navigate.input_schema = nav_schema;

    let read_page_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type": "object",
        "properties": {
            "tabId": {
                "type": "integer",
                "description": "Optional numeric tab ID (defaults to active tab)"
            },
            "maxChars": {
                "type": "integer",
                "description": "Maximum characters to return (default 16000)"
            }
        }
    })));
    let tab_opt_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type": "object",
        "properties": {
            "tabId": {
                "type": "integer",
                "description": "Optional numeric tab ID (defaults to active tab)"
            }
        }
    })));
    let extract_links_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type": "object",
        "properties": {
            "tabId": {
                "type": "integer",
                "description": "Optional numeric tab ID (defaults to active tab)"
            },
            "filter": {
                "type": "string",
                "description": "Optional substring filter matching link text or URL"
            },
            "limit": {
                "type": "integer",
                "description": "Maximum number of links to return (default 60)"
            }
        }
    })));

    let mut read_only_ann = ToolAnnotations::default();
    read_only_ann.read_only_hint = Some(true);

    let mut read_page = Tool::default();
    read_page.name = Cow::Borrowed("browser_read_page");
    read_page.description = Some(Cow::Borrowed(
        "Extract clean Markdown text (headings, paragraphs, lists, code) from any webpage in the active or specified tab.",
    ));
    read_page.input_schema = read_page_schema;
    read_page.annotations = Some(read_only_ann.clone());

    let mut get_selection = Tool::default();
    get_selection.name = Cow::Borrowed("browser_get_selection");
    get_selection.description = Some(Cow::Borrowed(
        "Return the user's currently selected/highlighted text on the active or specified webpage.",
    ));
    get_selection.input_schema = tab_opt_schema.clone();
    get_selection.annotations = Some(read_only_ann.clone());

    let mut extract_links = Tool::default();
    extract_links.name = Cow::Borrowed("browser_extract_links");
    extract_links.description = Some(Cow::Borrowed(
        "Extract visible hyperlinks (text and URL) from the active or specified webpage.",
    ));
    extract_links.input_schema = extract_links_schema;
    extract_links.annotations = Some(read_only_ann.clone());

    let mut capture_screenshot = Tool::default();
    capture_screenshot.name = Cow::Borrowed("browser_capture_screenshot");
    capture_screenshot.description = Some(Cow::Borrowed(
        "Capture a PNG screenshot of the active or specified tab viewport and return the saved file path.",
    ));
    capture_screenshot.input_schema = tab_opt_schema;
    capture_screenshot.annotations = Some(read_only_ann);

    vec![
        page_info,
        list_tabs,
        switch_tab,
        navigate,
        read_page,
        get_selection,
        extract_links,
        capture_screenshot,
    ]
}

fn resolve_target_tab_id(shared: &Arc<SharedHubState>, args: &Value) -> TabId {
    if let Some(num) = args.get("tabId").and_then(|v| v.as_u64()) {
        return TabId(num);
    }
    shared
        .snapshot
        .read()
        .expect("snapshot lock poisoned")
        .active_tab
}

async fn run_cdp_method(
    shared: &Arc<SharedHubState>,
    tab_id: TabId,
    tool_name: &str,
    method: &str,
    params_json: String,
) -> Result<String, String> {
    let (response_tx, response_rx) = oneshot::channel();
    shared
        .cmd_tx
        .send(McpCommand::RunCdp {
            tab_id,
            tool_name: tool_name.to_string(),
            method: method.to_string(),
            params_json,
            response_tx,
        })
        .map_err(|_| "Browser UI is no longer running".to_string())?;
    match tokio::time::timeout(Duration::from_secs(120), response_rx).await {
        Ok(Ok(Ok(raw))) => Ok(raw),
        Ok(Ok(Err(err))) => Err(err),
        _ => Err(format!("CDP {method} timed out")),
    }
}

async fn run_cdp_eval_string(
    shared: &Arc<SharedHubState>,
    tab_id: TabId,
    tool_name: &str,
    expression: String,
) -> Result<String, String> {
    let params = serde_json::json!({
        "expression": expression,
        "returnByValue": true
    })
    .to_string();
    let raw = run_cdp_method(shared, tab_id, tool_name, "Runtime.evaluate", params).await?;
    let val: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    if let Some(exc) = val.get("exceptionDetails") {
        return Err(format!("Page script error: {exc}"));
    }
    if let Some(s) = val
        .get("result")
        .and_then(|r| r.get("value"))
        .and_then(|v| v.as_str())
    {
        Ok(s.to_string())
    } else {
        Ok(raw)
    }
}

fn base64_decode_simple(input: &str) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return Err("invalid base64 byte"),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn to_rmcp_tool(desc: &ToolDescriptor, override_name: Option<(String, String)>) -> Tool {
    let mut ann = ToolAnnotations::default();
    ann.title = desc.annotations.title.clone();
    ann.read_only_hint = desc.annotations.read_only_hint;
    ann.destructive_hint = desc.annotations.destructive_hint;
    ann.idempotent_hint = desc.annotations.idempotent_hint;
    ann.open_world_hint = desc.annotations.open_world_hint;

    let (name, description) = match override_name {
        Some((ns_name, prefix)) => (ns_name, format!("{prefix}{}", desc.description)),
        None => (desc.name.clone(), desc.description.clone()),
    };

    let mut tool = Tool::default();
    tool.name = Cow::Owned(name);
    tool.description = Some(Cow::Owned(description));
    tool.input_schema = Arc::new(value_to_json_object(desc.input_schema.clone()));
    tool.output_schema = desc
        .output_schema
        .clone()
        .map(|v| Arc::new(value_to_json_object(v)));
    tool.annotations = Some(ann);
    tool
}

fn value_to_json_object(value: Value) -> JsonObject {
    match value {
        Value::Object(map) => map,
        _ => {
            let mut map = JsonObject::new();
            map.insert("type".to_string(), Value::String("object".to_string()));
            map.insert("properties".to_string(), Value::Object(JsonObject::new()));
            map
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use webmcp_protocol::{ToolAnnotations as WebAnn, ToolSource};

    #[tokio::test]
    async fn hub_starts_and_exposes_namespaced_multi_tab_tools() {
        let (handle, _rx) = start_mcp_hub().await.expect("start hub");
        assert!(handle.endpoint_url().starts_with("http://127.0.0.1:"));
        assert!(handle.endpoint_url().ends_with("/mcp"));

        let t1 = ToolDescriptor {
            name: "filter_products".into(),
            description: "Filter store items".into(),
            input_schema: serde_json::json!({ "type": "object", "properties": {} }),
            output_schema: None,
            annotations: WebAnn {
                read_only_hint: Some(true),
                ..Default::default()
            },
            source: ToolSource::ImperativeDocument,
            auto_submit: false,
            origin: "http://127.0.0.1:9999".into(),
        };
        let t2 = ToolDescriptor {
            name: "get_weather".into(),
            description: "Read forecast".into(),
            input_schema: serde_json::json!({ "type": "object", "properties": {} }),
            output_schema: None,
            annotations: WebAnn::default(),
            source: ToolSource::ImperativeDocument,
            auto_submit: false,
            origin: "https://weather.example".into(),
        };

        handle.update_snapshot(BrowserSnapshot {
            active_tab: TabId(1),
            active_url: "http://127.0.0.1:9999/".into(),
            active_title: "Store".into(),
            active_origin: "http://127.0.0.1:9999".into(),
            active_tools: vec![t1.clone()],
            tabs: Vec::new(),
            all_tab_tools: vec![
                TabToolsSnapshot {
                    id: TabId(1),
                    title: "Store".into(),
                    url: "http://127.0.0.1:9999/".into(),
                    origin: "http://127.0.0.1:9999".into(),
                    tools: vec![t1],
                },
                TabToolsSnapshot {
                    id: TabId(2),
                    title: "Weather".into(),
                    url: "https://weather.example/".into(),
                    origin: "https://weather.example".into(),
                    tools: vec![t2],
                },
            ],
            exposure_policy: TabExposurePolicy::AllTabsNamespaced,
        });

        let tools = handle.list_effective_tools();
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"filter_products"));
        assert!(names.contains(&"tab2__get_weather"));
        assert!(names.contains(&"browser_switch_tab"));
        assert!(names.contains(&"browser_read_page"));
        assert!(names.contains(&"browser_get_selection"));
        assert!(names.contains(&"browser_extract_links"));
        assert!(names.contains(&"browser_capture_screenshot"));
        assert_eq!(parse_namespaced_tool("tab2__get_weather"), Some((TabId(2), "get_weather")));
    }
}
