//! A capability for a single embedded turn. A provider never receives the
//! public browser endpoint, and an expired endpoint is never rebound.
use super::*;
use tokio::io::AsyncReadExt;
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

#[derive(Clone, Copy)]
pub(super) struct Gate {
    stamp: TurnStamp,
    phase: Phase,
}

pub struct AgentChannel {
    hub: McpHubHandle,
    changed: std::collections::HashMap<TabId, u64>,
    listeners: Vec<tokio::task::JoinHandle<()>>,
}

impl AgentChannel {
    pub fn hub(&self) -> McpHubHandle {
        self.hub.clone()
    }

    fn gate(&self) -> &watch::Sender<Gate> {
        self.hub.shared.agent.as_ref().unwrap()
    }

    /// Secondary tabs have independent document lifetimes. Browsing one must
    /// not invalidate work on the primary, even under All Tabs.
    pub fn invalidate_tab(&mut self, tab: TabId) {
        self.gate().send_if_modified(|g| {
            g.stamp.sequence += 1;
            false
        });
        let sequence = self.gate().borrow().stamp.sequence;
        self.changed.insert(tab, sequence);
    }

    pub fn accepts(&self, stamp: TurnStamp, tab: TabId) -> bool {
        let gate = self.gate().borrow();
        gate.phase == Phase::Ready
            && gate.stamp.id == stamp.id
            && gate.stamp.revision == stamp.revision
            && self
                .changed
                .get(&tab)
                .is_none_or(|floor| stamp.sequence >= *floor)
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
            g.phase = Phase::Paused;
        });
        self.hub.update_snapshot(BrowserSnapshot::default());
    }
}

impl Drop for AgentChannel {
    fn drop(&mut self) {
        self.gate().send_modify(|g| g.phase = Phase::Closed);
        self.hub.update_snapshot(BrowserSnapshot::default());
        for task in &self.listeners {
            task.abort();
        }
    }
}

fn bind() -> std::io::Result<TcpListener> {
    let socket = std::net::TcpListener::bind("127.0.0.1:0")?;
    socket.set_nonblocking(true)?;
    TcpListener::from_std(socket)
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
                })
                .0,
            ),
        });
        let router = mcp_router(shared.clone(), &route);
        let web = tokio::spawn(async move {
            if let Err(error) = axum::serve(http, router).await {
                tracing::warn!(%error, "Embedded MCP listener stopped");
            }
        });
        let bridge_state = shared.clone();
        let bridge = tokio::spawn(async move {
            while let Ok((mut stream, _)) = tcp.accept().await {
                let shared = bridge_state.clone();
                let token = token.clone();
                tokio::spawn(async move {
                    let mut key = [0; 32];
                    if !matches!(
                        tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut key))
                            .await,
                        Ok(Ok(_))
                    ) || !constant_time_eq(&key, token.as_bytes())
                    {
                        return;
                    }
                    let mut state = shared.agent.as_ref().unwrap().subscribe();
                    let handler = McpHubHandler { shared };
                    tokio::select! {
                        _ = state.wait_for(|gate| gate.phase == Phase::Closed) => {},
                        _ = async { if let Ok(server) = handler.serve(stream).await { let _ = server.waiting().await; } } => {}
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
            changed: Default::default(),
            listeners: vec![web, bridge],
        })
    }
}

/// Keep the revision captured *before* resolving a descriptor all the way
/// to the UI queue. A navigation may happen between lookup and dispatch.
pub(super) struct Call<'a> {
    state: &'a SharedHubState,
    stamp: Option<TurnStamp>,
}

impl std::ops::Deref for Call<'_> {
    type Target = SharedHubState;
    fn deref(&self) -> &Self::Target {
        self.state
    }
}

impl Call<'_> {
    pub(super) fn send(
        &self,
        command: McpCommand,
    ) -> Result<(), mpsc::error::SendError<McpCommand>> {
        self.cmd_tx.send(match self.stamp {
            Some(stamp) => McpCommand::Agent {
                stamp,
                command: Box::new(command),
            },
            None => command,
        })
    }
}

pub(super) async fn execute(
    state: &SharedHubState,
    name: &str,
    args: Value,
) -> Result<ToolOutput, String> {
    let Some(sender) = &state.agent else {
        return route_tool(&Call { state, stamp: None }, name, args).await;
    };
    let mut rx = sender.subscribe();
    let gate = loop {
        let gate = *rx.borrow_and_update();
        match gate.phase {
            Phase::Ready => break gate,
            Phase::Idle | Phase::Closed => {
                return Err("No active browser task on this connection.".into());
            }
            Phase::Paused => rx.changed().await.map_err(|_| "Browser task stopped")?,
        }
    };
    let call = Call {
        state,
        stamp: Some(gate.stamp),
    };
    let outcome = tokio::select! {
        biased;
        result = route_tool(&call,name,args) => Some(result),
        // Navigate itself advances the revision. Its UI response is
        // immediate (no approval) and must survive its own invalidation.
        _ = rx.changed(), if name != "browser_navigate" => None,
    };
    if outcome.is_none() {
        let _ = state.cmd_tx.send(McpCommand::PruneAbandonedApprovals);
    }
    // A browser_navigate response and a navigation event can arrive in either
    // order. Wait for a live, authorized document before handing control back.
    let current = *rx
        .wait_for(|g| g.phase != Phase::Paused)
        .await
        .map_err(|_| "Browser task stopped")?;
    if current.phase != Phase::Ready {
        return Err("Browser task stopped.".into());
    }
    if current.stamp.revision == gate.stamp.revision || name == "browser_navigate" {
        if let Some(result) = outcome {
            return result;
        }
    }
    Err("Working page changed. Refresh browser_get_page_info before retrying.".into())
}
