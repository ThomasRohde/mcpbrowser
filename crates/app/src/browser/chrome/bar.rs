use super::*;

const PAD: f32 = 8.;
const ALL: f32 = 108.;
const MORE: f32 = 30.;
const GAP: f32 = 2.;
const FONT: f32 = 12.5;

pub(super) struct FavoritesBar {
    pub focus: FocusHandle,
    pub selected: usize,
    pub visible: usize,
    pub total: usize,
    // These are a derived layout index, invalidated on every committed change.
    indices: Vec<usize>,
    widths: Vec<f32>,
    width: Option<Pixels>,
    pub recent: Option<String>,
    destinations: HashMap<String, String>,
}

// This lookup is derived on startup and successful mutations, never
// rebuilt by a tab spinner, address keystroke or viewport resize.
fn destinations(items: &[Bookmark]) -> HashMap<String, String> {
    let mut keys = HashMap::with_capacity(items.len());
    for item in items {
        keys.entry(favorites::destination_key(&item.url))
            .or_insert_with(|| item.id.clone());
    }
    keys
}

impl FavoritesBar {
    pub fn new(bookmarks: &[Bookmark], cx: &App) -> Self {
        Self {
            destinations: destinations(bookmarks),
            focus: cx.focus_handle(),
            selected: 0,
            visible: 0,
            total: 0,
            indices: vec![],
            widths: vec![],
            width: None,
            recent: None,
        }
    }

    pub(super) fn measure(&mut self, items: &[Bookmark], window: &Window) {
        let width = window.viewport_size().width;
        if self.width == Some(width) {
            return;
        }
        if self.width.is_none() {
            self.indices = items
                .iter()
                .enumerate()
                .filter(|(_, b)| b.on_bar)
                .map(|(i, _)| i)
                .collect();
            self.widths.clear();
            self.total = self.indices.len();
        }
        self.width = Some(width);
        let style = window.text_style();
        let available = (f32::from(width) - PAD * 2. - ALL - GAP).max(0.);
        let widths = &mut self.widths;
        self.visible = fitting_prefix(self.total, available, |n| {
            if n == widths.len() {
                let item = &items[self.indices[n]];
                let label = SharedString::from(truncate_str(&favorite_label(item), 64));
                let run = style.to_run(label.len());
                let line = window
                    .text_system()
                    .shape_line(label, px(FONT), &[run], None);
                // Icon, gap, side insets and a pixel for fractional DPI rounding.
                widths.push((f32::from(line.width).ceil() + 38.).clamp(46., 156.));
            }
            widths[n]
        });
        self.selected = self
            .selected
            .min(self.visible + usize::from(self.visible < self.total));
    }

    pub(super) fn insertion(&self, x: f32) -> (usize, f32) {
        let mut left = PAD;
        for (i, w) in self.widths.iter().take(self.visible).enumerate() {
            if x < left + w / 2. {
                return (i, left);
            }
            left += w + GAP;
        }
        (self.visible, left)
    }

    fn slot(&self, n: usize) -> f32 {
        PAD + self.widths.iter().take(n).map(|w| w + GAP).sum::<f32>()
    }
}

// Reserve the disclosure only when the entire row doesn't fit. Measure at
// most one item past the edge, including for large imported collections.
fn fitting_prefix(count: usize, available: f32, mut width: impl FnMut(usize) -> f32) -> usize {
    let mut used = 0.;
    let mut with_more = 0;
    for n in 0..count {
        used += width(n) + if n > 0 { GAP } else { 0. };
        if used > available {
            return with_more;
        }
        if used + GAP + MORE <= available {
            with_more = n + 1;
        }
    }
    count
}

pub(super) fn favorite_label(b: &Bookmark) -> String {
    if b.title.trim().is_empty() {
        let host = favorites::host_of(&b.url);
        if !host.is_empty() {
            return line(&host);
        }
        return line(&b.url);
    }
    line(&b.title)
}

