//! An agent belongs to one tab for the lifetime of that tab. Selection only
//! determines which panel to render. Provider events never use view selection.
use super::*;
use overview::{Activity, AgentRow};
use scheduler::Scheduler;
use std::time::{Duration, Instant};
use transcript::{SavedConversation, Usage};

#[derive(Default)]
pub(super) struct AgentSessions {
    pub sessions: HashMap<TabId, AgentSession>,
    pub scheduler: Scheduler,
    pub picker_requests: HashMap<AgentKind, (TabId, Uuid, String, String)>,
}

impl std::ops::Index<TabId> for AgentSessions {
    type Output = AgentSession;
    fn index(&self, id: TabId) -> &Self::Output {
        &self.sessions[&id]
    }
}

impl std::ops::IndexMut<TabId> for AgentSessions {
    fn index_mut(&mut self, id: TabId) -> &mut Self::Output {
        self.sessions.get_mut(&id).expect("bound agent panel")
    }
}

impl AgentSessions {
    pub fn owner(&self, stamp: mcp_hub::TurnStamp) -> Option<TabId> {
        self.sessions.iter().find_map(|(&id, s)| {
            s.channel
                .as_ref()
                .is_some_and(|ch| ch.owns(stamp))
                .then_some(id)
        })
    }

    pub fn call_owner(&self, key: &str) -> Option<TabId> {
        self.sessions.iter().find_map(|(&id, s)| {
            s.task
                .as_ref()
                .is_some_and(|t| t.calls.contains(key))
                .then_some(id)
        })
    }

    pub fn active(&self) -> Vec<TabId> {
        self.sessions
            .iter()
            .filter_map(|(&id, s)| s.busy().then_some(id))
            .collect()
    }
}

/// A connection may support multiple consecutive turns. CLI and API prompts
/// have separate receivers, ACP is reconnected with a fresh server each turn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Stream {
    pub owner: TabId,
    pub connection: Uuid,
    pub turn: Option<Uuid>,
}

impl Stream {
    pub fn matches(self, connection: Uuid, turn: Option<Uuid>) -> bool {
        self.connection == connection && (self.turn.is_none() || self.turn == turn)
    }
}

pub(super) struct Permission {
    pub id: Uuid,
    pub title: String,
    pub reply: oneshot::Sender<bool>,
    pub answer: Option<bool>,
}

pub(super) struct AgentSession {
    pub kind: AgentKind,
    pub handle: Option<AgentSessionHandle>,
    pub connection: Uuid,
    pub status: String,
    pub connected: Option<String>,
    pub selectors: Vec<SessionSelector>,
    pub remember_pickers: bool,
    pub fresh_provider: bool,
    pub provider_generation: Option<Uuid>,
    pub direct_config: Option<agent_host::DirectApiConfig>,
    pub direct_model: Entity<InputState>,
    pub custom_config: Option<agent_host::CustomAgentProfile>,
    pub permissions: Vec<Permission>,
    pub task: Option<AgentTask>,
    pub channel: Option<mcp_hub::AgentChannel>,
    pub pending: Option<QueuedPrompt>,
    pub last_prompt: Option<String>,
    pub last_targets: Option<PromptTargets>,
    pub attached: Vec<TabId>,
    pub entries: Vec<ChatEntry>,
    pub history_start: usize,
    pub context_scope: Option<String>,
    pub expanded: HashSet<usize>,
    pub copied: Option<usize>,
    pub composer: Entity<TextareaState>,
    pub scroller: Entity<MessageScrollerState>,
    _subscriptions: Vec<Subscription>,
    pub state: Activity,
    pub unread: bool,
    pub dismissed: bool,
    pub started: Option<Instant>,
    pub elapsed: Duration,
    pub changed: Instant,
    pub last_active: i64,
    pub usage: Usage,
    pub idle_timer: Option<Task<()>>,
    pub stream_update: Option<Task<()>>,
}

