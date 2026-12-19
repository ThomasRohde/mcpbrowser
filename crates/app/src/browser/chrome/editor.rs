use super::*;
use serde_json::{Value, json};

pub(super) struct FavoriteEditor {
    pub right: f32,
    focus: FocusHandle,
    original: Option<Bookmark>,
    fields: [Entity<InputState>; 3],
    on_bar: bool,
    added: bool,
    pub error: Option<String>,
}

impl BrowserApp {
    pub(in crate::browser) fn undo_favorites(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let previous = self.favorites_undo.pop().ok_or("Nothing to undo.")?;
        let current = std::mem::replace(&mut self.settings.bookmarks, previous);
        if !self.save_settings() {
            self.favorites_undo
                .push(std::mem::replace(&mut self.settings.bookmarks, current));
            cx.notify();
            return Err("Could not save favorites. Try again.".into());
        }
        self.notify_favorites_changed(cx);
        Ok(json!({
            "undone": true,
            "total": self.settings.bookmarks.len(),
            "moreUndoSteps": self.favorites_undo.len(),
        }))
    }

    pub(in crate::browser) fn favorites_op(
        &mut self,
        op: &str,
        args: &Value,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let before = self.settings.bookmarks.clone();
        let outcome = favorites::execute(
            op,
            args,
            &mut self.settings.bookmarks,
            &self.history.entries,
            chrono::Utc::now(),
        )?;
        if outcome.changed && before != self.settings.bookmarks {
            self.commit_favorites(before, cx)?;
        }
        Ok(outcome.result)
    }