pub(super) fn site_icon(image: Option<Arc<gpui_kit::Image>>, url: &str, cx: &App) -> AnyElement {
    if let Some(icon) = image {
        return img(icon)
            .size(px(16.))
            .flex_none()
            .rounded(px(3.))
            // Transparent black marks can disappear completely on an
            // icon-only pin. Back the alpha channel without tinting logos.
            .when(cx.theme().is_dark(), |i| i.bg(rgb(0x8996a6)))
            .into_any_element();
    }
    let host = favorites::host_of(url);
    let Some(initial) = host.chars().next().filter(|c| c.is_alphanumeric()) else {
        return Icon::new(IconName::Globe)
            .size(px(15.))
            .text_color(cx.theme().muted_foreground)
            .into_any_element();
    };
    let hash = host
        .bytes()
        .fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
    let colors = [0x476a89, 0x48776e, 0x756392, 0x9a634f, 0x536997, 0x566a7c];
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .size(px(16.))
        .text_size(px(11.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(rgb(colors[hash % colors.len()]))
        .text_color(rgb(0xffffff))
        .child(initial.to_ascii_uppercase().to_string())
        .into_any_element()
}

impl BrowserApp {
    pub(super) fn favorite_at(&self, url: &str) -> Option<&str> {
        let key;
        let lookup = if self.chrome.location.raw == url {
            &self.chrome.location.favorite_key
        } else {
            key = favorites::destination_key(playground_server::persistent_url(
                url,
                &self.playground_url,
            ));
            &key
        };
        self.chrome.bar.destinations.get(lookup).map(String::as_str)
    }
    pub(in crate::browser) fn is_url_bookmarked(&self, url: &str) -> bool {
        self.favorite_at(url).is_some()
    }
    pub(in crate::browser) fn invalidate_bar(&mut self) {
        self.chrome.bar.destinations = destinations(&self.settings.bookmarks);
        self.chrome.bar.width = None;
        self.chrome.hint = None;
        self.chrome.bar.recent = None;
        if let Some(Panel::Picker(picker)) = &mut self.chrome.panel {
            picker.dirty = true;
        }
    }

    pub(in crate::browser) fn clear_bar_notice(&mut self) {
        self.chrome.bar.recent = None;
    }

    pub(in crate::browser) fn note_bar_addition(
        &mut self,
        added: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = added {
            self.chrome.bar.recent = Some(id);
            if !self
                .status_toast
                .as_ref()
                .is_some_and(|(_, _, error)| *error)
            {
                self.set_status_toast("Favorites updated", false, cx);
            }
        }
    }

    pub(in crate::browser) fn focus_favorites(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prepare_panel(window, cx);
        if !self.settings.show_bookmarks_bar {
            self.open_all_favorites_menu(point(window.viewport_size().width, px(60.)), window, cx);
        } else {
            self.chrome.bar.selected = 0;
            self.chrome.bar.focus.focus(window, cx);
        }
    }

    pub(super) fn favorite_id(&self, n: usize) -> Option<String> {
        self.chrome
            .bar
            .indices
            .get(n)
            .and_then(|i| self.settings.bookmarks.get(*i))
            .map(|b| b.id.clone())
    }

    pub(super) fn favorites_key(
        &mut self,
        key: &str,
        mods: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let bar = &mut self.chrome.bar;
        let last = bar.visible + usize::from(bar.visible < bar.total);
        match key {
            "right" => bar.selected = (bar.selected + 1) % (last + 1),
            "left" => bar.selected = (bar.selected + last) % (last + 1),
            "home" => bar.selected = 0,
            "end" => bar.selected = last,
            "escape" => self.root_focus.focus(window, cx),
            "enter" | "space" | "down" | "menu" | "apps" | "f10" => {
                let n = bar.selected;
                let anchor = point(px(bar.slot(n)), px(89.));
                if n == last {
                    self.open_all_favorites_menu(
                        point(window.viewport_size().width, px(90.)),
                        window,
                        cx,
                    );
                } else if n == bar.visible {
                    self.open_picker(
                        Section::Overflow,
                        window.viewport_size().width.into(),
                        105.,
                        window,
                        cx,
                    );
                } else if let Some(id) = self.favorite_id(n) {
                    if key == "menu" || key == "apps" || key == "f10" || key == "down" {
                        self.favorite_menu(Some(id), anchor, window, cx);
                    } else {
                        self.visit_favorite(&id, mods, false, window, cx);
                    }
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn visit_favorite(
        &mut self,
        id: &str,
        mods: Modifiers,
        middle: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(url) = self
            .settings
            .bookmarks
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.url.clone())
        else {
            return;
        };
        let private = self.active_tab().is_some_and(|t| t.is_inprivate);
        if middle || mods.control || mods.shift {
            if mods.shift {
                self.dismiss_panel(window, cx);
                self.open_tab(url, private, window, cx);
            } else {
                self.open_background(&url, private, cx);
            }
        } else {
            self.dismiss_panel(window, cx);
            self.navigate_active_to(&url, window, cx);
        }
    }

    pub(in crate::browser) fn render_bookmarks_bar(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let overflow_open = self.showing_section(Section::Overflow);
        let favorites_open = self.showing_favorites();
        let bar = &mut self.chrome.bar;
        let was_visible = bar.visible;
        bar.measure(&self.settings.bookmarks, window);
        let more = bar.total > bar.visible;
        if was_visible != bar.visible {
            if let Some(Panel::Picker(picker)) = &mut self.chrome.panel {
                picker.dirty = true;
            }
        }
        let focused = bar.focus.is_focused(window);
        let selected = focused.then_some(bar.selected);
        let show_new = self.status_toast.is_some()
            && bar.recent.as_ref().is_some_and(|id| {
                bar.indices
                    .iter()
                    .skip(bar.visible)
                    .any(|&i| self.settings.bookmarks[i].id == *id)
            });
        let mut row = div()
            .id("bookmarks-bar")
            .relative()
            .child(self.chrome.drag.measure(drag::Zone::Bar))
            .track_focus(&bar.focus)
            .role(Role::Toolbar)
            .aria_label("Favorites bar")
            .flex()
            .flex_none()
            .items_center()
            .h(px(30.))
            .px(px(PAD))
            .gap(px(GAP))
            .bg(theme.background)
            .border_b_1()
            .border_color(theme.border)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.favorite_menu(None, event.position, window, cx);
                }),
            );
        for n in 0..bar.visible {
            let item = &self.settings.bookmarks[bar.indices[n]];
            let id = item.id.clone();
            let hint_key = id.clone();
            let hint_title = favorite_label(item);
            let hint_url = item.url.clone();
            let middle = id.clone();
            let menu = id.clone();
            let title = favorite_label(item);
            let tip = format!("{}\n{}", title, line(&item.url));
            let icon = site_icon(self.favicons.image_for_url(&item.url), &item.url, cx);
            row = row.child(
                div()
                    .id(SharedString::from(format!("favorite-{id}")))
                    .on_drag(drag::Payload::Favorite(id.clone()), drag::ghost)
                    .role(Role::Button)
                    .aria_label(tip.clone())
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(5.))
                    .w(px(bar.widths[n]))
                    .h(px(24.))
                    .px(px(7.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_size(px(FONT))
                    .text_color(theme.foreground)
                    .when(selected == Some(n), |d| d.bg(theme.primary.opacity(0.18)))
                    .hover(|s| s.bg(theme.secondary))
                    .on_hover(cx.listener(move |this, hover, window, cx| {
                        this.chrome_hint(
                            &hint_key,
                            *hover,
                            &hint_title,
                            &hint_url,
                            108.,
                            window,
                            cx,
                        );
                    }))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        this.visit_favorite(&id, e.modifiers(), false, window, cx);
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
                    .child(div().min_w_0().truncate().child(title)),
            );
        }
        row.when(bar.total == 0, |row| {
            row.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(Icon::new(IconName::Star).size(px(14.)))
                    .child("Drag a link here or press Ctrl+D to add a favorite"),
            )
        })
        .child(div().flex_1().min_w_0())
        .when(more, |row| {
            row.child(
                div()
                    .id("favorites-overflow")
                    .w(px(MORE))
                    .h(px(24.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(format!(
                        "{} more on the favorites bar",
                        bar.total - bar.visible
                    ))
                    .when(
                        overflow_open || selected == Some(bar.visible) || show_new,
                        |d| d.bg(theme.primary.opacity(0.18)),
                    )
                    .hover(|s| s.bg(theme.secondary))
                    .when(overflow_open, |d| {
                        d.capture_any_mouse_down(cx.listener(Self::dismiss_toggle))
                    })
                    .on_hover({
                        let count = bar.total - bar.visible;
                        cx.listener(move |this, hover: &bool, window, cx| {
                            this.chrome_hint(
                                "more",
                                *hover,
                                &format!("{count} more on the bar"),
                                "Search or browse the remaining favorites",
                                105.,
                                window,
                                cx,
                            );
                        })
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_picker(
                            Section::Overflow,
                            window.viewport_size().width.into(),
                            105.,
                            window,
                            cx,
                        );
                    }))
                    .child(Icon::new(IconName::ChevronsRight).size(px(17.)).text_color(
                        if show_new {
                            theme.primary
                        } else {
                            theme.foreground
                        },
                    )),
            )
        })
        .child(
            div()
                .id("all-favorites")
                .role(Role::Button)
                .aria_label(format!("All favorites ({})", self.settings.bookmarks.len()))
                .w(px(ALL))
                .h(px(24.))
                .flex_none()
                .rounded(px(5.))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(5.))
                .text_xs()
                .text_color(theme.foreground)
                .when(favorites_open, |d| {
                    d.capture_any_mouse_down(cx.listener(Self::dismiss_toggle))
                })
                .when(
                    favorites_open || selected == Some(bar.visible + usize::from(more)),
                    |d| d.bg(theme.primary.opacity(0.18)),
                )
                .hover(|s| s.bg(theme.secondary))
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    this.open_all_favorites_menu(event.position(), window, cx);
                }))
                .child(Icon::new(IconName::FolderOpen).size(px(15.)))
                .child("All favorites")
                .child(Icon::new(IconName::ChevronDown).size(px(12.))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{GAP, MORE, fitting_prefix};

    #[test]
    fn fit_keeps_a_whole_ordered_prefix_and_only_reserves_more_when_necessary() {
        for count in [0, 5, 10, 11, 50, 350] {
            let widths = (0..count)
                .map(|n| 45. + (n % 7) as f32 * 15.)
                .collect::<Vec<_>>();
            for available in (30..2200).step_by(7) {
                let limit = available as f32;
                let n = fitting_prefix(count, limit, |i| widths[i]);
                let used =
                    |k: usize| widths[..k].iter().sum::<f32>() + GAP * k.saturating_sub(1) as f32;
                if n == count {
                    assert!(used(n) <= limit);
                } else {
                    assert!(used(count) > limit);
                    assert!(used(n) + if n == 0 { MORE } else { GAP + MORE } <= limit);
                    assert!(used(n + 1) + GAP + MORE > limit);
                }
            }
        }
        assert_eq!(fitting_prefix(11, 680., |_| 60.), 11);
    }
}
