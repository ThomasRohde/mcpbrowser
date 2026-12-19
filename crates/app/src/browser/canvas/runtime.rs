//! Operations received only from the compiled, isolated Canvas renderer.
//! No operation here is registered as an agent tool.
use super::super::{
    BrowserApp, McpCommand, SettingsSection, TabId, TabState, ToolContentBlock,
    ToolInvocationResult, Uuid, app_theme, storage,
};
use super::{clipped, domain, library::valid_doc, safe_title, tab_rows};
use crate::settings::Preferences;
use gpui_kit::{Context, Window};
use serde_json::{Value, json};
use std::time::Duration;
use webview_host::canvas::{CANVAS, is_canvas};

pub(super) struct SiteCall {
    call_id: String,
    request: String,
    doc: String,
}

fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key].as_str().ok_or_else(|| format!("Missing {key}"))
}

fn destination(url: &str) -> Result<String, String> {
    let url = reqwest::Url::parse(url).map_err(|_| "Invalid address")?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host_str() == Some("canvas.ternlet.invalid")
    {
        return Err("Choose a public web address without credentials.".into());
    }
    Ok(url.to_string())
}

fn registered_action<'a>(args: &Value, defs: &'a Value) -> Result<&'a Value, String> {
    let id = text(args, "block")?;
    let b = defs
        .as_array()
        .and_then(|list| list.iter().find(|b| b["id"] == id))
        .ok_or("Connection changed")?;
    let action = match text(args, "part")? {
        "button" => &b["run"],
        "row" => &b["live"]["run"],
        "extra" => &b["live"]["extra"],
        "read" if b["live"]["source"] == "website" => &b["live"],
        _ => return Err("Unknown action".into()),
    };
    if !action.is_object() {
        return Err("Action was not reviewed".into());
    }
    Ok(action)
}

fn check_params(recipe: &Value, values: &Value) -> Result<(), String> {
    let args = values.as_object().ok_or("Expected arguments")?;
    let params = recipe.as_object().ok_or("Missing parameter definitions")?;
    if args.len() != params.len() || args.len() > 16 {
        return Err("Arguments changed".into());
    }
    for (name, value) in args {
        let binding = params.get(name).ok_or("Unexpected parameter")?;
        if !(value.is_number()
            || value.is_boolean()
            || value.as_str().is_some_and(|s| s.len() <= 2048))
            || !(binding == value || binding["control"].is_string() || binding["field"].is_string())
        {
            return Err("Unexpected parameter value".into());
        }
    }
    Ok(())
}

// An installed view can run its own document or leave the view. Management
// and grant mutations are confined to the editor. Reject an old controller
// still sending messages after its slot has been replaced.
fn permitted_in_app(op: &str, args: &Value, installed: Option<&str>) -> bool {
    match op {
        "open" => matches!(args["slot"].as_str(), Some("manage" | "search")),
        "edit" | "read" | "action" | "preview" | "website" => {
            installed.is_some_and(|doc| args["doc"] == doc)
        }
        _ => false,
    }
}

impl BrowserApp {
    // SetIsVisible does not reliably fire visibilitychange in every WebView2
    // version. Stop refreshes explicitly when a controller leaves the screen.
    pub(in crate::browser) fn canvas_visibility(&mut self, sidebar: bool) {
        let next = self
            .active_tab()
            .filter(|t| {
                !self.command_palette_open
                    && !self.overview.is_open()
                    && !self.omnibox.open
                    && !t.is_inprivate
                    && is_canvas(&t.url)
            })
            .map(|t| t.id);
        let signal = |id: TabId, on: bool| {
            if self
                .webview_host
                .as_ref()
                .is_some_and(|host| host.canvas_active(id))
            {
                self.reply_internal(id, "canvas.visibility".into(), Ok(json!(on)));
            }
        };
        if self.canvas.foreground != next {
            if let Some(id) = self.canvas.foreground {
                signal(id, false);
            }
            if let Some(id) = next {
                signal(id, true);
            }
        }
        if self.canvas.showing_sidebar != sidebar {
            signal(TabId(0), sidebar);
        }
        self.canvas.foreground = next;
        self.canvas.showing_sidebar = sidebar;
    }

