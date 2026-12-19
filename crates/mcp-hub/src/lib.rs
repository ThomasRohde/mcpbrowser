//! Local Streamable HTTP & stdio-bridge MCP server exposing WebView2 WebMCP tools
//! to both embedded agents and external MCP clients (e.g., Antigravity, Claude Desktop).

mod discovery;
mod output;
mod turn;
pub use turn::{AgentChannel, TurnStamp};

pub use discovery::{CanvasEnvironment, ToolDiscovery};

use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::extract::{DefaultBodyLimit, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use output::ToolOutput;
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
use webmcp_protocol::{
    CookieSpec, CustomToolSpec, TabId, ToolDescriptor, ToolInvocationResult,
};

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
    pub discovery: ToolDiscovery,
    pub site_scope: String,
    pub has_site_skill: bool,
}

/// Target layer for a skill update proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SkillScope {
    /// Cross-site authoring playbook shared across all websites (`custom-webmcp-authoring.md`).
    Global,
    /// Origin-specific playbook for the active website (`skills/sites/<origin>.md`).
    #[default]
    Site,
}

#[derive(Debug, Clone)]
pub struct BrowserSnapshot {
    pub active_tab: TabId,
    pub active_url: String,
    pub active_title: String,
    pub active_origin: String,
    pub active_site_scope: String,
    pub active_has_site_skill: bool,
    pub discovery: ToolDiscovery,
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
            active_site_scope: String::new(),
            active_has_site_skill: false,
            discovery: ToolDiscovery::default(),
            active_tools: Vec::new(),
            tabs: Vec::new(),
            all_tab_tools: Vec::new(),
            exposure_policy: TabExposurePolicy::ActiveTabOnly,
        }
    }
}

