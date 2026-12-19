//! Real provider loops, synthetic network peers. Both requests must be in
//! flight at the barrier before either can receive a response.
use agent_host::{
    AgentEvent, AgentKind, AgentPreferences, AgentSessionHandle, DirectApiConfig,
    SessionOptionChoice, SessionSelector, SessionSelectorRole, spawn_agent_session,
    spawn_agent_session_with_preferences,
};
use mcp_hub::{AgentChannel, BrowserSnapshot, McpHubHandle, start_mcp_hub};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::mpsc::{self, UnboundedReceiver},
    time::{Duration, timeout},
};

#[path = "parallel/acp.rs"]
mod acp;
#[cfg(windows)]
#[path = "parallel/cli.rs"]
mod cli;

fn saved_model(id: &str) -> AgentPreferences {
    AgentPreferences::from_selectors(&[SessionSelector {
        config_id: "model".into(),
        label: "Model".into(),
        role: SessionSelectorRole::Model,
        is_mode: false,
        current_id: id.into(),
        choices: vec![SessionOptionChoice {
            id: id.into(),
            name: id.into(),
        }],
    }])
}

async fn open(
    hub: &McpHubHandle,
    server: &TcpListener,
    model: &str,
) -> (AgentSessionHandle, UnboundedReceiver<AgentEvent>) {
    let (handle, mut events) = spawn_agent_session(
        AgentKind::DirectApi,
        hub.clone(),
        std::env::temp_dir(),
        None,
        Some(DirectApiConfig {
            base_url: format!("http://{}", server.local_addr().unwrap()),
            model: model.into(),
            api_key: String::new(),
        }),
        None,
    )
    .unwrap();
    assert!(
        matches!(events.recv().await, Some(AgentEvent::SessionReady { agent_name, .. })
        if agent_name.contains(model))
    );
    (handle, events)
}

fn send(
    hub: &McpHubHandle,
    handle: &AgentSessionHandle,
    marker: &str,
) -> (AgentChannel, UnboundedReceiver<AgentEvent>) {
    let channel = hub.agent_channel().unwrap();
    channel.publish(BrowserSnapshot {
        active_tools: vec![
            serde_json::from_value(json!({
                "name": marker, "description": "Fixture", "source": "imperativeDocument"
            }))
            .unwrap(),
        ],
        ..Default::default()
    });
    let (sender, events) = mpsc::unbounded_channel();
    handle
        .send_bound_turn(marker.into(), channel.hub(), sender)
        .unwrap();
    (channel, events)
}

async fn request(server: &TcpListener) -> (TcpStream, Value) {
    let (socket, _) = server.accept().await.unwrap();
    let mut stream = BufReader::new(socket);
    let mut size = 0;
    loop {
        let mut line = String::new();
        assert_ne!(stream.read_line(&mut line).await.unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some(len) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            size = len.trim().parse::<usize>().unwrap();
        }
    }
    let mut body = vec![0; size];
    stream.read_exact(&mut body).await.unwrap();
    (stream.into_inner(), serde_json::from_slice(&body).unwrap())
}

async fn reply(mut stream: TcpStream, status: &str, body: Value) {
    let body = body.to_string();
    stream.write_all(format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()
    ).as_bytes()).await.unwrap();
}

fn answer(text: &str) -> Value {
    json!({
        "choices": [{"message":{"role":"assistant","content":text}}],
        "usage":{"prompt_tokens":42,"completion_tokens":9}
    })
}

async fn completed(events: &mut UnboundedReceiver<AgentEvent>, text: &str) {
    assert!(matches!(
        events.recv().await,
        Some(AgentEvent::Usage {
            input_tokens: 42,
            output_tokens: 9,
            cost_usd: None
        })
    ));
    assert!(matches!(events.recv().await, Some(AgentEvent::TextDelta(content)) if content == text));
    assert!(
        matches!(events.recv().await, Some(AgentEvent::TurnCompleted {stop_reason}) if stop_reason == "EndTurn")
    );
    assert!(
        events.recv().await.is_none(),
        "the turn event stream was retained"
    );
}

#[tokio::test]
async fn same_provider_overlap_cancellation_failure_and_reuse_are_isolated() {
    timeout(Duration::from_secs(12), async {
        let (hub, _commands) = start_mcp_hub().await.unwrap();
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (a, mut a_root) = open(&hub, &server, "model-a").await;
        let (b, mut b_root) = open(&hub, &server, "model-b").await;
        let (_a_cap, mut a_events) = send(&hub, &a, "alpha");
        let (_b_cap, mut b_events) = send(&hub, &b, "beta");

        // A serialized implementation cannot reach this point.
        let mut first = request(&server).await;
        let mut second = request(&server).await;
        if first.1["model"] == "model-b" {
            std::mem::swap(&mut first, &mut second);
        }
        for (request, model, own, other) in [
            (&first.1, "model-a", "alpha", "beta"),
            (&second.1, "model-b", "beta", "alpha")
        ] {
            assert_eq!(request["model"], model);
            assert_eq!(request["messages"][1]["content"], own);
            let names: Vec<_> = request["tools"].as_array().unwrap().iter().filter_map(|tool| tool["function"]["name"].as_str()).collect();
            assert!(names.contains(&own) && !names.contains(&other));
        }

        // Hold A's headers indefinitely. B completes and starts another
        // request using a new endpoint, with only B's own history.
        reply(second.0, "200 OK", answer("second-answer")).await;
        completed(&mut b_events, "second-answer").await;
        assert!(a_events.try_recv().is_err());
        let (_b2_cap, mut b2_events) = send(&hub, &b, "second-turn");
        let (socket, body) = request(&server).await;
        assert_eq!(body["messages"][1]["content"], "beta");
        assert_eq!(body["messages"][2]["content"], "second-answer");
        assert_eq!(body["messages"][3]["content"], "second-turn");
        assert!(!body["tools"].as_array().unwrap().iter().any(|tool| tool["function"]["name"] == "beta"));

        a.cancel_turn();
        assert!(matches!(a_events.recv().await, Some(AgentEvent::TurnCompleted {stop_reason}) if stop_reason == "Cancelled"));
        assert!(a_events.recv().await.is_none());
        let (_a2_cap, mut a2_events) = send(&hub, &a, "retry");
        let (retry, body) = request(&server).await;
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][1]["content"], "retry");
        reply(retry, "429 Too Many Requests", json!({})).await;
        assert!(matches!(a2_events.recv().await, Some(AgentEvent::Error(message)) if message.contains("429")));
        assert!(a2_events.recv().await.is_none());
        assert!(a_root.try_recv().is_err() && b_root.try_recv().is_err());
        drop(a);
        assert!(matches!(a_root.recv().await, Some(AgentEvent::Disconnected)));
        assert!(a_root.recv().await.is_none());

        reply(socket, "200 OK", answer("still-running")).await;
        completed(&mut b2_events, "still-running").await;
        b.shutdown();
        assert!(b.send_prompt("late".into()).is_err());
        assert!(matches!(b_root.recv().await, Some(AgentEvent::Disconnected)));
        assert!(b_root.recv().await.is_none());
    }).await.expect("provider sessions did not progress independently");
}
