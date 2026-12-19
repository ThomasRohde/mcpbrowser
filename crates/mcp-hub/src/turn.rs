//! A capability for a single embedded turn. A provider never receives the
//! public browser endpoint, and an expired endpoint is never rebound.
use super::*;
use std::pin::Pin;
use std::sync::OnceLock;
use std::task::{Context as TaskContext, Poll};
use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};
use tokio::sync::watch;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TurnStamp {
    id: Uuid,
    revision: u64,
    sequence: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Ready,
    Paused,
    Closed,
}

pub(super) struct Gate {
    stamp: TurnStamp,
    phase: Phase,
    // Independent of the document phase. Publishing a fresh document must
    // never grant capacity that the scheduler gave to another provider.
    parked: bool,
    changed: std::collections::HashMap<TabId, u64>,
}

impl Gate {
    fn accepts(&self, stamp: TurnStamp, tab: TabId) -> bool {
        self.phase == Phase::Ready
            && self.stamp.id == stamp.id
            && self.stamp.revision == stamp.revision
            && self
                .changed
                .get(&tab)
                .is_none_or(|floor| stamp.sequence >= *floor)
    }

    fn blocked(&self) -> bool {
        self.phase == Phase::Paused || (self.phase == Phase::Ready && self.parked)
    }

    pub(super) fn parked(&self) -> bool {
        self.phase != Phase::Closed && self.parked
    }
}

pub struct AgentChannel {
    hub: McpHubHandle,
    bridge: tokio::task::JoinHandle<()>,
}

impl AgentChannel {
    pub fn hub(&self) -> McpHubHandle {
        self.hub.clone()
    }

    fn gate(&self) -> &watch::Sender<Gate> {
        self.hub.shared.agent.as_ref().unwrap()
    }

    /// Identify the originating turn, even for an expired document. Only
    /// `accepts` authorizes a command or approval for the current document.
    pub fn owns(&self, stamp: TurnStamp) -> bool {
        self.gate().borrow().stamp.id == stamp.id
    }

    /// Hold new tool calls and pending replies until the scheduler admits
    /// this turn again. Existing approvals keep their stamps and deadlines.
    pub fn set_parked(&self, parked: bool) {
        self.gate()
            .send_if_modified(|g| std::mem::replace(&mut g.parked, parked) != parked);
    }

    pub fn is_parked(&self) -> bool {
        self.gate().borrow().parked
    }

    /// Withdraw this secondary document until the browser publishes its
    /// replacement. Never issue a new stamp against the previous inventory.
    pub fn invalidate_tab(&self, tab: TabId) {
        let mut snapshot = self
            .hub
            .shared
            .snapshot
            .write()
            .expect("snapshot lock poisoned");
        if !snapshot.tabs.iter().any(|t| t.id == tab)
            && !snapshot.all_tab_tools.iter().any(|t| t.id == tab)
        {
            return;
        }
        if snapshot.active_tab == tab {
            drop(snapshot);
            self.invalidate();
            return;
        }
        snapshot.tabs.retain(|t| t.id != tab);
        snapshot.all_tab_tools.retain(|t| t.id != tab);
        self.gate().send_modify(|g| {
            g.stamp.sequence += 1;
            g.changed.insert(tab, g.stamp.sequence);
        });
        drop(snapshot);
        self.hub.shared.snapshot_changed.notify_waiters();
        self.hub.notify_tool_list_changed();
    }

    pub fn accepts(&self, stamp: TurnStamp, tab: TabId) -> bool {
        self.gate().borrow().accepts(stamp, tab)
    }

    pub fn publish(&self, snapshot: BrowserSnapshot) {
        self.hub.update_snapshot(snapshot);
        self.gate().send_if_modified(|g| {
            if g.phase == Phase::Ready {
                return false;
            }
            g.phase = Phase::Ready;
            true
        });
    }

    pub fn invalidate(&self) {
        self.gate().send_modify(|g| {
            g.stamp.revision += 1;
            g.changed.clear();
            g.phase = Phase::Paused;
        });
        self.hub.update_snapshot(BrowserSnapshot::default());
    }
}

impl Drop for AgentChannel {
    fn drop(&mut self) {
        self.gate().send_modify(|g| g.phase = Phase::Closed);
        self.hub.update_snapshot(BrowserSnapshot::default());
        self.bridge.abort();
    }
}

async fn closed(mut state: watch::Receiver<Gate>) {
    let _ = state.wait_for(|gate| gate.phase == Phase::Closed).await;
}