impl AgentSession {
    pub fn new(
        owner: TabId,
        settings: &AppSettings,
        saved: Option<SavedConversation>,
        window: &mut Window,
        cx: &mut Context<BrowserApp>,
    ) -> Self {
        let mut saved = saved.unwrap_or_else(|| {
            let mut s = SavedConversation::empty(settings);
            if s.agent == AgentKind::CustomAcp {
                s.provider_generation = Some(settings.custom_generation);
            }
            s
        });
        let state = saved.restore_state();
        let kind = saved.agent;
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .submit_on_enter(true)
                .placeholder("Ask the agent…")
                .default_value(saved.draft)
        });
        let prompt_sub =
            cx.subscribe_in(&composer, window, move |app, input, event, window, cx| {
                if !app
                    .agents
                    .sessions
                    .get(&owner)
                    .is_some_and(|s| &s.composer == input)
                {
                    return;
                }
                match event {
                    InputEvent::PressEnter { shift: false, .. }
                        if owner == app.active_tab_id
                            && !app.settings_sheet_open
                            && !app.overview.is_open() =>
                    {
                        app.send_agent_prompt(None, window, cx)
                    }
                    InputEvent::Change => app.schedule_chat_save(cx),
                    _ => {}
                }
            });
        let direct_model = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("e.g. claude-sonnet-5-5, qwen3:8b")
                .default_value(
                    saved
                        .direct_model
                        .unwrap_or_else(|| settings.direct_api.model.clone()),
                )
        });
        let model_sub = cx.subscribe(&direct_model, |app, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                app.schedule_chat_save(cx);
            }
        });
        let scroller = cx.new(|cx| MessageScrollerState::new(saved.entries.len(), cx));
        if let Some((item_ix, offset)) = saved.scroll.filter(|(i, _)| *i < saved.entries.len()) {
            scroller.update(cx, |s, cx| {
                s.scroll_to_offset(
                    ListOffset {
                        item_ix,
                        offset_in_item: px(offset.max(0.)),
                    },
                    cx,
                );
            });
        }
        let picker_data = if kind == AgentKind::CustomAcp
            && saved.provider_generation != Some(settings.custom_generation)
        {
            None
        } else {
            saved.pickers
        };
        let selectors = picker_data
            .map(|p| p.selectors())
            .unwrap_or_else(|| settings.selectors_for(kind));
        Self {
            kind,
            handle: None,
            connection: Uuid::new_v4(),
            status: "Offline".into(),
            connected: None,
            selectors,
            remember_pickers: true,
            direct_config: None,
            direct_model,
            custom_config: None,
            fresh_provider: true,
            provider_generation: saved.provider_generation,
            permissions: Vec::new(),
            task: None,
            channel: None,
            pending: None,
            last_prompt: saved.last_prompt,
            last_targets: None,
            attached: Vec::new(),
            history_start: saved.history_start.min(saved.entries.len()),
            entries: saved.entries,
            context_scope: saved.context_scope,
            expanded: saved.expanded,
            copied: None,
            composer,
            scroller,
            _subscriptions: vec![prompt_sub, model_sub],
            state,
            unread: saved.unread,
            dismissed: saved.dismissed,
            started: None,
            elapsed: Duration::from_secs(saved.seconds),
            changed: Instant::now(),
            last_active: saved.last_active,
            usage: saved.usage,
            idle_timer: None,
            stream_update: None,
        }
    }

    pub fn busy(&self) -> bool {
        self.task.is_some()
    }

    pub fn accepts(&self, stream: Stream) -> bool {
        stream.matches(self.connection, self.task.as_ref().map(|t| t.turn))
    }

    pub fn elapsed(&self) -> Duration {
        self.started.map(|t| t.elapsed()).unwrap_or(self.elapsed)
    }

    pub fn mark(&mut self, state: Activity) {
        self.changed = Instant::now();
        self.last_active = chrono::Utc::now().timestamp_millis();
        self.state = state;
    }

    pub fn disconnect(&mut self) {
        self.disconnect_provider();
        self.channel = None;
    }

    pub fn disconnect_provider(&mut self) {
        self.idle_timer = None;
        self.connection = Uuid::new_v4();
        if let Some(handle) = self.handle.take() {
            handle.shutdown();
        }
        self.connected = None;
        self.custom_config = None;
        self.direct_config = None;
        self.status = "Offline".into();
        self.fresh_provider = true;
        self.selectors = if self.remember_pickers {
            AgentPreferences::from_selectors(&self.selectors).selectors()
        } else {
            Vec::new()
        };
    }
}

