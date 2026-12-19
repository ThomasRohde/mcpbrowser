//! Profile-local transcripts. A random key is stored on the saved tab and
//! nowhere in the provider protocol. URL and runtime tab numbers are never
//! used to find an old conversation.
use super::*;
use overview::Activity;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;
use std::sync::Mutex;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Usage {
    pub input: u64,
    pub output: u64,
    pub cost_usd: Option<f64>,
}

impl Usage {
    pub fn add(&mut self, input: u64, output: u64, cost: Option<f64>) {
        self.input = self.input.saturating_add(input);
        self.output = self.output.saturating_add(output);
        if let Some(value) = cost.filter(|v| v.is_finite() && *v >= 0.) {
            *self.cost_usd.get_or_insert(0.) += value;
        }
    }

    pub fn label(&self) -> Option<String> {
        (self.input > 0 || self.output > 0 || self.cost_usd.is_some()).then(|| {
            let cost = self
                .cost_usd
                .map(|usd| format!(" · ${usd:.4}"))
                .unwrap_or_default();
            format!("{} in · {} out{cost}", self.input, self.output)
        })
    }
}

/// Deliberately allowlist only durable UI data. In particular no endpoint,
/// access grants, request targets, API keys, adapter env or live command IDs.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedConversation {
    pub agent: AgentKind,
    pub entries: Vec<ChatEntry>,
    #[serde(default)]
    pub draft: String,
    #[serde(default)]
    pub direct_model: Option<String>,
    #[serde(default)]
    pub pickers: Option<AgentPreferences>,
    #[serde(default)]
    pub expanded: HashSet<usize>,
    #[serde(default)]
    pub scroll: Option<(usize, f32)>,
    #[serde(default)]
    pub history_start: usize,
    #[serde(default)]
    pub context_scope: Option<String>,
    #[serde(default)]
    pub provider_generation: Option<Uuid>,
    #[serde(default)]
    pub last_prompt: Option<String>,
    #[serde(default)]
    pub interrupted: bool,
    #[serde(default)]
    pub failed: bool,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub dismissed: bool,
    #[serde(default)]
    pub unread: bool,
    #[serde(default)]
    pub seconds: u64,
    #[serde(default)]
    pub last_active: i64,
    #[serde(default)]
    pub usage: Usage,
}

impl SavedConversation {
    pub fn empty(settings: &AppSettings) -> Self {
        Self {
            agent: settings.selected_agent,
            entries: Vec::new(),
            draft: String::new(),
            direct_model: None,
            pickers: None,
            expanded: HashSet::new(),
            scroll: None,
            history_start: 0,
            context_scope: None,
            provider_generation: None,
            last_prompt: None,
            interrupted: false,
            failed: false,
            cancelled: false,
            dismissed: false,
            unread: false,
            seconds: 0,
            last_active: 0,
            usage: Usage::default(),
        }
    }

    pub fn restore_state(&mut self) -> Activity {
        let pending = interrupt_pending_cards(&mut self.entries);
        if pending || self.interrupted {
            self.history_start = self.entries.len();
            const NOTICE: &str = "Interrupted. Review the page and your message before retrying. No actions resumed.";
            if !matches!(self.entries.last(), Some(ChatEntry::Notice { text, .. }) if text == NOTICE)
            {
                self.entries.push(ChatEntry::Notice {
                    text: NOTICE.into(),
                    is_error: true,
                });
            }
            Activity::Interrupted
        } else if self.failed {
            Activity::Failed
        } else if self.cancelled {
            Activity::Cancelled
        } else if self.last_prompt.is_some() {
            Activity::Completed
        } else {
            Activity::Idle
        }
    }

    pub fn archive(mut self, id: usize) -> SavedChatSession {
        // History can be reopened in a different tab in the same process.
        // serde(skip) alone only protects the post-restart case.
        for entry in &mut self.entries {
            match entry {
                ChatEntry::Assistant { targets, .. } => *targets = None,
                ChatEntry::ToolCall { bridge_call_id, .. } => *bridge_call_id = None,
                _ => {}
            }
        }
        let title = self
            .entries
            .iter()
            .find_map(|e| match e {
                ChatEntry::User { text, .. } => Some(truncate_str(text.trim(), 42)),
                _ => None,
            })
            .unwrap_or_else(|| {
                if self.draft.is_empty() {
                    "Agent conversation".into()
                } else {
                    format!("Draft · {}", truncate_str(self.draft.trim(), 36))
                }
            });
        SavedChatSession {
            id,
            title,
            chat: self,
        }
    }
}

