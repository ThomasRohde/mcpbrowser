use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use anyhow::Result;

/// The test fixture gets a new loopback port on each launch. Only the exact
/// built-in address gets an alias; other local servers keep their own URLs.
pub const PLAYGROUND_ALIAS: &str = "ternlet://playground";

pub fn persistent_url<'a>(url: &'a str, playground_url: &str) -> &'a str {
    if !playground_url.is_empty() && url.trim_end_matches('/') == playground_url.trim_end_matches('/') {
        PLAYGROUND_ALIAS
    } else {
        url
    }
}

pub fn is_alias(raw: &str) -> bool {
    let url = raw.trim().trim_end_matches('/');
    url.eq_ignore_ascii_case(PLAYGROUND_ALIAS) || url.eq_ignore_ascii_case("mcpbrowser://playground")
}

pub fn resolve_alias(raw: &str, playground_url: &str) -> Option<String> {
    is_alias(raw).then(|| playground_url.to_string())
}

/// Starts a tiny loopback HTTP server serving the bundled WebMCP Playground HTML.
///
/// Using an ephemeral `127.0.0.1:0` origin gives the playground a real HTTP origin
/// (so `window.location.origin`, `fetch`, forms, and WebMCP origin tracking behave
/// identically to real websites).
pub fn start_playground_server() -> Result<String> {
    start_local_page_server(LocalPage::Playground)
}

/// Starts a separate loopback server for the built-in Favorites page. It gets its own
/// origin (port) so no other page, the playground included, shares an origin with it.
pub fn start_favorites_server() -> Result<String> {
    start_local_page_server(LocalPage::Favorites)
}

#[derive(Clone, Copy)]
enum LocalPage {
    Playground,
    Favorites,
}

fn start_local_page_server(kind: LocalPage) -> Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let base_url = format!("http://127.0.0.1:{}/", addr.port());

    thread::Builder::new()
        .name(
            match kind {
                LocalPage::Playground => "playground-http",
                LocalPage::Favorites => "favorites-http",
            }
            .to_string(),
        )
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]);

                if request.starts_with("GET /ternlet.png ") {
                    let icon = include_bytes!("../../../assets/ternlet-small.png");
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", icon.len());
                    let _ = stream.write_all(icon);
                    continue;
                }
                let (status, body, extra_headers) = page_for_request(kind, &request);
                let body = body.as_bytes();
                let header = format!(
                    "HTTP/1.1 {status}\r\n\
                     Content-Type: text/html; charset=utf-8\r\n\
                     Content-Length: {}\r\n\
                     Cache-Control: no-store\r\n\
                     {extra_headers}\
                     Connection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        })?;

    Ok(base_url)
}

/// Picks the response for a raw HTTP request. The playground server serves the
/// playground for every path. The Favorites server serves the Favorites page at
/// `/favorites` only, and that page may not be framed.
fn page_for_request(kind: LocalPage, request: &str) -> (&'static str, &'static str, &'static str) {
    match kind {
        LocalPage::Playground => ("200 OK", webmcp_bridge_js::PLAYGROUND_HTML, ""),
        LocalPage::Favorites => {
            let path = request
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/");
            let path = path.split(['?', '#']).next().unwrap_or("/");
            if path == crate::favorites::FAVORITES_PATH || path == "/favorites/" {
                (
                    "200 OK",
                    crate::favorites::FAVORITES_HTML,
                    "X-Frame-Options: DENY\r\nContent-Security-Policy: frame-ancestors 'none'\r\n",
                )
            } else {
                (
                    "404 Not Found",
                    "<!doctype html><title>Not found</title>Not found",
                    "",
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_server_serves_only_favorites() {
        let (status, body, headers) = page_for_request(
            LocalPage::Favorites,
            "GET /favorites?x=1 HTTP/1.1\r\nHost: a\r\n\r\n",
        );
        assert_eq!(status, "200 OK");
        assert!(body.contains("list_favorites"));
        assert!(headers.contains("X-Frame-Options: DENY"));
        let (status, body, _) = page_for_request(LocalPage::Favorites, "GET / HTTP/1.1\r\n\r\n");
        assert_eq!(status, "404 Not Found");
        assert!(!body.contains("registerTool"));
    }

    #[test]
    fn playground_server_never_serves_favorites() {
        let (status, body, headers) =
            page_for_request(LocalPage::Playground, "GET /favorites HTTP/1.1\r\n\r\n");
        assert_eq!(status, "200 OK");
        assert!(body.contains("registerTool") && !body.contains("list_favorites"));
        assert!(headers.is_empty());
    }
}