impl Drop for AgentSession {
    fn drop(&mut self) {
        if let Some(handle) = &self.handle {
            handle.shutdown();
        }
    }
}

impl BrowserApp {
    pub(super) fn agent(&self) -> &AgentSession {
        &self.agents[self.active_tab_id]
    }

    pub(super) fn bind_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.active_tab_id;
        let unread = self.agents.sessions.get(&id).is_some_and(|s| s.unread);
        self.agents
            .sessions
            .entry(id)
            .or_insert_with(|| AgentSession::new(id, &self.settings, None, window, cx))
            .unread = false;
        if unread {
            self.schedule_chat_save(cx);
        }
        self.agent().remeasure_last(cx);
        self.sync_taskbar_attention(false);
    }

    pub(super) fn pending_for(&self, id: TabId) -> impl Iterator<Item = &PendingApproval> {
        self.pending_approvals.iter().filter(move |r| {
            r.decision.is_none()
                && !r.action.is_abandoned()
                && match r.turn {
                    Some(stamp) => self.agents.owner(stamp) == Some(id),
                    None => {
                        r.tab_id == id
                            || (r.tab_id == TabId(0)
                                && id == self.active_tab_id
                                && tab_is_inprivate(&self.tabs, id) == Some(false))
                    }
                }
        })
    }

    // External tools have no embedded turn or scheduler permit. Signal them
    // separately so Stop All cannot appear to cancel an external client.
    pub(super) fn external_review(&self) -> Option<TabId> {
        self.pending_approvals.iter().find_map(|r| {
            if r.turn.is_some() || r.decision.is_some() || r.action.is_abandoned() {
                return None;
            }
            if r.tab_id == TabId(0) {
                self.active_tab()
                    .filter(|t| !t.is_inprivate)
                    .or_else(|| self.tabs.iter().find(|t| !t.is_inprivate))
                    .map(|t| t.id)
            } else {
                (tab_is_inprivate(&self.tabs, r.tab_id) == Some(false)).then_some(r.tab_id)
            }
        })
    }

    pub(super) fn needs_answer(&self, id: TabId) -> bool {
        let s = &self.agents[id];
        s.permissions
            .iter()
            .any(|p| p.answer.is_none() && !p.reply.is_closed())
            || self
                .pending_for(id)
                .any(|p| p.turn.is_some() && !p.action.is_abandoned())
    }

    pub(super) fn session_state(&self, id: TabId) -> Activity {
        let s = &self.agents[id];
        if s.task.as_ref().is_some_and(|t| t.paused.is_some()) {
            Activity::Paused
        } else if self.needs_answer(id) || self.has_page_confirmation(id) {
            Activity::Approval
        } else if self.agents.scheduler.queued(id) {
            Activity::Queued
        } else if s.handle.is_some() && s.connected.is_none() {
            Activity::Connecting
        } else {
            s.state
        }
    }

    pub(super) fn agent_activity(&self, id: TabId) -> Option<Activity> {
        let s = self.agents.sessions.get(&id)?;
        if id != self.active_tab_id && !s.busy() && tab_is_inprivate(&self.tabs, id) == Some(true) {
            return None;
        }
        let state = self.session_state(id);
        match state {
            Activity::Idle | Activity::Cancelled => None,
            Activity::Completed if !s.unread => None,
            _ if s.dismissed && !s.busy() => None,
            _ => Some(state),
        }
    }

    pub(super) fn agent_rows(&self) -> Vec<AgentRow> {
        let mut rows: Vec<_> = self
            .agents
            .sessions
            .iter()
            .filter_map(|(&id, s)| {
                if s.dismissed
                    || (s.state == Activity::Idle && s.handle.is_none() && s.entries.is_empty())
                {
                    return None;
                }
                let private = tab_is_inprivate(&self.tabs, id) != Some(false);
                if private && id != self.active_tab_id && !s.busy() {
                    return None;
                }
                let summary = if private {
                    "Private conversation".to_owned()
                } else {
                    s.last_prompt
                        .as_deref()
                        .map(|p| p.split_whitespace().take(32).collect::<Vec<_>>().join(" "))
                        .unwrap_or_else(|| s.status.clone())
                };
                let state = self.session_state(id);
                Some(AgentRow {
                    id,
                    state,
                    provider: s.kind.short_label().into(),
                    summary,
                    elapsed: s.elapsed(),
                    unread: s.unread,
                    retryable: s.last_prompt.is_some()
                        && matches!(
                            state,
                            Activity::Failed | Activity::Cancelled | Activity::Interrupted
                        ),
                })
            })
            .collect();
        rows.sort_by_key(|row| {
            let priority = match row.state {
                Activity::Approval | Activity::Paused => 0,
                Activity::Working | Activity::Connecting => 1,
                Activity::Queued => 2,
                _ => 3,
            };
            let position = self.agents.scheduler.position(row.id).unwrap_or(usize::MAX);
            (
                priority,
                position,
                std::cmp::Reverse(self.agents[row.id].last_active),
                row.id.0,
            )
        });
        rows
    }

    pub(super) fn visit_agent(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agents.sessions.contains_key(&id) {
            return;
        }
        if let Some(page) = self.page_confirmation(id) {
            self.switch_tab(page, window, cx);
            self.show_drawer(DrawerTab::Tools);
            cx.notify();
            return;
        }
        self.switch_tab(id, window, cx);
        self.agents[id].unread = false;
        self.show_agent_panel();
        self.sync_taskbar_attention(false);
        self.schedule_chat_save(cx);
        cx.notify();
    }

    pub(super) fn dismiss_agent(&mut self, id: TabId, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = self.agents.sessions.get_mut(&id).filter(|s| !s.busy()) {
            s.dismissed = true;
            s.unread = false;
            self.sync_taskbar_attention(false);
            self.schedule_chat_save(cx);
            cx.notify();
        }
    }

    pub(super) fn retry_agent(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.agents.sessions.get(&id).filter(|s| !s.busy()) else {
            return;
        };
        let Some(prompt) = s.last_prompt.clone() else {
            return;
        };
        let targets = s.last_targets.clone();
        self.visit_agent(id, window, cx);
        self.retry_prompt(prompt, targets, window, cx);
    }
}

