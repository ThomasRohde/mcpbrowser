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
    fn compatible(&self, next: &Self) -> bool {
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
    pub targets: PromptTargets,
    pub authorized: Option<Site>,
    pub paused: Option<Site>,
    pub requested: Option<String>,
    pub calls: HashSet<String>,
    pub history: String,
}

impl AgentTask {
    pub fn id(&self) -> Option<TabId> {
        self.targets.active.as_ref().map(|s| s.id)
    }

    fn observe(&mut self, next: Site) {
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
    fn site(&self, id: TabId) -> Option<Site> {
        let tab = self.tabs.iter().find(|t| t.id == id && !t.is_inprivate)?;
        Some(Site {
            id,
            url: tab.url.clone(),
            origin: origin_from_url(&tab.url),
            scope: self.tab_site_scope(tab),
        })
    }

    pub(super) fn capture_task(&self, reconnect: bool, mut targets: PromptTargets) -> AgentTask {
        targets.all_tabs &=
            self.settings.tab_exposure_policy == TabExposurePolicy::AllTabsNamespaced;
        // ACP fixes servers at session creation. Carry a bounded text history
        // across the new session, never replay old tool actions or permissions.
        let mut history = String::new();
        if reconnect {
            let recent: Vec<_> = self
                .chat_entries
                .iter()
                .skip(self.agent_history_start)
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
            authorized: targets.active.clone(),
            targets,
            paused: None,
            requested: None,
            calls: HashSet::new(),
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
            t.active
                .iter()
                .chain(&t.attached)
                .all(|s| self.site(s.id).is_some_and(|live| s.compatible(&live)))
        });
        if !available {
            if self.prompt_input.read(cx).value().is_empty() {
                self.prompt_input
                    .update(cx, |input, cx| input.set_value(prompt, window, cx));
            }
            self.set_status_toast(
                "The original tab or site is unavailable. Check your tab before sending a new prompt.",
                true,
                cx,
            );
            return;
        }
        self.submit_prompt(Some(prompt), targets, window, cx);
    }

    pub(super) fn prepare_channel(&mut self) -> Result<(), String> {
        if self.agent_channel.is_none() {
            let _guard = self.runtime.enter();
            self.agent_channel = Some(
                self.mcp_hub
                    .agent_channel()
                    .map_err(|e| format!("Cannot start private browser connection: {e}"))?,
            );
        }
        if let Some(id) = self.agent_task.as_ref().and_then(AgentTask::id) {
            if self.tabs.iter().any(|t| t.id == id && t.loading) {
                self.agent_channel.as_ref().unwrap().invalidate();
            }
        }
        self.sync_agent_hub();
        Ok(())
    }

    pub(super) fn sync_agent_hub(&self) {
        let (Some(task), Some(channel)) = (&self.agent_task, &self.agent_channel) else {
            return;
        };
        if task.paused.is_some() {
            return;
        }
        if let Some(id) = task.id() {
            if !self
                .tabs
                .iter()
                .any(|t| t.id == id && !t.is_inprivate && !t.loading)
            {
                return;
            }
        }
        channel.publish(self.snapshot_for(task.id().unwrap_or(TabId(0)), Some(task)));
    }

    pub(super) fn task_context(&self) -> String {
        let Some(task) = &self.agent_task else {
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

    pub(super) fn dispatch_when_ready(&mut self, cx: &mut Context<Self>) {
        if self.agent_connected_name.is_some()
            && self.agent_task.as_ref().is_some_and(|a| a.paused.is_none())
        {
            if let Some(pending) = self.queued_prompt.take() {
                self.dispatch_prompt_now(&pending.text, cx);
            }
        }
    }

    fn retire_operations(&mut self, reason: &str, cx: &mut Context<Self>) {
        self.agent_permissions.clear();
        self.cancel_agent_approvals(reason);
        if let Some(task) = self.agent_task.as_mut() {
            for id in std::mem::take(&mut task.calls) {
                self.pending_cdp_calls.remove(&id);
                self.cancel_tool_call(&id, reason, cx);
            }
        }
    }

    pub(super) fn release_task(&mut self, cx: &mut Context<Self>) {
        self.agent_channel.take();
        self.retire_operations("Browser task ended", cx);
        if let Some(task) = self.agent_task.take() {
            self.canvas.end_task("Stopped");
            self.last_work_tab = task.id();
        }
    }

    pub(super) fn restrict_task(&mut self, cx: &mut Context<Self>) {
        if self.settings.tab_exposure_policy == TabExposurePolicy::ActiveTabOnly {
            if let Some(task) = self.agent_task.as_mut().filter(|a| a.targets.all_tabs) {
                task.targets.all_tabs = false;
                if let Some(ch) = &self.agent_channel {
                    ch.invalidate();
                }
                self.retire_operations("Tab access changed", cx);
            }
        }
    }

    // A user-approved save can refine the scope of the existing document.
    pub(super) fn refresh_task_scope(&mut self, id: TabId) {
        if self.agent_task.is_none() {
            return;
        }
        let Some(site) = self.site(id) else { return };
        if let Some(task) = &mut self.agent_task {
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
        if self.agent_task.is_none() {
            return;
        }
        let Some(site) = self.site(id) else { return };
        let task = self.agent_task.as_mut().unwrap();
        let previous = task.paused.as_ref().or(task.authorized.as_ref());
        let changed = previous != Some(&site);
        let was_paused = task.paused.is_some();
        task.observe(site);
        if task.id() != Some(id) {
            if let Some(channel) = &mut self.agent_channel {
                channel.invalidate_tab(id);
            }
            return;
        }
        let paused = task.paused.is_some();
        if new_document || (changed && (was_paused || paused)) {
            if let Some(channel) = &self.agent_channel {
                channel.invalidate();
            }
            self.retire_operations("The working page changed", cx);
            if paused {
                self.show_agent_panel();
                self.notify_agent_attention(true, true);
            }
        }
        self.sync_agent_hub();
        self.dispatch_when_ready(cx);
    }

    pub(super) fn resume_task(&mut self, site: &Site, cx: &mut Context<Self>) {
        if self.site(site.id).as_ref() == Some(site)
            && self.agent_task.as_mut().is_some_and(|a| a.confirm(site))
        {
            self.sync_agent_hub();
            self.dispatch_when_ready(cx);
            self.sync_taskbar_attention(false);
            cx.notify();
        }
    }

    pub(super) fn accepts_command(&self, stamp: mcp_hub::TurnStamp, id: TabId) -> bool {
        self.agent_channel
            .as_ref()
            .is_some_and(|ch| ch.accepts(stamp, id))
            && self.agent_task.as_ref().is_some_and(|a| {
                a.paused.is_none()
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
            authorized: targets.active.clone(),
            targets,
            paused: None,
            requested: None,
            calls: HashSet::new(),
            history: String::new(),
        }
    }

    #[::core::prelude::v1::test]
    fn switching_while_connecting_or_awaiting_approval_keeps_the_original_site() {
        let tabs = tabs();
        let first = task(&tabs, 0, TabExposurePolicy::ActiveTabOnly, &[]);
        let next = task(&tabs, 1, TabExposurePolicy::ActiveTabOnly, &[]);
        assert!(first.allows(&tabs[0]) && !first.allows(&tabs[1]));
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
