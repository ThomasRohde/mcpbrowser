//! The Agents surface is a projection of session state. Actions target a stable
//! tab ID, including when a new approval changes the order under the pointer.
use super::*;
use gpui_kit::component::{FocusTrapElement as _, scroll::ScrollableElement as _};
use std::{cell::Cell, rc::Rc, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Activity {
    Connecting,
    Queued,
    Working,
    Approval,
    Paused,
    Completed,
    Failed,
    Cancelled,
    Interrupted,
    Idle,
}

impl Activity {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Connecting => "Connecting",
            Self::Queued => "Queued",
            Self::Working => "Working",
            Self::Approval => "Waiting for approval",
            Self::Paused => "Paused",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
            Self::Interrupted => "Interrupted",
            Self::Idle => "Idle",
        }
    }

    fn review(self) -> bool {
        matches!(self, Self::Approval | Self::Paused)
    }

    fn running(self) -> bool {
        matches!(self, Self::Connecting | Self::Working)
    }

    fn stoppable(self) -> bool {
        self.running() || self.review() || self == Self::Queued
    }

    fn glyph(self, cx: &App) -> (IconName, Hsla) {
        let theme = cx.theme();
        match self {
            Self::Connecting => (IconName::Loader, theme.primary),
            Self::Queued => (IconName::Clock, theme.muted_foreground),
            Self::Working => (IconName::LoaderCircle, theme.primary),
            Self::Approval => (IconName::CircleAlert, theme.warning),
            Self::Paused => (IconName::CirclePause, theme.warning),
            Self::Completed => (IconName::CircleCheck, theme.success),
            Self::Failed => (IconName::CircleX, theme.danger),
            Self::Cancelled => (IconName::Square, theme.muted_foreground),
            Self::Interrupted => (IconName::TriangleAlert, theme.warning),
            Self::Idle => (IconName::Bot, theme.muted_foreground),
        }
    }
}

pub(super) struct AgentRow {
    pub id: TabId,
    pub state: Activity,
    pub provider: String,
    pub summary: String,
    pub elapsed: Duration,
    pub unread: bool,
    pub retryable: bool,
}

#[derive(Default)]
struct Counts {
    running: usize,
    queued: usize,
    review: usize,
    failed: usize,
    unread: usize,
}

impl Counts {
    fn from_states(states: impl Iterator<Item = Activity>) -> Self {
        let mut counts = Self::default();
        for state in states {
            match state {
                Activity::Connecting | Activity::Working => counts.running += 1,
                Activity::Approval | Activity::Paused => counts.review += 1,
                Activity::Queued => counts.queued += 1,
                Activity::Failed | Activity::Interrupted => counts.failed += 1,
                Activity::Completed => counts.unread += 1,
                _ => {}
            }
        }
        counts
    }

    fn live(&self) -> usize {
        self.running + self.queued + self.review
    }

    fn summary(&self) -> String {
        let mut parts = vec![format!("{} running", self.running)];
        if self.review > 0 {
            parts.push(format!("{} to review", self.review));
        }
        if self.queued > 0 {
            parts.push(format!("{} queued", self.queued));
        }
        parts.join(" · ")
    }
}

// Focus handles live only while the flyout is open. Tab and Shift+Tab reach
// every control, while the arrow keys move between primary actions.
struct RowFocus {
    group: FocusHandle,
    visit: FocusHandle,
}

pub(super) struct Overview {
    open: bool,
    confirm_stop: bool,
    trigger: FocusHandle,
    focus: FocusHandle,
    cancel: FocusHandle,
    rows: HashMap<TabId, RowFocus>,
    scroll: ScrollHandle,
    // Insets from the top and right of the window, measured on the trigger.
    anchor: Rc<Cell<Point<Pixels>>>,
    clock: Option<Task<()>>,
    phase: u8,
}