    fn canvas_visible(&self, id: TabId) -> bool {
        self.webview_host
            .as_ref()
            .is_some_and(|h| h.canvas_active(id))
            && if id == TabId(0) {
                self.companion_visible()
            } else {
                self.active_tab_id == id
                    && self
                        .active_tab()
                        .is_some_and(|t| !t.is_inprivate && is_canvas(&t.url))
            }
    }

    fn notify_canvases(&self, doc: &str) {
        for id in self.tabs.iter().map(|t| t.id).chain([TabId(0)]) {
            if self
                .webview_host
                .as_ref()
                .is_some_and(|h| h.canvas_active(id))
            {
                self.reply_internal(id, "canvas.changed".into(), Ok(json!(doc)));
            }
        }
    }

    pub(in crate::browser) fn cancel_canvas_site(
        &mut self,
        caller: TabId,
        request: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self
            .canvas
            .pending
            .get(&caller)
            .is_some_and(|s| request.is_none_or(|id| id == s.request))
        {
            if let Some(call) = self.canvas.pending.remove(&caller) {
                self.cancel_tool_call(&call.call_id, "Canvas stopped waiting for the site", cx);
            }
        }
    }

    pub(in crate::browser) fn handle_canvas(
        &mut self,
        id: TabId,
        source: &str,
        request: String,
        op: &str,
        args: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !is_canvas(source)
            || !self
                .webview_host
                .as_ref()
                .is_some_and(|h| h.canvas_active(id))
        {
            return;
        }
        if op == "cancel" {
            self.cancel_canvas_site(id, Some(&request), cx);
            return;
        }
        let application = source
            .strip_prefix(CANVAS)
            .and_then(|s| s.strip_prefix("#app="));
        if op == "environment" {
            let editor = if application.is_some() { "installed" } else { "built_in" };
            self.reply_internal(id, request, Ok(json!({
                "protocol":1,"editor":editor,"opening":source == webview_host::canvas::RECEIVE
            })));
            return;
        }
        if source == webview_host::canvas::RECEIVE {
            self.reply_internal(id, request, Err("Finish opening this canvas first.".into()));
            return;
        }
        let result = if op == "bootstrap" {
            let slot = args["slot"].as_str().unwrap_or("");
            if source == super::slot_url(slot) {
                self.canvas
                    .library
                    .slot(slot)
                    .map(|app| json!(app))
                    .ok_or("App is no longer installed.".into())
            } else {
                Err("Open the installed app first.".into())
            }
        } else if application.is_some_and(|slot| {
            !permitted_in_app(
                op,
                &args,
                self.canvas.library.slot(slot).map(|app| app.doc.as_str()),
            )
        }) {
            Err("Open the current Canvas original to make this change.".into())
        } else if op == "read" && !self.canvas_visible(id) {
            Ok(json!({"status":"paused"}))
        } else if !self.canvas_visible(id) {
            Err("Canvas is in the background".into())
        } else if op == "continue" {
            // Only a foreground trusted editor can offer this fixed draft.
            // Never copy website text into chat, submit it or rebind a turn.
            if id != self.active_tab_id {
                Err("Open the Canvas editor in its own tab first.".into())
            } else if self.agent().busy() {
                Err("Finish the current agent turn before continuing here.".into())
            } else {
                let composer = self.agent().composer.clone();
                if composer.read(cx).value().is_empty() {
                    let draft = "Continue our Canvas work in this built-in tab. Review the current canvas and propose the next changes here.";
                    composer.update(cx, |input, cx| {
                        input.set_value(draft.to_string(), window, cx)
                    });
                }
                self.focus_agent_chat(window, cx);
                Ok(Value::Null)
            }
        } else if op == "website" {
            match self.call_website(id, &request, &args, window, cx) {
                Ok(()) => return,
                Err(e) => Err(e),
            }
        } else {
            self.canvas_operation(op, &args, window, cx)
        };
        if self
            .webview_host
            .as_ref()
            .is_some_and(|h| h.canvas_active(id))
        {
            self.reply_internal(id, request, result);
        }
    }

