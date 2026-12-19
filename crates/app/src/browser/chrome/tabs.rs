//! The strip owns geometry, never page ownership. The scroll view includes only
//! the tabs that move. The fixed pins and the scroll view share one insertion map.
use super::*;
use gpui_kit::component::spinner::Spinner;

const MIN: f32 = 116.;
const MAX: f32 = 214.;
const PIN: f32 = 38.;
const GAP: f32 = 2.;
const PLUS: f32 = 31.;
const STEP: f32 = 24.;

#[derive(Default)]
pub(super) struct Strip {
    available: f32,
    // Preserve the next close target under the pointer until it leaves.
    hold: Option<HeldWidth>,
    scrolling: bool,
    frozen: usize,
    step: f32,
}

#[derive(Clone, Copy)]
struct HeldWidth {
    normal: f32,
    scrolling: bool,
    before: usize,
}

#[derive(Debug)]
struct Layout {
    normal: f32,
    width: f32,
    scroll: bool,
    frozen: usize,
}
impl Layout {
    fn moving_width(&self) -> f32 {
        self.width - self.frozen as f32 * (PIN + GAP)
    }
}
fn fit(available: f32, count: usize, pins: usize, hold: Option<HeldWidth>) -> Layout {
    let ordinary = count.saturating_sub(pins);
    let room = (available - PLUS).max(MIN);
    let fixed = pins as f32 * PIN + count.saturating_sub(1) as f32 * GAP;
    let adaptive = ((room - fixed) / ordinary.max(1) as f32).clamp(MIN, MAX);
    let mut normal = hold.map_or(adaptive, |old| old.normal);
    let total = fixed + normal * ordinary as f32;
    let scroll = total > room + 0.1 || hold.is_some_and(|old| old.scrolling);
    let width = if scroll { room - 2. * STEP } else { total };
    let remaining = width - pins as f32 * (PIN + GAP);
    // Keep a useful set of pinned tabs in place. If pins themselves would
    // crowd out the scrolling lane, let all tabs move as one strip instead.
    let frozen = if scroll && remaining >= 2. * MIN + GAP {
        pins
    } else {
        0
    };
    if scroll && pins == frozen && hold.is_none() {
        let fit = ((remaining + GAP) / (MIN + GAP)).floor().max(1.);
        normal = ((remaining + GAP) / fit - GAP).min(MAX);
    }
    Layout {
        normal,
        width,
        scroll,
        frozen,
    }
}
impl Strip {
    pub(super) fn fixed(&self) -> usize {
        self.frozen
    }
    pub(super) fn pin_slot(&self, scroll: &ScrollHandle, x: Pixels) -> (usize, Pixels) {
        let first = scroll.bounds().left() - px(STEP + self.frozen as f32 * (PIN + GAP));
        let index =
            ((f32::from(x - first) / (PIN + GAP)).round().max(0.) as usize).min(self.frozen);
        (index, first + px(index as f32 * (PIN + GAP)))
    }
    pub(super) fn tab_left(&self, scroll: &ScrollHandle, index: usize) -> Pixels {
        if index < self.frozen {
            return scroll.bounds().left() - px(STEP + (self.frozen - index) as f32 * (PIN + GAP));
        }
        scroll
            .bounds_for_item(index - self.frozen)
            .map(|b| b.left() + scroll.offset().x)
            .unwrap_or_else(|| scroll.bounds().left())
            .max(scroll.bounds().left())
            .min(scroll.bounds().right())
    }
}