/// Commands dispatched from an MCP client or Direct LLM runner into the GPUI browser UI.
pub enum McpCommand {
    Agent { stamp: TurnStamp, command: Box<McpCommand> },
    Describe {
        args: Value,
        response_tx: oneshot::Sender<Result<String, String>>,
    },
    /// A client cancelled or timed out. Retire only calls whose receivers are gone.
    PruneAbandonedApprovals,
    InvokePageTool {
        call_id: String,
        tab_id: TabId,
        tool_name: String,
        arguments: Value,
        /// Bind approval to the descriptor the client actually called, even
        /// when an opt-in grant replaces a custom tool with the same name.
        registration: Box<ToolDescriptor>,
        response_tx: oneshot::Sender<Result<ToolInvocationResult, String>>,
    },
    Navigate {
        tab_id: TabId,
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
    SaveCustomTools {
        tab_id: TabId,
        path_prefix: Option<String>,
        replace_all: bool,
        tools: Vec<CustomToolSpec>,
        response_tx: oneshot::Sender<Result<String, String>>,
    },
    DeleteCustomTools {
        tab_id: TabId,
        path_prefix: Option<String>,
        tool_name: Option<String>,
        response_tx: oneshot::Sender<Result<String, String>>,
    },
    GetAuthoringSkill {
        tab_id: Option<TabId>,
        response_tx: oneshot::Sender<Result<String, String>>,
    },
    GetSiteSkill {
        tab_id: TabId,
        response_tx: oneshot::Sender<Result<String, String>>,
    },
    ProposeSkillUpdate {
        tab_id: Option<TabId>,
        scope: SkillScope,
        path_prefix: Option<String>,
        title: String,
        rationale: String,
        rule_markdown: String,
        response_tx: oneshot::Sender<Result<String, String>>,
    },
}

impl McpCommand {
    /// Whitelist of commands available through a private turn. The browser
    /// checks the same destination at dispatch and when an approval returns.
    /// Tab zero denotes a browser-wide operation, never a document.
    pub fn embedded_target(&self) -> Option<TabId> {
        match self {
            Self::Describe { .. } => Some(TabId(0)),
            Self::RunCdp { tab_id, .. }
            | Self::InvokePageTool { tab_id, .. }
            | Self::SaveCustomTools { tab_id, .. }
            | Self::DeleteCustomTools { tab_id, .. }
            | Self::Navigate { tab_id, .. }
            | Self::GetSiteSkill { tab_id, .. } => Some(*tab_id),
            Self::GetAuthoringSkill { tab_id, .. } | Self::ProposeSkillUpdate { tab_id, .. } => {
                Some(tab_id.unwrap_or(TabId(0)))
            }
            _ => None,
        }
    }
}

struct SharedHubState {
    agent: Option<tokio::sync::watch::Sender<turn::Gate>>,
    snapshot: RwLock<BrowserSnapshot>,
    cmd_tx: mpsc::UnboundedSender<McpCommand>,
    tools_changed_tx: broadcast::Sender<()>,
    snapshot_changed: tokio::sync::Notify,
    handoff_token: String,
    /// How long tool calls wait for a user approval, in seconds. `0` means wait forever.
    approval_timeout_secs: AtomicU64,
}

/// Default time a tool call waits for the user to approve it (5 minutes).
pub const DEFAULT_APPROVAL_TIMEOUT_SECS: u64 = 300;

/// Human-readable label for an approval wait, e.g. `"5 min"` or `"90s"`.
fn approval_wait_label(secs: u64) -> String {
    if secs >= 60 && secs % 60 == 0 {
        format!("{} min", secs / 60)
    } else {
        format!("{secs}s")
    }
}

/// Wait on a UI response that may need a user approval, honouring the configured
/// approval timeout. Returns `Err(timeout_label)` when the wait timed out.
async fn await_with_approval_timeout<T>(
    shared: &SharedHubState,
    rx: oneshot::Receiver<T>,
) -> Result<Result<T, oneshot::error::RecvError>, String> {
    match shared.approval_timeout_secs.load(Ordering::Relaxed) {
        0 => Ok(rx.await),
        secs => {
            let result = tokio::time::timeout(Duration::from_secs(secs), rx).await;
            result.map_err(|_| {
                let _ = shared.cmd_tx.send(McpCommand::PruneAbandonedApprovals);
                approval_wait_label(secs)
            })
        }
    }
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
    handoff_port_conflict: bool,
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

    /// True when the default Edge Companion port (`127.0.0.1:47891`) was already occupied
    /// and the handoff listener fell back to an ephemeral loopback port.
    pub fn handoff_port_conflict(&self) -> bool {
        self.handoff_port_conflict
    }

    pub fn handoff_token(&self) -> &str {
        &self.handoff_token
    }

    /// Set how long tool calls wait for a user approval. `None` waits forever.
    pub fn set_approval_timeout(&self, timeout: Option<Duration>) {
        let secs = timeout.map(|d| d.as_secs().max(1)).unwrap_or(0);
        self.shared
            .approval_timeout_secs
            .store(secs, Ordering::Relaxed);
    }

    /// Loopback TCP address for `ternlet --mcp-stdio-bridge <addr>` (used by ACP agents
    /// that connect to MCP servers over stdio, such as Antigravity `agy acp`).
    pub fn stdio_bridge_addr(&self) -> &str {
        &self.stdio_bridge_addr
    }

    /// Ready-to-paste JSON configuration snippet for external MCP clients.
    pub fn mcp_json_snippet(&self) -> String {
        serde_json::to_string_pretty(&serde_json::json!({
            "mcpServers": {
                "ternlet": {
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
                || ((self.shared.agent.is_some() || next.exposure_policy == TabExposurePolicy::AllTabsNamespaced)
                    && guard.all_tab_tools != next.all_tab_tools);
            *guard = next;
            changed
        };
        self.shared.snapshot_changed.notify_waiters();
        if tools_changed {
            self.notify_tool_list_changed();
        }
    }

    /// Ask connected clients to refresh the current inventory after a rescan.
    pub fn notify_tool_list_changed(&self) {
        let _ = self.shared.tools_changed_tx.send(());
    }

    /// Return the currently exposed tools (builtin + active/all-tab WebMCP tools) as OpenAI-compatible specs.
    pub fn list_effective_tools(&self) -> Vec<EffectiveToolSpec> {
        let snap = self
            .shared
            .snapshot
            .read()
            .expect("snapshot lock poisoned")
            .clone();
        collect_exposed_rmcp_tools(&snap, self.shared.agent.is_some())
            .into_iter()
            .map(|t| {
                let mut spec = EffectiveToolSpec {
                    name: t.name.into_owned(),
                    description: t.description.map(|d| d.into_owned()).unwrap_or_default(),
                    parameters: Value::Object((*t.input_schema).clone()),
                };
                if spec.name == "browser_capture_screenshot" {
                    spec.description = "Save a PNG screenshot of the tab viewport and return the local file path and byte count.".into();
                    if let Some(fields) = spec.parameters["properties"].as_object_mut() {
                        fields.remove("includeImage");
                    }
                }
                spec
            })
            .collect()
    }

    /// Execute any exposed tool directly through the same router & HITL gate as MCP clients.
    pub async fn execute_tool_direct(&self, name: &str, args: Value) -> Result<String, String> {
        // A stopped or disconnected in-process runner drops this future. Its
        // session events may already be detached from the UI at that point.
        struct OnCancel<'a>(Option<&'a mpsc::UnboundedSender<McpCommand>>);
        impl Drop for OnCancel<'_> {
            fn drop(&mut self) {
                if let Some(tx) = self.0 {
                    let _ = tx.send(McpCommand::PruneAbandonedApprovals);
                }
            }
        }
        let mut on_cancel = OnCancel(Some(&self.shared.cmd_tx));
        let result = turn::execute(&self.shared, name, args)
            .await
            .map(|result| result.text);
        on_cancel.0 = None;
        result
    }
}

/// Keep WebView2 profiles, permissions and the handoff token together on upgrade.
/// Never move or copy a live profile. A fresh install uses the new name.
pub fn data_root(local: &std::path::Path) -> std::path::PathBuf {
    let current = local.join("Ternlet");
    let legacy = local.join("mcpbrowser");
    if !current.exists() && legacy.is_dir() { legacy } else { current }
}

#[test]
fn data_root_keeps_existing_profiles_and_pairing_together() {
    let local = std::env::temp_dir().join(format!("ternlet-test-{}", Uuid::new_v4()));
    assert_eq!(data_root(&local), local.join("Ternlet"));
    let legacy = local.join("mcpbrowser");
    std::fs::create_dir_all(&legacy).unwrap();
    assert_eq!(data_root(&local), legacy);
    std::fs::create_dir(local.join("Ternlet")).unwrap();
    assert_eq!(data_root(&local), local.join("Ternlet"));
    std::fs::remove_dir(local.join("Ternlet")).unwrap();
    std::fs::remove_dir(legacy).unwrap();
    std::fs::remove_dir(local).unwrap();
}

/// Load or create a persistent pairing token stored in `%LOCALAPPDATA%\Ternlet\handoff-token`
/// so the Edge Companion Extension only needs to be paired once across restarts.
fn load_or_create_handoff_token() -> String {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let token_path = data_root(std::path::Path::new(&local_app_data))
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

/// Start the local Streamable HTTP MCP server AND stdio-bridge TCP listener on ephemeral
/// `127.0.0.1:0` ports, plus a separate authenticated Edge Companion handoff/sync server
/// (preferring `127.0.0.1:47891`).
pub async fn start_mcp_hub() -> Result<(McpHubHandle, mpsc::UnboundedReceiver<McpCommand>)> {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (tools_changed_tx, _) = broadcast::channel(32);
    let handoff_token = load_or_create_handoff_token();

    let shared = Arc::new(SharedHubState {
        agent: None,
        snapshot: RwLock::new(BrowserSnapshot::default()),
        cmd_tx,
        tools_changed_tx,
        snapshot_changed: tokio::sync::Notify::new(),
        handoff_token: handoff_token.clone(),
        approval_timeout_secs: AtomicU64::new(DEFAULT_APPROVAL_TIMEOUT_SECS),
    });

    // 1. Dedicated ephemeral HTTP server for `/mcp` (never shared with the well-known handoff port).
    let mcp_router = mcp_router(
        shared.clone(),
        "/mcp",
        StreamableHttpServerConfig::default(),
    );
    let mcp_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .context("failed to bind local MCP HTTP listener")?;
    let mcp_addr = mcp_listener.local_addr()?;
    let endpoint_url = format!("http://127.0.0.1:{}/mcp", mcp_addr.port());

    tokio::spawn(async move {
        if let Err(err) = axum::serve(mcp_listener, mcp_router).await {
            tracing::error!("MCP hub HTTP server exited with error: {err}");
        }
    });

    // 2. Separate Edge Companion Handoff server (prefers stable 127.0.0.1:47891).
    let handoff_router = build_handoff_router(shared.clone());
    let (handoff_listener, handoff_port_conflict) = match TcpListener::bind("127.0.0.1:47891").await
    {
        Ok(l) => (l, false),
        Err(err) => {
            tracing::warn!(
                "Default handoff port 127.0.0.1:47891 is busy ({err}); falling back to ephemeral port"
            );
            let l = TcpListener::bind("127.0.0.1:0")
                .await
                .context("failed to bind fallback handoff HTTP listener")?;
            (l, true)
        }
    };
    let handoff_addr = handoff_listener.local_addr()?;
    let handoff_url = format!("http://127.0.0.1:{}", handoff_addr.port());

    // Only write handoff.json when we own port 47891 so a conflicting instance never clobbers it.
    if !handoff_port_conflict {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let meta_path = data_root(std::path::Path::new(&local_app_data))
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
    }

    tokio::spawn(async move {
        if let Err(err) = axum::serve(handoff_listener, handoff_router).await {
            tracing::error!("Edge handoff HTTP server exited with error: {err}");
        }
    });

    // 3. Loopback TCP listener for stdio-bridge MCP agents.
    let shared_for_tcp = shared.clone();
    let tcp_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .context("failed to bind local MCP stdio-bridge TCP listener")?;
    let stdio_bridge_addr = tcp_listener.local_addr()?.to_string();

    tokio::spawn(async move {
        loop {
            match tcp_listener.accept().await {
                Ok((stream, _peer)) => {
                    let handler = McpHubHandler::new(shared_for_tcp.clone());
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
        "Local WebMCP MCP Hub listening at {endpoint_url} (handoff {handoff_url}, conflict={handoff_port_conflict}, stdio-bridge tcp://{stdio_bridge_addr})"
    );

    Ok((
        McpHubHandle {
            endpoint_url,
            handoff_url,
            handoff_port_conflict,
            handoff_token,
            stdio_bridge_addr,
            shared,
        },
        cmd_rx,
    ))
}

fn mcp_router(
    shared_for_factory: Arc<SharedHubState>,
    route: &str,
    config: StreamableHttpServerConfig,
) -> Router {
    let service = StreamableHttpService::new(
        move || Ok(McpHubHandler::new(shared_for_factory.clone())),
        Arc::new(LocalSessionManager::default()),
        config,
    );

    Router::new().nest_service(route, service)
}

fn build_handoff_router(shared: Arc<SharedHubState>) -> Router {
    let authed_routes = Router::new()
        .route("/handoff", post(handle_handoff_post))
        .route("/sync-cookies", post(handle_sync_cookies_post))
        .route_layer(DefaultBodyLimit::max(32 * 1024 * 1024))
        .route_layer(middleware::from_fn_with_state(
            shared.clone(),
            require_handoff_bearer,
        ));

    Router::new()
        .route("/challenge", get(handle_challenge_get))
        .merge(authed_routes)
        .with_state(shared)
}

#[derive(Debug, Deserialize)]
struct ChallengeQuery {
    nonce: String,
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

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn require_handoff_bearer(
    State(shared): State<Arc<SharedHubState>>,
    req: Request,
    next: Next,
) -> Response {
    let expected = format!("Bearer {}", shared.handoff_token);
    let provided = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({
                "ok": false,
                "error": "Invalid or missing Bearer pairing token"
            })),
        )
            .into_response();
    }
    next.run(req).await
}

/// Proves to the Edge Companion Extension that the server listening on the handoff port
/// actually possesses the shared pairing token (via HMAC-SHA256 over a client-chosen nonce)
/// before the extension sends the Bearer token or any cookies.
async fn handle_challenge_get(
    State(shared): State<Arc<SharedHubState>>,
    Query(query): Query<ChallengeQuery>,
) -> impl IntoResponse {
    let nonce = query.nonce.trim();
    if nonce.len() < 16 || nonce.len() > 128 || !nonce.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "ok": false,
                "error": "Invalid nonce (expected 16..=128 ASCII alphanumeric characters)"
            })),
        );
    }

    let proof = hmac_sha256_hex(shared.handoff_token.as_bytes(), nonce.as_bytes());
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "ok": true,
            // Stable wire identifier required by already paired Edge extensions.
            "app": "mcpbrowser",
            "product": "Ternlet",
            "proof": proof
        })),
    )
}

