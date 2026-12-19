use super::*;
use crate::omnibox::transfer::Transfer;
use gpui_kit::component::input::{Copy as CopyInput, Cut, Paste, Redo, Undo};

impl BrowserApp {
    pub(in crate::browser) fn address_focused(&self, window: &Window, cx: &App) -> bool {
        self.url_input
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx)
    }
    pub(super) fn address_key(
        &mut self,
        key: &str,
        mods: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match key {
            "escape" => {
                if self.omnibox.open {
                    self.cancel_omnibox(window, cx);
                } else {
                    self.reset_address_for_active_tab(window, cx);
                    self.root_focus.focus(window, cx);
                    if !self.active_tab_is_new_tab() {
                        if let Some(host) = &self.webview_host {
                            host.focus_page(self.active_tab_id);
                        }
                    }
                }
            }
            "menu" | "apps" => self.address_menu(point(px(128.), px(63.)), window, cx),
            "f10" if mods.shift => self.address_menu(point(px(128.), px(63.)), window, cx),
            _ => return false,
        }
        true
    }

    pub(super) fn show_context_menu<F>(
        &self,
        pos: Point<Pixels>,
        items: Vec<NativeMenuItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
        selected: F,
    ) where
        F: FnOnce(&mut Self, u32, &mut Window, &mut Context<Self>) + 'static,
    {
        // Button menus are anchored beneath the button. A pointer context
        // menu starts at the pointer itself, in logical client coordinates.
        self.show_native_menu(
            point(pos.x, pos.y - px(14.)),
            false,
            items,
            window,
            cx,
            selected,
        )
    }

    fn address_menu(&mut self, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_hint(cx);
        if !self.address_focused(window, cx) {
            self.focus_url_bar(window, cx);
        }
        let input = self.url_input.read(cx);
        let selection = !input.selected_range().is_empty();
        let any = !input.value().is_empty();
        let clipboard = cx.read_from_clipboard().and_then(|v| v.text());
        let target = clipboard
            .as_deref()
            .and_then(Transfer::from_text)
            .filter(|v| self.permitted_transfer(v));
        let paste_action = if matches!(target, Some(Transfer::Web(_))) {
            "Paste and go"
        } else {
            "Paste and search"
        };
        let owner = self.active_tab_id;
        self.show_context_menu(
            pos,
            vec![
                action(1, "Undo\tCtrl+Z", true),
                action(2, "Redo\tCtrl+Y", true),
                NativeMenuItem::Separator,
                action(3, "Cut\tCtrl+X", selection),
                action(4, "Copy\tCtrl+C", selection),
                action(5, "Paste\tCtrl+V", clipboard.is_some_and(|s| !s.is_empty())),
                action(6, paste_action, target.is_some()),
                NativeMenuItem::Separator,
                action(7, "Select all\tCtrl+A", any),
            ],
            window,
            cx,
            move |this, cmd, window, cx| {
                if this.active_tab_id != owner || !this.address_focused(window, cx) {
                    return;
                }
                match cmd {
                    1 => window.dispatch_action(Box::new(Undo), cx),
                    2 => window.dispatch_action(Box::new(Redo), cx),
                    3 => window.dispatch_action(Box::new(Cut), cx),
                    4 => window.dispatch_action(Box::new(CopyInput), cx),
                    5 => window.dispatch_action(Box::new(Paste), cx),
                    6 => {
                        if let Some(value) = target {
                            this.root_focus.focus(window, cx);
                            this.navigate_active_to(value.value(), window, cx);
                        }
                    }
                    7 => this
                        .url_input
                        .update(cx, |input, cx| input.select_all(window, cx)),
                    _ => {}
                }
            },
        );
    }

    pub(in crate::browser) fn render_address(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let page = self.presentation();
        let loc = &self.chrome.location;
        let editing = self.address_focused(window, cx);
        let draft = editing && self.omnibox.editing;
        let bg = if editing {
            theme.background
        } else {
            theme.secondary
        };
        let icon = if draft { IconName::Search } else { page.icon };
        let color = if draft {
            theme.muted_foreground
        } else {
            page.color(cx)
        };
        let title = if draft {
            "Current page information"
        } else {
            page.title
        };
        let detail = loc.origin.clone();
        let active_id = self.active_tab_id;
        let identity = div()
            .id("site-identity")
            .role(Role::Button)
            .aria_label(format!("Site information · {title} · {detail}"))
            .h(px(23.))
            .min_w(px(25.))
            .px(px(4.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .cursor_pointer()
            .text_color(color)
            .when(matches!(&self.chrome.panel, Some(Panel::Site(_))), |d| {
                d.bg(theme.primary.opacity(0.16))
                    .capture_any_mouse_down(cx.listener(Self::dismiss_toggle))
            })
            .hover(|style| style.bg(theme.foreground.opacity(0.09)))
            .on_hover(cx.listener(move |this, hover, window, cx| {
                this.chrome_hint(
                    "site",
                    *hover,
                    "Site information",
                    &format!("{detail}  ·  {title}"),
                    75.,
                    window,
                    cx,
                );
            }))
            .on_click(cx.listener(|this, _, window, cx| this.open_site(window, cx)))
            .when(
                loc.web() && !draft && self.active_tab().is_some_and(|t| !t.is_inprivate),
                |d| d.on_drag(drag::Payload::Identity(active_id), drag::ghost),
            )
            .child(Icon::new(icon).size(px(15.)))
            .when(page.warning && !draft, |d| {
                d.child(
                    div()
                        .ml_1()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .child(match page.title {
                            "Certificate error" => "Certificate error",
                            "Couldn’t load the page" => "Load failed",
                            _ => "Not secure",
                        }),
                )
            });

        let display = !editing && !loc.host.is_empty();
        // The text editor remains in place for pointer hit testing. The
        // unfocused presentation cannot retain a previous horizontal scroll
        // offset, display userinfo as the site, or elide the whole origin.
        let field = div()
            .relative()
            .flex_1()
            .min_w_0()
            .cursor_text()
            .capture_any_mouse_down(cx.listener(|this, e: &MouseDownEvent, window, cx| {
                if e.button == MouseButton::Right {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.address_menu(e.position, window, cx);
                }
            }))
            .child(
                Input::new(&self.url_input)
                    .small()
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false),
            )
            .when(display, |field| {
                field.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .bg(bg)
                        .text_size(px(13.5))
                        .whitespace_nowrap()
                        .child(
                            div()
                                .flex_none()
                                .text_color(theme.muted_foreground)
                                .child(loc.prefix.clone()),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis_start()
                                .text_color(theme.foreground)
                                .font_weight(FontWeight::MEDIUM)
                                .child(loc.host.clone()),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .child(loc.suffix.clone()),
                        ),
                )
            });
        div()
            .id("omnibox")
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(30.))
            .flex()
            .items_center()
            .gap(px(5.))
            .pl(px(3.))
            .pr(px(7.))
            .rounded(px(9.))
            .bg(bg)
            .border_1()
            .border_color(if editing {
                theme.primary
            } else {
                theme.border.opacity(0.56)
            })
            .when(editing, |d| d.shadow_sm())
            .child(self.chrome.drag.measure(drag::Zone::Address))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                if this.omnibox.open {
                    this.move_omnibox_selection(1, window, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                if this.omnibox.open {
                    this.move_omnibox_selection(-1, window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if !this.omnibox.pointer_inside {
                    this.close_omnibox_dropdown(cx);
                }
            }))
            .child(identity)
            .child(field)
            .when(self.omnibox.open, |d| {
                d.child(self.render_omnibox_dropdown(cx))
            })
    }

    // GPUI measures suggestions during deferred prepaint. This gives
    // WebView2 the actual bounds, including fractional DPI and row height.
    pub(in crate::browser) fn popup_cutout(&self, radius: f32) -> impl IntoElement + use<> {
        let host = self.webview_host.clone();
        gpui_kit::canvas(
            move |b, window, _| {
                if let Some(host) = host {
                    let s = window.scale_factor();
                    let round = |n: Pixels| (f32::from(n) * s).round() as i32;
                    host.set_chrome_popup(Some(webview_host::Cutout {
                        bounds: webview_host::PhysicalRect {
                            x: round(b.left()),
                            y: round(b.top()),
                            width: round(b.size.width),
                            height: round(b.size.height),
                        },
                        radius: (radius * s).round() as i32,
                    }));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset(px(-1.))
    }
}