    fn canvas_operation(
        &mut self,
        op: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let lib = &mut self.canvas.library;
        let slot = args["slot"].as_str().unwrap_or("");
        let doc = args["doc"].as_str().unwrap_or("");
        let defs = &args["defs"];
        match op {
            "inventory" => return Ok(lib.inventory()),
            "grant" => lib.grant(doc, defs, args["actions"] == true)?,
            "revoke" => lib.revoke(doc)?,
            "install" => {
                let expected = lib.slot(slot).map(|a| a.version.as_str());
                if expected != args["version"].as_str() {
                    return Err("Installation changed. Review it again.".into());
                }
                if !defs.as_array().is_some_and(Vec::is_empty) && lib.access(doc, defs).is_none() {
                    return Err("Review the connections before installing.".into());
                }
                lib.install(slot, doc, &args["content"])?;
                self.reload_slot(slot, window, cx);
            }
            "remove" => {
                if lib.slot(slot).map(|a| a.version.as_str()) != Some(text(args, "version")?) {
                    return Err("Installation changed. Review it again.".into());
                }
                lib.remove(slot)?;
                self.reload_slot(slot, window, cx);
            }
            "edit" if valid_doc(doc) => {
                self.open_new_tab(format!("{CANVAS}#doc={doc}&mode=edit"), window, cx);
                return Ok(Value::Null);
            }
            "open" => {
                if !matches!(
                    slot,
                    "dashboard" | "newTab" | "sidebar" | "search" | "manage" | "canvas"
                ) {
                    return Err("Unknown surface".into());
                }
                self.open_canvas(slot, window, cx);
                return Ok(Value::Null);
            }
            "read" => {
                let Some(grant) = lib.access(doc, defs) else {
                    return Ok(json!({"status":"unauthorized","permission":lib.missing_access(doc)}));
                };
                let actions = grant.actions;
                return Ok(self.canvas_data(defs, actions));
            }
            "action" | "preview" => {
                if !lib.access(doc, defs).is_some_and(|g| g.actions) {
                    return Err("Review action access first.".into());
                }
                let run = registered_action(args, defs)?;
                if op == "preview" {
                    let next = self.review_preferences(run, args)?;
                    return Ok(
                        json!({"after":next,"palette":app_theme::canvas_palette(next.theme_preset,next.dark_mode)}),
                    );
                }
                return self.canvas_action(run, args, window, cx);
            }
            _ => return Err("Unsupported Canvas operation".into()),
        }
        if matches!(op, "grant" | "revoke") {
            let callers: Vec<_> = self
                .canvas
                .pending
                .iter()
                .filter(|(_, r)| r.doc == doc)
                .map(|(id, _)| *id)
                .collect();
            for id in callers {
                self.cancel_canvas_site(id, None, cx);
            }
            self.notify_canvases(doc);
        }
        cx.notify();
        Ok(Value::Null)
    }

