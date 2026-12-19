use super::super::*;
use super::{CanvasHost, library::Library, slot_url};
use webview_host::canvas::CANVAS;

impl CanvasHost {
    pub(in crate::browser) fn load(path: &std::path::Path) -> Self {
        Self {
            library: Library::load(path),
            ..Self::default()
        }
    }

    pub(in crate::browser) fn installed(&self, slot: &str) -> bool {
        self.library.slot(slot).is_some()
    }

    pub(in crate::browser) fn restore_tabs(&self, tabs: &mut Vec<TabState>) {
        for tab in tabs.iter_mut() {
            if !tab.is_inprivate && tab.is_new_tab() && self.installed("newTab") {
                *tab = TabState::new(tab.id, slot_url("newTab"));
            }
            for slot in ["dashboard", "newTab"] {
                if tab.url == slot_url(slot) && (tab.is_inprivate || !self.installed(slot)) {
                    let private = tab.is_inprivate;
                    *tab = TabState::new(tab.id, NEW_TAB_URL.to_string());
                    tab.is_inprivate = private;
                }
            }
        }
        let url = slot_url("dashboard");
        if self.installed("dashboard") && !tabs.iter().any(|t| t.url == url) {
            let mut dashboard = TabState::new(TabId(tabs.len() as u64 + 1), url);
            dashboard.pinned = true;
            tabs.push(dashboard);
        }
    }
}

impl BrowserApp {
    pub(in crate::browser) fn companion_visible(&self) -> bool {
        self.canvas.sidebar
            && self.inspector_open
            && !self.settings_sheet_open
            && !self.command_palette_open
            && !self.overview.is_open()
            && !self.omnibox.open
            && self.active_tab().is_some_and(|t| !t.is_inprivate)
            && self.pending_for(self.active_tab_id).next().is_none()
            && self.agent().permissions.is_empty()
            && self
                .agent()
                .task
                .as_ref()
                .is_none_or(|t| t.paused.is_none())
    }

    pub(in crate::browser) fn open_canvas(
        &mut self,
        place: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab().is_some_and(|t| t.is_inprivate) {
            self.set_status_toast("Switch to a regular tab to open Canvas", true, cx);
            return;
        }
        match place {
            "sidebar" if self.canvas.installed("sidebar") => {
                let show = !self.companion_visible();
                self.canvas.sidebar = show;
                self.inspector_open = true;
                self.settings_sheet_open = false;
                self.root_focus.focus(window, cx);
                if show && !self.canvas.companion_created {
                    if let Some(host) = &self.webview_host {
                        host.create_tab(TabId(0), slot_url("sidebar"));
                        self.canvas.companion_created = true;
                    }
                }
            }
            "dashboard" if self.canvas.installed("dashboard") => {
                let url = slot_url("dashboard");
                if let Some(tab) = self.tabs.iter().find(|t| !t.is_inprivate && t.url == url) {
                    self.switch_tab(tab.id, window, cx);
                } else {
                    self.open_new_tab(url, window, cx);
                    self.toggle_pin_tab(self.active_tab_id, cx);
                }
            }
            "search" => self.open_new_tab("ternlet://search".into(), window, cx),
            "canvas" => self.open_new_tab(CANVAS.to_string(), window, cx),
            "newTab" => self.open_new_tab(NEW_TAB_URL.into(), window, cx),
            _ => self.open_new_tab(format!("{CANVAS}#manage"), window, cx),
        }
        cx.notify();
    }

    pub(super) fn reload_slot(&mut self, slot: &str, window: &mut Window, cx: &mut Context<Self>) {
        if slot == "sidebar" {
            if self.canvas.companion_created {
                self.cancel_canvas_site(TabId(0), None, cx);
                if let Some(host) = &self.webview_host {
                    host.close_tab(TabId(0));
                }
                self.canvas.companion_created = false;
            }
            self.canvas.sidebar = false;
            if self.canvas.installed(slot) {
                self.open_canvas(slot, window, cx);
            }
        } else {
            let url = slot_url(slot);
            let existing: Vec<_> = self
                .tabs
                .iter()
                .filter(|t| !t.is_inprivate && t.url == url)
                .map(|t| t.id)
                .collect();
            for id in existing {
                if self.canvas.installed(slot) {
                    if let Some(host) = &self.webview_host {
                        host.reload(id);
                    }
                } else {
                    if slot == "dashboard" && self.tabs.iter().any(|t| t.id == id && t.pinned) {
                        self.toggle_pin_tab(id, cx);
                    }
                    self.navigate_tab_to(id, NEW_TAB_URL, window, cx);
                }
            }
            if slot == "dashboard" && self.canvas.installed(slot) {
                self.open_canvas(slot, window, cx);
            }
        }
        self.save_session();
        cx.notify();
    }

    pub(in crate::browser) fn render_companion(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self
            .canvas
            .library
            .slot("sidebar")
            .and_then(|app| app.content["title"].as_str())
            .unwrap_or("Canvas");
        div()
            .flex()
            .flex_col()
            .size_full()
            .pl_2()
            .bg(cx.theme().background)
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(42.))
                    .px_2()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(title.to_owned()),
                    )
                    .child(
                        Button::new("canvas-edit")
                            .small()
                            .ghost()
                            .label("Edit")
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(app) = this.canvas.library.slot("sidebar") {
                                    this.open_new_tab(
                                        format!("{CANVAS}#doc={}&mode=edit", app.doc),
                                        window,
                                        cx,
                                    );
                                }
                            })),
                    )
                    .child(
                        Button::new("canvas-agent")
                            .small()
                            .ghost()
                            .icon(IconName::Bot)
                            .tooltip("Return to agent")
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.focus_agent_chat(window, cx)
                                }),
                            ),
                    )
                    .child(
                        Button::new("canvas-hide")
                            .small()
                            .ghost()
                            .icon(IconName::X)
                            .tooltip("Hide companion")
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.toggle_side_dock(window, cx)
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(WebViewViewport::companion(self.webview_host.clone())),
            )
    }
}
