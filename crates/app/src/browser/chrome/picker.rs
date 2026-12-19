use super::*;
use bar::{favorite_label, site_icon};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Overflow,
    Favorites,
    Tabs,
    Closed,
}
impl Section {
    fn is_tabs(self) -> bool {
        matches!(self, Self::Tabs | Self::Closed)
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Choice {
    Favorite(String),
    Tab(TabId),
    Closed(TabId),
}

pub(super) struct Picker {
    pub right: f32,
    pub top: f32,
    pub dirty: bool,
    section: Section,
    query: Entity<InputState>,
    _subscription: Subscription,
    scroll: UniformListScrollHandle,
    results: Vec<Choice>,
    selected: usize,
    stamp: u64,
    duplicates: HashSet<TabId>,
}

const ROW: f32 = 41.;

fn matches(query: &str, values: &[&str]) -> bool {
    query.split_whitespace().all(|word| {
        values
            .iter()
            .any(|value| value.to_lowercase().contains(word))
    })
}

// Compute the index only while this panel is open. None of the matched
// text needs to be copied into a second long-lived store.
fn signature(tabs: &[TabState], closed: &[ClosedTab]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    for tab in tabs {
        (tab.id, &tab.title, &tab.url).hash(&mut hash);
    }
    for tab in closed {
        tab.id.hash(&mut hash);
    }
    hash.finish()
}
fn duplicates(tabs: &[TabState]) -> HashSet<TabId> {
    let mut seen = HashMap::new();
    let mut duplicate = HashSet::new();
    for t in tabs
        .iter()
        .filter(|t| !t.is_inprivate && !t.is_new_tab() && !t.url.is_empty())
    {
        if let Some(first) = seen.insert(t.url.as_str(), t.id) {
            duplicate.insert(first);
            duplicate.insert(t.id);
        }
    }
    duplicate
}

impl BrowserApp {
    pub(super) fn showing_section(&self, section: Section) -> bool {
        matches!(&self.chrome.panel, Some(Panel::Picker(p)) if p.section == section)
    }

    pub(in crate::browser) fn search_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.showing_section(Section::Tabs) || self.showing_section(Section::Closed) {
            self.dismiss_panel(window, cx);
            return;
        }
        self.open_picker(
            Section::Tabs,
            window.viewport_size().width.into(),
            35.,
            window,
            cx,
        );
    }

    fn switch_section(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Panel::Picker(p)) = &mut self.chrome.panel else {
            return;
        };
        p.section = if p.section == Section::Tabs {
            Section::Closed
        } else {
            Section::Tabs
        };
        p.dirty = true;
        p.selected = 0;
        p.results.clear();
        p.scroll.scroll_to_item(0, ScrollStrategy::Top);
        p.query.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    fn pick_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_panel(window, cx);
        self.last_tab_layout = None;
        self.switch_tab(id, window, cx);
        if self.active_tab_is_new_tab() {
            self.focus_url_bar(window, cx);
        } else if let Some(host) = &self.webview_host {
            host.focus_page(self.active_tab_id);
        }
    }

    fn pick_recent(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.closed_tabs.iter().position(|t| t.id == id) {
            self.dismiss_panel(window, cx);
            let record = self.closed_tabs.remove(i);
            self.restore_closed_tab(record, false, window, cx);
        }
    }

    pub(in crate::browser) fn open_all_favorites_menu(
        &mut self,
        pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_picker(
            Section::Favorites,
            window.viewport_size().width.into(),
            if pos.y > px(76.) { 105. } else { 74. },
            window,
            cx,
        );
    }