impl BrowserApp {
    pub(super) fn tab_activity(&self, tab: &TabState) -> Option<&'static str> {
        if let Some(state) = self.agent_activity(tab.id) {
            return Some(match state {
                Activity::Working => "Agent working",
                Activity::Completed => "Agent finished · unread",
                Activity::Approval => "Approval needed",
                _ => state.label(),
            });
        }
        if tab.pending_hitl.is_some()
            || self
                .pending_approvals
                .iter()
                .any(|a| a.tab_id == tab.id && !a.action.is_abandoned())
        {
            Some("Approval needed")
        } else if self.working_on(tab.id) || tab.in_flight_call_id.is_some() {
            Some("In use by a tool or attached agent")
        } else if !tab.is_inprivate
            && self
                .agents
                .sessions
                .get(&tab.id)
                .is_some_and(|s| !s.entries.is_empty())
        {
            Some("Agent conversation")
        } else {
            None
        }
    }

    pub(super) fn tab_icon(&self, tab: &TabState, cx: &App) -> AnyElement {
        if tab.loading && tab.creation_error.is_none() {
            return Spinner::new()
                .xsmall()
                .color(cx.theme().primary)
                .into_any_element();
        }
        if tab.is_inprivate {
            return Icon::new(IconName::Shield)
                .text_color(cx.theme().primary)
                .size(px(16.))
                .into_any_element();
        }
        if tab.is_new_tab() {
            return Icon::new(IconName::Globe)
                .size(px(15.))
                .text_color(cx.theme().muted_foreground)
                .into_any_element();
        }
        if self.is_favorites_tab(tab) {
            return Icon::new(IconName::Star)
                .size(px(15.))
                .text_color(cx.theme().primary)
                .into_any_element();
        }
        bar::site_icon(
            tab.favicon
                .clone()
                .or_else(|| self.favicons.image_for_url(&tab.url)),
            &tab.url,
            cx,
        )
    }

    // Only assemble this (including domain parsing) for the actual hovered tab.
    fn tab_hint(&mut self, id: TabId, hover: bool, window: &mut Window, cx: &mut Context<Self>) {
        let key = format!("tab-{}", id.0);
        if !hover {
            self.chrome_hint(&key, false, "", "", 36., window, cx);
            return;
        }
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        let title = if t.is_inprivate {
            "InPrivate tab".to_owned()
        } else {
            t.title.clone()
        };
        let mut detail = Vec::new();
        if !t.is_inprivate && !t.is_new_tab() {
            detail.push(self.tab_domain(&t.url));
        }
        if t.pinned {
            detail.push("Pinned".into());
        }
        if t.is_muted {
            detail.push("Muted".into());
        } else if t.is_playing_audio {
            detail.push("Playing audio".into());
        }
        if t.loading {
            detail.push("Loading".into());
        }
        if !t.is_inprivate {
            if let Some(state) = self.tab_activity(t) {
                detail.push(state.into());
            }
            match t.tools.len() {
                0 => {}
                1 => detail.push("1 site tool".into()),
                n => detail.push(format!("{n} site tools")),
            }
        }
        if detail.is_empty() {
            detail.push(
                if t.is_inprivate {
                    "Private browsing"
                } else {
                    "Ternlet"
                }
                .into(),
            );
        }
        self.chrome_hint(&key, true, &title, &detail.join("   ·   "), 36., window, cx);
    }

    pub(super) fn tab_domain(&self, url: &str) -> String {
        if url == NEW_TAB_URL {
            "New tab".into()
        } else if playground_server::persistent_url(url, &self.playground_url)
            == playground_server::PLAYGROUND_ALIAS
        {
            "WebMCP Playground".into()
        } else if favorites::is_favorites_url(url, &self.favorites_base_url) {
            "Favorites".into()
        } else if webview_host::canvas::is_canvas(url) {
            "Canvas".into()
        } else if url.starts_with("file:") {
            "Local file".into()
        } else {
            favorites::host_of(url)
        }
    }

    fn step_tabs(&mut self, delta: f32, cx: &mut Context<Self>) {
        let scroll = &self.tab_strip_scroll;
        let old = scroll.offset();
        let x = (old.x + px(delta)).min(px(0.)).max(-scroll.max_offset().x);
        if x != old.x {
            scroll.set_offset(point(x, old.y));
            self.clear_hint(cx);
            cx.notify();
        }
    }

    pub(super) fn align_dragged_strip(&mut self, cx: &mut Context<Self>) {
        let strip = &self.chrome.strip;
        if strip.scrolling
            && strip.step > 0.
            && self.tabs.iter().take_while(|t| t.pinned).count() == strip.frozen
        {
            let x = f32::from(self.tab_strip_scroll.offset().x);
            self.step_tabs((x / strip.step).round() * strip.step - x, cx);
        }
    }

    fn close_from_strip(
        &mut self,
        id: TabId,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.iter().any(|t| t.id == id && !t.pinned) {
            self.chrome.strip.hold = Some(HeldWidth {
                normal: width,
                scrolling: self.chrome.strip.scrolling,
                before: self.tabs.len(),
            });
        }
        self.clear_hint(cx);
        self.close_tab(id, window, cx);
    }

    pub(super) fn tab_audio_control(
        &self,
        tab: &TabState,
        context: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let muted = tab.is_muted;
        let id = tab.id;
        let label = if muted { "Unmute tab" } else { "Mute tab" };
        div()
            .id((context, id.0 as usize))
            .role(Role::Button)
            .aria_label(label)
            .size(px(21.))
            .rounded(px(5.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .hover(|s| s.bg(theme.foreground.opacity(0.13)))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.clear_hint(cx);
                this.toggle_tab_mute(id, cx);
            }))
            .child(
                Icon::new(if muted {
                    IconName::VolumeX
                } else {
                    IconName::Volume2
                })
                .size(px(14.))
                .text_color(if muted {
                    theme.muted_foreground
                } else {
                    theme.primary
                }),
            )
            .into_any_element()
    }

    fn strip_tab(
        &self,
        tab: &TabState,
        width: f32,
        separator: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let id = tab.id;
        let active = id == self.active_tab_id;
        let pinned = tab.pinned;
        let audio = tab.is_muted || tab.is_playing_audio;
        let replace_icon = audio && (pinned || width < 142.);
        let activity = self.tab_activity(tab);
        let indicator = self.agent_indicator(id, cx);
        let (pin_indicator, regular_indicator) = if pinned {
            (indicator, None)
        } else {
            (None, indicator)
        };
        let status_dot = activity.filter(|note| {
            pin_indicator.is_none() && regular_indicator.is_none() && *note != "Agent conversation"
        });
        let accent = if tab.is_inprivate {
            if self.settings.dark_mode {
                rgb(0xc5acff).into()
            } else {
                rgb(0x7143ae).into()
            }
        } else {
            theme.primary
        };
        let title = line(if tab.title.trim().is_empty() {
            &tab.url
        } else {
            &tab.title
        });
        let mut label = tab_label(tab);
        if let Some(note) = activity {
            label.push_str(&format!(", {note}"));
        }
        if audio {
            label.push_str(if tab.is_muted {
                ", muted"
            } else {
                ", playing audio"
            });
        }
        div()
            .id(("tab", id.0 as usize))
            .role(Role::Tab)
            .aria_label(label)
            .aria_selected(active)
            .on_drag(drag::Payload::Tab(id), drag::ghost)
            .on_hover(
                cx.listener(move |this, hover, window, cx| this.tab_hint(id, *hover, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.tab_menu(id, e.position, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_from_strip(id, width, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.clear_hint(cx);
                this.dismiss_panel(window, cx);
                this.switch_tab(id, window, cx);
            }))
            .relative()
            .flex_none()
            .w(px(if pinned { PIN } else { width }))
            .h(px(28.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded(px(7.))
            .cursor_pointer()
            .when(pinned, |d| d.justify_center())
            .when(!pinned, |d| d.pl(px(9.)).pr(px(4.)))
            .when(active, |d| {
                d.bg(if self.settings.dark_mode {
                    theme.foreground.opacity(0.135)
                } else {
                    theme.popover
                })
                .shadow_sm()
                .font_weight(FontWeight::MEDIUM)
            })
            .when(!active, |d| {
                d.when(pinned, |d| d.bg(theme.foreground.opacity(0.055)))
                    .hover(|s| s.bg(theme.foreground.opacity(0.09)))
            })
            .when(active, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(8.))
                        .right(px(8.))
                        .bottom_0()
                        .h(px(2.))
                        .rounded_full()
                        .bg(accent),
                )
            })
            .when(separator && !active && !pinned, |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(-1.))
                        .h(px(14.))
                        .w(px(1.))
                        .top(px(7.))
                        .bg(theme.foreground.opacity(0.17)),
                )
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(if replace_icon { 21. } else { 16. }))
                    .h(px(20.))
                    .child(if replace_icon {
                        self.tab_audio_control(tab, "strip-mute", cx)
                    } else {
                        self.tab_icon(tab, cx)
                    })
                    .when(pinned, |d| {
                        d.child(
                            div()
                                .absolute()
                                .right(px(-7.))
                                .top(px(-1.))
                                .rounded_full()
                                .size(px(10.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(theme.background)
                                .child(
                                    Icon::new(IconName::Pin)
                                        .size(px(8.))
                                        .text_color(theme.foreground),
                                ),
                        )
                    })
                    .when_some(pin_indicator, |d, icon| {
                        d.child(
                            div()
                                .absolute()
                                .bottom(px(-3.))
                                .left(px(-9.))
                                .rounded_full()
                                .bg(theme.background)
                                .child(icon),
                        )
                    })
                    .when_some(status_dot, |d, note| {
                        d.child(
                            div()
                                .absolute()
                                .bottom(px(-1.))
                                .right(px(-3.))
                                .size(px(8.))
                                .rounded_full()
                                .border_1()
                                .border_color(theme.background)
                                .bg(if note == "Approval needed" {
                                    theme.warning
                                } else {
                                    theme.primary
                                }),
                        )
                    }),
            )
            .children(regular_indicator)
            .when(!pinned, |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(if active {
                            theme.foreground
                        } else {
                            theme.foreground.opacity(0.86)
                        })
                        .child(title),
                )
                .when(audio && !replace_icon, |d| {
                    d.child(self.tab_audio_control(tab, "strip-mute", cx))
                })
                .child(
                    div()
                        .id(("close-tab", id.0 as usize))
                        .role(Role::Button)
                        .aria_label("Close tab")
                        .size(px(21.))
                        .rounded(px(5.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|s| s.bg(theme.foreground.opacity(0.14)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_from_strip(id, width, window, cx);
                        }))
                        .child(Icon::new(IconName::X).size(px(13.)).text_color(if active {
                            theme.foreground
                        } else {
                            theme.muted_foreground
                        })),
                )
            })
            .into_any_element()
    }

    fn scroll_button(&self, previous: bool, cx: &mut Context<Self>) -> AnyElement {
        let (key, icon, label, sign) = if previous {
            ("tab-left", IconName::ChevronLeft, "Scroll tabs left", 1.)
        } else {
            (
                "tab-right",
                IconName::ChevronRight,
                "Scroll tabs right",
                -1.,
            )
        };
        div()
            .flex_none()
            .w(px(STEP))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Button::new(key)
                    .xsmall()
                    .ghost()
                    .icon(icon)
                    .tooltip(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let step = this.chrome.strip.step.max(PIN + GAP);
                        let page =
                            (f32::from(this.tab_strip_scroll.bounds().size.width) / step).round();
                        let x = f32::from(this.tab_strip_scroll.offset().x);
                        let next = ((x / step).round() + sign * (page - 1.).max(1.)) * step;
                        this.step_tabs(next - x, cx);
                    })),
            )
            .into_any_element()
    }

    pub(in crate::browser) fn render_title_bar(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_dark = self.settings.dark_mode;
        let profile_name = self.profile_name.clone();
        let update_badge = self
            .available_update
            .as_ref()
            .filter(|r| {
                self.settings.auto_update.skipped_version.as_deref() != Some(r.tag_name.as_str())
            })
            .map(|r| (r.tag_name.clone(), self.update_action(r)));
        let pins = self.tabs.iter().take_while(|t| t.pinned).count();
        let available = self.chrome.strip.available;
        let width = f32::from(self.last_window_viewport_size.width);
        let compact = width < 960.;
        // A new tab cancels a held target, even if the pointer never left.
        if self
            .chrome
            .strip
            .hold
            .is_some_and(|h| self.tabs.len() > h.before)
        {
            self.chrome.strip.hold = None;
        }
        let layout = fit(
            if available > 0. {
                available
            } else {
                width - 354.
            },
            self.tabs.len(),
            pins,
            self.chrome.strip.hold,
        );
        self.chrome.strip.scrolling = layout.scroll;
        self.chrome.strip.frozen = layout.frozen;
        self.chrome.strip.step = layout.normal + GAP;
        // Reveal only on a real selection/order/geometry change. A streaming
        // agent or animated spinner must never undo a manual scroll.
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.id == self.active_tab_id)
        {
            let state = (index, self.tabs.len(), px(layout.moving_width()));
            if self.last_tab_layout != Some(state) {
                if self.chrome.strip.hold.is_none()
                    || self.last_tab_layout.is_none_or(|old| old.0 != index)
                {
                    if let Some(item) = index.checked_sub(layout.frozen) {
                        self.tab_strip_scroll.scroll_to_item(item);
                    }
                }
                self.last_tab_layout = Some(state);
            }
        }
        let tabs = div()
            .id("browser-tabs")
            .role(Role::TabList)
            .aria_label("Browser tabs")
            .flex_none()
            .w(px(layout.moving_width()))
            .overflow_x_scroll()
            .track_scroll(&self.tab_strip_scroll)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(|this, hover: &bool, _, cx| {
                if !*hover && this.chrome.strip.hold.take().is_some() {
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let delta = e.delta.pixel_delta(px(36.));
                if delta.y.abs() > delta.x.abs() {
                    this.step_tabs(f32::from(delta.y), cx);
                    cx.stop_propagation();
                }
            }))
            .flex()
            .items_center()
            .gap(px(GAP))
            .children(
                self.tabs
                    .iter()
                    .enumerate()
                    .skip(layout.frozen)
                    .map(|(i, tab)| {
                        self.strip_tab(
                            tab,
                            layout.normal,
                            self.tabs
                                .get(i + 1)
                                .is_some_and(|next| next.id != self.active_tab_id),
                            cx,
                        )
                    }),
            );
        // Measure the slot after layout. The strip can't contribute an
        // intrinsic width to the titlebar or crowd out the caption buttons.
        let weak = cx.weak_entity();
        let measure = gpui_kit::canvas(
            move |b, window, _| {
                let next = f32::from(b.size.width);
                if (available - next).abs() > 0.25 {
                    window.on_next_frame(move |_, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.chrome.strip.available = next;
                            this.chrome.strip.hold = None;
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        let strip = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(measure)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(self.chrome.drag.measure(drag::Zone::Strip))
                    .when(layout.frozen > 0, |d| {
                        d.child(
                            div()
                                .id("pinned-tabs")
                                .role(Role::TabList)
                                .aria_label("Pinned tabs")
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(GAP))
                                .pr(px(GAP))
                                .occlude()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .children(
                                    self.tabs[..layout.frozen]
                                        .iter()
                                        .map(|tab| self.strip_tab(tab, layout.normal, false, cx)),
                                ),
                        )
                    })
                    .when(layout.scroll, |d| d.child(self.scroll_button(true, cx)))
                    .child(tabs)
                    .when(layout.scroll, |d| d.child(self.scroll_button(false, cx)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(PLUS))
                            .flex()
                            .items_center()
                            .justify_center()
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                Button::new("new-tab")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Plus)
                                    .tooltip("New tab (Ctrl+T)")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_new_tab(NEW_TAB_URL.to_string(), window, cx);
                                    })),
                            ),
                    ),
            );
        let controls = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when_some(update_badge, |row, (tag, action)| {
                row.child(Self::update_button(
                    tag,
                    action,
                    UpdatePlacement::TitleBar,
                    cx,
                ))
            })
            .child(
                Button::new("search-tabs")
                    .xsmall()
                    .ghost()
                    .icon(IconName::ChevronDown)
                    .label(self.tabs.len().to_string())
                    .when_else(
                        self.showing_section(Section::Tabs)
                            || self.showing_section(Section::Closed),
                        |b| b.capture_any_mouse_down(cx.listener(Self::dismiss_toggle)),
                        |b| b.tooltip("Search tabs (Ctrl+Shift+A)"),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.search_tabs(window, cx))),
            )
            .child(
                Button::new("profile-menu")
                    .xsmall()
                    .ghost()
                    .when(!compact, |b| {
                        b.dropdown_caret(true)
                            .label(truncate_str(&profile_name, 18))
                    })
                    .when(compact, |b| b.icon(IconName::CircleUserRound))
                    .tooltip("Profiles & InPrivate")
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        this.open_profile_menu(event.position(), window, cx)
                    })),
            )
            .child(
                Button::new("toggle-theme")
                    .xsmall()
                    .ghost()
                    .icon(if is_dark {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    })
                    .tooltip(if is_dark {
                        "Switch to light theme"
                    } else {
                        "Switch to dark theme"
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_theme(window, cx))),
            );
        let content = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .pr_2()
            .gap_1()
            .child(
                div()
                    .flex_none()
                    .pr_1()
                    .child(img(self.title_icon.clone()).size(px(18.)).rounded_sm()),
            )
            .child(strip)
            .child(div().flex_none().w(px(38.)).h_full())
            .child(controls);
        TitleBar::new().child(div().relative().flex_1().h_full().child(content))
    }
}

