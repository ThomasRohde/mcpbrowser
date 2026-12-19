//! The only place that allocates permits. No yield between choosing an owner,
//! reserving its slot, and unblocking the private connection.
use super::*;

impl BrowserApp {
    pub(super) fn has_page_confirmation(&self, owner: TabId) -> bool {
        self.page_confirmation(owner).is_some()
    }

    pub(super) fn page_confirmation(&self, owner: TabId) -> Option<TabId> {
        let task = self.agents.sessions.get(&owner)?.task.as_ref()?;
        self.tabs
            .iter()
            .find(|t| {
                t.pending_hitl.is_some()
                    && t.in_flight_call_id
                        .as_ref()
                        .is_some_and(|id| task.calls.contains(id))
            })
            .map(|t| t.id)
    }

    pub(super) fn request_attention(&mut self, _owner: TabId) {
        // An approval is signalled in chrome. Opening the panel here would
        // dismiss settings or a Canvas companion and interrupt typing.
        let notify = self.settings.parallel_agents.notify_attention;
        self.notify_agent_attention(notify, notify);
    }

    pub(super) fn drive_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shutdown {
            return;
        }
        let limit = self.settings.parallel_agents.limit();
        let mut active = self.agents.active();
        active.sort_by_key(|id| self.agents[*id].changed);
        for id in active {
            self.agents[id].permissions.retain(|p| !p.reply.is_closed());
            let paused = self.agents[id]
                .task
                .as_ref()
                .is_some_and(|t| t.paused.is_some());
            let blocked = paused || self.needs_answer(id) || self.has_page_confirmation(id);
            if blocked {
                self.hold_agent(id);
            } else if !self.agents.scheduler.executing(id) {
                self.agents.scheduler.enqueue(id);
            } else if self.agents[id]
                .channel
                .as_ref()
                .is_some_and(|ch| ch.is_parked())
            {
                // A waiting provider at the parked-process cap kept its permit.
                self.run_with_permit(id, window, cx);
            }
        }
        while let Some(owner) = self.agents.scheduler.acquire(limit) {
            if !self
                .agents
                .sessions
                .get(&owner)
                .is_some_and(AgentSession::busy)
            {
                self.agents.scheduler.remove(owner);
                continue;
            }
            self.run_with_permit(owner, window, cx);
            cx.notify();
        }
        self.sync_activity_clock(cx);
    }

    fn hold_agent(&mut self, id: TabId) {
        self.agents.scheduler.unqueue(id);
        self.agents.scheduler.park(id);
        if let Some(ch) = &self.agents[id].channel {
            ch.set_parked(true);
        }
    }

    fn run_with_permit(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        debug_assert!(self.agents.scheduler.executing(id));
        if let Some(ch) = &self.agents[id].channel {
            ch.set_parked(false);
        }
        self.apply_answers(id, window, cx);
        loop {
            if self.needs_answer(id)
                || self.has_page_confirmation(id)
                || self.agents[id]
                    .task
                    .as_ref()
                    .is_some_and(|t| t.paused.is_some())
            {
                self.hold_agent(id);
                return;
            }
            let Some(cmd) = self.agents[id]
                .task
                .as_mut()
                .and_then(|t| t.deferred.pop_front())
            else {
                break;
            };
            self.handle_mcp_command(cmd, window, cx);
        }
        if let Err(message) = self.start_permitted(id, window, cx) {
            self.fail_agent(id, message, window, cx);
        }
    }

    fn apply_answers(&mut self, owner: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.agents[owner];
        for p in s.permissions.extract_if(.., |p| p.answer.is_some()) {
            let _ = p.reply.send(p.answer == Some(true));
        }
        let requests: Vec<_> = self
            .pending_approvals
            .iter()
            .filter_map(|r| {
                let (approve, remember) = r.decision?;
                (self.agents.owner(r.turn?) == Some(owner))
                    .then(|| (r.call_id.clone(), approve, remember))
            })
            .collect();
        for (key, approve, remember) in requests {
            self.apply_approval(&key, approve, remember, window, cx);
        }
    }

    pub(super) fn resolve_approval(
        &mut self,
        key: &str,
        approve: bool,
        remember: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = self
            .pending_approvals
            .iter_mut()
            .find(|r| r.call_id == key && r.decision.is_none())
        else {
            return;
        };
        if let Some(stamp) = request.turn {
            if self.agents.owner(stamp) != Some(self.active_tab_id) {
                return;
            }
            request.decision = Some((approve, remember));
        } else if request.tab_id == self.active_tab_id
            || (request.tab_id == TabId(0)
                && tab_is_inprivate(&self.tabs, self.active_tab_id) == Some(false))
        {
            self.apply_approval(key, approve, remember, window, cx);
        }
        self.drive_agents(window, cx);
        self.sync_taskbar_attention(false);
        cx.notify();
    }

    pub(super) fn answer_agent_permission(
        &mut self,
        key: Uuid,
        allow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(request) = self.agents[self.active_tab_id]
            .permissions
            .iter_mut()
            .find(|p| p.id == key && p.answer.is_none())
        {
            request.answer = Some(allow);
            self.drive_agents(window, cx);
            self.sync_taskbar_attention(false);
            cx.notify();
        }
    }

    pub(super) fn finish_turn(&mut self, id: TabId, state: Activity, cx: &mut Context<Self>) {
        let background = id != self.active_tab_id
            || self
                .webview_host
                .as_ref()
                .is_some_and(|h| !h.is_window_foreground());
        let announce = background && matches!(state, Activity::Completed | Activity::Failed);
        self.canvas.end_task(id, state.label());
        self.release_task(id, cx);
        let s = &mut self.agents[id];
        s.mark(state);
        if matches!(state, Activity::Failed | Activity::Cancelled) {
            // A queued or incomplete message is never implicit context for
            // another send. Keep the transcript and any newer draft visible.
            s.history_start = s.entries.len();
        }
        s.unread = announce;
        s.status = match state {
            Activity::Completed => s
                .connected
                .as_ref()
                .map(|n| format!("Connected · {n}"))
                .unwrap_or_else(|| state.label().into()),
            _ => state.label().into(),
        };
        s.remeasure_last(cx);
        if announce && self.settings.parallel_agents.notify_completion {
            self.notify_agent_attention(true, true);
        } else {
            self.sync_taskbar_attention(false);
        }
        self.schedule_idle(id, cx);
    }

    pub(super) fn schedule_idle(&mut self, id: TabId, cx: &mut Context<Self>) {
        let session = &mut self.agents[id];
        session.idle_timer = None;
        if session.busy() || session.handle.is_none() {
            return;
        }
        let connection = session.connection;
        let timeout = self.settings.parallel_agents.idle_timeout();
        session.idle_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(timeout).await;
            let _ = this.update(cx, |app, cx| {
                if let Some(s) = app.agents.sessions.get_mut(&id)
                    && s.connection == connection
                    && !s.busy()
                {
                    s.disconnect();
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn trim_idle_connections(&mut self, except: TabId) {
        let mut idle: Vec<_> = self
            .agents
            .sessions
            .iter()
            .filter_map(|(&id, s)| {
                (id != except && !s.busy() && s.handle.is_some() && s.connected.is_some())
                    .then_some((s.changed, id))
            })
            .collect();
        idle.sort_by_key(|(when, _)| *when);
        let excess = (idle.len() + 1).saturating_sub(self.settings.parallel_agents.limit());
        for (_, id) in idle.into_iter().take(excess) {
            self.agents[id].disconnect();
        }
    }

    pub(super) fn teardown_agent_session(&mut self, id: TabId, cx: &mut Context<Self>) {
        if self.agents[id].busy() {
            if let Some(handle) = &self.agents[id].handle {
                handle.cancel_turn();
            }
            self.agents[id].disconnect_provider();
            self.finish_turn(id, Activity::Cancelled, cx);
        }
        let s = &mut self.agents[id];
        s.disconnect();
        s.unread = false;
        self.sync_taskbar_attention(false);
    }

    fn cancel_agent(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.agents.sessions.get(&id) else {
            return;
        };
        if !s.busy() && (s.handle.is_none() || s.connected.is_some()) {
            return;
        }
        let unsent = self.recover_unsent(id, window, cx);
        self.teardown_agent_session(id, cx);
        self.agents[id].mark(Activity::Cancelled);
        self.push_chat_entry(
            id,
            ChatEntry::Notice {
                text: if unsent {
                    "Cancelled before sending."
                } else {
                    "Stopped by you."
                }
                .into(),
                is_error: false,
            },
            cx,
        );
        cx.notify();
    }

    pub(super) fn stop_agent_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_agent(self.active_tab_id, window, cx);
    }

    pub(super) fn stop_agent(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_agent(id, window, cx);
        self.drive_agents(window, cx);
    }

    pub(super) fn stop_all_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Do not refill freed slots until the entire cancellation batch ends.
        let ids: Vec<_> = self.agents.sessions.keys().copied().collect();
        for id in ids {
            self.cancel_agent(id, window, cx);
        }
        self.drive_agents(window, cx);
    }

    pub(super) fn close_agent_tab(
        &mut self,
        id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.cancel_agent(id, window, cx);
        let history = self.archive_chat(id, cx);
        self.agents.sessions.remove(&id);
        self.agents
            .picker_requests
            .retain(|_, (owner, ..)| *owner != id);
        self.agents.scheduler.remove(id);
        for s in self.agents.sessions.values_mut() {
            s.attached.retain(|&t| t != id);
            if let Some(task) = &mut s.task {
                task.targets.attached.retain(|a| a.id != id);
                if let Some(ch) = &mut s.channel {
                    ch.invalidate_tab(id);
                }
            }
        }
        self.schedule_chat_save(cx);
        history
    }
}
