//! Provider lifecycle and event routing. Every receiver is installed with an
//! immutable owner and connection ID. Reusable providers also get a new event
//! channel for each prompt. ACP has exactly one turn per private server.
use super::*;
use sessions::{Permission, Stream};
use std::time::{Duration, Instant};

impl BrowserApp {
    pub(super) fn push_chat_entry(
        &mut self,
        owner: TabId,
        entry: ChatEntry,
        cx: &mut Context<Self>,
    ) {
        let session = &mut self.agents[owner];
        session.entries.push(entry);
        session.scroller.update(cx, |scroller, cx| {
            scroller.append(1, cx);
        });
        self.schedule_chat_save(cx);
    }

    fn remember_agent_selectors(&mut self, owner: TabId, explicit: bool, cx: &mut Context<Self>) {
        if tab_is_inprivate(&self.tabs, owner) != Some(false) {
            return;
        }
        let s = &self.agents[owner];
        let confirmed = self.agents.picker_requests.get(&s.kind).is_some_and(
            |(id, connection, config, choice)| {
                *id == owner
                    && *connection == s.connection
                    && s.selectors
                        .iter()
                        .any(|option| &option.config_id == config && &option.current_id == choice)
            },
        );
        if explicit || confirmed {
            let kind = s.kind;
            self.agents.picker_requests.remove(&kind);
        }
        let s = &self.agents[owner];
        let first_catalog = self.settings.selectors_for(s.kind).is_empty()
            && !self.agents.picker_requests.contains_key(&s.kind);
        if s.remember_pickers
            && (explicit || confirmed || first_catalog)
            && self.settings.remember_selectors_for(s.kind, &s.selectors)
        {
            self.save_settings();
        }
        self.schedule_chat_save(cx);
    }

    pub(super) fn apply_agent_selector(
        &mut self,
        is_mode: bool,
        config_id: String,
        choice_id: String,
        choice_name: String,
        cx: &mut Context<Self>,
    ) {
        let owner = self.active_tab_id;
        let s = &mut self.agents[owner];
        if s.busy() {
            self.set_status_toast("Wait for the current turn to finish", false, cx);
            return;
        }
        let Some(selector) = s.selectors.iter_mut().find(|selector| {
            selector.is_mode == is_mode
                && selector.config_id == config_id
                && selector.choices.iter().any(|choice| choice.id == choice_id)
        }) else {
            return;
        };
        if let Some(handle) = &s.handle {
            if s.connected.is_none() {
                self.set_status_toast("Wait for the agent to connect", false, cx);
                return;
            }
            let request =
                (!is_mode && tab_is_inprivate(&self.tabs, owner) == Some(false)).then(|| {
                    (
                        s.kind,
                        (owner, s.connection, config_id.clone(), choice_id.clone()),
                    )
                });
            if is_mode {
                handle.set_mode(choice_id);
            } else {
                handle.set_config_option(config_id, choice_id);
            }
            if let Some((kind, choice)) = request {
                self.agents.picker_requests.insert(kind, choice);
            }
            self.set_status_toast(format!("Requesting {choice_name}"), false, cx);
        } else {
            selector.current_id = choice_id;
            self.remember_agent_selectors(owner, true, cx);
            cx.notify();
        }
    }

    pub(super) fn select_agent(
        &mut self,
        kind: AgentKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = self.active_tab_id;
        if self.agent().kind == kind {
            return;
        }
        let had_messages = !self.agent().entries.is_empty();
        self.teardown_agent_session(owner, cx);
        if had_messages {
            self.archive_chat(owner, cx);
        }
        let s = &mut self.agents[owner];
        s.kind = kind;
        s.remember_pickers = true;
        s.selectors = self.settings.selectors_for(kind);
        s.context_scope = None;
        s.provider_generation =
            (kind == AgentKind::CustomAcp).then_some(self.settings.custom_generation);
        s.history_start = 0;
        s.entries.clear();
        s.expanded.clear();
        s.copied = None;
        s.last_prompt = None;
        s.last_targets = None;
        s.usage = Default::default();
        s.attached.clear();
        s.scroller.update(cx, |state, cx| state.reset(0, cx));
        s.mark(Activity::Idle);
        s.dismissed = false;
        self.schedule_chat_save(cx);
        self.drive_agents(window, cx);
        let suffix = if had_messages && self.active_tab().is_some_and(|t| !t.is_inprivate) {
            " · previous chat saved to History"
        } else {
            ""
        };
        self.set_status_toast(
            format!("Switched to {}{suffix}", kind.short_label()),
            false,
            cx,
        );
        cx.notify();
    }

