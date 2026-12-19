//! WebView2's NewWindowRequested exposes the target and user initiation,
//! but no mouse button. This one-shot hint affects *focus only*. It can
//! never create a tab, authorize a URL, or choose the destination.
use std::time::{Duration, Instant};
use webmcp_protocol::BridgeConfig;

const PREFIX: &str = "ternlet:background-link:";
const LISTENER: &str = r#"
;(() => {
    if (window !== window.top) return;
    // Send at press, before the engine follows the link on release.
    window.addEventListener("mousedown", event => {
        if (!event.isTrusted || event.shiftKey || event.altKey ||
            !(event.button === 1 || (event.button === 0 && event.ctrlKey))) return;
        const link = event.composedPath().find(node =>
            node instanceof HTMLAnchorElement || node instanceof HTMLAreaElement);
        if (!link || !link.hasAttribute("href") || !/^https?:$/.test(link.protocol)) return;
        window.chrome.webview.postMessage("ternlet:background-link:" + link.href);
    }, {capture:true, passive:true});
})();
"#;

pub(super) fn init_script(config: &BridgeConfig) -> String {
    let mut script = webmcp_bridge_js::build_init_script(config);
    script.push_str(LISTENER);
    script
}

#[derive(Default)]
pub(super) struct Gesture(Option<(Instant, String)>);

impl Gesture {
    pub fn observe(&mut self, json: &str) -> bool {
        if !json.starts_with("\"ternlet:background-link:") || json.len() > 32768 {
            return false;
        }
        if let Ok(value) = serde_json::from_str::<String>(json) {
            if let Some(link) = value.strip_prefix(PREFIX) {
                if link.starts_with("https://") || link.starts_with("http://") {
                    self.0 = Some((Instant::now(), link.to_owned()));
                }
            }
        }
        true
    }
    pub fn background(&mut self, initiated: bool, target: &str, ctrl: bool, shift: bool) -> bool {
        let hint = self.0.take();
        initiated
            && !shift
            && (ctrl
                || hint.is_some_and(|(when, link)| {
                    when.elapsed() < Duration::from_secs(2) && link == target
                }))
    }
    pub fn clear(&mut self) {
        self.0 = None;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_matching_engine_event_consumes_focus_hint_once() {
        let mut g = Gesture::default();
        const URL: &str = "https://example.test/a";
        let event = serde_json::to_string(&format!("{PREFIX}{URL}")).unwrap();
        assert!(!g.observe(r#"{"type":"internalRequest"}"#));
        assert!(g.observe(&event));
        assert!(!g.background(false, URL, false, false));
        assert!(!g.background(true, URL, false, false));
        g.observe(&event);
        assert!(!g.background(true, "https://other.test/", false, false));
        g.observe(&event);
        assert!(g.background(true, URL, false, false));
        assert!(!g.background(true, URL, false, false));
        assert!(g.background(true, URL, true, false));
        assert!(!g.background(true, URL, true, true));
        g.observe(&event);
        g.clear();
        assert!(!g.background(true, URL, false, false));
    }
}