    pub(super) fn open_picker(
        &mut self,
        section: Section,
        right: f32,
        top: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prepare_panel(window, cx);
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder(if section.is_tabs() {
                "Search tabs by title or site"
            } else {
                "Search favorites, folders or sites"
            })
        });
        let subscription = cx.subscribe_in(&query, window, |this, _, ev, _, cx| {
            if let Some(Panel::Picker(p)) = &mut this.chrome.panel {
                if matches!(ev, InputEvent::Change) {
                    p.dirty = true;
                    p.selected = 0;
                    p.results.clear();
                    p.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }
            }
        });
        self.chrome.panel = Some(Panel::Picker(Picker {
            right,
            top,
            section,
            query: query.clone(),
            _subscription: subscription,
            scroll: UniformListScrollHandle::default(),
            results: vec![],
            selected: 0,
            dirty: true,
            stamp: 0,
            duplicates: HashSet::new(),
        }));
        cx.defer_in(window, move |_, window, cx| {
            query.update(cx, |s, cx| s.focus(window, cx))
        });
        cx.notify();
    }

    fn update_results(&mut self, cx: &App) {
        let Some(Panel::Picker(p)) = &mut self.chrome.panel else {
            return;
        };
        if p.section.is_tabs() {
            let stamp = signature(&self.tabs, &self.closed_tabs);
            p.dirty |= stamp != p.stamp;
            p.stamp = stamp;
        }
        if !p.dirty {
            return;
        }
        let query = p.query.read(cx).value().trim().to_lowercase();
        let was = p.results.get(p.selected).cloned();
        p.results.clear();
        if p.section == Section::Tabs {
            p.duplicates = duplicates(&self.tabs);
            for t in &self.tabs {
                if matches(&query, &[&t.title, &t.url]) {
                    p.results.push(Choice::Tab(t.id));
                }
            }
        } else if p.section == Section::Closed {
            for t in self.closed_tabs.iter().rev() {
                if matches(&query, &[&t.title, &t.url]) {
                    p.results.push(Choice::Closed(t.id));
                }
            }
        } else {
            let mut skip = if p.section == Section::Overflow {
                self.chrome.bar.visible
            } else {
                0
            };
            for b in &self.settings.bookmarks {
                if p.section == Section::Overflow {
                    if !b.on_bar {
                        continue;
                    }
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                }
                if matches(
                    &query,
                    &[&b.title, &b.url, b.folder.as_deref().unwrap_or_default()],
                ) {
                    p.results.push(Choice::Favorite(b.id.clone()));
                }
            }
        }
        p.selected = was
            .and_then(|id| p.results.iter().position(|v| *v == id))
            .unwrap_or_else(|| p.selected.min(p.results.len().saturating_sub(1)));
        p.dirty = false;
    }

    pub(super) fn picker_key(
        &mut self,
        key: &str,
        mods: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.update_results(cx);
        let Some(Panel::Picker(p)) = &mut self.chrome.panel else {
            return false;
        };
        if p.section.is_tabs() && mods.control && key == "h" {
            self.switch_section(window, cx);
            return true;
        }
        let count = p.results.len();
        if count == 0 {
            return key == "enter";
        }
        match key {
            "tab" if mods.control => return false,
            "tab" if mods.shift => p.selected = (p.selected + count - 1) % count,
            "up" => p.selected = (p.selected + count - 1) % count,
            "delete"
                if p.section == Section::Tabs
                    && (mods.shift || p.query.read(cx).value().is_empty()) =>
            {
                if let Choice::Tab(id) = p.results[p.selected] {
                    self.close_tab(id, window, cx);
                }
                return true;
            }
            "down" | "tab" => p.selected = (p.selected + 1) % count,
            "pageup" => p.selected = p.selected.saturating_sub(6),
            "pagedown" => p.selected = (p.selected + 6).min(count - 1),
            "home" if mods.control || p.query.read(cx).value().is_empty() => p.selected = 0,
            "end" if mods.control || p.query.read(cx).value().is_empty() => p.selected = count - 1,
            "enter" | "apps" | "menu" | "f10" => {
                let choice = p.results[p.selected].clone();
                let anchor = point(px(p.right - 190.), px(p.top + 60.));
                match choice {
                    Choice::Favorite(id) if key == "enter" => {
                        self.visit_favorite(&id, mods, false, window, cx)
                    }
                    Choice::Favorite(id) => self.favorite_menu(Some(id), anchor, window, cx),
                    Choice::Tab(id) if key == "enter" => self.pick_tab(id, window, cx),
                    Choice::Tab(id) => self.tab_menu(id, anchor, window, cx),
                    Choice::Closed(id) if key == "enter" => self.pick_recent(id, window, cx),
                    Choice::Closed(_) => {}
                }
                return true;
            }
            _ => return false,
        }
        p.scroll.scroll_to_item(p.selected, ScrollStrategy::Nearest);
        cx.notify();
        true
    }

    pub(super) fn render_picker(
        &mut self,
        available: f32,
        cx: &mut Context<Self>,
    ) -> (f32, AnyElement) {
        self.update_results(cx);
        let Some(Panel::Picker(p)) = &self.chrome.panel else {
            unreachable!()
        };
        let theme = cx.theme().clone();
        let count = p.results.len();
        let title = match p.section {
            Section::Overflow => "More on the bar",
            Section::Favorites => "All favorites",
            Section::Tabs => "Open tabs",
            Section::Closed => "Recently closed",
        };
        let rows = count
            .clamp(1, 8)
            .min(((available - 132.) / ROW).floor().max(1.) as usize);
        let list_h = rows as f32 * ROW;
        let list = if count == 0 {
            div()
                .h(px(list_h))
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(
                    if p.section == Section::Closed && self.closed_tabs.is_empty() {
                        "No recently closed tabs"
                    } else if p.section.is_tabs() {
                        "No matching tabs"
                    } else {
                        "No matching favorites"
                    },
                )
                .into_any_element()
        } else {
            uniform_list(
                "chrome-results",
                count,
                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|ix| this.picker_row(ix, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .w_full()
            .h(px(list_h))
            .track_scroll(&p.scroll)
            .into_any_element()
        };
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(38.))
            .px_3()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded_full()
                    .bg(theme.secondary)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(count.to_string()),
            )
            .child(div().flex_1())
            .child(
                Button::new("close-picker")
                    .xsmall()
                    .ghost()
                    .icon(IconName::X)
                    .tooltip("Close (Esc)")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dismiss_panel(window, cx);
                    })),
            );
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .child(head)
            .child(
                div().flex_none().px_2().h(px(36.)).child(
                    Input::new(&p.query)
                        .small()
                        .prefix(
                            Icon::new(IconName::Search)
                                .size(px(14.))
                                .text_color(theme.muted_foreground),
                        )
                        .cleanable(true),
                ),
            )
            .child(
                div()
                    .relative()
                    .pl(px(5.))
                    .pr(px(if count > rows { 11. } else { 5. }))
                    .flex_none()
                    .child(list)
                    .when(count > rows, |container| {
                        container.child(
                            div()
                                .absolute()
                                .top_0()
                                .right_0()
                                .bottom_0()
                                .w(Scrollbar::width())
                                .child(
                                    Scrollbar::vertical(&p.scroll)
                                        .viewport_from_layout()
                                        .mode(ScrollbarMode::Always),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .mt(px(4.))
                    .border_t_1()
                    .border_color(theme.border)
                    .when(p.section.is_tabs(), |d| {
                        d.child(
                            Button::new("other-tabs")
                                .small()
                                .ghost()
                                .icon(if p.section == Section::Tabs {
                                    IconName::Clock
                                } else {
                                    IconName::ChevronLeft
                                })
                                .label(if p.section == Section::Tabs {
                                    "Recently closed"
                                } else {
                                    "Open tabs"
                                })
                                .tooltip("Switch lists (Ctrl+H)")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.switch_section(window, cx)
                                })),
                        )
                        .child(div().flex_1())
                        .child(
                            Button::new("restore-tab")
                                .small()
                                .ghost()
                                .icon(IconName::Undo2)
                                .label("Reopen last")
                                .tooltip("Reopen closed tab (Ctrl+Shift+T)")
                                .disabled(self.closed_tabs.is_empty())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.dismiss_panel(window, cx);
                                    this.reopen_closed_tab(window, cx);
                                })),
                        )
                    })
                    .when(!p.section.is_tabs(), |d| {
                        d.child(
                            Button::new("manage-favorites")
                                .small()
                                .ghost()
                                .icon(IconName::FolderOpen)
                                .label("Manage favorites")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.dismiss_panel(window, cx);
                                    this.open_favorites_page(window, cx);
                                })),
                        )
                        .child(div().flex_1())
                        .child(
                            Button::new("add-favorite")
                                .small()
                                .ghost()
                                .icon(IconName::Plus)
                                .label("Add")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.add_favorite_editor(window, cx);
                                })),
                        )
                    }),
            );
        (list_h + 122., body.into_any_element())
    }

    fn picker_row(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(Panel::Picker(p)) = &self.chrome.panel else {
            return None;
        };
        let theme = cx.theme().clone();
        let selected = p.selected == index;
        let base = div()
            .id(("result", index))
            .role(Role::ListBoxOption)
            .aria_selected(selected)
            .flex()
            .items_center()
            .w_full()
            .h(px(ROW))
            .px(px(9.))
            .gap(px(10.))
            .cursor_pointer()
            .rounded(px(6.))
            .when(selected, |s| s.bg(theme.primary.opacity(0.13)))
            .hover(|s| s.bg(theme.secondary));
        let text_block = |title: String, detail: String, active: bool| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .truncate()
                        .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(line(&title)),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .line_height(px(16.))
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(detail),
                )
        };
        match p.results.get(index)? {
            &Choice::Tab(id) => {
                let t = self.tabs.iter().find(|t| t.id == id)?;
                let active = self.active_tab_id == id;
                let mut detail = Vec::new();
                if active {
                    detail.push("Active".into());
                }
                if t.pinned {
                    detail.push("Pinned".into());
                }
                if t.is_inprivate {
                    detail.push("InPrivate".into());
                } else {
                    if p.duplicates.contains(&id) {
                        detail.push("Duplicate".into());
                    }
                    if let Some(activity) = self.tab_activity(t) {
                        detail.push(activity.into());
                    }
                    detail.push(self.tab_domain(&t.url));
                }
                let detail = detail.join("   ·   ");
                Some(
                    base.aria_label(format!("{} · {detail}", tab_label(t)))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.pick_tab(id, window, cx)),
                        )
                        .on_mouse_down(
                            MouseButton::Middle,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_tab(id, window, cx);
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.tab_menu(id, e.position, window, cx);
                            }),
                        )
                        .child(self.tab_icon(t, cx))
                        .child(text_block(t.title.clone(), detail, active))
                        .when(t.is_muted || t.is_playing_audio, |d| {
                            d.child(self.tab_audio_control(t, "picker-mute", cx))
                        })
                        .when(active, |d| {
                            d.child(
                                Icon::new(IconName::Check)
                                    .text_color(theme.primary)
                                    .size(px(15.)),
                            )
                        })
                        .child(
                            Button::new(("picker-menu", id.0 as usize))
                                .xsmall()
                                .ghost()
                                .icon(IconName::Ellipsis)
                                .tooltip("Tab actions")
                                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.tab_menu(id, e.position(), window, cx);
                                })),
                        )
                        .when(!t.pinned, |d| {
                            d.child(
                                Button::new(("picker-close", id.0 as usize))
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::X)
                                    .tooltip("Close tab")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.close_tab(id, window, cx);
                                    })),
                            )
                        })
                        .when(t.pinned, |d| {
                            d.child(
                                div().w(px(23.)).flex().justify_center().child(
                                    Icon::new(IconName::Pin)
                                        .size(px(13.))
                                        .text_color(theme.muted_foreground),
                                ),
                            )
                        })
                        .into_any_element(),
                )
            }
            &Choice::Closed(id) => {
                let item = self.closed_tabs.iter().find(|t| t.id == id)?;
                Some(
                    base.aria_label(format!("Reopen {}", line(&item.title)))
                        .on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.pick_recent(id, window, cx)
                            }),
                        )
                        .child(site_icon(
                            self.favicons.image_for_url(&item.url),
                            &item.url,
                            cx,
                        ))
                        .child(text_block(
                            item.title.clone(),
                            self.tab_domain(&item.url),
                            false,
                        ))
                        .child(
                            Icon::new(IconName::Undo2)
                                .size(px(14.))
                                .text_color(theme.muted_foreground),
                        )
                        .into_any_element(),
                )
            }
            Choice::Favorite(id) => {
                let b = self.settings.bookmarks.iter().find(|f| f.id == *id)?;
                let title = favorite_label(b);
                let mut detail = favorites::host_of(&b.url);
                if let Some(folder) = &b.folder {
                    detail.push_str(&format!("  ·  {}", line(folder)));
                }
                let icon = site_icon(self.favicons.image_for_url(&b.url), &b.url, cx);
                let (open, middle, menu, edit) = (id.clone(), id.clone(), id.clone(), id.clone());
                let tip = format!("{title}\n{}", line(&b.url));
                Some(
                    base.aria_label(tip.clone())
                        .on_drag(drag::Payload::Favorite(id.clone()), drag::ghost)
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                .build(window, cx)
                        })
                        .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                            this.visit_favorite(&open, e.modifiers(), false, window, cx)
                        }))
                        .on_mouse_down(
                            MouseButton::Middle,
                            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.visit_favorite(&middle, e.modifiers, true, window, cx);
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.favorite_menu(Some(menu.clone()), e.position, window, cx);
                            }),
                        )
                        .child(icon)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .line_height(px(18.))
                                        .truncate()
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .line_height(px(16.))
                                        .text_color(theme.muted_foreground)
                                        .truncate()
                                        .child(detail),
                                ),
                        )
                        .child(
                            Button::new(("favorite-actions", index))
                                .xsmall()
                                .ghost()
                                .icon(IconName::Ellipsis)
                                .tooltip("Favorite actions")
                                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.favorite_menu(
                                        Some(edit.clone()),
                                        e.position(),
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .into_any_element(),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{NEW_TAB_URL, TabId, TabState, duplicates, matches, signature};
    #[test]
    fn duplicate_markers_never_cross_private_or_placeholder_boundaries() {
        let mut tabs = vec![
            TabState::new(TabId(1), "https://example.org/a".into()),
            TabState::new(TabId(2), "https://example.org/a".into()),
            TabState::new(TabId(3), NEW_TAB_URL.into()),
            TabState::new(TabId(4), NEW_TAB_URL.into()),
        ];
        assert_eq!(duplicates(&tabs).len(), 2);
        tabs[1].is_inprivate = true;
        assert!(duplicates(&tabs).is_empty());
        let before = signature(&tabs, &[]);
        tabs.swap(2, 3);
        assert_ne!(before, signature(&tabs, &[]));
        let before = signature(&tabs, &[]);
        tabs[0].title = "Page changed".into();
        assert_ne!(before, signature(&tabs, &[]));
    }
    #[test]
    fn search_hits_international_titles_and_lowercase_domain() {
        let values = ["Tōkyō · 東京", "https://Example.org", "Road trips"];
        assert!(matches("東京", &values));
        assert!(matches("example", &values));
        assert!(!matches("archive", &values));
    }
}