async fn handle_sync_cookies_post(
    State(shared): State<Arc<SharedHubState>>,
    Json(payload): Json<SyncCookiesPayload>,
) -> impl IntoResponse {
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
            Json(serde_json::json!({
                "ok": false,
                "error": "Ternlet UI is not running"
            })),
        );
    }

    match tokio::time::timeout(Duration::from_secs(30), rx).await {
        Ok(Ok(Ok(msg))) => (
            StatusCode::OK,
            Json(serde_json::json!({ "ok": true, "message": msg })),
        ),
        Ok(Ok(Err(err))) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": err })),
        ),
        _ => (
            StatusCode::GATEWAY_TIMEOUT,
            Json(serde_json::json!({ "ok": false, "error": "Cookie sync timed out" })),
        ),
    }
}

async fn handle_handoff_post(
    State(shared): State<Arc<SharedHubState>>,
    Json(payload): Json<HandoffPayload>,
) -> impl IntoResponse {
    let url = payload.url.trim().to_string();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return (
            StatusCode::BAD_REQUEST,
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
            Json(serde_json::json!({
                "ok": false,
                "error": "Ternlet UI is not running"
            })),
        );
    }

    match tokio::time::timeout(Duration::from_secs(10), rx).await {
        Ok(Ok(Ok(msg))) => (
            StatusCode::OK,
            Json(serde_json::json!({ "ok": true, "message": msg })),
        ),
        Ok(Ok(Err(err))) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": err })),
        ),
        _ => (
            StatusCode::GATEWAY_TIMEOUT,
            Json(serde_json::json!({ "ok": false, "error": "Handoff timed out" })),
        ),
    }
}

