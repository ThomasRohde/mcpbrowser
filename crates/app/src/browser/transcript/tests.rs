use super::*;
use serde_json::json;
use std::fs;

fn user(id: usize, text: &str) -> ChatEntry {
    ChatEntry::User {
        id,
        text: text.into(),
    }
}

#[::core::prelude::v1::test]
fn legacy_active_messages_and_archives_are_backed_up_not_attached() {
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let path = root.join("chats.json");
    let history = json!([{"id":42,"title":"Previous","agent":"openAiCodex",
        "entries":[user(2, "previous chat")]}]);
    let raw = json!({"activeEntries":[user(3, "newer chat")],"history":history});
    storage::write_profile_file(&path, raw.to_string()).unwrap();
    let config = AppSettings::default();
    let (store, writable) = PersistedChats::load(&path, &config);
    assert!(writable && store.sessions.is_empty());
    assert_eq!(store.history.len(), 2);
    assert_eq!(store.history[0].chat.history_start, 1);
    assert_eq!(store.history[1].chat.agent, AgentKind::OpenAiCodex);
    assert_ne!(store.history[0].id, store.history[1].id);
    assert_eq!(
        fs::read_to_string(path.with_extension("json.bak")).unwrap(),
        raw.to_string()
    );
    store.save(&path).unwrap();
    let again = PersistedChats::load(&path, &config).0;
    assert!(again.sessions.is_empty());
    assert_eq!(again.history.len(), 2);
    let bare = PersistedChats::decode(history.to_string().as_bytes(), &config);
    assert!(bare.1);
    assert_eq!(bare.0.history[0].title, "Previous");
    fs::remove_dir_all(root).unwrap();
}

#[::core::prelude::v1::test]
fn valid_records_survive_damaged_neighbors_and_an_older_write_loses() {
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let path = root.join("chats.json");
    let id = Uuid::new_v4();
    let mut config = AppSettings::default();
    config.direct_api.api_key = "private-test-key".into();
    config.custom_agent.env_lines = "SECRET=private-test-value".into();
    let mut chat = SavedConversation::empty(&config);
    chat.entries = vec![user(7, "hello")];
    chat.draft = "later".into();
    chat.direct_model = Some("fixture-A".into());
    chat.expanded.insert(7);
    chat.scroll = Some((0, 4.5));
    let raw = json!({"sessions":{id.to_string(): chat, "bad key": {}, Uuid::new_v4().to_string(): 6},
        "history":[null]});
    let (valid, protect) = PersistedChats::decode(raw.to_string().as_bytes(), &config);
    assert!(protect);
    assert_eq!(valid.sessions.len(), 1);
    let writer = Writer::default();
    writer.write(&path, 8, valid).unwrap();
    writer.write(&path, 7, PersistedChats::default()).unwrap();
    let persisted = fs::read_to_string(&path).unwrap();
    assert!(!persisted.contains("private-test"));
    let (restored, recover) = PersistedChats::decode(persisted.as_bytes(), &config);
    assert!(!recover);
    let c = &restored.sessions[&id];
    assert_eq!(c.draft, "later");
    assert_eq!(c.scroll, Some((0, 4.5)));
    assert!(c.expanded.contains(&7));
    assert_eq!(c.direct_model.as_deref(), Some("fixture-A"));
    assert!(PersistedChats::decode(b"{", &config).1);
    fs::remove_dir_all(root).unwrap();
}

#[::core::prelude::v1::test]
fn archive_strips_live_targets_in_process_and_interruption_is_idempotent() {
    let mut saved = SavedConversation::empty(&AppSettings::default());
    let tab = TabState::new(TabId(10), "https://a.example/".into());
    let targets = PromptTargets::capture(
        Some(&tab),
        &[],
        &[],
        TabExposurePolicy::ActiveTabOnly,
        |t| t.url.clone(),
    );
    saved.entries.push(ChatEntry::Assistant {
        id: 33,
        text: "partial".into(),
        targets: Some(targets),
        prompt_text: Some("review".into()),
        created_at: "11:00".into(),
        agent_name: None,
    });
    saved.entries.push(ChatEntry::ToolCall {
        id: 34,
        tool_call_id: "one".into(),
        bridge_call_id: Some("live".into()),
        title: "lookup".into(),
        raw_tool_name: "lookup".into(),
        status: "Running".into(),
        arguments: None,
        result: None,
        duration_ms: None,
        ok: None,
    });
    saved.interrupted = true;
    let mut chat = saved.archive(1).chat;
    assert!(matches!(
        chat.entries[0],
        ChatEntry::Assistant { targets: None, .. }
    ));
    assert!(matches!(
        chat.entries[1],
        ChatEntry::ToolCall {
            bridge_call_id: None,
            ..
        }
    ));
    assert_eq!(chat.restore_state(), Activity::Interrupted);
    assert_eq!(chat.restore_state(), Activity::Interrupted);
    assert_eq!(chat.entries.len(), 3);
    assert!(
        matches!(&chat.entries[1], ChatEntry::ToolCall { status, .. } if status == "Interrupted")
    );
}

