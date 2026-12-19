use super::*;

impl BrowserApp {
    pub(super) fn render_parallel_settings(&self, cx: &Context<Self>) -> impl IntoElement {
        let config = self.settings.parallel_agents;
        let theme = cx.theme().clone();
        let kind = self.settings.selected_agent;
        self.render_settings_section(
            "sec-settings-parallel", SettingsSection::ParallelAgents, "Parallel Agents",
            format!("{} at once · {} min idle", config.limit(), config.idle_minutes.clamp(1,120)),
            move || div().flex().flex_col().gap_2().text_xs()
                .child("Maximum simultaneous agents")
                .child(Self::settings_choices("parallel-limit",
                    [(1,"1"), (2,"2"), (3,"3"), (4,"4"), (5,"5"), (6,"6"), (7,"7"), (8,"8")],
                    config.limit(), |app, value, window, cx| {
                        app.settings.parallel_agents.max_running = value;
                        app.save_settings();
                        app.drive_agents(window, cx);
                        cx.notify();
                    }, cx))
                .child(div().text_color(theme.muted_foreground).child(
                    "Extra prompts wait in order. Lowering the limit lets current tasks finish."))
                .child("Disconnect idle providers after")
                .child(Self::settings_choices("parallel-idle",
                    [(1,"1 min"), (5,"5 min"), (15,"15 min"), (30,"30 min"), (60,"1 hr"), (120,"2 hr")],
                    config.idle_minutes, |app, value, _, cx| {
                        app.settings.parallel_agents.idle_minutes = value;
                        app.save_settings();
                        let ids: Vec<_> = app.agents.sessions.keys().copied().collect();
                        for id in ids { app.schedule_idle(id, cx); }
                        cx.notify();
                    }, cx))
                .child(div().text_color(theme.muted_foreground).child(
                    "Conversations and drafts stay in the tab. A new connection can use recent messages from the same site."))
                .child("Default provider for new conversations")
                .child(Self::settings_choices("parallel-provider",
                    [AgentKind::ClaudeCode, AgentKind::OpenAiCodex, AgentKind::GitHubCopilot,
                     AgentKind::GeminiCli, AgentKind::Antigravity, AgentKind::DirectApi, AgentKind::CustomAcp]
                        .map(|provider| (provider, provider.short_label())),
                    kind, |app, value, _, cx| {
                        app.settings.selected_agent = value;
                        app.save_settings();
                        cx.notify();
                    }, cx))
                .child(Switch::new("parallel-completion").small()
                    .checked(config.notify_completion).label("Notify when background tasks finish")
                    .on_click(cx.listener(|app, value, _, cx| {
                        app.settings.parallel_agents.notify_completion = *value;
                        app.save_settings();
                        app.sync_taskbar_attention(false);
                        cx.notify();
                    })))
                .child(Switch::new("parallel-attention").small()
                    .checked(config.notify_attention).label("Notify when an agent needs review")
                    .on_click(cx.listener(|app, value, _, cx| {
                        app.settings.parallel_agents.notify_attention = *value;
                        app.save_settings();
                        app.sync_taskbar_attention(false);
                        cx.notify();
                    })))
                .child(div().text_color(theme.muted_foreground).child(
                    "Sound and taskbar preferences are under Agent Notifications. Tab indicators always show pending requests."))
                .into_any_element(), cx)
    }
}