/// Pure-Rust FIPS 180-4 SHA-256 digest (avoids adding external crypto crate dependencies).
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Pure-Rust RFC 2104 HMAC-SHA256 returning lowercase hex.
fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let digest = sha256(key);
        key_block[..32].copy_from_slice(&digest);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = Vec::with_capacity(64 + msg.len());
    for b in key_block {
        ipad.push(b ^ 0x36);
    }
    ipad.extend_from_slice(msg);
    let inner = sha256(&ipad);

    let mut opad = [0u8; 64 + 32];
    for (i, b) in key_block.iter().enumerate() {
        opad[i] = b ^ 0x5c;
    }
    opad[64..].copy_from_slice(&inner);
    let outer = sha256(&opad);

    let mut hex = String::with_capacity(64);
    for b in outer {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Runs as a tiny stdio MCP server subprocess that bridges stdin/stdout directly
/// to the main `Ternlet` process's `rmcp` TCP listener.
pub async fn run_stdio_bridge(addr: &str) -> Result<()> {
    let (addr, token) = addr.split_once('/').map_or((addr,None), |(addr,key)| (addr,Some(key)));
    let mut stream = tokio::net::TcpStream::connect(addr)
        .await
        .with_context(|| format!("failed to connect to Ternlet stdio-bridge at {addr}"))?;
    if let Some(key) = token {
        use tokio::io::AsyncWriteExt;
        stream.write_all(key.as_bytes()).await?;
    }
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
    // Dropping the last per-client handler stops its notification worker,
    // even if no tools change again and the parent turn stays alive.
    lifetime: tokio::sync::watch::Sender<()>,
}

impl McpHubHandler {
    fn new(shared: Arc<SharedHubState>) -> Self {
        Self {
            shared,
            lifetime: tokio::sync::watch::channel(()).0,
        }
    }
}

impl ServerHandler for McpHubHandler {
    fn get_info(&self) -> ServerConfig {
        let mut tools_cap = ToolsCapability::default();
        tools_cap.list_changed = Some(true);
        let mut capabilities = ServerCapabilities::default();
        capabilities.tools = Some(tools_cap);

        let mut info = Implementation::default();
        info.name = "ternlet".to_string();
        info.version = env!("CARGO_PKG_VERSION").to_string();

        let mut cfg = ServerConfig::default();
        cfg.capabilities = capabilities;
        cfg.server_info = info;
        cfg.instructions = Some(if self.shared.agent.is_some() {
            "The active tab is the working tab for this turn. It stays selected for your calls while the user browses. Use browser_get_page_info for registrations, permissions, Canvas environment and site skills. Use browser_list_tabs and explicit tabId or tabN__tool for other authorized tabs. Never assume a different tab is available. For live Canvas work read canvas_context.environment first. After offering handoff end this turn and continue only on a fresh turn in the built-in tab.".into()
        } else {
            "Connected to Ternlet (Microsoft Edge WebView2). \
             Use `browser_get_page_info` to see the active webpage, toolHint, active native or custom WebMCP tools and hasSiteSkill. Check site permissions before proposing custom tools. For connected Canvas work check canvas_context.environment first. Browser tools do not imply native bindings. After handoff rediscover tools and read fresh context in the built-in tab. Use \
             `browser_get_site_skill` to read site-specific workflows/tips for the active site, \
             `browser_read_page` / `browser_inspect_dom` / `browser_get_selection` / `browser_extract_links` / `browser_capture_screenshot` to read and inspect ANY webpage, \
             `browser_list_tabs` / `browser_switch_tab` / `browser_navigate` to manage tabs, \
             `browser_get_authoring_skill` / `browser_save_custom_tools` / `browser_delete_custom_tools` / `browser_propose_skill_update` (with `scope: \"global\" | \"site\"`) to synthesize reusable (including batch) custom WebMCP tools and evolve both Global and Per-Site skills, \
             and call any discovered webpage WebMCP tools directly."
                .to_string()
        });
        cfg
    }

    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        let peer = context.peer.clone();
        let mut rx = self.shared.tools_changed_tx.subscribe();
        let mut disconnected = self.lifetime.subscribe();
        tokio::spawn(async move {
            let notifications = async {
                while let Ok(()) | Err(broadcast::error::RecvError::Lagged(_)) = rx.recv().await {
                    if peer.notify_tool_list_changed().await.is_err() {
                        break;
                    }
                }
            };
            tokio::select! {
                _ = disconnected.changed() => {},
                _ = notifications => {}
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
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        if let Some(gate) = &self.shared.agent {
            let mut gate = gate.subscribe();
            tokio::select! {
                _ = context.ct.cancelled() => return Ok(ListToolsResult::default()),
                _ = gate.wait_for(|g| !g.parked()) => {}
            }
        }
        let snap = self
            .shared
            .snapshot
            .read()
            .expect("snapshot lock poisoned")
            .clone();
        Ok(ListToolsResult {
            tools: collect_exposed_rmcp_tools(&snap, self.shared.agent.is_some()),
            ..Default::default()
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let name = request.name.as_ref();
        let args = request
            .arguments
            .map(Value::Object)
            .unwrap_or_else(|| serde_json::json!({}));

        // The MCP client's deadline may be shorter than the user's approval
        // timeout. Drop the waiting receiver before asking the UI to prune it.
        let outcome = tokio::select! {
            biased;
            _ = context.ct.cancelled() => None,
            result = turn::execute(&self.shared, name, args) => Some(result),
        };
        let result = outcome.unwrap_or_else(|| {
            let _ = self.shared.cmd_tx.send(McpCommand::PruneAbandonedApprovals);
            Err("Tool call cancelled by the MCP client".to_string())
        });
        match result {
            Ok(output) => Ok(output.into_mcp().into()),
            Err(err) => Ok(CallToolResult::error(vec![ContentBlock::text(err)]).into()),
        }
    }
}

fn collect_exposed_rmcp_tools(snap: &BrowserSnapshot, embedded: bool) -> Vec<Tool> {
    let mut tools = builtin_browser_tools();
    if embedded {
        tools.retain(|t| t.name != "browser_switch_tab");
    }
    let namespaced = embedded || snap.exposure_policy == TabExposurePolicy::AllTabsNamespaced;
    for desc in snap
        .active_tools
        .iter()
        .filter(|d| d.name != "ternlet_describe")
    {
        let alias =
            active_tool_alias(snap, &desc.name, namespaced).map(|name| (name, String::new()));
        tools.push(to_rmcp_tool(desc, alias));
    }

    if namespaced {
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

// A page is free to register a literal name like "tab2__save". It must
// never shadow the explicit destination for another tab.
pub fn page_tool_name(active: TabId, target: TabId, name: &str, namespaced: bool) -> String {
    if target != active || (namespaced && parse_namespaced_tool(name).is_some()) {
        format!("tab{}__{name}", target.0)
    } else {
        name.to_string()
    }
}

fn active_tool_alias(snap: &BrowserSnapshot, name: &str, namespaced: bool) -> Option<String> {
    (namespaced && parse_namespaced_tool(name).is_some())
        .then(|| page_tool_name(snap.active_tab, snap.active_tab, name, true))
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

// Two turns can inspect the same explicitly shared tab on the same clock tick.
fn screenshot_filename(tab: TabId, time: chrono::DateTime<chrono::Utc>) -> String {
    format!(
        "tab{}-{}-{}.png",
        tab.0,
        time.format("%Y%m%d-%H%M%S-%f"),
        Uuid::new_v4().simple()
    )
}

async fn route_tool(
    shared: &turn::Call<'_>,
    name: &str,
    args: Value,
) -> Result<ToolOutput, String> {
    let builtin = match name {
        "ternlet_describe" => {
            let (response_tx, response_rx) = oneshot::channel();
            shared
                .send(McpCommand::Describe { args, response_tx })
                .await?;
            match tokio::time::timeout(Duration::from_secs(5), response_rx).await {
                Ok(Ok(reply)) => reply,
                _ => Err("Browser discovery expired or this turn lost access".into()),
            }
        }
        "browser_get_page_info" => discovery::page_info(shared, args).await,
        "browser_list_tabs" => {
            let tabs = shared
                .snapshot
                .read()
                .expect("snapshot lock poisoned")
                .tabs
                .clone();
            Ok(serde_json::to_string_pretty(&tabs).unwrap_or_default())
        }
        "browser_switch_tab" if shared.agent.is_some() => {
            return Err("The user controls the visible tab. Use tabId or a tabN__ tool for explicitly available tabs.".into());
        }
        "browser_switch_tab" => {
            let Some(tab_num) = args.get("tabId").and_then(|v| v.as_u64()) else {
                return Err("Missing required integer parameter 'tabId'".to_string());
            };
            let target_id = TabId(tab_num);
            {
                let snap = shared.snapshot.read().expect("snapshot lock poisoned");
                if !snap.tabs.iter().any(|t| t.id == target_id) {
                    return Err(format!(
                        "Tab {} is not available to MCP tools (it may be closed or an InPrivate tab).",
                        target_id.0
                    ));
                }
            }
            let (response_tx, response_rx) = oneshot::channel();
            shared
                .send(McpCommand::SwitchTab {
                    tab_id: target_id,
                    response_tx,
                })
                .await?;
            match tokio::time::timeout(Duration::from_secs(10), response_rx).await {
                Ok(Ok(Ok(msg))) => Ok(msg),
                Ok(Ok(Err(err))) => Err(err),
                _ => Err("Switch tab command timed out".to_string()),
            }
        }
        "browser_navigate" => {
            let Some(url) = args.get("url").and_then(|v| v.as_str()) else {
                return Err("Missing required string parameter 'url'".to_string());
            };
            let (response_tx, response_rx) = oneshot::channel();
            let tab_id = resolve_target_tab_id(shared, &args)?;
            shared
                .send(McpCommand::Navigate {
                    tab_id,
                    url: url.to_string(),
                    response_tx,
                })
                .await?;
            match tokio::time::timeout(Duration::from_secs(15), response_rx).await {
                Ok(Ok(Ok(final_url))) => Ok(format!("Navigated {tab_id} to {final_url}")),
                Ok(Ok(Err(err))) => Err(err),
                _ => Err("Navigation command timed out".to_string()),
            }
        }
        "browser_read_page" => {
            let tab_id = resolve_target_tab_id(shared, &args)?;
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
            run_cdp_eval_string(shared, tab_id, "browser_read_page", expr).await
        }
        "browser_get_selection" => {
            let tab_id = resolve_target_tab_id(shared, &args)?;
            let expr = "(window.getSelection ? window.getSelection().toString() : '')".to_string();
            run_cdp_eval_string(shared, tab_id, "browser_get_selection", expr).await
        }
        "browser_extract_links" => {
            let tab_id = resolve_target_tab_id(shared, &args)?;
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
            run_cdp_eval_string(shared, tab_id, "browser_extract_links", expr).await
        }
        "browser_capture_screenshot" => {
            let tab_id = resolve_target_tab_id(shared, &args)?;
            let include_image = match args.get("includeImage") {
                None => true,
                Some(Value::Bool(flag)) => *flag,
                _ => return Err("includeImage must be true or false.".into()),
            };
            let params = serde_json::json!({ "format": "png" }).to_string();
            let raw = run_cdp_method(
                shared,
                tab_id,
                "browser_capture_screenshot",
                "Page.captureScreenshot",
                params,
            )
            .await?;
            let mut val: Value = serde_json::from_str(&raw).map_err(|e| format!("Invalid CDP screenshot JSON: {e}"))?;
            let Some(Value::String(b64)) = val.get_mut("data").map(Value::take) else {
                return Err("CDP Page.captureScreenshot returned no image data".to_string());
            };
            let shot_dir = std::env::var("LOCALAPPDATA")
                .map(|d| data_root(std::path::Path::new(&d)).join("screenshots"))
                .unwrap_or_else(|_| std::env::temp_dir().join("Ternlet-screenshots"));
            let _ = std::fs::create_dir_all(&shot_dir);
            let file_path = shot_dir.join(screenshot_filename(tab_id, chrono::Utc::now()));
            let decoded = base64_decode_simple(&b64).map_err(|e| format!("PNG decode failed: {e}"))?;
            if !decoded.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err("The browser did not return a PNG screenshot.".into());
            }
            shared.ensure_current()?;
            std::fs::write(&file_path, &decoded)
                .map_err(|e| format!("Failed to save screenshot: {e}"))?;
            let metadata = serde_json::json!({
                "tabId": tab_id.0,
                "path": file_path.display().to_string(),
                "bytes": decoded.len(),
            });
            return Ok(ToolOutput::screenshot(
                serde_json::to_string_pretty(&metadata).unwrap_or_default(),
                include_image.then_some(b64),
            ));
        }
        "browser_inspect_dom" => {
            let tab_id = resolve_target_tab_id(shared, &args)?;
            let selector = args
                .get("selector")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("body");
            let max_nodes = args
                .get("maxNodes")
                .and_then(|v| v.as_u64())
                .unwrap_or(140)
                .clamp(20, 400);
            let selector_json = serde_json::to_string(selector).unwrap_or_else(|_| "\"body\"".into());
            let expr = format!(
                r#"(() => {{
  const rootSel = {selector_json};
  const root = document.querySelector(rootSel) || document.body;
  if (!root) return JSON.stringify({{ error: 'Root element not found for selector: ' + rootSel }});
  const skip = new Set(['SCRIPT','STYLE','NOSCRIPT','SVG','PATH','META','LINK','TEMPLATE']);
  const interestingTags = new Set(['BUTTON','A','INPUT','SELECT','TEXTAREA','FORM','CANVAS','TABLE','H1','H2','H3','H4','MAIN','SECTION','ARTICLE','DIALOG','NAV']);
  const elements = [];
  let truncated = false;
  const walk = (el, depth) => {{
    if (!el || el.nodeType !== 1 || skip.has(el.tagName) || depth > 14) return;
    if (elements.length >= {max_nodes}) {{ truncated = true; return; }}
    const style = window.getComputedStyle(el);
    if (style && (style.display === 'none' || style.visibility === 'hidden')) return;
    const tag = el.tagName;
    const id = el.id || '';
    const cls = typeof el.className === 'string' ? el.className.trim().slice(0, 120) : '';
    const role = el.getAttribute('role') || '';
    const aria = el.getAttribute('aria-label') || el.getAttribute('aria-describedby') || '';
    const dataAttrs = {{}};
    for (const attr of Array.from(el.attributes || [])) {{
      if (attr.name.startsWith('data-') && Object.keys(dataAttrs).length < 6) {{
        dataAttrs[attr.name] = String(attr.value || '').slice(0, 80);
      }}
    }}
    let directText = '';
    for (const ch of el.childNodes) {{
      if (ch.nodeType === 3) {{
        const t = (ch.textContent || '').replace(/\s+/g, ' ').trim();
        if (t) directText += (directText ? ' ' : '') + t;
      }}
    }}
    directText = directText.slice(0, 120);
    const hasData = Object.keys(dataAttrs).length > 0;
    const isInteractive = interestingTags.has(tag) || role || aria || el.hasAttribute('tabindex') || el.hasAttribute('contenteditable');
    const isInformative = id || hasData || directText || (cls && (el.children.length <= 2 || cls.includes('tile') || cls.includes('grid') || cls.includes('score') || cls.includes('board') || cls.includes('game')));
    if (isInteractive || isInformative) {{
      const entry = {{ d: depth, tag: tag.toLowerCase() }};
      if (id) entry.id = id;
      if (cls) entry.cls = cls;
      if (role) entry.role = role;
      if (aria) entry.aria = aria.slice(0, 100);
      if (hasData) entry.data = dataAttrs;
      if (tag === 'INPUT' || tag === 'BUTTON' || tag === 'SELECT' || tag === 'TEXTAREA') {{
        if (el.type) entry.type = el.type;
        if (el.name) entry.name = el.name;
        if (el.placeholder) entry.placeholder = el.placeholder.slice(0, 80);
        if (el.disabled) entry.disabled = true;
      }}
      if (tag === 'A' && el.getAttribute('href')) entry.href = el.getAttribute('href').slice(0, 120);
      if (directText) entry.text = directText;
      if (tag === 'CANVAS') {{ entry.w = el.width; entry.h = el.height; }}
      elements.push(entry);
    }}
    for (const child of el.children) walk(child, depth + 1);
  }};
  walk(root, 0);
  let lsKeys = [];
  try {{ lsKeys = Object.keys(window.localStorage || {{}}).slice(0, 40); }} catch {{}}
  return JSON.stringify({{
    title: document.title || '',
    url: location.href,
    origin: location.origin,
    rootSelector: rootSel,
    nodeCount: elements.length,
    truncated,
    localStorageKeys: lsKeys,
    elements
  }}, null, 2);
}})()"#
            );
            run_cdp_eval_string(shared, tab_id, "browser_inspect_dom", expr).await
        }
        "browser_save_custom_tools" => {
            let tab_id = resolve_target_tab_id(shared, &args)?;
            let path_prefix = args
                .get("pathPrefix")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let replace_all = args
                .get("replaceAll")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let Some(raw_tools) = args.get("tools") else {
                return Err("Missing required array parameter 'tools'".to_string());
            };
            let parsed: Vec<CustomToolSpec> = serde_json::from_value(raw_tools.clone())
                .map_err(|e| format!("Invalid 'tools' payload: {e}"))?;
            validate_custom_tool_specs(&parsed)?;

            let (response_tx, response_rx) = oneshot::channel();
            shared
                .send(McpCommand::SaveCustomTools {
                    tab_id,
                    path_prefix,
                    replace_all,
                    tools: parsed,
                    response_tx,
                })
                .await?;
            match await_with_approval_timeout(shared, response_rx).await {
                Ok(Ok(Ok(msg))) => Ok(msg),
                Ok(Ok(Err(err))) => Err(err),
                Ok(Err(_)) => Err("Custom tool save request was cancelled".to_string()),
                Err(wait) => Err(format!(
                    "Timed out waiting for user approval of custom tools ({wait})"
                )),
            }
        }
        "browser_delete_custom_tools" => {
            let tab_id = resolve_target_tab_id(shared, &args)?;
            let path_prefix = args
                .get("pathPrefix")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let tool_name = args
                .get("toolName")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let (response_tx, response_rx) = oneshot::channel();
            shared
                .send(McpCommand::DeleteCustomTools {
                    tab_id,
                    path_prefix,
                    tool_name,
                    response_tx,
                })
                .await?;
            match await_with_approval_timeout(shared, response_rx).await {
                Ok(Ok(Ok(msg))) => Ok(msg),
                Ok(Ok(Err(err))) => Err(err),
                Ok(Err(_)) => Err("Custom tool delete request was cancelled".to_string()),
                Err(wait) => Err(format!(
                    "Timed out waiting for custom tool deletion approval ({wait})"
                )),
            }
        }
        "browser_get_authoring_skill" => {
            let tab_id = if shared.agent.is_some() || args.get("tabId").is_some() {
                Some(resolve_target_tab_id(shared, &args)?)
            } else {
                resolve_target_tab_id(shared, &args).ok()
            };
            let (response_tx, response_rx) = oneshot::channel();
            shared
                .send(McpCommand::GetAuthoringSkill {
                    tab_id,
                    response_tx,
                })
                .await?;
            match tokio::time::timeout(Duration::from_secs(10), response_rx).await {
                Ok(Ok(Ok(skill))) => Ok(skill),
                Ok(Ok(Err(err))) => Err(err),
                _ => Err("Failed to load custom tools authoring skill".to_string()),
            }
        }
        "browser_get_site_skill" => {
            let tab_id = resolve_target_tab_id(shared, &args)?;
            let (response_tx, response_rx) = oneshot::channel();
            shared
                .send(McpCommand::GetSiteSkill {
                    tab_id,
                    response_tx,
                })
                .await?;
            match tokio::time::timeout(Duration::from_secs(10), response_rx).await {
                Ok(Ok(Ok(skill))) => Ok(skill),
                Ok(Ok(Err(err))) => Err(err),
                _ => Err("Failed to load per-site skill".to_string()),
            }
        }
        "browser_propose_skill_update" => {
            let scope = match args
                .get("scope")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref()
            {
                None | Some("site") => SkillScope::Site,
                Some("global") => SkillScope::Global,
                Some(other) => {
                    return Err(format!(
                        "Invalid 'scope' value '{other}': expected 'global' or 'site'."
                    ));
                }
            };
            let tab_id = if scope == SkillScope::Site {
                Some(resolve_target_tab_id(shared, &args)?)
            } else {
                None
            };
            let path_prefix = args
                .get("pathPrefix")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let title = args
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let rationale = args
                .get("rationale")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let rule_markdown = args
                .get("ruleMarkdown")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if title.is_empty() || rule_markdown.is_empty() {
                return Err(
                    "Both 'title' and 'ruleMarkdown' must be non-empty strings.".to_string()
                );
            }
            if rule_markdown.len() > 4096 {
                return Err("Skill update 'ruleMarkdown' must be <= 4096 bytes.".to_string());
            }
            let (response_tx, response_rx) = oneshot::channel();
            shared
                .send(McpCommand::ProposeSkillUpdate {
                    tab_id,
                    scope,
                    path_prefix,
                    title,
                    rationale,
                    rule_markdown,
                    response_tx,
                })
                .await?;
            match await_with_approval_timeout(shared, response_rx).await {
                Ok(Ok(Ok(msg))) => Ok(msg),
                Ok(Ok(Err(err))) => Err(err),
                Ok(Err(_)) => Err("Skill update proposal was cancelled".to_string()),
                Err(wait) => Err(format!(
                    "Timed out waiting for user approval of skill update ({wait})"
                )),
            }
        }
        _ => return execute_page_tool(shared, name, args).await,
    };
    builtin.map(ToolOutput::plain)
}

async fn execute_page_tool(
    shared: &turn::Call<'_>,
    name: &str,
    args: Value,
) -> Result<ToolOutput, String> {
    // Resolve target tab + WebMCP tool (either active tab or namespaced background tab)
    let (tab_id, registration) = {
        let guard = shared.snapshot.read().expect("snapshot lock poisoned");
        let namespaced =
            shared.agent.is_some() || guard.exposure_policy == TabExposurePolicy::AllTabsNamespaced;
        let (target, raw_name) = if namespaced {
            parse_namespaced_tool(name).unwrap_or((guard.active_tab, name))
        } else {
            (guard.active_tab, name)
        };
        let found = if target == guard.active_tab {
            guard.active_tools.iter().find(|t| t.name == raw_name).ok_or_else(|| format!(
                "WebMCP tool '{name}' is not registered on the active page ({}). Check browser_get_page_info for toolHint and current registrations.",
                guard.active_url
            ))?
        } else {
            let tab = guard
                .all_tab_tools
                .iter()
                .find(|t| t.id == target)
                .ok_or_else(|| format!("Tab {} is not open.", target.0))?;
            tab.tools
                .iter()
                .find(|t| t.name == raw_name)
                .ok_or_else(|| {
                    format!(
                        "WebMCP tool '{raw_name}' is not registered on tab {}.",
                        target.0
                    )
                })?
        };
        discovery::check_container_args(found, &args)?;
        (target, Box::new(found.clone()))
    };

    let call_id = Uuid::new_v4().to_string();
    let (response_tx, response_rx) = oneshot::channel();

    let has_schema = registration.output_schema.is_some();
    let tool_name = registration.name.clone();
    shared
        .send(McpCommand::InvokePageTool {
            call_id: call_id.clone(),
            tab_id,
            tool_name: tool_name.clone(),
            arguments: args,
            registration,
            response_tx,
        })
        .await?;

    match await_with_approval_timeout(shared, response_rx).await {
        Ok(Ok(Ok(res))) if res.call_id != call_id || res.tool_name != tool_name => {
            Err("Discarded a response for a different tool call.".into())
        }
        Ok(Ok(Ok(res))) => ToolOutput::page(res, has_schema),
        Ok(Ok(Err(err))) => Err(err),
        Ok(Err(_)) => Err("Tool call was cancelled before completing".to_string()),
        Err(wait) => Err(format!(
            "Timed out waiting for browser tool approval or execution ({wait})"
        )),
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
            "tabId": {"type":"integer","description":"Optional target tab ID"},
            "url": {
                "type": "string",
                "description": "URL to navigate the working browser tab to"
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

    let mut describe = Tool::default();
    describe.name = Cow::Borrowed("ternlet_describe");
    describe.description = Some(Cow::Borrowed(
        "Discover Ternlet, preferences, activity and allowed tools. For browser dashboards check topic canvas and canvas_context.environment before authoring. Browser tools do not imply native Canvas access. Only the user can transfer, connect, install or apply.",
    ));
    describe.input_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type":"object", "additionalProperties":false,
        "properties":{
            "topic":{"type":"string","enum":["overview","settings","workspace","agents","tasks","tools","canvas"]},
            "offset":{"type":"integer","minimum":0},
            "limit":{"type":"integer","minimum":1,"maximum":50},
            "tabId":{"type":"integer","minimum":1,"description":"Filter workspace, tasks or tools by an authorized tab."},
            "preview":{"type":"object","description":"Optional partial preferences for topic settings. Returns a diff only.",
                "additionalProperties":false,"properties":{
                    "themePreset":{"enum":["nordic","ocean","sage","lavender","warm","graphite"]},
                    "darkMode":{"type":"boolean"},"showBookmarksBar":{"type":"boolean"},
                    "restoreSession":{"type":"boolean"},"searchEngine":{"enum":["google","duckDuckGo","bing","perplexity","kagi"]}
                }}
        }
    })));
    describe.annotations = Some(read_only.clone());

    let mut page_info = Tool::default();
    page_info.name = Cow::Borrowed("browser_get_page_info");
    page_info.description = Some(Cow::Borrowed(
        "Inspect this tab's WebMCP registrations, Canvas capabilities and toolHint for permissions or custom tools. Optionally wait for page load or a named tool. Recheck after transfer, grant, navigation or tool save.",
    ));
    page_info.input_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type": "object",
        "properties": {
            "tabId": {"type": "integer", "description": "Optional target tab ID"},
            "waitForReady": { "type": "boolean", "description": "Wait for an in-progress navigation to finish." },
            "waitForTool": { "type": "string", "minLength": 1, "description": "Wait for this exact tool name to be available on the current tab." },
            "timeoutMs": { "type": "integer", "minimum": 1, "maximum": 15000, "default": 5000, "description": "On expiry return the current inventory with waitTimedOut true." }
        }
    })));
    page_info.annotations = Some(read_only.clone());

    let mut list_tabs = Tool::default();
    list_tabs.name = Cow::Borrowed("browser_list_tabs");
    list_tabs.description = Some(Cow::Borrowed("List all open tabs in Ternlet."));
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
        "Save a PNG of a website viewport. For built-in Canvas use canvas_capture instead. MCP clients receive an inline image plus the saved path and byte count. Set includeImage to false for file metadata only.",
    ));
    let mut screenshot_schema = (*tab_opt_schema).clone();
    screenshot_schema["properties"]["includeImage"] = serde_json::json!({
        "type": "boolean", "default": true, "description": "Include the captured PNG as an MCP image block."
    });
    capture_screenshot.input_schema = Arc::new(screenshot_schema);
    capture_screenshot.annotations = Some(read_only_ann.clone());

    let inspect_dom_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type": "object",
        "properties": {
            "tabId": {
                "type": "integer",
                "description": "Optional numeric tab ID (defaults to active tab)"
            },
            "selector": {
                "type": "string",
                "description": "Optional CSS root selector (defaults to 'body')"
            },
            "maxNodes": {
                "type": "integer",
                "description": "Maximum structural/interactive elements to return (default 140, max 400)"
            }
        }
    })));
    let mut inspect_dom = Tool::default();
    inspect_dom.name = Cow::Borrowed("browser_inspect_dom");
    inspect_dom.description = Some(Cow::Borrowed(
        "Return a compact structured DOM snapshot (tags, ids, classes, roles, aria/data attributes, canvases, interactive controls, and localStorage key names) to analyze a site and build custom WebMCP tools.",
    ));
    inspect_dom.input_schema = inspect_dom_schema;
    inspect_dom.annotations = Some(read_only_ann.clone());

    let save_custom_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type": "object",
        "properties": {
            "tabId": {
                "type": "integer",
                "description": "Optional numeric tab ID (defaults to active tab)"
            },
            "pathPrefix": {
                "type": "string",
                "description": "Optional URL path prefix to isolate tools on multi-app origins (e.g. '/document' vs '/spreadsheets', or '/crm'). Omit to use the automatic siteScope (known multi-app origins like docs.google.com/document and docs.google.com/spreadsheets are auto-scoped); pass '' for whole-origin."
            },
            "replaceAll": {
                "type": "boolean",
                "description": "If true, replace all existing custom tools for this site scope; otherwise upsert by tool name (default false)"
            },
            "tools": {
                "type": "array",
                "description": "Custom WebMCP tools to cache for this site scope (requires user approval)",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Short snake_case tool name (not starting with browser_)" },
                        "description": { "type": "string", "description": "Clear description of what the tool reads or does" },
                        "inputSchema": { "type": "object", "description": "JSON Schema object for arguments" },
                        "annotations": {
                            "type": "object",
                            "properties": {
                                "readOnlyHint": { "type": "boolean" },
                                "destructiveHint": { "type": "boolean" },
                                "idempotentHint": { "type": "boolean" }
                            }
                        },
                        "code": { "type": "string", "description": "Async JS function body receiving `args` and returning JSON/string (executed via CSP-proof CDP)" }
                    },
                    "required": ["name", "description", "code"]
                }
            }
        },
        "required": ["tools"]
    })));
    let mut save_custom = Tool::default();
    save_custom.name = Cow::Borrowed("browser_save_custom_tools");
    save_custom.description = Some(Cow::Borrowed(
        "Propose and cache reusable custom AI-synthesized WebMCP tools for the active website's origin. Always prompts the user to review and approve the JS code before saving.",
    ));
    save_custom.input_schema = save_custom_schema;

    let delete_custom_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type": "object",
        "properties": {
            "tabId": {
                "type": "integer",
                "description": "Optional numeric tab ID (defaults to active tab)"
            },
            "pathPrefix": {
                "type": "string",
                "description": "Optional URL path prefix override; omit to target the active tab's matched siteScope"
            },
            "toolName": {
                "type": "string",
                "description": "Optional single custom tool name to remove; omit to delete all custom tools cached for this site scope"
            }
        }
    })));
    let mut delete_custom = Tool::default();
    delete_custom.name = Cow::Borrowed("browser_delete_custom_tools");
    delete_custom.description = Some(Cow::Borrowed(
        "Delete one or all cached custom WebMCP tools for the active site's origin (requires user confirmation).",
    ));
    delete_custom.input_schema = delete_custom_schema;

    let mut get_skill = Tool::default();
    get_skill.name = Cow::Borrowed("browser_get_authoring_skill");
    get_skill.description = Some(Cow::Borrowed(
        "Read both the Global Custom WebMCP Tool Authoring Skill (`custom-webmcp-authoring.md`) and the active website's Per-Site Skill (if any) before building or refining custom site tools.",
    ));
    get_skill.input_schema = tab_opt_schema.clone();
    get_skill.annotations = Some(read_only_ann.clone());

    let mut get_site_skill = Tool::default();
    get_site_skill.name = Cow::Borrowed("browser_get_site_skill");
    get_site_skill.description = Some(Cow::Borrowed(
        "Read the active website's Per-Site Skill playbook (site-specific DOM quirks, state schemas, tool usage tips, and workflows) when `hasSiteSkill` is true.",
    ));
    get_site_skill.input_schema = tab_opt_schema;
    get_site_skill.annotations = Some(read_only_ann);

    let propose_skill_schema = Arc::new(value_to_json_object(serde_json::json!({
        "type": "object",
        "properties": {
            "scope": {
                "type": "string",
                "enum": ["site", "global"],
                "description": "Use 'site' (default) for site-specific schemas, DOM quirks, workflows, or strategy bound to the active origin; use 'global' ONLY for generalizable cross-site engineering patterns"
            },
            "tabId": {
                "type": "integer",
                "description": "Optional numeric tab ID when scope is 'site' (defaults to active tab)"
            },
            "pathPrefix": {
                "type": "string",
                "description": "Optional URL path prefix when scope is 'site' (e.g. '/spreadsheets' or '/crm'); omit to use the active tab's automatic siteScope"
            },
            "title": {
                "type": "string",
                "description": "Short descriptive title for the lesson"
            },
            "rationale": {
                "type": "string",
                "description": "Brief explanation of what prompted this lesson (e.g. learned while building or using tools on play2048.co)"
            },
            "ruleMarkdown": {
                "type": "string",
                "description": "Concise Markdown bullet(s) or pattern to append to the selected skill layer"
            }
        },
        "required": ["scope", "title", "rationale", "ruleMarkdown"]
    })));
    let mut propose_skill = Tool::default();
    propose_skill.name = Cow::Borrowed("browser_propose_skill_update");
    propose_skill.description = Some(Cow::Borrowed(
        "Suggest an update to either the active site's Per-Site Skill (`scope: 'site'`) or the Global Authoring Skill (`scope: 'global'`). Always requires explicit user approval.",
    ));
    propose_skill.input_schema = propose_skill_schema;

    vec![
        describe,
        page_info,
        list_tabs,
        switch_tab,
        navigate,
        read_page,
        get_selection,
        extract_links,
        capture_screenshot,
        inspect_dom,
        save_custom,
        delete_custom,
        get_skill,
        get_site_skill,
        propose_skill,
    ]
}