    pub(super) fn connect_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = self.active_tab_id;
        if self.agent().busy() {
            return;
        }
        self.teardown_agent_session(owner, cx);
        self.agents[owner].dismissed = false;
        if let Err(message) = self.launch_agent(owner, window, cx) {
            self.fail_agent(owner, message, window, cx);
        }
        self.sync_activity_clock(cx);
        cx.notify();
    }

    pub(super) fn disconnect_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.active_tab_id;
        self.teardown_agent_session(id, cx);
        self.drive_agents(window, cx);
        cx.notify();
    }

    pub(super) fn send_agent_prompt(
        &mut self,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.submit_prompt(text, None, window, cx);
    }

    pub(super) fn submit_prompt(
        &mut self,
        text: Option<String>,
        targets: Option<PromptTargets>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = self.active_tab_id;
        if self.agent().busy() {
            return;
        }
        if targets.as_ref().is_some_and(|t| {
            !t.belongs_to(owner, self.active_tab().is_some_and(|tab| tab.is_inprivate))
        }) {
            self.set_status_toast("Check the working tab before retrying.", true, cx);
            return;
        }
        let input = self.agent().composer.clone();
        let prompt = text
            .as_deref()
            .map(str::to_owned)
            .unwrap_or_else(|| input.read(cx).value().to_string())
            .trim()
            .to_owned();
        if prompt.is_empty() {
            return;
        }
        if text.is_none() {
            input.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        }
        let kind = self.agent().kind;
        let direct = (kind == AgentKind::DirectApi).then(|| self.direct_api_from_inputs(owner, cx));
        let custom = (kind == AgentKind::CustomAcp).then(|| self.custom_profile_from_inputs(cx));
        let mut targets = targets.unwrap_or_else(|| {
            PromptTargets::capture(
                self.active_tab(),
                &self.tabs,
                &self.agent().attached,
                self.settings.tab_exposure_policy,
                |tab| self.tab_site_scope(tab),
            )
        });
        if self.active_tab().is_some_and(|t| t.is_inprivate) {
            targets =
                PromptTargets::capture(None, &[], &[], TabExposurePolicy::ActiveTabOnly, |_| {
                    String::new()
                });
        }
        let scope = targets.active.as_ref().map(|t| t.scope.clone());
        let generation = match kind {
            AgentKind::DirectApi => direct
                .as_ref()
                .filter(|d| {
                    d.base_url == self.settings.direct_api.base_url
                        && d.api_key == self.settings.direct_api.api_key
                })
                .map(|_| self.settings.direct_generation),
            AgentKind::CustomAcp => custom
                .as_ref()
                .filter(|p| self.settings.matches_custom_agent(p))
                .map(|_| self.settings.custom_generation),
            _ => None,
        };
        if generation.is_some()
            && self.agents[owner].provider_generation != generation
            && self.active_tab().is_some_and(|tab| !tab.is_inprivate)
        {
            // Persist first-use recipient revisions for single-chat profiles.
            self.save_settings();
        }
        let s = &mut self.agents[owner];
        let config_changed =
            s.handle.is_some() && (s.direct_config != direct || s.custom_config != custom);
        let scope_changed = s.context_scope.is_some()
            && (s.context_scope != scope || scope.as_ref().is_some_and(String::is_empty));
        if config_changed || scope_changed {
            s.disconnect();
        }
        let new_recipient = recipient_changed(kind, s.provider_generation, generation);
        if scope_changed || new_recipient || (s.context_scope.is_none() && !s.entries.is_empty()) {
            s.history_start = s.entries.len();
        }
        s.context_scope = scope;
        s.provider_generation = generation;
        s.idle_timer = None;
        let replay = s.fresh_provider && s.history_start < s.entries.len();
        let entry_id = self.next_chat_id;
        self.next_chat_id = self.next_chat_id.saturating_add(1);
        self.push_chat_entry(
            owner,
            ChatEntry::User {
                id: entry_id,
                text: prompt.clone(),
            },
            cx,
        );
        let task = self.capture_task(owner, replay, targets.clone());
        self.canvas.start_task(task.id(), kind);
        let s = &mut self.agents[owner];
        s.task = Some(task);
        s.last_targets = Some(targets);
        s.last_prompt = Some(prompt.clone());
        s.pending = Some(QueuedPrompt {
            text: prompt,
            entry_id,
            direct,
            custom,
            instructions: self.system_ctx_input.read(cx).value().to_string(),
        });
        s.started = Some(Instant::now());
        s.mark(Activity::Queued);
        s.status = "Queued · waiting for a slot".into();
        s.unread = false;
        s.dismissed = false;
        self.agents.scheduler.enqueue(owner);
        self.sync_taskbar_attention(false);
        self.drive_agents(window, cx);
        cx.notify();
    }

    pub(super) fn start_permitted(
        &mut self,
        owner: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let s = &self.agents[owner];
        let Some(pending) = &s.pending else {
            return Ok(());
        };
        let task = s.task.as_ref().ok_or("Task ended")?;
        if task
            .authorized
            .iter()
            .chain(&task.targets.attached)
            .any(|site| {
                !self
                    .site(site.id)
                    .is_some_and(|live| site.compatible(&live))
            })
            || s.last_targets
                .as_ref()
                .is_some_and(|initial| initial.attached.len() != task.targets.attached.len())
        {
            return Err(
                "The original page or attachment changed. Check the tabs before sending again."
                    .into(),
            );
        }
        if pending
            .direct
            .as_ref()
            .is_some_and(|d| d != &self.direct_api_from_inputs(owner, cx))
            || pending
                .custom
                .as_ref()
                .is_some_and(|c| c != &self.custom_profile_from_inputs(cx))
        {
            return Err("The provider settings changed while queued. Review and resend.".into());
        }
        if s.handle.is_none() {
            return self.launch_agent(owner, window, cx);
        }
        self.prepare_channel(owner)?;
        self.dispatch_when_ready(owner, window, cx)
    }

    fn launch_agent(
        &mut self,
        owner: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if !self.agents[owner].busy()
            && self
                .agents
                .sessions
                .values()
                .filter(|s| !s.busy() && s.handle.is_some() && s.connected.is_none())
                .count()
                >= self.settings.parallel_agents.limit()
        {
            return Err(
                "Wait for a pending connection or send your message to join the queue.".into(),
            );
        }
        self.trim_idle_connections(owner);
        self.prepare_channel(owner)?;
        let kind = self.agents[owner].kind;
        let direct = (kind == AgentKind::DirectApi).then(|| self.direct_api_from_inputs(owner, cx));
        let custom = (kind == AgentKind::CustomAcp).then(|| self.custom_profile_from_inputs(cx));
        let s = &mut self.agents[owner];
        s.connection = Uuid::new_v4();
        s.fresh_provider = true;
        s.direct_config = direct.clone();
        s.custom_config = custom.clone();
        s.remember_pickers = custom
            .as_ref()
            .is_none_or(|profile| self.settings.matches_custom_agent(profile));
        if !s.remember_pickers {
            s.selectors.clear();
        }
        let mut claude = self.settings.claude_cli.clone();
        if kind.uses_claude_cli() {
            for option in &s.selectors {
                claude.apply(&option.config_id, &option.current_id);
            }
        }
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let (handle, events) = {
            let _guard = self.runtime.enter();
            agent_host::spawn_agent_session_with_preferences(
                kind,
                s.channel.as_ref().unwrap().hub(),
                cwd,
                custom,
                direct,
                Some(claude),
                AgentPreferences::from_selectors(&s.selectors),
            )
            .map_err(|e| format!("Failed to launch {}: {e}", kind.display_name()))?
        };
        s.handle = Some(handle);
        s.connected = None;
        s.status = format!("Connecting {}…", kind.short_label());
        if s.busy() {
            s.mark(Activity::Connecting);
        }
        let stream = Stream {
            owner,
            connection: s.connection,
            turn: None,
        };
        self.watch_agent(stream, events, window, cx);
        self.schedule_idle(owner, cx);
        Ok(())
    }

    fn dispatch_when_ready(
        &mut self,
        owner: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let s = &self.agents[owner];
        if !self.agents.scheduler.executing(owner)
            || s.connected.is_none()
            || s.task.as_ref().is_none_or(|t| t.paused.is_some())
        {
            return Ok(());
        }
        let Some(pending) = s.pending.as_ref() else {
            return Ok(());
        };
        let mut payload = String::new();
        if !pending.instructions.trim().is_empty() {
            payload.push_str(&format!(
                "[Instructions: {}]\n",
                pending.instructions.trim()
            ));
        }
        if s.kind == AgentKind::OpenAiCodex {
            payload.push_str(agent_host::CODEX_BROWSER_CONTEXT);
        }
        payload.push_str(&self.task_context(owner));
        payload.push('\n');
        payload.push_str(&pending.text);
        let handle = s.handle.as_ref().ok_or("Connection ended")?;
        let hub = s.channel.as_ref().ok_or("Browser task expired")?.hub();
        if handle.fixed_endpoint() {
            handle
                .send_bound_prompt(payload, hub)
                .map_err(|e| e.to_string())?;
        } else {
            let stream = Stream {
                owner,
                connection: s.connection,
                turn: s.task.as_ref().map(|t| t.turn),
            };
            let (events, rx) = mpsc::unbounded_channel();
            handle
                .send_bound_turn(payload, hub, events)
                .map_err(|e| e.to_string())?;
            self.watch_agent(stream, rx, window, cx);
        }
        let s = &mut self.agents[owner];
        s.pending = None;
        s.fresh_provider = false;
        s.mark(Activity::Working);
        s.status = "Thinking…".into();
        Ok(())
    }

    fn watch_agent(
        &self,
        stream: Stream,
        mut events: mpsc::UnboundedReceiver<AgentEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let event = events.recv().await.unwrap_or(AgentEvent::Disconnected);
                let disconnected = matches!(event, AgentEvent::Disconnected);
                let keep = this.update_in(cx, |app, window, cx| {
                    let owner = stream.owner;
                    if app.shutdown
                        || !app
                            .agents
                            .sessions
                            .get(&owner)
                            .is_some_and(|s| s.accepts(stream))
                    {
                        return false;
                    }
                    app.handle_agent_event(owner, event, window, cx);
                    !disconnected && app.agents[owner].accepts(stream)
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Keep a newer draft intact. Otherwise return an unsent message to
    /// its own editor, never the editor on a newly selected tab.
    pub(super) fn recover_unsent(
        &mut self,
        owner: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let s = &mut self.agents[owner];
        let Some(pending) = s.pending.take() else {
            return false;
        };
        if s.composer.read(cx).value().is_empty() {
            s.composer
                .update(cx, |input, cx| input.set_value(pending.text, window, cx));
            s.entries.retain(
                |entry| !matches!(entry, ChatEntry::User { id, .. } if *id == pending.entry_id),
            );
            s.scroller
                .update(cx, |scroller, cx| scroller.reset(s.entries.len(), cx));
        }
        true
    }

    pub(super) fn fail_agent(
        &mut self,
        owner: TabId,
        error: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let unsent = self.recover_unsent(owner, window, cx);
        self.agents[owner].disconnect_provider();
        self.finish_turn(owner, Activity::Failed, cx);
        let text = if unsent {
            format!("Your message was not sent. {error}")
        } else {
            error
        };
        self.push_chat_entry(
            owner,
            ChatEntry::Notice {
                text,
                is_error: true,
            },
            cx,
        );
    }

    fn handle_agent_event(
        &mut self,
        owner: TabId,
        event: AgentEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let s = &mut self.agents[owner];
        match event {
            AgentEvent::Permission { title, reply } => {
                if s.task.as_ref().is_some_and(|t| t.paused.is_none()) && !reply.is_closed() {
                    s.permissions.push(Permission {
                        id: Uuid::new_v4(),
                        title,
                        reply,
                        answer: None,
                    });
                    self.request_attention(owner);
                }
            }
            AgentEvent::Warning(text) => self.push_chat_entry(
                owner,
                ChatEntry::Notice {
                    text,
                    is_error: false,
                },
                cx,
            ),
            AgentEvent::Status(text) => {
                s.status = text;
            }
            AgentEvent::SessionReady {
                agent_name,
                selectors,
                ..
            } => {
                s.status = format!("Connected · {agent_name}");
                s.connected = Some(agent_name);
                s.selectors = selectors;
                self.remember_agent_selectors(owner, false, cx);
                if self.agents.scheduler.executing(owner)
                    && self.agents[owner]
                        .task
                        .as_ref()
                        .is_some_and(|t| t.paused.is_none())
                    && !self.needs_answer(owner)
                    && let Err(message) = self.start_permitted(owner, window, cx)
                {
                    self.fail_agent(owner, message, window, cx);
                }
            }
            AgentEvent::SelectorsUpdated(selectors) => {
                s.selectors = selectors;
                self.remember_agent_selectors(owner, false, cx);
            }
            AgentEvent::SettingsRejected { message, selectors } => {
                let current = self.settings.selectors_for(s.kind) == s.selectors;
                s.selectors = selectors;
                self.remember_agent_selectors(owner, current, cx);
                self.fail_agent(owner, message, window, cx);
            }
            AgentEvent::Error(message) => self.fail_agent(owner, message, window, cx),
            AgentEvent::Disconnected => {
                if s.busy() || s.connected.is_none() {
                    self.fail_agent(owner, "Agent disconnected.".into(), window, cx);
                } else {
                    s.disconnect();
                }
            }
            _ if !s.busy() => return,
            AgentEvent::Usage {
                input_tokens,
                output_tokens,
                cost_usd,
            } => {
                s.usage.add(input_tokens, output_tokens, cost_usd);
            }
            AgentEvent::TextDelta(delta) => {
                if let Some(ChatEntry::Assistant { text, .. }) = s.entries.last_mut() {
                    text.push_str(&delta);
                    self.schedule_chat_save(cx);
                    self.schedule_stream_update(owner, cx);
                    return;
                }
                let id = self.next_chat_id;
                self.next_chat_id = id.saturating_add(1);
                let entry = ChatEntry::Assistant {
                    id,
                    text: delta,
                    prompt_text: s.last_prompt.clone(),
                    targets: s.last_targets.clone(),
                    created_at: chrono::Local::now().format("%H:%M").to_string(),
                    agent_name: Some(s.kind.short_label().to_owned()),
                };
                self.push_chat_entry(owner, entry, cx);
            }
            AgentEvent::ThoughtDelta(_) => {
                if s.status == "Reasoning…" {
                    return;
                }
                s.status = "Reasoning…".into();
            }
            AgentEvent::ToolCallStarted {
                tool_call_id,
                title,
                name,
            } => {
                let clean = clean_tool_display_name(name.as_deref(), &title);
                self.canvas.task_step(owner);
                s.status = format!("Running {clean}…");
                let id = self.next_chat_id;
                self.next_chat_id = id.saturating_add(1);
                self.push_chat_entry(
                    owner,
                    ChatEntry::ToolCall {
                        id,
                        tool_call_id,
                        bridge_call_id: None,
                        title: clean.clone(),
                        raw_tool_name: clean,
                        status: "Running".to_string(),
                        arguments: None,
                        result: None,
                        duration_ms: None,
                        ok: None,
                    },
                    cx,
                );
            }
            AgentEvent::ToolCallUpdated {
                tool_call_id,
                status,
            } => {
                for (ix, entry) in s.entries.iter_mut().enumerate().rev() {
                    if matches!(entry, ChatEntry::User { .. }) {
                        break;
                    }
                    if let ChatEntry::ToolCall {
                        tool_call_id: id,
                        status: st,
                        ..
                    } = entry
                        && id == &tool_call_id
                        && st != "Interrupted"
                    {
                        *st = status;
                        s.scroller.update(cx, |list, cx| {
                            list.remeasure_items(ix..ix + 1, cx);
                        });
                        break;
                    }
                }
            }
            AgentEvent::TurnCompleted { stop_reason } => {
                if stop_reason.eq_ignore_ascii_case("Cancelled") {
                    self.finish_turn(owner, Activity::Cancelled, cx);
                } else if matches!(
                    stop_reason.as_str(),
                    "MaxSteps" | "MaxTurnRequests" | "MaxTokens" | "Refusal"
                ) {
                    self.fail_agent(
                        owner,
                        format!("The provider stopped early ({stop_reason})."),
                        window,
                        cx,
                    );
                } else {
                    self.finish_turn(owner, Activity::Completed, cx);
                }
            }
        }
        self.drive_agents(window, cx);
        cx.notify();
    }

    // One trailing remeasurement per frame burst. Background tabs append to
    // their transcript without scheduling layout or painting each token.
    fn schedule_stream_update(&mut self, owner: TabId, cx: &mut Context<Self>) {
        if owner != self.active_tab_id || self.agents[owner].stream_update.is_some() {
            return;
        }
        self.agents[owner].stream_update = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(32))
                .await;
            let _ = this.update(cx, |app, cx| {
                let Some(s) = app.agents.sessions.get_mut(&owner) else {
                    return;
                };
                s.stream_update = None;
                if app.active_tab_id == owner {
                    s.remeasure_last(cx);
                }
            });
        }));
    }
}

