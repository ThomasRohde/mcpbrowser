//! Native commands capture the tab, never its position or the foreground tab.
use super::*;
use NativeMenuItem::{Separator, Submenu};
use close::Scope;

impl BrowserApp {
    pub(in crate::browser) fn active_tab_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.tabs.iter().position(|t| t.id == self.active_tab_id) else {
            return;
        };
        let strip = &self.tab_strip_scroll;
        let x = strip
            .bounds_for_item(index)
            .map(|b| b.left() + strip.offset().x + px(10.))
            .unwrap_or_else(|| strip.bounds().left())
            .max(strip.bounds().left())
            .min(strip.bounds().right());
        self.tab_menu(self.active_tab_id, point(x, px(31.)), window, cx);
    }

    pub(super) fn tab_menu(
        &mut self,
        id: TabId,
        pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_hint(cx);
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        let document = (tab.binding_epoch, tab.evidence.document);
        let page = !tab.is_new_tab();
        let private = tab.is_inprivate;
        let current = id == self.active_tab_id;
        let live = page && tab.webview_created && tab.creation_error.is_none();
        let agent = self.working_on(id) || self.last_work_tab == Some(id);
        let favorite = self.is_url_bookmarked(&tab.url);
        let mut details = vec![action(10, "Site information", true)];
        if !private {
            details.extend([
                action(
                    11,
                    if agent {
                        "Open agent conversation"
                    } else {
                        "Ask agent about this tab"
                    },
                    live,
                ),
                action(12, format!("Show site tools ({})", tab.tools.len()), live),
            ]);
        }
        let items = vec![
            action(
                1,
                if private {
                    "New InPrivate tab\tCtrl+Shift+N"
                } else {
                    "New tab\tCtrl+T"
                },
                true,
            ),
            action(2, "New tab to the right", true),
            Separator,
            action(
                3,
                if current { "Reload\tCtrl+R" } else { "Reload" },
                page && !self.working_on(id),
            ),
            action(4, "Duplicate", true),
            action(5, if tab.pinned { "Unpin tab" } else { "Pin tab" }, true),
            action(
                6,
                if tab.is_muted {
                    "Unmute tab"
                } else {
                    "Mute tab"
                },
                live,
            ),
            Separator,
            action(7, "Copy address", page),
            action(8, "Copy title and address", page),
            action(
                9,
                match (favorite, current) {
                    (true, true) => "Edit favorite…\tCtrl+D",
                    (true, false) => "Edit favorite…",
                    (false, true) => "Add to favorites…\tCtrl+D",
                    (false, false) => "Add to favorites…",
                },
                self.can_bookmark(tab),
            ),
            Submenu {
                label: "Page and tools".into(),
                items: details,
            },
            Separator,
            action(
                13,
                if current {
                    "Close tab\tCtrl+W"
                } else {
                    "Close tab"
                },
                true,
            ),
            action(
                14,
                "Close other tabs…",
                self.can_close_scope(id, Scope::Others),
            ),
            action(
                15,
                "Close tabs to the left…",
                self.can_close_scope(id, Scope::Left),
            ),
            action(
                16,
                "Close tabs to the right…",
                self.can_close_scope(id, Scope::Right),
            ),
            Separator,
            action(
                17,
                "Reopen closed tab\tCtrl+Shift+T",
                !self.closed_tabs.is_empty(),
            ),
        ];

        self.show_context_menu(pos, items, window, cx, move |this, cmd, window, cx| {
            let Some(index) = this.tabs.iter().position(|t| t.id == id) else {
                return;
            };
            let tab = &this.tabs[index];
            if document != (tab.binding_epoch, tab.evidence.document)
                && !matches!(cmd, 1 | 2 | 5 | 6 | 17)
            {
                this.set_status_toast("The page changed. Open the menu again.", false, cx);
                return;
            }
            let url = tab.url.clone();
            let title = line(&tab.title);
            let retry = tab.creation_error.is_some();
            this.dismiss_panel(window, cx);
            match cmd {
                1 => this.open_tab(NEW_TAB_URL.into(), private, window, cx),
                2 | 4 => {
                    let destination = if cmd == 4 { url } else { NEW_TAB_URL.into() };
                    this.open_tab(destination, private, window, cx);
                    this.move_tab(this.active_tab_id, index + 1, cx);
                }
                3 if retry => this.navigate_tab_to(id, &url, window, cx),
                3 => {
                    if let Some(host) = &this.webview_host {
                        host.reload(id);
                    }
                }
                5 => this.toggle_pin_tab(id, cx),
                6 => this.toggle_tab_mute(id, cx),
                7 | 8 => {
                    let value = if cmd == 7 {
                        url
                    } else {
                        format!("{title}\r\n{url}")
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(value));
                    this.set_status_toast(
                        if cmd == 7 {
                            "Address copied"
                        } else {
                            "Title and address copied"
                        },
                        false,
                        cx,
                    );
                }
                9 => this.favorite_tab(id, window, cx),
                10..=12 => {
                    this.switch_tab(id, window, cx);
                    match cmd {
                        10 => this.open_site(window, cx),
                        11 => this.focus_agent_chat(window, cx),
                        _ => this.handle_shortcut(BrowserShortcut::OpenTools, window, cx),
                    }
                }
                13 => this.close_tab(id, window, cx),
                14 => this.close_scope(id, Scope::Others, window, cx),
                15 => this.close_scope(id, Scope::Left, window, cx),
                16 => this.close_scope(id, Scope::Right, window, cx),
                17 => this.reopen_closed_tab(window, cx),
                _ => {}
            }
        });
    }
}