fn validate_custom_tool_specs(tools: &[CustomToolSpec]) -> Result<(), String> {
    if tools.is_empty() {
        return Err("At least one custom tool must be provided.".to_string());
    }
    if tools.len() > 20 {
        return Err("A single save request supports at most 20 custom tools.".to_string());
    }
    let mut seen = std::collections::HashSet::new();
    for t in tools {
        let name = t.name.trim();
        if name.is_empty() || name.len() > 64 {
            return Err(format!("Invalid tool name '{name}': must be 1..=64 chars."));
        }
        if name.starts_with("browser_") {
            return Err(format!(
                "Custom tool name '{name}' cannot start with reserved prefix 'browser_'."
            ));
        }
        let valid_chars = name
            .bytes()
            .enumerate()
            .all(|(i, b)| {
                if i == 0 {
                    b.is_ascii_alphabetic()
                } else {
                    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
                }
            });
        if !valid_chars {
            return Err(format!(
                "Invalid tool name '{name}': must start with a letter and contain only ASCII letters, digits, '_' or '-'."
            ));
        }
        if !seen.insert(name.to_string()) {
            return Err(format!("Duplicate custom tool name '{name}' in payload."));
        }
        if t.code.trim().is_empty() {
            return Err(format!("Custom tool '{name}' has empty JS code."));
        }
        if t.code.len() > 65_536 {
            return Err(format!(
                "Custom tool '{name}' JS code exceeds 64 KB limit."
            ));
        }
    }
    Ok(())
}

