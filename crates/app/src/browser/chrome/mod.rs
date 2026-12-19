//! Browser chrome. Mutable operations resolve the tab or favorite ID again
//! at dispatch. The page, picker, bar and shortcuts share BrowserApp's state.
use super::*;
use gpui_kit::component::FocusTrapElement as _;

mod address;
mod bar;
mod close;
pub(super) mod drag;
mod editor;
mod ole;
mod picker;
mod session;
pub(super) use session::SessionWriter;
mod site;
mod tab_menu;
mod tabs;
pub(super) use site::Evidence;

use bar::FavoritesBar;
use editor::FavoriteEditor;
use picker::{Picker, Section};

pub(super) struct Chrome {
    _keys: Subscription,
    pub(super) drag: drag::DragState,
    bar: FavoritesBar,
    strip: tabs::Strip,
    closing: close::CloseQueue,
    location: site::Location,
    request: u64,
    panel: Option<Panel>,
    hint: Option<Hint>,
}

struct Hint {
    key: String,
    title: String,
    detail: String,
    left: f32,
    top: f32,
    visible: bool,
    _timer: Task<()>,
}

enum Panel {
    Picker(Picker),
    Favorite(FavoriteEditor),
    Site(site::SitePanel),
    Close(close::ClosePrompt),
}

impl Chrome {
    pub(super) fn new(
        bookmarks: &[Bookmark],
        window: &mut Window,
        cx: &mut Context<BrowserApp>,
    ) -> Self {
        // Text inputs consume cursor actions before GPUI delivers raw key-down
        // events. Intercept only the keys belonging to this window's open panel.
        let owner = Window::window_handle(window);
        let browser = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |ev, window, cx| {
            if Window::window_handle(window).window_id() == owner.window_id() {
                let _ = browser.update(cx, |this, cx| this.chrome_key(ev, window, cx));
            }
        });
        Self {
            bar: FavoritesBar::new(bookmarks, cx),
            strip: tabs::Strip::default(),
            closing: close::CloseQueue::default(),
            location: site::Location::default(),
            request: 0,
            drag: drag::DragState::new(window, cx),
            panel: None,
            hint: None,
            _keys: keys,
        }
    }
}

fn action(id: u32, label: impl Into<String>, enabled: bool) -> NativeMenuItem {
    NativeMenuItem::Action {
        id,
        label: label.into(),
        enabled,
        checked: false,
    }
}

/// Chrome titles come from arbitrary documents and imported files. Keep
/// controls and bidi overrides out of single-line native labels.
fn line(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}' => ' ',
            ch if ch.is_control() => ' ',
            ch => ch,
        })
        .collect()
}

