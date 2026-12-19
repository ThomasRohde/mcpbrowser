//! A one-way copy. The web tab receives only a gesture challenge and a final
//! acknowledgement. The private payload is consumed by one new controller in
//! this BrowserApp (and therefore this profile), never by a URL or an MCP tool.
use super::super::{BrowserApp, ChatEntry, TabId, TabState, Uuid};
use super::library::valid_doc;
use gpui_kit::{Context, Window};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use webview_host::canvas::{RECEIVE, is_published};

const TTL: Duration = Duration::from_secs(30);
const INTERRUPTED: &str = "The transfer was interrupted. Return to the web canvas and try again.";
const INVALID: &str = "This copy could not be validated. Check the original or update Ternlet.";
const EXPIRED: &str = "This transfer expired. Open the document from the web canvas again.";

pub(super) struct Transfer {
    source: TabId,
    url: String,
    document: u64,
    ticket: Uuid,
    expires: Instant,
    delivery: Option<Delivery>,
}

struct Delivery {
    request: String,
    destination: TabId,
    started: bool,
    receipt: Uuid,
    payload: Option<Value>,
}

impl Transfer {
    fn matches(&self, id: TabId, url: &str, document: Option<u64>) -> bool {
        self.source == id
            && self.url == url
            && document == Some(self.document)
            && self.expires > Instant::now()
    }

    fn destination(&self) -> Option<TabId> {
        self.delivery.as_ref().map(|d| d.destination)
    }

