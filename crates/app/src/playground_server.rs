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
                let _ = stream.read(&mut buf);

                let body = webmcp_bridge_js::PLAYGROUND_HTML.as_bytes();
                let header = format!(
                    "HTTP/1.1 200 OK\r\n\
                     Content-Type: text/html; charset=utf-8\r\n\
                     Content-Length: {}\r\n\
                     Cache-Control: no-store\r\n\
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