impl AgentSession {
    pub fn snapshot(&self, cx: &App) -> SavedConversation {
        let scroller = self.scroller.read(cx);
        let scroll = (!scroller.is_following_tail()).then(|| {
            let offset = scroller.logical_scroll_top();
            (offset.item_ix, f32::from(offset.offset_in_item))
        });
        SavedConversation {
            agent: self.kind,
            entries: self.entries.iter().map(durable_entry).collect(),
            draft: self.composer.read(cx).value().to_string(),
            direct_model: Some(self.direct_model.read(cx).value().to_string()),
            pickers: self
                .remember_pickers
                .then(|| AgentPreferences::from_selectors(&self.selectors)),
            expanded: self.expanded.clone(),
            scroll,
            history_start: self.history_start,
            context_scope: self.context_scope.clone(),
            provider_generation: self.provider_generation,
            last_prompt: self.last_prompt.clone(),
            interrupted: self.busy() || self.state == Activity::Interrupted,
            failed: self.state == Activity::Failed,
            cancelled: self.state == Activity::Cancelled,
            dismissed: self.dismissed,
            unread: self.unread,
            seconds: self.elapsed().as_secs(),
            last_active: self.last_active,
            usage: self.usage.clone(),
        }
    }
}

// Avoid cloning large result trees and live authorization state on the UI
// thread. A provider with no tool name can put a whole command in its title.
fn durable_entry(entry: &ChatEntry) -> ChatEntry {
    match entry {
        ChatEntry::ToolCall {
            id,
            raw_tool_name,
            status,
            duration_ms,
            ok,
            ..
        } => {
            let name = if !raw_tool_name.is_empty()
                && raw_tool_name.len() <= 160
                && raw_tool_name
                    .chars()
                    .all(|c| c.is_alphanumeric() || "._-:/".contains(c))
            {
                raw_tool_name.as_str()
            } else {
                "Tool"
            };
            ChatEntry::ToolCall {
                id: *id,
                tool_call_id: String::new(),
                bridge_call_id: None,
                title: name.into(),
                raw_tool_name: name.into(),
                status: status.clone(),
                arguments: None,
                result: None,
                duration_ms: *duration_ms,
                ok: *ok,
            }
        }
        ChatEntry::Assistant {
            id,
            text,
            prompt_text,
            created_at,
            agent_name,
            ..
        } => ChatEntry::Assistant {
            id: *id,
            text: text.clone(),
            prompt_text: prompt_text.clone(),
            targets: None,
            created_at: created_at.clone(),
            agent_name: agent_name.clone(),
        },
        other => other.clone(),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct SavedChatSession {
    pub id: usize,
    pub title: String,
    #[serde(flatten)]
    pub chat: SavedConversation,
}

#[derive(Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PersistedChats {
    #[serde(default)]
    pub sessions: HashMap<Uuid, SavedConversation>,
    #[serde(default)]
    pub history: Vec<SavedChatSession>,
    // Legacy single-chat profiles only. Never assign these to the tab that happens to be selected.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active_entries: Vec<ChatEntry>,
}

// Preserve valid messages around a corrupt card or an unknown future entry.
// Both the current and archived formats keep their messages at the top level.
// The first manual send must not replay a history with a gap in it.
fn decode_row<T: serde::de::DeserializeOwned>(
    data: &serde_json::Value,
    recover: &mut bool,
) -> Option<T> {
    if let Ok(saved) = serde_json::from_value(data.clone()) {
        return Some(saved);
    }
    *recover = true;
    let mut repaired = data.clone();
    let entries = repaired.get_mut("entries")?.as_array_mut()?;
    let count = entries.len();
    entries.retain(|entry| serde_json::from_value::<ChatEntry>(entry.clone()).is_ok());
    if entries.len() == count {
        return None;
    }
    let retained = entries.len();
    repaired["historyStart"] = retained.into();
    repaired["lastPrompt"] = serde_json::Value::Null;
    repaired["scroll"] = serde_json::Value::Null;
    serde_json::from_value(repaired).ok()
}

impl PersistedChats {
    fn decode(raw: &[u8], settings: &AppSettings) -> (Self, bool) {
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(raw) else {
            return (Self::default(), true);
        };
        let mut recover = value.get("sessions").is_none_or(|v| !v.is_object());
        let mut result = Self::default();
        if let Some(map) = value.get("sessions").and_then(|v| v.as_object()) {
            for (key, data) in map {
                if let (Ok(id), Some(saved)) =
                    (Uuid::parse_str(key), decode_row(data, &mut recover))
                {
                    result.sessions.insert(id, saved);
                } else {
                    recover = true;
                }
            }
        }
        if let Some(entries) = value.get("history").unwrap_or(&value).as_array() {
            for row in entries {
                if let Some(saved) = decode_row(row, &mut recover) {
                    result.history.push(saved);
                }
            }
        } else {
            recover = true;
        }
        if let Some(entries) = value.get("activeEntries") {
            recover = true;
            let entries: Vec<ChatEntry> = entries
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| serde_json::from_value(item.clone()).ok())
                .collect();
            if !entries.is_empty() {
                let mut legacy = SavedConversation::empty(settings);
                legacy.entries = entries;
                legacy.history_start = legacy.entries.len();
                interrupt_pending_cards(&mut legacy.entries);
                let archived = legacy.archive(result.next_id());
                result.history.insert(0, archived);
            }
        }
        (result, recover)
    }

    pub fn load(path: &Path, settings: &AppSettings) -> (Self, bool) {
        let raw = match std::fs::read(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Self::default(), true),
            Err(error) => {
                tracing::warn!(%error, "Cannot read chat file. Leaving it unchanged");
                return (Self::default(), false);
            }
        };
        let (store, recover) = Self::decode(&raw, settings);
        if recover && let Err(error) = storage::preserve_original(path, &raw) {
            tracing::warn!(%error, "Chat backup failed. Original protected");
            return (store, false);
        }
        (store, true)
    }

    fn next_id(&self) -> usize {
        self.history
            .iter()
            .map(|s| s.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    pub fn restore(
        mut self,
        tabs: &[TabState],
        active: TabId,
        settings: &AppSettings,
        window: &mut Window,
        cx: &mut Context<BrowserApp>,
    ) -> (AgentSessions, Vec<SavedChatSession>, usize, usize) {
        let next_chat_id = self
            .sessions
            .values()
            .chain(self.history.iter().map(|h| &h.chat))
            .flat_map(|s| &s.entries)
            .filter_map(|e| match e {
                ChatEntry::User { id, .. }
                | ChatEntry::Assistant { id, .. }
                | ChatEntry::ToolCall { id, .. } => Some(*id),
                ChatEntry::Notice { .. } => None,
            })
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let mut agents = AgentSessions::default();
        for tab in tabs {
            let saved = self.sessions.remove(&tab.conversation_id);
            if saved.is_some() || tab.id == active {
                agents.sessions.insert(
                    tab.id,
                    AgentSession::new(tab.id, settings, saved, window, cx),
                );
            }
        }
        agents[active].unread = false;
        // A disabled restore setting, a missing session file, or a crash between
        // atomic writes must not silently discard the orphaned conversation.
        let mut id = self.next_id();
        for (_, saved) in self.sessions {
            if !saved.entries.is_empty() || !saved.draft.is_empty() {
                self.history.insert(0, saved.archive(id));
                id = id.saturating_add(1);
            }
        }
        (agents, self.history, id, next_chat_id)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        storage::write_profile_file(path, serde_json::to_vec(self)?)
    }
}

/// Serialise the debounced background writer with Clear and the final quit
/// flush. A late older snapshot must never overwrite a newer successful one.
#[derive(Default, Clone)]
pub(super) struct Writer(Arc<Mutex<u64>>);

impl Writer {
    pub fn write(&self, path: &Path, revision: u64, chats: PersistedChats) -> io::Result<()> {
        let mut latest = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if revision > *latest {
            chats.save(path)?;
            *latest = revision;
        }
        Ok(())
    }
}

impl BrowserApp {
    fn chat_snapshot(&self, cx: &App, clear: bool) -> PersistedChats {
        PersistedChats {
            sessions: self
                .tabs
                .iter()
                .filter(|tab| !tab.is_inprivate)
                .filter_map(|tab| {
                    self.agents
                        .sessions
                        .get(&tab.id)
                        .map(|s| (tab.conversation_id, s.snapshot(cx)))
                })
                .collect(),
            active_entries: Vec::new(),
            history: if clear {
                Vec::new()
            } else {
                self.chat_history.clone()
            },
        }
    }

    pub(super) fn schedule_chat_save(&mut self, cx: &mut Context<Self>) {
        if self.chat_save_scheduled || !self.chat_writable {
            return;
        }
        self.chat_save_scheduled = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CHAT_SAVE_DEBOUNCE).await;
            let _ = this.update(cx, |app, cx| {
                if !std::mem::take(&mut app.chat_save_scheduled) {
                    return;
                }
                let revision = app.next_revision();
                let writer = app.chat_writer.clone();
                let snapshot = app.chat_snapshot(cx, false);
                let path = app.chats_path.clone();
                app.runtime.spawn_blocking(move || {
                    if let Err(error) = writer.write(&path, revision, snapshot) {
                        tracing::warn!(%error, "Cannot save chat history");
                    }
                });
            });
        })
        .detach();
    }

    fn next_revision(&mut self) -> u64 {
        self.chat_revision += 1;
        self.chat_revision
    }

    pub(super) fn flush_chat_history(&mut self, cx: &App) {
        if !self.chat_writable {
            return;
        }
        self.chat_save_scheduled = false;
        let revision = self.next_revision();
        if let Err(error) =
            self.chat_writer
                .write(&self.chats_path, revision, self.chat_snapshot(cx, false))
        {
            tracing::warn!(%error, "Cannot save chat history");
        }
    }

    pub(super) fn finish_sessions(&mut self, cx: &App) {
        if self.shutdown {
            return;
        }
        self.shutdown = true;
        // Persist the interrupted state before revoking any live capabilities.
        self.flush_chat_history(cx);
        for session in self.agents.sessions.values_mut() {
            session.disconnect();
            session.permissions.clear();
        }
        self.pending_approvals.clear();
    }

    pub(super) fn clear_archived_chats(&mut self, cx: &mut Context<Self>) {
        let revision = self.next_revision();
        if self.chat_writable
            && self
                .chat_writer
                .write(&self.chats_path, revision, self.chat_snapshot(cx, true))
                .is_ok()
        {
            self.chat_history.clear();
            self.chat_save_scheduled = false;
            self.set_status_toast("Cleared saved chats. Open conversations kept.", false, cx);
        } else {
            self.set_status_toast(
                "Could not clear saved chats. Check profile access and retry.",
                true,
                cx,
            );
        }
        cx.notify();
    }

    pub(super) fn archive_chat(&mut self, id: TabId, cx: &mut Context<Self>) -> Option<usize> {
        if tab_is_inprivate(&self.tabs, id) != Some(false) {
            return None;
        }
        let session = self.agents.sessions.get(&id)?;
        if session.entries.is_empty() && session.composer.read(cx).value().is_empty() {
            return None;
        }
        let key = self.next_session_id;
        self.next_session_id = self.next_session_id.saturating_add(1);
        self.chat_history
            .insert(0, session.snapshot(cx).archive(key));
        self.schedule_chat_save(cx);
        Some(key)
    }

    pub(super) fn start_new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.active_tab_id;
        self.teardown_agent_session(id, cx);
        let archived = self.archive_chat(id, cx).is_some();
        let kind = self.agent().kind;
        let mut fresh = SavedConversation::empty(&self.settings);
        fresh.agent = kind;
        fresh.provider_generation = self.agent().provider_generation;
        fresh.pickers = Some(AgentPreferences::from_selectors(&self.agent().selectors));
        fresh.direct_model = Some(self.agent().direct_model.read(cx).value().to_string());
        self.agents.sessions.insert(
            id,
            AgentSession::new(id, &self.settings, Some(fresh), window, cx),
        );
        self.schedule_chat_save(cx);
        self.drive_agents(window, cx);
        self.set_status_toast(
            if archived {
                "Started new chat. Previous chat saved to History."
            } else {
                "Started new chat"
            },
            false,
            cx,
        );
    }

    pub(super) fn restore_chat_session(
        &mut self,
        key: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab().is_none_or(|t| t.is_inprivate) {
            return;
        }
        let Some(pos) = self.chat_history.iter().position(|s| s.id == key) else {
            return;
        };
        let id = self.active_tab_id;
        let mut restored = self.chat_history.remove(pos).chat;
        let fallback = restored.agent.short_label().to_owned();
        for entry in &mut restored.entries {
            if let ChatEntry::Assistant { agent_name, .. } = entry {
                agent_name.get_or_insert_with(|| fallback.clone());
            }
        }
        self.teardown_agent_session(id, cx);
        self.archive_chat(id, cx);
        self.agents.sessions.insert(
            id,
            AgentSession::new(id, &self.settings, Some(restored), window, cx),
        );
        self.agents[id].unread = false;
        self.schedule_chat_save(cx);
        self.drive_agents(window, cx);
        self.set_status_toast("Restored conversation. No actions resumed.", false, cx);
    }
}
