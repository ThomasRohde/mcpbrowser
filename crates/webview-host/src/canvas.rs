//! A reserved, stable origin for IndexedDB. A URL alone conveys no authority:
//! only a dedicated controller with an in-memory asset handler can serve it.
pub const CANVAS: &str = "https://canvas.ternlet.invalid/";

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