fn resolve_target_tab_id(shared: &SharedHubState, args: &Value) -> Result<TabId, String> {
    let snap = shared.snapshot.read().expect("snapshot lock poisoned");
    resolve_in_snapshot(&snap, shared.agent.is_some(), args)
}

fn resolve_in_snapshot(snap: &BrowserSnapshot, embedded: bool, args: &Value) -> Result<TabId, String> {
    if let Some(value) = args.get("tabId") {
        let num = value.as_u64().ok_or("Expected a numeric tabId")?;
        let requested = TabId(num);
        if !embedded && snap.exposure_policy == TabExposurePolicy::ActiveTabOnly && requested != snap.active_tab
        {
            return Err(format!(
                "Tab {} cannot be accessed while tab exposure policy is Active Tab Only. Switch to that tab or enable All Tabs (Namespaced).",
                requested.0
            ));
        }
        if !snap.tabs.iter().any(|t| t.id == requested) {
            return Err(format!(
                "Tab {} is not available to MCP tools (it may be closed or an InPrivate tab).",
                requested.0
            ));
        }
        return Ok(requested);
    }

    if !snap.tabs.iter().any(|t| t.id == snap.active_tab) {
        return Err(
            "Active tab is not available to MCP tools (InPrivate tabs are isolated from MCP)."
                .to_string(),
        );
    }
    Ok(snap.active_tab)
}