impl BrowserApp {
    // An outside press normally closes a popover before its opener receives
    // the click. Consume that same press on the open button, or it would
    // immediately create a second popover (and query permissions again).
    pub(super) fn dismiss_toggle(
        &mut self,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if e.button == MouseButton::Left {
            self.dismiss_panel(window, cx);
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    pub(super) fn editing_favorite(&self) -> bool {
        matches!(self.chrome.panel, Some(Panel::Favorite(_)))
    }

    pub(super) fn showing_favorites(&self) -> bool {
        self.showing_section(Section::Favorites)
    }

    pub(in crate::browser) fn clear_hint(&mut self, cx: &mut Context<Self>) {
        if self.chrome.hint.take().is_some_and(|h| h.visible) {
            cx.notify();
        }
    }

    fn chrome_hint(
        &mut self,
        key: &str,
        hover: bool,
        title: &str,
        detail: &str,
        top: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !hover {
            if self.chrome.hint.as_ref().is_some_and(|h| h.key == key) {
                self.clear_hint(cx);
            }
            return;
        }
        if self.chrome.panel.is_some()
            || self.omnibox.open
            || self.command_palette_open
            || self.overview.is_open()
            || self.chrome.drag.dragging()
        {
            return;
        }
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(480))
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(hint) = &mut this.chrome.hint {
                    hint.visible = true;
                    cx.notify();
                }
            });
        });
        self.chrome.hint = Some(Hint {
            key: key.to_owned(),
            title: line(title),
            detail: line(detail),
            left: f32::from(window.mouse_position().x) - 25.,
            top,
            visible: false,
            _timer: timer,
        });
    }

    fn prepare_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_agents_overview(window, cx);
        self.clear_hint(cx);
        if let Some(host) = &self.webview_host {
            host.focus_host_window();
        }
        self.close_command_palette(window, cx);
        self.close_omnibox_dropdown(cx);
        self.root_focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn dismiss_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.chrome.panel.take().is_none() {
            return false;
        }
        self.root_focus.focus(window, cx);
        cx.notify();
        true
    }

    fn chrome_key(&mut self, ev: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;
        if key == "escape" && self.cancel_chrome_drag(window, cx) {
            cx.stop_propagation();
            return;
        }
        // Let the browser-level bindings win, even when a panel uses the
        // same unmodified keys for moving between results or controls.
        if mods.control && matches!(key, "tab" | "pageup" | "pagedown" | "f10") {
            return;
        }
        let handled = match &self.chrome.panel {
            Some(_) if key == "escape" => self.dismiss_panel(window, cx),
            Some(Panel::Picker(_)) => self.picker_key(key, mods, window, cx),
            Some(Panel::Favorite(_)) => self.editor_key(key, mods, window, cx),
            Some(Panel::Close(_)) => self.close_key(key, window, cx),
            None if self.address_focused(window, cx) => self.address_key(key, mods, window, cx),
            None if self.chrome.bar.focus.is_focused(window) => {
                self.favorites_key(key, mods, window, cx)
            }
            None if self.root_focus.is_focused(window)
                && (matches!(key, "menu" | "apps")
                    || key == "f10" && mods.shift && !mods.control) =>
            {
                self.active_tab_menu(window, cx);
                true
            }
            _ => false,
        };
        if handled {
            cx.stop_propagation();
        }
    }

    pub(super) fn chrome_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let view = window.viewport_size();
        let width = f32::from(view.width);
        let height = f32::from(view.height);
        let (right, top, w, h, content) = match &self.chrome.panel {
            None => {
                if self.omnibox.open {
                    return None;
                }
                let Some(hint) = self
                    .chrome
                    .hint
                    .as_ref()
                    .filter(|h| h.visible && !self.command_palette_open && !self.omnibox.open)
                else {
                    if let Some(host) = &self.webview_host {
                        host.set_chrome_popup(None);
                    }
                    return None;
                };
                let title = truncate_str(&hint.title, 220);
                let detail = truncate_str(&hint.detail, 300);
                let runs = |text: &str, size: f32| {
                    let style = window.text_style();
                    let run = style.to_run(text.len());
                    let shaped = window.text_system().shape_line(
                        text.to_owned().into(),
                        px(size),
                        &[run],
                        None,
                    );
                    (f32::from(shaped.width) / 282.).ceil().max(1.)
                };
                let h = runs(&title, 13.) * 18. + runs(&detail, 12.) * 17. + 27.;
                let content = div()
                    .p(px(11.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .overflow_hidden()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(px(18.))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(cx.theme().muted_foreground)
                            .child(detail),
                    );
                (
                    hint.left + 316.,
                    hint.top,
                    316.,
                    h,
                    content.into_any_element(),
                )
            }
            Some(panel) => match panel {
                Panel::Close(p) => (width / 2. + 192., 86., 384., 0., self.render_close(p, cx)),
                Panel::Picker(picker) => {
                    let top = picker.top;
                    let right = width;
                    let (h, list) = self.render_picker(height - top - 12., cx);
                    (right, top, 376., h, list)
                }
                Panel::Favorite(editor) => (
                    editor.right,
                    74.,
                    368.,
                    if editor.error.is_some() { 334. } else { 310. },
                    self.render_favorite_editor(cx),
                ),
                Panel::Site(panel) => (458., 74., 358., 0., self.render_site(panel, cx)),
            },
        };
        let left = (right - w).min(width - w - 8.).max(8.);
        let top = top.min(height - h - 8.).max(6.);
        let radius = 10.;
        let theme = cx.theme();
        Some(
            div()
                .id("chrome-popover")
                .absolute()
                .top(px(top))
                .left(px(left))
                .w(px(w))
                .when(h > 0., |d| d.h(px(h)))
                .when(h == 0., |d| d.max_h(px(height - top - 8.)))
                .flex()
                .flex_col()
                .occlude()
                .bg(theme.popover)
                .text_color(theme.foreground)
                .rounded(px(radius))
                .border_1()
                .border_color(theme.muted_foreground.opacity(0.52))
                .shadow_lg()
                .overflow_hidden()
                .when(h == 0., |d| d.overflow_y_scroll())
                .child(self.popup_cutout(radius))
                .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                    this.dismiss_panel(window, cx);
                }))
                .child(content)
                .into_any_element(),
        )
    }

    // Open without switching through the new tab. No agent, input or page
    // state is touched on the active tab, including during WebView creation.
    pub(super) fn open_background(
        &mut self,
        url: &str,
        private: bool,
        cx: &mut Context<Self>,
    ) -> TabId {
        let id = TabId(self.next_tab_id);
        self.next_tab_id += 1;
        let mut tab = TabState::new(id, self.resolve_url(url));
        if private && webview_host::canvas::is_canvas(&tab.url) {
            tab = TabState::new(id, NEW_TAB_URL.into());
        }
        tab.is_inprivate = private;
        if !tab.is_new_tab() {
            if let Some(host) = &self.webview_host {
                host.create_tab_with_options(id, tab.url.clone(), private);
                tab.webview_created = true;
            }
        }
        self.tabs.push(tab);
        if !private {
            self.save_session();
        }
        self.sync_mcp_hub();
        cx.notify();
        id
    }
}