impl Overview {
    pub(super) fn new(cx: &mut Context<BrowserApp>) -> Self {
        Self {
            open: false,
            confirm_stop: false,
            trigger: cx.focus_handle(),
            focus: cx.focus_handle(),
            cancel: cx.focus_handle(),
            rows: HashMap::new(),
            scroll: ScrollHandle::new(),
            anchor: Rc::new(Cell::new(point(px(12.), px(76.)))),
            clock: None,
            phase: 0,
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    fn focus_row(&self, id: TabId, index: usize, window: &mut Window, cx: &mut App) {
        if let Some(row) = self.rows.get(&id) {
            self.scroll.scroll_to_item(index);
            row.visit.focus(window, cx);
        }
    }
}

fn elapsed_label(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {:02}m", seconds / 3600, seconds / 60 % 60)
    }
}

fn short_line(value: &str) -> String {
    truncate_str(value, 180)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// The overview is visible from every tab. Never project a private page's
// title, address or favicon into the rest of the window.
fn row_title(tab: &TabState) -> String {
    if tab.is_inprivate {
        return format!("InPrivate tab {}", tab.id.0);
    }
    let title = tab.title.trim();
    if !title.is_empty()
        && title != tab.url
        && !title.starts_with("https://")
        && !title.starts_with("http://")
    {
        return short_line(title);
    }
    reqwest::Url::parse(&tab.url)
        .ok()
        .and_then(|url| url.host_str().map(short_line))
        .unwrap_or_else(|| format!("Tab {}", tab.id.0))
}

impl BrowserApp {
    pub(super) fn toggle_agents_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overview.open {
            return self.close_agents_overview(window, cx);
        }
        self.clear_hint(cx);
        self.dismiss_panel(window, cx);
        self.overview.open = true;
        self.close_command_palette(window, cx);
        self.close_omnibox_dropdown(cx);
        if let Some(host) = &self.webview_host {
            host.focus_host_window();
        }
        self.sync_viewport_visibility();

        let rows = self.agent_rows();
        self.overview.rows = rows
            .iter()
            .map(|row| {
                (
                    row.id,
                    RowFocus {
                        group: cx.focus_handle(),
                        visit: cx.focus_handle(),
                    },
                )
            })
            .collect();
        if let Some(first) = rows.first() {
            self.overview.focus_row(first.id, 0, window, cx);
        } else {
            self.overview.focus.focus(window, cx);
        }

        self.sync_activity_clock(cx);
        cx.notify();
    }

    fn needs_activity_clock(&self, cx: &App) -> bool {
        self.agents.sessions.iter().any(|(&id, session)| {
            if self.overview.open {
                session.busy() || (session.handle.is_some() && session.connected.is_none())
            } else {
                !cx.reduce_motion() && self.session_state(id).running()
            }
        })
    }

    // One one-second wakeup for all visible spinners and elapsed labels. A
    // continuous GPUI animation would request frames even between its steps.
    pub(super) fn sync_activity_clock(&mut self, cx: &mut Context<Self>) {
        if self.overview.clock.is_some() || !self.needs_activity_clock(cx) {
            return;
        }
        self.overview.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let keep = this.update(cx, |app, cx| {
                    if !app.needs_activity_clock(cx) {
                        app.overview.clock = None;
                        return false;
                    }
                    app.overview.phase = (app.overview.phase + 1) % 4;
                    cx.notify();
                    true
                });
                if !keep.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    pub(super) fn close_agents_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.overview.open {
            return;
        }
        self.overview.open = false;
        self.overview.confirm_stop = false;
        self.overview.trigger.focus(window, cx);
        self.overview.rows.clear();
        self.sync_viewport_visibility();
        cx.notify();
    }

    fn navigate_agent_rows(
        &self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        if event.keystroke.modifiers.modified() || !matches!(key, "up" | "down" | "home" | "end") {
            return;
        }
        let rows = self.agent_rows();
        if rows.is_empty() {
            return;
        }
        let current = rows.iter().position(|row| {
            self.overview
                .rows
                .get(&row.id)
                .is_some_and(|r| r.group.contains_focused(window, cx))
        });
        let last = rows.len() - 1;
        let next = match key {
            "home" => 0,
            "end" => last,
            "up" => current.map_or(last, |i| i.saturating_sub(1)),
            _ => current.map_or(0, |i| (i + 1).min(last)),
        };
        window.prevent_default();
        cx.stop_propagation();
        self.overview.focus_row(rows[next].id, next, window, cx);
    }

    pub(super) fn render_agents_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // The closed toolbar needs counts only. Avoid reading or cloning any
        // conversations on streaming redraws.
        let counts = Counts::from_states(
            self.tabs
                .iter()
                .filter_map(|tab| self.agent_activity(tab.id)),
        );
        let anchor = self.overview.anchor.clone();
        let theme = cx.theme();
        let mut label = format!("Agents · {}", counts.summary());
        if counts.failed > 0 {
            label.push_str(&format!(" · {} failed or interrupted", counts.failed));
        }
        if counts.unread > 0 {
            label.push_str(&format!(" · {} unread", counts.unread));
        }
        let external = self.external_review().is_some();
        if external {
            label.push_str(" · External MCP request");
        }
        let (icon, color) = if counts.review > 0 || external {
            (IconName::BellDot, theme.warning)
        } else if counts.failed > 0 {
            (IconName::CircleX, theme.danger)
        } else if counts.running > 0 {
            (IconName::Bot, theme.primary)
        } else if counts.unread > 0 {
            (IconName::CircleCheck, theme.success)
        } else {
            (IconName::Bot, theme.muted_foreground)
        };
        let narrow = self.last_window_viewport_size.width < px(1120.);
        div()
            .flex_none()
            .on_children_prepainted(move |children, window, _| {
                if let Some(bounds) = children.first() {
                    let inset = (window.viewport_size().width - bounds.right()).max(px(8.));
                    anchor.set(point(inset, bounds.bottom() + px(6.)));
                }
            })
            .child(
                Button::new("btn-agents")
                    .small()
                    .ghost()
                    .track_focus(&self.overview.trigger)
                    .aria_expanded(self.overview.open)
                    .accessibility_label(label.clone())
                    .tooltip(format!("{label} (Ctrl+Shift+K)"))
                    .icon(Icon::new(icon).text_color(color))
                    .when(!narrow, |button| button.label("Agents"))
                    .child(
                        div()
                            .min_w(px(17.))
                            .px_1()
                            .rounded_md()
                            .text_center()
                            .text_xs()
                            .font_medium()
                            .bg(color.opacity(0.13))
                            .text_color(theme.foreground)
                            .child(counts.running.to_string()),
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| this.toggle_agents_overview(window, cx)),
                    ),
            )
    }

    pub(super) fn agent_indicator(&self, id: TabId, cx: &mut Context<Self>) -> Option<AnyElement> {
        let state = self.agent_activity(id)?;
        let (icon, color) = state.glyph(cx);
        let label = if state == Activity::Completed {
            "Agent completed · unread result".to_string()
        } else {
            format!("Agent · {}", state.label())
        };
        let glyph = Icon::new(icon).size(px(13.)).text_color(color);
        let glyph = if state.running() && !cx.reduce_motion() {
            glyph
                .transform(Transformation::rotate(percentage(
                    self.overview.phase as f32 / 4.,
                )))
                .into_any_element()
        } else {
            glyph.into_any_element()
        };
        Some(
            div()
                .id(("agent-indicator", id.0 as usize))
                .role(Role::Status)
                .aria_label(label.clone())
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                })
                .flex_none()
                .size(px(13.))
                .child(glyph)
                .into_any_element(),
        )
    }

    fn agent_overview_row(
        &self,
        row: AgentRow,
        tab: &TabState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let id = row.id;
        let focus = self.overview.rows.get(&id);
        let title = row_title(tab);
        let summary = short_line(&row.summary);
        let (icon, color) = row.state.glyph(cx);
        let state = if row.state == Activity::Completed && row.unread {
            "Completed · Unread"
        } else {
            row.state.label()
        };
        let duration = elapsed_label(row.elapsed);
        let description = format!(
            "{title} · {} · {state} · {duration} · {summary}",
            row.provider
        );
        let visit = if row.state.review() {
            format!("Review {} on {title}", row.provider)
        } else {
            format!("Visit {title}")
        };
        let stop = row.state.stoppable();
        let (secondary, secondary_icon) = if stop {
            (
                format!("Stop {} on {title}", row.provider),
                IconName::Square,
            )
        } else {
            (
                format!("Dismiss {title} from Agents and keep the chat"),
                IconName::X,
            )
        };

        let favicon = tab.favicon.as_ref().filter(|_| !tab.is_inprivate);
        let heading = div()
            .flex()
            .items_center()
            .gap_2()
            .h(px(20.))
            .when_some(favicon, |d, favicon| {
                d.child(img(favicon.clone()).flex_none().size(px(16.)).rounded_sm())
            })
            .when(favicon.is_none(), |d| {
                let icon = if tab.is_inprivate {
                    IconName::EyeOff
                } else if webview_host::canvas::is_canvas(&tab.url) {
                    IconName::Compass
                } else {
                    IconName::Globe
                };
                d.child(
                    Icon::new(icon)
                        .size(px(16.))
                        .text_color(theme.muted_foreground),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_medium()
                    .child(title.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .max_w(px(144.))
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(row.provider),
            );
        let actions = div()
            .flex()
            .items_center()
            .gap_1()
            .h(px(24.))
            .pl(px(24.))
            .child(Icon::new(icon).size(px(13.)).text_color(color))
            .child(div().truncate().child(state))
            .child(
                div()
                    .flex_none()
                    .text_color(theme.muted_foreground)
                    .child(format!("· {duration}")),
            )
            .child(div().flex_1())
            .when(row.retryable && !stop, |actions| {
                actions.child(
                    Button::new("retry-agent")
                        .xsmall()
                        .ghost()
                        .label("Retry")
                        .icon(IconName::RotateCcw)
                        .accessibility_label(format!("Retry task on {title}"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_agents_overview(window, cx);
                            this.retry_agent(id, window, cx);
                        })),
                )
            })
            .child(
                Button::new("visit-agent")
                    .xsmall()
                    .ghost()
                    .icon(IconName::ArrowUpRight)
                    .when_some(focus, |button, focus| button.track_focus(&focus.visit))
                    .when(row.state.review(), |button| {
                        button.primary().label("Review")
                    })
                    .accessibility_label(visit.clone())
                    .tooltip(visit)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_agents_overview(window, cx);
                        this.visit_agent(id, window, cx);
                    })),
            )
            .child(
                Button::new(if stop { "stop-agent" } else { "dismiss-agent" })
                    .xsmall()
                    .ghost()
                    .icon(secondary_icon)
                    .tooltip(secondary)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.overview.confirm_stop = false;
                        if stop {
                            this.stop_agent(id, window, cx);
                        } else {
                            this.dismiss_agent(id, window, cx);
                        }
                        // A stopped session can move to the bottom. Keep the
                        // user in the list even when the clicked button is gone.
                        let rows = this.agent_rows();
                        if let Some(ix) = rows.iter().position(|row| row.id == id) {
                            this.overview.focus_row(id, ix, window, cx);
                        } else if let Some(first) = rows.first() {
                            this.overview.focus_row(first.id, 0, window, cx);
                        } else {
                            this.overview.focus.focus(window, cx);
                        }
                        cx.notify();
                    })),
            );

        div()
            .id(("agent-row", id.0 as usize))
            .role(Role::ListItem)
            .aria_label(description)
            .when_some(focus, |d, focus| d.track_focus(&focus.group))
            .h(px(ROW_HEIGHT))
            .flex_none()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(1.))
            .px_3()
            .text_xs()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(theme.secondary.opacity(0.65)))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.close_agents_overview(window, cx);
                this.visit_agent(id, window, cx);
            }))
            .child(heading)
            .child(
                div()
                    .h(px(17.))
                    .pl(px(24.))
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(summary),
            )
            .child(actions)
    }

    fn agent_overview_footer(&self, count: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let confirming = self.overview.confirm_stop && count > 0;
        div()
            .flex_none()
            .flex()
            .items_center()
            .h(px(44.))
            .px_3()
            .gap_2()
            .border_t_1()
            .border_color(theme.border)
            .text_xs()
            .when(!confirming, |footer| {
                footer
                    .child(div().flex_1().text_color(theme.muted_foreground).child(
                        if self.settings.dock.width < 376. {
                            "↑ ↓ Navigate"
                        } else {
                            "↑ ↓ Navigate    Enter Open"
                        },
                    ))
                    .child(
                        Button::new("stop-all-agents")
                            .small()
                            .ghost()
                            .label("Stop all agents")
                            .disabled(count == 0)
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.overview.confirm_stop = true;
                                // A second Enter or click must never confirm by accident.
                                this.overview.cancel.focus(window, cx);
                                cx.notify();
                            })),
                    )
            })
            .when(confirming, |footer| {
                let prompt = if self.settings.dock.width < 400. {
                    format!("Stop {count}?")
                } else if count == 1 {
                    "Stop 1 task and keep its chat?".to_string()
                } else {
                    format!("Stop {count} tasks and keep their chats?")
                };
                footer
                    .child(div().flex_1().truncate().child(prompt))
                    .child(
                        Button::new("confirm-stop-all")
                            .small()
                            .danger()
                            .label("Stop all")
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.overview.confirm_stop = false;
                                this.stop_all_agents(window, cx);
                                this.overview.focus.focus(window, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("cancel-stop-all")
                            .small()
                            .ghost()
                            .track_focus(&self.overview.cancel)
                            .label("Keep running")
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.overview.confirm_stop = false;
                                this.overview.focus.focus(window, cx);
                                cx.notify();
                            })),
                    )
            })
    }

    // GPUI cannot paint on top of a child HWND. With the inspector closed,
    // borrow just enough horizontal space until the popover is dismissed.
    // The user's saved panel width and open/closed state remain untouched.
    pub(super) fn overview_reserve(&self) -> Option<Pixels> {
        if self.inspector_open || !self.overview.open || self.active_tab_is_new_tab() {
            return None;
        }
        let width: f32 = self.last_window_viewport_size.width.into();
        reserved_width(width).map(px)
    }

    pub(super) fn render_agents_overview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let rows = self.agent_rows();
        let counts = Counts::from_states(rows.iter().map(|row| row.state));
        let anchor = self.overview.anchor.get();
        let viewport = self.last_window_viewport_size;
        // Keep the native browser fully visible when the dock can host the
        // flyout. WebView2 child HWNDs otherwise paint over GPUI overlays.
        let space = if self.inspector_open {
            px(DockLayout::fit_width(
                self.settings.dock.width,
                viewport.width.into(),
            ))
        } else {
            self.overview_reserve().unwrap_or(viewport.width)
        };
        let width = px(FLYOUT_WIDTH).min(space - px(16.));
        let right = anchor.x.min((space - width - px(8.)).max(px(8.)));
        let external = self.external_review();
        let chrome = if external.is_some() { 152. } else { 112. };
        let available = (viewport.height - anchor.y - px(chrome)).max(px(ROW_HEIGHT));
        let list_height = px(ROW_HEIGHT * rows.len().min(6) as f32).min(available);
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .px_3()
            .h(px(42.))
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .child(div().flex_1().font_semibold().text_sm().child("Agents"))
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(counts.summary()),
            )
            .child(
                Button::new("close-agents")
                    .xsmall()
                    .ghost()
                    .icon(IconName::X)
                    .tooltip("Close Agents (Esc)")
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_agents_overview(window, cx);
                    })),
            );
        let empty = rows.is_empty();
        let body = if empty {
            div()
                .flex()
                .flex_col()
                .p_4()
                .gap_1()
                .text_sm()
                .child("No agents to show")
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Open the Agent panel with Ctrl+I and send a prompt in any tab."),
                )
                .into_any_element()
        } else {
            let tabs: HashMap<_, _> = self.tabs.iter().map(|tab| (tab.id, tab)).collect();
            let list = div()
                .id("agent-list")
                .role(Role::List)
                .aria_label("Agent sessions")
                .h(px(0.))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.overview.scroll)
                .children(rows.into_iter().filter_map(|row| {
                    let tab = *tabs.get(&row.id)?;
                    Some(self.agent_overview_row(row, tab, cx).into_any_element())
                }));
            div()
                .relative()
                .flex()
                .flex_col()
                .h(list_height)
                .mx_1()
                .my_1()
                .child(list)
                .vertical_scrollbar(&self.overview.scroll)
                .into_any_element()
        };

        let card = div()
            .id("agents-overview")
            .role(Role::Dialog)
            .aria_label("Agents")
            .w(width)
            .flex()
            .flex_col()
            .bg(theme.popover)
            .text_color(theme.foreground)
            .rounded_lg()
            .shadow_lg()
            .border_1()
            .border_color(theme.border)
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|this, event, window, cx| {
                this.navigate_agent_rows(event, window, cx);
            }))
            .child(header)
            .when_some(external, |d, id| {
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(px(40.))
                        .px_3()
                        .gap_2()
                        .text_xs()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .child(format!("External MCP · Tab {}", id.0)),
                        )
                        .child(
                            Button::new("review-external")
                                .small()
                                .primary()
                                .label("Review")
                                .accessibility_label("Review external MCP request")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    if this.external_review() != Some(id) {
                                        return;
                                    }
                                    this.close_agents_overview(window, cx);
                                    this.switch_tab(id, window, cx);
                                    this.show_agent_panel();
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(body)
            .when(!empty, |d| {
                d.child(self.agent_overview_footer(counts.live(), cx))
            })
            .focus_trap("agents-flyout", &self.overview.focus);

        div()
            .id("agents-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .when(
                !self.inspector_open && self.overview_reserve().is_none(),
                |d| d.bg(black().opacity(0.09)),
            )
            .flex()
            .items_start()
            .justify_end()
            .pr(right)
            .pt(anchor.y)
            .on_click(cx.listener(|this, _, window, cx| this.close_agents_overview(window, cx)))
            .child(card)
    }
}