    fn canvas_data(&self, defs: &Value, actions: bool) -> Value {
        let wants = |name: &str| {
            defs.as_array().is_some_and(|a| {
                a.iter().any(|d| {
                    d["live"]["source"] == name
                        || (name == "preferences"
                            && (d["preference"].is_string()
                                || matches!(
                                    d["run"]["action"].as_str(),
                                    Some("preferences" | "restore")
                                )))
                })
            })
        };
        let mut data = json!({"status":"connected","actions":actions});
        let tabs: Vec<_> = self.tabs.iter().filter(|t| !t.is_inprivate).collect();
        if wants("tabs") {
            let shown: Vec<_> = tabs
                .iter()
                .copied()
                .filter(|t| !is_canvas(&t.url) && !t.is_new_tab())
                .take(500)
                .collect();
            let mut rows = tab_rows(&shown, self.active_tab_id);
            for (row, t) in rows.iter_mut().zip(shown) {
                row["epoch"] = json!(t.binding_epoch.to_string());
            }
            data["tabs"] = json!(rows);
        }
        if wants("favorites") {
            data["favorites"] = json!(self.settings.bookmarks.iter()
                .filter(|b|destination(&b.url).is_ok()).take(500).map(|b|json!({
                    "id":b.id,"title":safe_title(&b.title,&b.url),"domain":domain(&b.url),
                    "folder":b.folder.as_deref().map(clipped).unwrap_or_default(),"onBar":b.on_bar
                })).collect::<Vec<_>>());
        }
        if wants("preferences") {
            let prefs = Preferences::read(&self.settings);
            data["preferences"] = json!([prefs]);
            data["restore"] = json!(prefs.restore(&self.settings).ok());
        }
        if wants("tasks") {
            let mut rows = self.activity_rows(&tabs);
            for row in &mut rows {
                if let Some(t) = tabs.iter().find(|t| row["tabId"] == t.id.0) {
                    row["epoch"] = json!(t.binding_epoch.to_string());
                }
            }
            data["tasks"] = json!(rows);
        }
        let all_tools = wants("tools");
        if all_tools || wants("website") {
            let requested: std::collections::HashSet<_> = defs
                .as_array()
                .into_iter()
                .flatten()
                .filter(|d| d["live"]["source"] == "website")
                .flat_map(|d| [&d["live"], &d["live"]["run"], &d["live"]["extra"]])
                .filter_map(|s| s["tool"].as_str())
                .collect();
            let mut tools = Vec::new();
            for tab in tabs.into_iter().filter(|t| self.website_tab(t)) {
                for desc in &tab.tools {
                    if !all_tools && !requested.contains(desc.name.as_str()) {
                        continue;
                    }
                    let allowed = self.website_allowed(tab, desc);
                    tools.push(json!({"tabId":tab.id.0,"title":safe_title(&tab.title,&tab.url),
                        "domain":domain(&tab.url),"name":clipped(&desc.name),
                        "origin":tab.origin,"source":desc.source,"readOnly":desc.is_read_only(),
                        "access":if desc.is_read_only() {"Read"} else {"Action"},
                        "status":if allowed {"Available"} else {"Locked"},"epoch":tab.binding_epoch.to_string()}));
                    if tools.len() >= 500 {
                        break;
                    }
                }
                if tools.len() >= 500 {
                    break;
                }
            }
            data["tools"] = json!(tools);
        }
        data
    }

    fn review_preferences(&self, run: &Value, args: &Value) -> Result<Preferences, String> {
        let current = Preferences::read(&self.settings);
        if args["before"] != json!(current) {
            return Err("Preferences changed. Review again.".into());
        }
        match text(run, "action")? {
            "restore" => current.restore(&self.settings),
            "preferences" => {
                check_params(&run["params"], &args["params"])?;
                current.preview(&args["params"])
            }
            _ => Err("Choose a preference change.".into()),
        }
    }