impl AgentSession {
    pub fn remeasure_last(&self, cx: &mut Context<BrowserApp>) {
        if let Some(ix) = self.entries.len().checked_sub(1) {
            self.scroller.update(cx, |state, cx| {
                state.remeasure_items(ix..ix + 1, cx);
            });
            cx.notify();
        }
    }
}

fn recipient_changed(kind: AgentKind, previous: Option<Uuid>, current: Option<Uuid>) -> bool {
    matches!(kind, AgentKind::DirectApi | AgentKind::CustomAcp)
        && (previous.is_none() || previous != current)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn disconnect_and_restart_do_not_replay_into_changed_recipients() {
        let mut settings = AppSettings::default();
        let kind = AgentKind::DirectApi;
        let old = Some(settings.direct_generation);
        let mut direct = settings.direct_api.clone();
        direct.model = "another-model".into();
        settings.set_direct_api(direct.clone());
        assert!(!recipient_changed(
            kind,
            old,
            Some(settings.direct_generation)
        ));
        direct.base_url = "https://new.example/v1".into();
        settings.set_direct_api(direct);
        assert!(recipient_changed(
            kind,
            old,
            Some(settings.direct_generation)
        ));
        assert!(recipient_changed(kind, None, None));
        let old = Some(settings.custom_generation);
        let mut profile = settings.custom_agent.clone();
        profile.command = "new-adapter".into();
        settings.set_custom_agent(profile);
        assert!(recipient_changed(
            AgentKind::CustomAcp,
            old,
            Some(settings.custom_generation)
        ));
        assert!(!recipient_changed(AgentKind::OpenAiCodex, None, None));
    }
}
