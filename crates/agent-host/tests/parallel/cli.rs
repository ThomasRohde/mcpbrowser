//! Windows .cmd shims as found with npm installations. Set PATH only on a
//! child test process, so the real adapters can never be invoked and other
//! tests keep their own environment.
use super::*;
use std::os::windows::process::CommandExt;
use std::process::Command;

const CLAUDE: &str = r#"@echo off
set /p ignored=
echo {"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"claude"}}}
echo {"type":"result","session_id":"fixture-id","usage":{"input_tokens":11,"output_tokens":5},"total_cost_usd":0.02}
"#;

const CODEX: &str = r#"@echo off
if "%1"=="--version" (echo codex-cli 1.0& exit /b 0)
if "%1"=="login" (echo ChatGPT& exit /b 0)
if "%1"=="app-server" exit /b 1
if not "%1"=="exec" exit /b 2
set /p ignored=
if "%ignored%"=="second" if not "%2"=="resume" exit /b 3
if "%ignored%"=="second" if not "%3"=="fixture-thread" exit /b 4
echo {"type":"thread.started","thread_id":"fixture-thread"}
echo {"type":"item.completed","item":{"type":"agent_message","text":"codex"}}
echo {"type":"turn.completed","usage":{"input_tokens":8,"output_tokens":4}}
exit /b 0
"#;

#[tokio::test]
async fn concurrent_cli_shims_report_separate_usage_and_rotate_turn_streams() {
    const MARKER: &str = "TERNLET_TEST_MOCK_BIN";
    let Some(directory) = std::env::var_os(MARKER) else {
        let path = std::env::temp_dir().join(format!("ternlet-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        let claude = path.join("claude.cmd");
        let codex = path.join("codex.cmd");
        std::fs::write(&claude, CLAUDE).unwrap();
        std::fs::write(&codex, CODEX).unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "cli::concurrent_cli_shims_report_separate_usage_and_rotate_turn_streams",
            ])
            .creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0)
            .env("PATH", &path)
            .env_remove("CODEX_PATH")
            .env(MARKER, &path)
            .output()
            .unwrap();
        std::fs::remove_file(claude).unwrap();
        std::fs::remove_file(codex).unwrap();
        std::fs::remove_dir(path).unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    };
    assert_eq!(std::env::var_os("PATH").unwrap(), directory);
    timeout(Duration::from_secs(20), async {
        let (hub, _commands) = start_mcp_hub().await.unwrap();
        let launch = |kind| {
            spawn_agent_session(
                kind,
                hub.clone(),
                directory.clone().into(),
                None,
                None,
                None,
            )
            .unwrap()
        };
        let (claude, mut claude_root) = launch(AgentKind::ClaudeCode);
        let (codex, mut codex_root) = launch(AgentKind::OpenAiCodex);
        for events in [&mut claude_root, &mut codex_root] {
            while !matches!(
                events.recv().await.unwrap(),
                AgentEvent::SessionReady { .. }
            ) {}
        }

        // The mock has no catalog. A saved model cannot be confirmed.
        // A prompt queued before discovery finishes must never reach exec.
        let (stale, mut root) = spawn_agent_session_with_preferences(
            AgentKind::OpenAiCodex,
            hub.clone(),
            directory.clone().into(),
            None,
            None,
            None,
            saved_model("retired"),
        )
        .unwrap();
        let (_cap, mut early) = send(&hub, &stale, "unsent");
        assert!(matches!(root.recv().await,
            Some(AgentEvent::SettingsRejected { message, selectors })
                if message.contains("retired") && selectors.is_empty()
        ));
        assert!(matches!(root.recv().await, Some(AgentEvent::Disconnected)));
        assert!(root.recv().await.is_none());
        assert!(early.recv().await.is_none());
        assert!(stale.send_prompt("late".into()).is_err());

        for marker in ["first", "second"] {
            let (_a, mut stream_a) = send(&hub, &claude, marker);
            let (_b, mut stream_b) = send(&hub, &codex, marker);
            for (events, provider, input, output, cost) in [
                (&mut stream_a, "claude", 11, 5, Some(0.02)),
                (&mut stream_b, "codex", 8, 4, None),
            ] {
                let mut text = String::new();
                let mut usage = vec![];
                loop {
                    let event = events.recv().await.expect("turn ended without completion");
                    match event {
                        AgentEvent::Status(_) => {}
                        AgentEvent::TextDelta(value) => text += &value,
                        AgentEvent::Usage {
                            input_tokens,
                            output_tokens,
                            cost_usd,
                        } => usage.push((input_tokens, output_tokens, cost_usd)),
                        AgentEvent::TurnCompleted { stop_reason } if stop_reason == "EndTurn" => {
                            assert!(events.recv().await.is_none());
                            break;
                        }
                        other => panic!("unexpected {provider} event {other:?}"),
                    }
                }
                assert_eq!(text, provider);
                assert_eq!(usage, [(input, output, cost)]);
            }
        }
        assert!(claude_root.try_recv().is_err() && codex_root.try_recv().is_err());
    })
    .await
    .expect("A CLI task did not terminate");
}