fn bind() -> std::io::Result<TcpListener> {
    let socket = std::net::TcpListener::bind("127.0.0.1:0")?;
    socket.set_nonblocking(true)?;
    TcpListener::from_std(socket)
}

// rmcp normally gives handlers five seconds to finish on EOF. A pending
// approval must become unusable as soon as its provider disconnects, even
// while the browser still holds the turn and another provider is connected.
struct BridgeInput {
    socket: tokio::net::tcp::OwnedReadHalf,
    disconnect: Option<oneshot::Sender<()>>,
}

impl AsyncRead for BridgeInput {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.remaining();
        let result = Pin::new(&mut self.socket).poll_read(cx, buf);
        if result.is_ready() && before != 0 && buf.remaining() == before {
            self.disconnect.take();
        }
        result
    }
}

async fn serve_bridge(
    shared: Arc<SharedHubState>,
    mut stream: tokio::net::TcpStream,
    token: String,
) {
    let mut key = [0; 32];
    if !matches!(
        tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut key)).await,
        Ok(Ok(_))
    ) || !constant_time_eq(&key, token.as_bytes())
    {
        return;
    }
    let (socket, writer) = stream.into_split();
    let (disconnect, eof) = oneshot::channel();
    let input = BridgeInput {
        socket,
        disconnect: Some(disconnect),
    };
    if let Ok(server) = McpHubHandler::new(shared).serve((input, writer)).await {
        let cancel = server.cancellation_token();
        tokio::select! {
            _ = eof => cancel.cancel(),
            _ = server.waiting() => {}
        }
    }
}

impl McpHubHandle {
    /// Called within the browser's Tokio runtime. No handoff server or profile
    /// files are shared with an embedded provider.
    pub fn agent_channel(&self) -> Result<AgentChannel> {
        let http = bind()?;
        let tcp = bind()?;
        let token = Uuid::new_v4().simple().to_string();
        let route = format!("/mcp/{token}");
        let endpoint_url = format!("http://{}{route}", http.local_addr()?);
        let stdio_bridge_addr = format!("{}/{}", tcp.local_addr()?, token);
        let shared = Arc::new(SharedHubState {
            snapshot: RwLock::new(BrowserSnapshot::default()),
            cmd_tx: self.shared.cmd_tx.clone(),
            tools_changed_tx: broadcast::channel(32).0,
            snapshot_changed: tokio::sync::Notify::new(),
            handoff_token: String::new(),
            approval_timeout_secs: AtomicU64::new(
                self.shared.approval_timeout_secs.load(Ordering::Relaxed),
            ),
            agent: Some(
                watch::channel(Gate {
                    stamp: TurnStamp {
                        id: Uuid::new_v4(),
                        revision: 0,
                        sequence: 0,
                    },
                    phase: Phase::Idle,
                    parked: false,
                    changed: Default::default(),
                })
                .0,
            ),
        });
        // Aborting only the listener leaves accepted HTTP sessions alive.
        // Cancel the MCP workers and close keep-alive connections as well.
        let config = StreamableHttpServerConfig::default();
        let cancel = config.cancellation_token.clone();
        // Graceful shutdown alone waits forever if a client stops sending
        // halfway through a request, before an MCP session can handle it.
        let requests = cancel.clone();
        let router = mcp_router(shared.clone(), &route, config).layer(middleware::from_fn(
            move |request: Request, next: Next| {
                let stop = requests.clone();
                async move {
                    tokio::select! {
                        biased;
                        _ = stop.cancelled() => StatusCode::GONE.into_response(),
                        response = next.run(request) => response,
                    }
                }
            },
        ));
        let state = shared.agent.as_ref().unwrap().subscribe();
        tokio::spawn(async move {
            let shutdown = async move {
                closed(state).await;
                cancel.cancel();
            };
            if let Err(error) = axum::serve(http, router)
                .with_graceful_shutdown(shutdown)
                .await
            {
                tracing::warn!(%error, "Embedded MCP listener stopped");
            }
        });
        let bridge_state = shared.clone();
        let bridge = tokio::spawn(async move {
            while let Ok((stream, _)) = tcp.accept().await {
                let shared = bridge_state.clone();
                let token = token.clone();
                tokio::spawn(async move {
                    let state = shared.agent.as_ref().unwrap().subscribe();
                    tokio::select! {
                        _ = closed(state) => {},
                        _ = serve_bridge(shared, stream, token) => {}
                    }
                });
            }
        });
        Ok(AgentChannel {
            hub: McpHubHandle {
                endpoint_url,
                stdio_bridge_addr,
                shared,
                handoff_url: String::new(),
                handoff_token: String::new(),
                handoff_port_conflict: false,
            },
            bridge,
        })
    }
}

