//! Exercise the real helper executable against a private loopback endpoint.
//! The adapter deliberately keeps its input pipe open after the turn ends.
#![cfg(windows)]

use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    process::Command,
    time::timeout,
};
use uuid::Uuid;

#[tokio::test]
async fn closing_a_private_turn_stops_the_bridge_even_with_an_open_input_pipe() {
    let endpoint = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let key = Uuid::new_v4().simple().to_string();
    let address = format!("{}/{key}", endpoint.local_addr().unwrap());
    let profile = std::env::temp_dir().join(format!("ternlet-bridge-{}", Uuid::new_v4()));
    std::fs::create_dir(&profile).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_ternlet"))
        .args(["--mcp-stdio-bridge", &address])
        .current_dir(&profile)
        .env("LOCALAPPDATA", &profile)
        .env("APPDATA", &profile)
        .env("WEBVIEW2_USER_DATA_FOLDER", &profile)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    // Child::wait closes an owned stdin. Keep the writer outside the child
    // so only the browser's end of the connection signals shutdown.
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();
    let result = timeout(Duration::from_secs(10), async {
        let (mut socket, _) = endpoint.accept().await.unwrap();
        let mut token = [0; 32];
        socket.read_exact(&mut token).await.unwrap();
        assert_eq!(token.as_slice(), key.as_bytes());

        // Exchange a complete line in each direction so the helper has
        // started reading the provider's next line before losing its socket.
        input.write_all(b"ping\n").await.unwrap();
        let mut bytes = [0; 5];
        socket.read_exact(&mut bytes).await.unwrap();
        assert_eq!(&bytes, b"ping\n");
        socket.write_all(b"pong\n").await.unwrap();
        output.read_exact(&mut bytes).await.unwrap();
        assert_eq!(&bytes, b"pong\n");
        drop(socket);
        child.wait().await.unwrap()
    })
    .await;
    if result.is_err() {
        let _ = child.kill().await;
    }
    drop(input);
    std::fs::remove_dir(&profile).unwrap();
    let status = result.expect("MCP bridge hung after the private connection closed");
    assert!(status.success(), "bridge exited with {status}");
}