async fn run_cdp_method(
    shared: &turn::Call<'_>,
    tab_id: TabId,
    tool_name: &str,
    method: &str,
    params_json: String,
) -> Result<String, String> {
    let (response_tx, response_rx) = oneshot::channel();
    shared
        .send(McpCommand::RunCdp {
            tab_id,
            tool_name: tool_name.to_string(),
            method: method.to_string(),
            params_json,
            response_tx,
        })
        .await?;
    match await_with_approval_timeout(shared, response_rx).await {
        Ok(Ok(Ok(raw))) => Ok(raw),
        Ok(Ok(Err(err))) => Err(err),
        Ok(Err(_)) => Err(format!("CDP {method} was cancelled")),
        Err(wait) => Err(format!("CDP {method} timed out ({wait})")),
    }
}

async fn run_cdp_eval_string(
    shared: &turn::Call<'_>,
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

    let custom_prefix = if desc.source.is_custom() {
        "[Custom cached] "
    } else {
        ""
    };
    let (name, description) = match override_name {
        Some((ns_name, prefix)) => (
            ns_name,
            format!("{prefix}{custom_prefix}{}", desc.description),
        ),
        None => (
            desc.name.clone(),
            format!("{custom_prefix}{}", desc.description),
        ),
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

    #[test]
    fn simultaneous_screenshots_of_one_tab_do_not_share_a_file() {
        let tick = chrono::Utc::now();
        let first = screenshot_filename(TabId(7), tick);
        let second = screenshot_filename(TabId(7), tick);
        assert_ne!(first, second);
        assert!(first.starts_with("tab7-") && first.ends_with(".png"));
    }

    #[tokio::test]
    async fn disconnect_releases_tool_notifications_even_when_the_turn_stays_open() {
        use tokio::io::AsyncWriteExt;

        let (public, _) = start_mcp_hub().await.unwrap();
        let turn = public.agent_channel().unwrap();
        let hub = turn.hub();
        let (address, key) = hub.stdio_bridge_addr().split_once('/').unwrap();
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        stream.write_all(key.as_bytes()).await.unwrap();
        let initialize = serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion":"2025-11-25","capabilities":{},
                       "clientInfo":{"name":"test","version":"1"}}
        });
        let ready = serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        stream
            .write_all(format!("{initialize}\n{ready}\n").as_bytes())
            .await
            .unwrap();
        let subscriptions = &hub.shared.tools_changed_tx;
        tokio::time::timeout(Duration::from_secs(3), async {
            while subscriptions.receiver_count() == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("client did not subscribe");
        drop(stream);
        tokio::time::timeout(Duration::from_secs(3), subscriptions.closed())
            .await
            .expect("a disconnected client retained a tool notification worker");
        drop(turn);
    }

    #[test]
    fn approval_wait_label_formats_minutes_and_seconds() {
        assert_eq!(approval_wait_label(300), "5 min");
        assert_eq!(approval_wait_label(3600), "60 min");
        assert_eq!(approval_wait_label(90), "90s");
    }

    #[tokio::test]
    async fn approval_timeout_is_configurable_and_can_be_disabled() {
        let (handle, _rx) = start_mcp_hub().await.expect("start hub");
        assert_eq!(
            handle.shared.approval_timeout_secs.load(Ordering::Relaxed),
            DEFAULT_APPROVAL_TIMEOUT_SECS
        );

        // A short timeout gives up and reports the configured wait.
        handle.set_approval_timeout(Some(Duration::from_secs(1)));
        let (_tx, rx) = oneshot::channel::<u32>();
        let res = await_with_approval_timeout(&handle.shared, rx).await;
        assert_eq!(res.unwrap_err(), "1s");

        // No timeout waits until the user answers.
        handle.set_approval_timeout(None);
        assert_eq!(handle.shared.approval_timeout_secs.load(Ordering::Relaxed), 0);
        let (tx, rx) = oneshot::channel::<u32>();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let _ = tx.send(7);
        });
        let res = await_with_approval_timeout(&handle.shared, rx).await;
        assert_eq!(res.unwrap().unwrap(), 7);
    }

    #[tokio::test]
    async fn dropping_direct_page_call_retires_its_receiver_even_after_session_switch() {
        let (handle, mut commands) = start_mcp_hub().await.unwrap();
        handle.set_approval_timeout(None);
        handle.update_snapshot(BrowserSnapshot {
            active_tools: vec![serde_json::from_value(serde_json::json!({
                "name": "lookup", "description": "test", "source": "imperativeDocument",
                "inputSchema": {"type": "object"}
            })).unwrap()],
            ..Default::default()
        });
        let mut call = Box::pin(handle.execute_tool_direct("lookup", serde_json::json!({})));
        let command = tokio::select! {
            command = commands.recv() => command.unwrap(),
            result = &mut call => panic!("unexpected early result {result:?}"),
        };
        let McpCommand::InvokePageTool { response_tx, .. } = command else {
            panic!("expected page call");
        };
        assert!(!response_tx.is_closed());
        drop(call);
        assert!(response_tx.is_closed());
        assert!(matches!(commands.try_recv(), Ok(McpCommand::PruneAbandonedApprovals)));
    }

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
            active_site_scope: "http://127.0.0.1:9999".into(),
            active_has_site_skill: false,
            discovery: ToolDiscovery::default(),
            active_tools: vec![t1.clone()],
            tabs: Vec::new(),
            all_tab_tools: vec![
                TabToolsSnapshot {
                    id: TabId(1),
                    title: "Store".into(),
                    url: "http://127.0.0.1:9999/".into(),
                    origin: "http://127.0.0.1:9999".into(),
                    discovery: ToolDiscovery::default(),
                    site_scope: String::new(),
                    has_site_skill: false,
                    tools: vec![t1],
                },
                TabToolsSnapshot {
                    id: TabId(2),
                    title: "Weather".into(),
                    url: "https://weather.example/".into(),
                    origin: "https://weather.example".into(),
                    discovery: ToolDiscovery::default(),
                    site_scope: String::new(),
                    has_site_skill: false,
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
        assert!(names.contains(&"browser_inspect_dom"));
        assert!(names.contains(&"browser_save_custom_tools"));
        assert!(names.contains(&"browser_delete_custom_tools"));
        assert!(names.contains(&"browser_get_authoring_skill"));
        assert!(names.contains(&"browser_get_site_skill"));
        assert!(names.contains(&"browser_propose_skill_update"));
        assert_eq!(parse_namespaced_tool("tab2__get_weather"), Some((TabId(2), "get_weather")));
    }

    #[test]
    fn custom_tool_validation_blocks_reserved_prefix_and_empty_code() {
        let valid = vec![CustomToolSpec {
            name: "make_move".into(),
            description: "Slide 2048 tiles".into(),
            input_schema: serde_json::json!({ "type": "object", "properties": {} }),
            annotations: WebAnn::default(),
            code: "return { ok: true };".into(),
        }];
        assert!(validate_custom_tool_specs(&valid).is_ok());

        let reserved = vec![CustomToolSpec {
            name: "browser_hack".into(),
            description: "Reserved prefix".into(),
            input_schema: serde_json::json!({}),
            annotations: WebAnn::default(),
            code: "return 1;".into(),
        }];
        assert!(validate_custom_tool_specs(&reserved).is_err());

        let empty_code = vec![CustomToolSpec {
            name: "get_state".into(),
            description: "Empty".into(),
            input_schema: serde_json::json!({}),
            annotations: WebAnn::default(),
            code: "   ".into(),
        }];
        assert!(validate_custom_tool_specs(&empty_code).is_err());
    }

    #[test]
    fn hmac_sha256_matches_rfc4231_vectors() {
        // RFC 4231 Test Case 1: key = 0x0b * 20, data = "Hi There"
        let tc1 = hmac_sha256_hex(&[0x0b; 20], b"Hi There");
        assert_eq!(
            tc1,
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );

        // RFC 4231 Test Case 2: key = "Jefe", data = "what do ya want for nothing?"
        let tc2 = hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            tc2,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[tokio::test]
    async fn resolve_target_tab_enforces_active_tab_only_and_private_isolation() {
        let (handle, _rx) = start_mcp_hub().await.expect("start hub");
        handle.update_snapshot(BrowserSnapshot {
            active_tab: TabId(1),
            active_url: "https://example.com/".into(),
            active_title: "Example".into(),
            active_origin: "https://example.com".into(),
            active_site_scope: "https://example.com".into(),
            active_has_site_skill: false,
            discovery: ToolDiscovery::default(),
            active_tools: Vec::new(),
            tabs: vec![
                TabSummary {
                    id: TabId(1),
                    title: "Example".into(),
                    url: "https://example.com/".into(),
                    origin: "https://example.com".into(),
                    tool_count: 0,
                    active: true,
                },
                TabSummary {
                    id: TabId(2),
                    title: "Background".into(),
                    url: "https://bg.example/".into(),
                    origin: "https://bg.example".into(),
                    tool_count: 0,
                    active: false,
                },
            ],
            all_tab_tools: Vec::new(),
            exposure_policy: TabExposurePolicy::ActiveTabOnly,
        });

        // Default & active tab succeed
        assert_eq!(
            resolve_target_tab_id(&handle.shared, &serde_json::json!({})),
            Ok(TabId(1))
        );
        assert_eq!(
            resolve_target_tab_id(&handle.shared, &serde_json::json!({ "tabId": 1 })),
            Ok(TabId(1))
        );
        // Background tab is rejected under ActiveTabOnly
        assert!(resolve_target_tab_id(&handle.shared, &serde_json::json!({ "tabId": 2 })).is_err());
        // Unlisted (e.g., InPrivate) tab 99 is always rejected
        assert!(resolve_target_tab_id(&handle.shared, &serde_json::json!({ "tabId": 99 })).is_err());

        // Switching to AllTabsNamespaced allows regular background tab 2, still rejects unlisted tab 99
        let mut snap = handle.shared.snapshot.read().unwrap().clone();
        snap.exposure_policy = TabExposurePolicy::AllTabsNamespaced;
        handle.update_snapshot(snap);
        assert_eq!(
            resolve_target_tab_id(&handle.shared, &serde_json::json!({ "tabId": 2 })),
            Ok(TabId(2))
        );
        assert!(resolve_target_tab_id(&handle.shared, &serde_json::json!({ "tabId": 99 })).is_err());

        // When active tab is InPrivate (excluded from tabs), default resolution fails closed
        handle.update_snapshot(BrowserSnapshot {
            active_tab: TabId(99),
            tabs: vec![TabSummary {
                id: TabId(1),
                title: "Example".into(),
                url: "https://example.com/".into(),
                origin: "https://example.com".into(),
                tool_count: 0,
                active: false,
            }],
            exposure_policy: TabExposurePolicy::AllTabsNamespaced,
            ..Default::default()
        });
        assert!(resolve_target_tab_id(&handle.shared, &serde_json::json!({})).is_err());
    }

    #[tokio::test]
    async fn handoff_router_rejects_unauthenticated_before_body_and_proves_identity() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let (handle, _rx) = start_mcp_hub().await.expect("start hub");
        // Separate ports: /mcp must not share the handoff port
        assert_ne!(
            handle.endpoint_url().trim_end_matches("/mcp"),
            handle.handoff_url()
        );
        let addr = handle.handoff_url().trim_start_matches("http://");

        // 1. Challenge endpoint proves knowledge of the pairing token via HMAC-SHA256
        let nonce = "0123456789abcdef0123456789abcdef";
        let mut s1 = tokio::net::TcpStream::connect(addr)
            .await
            .expect("connect challenge");
        let req1 = format!(
            "GET /challenge?nonce={nonce} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
        );
        s1.write_all(req1.as_bytes()).await.unwrap();
        let mut raw1 = String::new();
        s1.read_to_string(&mut raw1).await.unwrap();
        assert!(raw1.starts_with("HTTP/1.1 200 OK"), "got: {raw1}");
        assert!(
            !raw1.to_ascii_lowercase().contains("access-control-allow-origin"),
            "handoff endpoints must not send wildcard CORS headers: {raw1}"
        );
        let body_str = raw1.split("\r\n\r\n").nth(1).unwrap_or("");
        let body: Value = serde_json::from_str(body_str).expect("challenge json");
        let expected_proof = hmac_sha256_hex(handle.handoff_token().as_bytes(), nonce.as_bytes());
        assert_eq!(
            body.get("proof").and_then(|v| v.as_str()),
            Some(expected_proof.as_str())
        );

        // 2. Unauthorized POST with invalid JSON still returns 401 (middleware runs BEFORE Json extractor)
        let mut s2 = tokio::net::TcpStream::connect(addr)
            .await
            .expect("connect sync-cookies");
        let bad_body = "{not valid json";
        let req2 = format!(
            "POST /sync-cookies HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{bad_body}",
            bad_body.len()
        );
        s2.write_all(req2.as_bytes()).await.unwrap();
        let mut raw2 = String::new();
        s2.read_to_string(&mut raw2).await.unwrap();
        assert!(
            raw2.starts_with("HTTP/1.1 401 Unauthorized"),
            "expected 401 before Json extractor, got: {raw2}"
        );
    }
}