/// Keep the revision captured *before* resolving a descriptor all the way
/// to the UI queue. A navigation may happen between lookup and dispatch.
pub(super) struct Call<'a> {
    state: &'a SharedHubState,
    stamp: Option<TurnStamp>,
    // Recorded when the router resolves the command, not inferred from
    // tool argument names. Page tools can themselves have a "tabId" field.
    target: OnceLock<TabId>,
}

impl std::ops::Deref for Call<'_> {
    type Target = SharedHubState;
    fn deref(&self) -> &Self::Target {
        self.state
    }
}

impl Call<'_> {
    fn current(&self, gate: &Gate) -> bool {
        let Some(stamp) = self.stamp else {
            return true;
        };
        match self.target.get() {
            Some(tab) => gate.accepts(stamp, *tab),
            // Inventory and discovery replies can contain multiple tabs.
            None => gate.phase == Phase::Ready && gate.stamp == stamp,
        }
    }

    pub(super) fn ensure_current(&self) -> Result<(), String> {
        if self
            .agent
            .as_ref()
            .is_some_and(|gate| !self.current(&gate.borrow()))
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    pub(super) async fn send(&self, command: McpCommand) -> Result<(), String> {
        const OFFLINE: &str = "Browser UI is no longer running";
        let Some(stamp) = self.stamp else {
            return self.cmd_tx.send(command).map_err(|_| OFFLINE.into());
        };
        let Some(tab) = command.embedded_target() else {
            return Err("This command is unavailable to embedded agents.".into());
        };
        if !matches!(command, McpCommand::Describe { .. }) {
            self.target.set(tab).map_err(|_| "Command already routed")?;
        }
        // The scheduler can park the turn while arguments are validated.
        // Hold the read guard through the nonblocking enqueue so it cannot
        // release this slot between the final check and dispatch.
        let mut state = self.agent.as_ref().unwrap().subscribe();
        let gate = state
            .wait_for(|g| !g.parked() || !self.current(g))
            .await
            .map_err(|_| OFFLINE)?;
        if !self.current(&gate) {
            return Err(CHANGED.into());
        }
        self.cmd_tx
            .send(McpCommand::Agent {
                stamp,
                command: Box::new(command),
            })
            .map_err(|_| OFFLINE.into())
    }
}

const CHANGED: &str = "Working page changed. Refresh browser_get_page_info before retrying.";

pub(super) async fn execute(
    state: &SharedHubState,
    name: &str,
    args: Value,
) -> Result<ToolOutput, String> {
    let mut call = Call {
        state,
        stamp: None,
        target: OnceLock::new(),
    };
    let Some(sender) = &state.agent else {
        return route_tool(&call, name, args).await;
    };
    let mut rx = sender.subscribe();
    let arrival = rx.borrow().stamp;
    {
        let gate = rx
            .wait_for(|g| !g.blocked())
            .await
            .map_err(|_| "Browser task stopped")?;
        if gate.phase != Phase::Ready {
            return Err("No active browser task on this connection.".into());
        }
        // A request sent while parked must not silently run on a different
        // document after authorization or attachment changes.
        if gate.stamp.revision != arrival.revision {
            return Err(CHANGED.into());
        }
        call.stamp = Some(arrival);
    }
    if name == "browser_get_page_info" {
        let id = args
            .get("tabId")
            .and_then(Value::as_u64)
            .map(TabId)
            .unwrap_or_else(|| {
                state
                    .snapshot
                    .read()
                    .expect("snapshot lock poisoned")
                    .active_tab
            });
        let _ = call.target.set(id);
    }
    let navigating = name == "browser_navigate";
    let outcome = tokio::select! {
        biased;
        result = route_tool(&call,name,args) => Some(result),
        // Parking changes neither the document nor the approval deadline.
        // Navigation can advance its own revision, but never outlive a turn.
        _ = rx.wait_for(|g| g.phase == Phase::Closed || (!navigating && !call.current(g))) => None,
    };
    if outcome.is_none() {
        let _ = state.cmd_tx.send(McpCommand::PruneAbandonedApprovals);
    }
    // Even an error or timeout can make a provider start its next request.
    // Only hand control back after both authorization and capacity return.
    let current = rx
        .wait_for(|g| !g.blocked())
        .await
        .map_err(|_| "Browser task stopped")?;
    if current.phase != Phase::Ready {
        return Err("Browser task stopped.".into());
    }
    if (navigating || call.current(&current))
        && let Some(result) = outcome
    {
        return result;
    }
    Err(CHANGED.into())
}