    fn canvas_action(
        &mut self,
        run: &Value,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let action = text(run, "action")?;
        match action {
            "activate" | "pin" => {
                let target = TabId(args["target"].as_u64().ok_or("Select a tab")?);
                let tab = self
                    .tabs
                    .iter()
                    .find(|t| t.id == target && !t.is_inprivate)
                    .ok_or("Tab closed")?;
                if text(args, "epoch")? != tab.binding_epoch.to_string() {
                    return Err("Tab changed. Refresh first.".into());
                }
                if action == "activate" {
                    self.switch_tab(target, window, cx);
                } else {
                    self.toggle_pin_tab(target, cx);
                }
            }
            "openFavorite" => {
                let key = text(args, "target")?;
                let b = self
                    .settings
                    .bookmarks
                    .iter()
                    .find(|b| b.id == key)
                    .ok_or("Favorite removed")?;
                let url = destination(&b.url)?;
                self.open_new_tab(url, window, cx);
            }
            "open" => {
                let url = if let Some(url) = run["url"].as_str() {
                    destination(url)?
                } else {
                    let input = text(args, "query")?.trim();
                    if input.is_empty() || input.len() > 2000 {
                        return Err("Enter a search or web address.".into());
                    }
                    destination(&super::super::resolve_omnibox_input(
                        input,
                        self.settings.search_engine,
                    ))?
                };
                self.open_new_tab(url, window, cx);
            }
            "surface" => match text(run, "surface")? {
                "agent" => self.focus_agent_chat(window, cx),
                "settings" => self.open_settings_section(SettingsSection::Appearance, cx),
                "favorites" => self.open_favorites_page(window, cx),
                place @ ("canvas" | "newTab" | "dashboard" | "sidebar") => {
                    self.open_canvas(place, window, cx)
                }
                _ => return Err("Unknown browser surface.".into()),
            },
            "preferences" | "restore" => {
                let undo = action == "restore";
                let next = self.review_preferences(run, args)?;
                if json!(next) != args["after"] {
                    return Err("Preview expired. Review again.".into());
                }
                next.save(&mut self.settings, &self.settings_path, undo)?;
                app_theme::apply_app_theme(next.theme_preset, next.dark_mode, cx);
                if let Some(host) = &self.webview_host {
                    host.set_color_scheme(next.dark_mode);
                }
                self.update_search_placeholders(next.search_engine, window, cx);
                self.notify_canvases("");
            }
            _ => return Err("Unsupported Canvas action".into()),
        }
        cx.notify();
        Ok(Value::Null)
    }

    fn website_tab(&self, tab: &TabState) -> bool {
        !tab.is_inprivate
            && !tab.loading
            && tab.ready
            && !self.is_favorites_tab(tab)
            && !is_canvas(&tab.url)
            && reqwest::Url::parse(&tab.url).is_ok_and(|url| {
                url.origin().ascii_serialization() == tab.origin
                    && (url.scheme() == "https"
                        || (url.scheme() == "http"
                            && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))))
            })
    }

    fn website_allowed(&self, tab: &TabState, reg: &webmcp_protocol::ToolDescriptor) -> bool {
        storage::split_scope_key(&reg.origin).0 == tab.origin
            && !self.settings.denied_origins.contains(&reg.origin)
            && !self.settings.denied_origins.contains(&tab.origin)
            && ((reg.is_read_only() && self.settings.auto_approve_readonly)
                || self.settings.approved_origins.contains(&reg.origin)
                || self.settings.approved_origins.contains(&tab.origin))
    }

    fn call_website(
        &mut self,
        caller: TabId,
        request: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.canvas.pending.contains_key(&caller) {
            return Err("A website request is already in progress.".into());
        }
        let doc = text(args, "doc")?.to_owned();
        let defs = args["defs"].clone();
        let grant = self
            .canvas
            .library
            .access(&doc, &defs)
            .ok_or("Connect the document first")?;
        let spec = registered_action(args, &defs)?;
        let read = args["part"] == "read";
        if !read && (!grant.actions || spec["action"] != "invoke") {
            return Err("Review website action access.".into());
        }
        let target = TabId(args["target"].as_u64().ok_or("Choose a tab.")?);
        let epoch = text(args, "epoch")?.to_string();
        let tab = self
            .tabs
            .iter()
            .find(|t| t.id == target && t.binding_epoch.to_string() == epoch && self.website_tab(t))
            .ok_or("Website changed. Choose a tab again.")?;
        let tool = text(spec, "tool")?.to_string();
        let reg = tab
            .tools
            .iter()
            .find(|t| t.name == tool)
            .ok_or("Tool no longer available.")?
            .clone();
        if (read && !reg.is_read_only()) || !self.website_allowed(tab, &reg) {
            return Err("Tool unavailable. Check the site's permissions in Ternlet.".into());
        }
        if tab.in_flight_call_id.is_some() {
            return Err("The tab is busy. Try again shortly.".into());
        }
        let arguments = args["params"].clone();
        check_params(&spec["params"], &arguments)?;
        let (response_tx, rx) = tokio::sync::oneshot::channel();
        let call_id = Uuid::new_v4().to_string();
        self.canvas.pending.insert(
            caller,
            SiteCall {
                call_id: call_id.clone(),
                request: request.to_string(),
                doc: doc.clone(),
            },
        );
        self.handle_mcp_command(
            McpCommand::InvokePageTool {
                call_id: call_id.clone(),
                tab_id: target,
                tool_name: tool,
                arguments,
                registration: Box::new(reg.clone()),
                response_tx,
            },
            window,
            cx,
        );
        let wait = self
            .runtime
            .spawn(async move { tokio::time::timeout(Duration::from_secs(16), rx).await });
        let request = request.to_owned();
        cx.spawn(async move |this, cx| {
            let response = wait.await;
            let _ = this.update(cx, |app, cx| {
                if !app
                    .canvas
                    .pending
                    .get(&caller)
                    .is_some_and(|call| call.call_id == call_id)
                {
                    return;
                }
                app.canvas.pending.remove(&caller);
                let allowed = app.canvas_visible(caller)
                    && app
                        .canvas
                        .library
                        .access(&doc, &defs)
                        .is_some_and(|g| read || g.actions)
                    && app.tabs.iter().any(|t| {
                        t.id == target
                            && t.binding_epoch.to_string() == epoch
                            && app.website_tab(t)
                            && t.tools.contains(&reg)
                            && app.website_allowed(t, &reg)
                    });
                let result = match response {
                    _ if !allowed => {
                        app.cancel_tool_call(&call_id, "Connection changed", cx);
                        Err("Connection changed. Choose a tab again.".into())
                    }
                    Ok(Ok(Ok(Ok(value)))) => website_result(value),
                    Ok(Ok(Ok(Err(_)))) => Err("The site refused or cancelled this request.".into()),
                    _ => {
                        app.cancel_tool_call(&call_id, "Canvas request ended", cx);
                        Err("Request expired. Check the site before retrying.".into())
                    }
                };
                if app
                    .webview_host
                    .as_ref()
                    .is_some_and(|h| h.canvas_active(caller))
                {
                    app.reply_internal(caller, request, result);
                }
            });
        })
        .detach();
        Ok(())
    }
}