#[::core::prelude::v1::test]
fn durable_tool_cards_keep_status_without_request_data_or_private_identifiers() {
    let active = ChatEntry::ToolCall {
        id: 304,
        title: "Run secret command".into(),
        raw_tool_name: "lookup".into(),
        tool_call_id: "secret provider id".into(),
        bridge_call_id: Some("secret request id".into()),
        status: "Completed".into(),
        arguments: Some(json!({"password": "secret argument"})),
        result: Some("secret result".into()),
        duration_ms: Some(19),
        ok: Some(true),
    };
    let durable = durable_entry(&active);
    let stored = serde_json::to_string(&durable).unwrap();
    assert!(!stored.contains("secret"));
    let loaded: ChatEntry = serde_json::from_str(&stored).unwrap();
    assert!(matches!(loaded, ChatEntry::ToolCall {
        title, arguments: None, result: None, ok: Some(true), duration_ms: Some(19), ..
    } if title == "lookup"));
    assert!(matches!(
        active,
        ChatEntry::ToolCall {
            result: Some(_),
            arguments: Some(_),
            ..
        }
    ));
    let mut command = active;
    if let ChatEntry::ToolCall { raw_tool_name, .. } = &mut command {
        *raw_tool_name = "curl --header secret".into();
    }
    assert!(
        !serde_json::to_string(&durable_entry(&command))
            .unwrap()
            .contains("secret")
    );
}

#[::core::prelude::v1::test]
fn token_and_dollar_totals_are_independent_and_only_include_reported_usage() {
    let mut a = Usage::default();
    let mut b = Usage::default();
    assert_eq!(a.label(), None);
    a.add(17, 8, None);
    b.add(12, 4, Some(0.5));
    b.add(82, 8, Some(0.125));
    b.add(1, 0, Some(f64::NAN));
    assert_eq!(a.label().unwrap(), "17 in · 8 out");
    assert_eq!(b.label().unwrap(), "95 in · 12 out · $0.6250");
}

#[::core::prelude::v1::test]
fn damaged_messages_preserve_neighbors_but_do_not_become_provider_context() {
    let settings = AppSettings::default();
    let id = Uuid::new_v4();
    let entries = json!([user(1, "before"), {"Unknown": {}}, null, user(3, "after")]);
    let raw = json!({
        "sessions": {id.to_string(): {"agent":"openAiCodex", "entries":entries,
            "draft":"still here", "lastPrompt":"old", "scroll":[3,1.0]}},
        "history": [{"id": 8, "title":"Earlier", "agent":"openAiCodex", "entries":entries}],
        "activeEntries": entries
    });
    let (store, recover) = PersistedChats::decode(raw.to_string().as_bytes(), &settings);
    assert!(recover);
    assert_eq!(store.history.len(), 2);
    assert_eq!(store.sessions[&id].draft, "still here");
    for chat in [
        &store.sessions[&id],
        &store.history[0].chat,
        &store.history[1].chat,
    ] {
        assert_eq!(chat.entries.len(), 2);
        assert!(matches!(&chat.entries[0], ChatEntry::User{text, ..} if text == "before"));
        assert!(matches!(&chat.entries[1], ChatEntry::User{text, ..} if text == "after"));
        assert_eq!(chat.history_start, 2);
        assert!(chat.last_prompt.is_none());
        assert!(chat.scroll.is_none());
    }
    let (_, second) = PersistedChats::decode(&serde_json::to_vec(&store).unwrap(), &settings);
    assert!(!second);
}
