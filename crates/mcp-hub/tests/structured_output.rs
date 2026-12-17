//! Exercise the same JSON-RPC endpoint used by --mcp-stdio-bridge.
use std::time::Duration;

use mcp_hub::{BrowserSnapshot, McpCommand, TabExposurePolicy, TabToolsSnapshot, start_mcp_hub};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use webmcp_protocol::{TabId, ToolContentBlock, ToolDescriptor, ToolInvocationResult};

async fn send(stream: &mut BufReader<TcpStream>, msg: Value) {
    stream
        .get_mut()
        .write_all(format!("{msg}\n").as_bytes())
        .await
        .unwrap();
}

async fn response(stream: &mut BufReader<TcpStream>, id: u64) -> Value {
    let mut line = String::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_line(&mut line))
        .await
        .unwrap()
        .unwrap();
    let msg: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(msg["id"], id, "{msg}");
    assert!(msg.get("error").is_none(), "{msg}");
    msg["result"].clone()
}

async fn connect(addr: &str) -> BufReader<TcpStream> {
    let mut stream = BufReader::new(TcpStream::connect(addr).await.unwrap());
    send(
        &mut stream,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}
            }
        }),
    )
    .await;
    response(&mut stream, 1).await;
    send(
        &mut stream,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    stream
}

#[tokio::test]
async fn advertised_schema_has_structured_content_on_active_and_namespaced_tabs() {
    let (hub, mut commands) = start_mcp_hub().await.unwrap();
    let schema =
        json!({"type":"object", "required":["parts"],"properties":{"parts":{"type":"array"}}});
    let tool: ToolDescriptor = serde_json::from_value(json!({
        "name":"inspect", "description":"Inspect parts", "source":"imperativeDocument",
        "annotations":{"readOnlyHint":true}, "outputSchema":schema
    }))
    .unwrap();
    hub.update_snapshot(BrowserSnapshot {
        active_tools: vec![tool.clone()],
        all_tab_tools: vec![TabToolsSnapshot {
            id: TabId(2),
            title: "Example".into(),
            url: "https://example.test/".into(),
            origin: "https://example.test".into(),
            tools: vec![tool],
        }],
        exposure_policy: TabExposurePolicy::AllTabsNamespaced,
        ..Default::default()
    });
    let mut stream = connect(hub.stdio_bridge_addr()).await;
    send(
        &mut stream,
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    )
    .await;
    let list = response(&mut stream, 2).await;
    for (name, tab) in [("inspect", 1), ("tab2__inspect", 2)] {
        let advertised = list["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap();
        assert_eq!(advertised["outputSchema"], schema);
        send(
            &mut stream,
            json!({"jsonrpc":"2.0","id":tab+2,"method":"tools/call",
            "params":{"name":name,"arguments":{}}}),
        )
        .await;
        let command = tokio::time::timeout(Duration::from_secs(5), commands.recv())
            .await
            .unwrap()
            .unwrap();
        let McpCommand::InvokePageTool {
            tab_id,
            tool_name,
            call_id,
            response_tx,
            ..
        } = command
        else {
            panic!("expected page call")
        };
        assert_eq!(tab_id, TabId(tab));
        assert_eq!(tool_name, "inspect");
        let raw = json!({"parts":[{"id":"bell","active":false,"offset":[0,1.5,null]}]});
        let text = serde_json::to_string_pretty(&raw).unwrap();
        response_tx
            .send(Ok(ToolInvocationResult {
                call_id,
                tool_name,
                ok: true,
                content: vec![ToolContentBlock::Text { text: text.clone() }],
                raw_result: Some(raw.clone()),
                error: None,
                duration_ms: 1,
            }))
            .unwrap();
        let result = response(&mut stream, tab + 2).await;
        assert_eq!(result["isError"], false);
        assert_eq!(result["content"][0]["text"], text);
        assert_eq!(result["structuredContent"], raw);
    }
}

#[tokio::test]
async fn client_timeout_closes_the_pending_page_approval() {
    let (hub, mut commands) = start_mcp_hub().await.unwrap();
    hub.set_approval_timeout(None);
    let write = serde_json::from_value(json!({
        "name": "new_draft", "description": "Open a temporary draft", "source": "imperativeDocument"
    }))
    .unwrap();
    hub.update_snapshot(BrowserSnapshot {
        active_tools: vec![write],
        ..Default::default()
    });
    let mut stream = connect(hub.stdio_bridge_addr()).await;
    send(
        &mut stream,
        json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "new_draft", "arguments": {}}
        }),
    )
    .await;
    let command = tokio::time::timeout(Duration::from_secs(5), commands.recv())
        .await
        .unwrap()
        .unwrap();
    let McpCommand::InvokePageTool {
        mut response_tx, ..
    } = command
    else {
        panic!("expected page call");
    };
    assert!(!response_tx.is_closed());
    send(
        &mut stream,
        json!({
            "jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": 2, "reason": "client timed out"}
        }),
    )
    .await;
    // The approval dialog uses this exact channel to detect abandoned requests.
    tokio::time::timeout(Duration::from_secs(3), response_tx.closed())
        .await
        .expect("cancelled call is still waiting for approval");
    let cleanup = tokio::time::timeout(Duration::from_secs(3), commands.recv())
        .await
        .unwrap();
    assert!(matches!(cleanup, Some(McpCommand::PruneAbandonedApprovals)));
}