const FLYOUT_WIDTH: f32 = 432.;
const ROW_HEIGHT: f32 = 72.;

fn reserved_width(viewport: f32) -> Option<f32> {
    (viewport >= 640.).then(|| DockLayout::fit_width(FLYOUT_WIDTH + 32., viewport))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn collapsed_inspector_keeps_native_page_visible_when_space_permits() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for pixels in [1280., 1920., 2560.] {
                let viewport = pixels / scale;
                let width = reserved_width(viewport).unwrap();
                assert!((320.0..=464.0).contains(&width));
                assert!(viewport - width >= 320.);
            }
        }
        assert!(reserved_width(639.).is_none());
    }

    #[::core::prelude::v1::test]
    fn overview_counts_separate_work_from_waiting_and_finished_tasks() {
        use Activity::*;
        let counts = Counts::from_states(
            [
                Connecting,
                Working,
                Queued,
                Approval,
                Paused,
                Completed,
                Failed,
                Interrupted,
                Idle,
                Cancelled,
            ]
            .into_iter(),
        );
        assert_eq!(counts.summary(), "2 running · 2 to review · 1 queued");
        assert_eq!(counts.failed, 2);
        assert_eq!(counts.unread, 1);
        assert_eq!(counts.live(), 5);
        assert!(
            [Connecting, Working, Queued, Approval, Paused]
                .into_iter()
                .all(Activity::stoppable)
        );
        assert!(
            [Completed, Cancelled, Failed, Interrupted, Idle]
                .into_iter()
                .all(|s| !s.stoppable())
        );
    }

    #[::core::prelude::v1::test]
    fn overview_titles_do_not_reveal_private_pages_or_query_parameters() {
        let mut tab = TabState::new(TabId(7), "https://example.test/work?secret=hidden".into());
        tab.title = tab.url.clone();
        assert_eq!(row_title(&tab), "example.test");
        tab.title = "My private page".into();
        tab.is_inprivate = true;
        assert_eq!(row_title(&tab), "InPrivate tab 7");
    }

    #[::core::prelude::v1::test]
    fn elapsed_time_and_summary_fit_a_single_overview_line() {
        assert_eq!(elapsed_label(Duration::from_secs(59)), "59s");
        assert_eq!(elapsed_label(Duration::from_secs(60)), "1m 00s");
        assert_eq!(elapsed_label(Duration::from_secs(3662)), "1h 01m");
        assert_eq!(short_line("  Find\nthe \tanswer. "), "Find the answer.");
        assert_eq!(short_line(&"😀".repeat(300)).chars().count(), 181);
    }
}
