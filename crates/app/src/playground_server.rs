use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use anyhow::Result;

/// Starts a tiny loopback HTTP server serving the bundled WebMCP Playground HTML.
///
/// Using an ephemeral `127.0.0.1:0` origin gives the playground a real HTTP origin
/// (so `window.location.origin`, `fetch`, forms, and WebMCP origin tracking behave
/// identically to real websites).
pub fn start_playground_server() -> Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let base_url = format!("http://127.0.0.1:{}/", addr.port());

    thread::Builder::new()
        .name("playground-http".to_string())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]);

                let (body, extra_headers) = page_for_request(&request);
                let body = body.as_bytes();
                let header = format!(
                    "HTTP/1.1 200 OK\r\n\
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

/// Picks the page for a raw HTTP request: the Favorites page for `/favorites`,
/// otherwise the WebMCP playground. The Favorites page may not be framed by other sites.
fn page_for_request(request: &str) -> (&'static str, &'static str) {
    let path = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/");
    let path = path.split(['?', '#']).next().unwrap_or("/");
    if path == crate::favorites::FAVORITES_PATH || path == "/favorites/" {
        (
            crate::favorites::FAVORITES_HTML,
            "X-Frame-Options: DENY\r\nContent-Security-Policy: frame-ancestors 'none'\r\n",
        )
    } else {
        (webmcp_bridge_js::PLAYGROUND_HTML, "")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_favorites_and_falls_back_to_playground() {
        let (body, headers) = page_for_request("GET /favorites?x=1 HTTP/1.1\r\nHost: a\r\n\r\n");
        assert!(body.contains("list_favorites"));
        assert!(headers.contains("X-Frame-Options: DENY"));
        let (body, headers) = page_for_request("GET / HTTP/1.1\r\n\r\n");
        assert!(body.contains("registerTool") && !body.contains("list_favorites"));
        assert!(headers.is_empty());
    }
}