#[cfg(test)]
mod tests {
    use super::{GAP, HeldWidth, MAX, MIN, PLUS, STEP, fit};

    #[test]
    fn closing_through_overflow_threshold_preserves_exact_target_until_mouse_leaves() {
        let width = 900.;
        let first = fit(width, 17, 2, None);
        let held = HeldWidth {
            normal: first.normal,
            scrolling: first.scroll,
            before: 17,
        };
        assert!(first.scroll && first.normal > MIN);
        for count in (5..17).rev() {
            let next = fit(width, count, 2, Some(held));
            assert_eq!(next.normal, first.normal);
            assert_eq!(next.frozen, first.frozen);
            assert_eq!(next.moving_width(), first.moving_width());
        }
        assert!(!fit(width, 5, 2, None).scroll);
    }

    #[test]
    fn small_pin_group_stays_fixed_with_a_whole_number_of_tabs() {
        let mixed = fit(900., 30, 3, None);
        assert_eq!(mixed.frozen, 3);
        let visible = (mixed.moving_width() + GAP) / (mixed.normal + GAP);
        assert!((visible - visible.round()).abs() < 0.001);
        assert!(mixed.normal >= MIN);
        assert_eq!(fit(500., 30, 10, None).frozen, 0);
    }
    #[test]
    fn small_groups_fit_without_stretching_or_squeezing() {
        let one = fit(1140., 1, 0, None);
        assert_eq!(one.normal, MAX);
        assert!(!one.scroll);
        let mixed = fit(740., 6, 2, None);
        assert!(!mixed.scroll);
        assert!((mixed.width + PLUS - 740.).abs() < 0.1);
        assert!(mixed.normal > MIN && mixed.normal < MAX);
        let held = fit(
            740.,
            5,
            2,
            Some(HeldWidth {
                normal: mixed.normal,
                scrolling: false,
                before: 6,
            }),
        );
        assert_eq!(held.normal, mixed.normal);
        assert!(held.width < mixed.width);
    }
    #[test]
    fn overflow_keeps_scroll_and_new_tab_controls() {
        for (n, pins) in [(10, 2), (30, 0), (50, 47), (50, 50)] {
            let layout = fit(500., n, pins, None);
            assert!(layout.scroll);
            assert!((MIN..=MAX).contains(&layout.normal));
            assert_eq!(layout.width + PLUS + STEP * 2., 500.);
        }
    }
}
