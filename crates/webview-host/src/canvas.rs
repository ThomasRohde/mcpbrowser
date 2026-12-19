//! A reserved, stable origin for IndexedDB. A URL alone conveys no authority:
//! only a dedicated controller with an in-memory asset handler can serve it.
pub const CANVAS: &str = "https://canvas.ternlet.invalid/";
pub const PUBLISHED: &str = "https://thomasrohde.github.io/ternlet/canvas/";
// Intercepted locally as a gesture, never navigated. Neither URL carries data.
pub(crate) const OPEN: &str = "https://canvas.ternlet.invalid/#open-from-web";
pub const RECEIVE: &str = "https://canvas.ternlet.invalid/#receive";

pub fn is_published(url: &str) -> bool {
    matches!(
        url.split(['?', '#'])
            .next()
            .and_then(|u| u.strip_prefix(PUBLISHED)),
        Some("" | "index.html")
    )
}

pub(crate) fn public_operation(op: &str) -> bool {
    matches!(
        op,
        "canvas.handoff.probe" | "canvas.handoff.send" | "canvas.handoff.cancel"
    )
}

// A history.replaceState from another page on the Pages origin cannot opt in.
// Invalidate synchronously at navigation start, even for same-URL reloads.
#[derive(Default)]
pub(crate) struct PublishedNavigation {
    candidate: Option<u64>,
    pub document: Option<u64>,
}

impl PublishedNavigation {
    pub fn start(&mut self, id: Option<u64>, uri: &str) {
        self.document = None;
        self.candidate = id.filter(|_| is_published(uri));
    }

    pub fn commit(&mut self, id: Option<u64>, uri: &str) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.document = id
            .filter(|n| Some(*n) == self.candidate && is_published(uri))
            .map(|_| NEXT.fetch_add(1, Ordering::Relaxed));
    }
}

// Web messages alone cannot establish user intent. Only a popup from the
// top frame with WebView2's own gesture flag can start the one-shot exchange.
#[cfg(windows)]
pub(super) fn gesture(
    view: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
    args: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2NewWindowRequestedEventArgs,
) -> windows_core::Result<Option<String>> {
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_20, ICoreWebView2FrameInfo2, ICoreWebView2NewWindowRequestedEventArgs3,
        },
        take_pwstr,
    };
    use windows_core::{BOOL, Interface, PWSTR};
    let mut user = BOOL::default();
    let (mut top, mut sender) = (0, 0);
    let mut uri = PWSTR::null();
    unsafe {
        args.IsUserInitiated(&mut user)?;
        if !user.as_bool() {
            return Ok(None);
        }
        let frame = args
            .cast::<ICoreWebView2NewWindowRequestedEventArgs3>()?
            .OriginalSourceFrameInfo()?;
        view.cast::<ICoreWebView2_20>()?.FrameId(&mut top)?;
        frame
            .cast::<ICoreWebView2FrameInfo2>()?
            .FrameId(&mut sender)?;
        if top != sender {
            return Ok(None);
        }
        frame.Source(&mut uri)?;
    }
    let url = take_pwstr(uri);
    Ok(is_published(&url).then_some(url))
}

pub fn is_canvas(url: &str) -> bool {
    url.split('#').next() == Some(CANVAS)
}

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

#[cfg(windows)]
pub(super) fn attach(
    view: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
    environment: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment,
) -> windows_core::Result<()> {
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        WebResourceRequestedEventHandler, take_pwstr,
    };
    use windows::Win32::UI::Shell::SHCreateMemStream;
    use windows_core::{HSTRING, PWSTR, w};
    let env = environment.clone();
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let mut uri = PWSTR::null();
        unsafe {
            args.Request()?.Uri(&mut uri)?;
        }
        let url = take_pwstr(uri);
        let path = url.split('#').next().and_then(|s| s.strip_prefix(CANVAS));
        let content = path.and_then(|p| asset(if p.is_empty() { "index.html" } else { p }));
        let (mime, bytes) = content.unwrap_or(("text/plain", b"Unavailable"));
        let headers = HSTRING::from(format!(
            "Content-Type: {mime}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; frame-src 'none'; frame-ancestors 'none'; worker-src 'none'; img-src 'self' data:; object-src 'none'; base-uri 'none'; form-action 'none'"
        ));
        unsafe {
            let stream = SHCreateMemStream(Some(bytes));
            let (code, reason) = if content.is_some() {
                (200, w!("OK"))
            } else {
                (404, w!("Not Found"))
            };
            let response =
                env.CreateWebResourceResponse(stream.as_ref(), code, reason, &headers)?;
            args.SetResponse(&response)?;
        }
        Ok(())
    }));
    let mut token = 0;
    unsafe {
        view.AddWebResourceRequestedFilter(
            w!("https://canvas.ternlet.invalid/*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        )?;
        view.add_WebResourceRequested(&handler, &mut token)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_committed_published_document_can_offer_a_copy() {
        for uri in [
            "http://thomasrohde.github.io/ternlet/canvas/",
            "https://thomasrohde.github.io.evil.test/ternlet/canvas/",
            "https://thomasrohde.github.io@evil.test/ternlet/canvas/",
            "https://thomasrohde.github.io/other/#/ternlet/canvas/",
            "https://thomasrohde.github.io/ternlet/canvas/other",
            "https://thomasrohde.github.io/ternlet/canvas/index.html/extra",
            "http://127.0.0.1:4178/canvas/",
            CANVAS,
            RECEIVE,
        ] {
            assert!(!is_published(uri));
        }
        assert!(is_published(&format!(
            "{PUBLISHED}index.html?view=1#doc=c_first"
        )));
        assert!(!public_operation("canvas.grant"));
        assert!(!public_operation("canvas.receive"));
        assert!(public_operation("canvas.handoff.send"));
        let mut nav = PublishedNavigation::default();
        nav.start(Some(1), "https://thomasrohde.github.io/other/");
        nav.commit(Some(1), PUBLISHED);
        assert!(nav.document.is_none());
        nav.start(Some(2), PUBLISHED);
        nav.commit(Some(1), PUBLISHED);
        assert!(nav.document.is_none());
        nav.commit(Some(2), PUBLISHED);
        let first = nav.document.unwrap();
        nav.start(Some(3), PUBLISHED);
        assert!(nav.document.is_none());
        nav.commit(Some(3), PUBLISHED);
        assert_ne!(nav.document.unwrap(), first);
    }
    #[test]
    fn exact_origin_and_entry_only() {
        assert!(is_canvas(CANVAS));
        assert!(is_canvas(&format!("{CANVAS}#doc=c_1")));
        for other in [
            "http://canvas.ternlet.invalid/",
            "https://canvas.ternlet.invalid.example/",
            "https://canvas.ternlet.invalid@evil.test/",
            "https://canvas.ternlet.invalid/?doc=abc",
            "https://canvas.ternlet.invalid/js/app.js",
            "https://thomasrohde.github.io/ternlet/canvas/",
        ] {
            assert!(!is_canvas(other));
        }
        assert!(asset("js/app.js").is_some());
        assert!(asset("../Cargo.toml").is_none());
    }
}