    fn navigation_interrupts(&mut self, id: TabId, url: &str) -> bool {
        if id == self.source {
            return true;
        }
        let Some(d) = self.delivery.as_mut().filter(|d| d.destination == id) else {
            return false;
        };
        let interrupted = d.started || url != RECEIVE;
        d.started = true;
        interrupted
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CopyRequest {
    ticket: Uuid,
    doc: String,
    revision: u64,
    format: String,
    version: u8,
    content: String,
    view: View,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct View {
    top: f64,
    left: f64,
    zoom: f64,
    selected: Vec<String>,
    appearance: String,
    review_only: bool,
    agent: bool,
}

// Check the transport envelope and bounds before creating a controller.
// The compiled editor independently applies the full versioned fromExport
// validators (including CSS scoping, formulas, actions and live definitions).
fn validate(args: Value, ticket: Uuid, url: &str) -> Result<Value, &'static str> {
    let source = url.split_once('#').map(|(_, hash)| hash);
    if args["start"] == true {
        if source.is_some_and(|s| !matches!(s, "" | "home"))
            || args.as_object().is_none_or(|o| o.len() != 3)
            || !args["agent"].is_boolean()
            || args["ticket"] != ticket.to_string()
        {
            return Err(INVALID);
        }
        return Ok(json!({"start":true,"agent":args["agent"]}));
    }
    let copy: CopyRequest = serde_json::from_value(args).map_err(|_| INVALID)?;
    if copy.ticket != ticket
        || copy.version != 2
        || copy.format != "webmcp-canvas"
        || !valid_doc(&copy.doc)
        || source != Some(format!("doc={}", copy.doc).as_str())
        || copy.revision == 0
        || copy.revision > 9_007_199_254_740_991
        || !(0.5..=2.0).contains(&copy.view.zoom)
        || !(0.0..=50_000_000.0).contains(&copy.view.top)
        || !(0.0..=50_000_000.0).contains(&copy.view.left)
        || copy.view.selected.len() > 50
        || copy.view.selected.iter().any(|id| id.len() > 40)
        || !matches!(copy.view.appearance.as_str(), "light" | "dark")
    {
        return Err(INVALID);
    }
    if copy.content.len() > 8 * 1024 * 1024 {
        return Err("Canvas supports documents up to 8 MiB.");
    }
    let doc: Value = serde_json::from_str(&copy.content).map_err(|_| INVALID)?;
    if doc.as_object().is_none_or(|o| o.len() != 5)
        || doc["title"]
            .as_str()
            .is_none_or(|s| s.encode_utf16().count() > 200)
        || !doc["theme"].is_object()
        || !doc["css"].is_string()
        || !doc["threads"].is_array()
    {
        return Err(INVALID);
    }
    let blocks = doc["blocks"].as_array().ok_or(INVALID)?;
    if blocks.len() > 2000
        || blocks.iter().any(|b| {
            let p = &b["props"];
            b["id"]
                .as_str()
                .is_none_or(|id| id.is_empty() || id.len() > 40)
                || !b["type"].is_string()
                || !p.is_object()
                || (!p["live"].is_null()
                    && (b["type"] != "table" || p["rows"].as_array().is_none_or(|r| !r.is_empty())))
        })
    {
        return Err(INVALID);
    }
    // Preserve the original JSON bytes, including number precision. No web
    // identity is used as a trusted editor id, grant, or installation key.
    Ok(
        json!({"source":copy.doc,"revision":copy.revision,"version":copy.version,
        "format":copy.format,"content":copy.content,"view":copy.view}),
    )
}

impl BrowserApp {
    fn published_document(&self, id: TabId, url: &str) -> Option<u64> {
        self.tabs
            .iter()
            .find(|t| t.id == id && !t.is_inprivate && t.url == url)?;
        self.webview_host.as_ref()?.canvas_source(id, url)
    }

    pub(in crate::browser) fn start_handoff(
        &mut self,
        id: TabId,
        url: String,
        document: u64,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab_id != id
            || self.published_document(id, &url) != Some(document)
            || self.omnibox.open
            || self.command_palette_open
            || self.settings_sheet_open
        {
            return;
        }
        if self
            .canvas
            .handoff
            .as_ref()
            .is_some_and(|t| t.expires > Instant::now() && t.delivery.is_some())
        {
            self.reply_internal(
                id,
                "canvas.gesture".into(),
                Err("Another canvas is opening. Try again shortly.".into()),
            );
            return;
        }
        if self.canvas.handoff.is_some() {
            self.finish_handoff(Err(EXPIRED.into()));
        }
        let ticket = Uuid::new_v4();
        self.canvas.handoff = Some(Transfer {
            source: id,
            url,
            document,
            ticket,
            expires: Instant::now() + TTL,
            delivery: None,
        });
        self.reply_internal(id, "canvas.gesture".into(), Ok(json!({"ticket":ticket})));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TTL).await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .canvas
                    .handoff
                    .as_ref()
                    .is_some_and(|t| t.ticket == ticket)
                {
                    this.finish_handoff(Err(EXPIRED.into()));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn finish_handoff(&mut self, result: Result<Value, String>) {
        let Some(t) = self.canvas.handoff.take() else {
            return;
        };
        // A pending controller has never entered the tab strip, user session
        // or MCP snapshots. Dispose it on failure, even if creation is pending.
        if result.is_err() {
            if let (Some(id), Some(host)) = (t.destination(), &self.webview_host) {
                host.close_tab(id);
            }
        }
        if self.published_document(t.source, &t.url) == Some(t.document) {
            if let Some(d) = t.delivery {
                self.reply_internal(t.source, d.request, result);
            }
        }
    }

    pub(in crate::browser) fn interrupt_handoff(&mut self, id: TabId) {
        if self
            .canvas
            .handoff
            .as_ref()
            .is_some_and(|t| t.source == id || t.destination() == Some(id))
        {
            self.finish_handoff(Err(INTERRUPTED.into()));
        }
    }

    pub(in crate::browser) fn handoff_navigation(&mut self, id: TabId, url: &str) {
        if self
            .canvas
            .handoff
            .as_mut()
            .is_some_and(|t| t.navigation_interrupts(id, url))
        {
            self.finish_handoff(Err(INTERRUPTED.into()));
        }
    }

    pub(in crate::browser) fn handle_handoff(
        &mut self,
        id: TabId,
        url: &str,
        request: String,
        op: &str,
        args: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if url == RECEIVE {
            if !self
                .webview_host
                .as_ref()
                .is_some_and(|host| host.canvas_destination(id))
            {
                return;
            }
            let result = self.receive_handoff(id, op, args, window, cx);
            self.reply_internal(id, request, result.map_err(String::from));
            return;
        }
        if !is_published(url) {
            return;
        }
        let document = self.published_document(id, url);
        if op == "probe" {
            let status = if document.is_some() {
                "available"
            } else {
                "restricted"
            };
            self.reply_internal(id, request, Ok(json!({"protocol":1,"status":status})));
            return;
        }
        let Some(t) = self.canvas.handoff.as_ref().filter(|t| {
            t.matches(id, url, document)
                && t.delivery.is_none()
                && args["ticket"] == t.ticket.to_string()
        }) else {
            self.reply_internal(id, request, Err(EXPIRED.into()));
            return;
        };
        if op == "cancel" || self.active_tab_id != id {
            self.canvas.handoff = None;
            self.reply_internal(id, request, Err(INTERRUPTED.into()));
            return;
        }
        if op != "send" {
            return;
        }
        let data = match validate(args, t.ticket, url) {
            Ok(data) => data,
            Err(error) => {
                self.canvas.handoff = None;
                self.reply_internal(id, request, Err(error.into()));
                return;
            }
        };
        let destination = TabId(self.next_tab_id);
        let receipt = Uuid::new_v4();
        self.canvas.handoff.as_mut().unwrap().delivery = Some(Delivery {
            request,
            destination,
            started: false,
            receipt,
            payload: Some(data),
        });
        // Stage a dedicated controller in this profile. It is not a browser
        // tab yet, so even an all-tabs client cannot discover or target it.
        self.next_tab_id += 1;
        self.webview_host
            .as_ref()
            .unwrap()
            .create_tab(destination, RECEIVE.into());
        cx.notify();
    }

    fn receive_handoff(
        &mut self,
        id: TabId,
        op: &str,
        args: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, &'static str> {
        let t = self
            .canvas
            .handoff
            .as_ref()
            .filter(|t| t.destination() == Some(id))
            .ok_or(EXPIRED)?;
        let source = t.source;
        if !t.matches(source, &t.url, self.published_document(source, &t.url)) {
            self.finish_handoff(Err(INTERRUPTED.into()));
            return Err(INTERRUPTED);
        }
        let d = self
            .canvas
            .handoff
            .as_mut()
            .unwrap()
            .delivery
            .as_mut()
            .unwrap();
        if !d.started {
            return Err(INTERRUPTED);
        }
        if op == "take" {
            let payload = d.payload.take().ok_or(EXPIRED)?;
            return Ok(json!({"receipt":d.receipt,"payload":payload}));
        }
        if d.payload.is_some() || args["receipt"] != d.receipt.to_string() {
            return Err(EXPIRED);
        }
        match op {
            "accepted" => {
                self.finish_handoff(Ok(json!({"accepted":true})));
                let mut tab = TabState::new(id, RECEIVE.into());
                tab.webview_created = true;
                tab.loading = false;
                tab.ready = true;
                tab.title = "Ternlet Canvas".into();
                self.tabs.push(tab);
                // A gesture belongs to the source document, even if the user
                // switched away before the recipient acknowledged the copy.
                if self.agents.sessions.get(&source).is_some_and(|s| s.busy()) {
                    self.stop_agent(source, window, cx);
                    self.push_chat_entry(
                        source,
                        ChatEntry::Notice {
                            text: "The canvas opened in a new tab. I stopped the turn on the web original. Continue in the built-in editor.".into(),
                            is_error: false,
                        },
                        cx,
                    );
                }
                if self.active_tab_id == source {
                    self.switch_tab(id, window, cx);
                }
                Ok(Value::Null)
            }
            "failed" => {
                self.finish_handoff(Err("Ternlet couldn’t save the copy. Check storage or update Ternlet, then try again.".into()));
                Ok(Value::Null)
            }
            _ => Err(EXPIRED),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use webview_host::canvas::PUBLISHED;

    fn example() -> (String, Uuid, Value) {
        let url = format!("{PUBLISHED}#doc=c_web");
        let ticket = Uuid::new_v4();
        let content = json!({
            "title":"Observatory","theme":{},"css":"","threads":[],
            "blocks":[{"id":"work","type":"table","props":{"rows":[],"live":{"source":"tabs"}}}]
        });
        (
            url,
            ticket,
            json!({
                "ticket":ticket,"doc":"c_web","revision":92,"format":"webmcp-canvas","version":2,
                "content":content.to_string(),
                "view":{"zoom":1.25,"left":0.0,"top":8.5,"selected":["work"],"appearance":"dark","reviewOnly":true,"agent":false}
            }),
        )
    }

    #[test]
    fn copies_only_versioned_content_for_the_initiating_document() {
        let (url, ticket, request) = example();
        let received = validate(request.clone(), ticket, &url).unwrap();
        assert_eq!(received["content"], request["content"]);
        assert_eq!(received["view"], request["view"]);
        assert!(received.get("ticket").is_none() && received.get("doc").is_none());
        assert!(validate(request.clone(), Uuid::new_v4(), &url).is_err());
        for other in [
            PUBLISHED.to_owned(),
            format!("{PUBLISHED}#doc=c_elsewhere"),
            format!("{url}&doc=c_x"),
        ] {
            assert!(validate(request.clone(), ticket, &other).is_err());
        }
        for (field, invalid) in [
            ("version", json!(3)),
            ("version", json!(1)),
            ("format", json!("html")),
            ("revision", json!(0)),
            ("actions", json!(true)),
            ("grants", json!(["tabs"])),
            ("content", json!("malformed")),
            ("content", json!("x".repeat(8 * 1024 * 1024 + 1))),
        ] {
            let mut changed = request.clone();
            changed[field] = invalid;
            assert!(validate(changed, ticket, &url).is_err(), "{field}");
        }
        let mut changed = request.clone();
        changed["view"]["zoom"] = json!(20);
        assert!(validate(changed, ticket, &url).is_err());
        for key in ["id", "grants", "history", "projection", "live_rows"] {
            let mut bad = request.clone();
            let mut content: Value =
                serde_json::from_str(bad["content"].as_str().unwrap()).unwrap();
            if key == "live_rows" {
                content["blocks"][0]["props"]["rows"] = json!([["private"]]);
            } else {
                content[key] = json!("untrusted");
            }
            bad["content"] = json!(content.to_string());
            assert!(validate(bad, ticket, &url).is_err(), "{key}");
        }
    }

    #[test]
    fn starting_empty_cannot_smuggle_a_document_or_replace_an_open_one() {
        let (url, ticket, request) = example();
        let mut home = json!({"start":true,"ticket":ticket,"agent":true});
        assert_eq!(
            validate(home.clone(), ticket, PUBLISHED).unwrap(),
            json!({"start":true,"agent":true})
        );
        assert!(validate(home.clone(), ticket, &url).is_err());
        home["content"] = request["content"].clone();
        assert!(validate(home, ticket, PUBLISHED).is_err());
    }

    #[test]
    fn transfer_expires_and_is_bound_to_both_tabs_and_one_navigation() {
        let (url, ticket, request) = example();
        let mut transfer = Transfer {
            source: TabId(3),
            url: url.clone(),
            document: 81,
            ticket,
            expires: Instant::now() + TTL,
            delivery: Some(Delivery {
                request: "reply".into(),
                destination: TabId(5),
                started: false,
                receipt: Uuid::new_v4(),
                payload: Some(request),
            }),
        };
        assert!(transfer.matches(TabId(3), &url, Some(81)));
        assert!(!transfer.matches(TabId(4), &url, Some(81)));
        assert!(!transfer.matches(TabId(3), PUBLISHED, Some(81)));
        assert!(!transfer.matches(TabId(3), &url, Some(82)));
        assert!(!transfer.matches(TabId(3), &url, None));
        assert!(!transfer.navigation_interrupts(TabId(4), RECEIVE));
        assert!(!transfer.navigation_interrupts(TabId(5), RECEIVE));
        assert!(transfer.navigation_interrupts(TabId(5), RECEIVE));
        assert!(transfer.navigation_interrupts(TabId(3), &url));
        transfer.delivery.as_mut().unwrap().started = false;
        assert!(transfer.navigation_interrupts(TabId(5), PUBLISHED));
        transfer.expires = Instant::now();
        assert!(!transfer.matches(TabId(3), &url, Some(81)));
    }
}
