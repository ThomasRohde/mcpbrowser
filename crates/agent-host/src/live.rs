//! Opt-in tests using the local login. Exercises greetings, tool use, recall and Stop.
use super::*;
use mcp_hub::{BrowserSnapshot, TabSummary, start_mcp_hub};

/// Discover the real adapter's choices twice without sending a prompt.
#[tokio::test]
#[ignore = "requires claude-agent-acp and a configured Claude Code installation"]
async fn live_claude_picker_before_first_prompt() {
    assert!(resolve_cli_command("claude-agent-acp").is_some());
    let (hub, _commands) = start_mcp_hub().await.unwrap();
    let cwd = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&cwd).unwrap();
    let mut saved = AgentPreferences::default();
    for pass in 0..2 {
        let (handle, mut events) = spawn_agent_session_with_preferences(
            AgentKind::ClaudeCode, hub.clone(), cwd.clone(), None, None, None, saved.clone(),
        ).unwrap();
        let result = tokio::time::timeout(std::time::Duration::from_secs(60), async {
            while let Some(event) = events.recv().await {
                match event {
                    AgentEvent::SessionReady { selectors, .. } => return Ok(selectors),
                    AgentEvent::Status(_) => {}
                    AgentEvent::Warning(message) => eprintln!("{message}"),
                    AgentEvent::Error(error) => anyhow::bail!("{error}"),
                    _ => anyhow::bail!("unexpected activity without a prompt"),
                }
            }
            anyhow::bail!("session disconnected")
        }).await;
        handle.shutdown();
        let live = result.unwrap().unwrap();
        let menu = AgentPreferences::from_selectors(&live);
        for role in [SessionSelectorRole::Model, SessionSelectorRole::ThinkingLevel] {
            let entries = menu.selectors();
            let selector = entries.iter().find(|s| s.role == role).expect("picker before first prompt");
            eprintln!("Pass {pass}, {role:?}: {} choices", selector.choices.len());
            assert!(selector.current_name().is_some());
        }
        if pass == 1 {
            assert_eq!(saved, menu);
        }
        saved = menu;
    }
    let _ = std::fs::remove_dir(cwd);
}

#[tokio::test]
#[ignore = "requires codex-acp and authenticated Codex"]
async fn live_codex_acp() {
    exercise(true).await;
}

#[tokio::test]
#[ignore = "requires authenticated Codex"]
async fn live_codex_exec() {
    exercise(false).await;
}

async fn exercise(acp: bool) {
    let (hub, _commands) = start_mcp_hub().await.unwrap();
    let token = uuid::Uuid::new_v4().simple().to_string();
    let mut snapshot = BrowserSnapshot::default();
    snapshot.tabs.push(TabSummary {
        id: snapshot.active_tab,
        active: true,
        title: token.clone(),
        url: "https://example.invalid/".into(),
        origin: "https://example.invalid".into(),
        tool_count: 0,
    });
    hub.update_snapshot(snapshot);
    let cwd = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&cwd).unwrap();
    let (handle, mut events) = if acp {
        assert!(resolve_cli_command("codex-acp").is_some());
        spawn_agent_session(AgentKind::OpenAiCodex, hub.clone(), cwd.clone(), None, None, None)
    } else {
        spawn_codex_cli_session(hub.endpoint_url().into(), cwd.clone(), AgentPreferences::default())
    }
    .unwrap();
    let result = tokio::time::timeout(std::time::Duration::from_secs(150), async {
        let mut greeting = true;
        let mut reply = String::new();
        let mut called = false;
        let mut resumed = false;
        let mut stopping = false;
        while let Some(event) = events.recv().await {
            match event {
                AgentEvent::SessionReady { agent_name, selectors, .. } => {
                    eprintln!("Ready {agent_name} {:?}", selectors.iter().map(|s| (&s.config_id,&s.current_id,s.choices.len())).collect::<Vec<_>>());
                    anyhow::ensure!(selectors.iter().any(|s| s.role == SessionSelectorRole::Model && s.current_name().is_some()),"Missing active model");
                    handle.send_prompt(format!("{CODEX_BROWSER_CONTEXT}[mcpbrowser active tab 1: \"Test\" (https://example.invalid/) | WebMCP tools: get_game_state, play_moves]\n\nHello"))?;
                }
                AgentEvent::ToolCallStarted {title, ..} => {
                    eprintln!("Tool: {title}");
                    anyhow::ensure!(!greeting && !resumed && !stopping, "Unexpected tool call: {title}");
                    called |= title.contains("browser_list_tabs");
                }
                AgentEvent::TextDelta(t) => reply.push_str(&t),
                AgentEvent::TurnCompleted {stop_reason} => {
                    if greeting {
                        anyhow::ensure!(!reply.trim().is_empty() && !reply.contains("model_not_found"), "Missing greeting or model error");
                        greeting = false;
                        reply.clear();
                        handle.send_prompt("Call only mcpbrowser browser_list_tabs once. Return only the exact active tab title. No shell or other tools.".into())?;
                        continue;
                    }
                    if stopping {
                        anyhow::ensure!(stop_reason == "Cancelled", "Stop failed: {stop_reason}");
                        return Ok(());
                    }
                    anyhow::ensure!(called && reply.contains(&token), "Missing browser tool or wrong response: {reply}");
                    if resumed {
                        stopping = true;
                        handle.send_prompt("Write the numbers 1 to 500 in words, without using any tools.".into())?;
                        tokio::time::sleep(std::time::Duration::from_millis(750)).await;
                        handle.cancel_turn();
                        continue;
                    }
                    resumed = true;
                    reply.clear();
                    handle.send_prompt("Repeat the previous title from memory exactly. No tools.".into())?;
                }
                AgentEvent::Permission {title,reply} => {
                    let _ = reply.send(!greeting && !resumed && title.contains("browser_list_tabs"));
                    eprintln!("Permission: {title}");
                }
                AgentEvent::Warning(w) => eprintln!("Warning: {w}"),
                AgentEvent::Error(e) => anyhow::bail!("{e}"),
                AgentEvent::Status(s) => eprintln!("{s}"),
                AgentEvent::Disconnected => break,
                _ => {}
            }
        }
        anyhow::bail!("session disconnected")
    }).await;
    handle.shutdown();
    let _ = std::fs::remove_dir(cwd);
    result.unwrap().unwrap();
}
