//! Close commands snapshot stable identities and recheck them both after
//! confirmation and after the page's own beforeunload decision.
use super::*;
use webview_host::closing::CloseDecision;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scope {
    One,
    Others,
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Candidate {
    id: TabId,
    document: u64,
    epoch: Uuid,
    pinned: bool,
    agent: bool,
    // A close decision cannot authorize interruption of a replacement task.
    // Include explicit attachments as well as the owning session.
    turns: Vec<Uuid>,
    download: bool,
    private: bool,
}
impl Candidate {
    fn busy(&self) -> bool {
        self.agent || self.download
    }
}
fn in_scope(scope: Scope, anchor: usize, index: usize) -> bool {
    match scope {
        Scope::One => anchor == index,
        Scope::Others => index != anchor,
        Scope::Left => index < anchor,
        Scope::Right => index > anchor,
    }
}
#[derive(Default)]
pub(super) struct CloseQueue {
    pending: Vec<Candidate>,
    waiting: Option<Candidate>,
    resume: Option<TabId>,
    anchor: Option<TabId>,
    changed: bool,
}
pub(super) struct ClosePrompt {
    anchor: TabId,
    items: Vec<Candidate>,
    scope: Scope,
    protected: usize,
    force: bool,
    selected: bool,
}
impl ClosePrompt {
    fn warning(&self) -> String {
        let mut lines = Vec::new();
        if self.force {
            lines.push("The browser couldn’t check this page for unsaved work.".into());
        }
        if self.items.iter().any(|t| t.agent) {
            lines.push("Closing this tab can stop the agent’s work.".into());
        }
        if self.items.iter().any(|t| t.download) {
            lines.push("A download from this tab may be interrupted.".into());
        }
        if self.items.iter().any(|t| t.pinned) {
            lines.push("This tab is pinned.".into());
        }
        if self.items.iter().any(|t| t.private) {
            lines.push("InPrivate tabs cannot be reopened.".into());
        }
        if self.protected > 0 {
            lines.push(if self.protected == 1 {
                "One pinned or busy tab will stay open.".into()
            } else {
                format!("{} pinned or busy tabs will stay open.", self.protected)
            });
        }
        lines.push("Unsaved changes may be lost.".into());
        lines.join(" ")
    }
}
impl BrowserApp {
    pub(in crate::browser) fn reveal_close_dialog(
        &mut self,
        id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .chrome
            .closing
            .waiting
            .as_ref()
            .is_some_and(|t| t.id == id)
            && self.active_tab_id != id
        {
            self.chrome.closing.resume = Some(self.active_tab_id);
            self.switch_tab(id, window, cx);
        }
    }

    fn turns_for_tab(&self, id: TabId) -> impl Iterator<Item = Uuid> + '_ {
        self.agents
            .sessions
            .iter()
            .filter_map(move |(&owner, session)| {
                let task = session.task.as_ref()?;
                (owner == id || task.targets.attached.iter().any(|s| s.id == id))
                    .then_some(task.turn)
            })
    }

    pub(super) fn working_on(&self, id: TabId) -> bool {
        self.turns_for_tab(id).next().is_some()
    }

    fn close_candidate(&self, tab: &TabState) -> Candidate {
        let id = tab.id;
        let mut turns: Vec<_> = self.turns_for_tab(id).collect();
        turns.sort_unstable();
        Candidate {
            id,
            document: tab.evidence.document,
            epoch: tab.binding_epoch,
            pinned: tab.pinned,
            private: tab.is_inprivate,
            agent: !turns.is_empty()
                || tab.pending_hitl.is_some()
                || tab.in_flight_call_id.is_some()
                || self.pending_approvals.iter().any(|a| a.tab_id == id),
            turns,
            download: self
                .downloads
                .iter()
                .any(|d| d.tab_id == id && d.state == DownloadState::InProgress),
        }
    }

    fn unchanged(&self, target: &Candidate) -> bool {
        self.tabs
            .iter()
            .find(|t| t.id == target.id)
            .is_some_and(|t| &self.close_candidate(t) == target)
    }

    fn plan_close(&self, id: TabId, scope: Scope) -> Option<ClosePrompt> {
        let anchor = self.tabs.iter().position(|t| t.id == id)?;
        let mut protected = 0;
        let mut items = Vec::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            if !in_scope(scope, anchor, index) {
                continue;
            }
            let item = self.close_candidate(tab);
            if scope != Scope::One && (item.pinned || item.busy()) {
                protected += 1;
            } else {
                items.push(item);
            }
        }
        Some(ClosePrompt {
            anchor: id,
            items,
            scope,
            protected,
            force: false,
            selected: false,
        })
    }

    pub(super) fn can_close_scope(&self, id: TabId, scope: Scope) -> bool {
        self.plan_close(id, scope)
            .is_some_and(|p| !p.items.is_empty())
    }
    pub(in crate::browser) fn close_tab(
        &mut self,
        id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_scope(id, Scope::One, window, cx);
    }
    pub(super) fn close_scope(
        &mut self,
        id: TabId,
        scope: Scope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(plan) = self.plan_close(id, scope) else {
            return;
        };
        if plan.items.is_empty() {
            self.set_status_toast("Pinned and busy tabs were kept open", false, cx);
            return;
        }
        if self.chrome.closing.waiting.is_some() {
            self.set_status_toast("Finish the current page’s close request first", false, cx);
            return;
        }
        if scope == Scope::One && !plan.items[0].busy() && !plan.items[0].pinned {
            self.start_closing(plan, window, cx);
        } else {
            self.prepare_panel(window, cx);
            self.chrome.panel = Some(Panel::Close(plan));
        }
    }
    fn accept_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Panel::Close(plan)) = self.chrome.panel.take() else {
            return;
        };
        self.root_focus.focus(window, cx);
        cx.notify();
        self.start_closing(plan, window, cx);
    }

    fn start_closing(&mut self, plan: ClosePrompt, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.iter().any(|t| t.id == plan.anchor)
            || plan.items.iter().any(|item| !self.unchanged(item))
        {
            self.set_status_toast("Tabs changed. Review them before closing.", false, cx);
            return;
        }
        if plan.force {
            if plan.items.len() == 1 {
                self.dispose_tab(plan.items[0].id, window, cx);
            }
            return;
        }
        let anchor = (plan.scope != Scope::One).then_some(plan.anchor);
        // Keep the intended survivor visible when the active tab is in the batch.
        if let Some(keep) =
            anchor.filter(|_| plan.items.iter().any(|item| item.id == self.active_tab_id))
        {
            self.switch_tab(keep, window, cx);
        }
        self.chrome.closing = CloseQueue {
            pending: plan.items,
            anchor,
            ..Default::default()
        };
        self.next_close(window, cx);
    }
    fn next_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Right-to-left disposal preserves original restore positions.
        while let Some(item) = self.chrome.closing.pending.pop() {
            if !self.unchanged(&item)
                || self
                    .chrome
                    .closing
                    .anchor
                    .is_some_and(|id| !self.tabs.iter().any(|t| t.id == id))
            {
                self.set_status_toast("Tabs changed. Remaining tabs were kept open.", false, cx);
                break;
            }
            let needs_engine = self
                .tabs
                .iter()
                .find(|t| t.id == item.id)
                .is_some_and(|t| t.webview_created && !t.is_new_tab() && t.ready);
            if needs_engine {
                let Some(request) = self
                    .webview_host
                    .as_ref()
                    .and_then(|host| host.request_page_close(item.id))
                else {
                    self.unavailable(item, window, cx);
                    return;
                };
                self.publish_closures(cx);
                self.chrome.closing.waiting = Some(item.clone());
                cx.spawn_in(window, async move |this, cx| {
                    let timeout = cx
                        .background_executor()
                        .timer(std::time::Duration::from_secs(90));
                    let outcome = tokio::select! {
                        result = request.wait() => result,
                        _ = timeout => CloseDecision::Stay,
                    };
                    let _ = this.update_in(cx, |this, window, cx| {
                        if this.chrome.closing.waiting.as_ref() != Some(&item) {
                            return;
                        }
                        this.chrome.closing.waiting = None;
                        if outcome == CloseDecision::Unavailable {
                            this.unavailable(item, window, cx);
                            return;
                        }
                        if outcome == CloseDecision::Stay || !this.unchanged(&item) {
                            this.chrome.closing = Default::default();
                            this.set_status_toast("Tab kept open", false, cx);
                            return;
                        }
                        if let Some(resume) = this
                            .chrome
                            .closing
                            .resume
                            .take()
                            .filter(|_| this.active_tab_id == item.id)
                        {
                            this.switch_tab(resume, window, cx);
                        }
                        this.dispose_tab(item.id, window, cx);
                        this.next_close(window, cx);
                    });
                })
                .detach();
                return;
            }
            self.dispose_tab(item.id, window, cx);
        }
        self.publish_closures(cx);
        self.chrome.closing = Default::default();
    }
    fn unavailable(&mut self, item: Candidate, window: &mut Window, cx: &mut Context<Self>) {
        self.publish_closures(cx);
        self.chrome.closing = Default::default();
        if !self.unchanged(&item) {
            return;
        }
        self.prepare_panel(window, cx);
        self.chrome.panel = Some(Panel::Close(ClosePrompt {
            anchor: item.id,
            items: vec![item],
            scope: Scope::One,
            force: true,
            protected: 0,
            selected: false,
        }));
    }
    /// Inactive bulk disposal is synchronous for native New Tab pages.
    /// Publish once before yielding, not once for every removed row.
    pub(in crate::browser) fn defer_close_publish(&mut self) -> bool {
        if self.chrome.closing.anchor.is_some() {
            self.chrome.closing.changed = true;
            true
        } else {
            false
        }
    }
    fn publish_closures(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.chrome.closing.changed) {
            self.save_session();
            self.sync_mcp_hub();
            cx.notify();
        }
    }

    pub(super) fn close_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Panel::Close(prompt)) = &mut self.chrome.panel else {
            return false;
        };
        match key {
            "tab" | "left" | "right" => {
                prompt.selected = !prompt.selected;
                cx.notify();
            }
            "enter" | "space" => {
                if prompt.selected {
                    self.accept_close(window, cx);
                } else {
                    self.dismiss_panel(window, cx);
                }
            }
            _ => return false,
        }
        true
    }
    pub(super) fn render_close(&self, p: &ClosePrompt, cx: &mut Context<Self>) -> AnyElement {
        let n = p.items.len();
        let theme = cx.theme().clone();
        let heading = if n == 1 {
            "Close this tab?".into()
        } else {
            format!("Close {n} tabs?")
        };
        let action = if p.force {
            "Close anyway".into()
        } else if n == 1 {
            "Close tab".into()
        } else {
            format!("Close {n} tabs")
        };
        let target = if n == 1 {
            self.tabs.iter().find(|t| t.id == p.items[0].id).map(|t| {
                if t.is_inprivate {
                    "InPrivate".into()
                } else {
                    line(&tab_label(t))
                }
            })
        } else {
            None
        };
        div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .p(px(17.))
            .gap(px(11.))
            .id("confirm-close-panel")
            .role(Role::AlertDialog)
            .aria_label(heading.clone())
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(heading),
            )
            .when_some(target, |d, label| {
                d.child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(label),
                )
            })
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(theme.muted_foreground)
                    .child(p.warning()),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .pt(px(3.))
                    .child(
                        Button::new("keep-tabs")
                            .small()
                            .outline()
                            .label("Cancel")
                            .when(!p.selected, |b| b.primary())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.dismiss_panel(window, cx);
                            })),
                    )
                    .child(
                        Button::new("confirm-close")
                            .small()
                            .outline()
                            .label(action)
                            .when(p.selected, |b| b.danger())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.accept_close(window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Candidate, Scope, TabId, Uuid, in_scope};

    #[test]
    fn a_close_confirmation_only_covers_the_exact_tasks_seen() {
        let visible = Candidate {
            id: TabId(4),
            document: 2,
            epoch: Uuid::new_v4(),
            pinned: false,
            agent: true,
            turns: vec![Uuid::new_v4()],
            download: false,
            private: false,
        };
        assert!(visible.busy());
        let mut current = visible.clone();
        current.turns[0] = Uuid::new_v4();
        assert_ne!(current, visible);
        current.turns = visible.turns.clone();
        current.turns.push(Uuid::new_v4());
        assert_ne!(current, visible);
    }

    #[test]
    fn context_scopes_always_use_the_clicked_anchor() {
        for (scope, expected) in [
            (Scope::One, vec![2]),
            (Scope::Others, vec![0, 1, 3, 4]),
            (Scope::Left, vec![0, 1]),
            (Scope::Right, vec![3, 4]),
        ] {
            let ids: Vec<_> = (0..5).filter(|&i| in_scope(scope, 2, i)).collect();
            assert_eq!(ids, expected);
        }
    }
}