pub(super) fn match_running_card(entries: &[ChatEntry], name: &str) -> Option<usize> {
    let mut candidates = entries
        .iter()
        .enumerate()
        .rev()
        .take_while(|(_, e)| !matches!(e, ChatEntry::User { .. }))
        .filter_map(|(i, e)| match e {
            ChatEntry::ToolCall {
                raw_tool_name,
                status,
                result: None,
                bridge_call_id: None,
                ..
            } if status == "Running" && raw_tool_name == name => Some(i),
            _ => None,
        });
    let first = candidates.next()?;
    candidates.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn cards_use_exact_qualified_names_in_the_current_turn_only() {
        let card = |id, name: &str| ChatEntry::ToolCall {
            id,
            tool_call_id: "1".into(),
            bridge_call_id: None,
            title: name.into(),
            raw_tool_name: name.into(),
            status: "Running".into(),
            arguments: None,
            result: None,
            duration_ms: None,
            ok: None,
        };
        let mut entries = vec![
            card(1, "lookup"),
            ChatEntry::User {
                id: 2,
                text: "question".into(),
            },
            card(3, "tab2__lookup"),
            card(4, "tab3__lookup"),
        ];
        assert_eq!(match_running_card(&entries, "tab2__lookup"), Some(2));
        assert_eq!(match_running_card(&entries, "tab3__lookup"), Some(3));
        assert_eq!(match_running_card(&entries, "lookup"), None);
        entries.push(card(5, "tab3__lookup"));
        assert_eq!(match_running_card(&entries, "tab3__lookup"), None);
    }

    #[::core::prelude::v1::test]
    fn old_streams_cannot_reenter_after_a_turn_or_connection_change() {
        let a = Stream {
            owner: TabId(9),
            connection: Uuid::new_v4(),
            turn: Some(Uuid::new_v4()),
        };
        assert!(a.matches(a.connection, a.turn));
        assert!(!a.matches(a.connection, None));
        assert!(!a.matches(a.connection, Some(Uuid::new_v4())));
        assert!(!a.matches(Uuid::new_v4(), a.turn));
    }
}
