use super::*;
use bar::{favorite_label, site_icon};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Overflow,
    Favorites,
}

#[derive(Clone, PartialEq, Eq)]
enum Choice {
    Favorite(String),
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
}

const ROW: f32 = 41.;

fn matches(query: &str, values: &[&str]) -> bool {
    query.split_whitespace().all(|word| {
        values
            .iter()
            .any(|value| value.to_lowercase().contains(word))
    })
}

impl BrowserApp {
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
            InputState::new(window, cx).placeholder("Search favorites, folders or sites")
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
        if !p.dirty {
            return;
        }
        let query = p.query.read(cx).value().trim().to_lowercase();
        let was = p.results.get(p.selected).cloned();
        p.results.clear();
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
        let count = p.results.len();
        if count == 0 {
            return key == "enter";
        }
        match key {
            "up" => p.selected = (p.selected + count - 1) % count,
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
                .child("No matching favorites")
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
                    .child(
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
                    ),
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
        match p.results.get(index)? {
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
    use super::matches;
    #[test]
    fn search_hits_international_titles_and_lowercase_domain() {
        let values = ["Tōkyō · 東京", "https://Example.org", "Road trips"];
        assert!(matches("東京", &values));
        assert!(matches("example", &values));
        assert!(!matches("archive", &values));
    }
}
