//! A prompt owns its targets before an adapter connects. View selection is
//! deliberately absent from the rest of the task lifecycle.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Site {
    pub id: TabId,
    pub url: String,
    pub origin: String,
    pub scope: String,
}

impl Site {
    pub fn compatible(&self, next: &Self) -> bool {
        self.id == next.id
            && (self.url == next.url
                || (!self.origin.is_empty()
                    && self.origin == next.origin
                    && self.scope == next.scope))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PromptTargets {
    pub active: Option<Site>,
    pub attached: Vec<Site>,
    all_tabs: bool,
}

impl PromptTargets {
    pub fn belongs_to(&self, owner: TabId, private: bool) -> bool {
        if private {
            self.active.is_none() && self.attached.is_empty() && !self.all_tabs
        } else {
            self.active.as_ref().is_some_and(|site| site.id == owner)
        }
    }

    pub fn capture(
        active: Option<&TabState>,
        tabs: &[TabState],
        attached: &[TabId],
        policy: TabExposurePolicy,
        scope: impl Fn(&TabState) -> String,
    ) -> Self {
        let site = |t: &TabState| Site {
            id: t.id,
            url: t.url.clone(),
            origin: origin_from_url(&t.url),
            scope: scope(t),
        };
        Self {
            active: active.filter(|t| !t.is_inprivate).map(site),
            attached: attached
                .iter()
                .filter_map(|id| {
                    tabs.iter()
                        .find(|t| t.id == *id && t.can_attach())
                        .map(site)
                })
                .collect(),
            all_tabs: policy == TabExposurePolicy::AllTabsNamespaced,
        }
    }
}

pub(super) struct AgentTask {
    pub turn: Uuid,
    pub tool_revision: u64,
    pub targets: PromptTargets,
    pub authorized: Option<Site>,
    pub paused: Option<Site>,
    pub requested: Option<String>,
    pub calls: HashSet<String>,
    // A provider can submit another tool call before the UI receives its
    // first approval request. Recheck the stamp on admission, never run it
    // while another session owns this slot.
    pub deferred: std::collections::VecDeque<McpCommand>,
    pub history: String,
}

impl AgentTask {
    pub fn id(&self) -> Option<TabId> {
        self.targets.active.as_ref().map(|s| s.id)
    }

    pub fn observe(&mut self, next: Site) {
        if self.id() != Some(next.id) {
            self.targets
                .attached
                .retain(|a| a.id != next.id || a.compatible(&next));
            return;
        }
        if self
            .authorized
            .as_ref()
            .is_some_and(|s| s.compatible(&next))
        {
            self.authorized = Some(next);
            self.paused = None;
        } else {
            self.paused = Some(next);
        }
    }

    fn confirm(&mut self, site: &Site) -> bool {
        if self.paused.as_ref() != Some(site) {
            return false;
        }
        self.authorized = self.paused.take();
        self.requested = None;
        true
    }

    pub fn policy(&self) -> TabExposurePolicy {
        if self.targets.all_tabs {
            TabExposurePolicy::AllTabsNamespaced
        } else {
            TabExposurePolicy::ActiveTabOnly
        }
    }

    pub fn allows(&self, tab: &TabState) -> bool {
        !tab.is_inprivate
            && self.paused.is_none()
            && (Some(tab.id) == self.id()
                || self.targets.all_tabs
                || self.targets.attached.iter().any(|a| a.id == tab.id))
    }
}

impl BrowserApp {
    pub(super) fn site(&self, id: TabId) -> Option<Site> {
        let tab = self.tabs.iter().find(|t| t.id == id && !t.is_inprivate)?;
        Some(Site {
            id,
            url: tab.url.clone(),
            origin: origin_from_url(&tab.url),
            scope: self.tab_site_scope(tab),
        })
    }

    pub(super) fn capture_task(
        &self,
        owner: TabId,
        reconnect: bool,
        mut targets: PromptTargets,
    ) -> AgentTask {
        targets.all_tabs &=
            self.settings.tab_exposure_policy == TabExposurePolicy::AllTabsNamespaced;
        // ACP fixes servers at session creation. Carry a bounded text history
        // across the new session, never replay old tool actions or permissions.
        let mut history = String::new();
        if reconnect {
            let session = &self.agents[owner];
            let recent: Vec<_> = session
                .entries
                .iter()
                .skip(session.history_start)
                .rev()
                .skip(1)
                .filter_map(|e| match e {
                    ChatEntry::User { text, .. } => Some(("user", text)),
                    ChatEntry::Assistant { text, .. } => Some(("assistant", text)),
                    _ => None,
                })
                .take(8)
                .collect();
            for (role, text) in recent.into_iter().rev() {
                let excerpt: String = text.chars().take(2500).collect();
                history.push_str(&format!("{role}: {excerpt}\n"));
            }
        }
        AgentTask {
            turn: Uuid::new_v4(),
            tool_revision: self.tool_versions.revision(),
            authorized: targets.active.clone(),
            targets,
            paused: None,
            requested: None,
            calls: HashSet::new(),
            deferred: Default::default(),
            history,
        }
    }

    pub(super) fn retry_prompt(
        &mut self,
        prompt: String,
        targets: Option<PromptTargets>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let available = targets.as_ref().is_some_and(|t| {
            t.belongs_to(
                self.active_tab_id,
                self.active_tab().is_some_and(|t| t.is_inprivate),
            ) && t
                .active
                .iter()
                .chain(&t.attached)
                .all(|s| self.site(s.id).is_some_and(|live| s.compatible(&live)))
        });
        if !available {
            let input = self.agent().composer.clone();
            let current = input.read(cx).value().to_string();
            let notice = if current.is_empty() || current.trim() == prompt {
                input.update(cx, |input, cx| {
                    input.set_value(prompt, window, cx);
                    input.focus(window, cx);
                });
                self.schedule_chat_save(cx);
                "Review the restored prompt and current tabs, then press Enter to send."
            } else {
                "Draft kept. Clear the editor and retry to load the previous prompt for review."
            };
            self.set_status_toast(notice, false, cx);
            return;
        }
        let clear = self.agent().composer.read(cx).value().trim() == prompt;
        self.submit_prompt((!clear).then_some(prompt), targets, window, cx);
    }

    pub(super) fn prepare_channel(&mut self, owner: TabId) -> Result<(), String> {
        if self.agents[owner].channel.is_none() {
            let _guard = self.runtime.enter();
            self.agents[owner].channel = Some(
                self.mcp_hub
                    .agent_channel()
                    .map_err(|e| format!("Cannot start private browser connection: {e}"))?,
            );
        }
        let session = &self.agents[owner];
        if let Some(task) = &session.task
            && (task.paused.is_some()
                || self
                    .tabs
                    .iter()
                    .any(|t| Some(t.id) == task.id() && t.loading))
        {
            session.channel.as_ref().unwrap().invalidate();
        }
        self.publish_agent(owner);
        Ok(())
    }

    pub(super) fn publish_agent(&self, owner: TabId) {
        self.publish_agent_with_skills(owner, &mut HashMap::new());
    }

    pub(super) fn publish_agent_with_skills(
        &self,
        owner: TabId,
        skills: &mut HashMap<String, bool>,
    ) {
        let session = &self.agents[owner];
        let (Some(task), Some(channel)) = (&session.task, &session.channel) else {
            return;
        };
        if task.paused.is_some()
            || (!self.agents.scheduler.executing(owner) && !self.agents.scheduler.parked(owner))
        {
            return;
        }
        if let Some(id) = task.id()
            && !self
                .tabs
                .iter()
                .any(|t| t.id == id && !t.is_inprivate && !t.loading)
        {
            return;
        }
        channel.publish(self.snapshot_for(task.id().unwrap_or(TabId(0)), Some(task), skills));
    }

    pub(super) fn task_context(&self, owner: TabId) -> String {
        let Some(task) = &self.agents[owner].task else {
            return String::new();
        };
        let active = self.tabs.iter().find(|t| Some(t.id) == task.id());
        let attached: Vec<_> = task.targets.attached.iter().map(|s| s.id).collect();
        let mut prefix = String::new();
        if !task.history.is_empty() {
            prefix.push_str(&format!("[Prior chat for reference only. Recheck current page and permissions.]\n{}[End prior chat]\n",task.history));
        }
        prefix.push_str(&Self::agent_page_context(
            active,
            &self.tabs,
            &attached,
            task.policy(),
        ));
        prefix
    }

    fn retire_operations(&mut self, owner: TabId, reason: &str, cx: &mut Context<Self>) {
        self.agents[owner].permissions.clear();
        self.cancel_agent_approvals(owner, reason);
        if let Some(task) = self.agents[owner].task.as_mut() {
            task.deferred.clear();
            for id in std::mem::take(&mut task.calls) {
                self.pending_cdp_calls.remove(&id);
                self.cancel_tool_call(&id, reason, cx);
            }
        }
    }

    pub(super) fn release_task(&mut self, owner: TabId, cx: &mut Context<Self>) {
        self.agents.scheduler.remove(owner);
        self.retire_operations(owner, "Browser task ended", cx);
        let session = &mut self.agents[owner];
        session.channel = None;
        if session
            .handle
            .as_ref()
            .is_some_and(|handle| handle.fixed_endpoint())
        {
            // Terminal ACP updates belong to this turn, even if the adapter
            // exits after completion or sends a late permission request.
            session.disconnect_provider();
        }
        session.task = None;
        session.pending = None;
        session.stream_update = None;
        session.elapsed = session.elapsed();
        session.started = None;
        interrupt_pending_cards(&mut session.entries);
        self.sync_taskbar_attention(false);
        self.schedule_chat_save(cx);
    }

    pub(super) fn restrict_task(&mut self, cx: &mut Context<Self>) {
        if self.settings.tab_exposure_policy != TabExposurePolicy::ActiveTabOnly {
            return;
        }
        for owner in self.agents.active() {
            if let Some(task) = self.agents[owner]
                .task
                .as_mut()
                .filter(|a| a.targets.all_tabs)
            {
                task.targets.all_tabs = false;
                if let Some(ch) = &self.agents[owner].channel {
                    ch.invalidate();
                }
                self.retire_operations(owner, "Tab access changed", cx);
            }
        }
    }

    // A user-approved save can refine the scope of the existing document.
    pub(super) fn refresh_task_scope(&mut self, id: TabId) {
        let Some(site) = self.site(id) else { return };
        for session in self.agents.sessions.values_mut() {
            let Some(task) = &mut session.task else {
                continue;
            };
            for prior in task
                .authorized
                .iter_mut()
                .chain(task.targets.attached.iter_mut())
                .chain(task.paused.iter_mut())
            {
                if prior.id == id && prior.url == site.url {
                    prior.scope.clone_from(&site.scope);
                }
            }
        }
    }

    pub(super) fn task_navigation(
        &mut self,
        id: TabId,
        new_document: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(site) = self.site(id) else { return };
        for owner in self.agents.active() {
            let session = &mut self.agents[owner];
            let task = session.task.as_mut().unwrap();
            let previous = task.paused.as_ref().or(task.authorized.as_ref());
            let changed = previous != Some(&site);
            let was_paused = task.paused.is_some();
            let secondary =
                task.targets.attached.iter().any(|s| s.id == id) || task.targets.all_tabs;
            task.observe(site.clone());
            if task.id() != Some(id) {
                if secondary && let Some(ch) = &mut session.channel {
                    ch.invalidate_tab(id);
                }
                continue;
            }
            let paused = task.paused.is_some();
            if new_document || (changed && (was_paused || paused)) {
                if let Some(channel) = &session.channel {
                    channel.invalidate();
                }
                self.retire_operations(owner, "The working page changed", cx);
                if paused && (!was_paused || changed) {
                    self.request_attention(owner);
                }
            }
            self.publish_agent(owner);
        }
        // Do not feed an idle provider's context from a previous site into the
        // new page. The transcript stays readable and a new prompt starts fresh.
        if let Some(s) = self.agents.sessions.get_mut(&id)
            && !s.busy()
            && s.context_scope
                .as_ref()
                .is_some_and(|scope| scope != &site.scope || scope.is_empty())
        {
            s.disconnect();
            s.history_start = s.entries.len();
            s.context_scope = None;
            self.schedule_chat_save(cx);
        }
    }

    pub(super) fn resume_task(&mut self, site: &Site, window: &mut Window, cx: &mut Context<Self>) {
        let owner = self.active_tab_id;
        if self.site(site.id).as_ref() == Some(site)
            && self.agents[owner]
                .task
                .as_mut()
                .is_some_and(|a| a.confirm(site))
        {
            self.agents[owner].context_scope = Some(site.scope.clone());
            self.publish_agent(owner);
            self.drive_agents(window, cx);
            self.sync_taskbar_attention(false);
            cx.notify();
        }
    }

    pub(super) fn accepts_command(&self, stamp: mcp_hub::TurnStamp, id: TabId) -> bool {
        let Some(owner) = self.agents.owner(stamp) else {
            return false;
        };
        let session = &self.agents[owner];
        session
            .channel
            .as_ref()
            .is_some_and(|ch| ch.accepts(stamp, id))
            && session.task.as_ref().is_some_and(|a| {
                a.id() == Some(owner)
                    && a.paused.is_none()
                    && (id == TabId(0)
                        || self
                            .tabs
                            .iter()
                            .any(|t| t.id == id && a.allows(t) && !t.loading))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs() -> Vec<TabState> {
        let mut tabs = vec![
            TabState::new(TabId(10), "https://docs.google.com/document/d/42".into()),
            TabState::new(TabId(11), "https://github.com/repo".into()),
            TabState::new(TabId(12), "https://private.test/secret".into()),
        ];
        tabs[2].is_inprivate = true;
        tabs
    }

    fn task(
        tabs: &[TabState],
        index: usize,
        policy: TabExposurePolicy,
        ids: &[TabId],
    ) -> AgentTask {
        let targets = PromptTargets::capture(Some(&tabs[index]), tabs, ids, policy, |t| {
            storage::default_site_scope_from_url(&t.url)
        });
        AgentTask {
            turn: Uuid::new_v4(),
            tool_revision: 0,
            authorized: targets.active.clone(),
            targets,
            paused: None,
            requested: None,
            calls: HashSet::new(),
            deferred: Default::default(),
            history: String::new(),
        }
    }

    #[::core::prelude::v1::test]
    fn switching_while_connecting_or_awaiting_approval_keeps_the_original_site() {
        let tabs = tabs();
        let first = task(&tabs, 0, TabExposurePolicy::ActiveTabOnly, &[]);
        let next = task(&tabs, 1, TabExposurePolicy::ActiveTabOnly, &[]);
        assert!(first.allows(&tabs[0]) && !first.allows(&tabs[1]));
        assert!(first.targets.belongs_to(tabs[0].id, false));
        assert!(!first.targets.belongs_to(tabs[1].id, false));
        assert!(!first.targets.belongs_to(tabs[0].id, true));
        assert!(next.allows(&tabs[1]) && !next.allows(&tabs[0]));
        assert_eq!(first.id(), Some(TabId(10)));
        let destination = first.targets.active.as_ref().unwrap();
        assert_eq!(destination.origin, "https://docs.google.com");
        assert_eq!(destination.scope, "https://docs.google.com/document");
        assert_eq!(destination.url, tabs[0].url);
        assert!(!destination.compatible(next.authorized.as_ref().unwrap()));
    }

    #[::core::prelude::v1::test]
    fn attachments_are_explicit_and_never_follow_an_unrelated_origin() {
        let mut tabs = tabs();
        let mut bound = task(
            &tabs,
            0,
            TabExposurePolicy::ActiveTabOnly,
            &[TabId(11), TabId(12)],
        );
        assert!(bound.allows(&tabs[1]) && !bound.allows(&tabs[2]));
        tabs[1].url = "https://other.example/".into();
        let next = task(&tabs, 1, TabExposurePolicy::ActiveTabOnly, &[]);
        bound.observe(next.authorized.unwrap());
        assert!(!bound.allows(&tabs[1]));
        assert!(bound.allows(&tabs[0]));
        let all = task(&tabs, 0, TabExposurePolicy::AllTabsNamespaced, &[]);
        assert!(all.allows(&tabs[1]) && !all.allows(&tabs[2]));
        let private = task(&tabs, 2, TabExposurePolicy::ActiveTabOnly, &[]);
        assert_eq!(private.id(), None);
        assert!(tabs.iter().all(|t| !private.allows(t)));
    }

    #[::core::prelude::v1::test]
    fn same_scope_continues_but_redirect_supersedes_confirmation() {
        let mut tabs = tabs();
        let mut bound = task(&tabs, 0, TabExposurePolicy::ActiveTabOnly, &[]);
        let mut go = |url: &str| {
            tabs[0].url = url.into();
            task(&tabs, 0, TabExposurePolicy::ActiveTabOnly, &[])
                .authorized
                .unwrap()
        };
        bound.observe(go("https://docs.google.com/document/d/99"));
        assert!(bound.paused.is_none());
        let sheets = go("https://docs.google.com/spreadsheets/d/99");
        bound.observe(sheets.clone());
        assert_eq!(bound.paused.as_ref(), Some(&sheets));
        let redirect = go("https://login.example/signin");
        bound.observe(redirect.clone());
        assert!(!bound.allows(&tabs[0]));
        assert!(!bound.confirm(&sheets));
        assert!(bound.confirm(&redirect));
        assert!(bound.allows(&tabs[0]));
        assert_eq!(
            bound.targets.active.unwrap().scope,
            "https://docs.google.com/document"
        );
    }
}