fn website_result(value: ToolInvocationResult) -> Result<Value, String> {
    if !value.ok {
        return Err("The website reported an error. Check parameters and try again.".into());
    }
    let body = value
        .raw_result
        .or_else(|| {
            value.content.into_iter().next().map(|c| match c {
                ToolContentBlock::Json { data } => data,
                ToolContentBlock::Text { text } => {
                    serde_json::from_str(&text).unwrap_or(Value::String(text))
                }
            })
        })
        .ok_or("The website returned no result.")?;
    if body.to_string().len() > 256 * 1024 {
        return Err("Result too large. Narrow the request.".into());
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installed_views_cannot_manage_or_switch_documents() {
        let args = json!({"doc":"c_work"});
        assert!(permitted_in_app("read", &args, Some("c_work")));
        assert!(!permitted_in_app("read", &args, Some("c_other")));
        assert!(!permitted_in_app("action", &args, None));
        for op in ["grant", "revoke", "inventory", "install", "remove"] {
            assert!(!permitted_in_app(op, &args, Some("c_work")));
        }
        assert!(permitted_in_app("open", &json!({"slot":"manage"}), None));
    }
    #[test]
    fn only_reviewed_actions_and_parameters() {
        let defs = json!([{"id":"btn","run":{"action":"preferences","params":{"darkMode":true}}}]);
        assert!(registered_action(&json!({"block":"btn","part":"row"}), &defs).is_err());
        let approved = registered_action(&json!({"block":"btn","part":"button"}), &defs).unwrap();
        assert!(check_params(&approved["params"], &json!({"darkMode":false})).is_err());
        assert!(check_params(&approved["params"], &json!({"darkMode":true,"other":1})).is_err());
        assert!(check_params(&json!({"a":{"control":"b"}}), &json!({"a":{"value":true}})).is_err());
        for url in [
            "file:///a",
            "javascript:alert(1)",
            "https://user:pass@example.org",
            "ternlet://favorites",
            CANVAS,
        ] {
            assert!(destination(url).is_err());
        }
    }
}