    pub(super) fn favorite_location(&mut self, id: &str, window: &Window) -> &'static str {
        self.chrome.bar.measure(&self.settings.bookmarks, window);
        self.chrome.bar.recent = None;
        match self
            .settings
            .bookmarks
            .iter()
            .filter(|b| b.on_bar)
            .position(|b| b.id == id)
        {
            None => "Saved in All favorites",
            Some(_) if !self.settings.show_bookmarks_bar => {
                "Saved • Show the bar with Ctrl+Shift+B"
            }
            Some(i) if i >= self.chrome.bar.visible => {
                self.chrome.bar.recent = Some(id.to_string());
                "Saved in More on the bar  »"
            }
            _ => "Saved on the favorites bar",
        }
    }

    pub(in crate::browser) fn favorite_tab(
        &mut self,
        id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self
            .tabs
            .iter()
            .find(|t| t.id == id && self.can_bookmark(t))
        else {
            return;
        };
        let url =
            playground_server::persistent_url(tab.url.trim(), &self.playground_url).to_string();
        let existing = self
            .favorite_at(&tab.url)
            .and_then(|id| self.settings.bookmarks.iter().find(|b| b.id == id))
            .cloned();
        if let Some(item) = existing {
            self.favorite_editor(Some(item), false, window, cx);
            return;
        }
        let title = if tab.title == "New Tab" || tab.title.trim().is_empty() {
            url.clone()
        } else {
            line(&tab.title)
        };
        let result = self.favorites_op(
            "add",
            &json!({
                "url":url, "title":title, "onBar":true, "allowDuplicate":true,
            }),
            cx,
        );
        if let Err(e) = result {
            self.set_status_toast(e, true, cx);
            return;
        }
        if let Some(item) = self.settings.bookmarks.last().cloned() {
            let saved = self.favorite_location(&item.id, window);
            self.set_status_toast(saved, false, cx);
            self.favorite_editor(Some(item), true, window, cx);
        }
    }

    pub(super) fn add_favorite_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.favorite_editor(None, false, window, cx);
    }

    fn favorite_editor(
        &mut self,
        original: Option<Bookmark>,
        added: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prepare_panel(window, cx);
        let empty = String::new();
        let active = self
            .active_tab()
            .filter(|t| self.can_bookmark(t) && !t.is_inprivate);
        let (title, url, folder, on_bar) = match &original {
            Some(b) => (
                b.title.clone(),
                b.url.clone(),
                b.folder.clone().unwrap_or_default(),
                b.on_bar,
            ),
            None => (
                active.map(|t| line(&t.title)).unwrap_or_default(),
                active
                    .map(|t| {
                        playground_server::persistent_url(&t.url, &self.playground_url).to_string()
                    })
                    .unwrap_or_default(),
                empty,
                true,
            ),
        };
        let fields = [
            (title, "Name"),
            (url, "https://example.com"),
            (folder, "No folder  ·  Type a name to create one"),
        ]
        .map(|(value, hint)| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(value)
            })
        });
        let name = fields[0].clone();
        let right = (f32::from(window.viewport_size().width) - 234.).max(400.);
        self.chrome.panel = Some(Panel::Favorite(FavoriteEditor {
            right,
            focus: cx.focus_handle(),
            original,
            fields,
            on_bar,
            added,
            error: None,
        }));
        cx.defer_in(window, move |_, window, cx| {
            name.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx);
            })
        });
        cx.notify();
    }

    pub(super) fn editor_key(
        &mut self,
        key: &str,
        mods: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Panel::Favorite(editor)) = &self.chrome.panel else {
            return false;
        };
        let Some(current) = editor
            .fields
            .iter()
            .position(|f| f.read(cx).focus_handle(cx).contains_focused(window, cx))
        else {
            // Enter and Space on a button or switch belong to that control.
            return false;
        };
        match key {
            "enter" => self.save_favorite_editor(window, cx),
            "tab" => {
                // Select text when moving directly between inputs. Let GPUI
                // handle the rest of the tab order inside the editor.
                let Some(next) = current
                    .checked_add_signed(if mods.shift { -1 } else { 1 })
                    .and_then(|i| editor.fields.get(i))
                else {
                    return false;
                };
                next.update(cx, |s, cx| {
                    s.focus(window, cx);
                    s.select_all(window, cx);
                });
            }
            _ => return false,
        }
        true
    }

    fn save_favorite_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Panel::Favorite(editor)) = &self.chrome.panel else {
            return;
        };
        let [title, url, folder] = editor
            .fields
            .each_ref()
            .map(|f| f.read(cx).value().trim().to_string());
        let mut args = json!({"title":title,"url":url,"folder":folder,"onBar":editor.on_bar});
        let id = editor.original.as_ref().map(|b| b.id.clone());
        let result = match &editor.original {
            Some(item) if !self.settings.bookmarks.iter().any(|b| b == item) => {
                Err("This favorite changed elsewhere. Reopen it to edit.".to_string())
            }
            Some(item) => {
                args["id"] = Value::String(item.id.clone());
                self.favorites_op("update", &args, cx)
            }
            None => self.favorites_op("add", &args, cx),
        };
        match result {
            Err(message) => {
                if let Some(Panel::Favorite(e)) = &mut self.chrome.panel {
                    e.error = Some(message);
                }
                cx.notify();
            }
            Ok(_) => {
                self.dismiss_panel(window, cx);
                if let Some(id) =
                    id.or_else(|| self.settings.bookmarks.last().map(|b| b.id.clone()))
                {
                    let msg = self.favorite_location(&id, window);
                    self.set_status_toast(msg, false, cx);
                }
            }
        }
    }

    fn remove_favorite(
        &mut self,
        item: &Bookmark,
        bar_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.bookmarks.iter().any(|b| b == item) {
            self.set_status_toast("Favorite changed. Reopen it to continue.", true, cx);
            return;
        }
        let result = if bar_only {
            self.favorites_op("update", &json!({"id":item.id,"onBar":false}), cx)
        } else {
            self.favorites_op("delete", &json!({"ids":[item.id]}), cx)
        };
        match result {
            Ok(_) => {
                self.dismiss_panel(window, cx);
                self.set_status_toast(
                    if bar_only {
                        "Removed from bar · Still in All favorites"
                    } else {
                        "Favorite deleted · Undo in favorites"
                    },
                    false,
                    cx,
                );
            }
            Err(e) => self.set_status_toast(e, true, cx),
        }
    }

    fn pick_folder(&self, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let names = self
            .settings
            .bookmarks
            .iter()
            .filter_map(|b| b.folder.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let mut items = vec![action(1, "No folder", true), NativeMenuItem::Separator];
        items.extend(
            names
                .iter()
                .enumerate()
                .map(|(i, f)| action(2 + i as u32, line(f), true)),
        );
        self.show_native_menu(
            pos,
            true,
            items,
            window,
            cx,
            move |this, cmd, window, cx| {
                if let Some(Panel::Favorite(e)) = &this.chrome.panel {
                    let name = if cmd == 1 {
                        String::new()
                    } else {
                        names[(cmd - 2) as usize].clone()
                    };
                    e.fields[2].update(cx, |s, cx| s.set_value(name, window, cx));
                }
            },
        );
    }

    pub(super) fn render_favorite_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(Panel::Favorite(e)) = &self.chrome.panel else {
            unreachable!()
        };
        let theme = cx.theme().clone();
        let title = if e.added {
            "Favorite added"
        } else if e.original.is_some() {
            "Edit favorite"
        } else {
            "Add favorite"
        };
        let mut body = div()
            .id("favorite-editor")
            .role(Role::Dialog)
            .aria_label(title)
            .tab_group()
            .tab_stop(false)
            .size_full()
            .flex()
            .flex_col()
            .p(px(16.))
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Icon::new(IconName::Star)
                            .size(px(16.))
                            .text_color(theme.primary),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("close-editor")
                            .xsmall()
                            .ghost()
                            .icon(IconName::X)
                            .tooltip("Dismiss (Esc)")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.dismiss_panel(window, cx);
                            })),
                    ),
            );
        for (n, title) in ["Name", "Address", "Folder"].iter().enumerate() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(*title),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&e.fields[n]).small()),
                            )
                            .when(
                                n == 2
                                    && self.settings.bookmarks.iter().any(|b| b.folder.is_some()),
                                |r| {
                                    r.child(
                                        Button::new("choose-folder")
                                            .small()
                                            .ghost()
                                            .icon(IconName::ChevronDown)
                                            .tooltip("Choose an existing folder")
                                            .on_click(cx.listener(
                                                |this, ev: &ClickEvent, window, cx| {
                                                    this.pick_folder(ev.position(), window, cx);
                                                },
                                            )),
                                    )
                                },
                            ),
                    ),
            );
        }
        let note = if e.on_bar
            && e.added
            && self.chrome.bar.recent.as_ref() == e.original.as_ref().map(|b| &b.id)
        {
            "Find it under » on the favorites bar"
        } else if e.on_bar && !self.settings.show_bookmarks_bar {
            "The bar is hidden · Press Ctrl+Shift+B to show it"
        } else {
            ""
        };
        body.child(
            Switch::new("on-bar")
                .small()
                .checked(e.on_bar)
                .label("Show on the favorites bar")
                .on_click(cx.listener(|this, value, _, cx| {
                    if let Some(Panel::Favorite(e)) = &mut this.chrome.panel {
                        e.on_bar = *value;
                    }
                    cx.notify();
                })),
        )
        .child(
            div()
                .min_h_0()
                .flex_1()
                .text_xs()
                .text_color(if e.error.is_some() {
                    theme.danger
                } else {
                    theme.muted_foreground
                })
                .child(truncate_str(e.error.as_deref().unwrap_or(note), 90)),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .when_some(e.original.clone(), |d, b| {
                    d.child(
                        Button::new("delete-favorite")
                            .small()
                            .ghost()
                            .label("Delete favorite")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.remove_favorite(&b, false, window, cx)
                            })),
                    )
                })
                .child(div().flex_1())
                .child(
                    Button::new("cancel-favorite")
                        .small()
                        .ghost()
                        .label(if e.added { "Dismiss" } else { "Cancel" })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.dismiss_panel(window, cx);
                        })),
                )
                .child(
                    Button::new("save-favorite")
                        .small()
                        .primary()
                        .label(if e.added { "Done" } else { "Save" })
                        .on_click(
                            cx.listener(|this, _, window, cx| {
                                this.save_favorite_editor(window, cx)
                            }),
                        ),
                ),
        )
        .focus_trap("favorite-editor", &e.focus)
        .into_any_element()
    }

    pub(super) fn favorite_menu(
        &self,
        id: Option<String>,
        pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = id
            .as_ref()
            .and_then(|id| self.settings.bookmarks.iter().find(|b| b.id == *id))
            .cloned();
        let mut items = vec![];
        if let Some(b) = &target {
            items.extend([
                action(1, "Open", true),
                action(2, "Open in new tab", true),
                action(
                    3,
                    "Open in InPrivate tab",
                    !webview_host::canvas::is_canvas(&b.url),
                ),
                NativeMenuItem::Separator,
                action(4, "Edit favorite…", true),
                action(5, "Copy address", true),
                action(
                    6,
                    if b.on_bar {
                        "Remove from bar · Keep favorite"
                    } else {
                        "Show on favorites bar"
                    },
                    true,
                ),
                action(7, "Delete favorite", true),
                NativeMenuItem::Separator,
            ]);
        }
        if !self.favorites_undo.is_empty() {
            items.push(action(8, "Undo last favorites change", true));
        }
        items.extend([
            action(9, "Add favorite…", true),
            action(10, "Manage favorites\tCtrl+Shift+O", true),
            NativeMenuItem::Separator,
            action(
                11,
                if self.settings.show_bookmarks_bar {
                    "Hide favorites bar\tCtrl+Shift+B"
                } else {
                    "Show favorites bar\tCtrl+Shift+B"
                },
                true,
            ),
        ]);
        self.show_context_menu(
            pos,
            items,
            window,
            cx,
            move |this, cmd, window, cx| match cmd {
                8 => match this.undo_favorites(cx) {
                    Ok(_) => this.set_status_toast("Favorites restored", false, cx),
                    Err(e) => this.set_status_toast(e, true, cx),
                },
                9 => this.add_favorite_editor(window, cx),
                10 => {
                    this.dismiss_panel(window, cx);
                    this.open_favorites_page(window, cx);
                }
                11 => this.handle_shortcut(BrowserShortcut::ToggleBookmarksBar, window, cx),
                _ => {
                    let Some(b) =
                        target.filter(|item| this.settings.bookmarks.iter().any(|now| now == item))
                    else {
                        return;
                    };
                    match cmd {
                        1 => this.visit_favorite(&b.id, Modifiers::default(), false, window, cx),
                        2 => this.visit_favorite(&b.id, Modifiers::default(), true, window, cx),
                        3 => this.open_inprivate_tab(b.url, window, cx),
                        4 => this.favorite_editor(Some(b), false, window, cx),
                        5 => cx.write_to_clipboard(ClipboardItem::new_string(b.url)),
                        6 if b.on_bar => this.remove_favorite(&b, true, window, cx),
                        6 => {
                            match this.favorites_op("update", &json!({"id":b.id,"onBar":true}), cx)
                            {
                                Ok(_) => {
                                    let msg = this.favorite_location(&b.id, window);
                                    this.set_status_toast(msg, false, cx);
                                }
                                Err(e) => this.set_status_toast(e, true, cx),
                            }
                        }
                        7 => this.remove_favorite(&b, false, window, cx),
                        _ => {}
                    }
                }
            },
        );
    }
}
