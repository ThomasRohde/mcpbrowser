//! Migrate tab identities before startup writes the replacement session.
//! A damaged field must not detach the conversations of its neighbors.
use super::{SavedSession, SavedTab, write_profile_file};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use uuid::Uuid;

pub fn preserve_original(path: &Path, raw: &[u8]) -> io::Result<()> {
    let candidate = path.with_extension("json.bak");
    let backup = match std::fs::read(&candidate) {
        Ok(data) if data == raw => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => candidate,
        _ => path.with_extension(format!("{}.bak", Uuid::new_v4())),
    };
    write_profile_file(&backup, raw)?;
    if std::fs::read(&backup)? != raw {
        return Err(io::Error::other("Profile backup did not match the source"));
    }
    Ok(())
}

impl SavedSession {
    /// The second return value permits writes only after the source has
    /// been read and any needed backup successfully verified.
    pub fn load(path: &Path) -> (Self, bool) {
        let raw = match std::fs::read(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Self::default(), true),
            Err(error) => {
                tracing::warn!(%error, "Cannot read browser session. Original protected");
                return (Self::default(), false);
            }
        };
        let (session, migrating) = Self::decode_tabs(&raw);
        if migrating && let Err(error) = preserve_original(path, &raw) {
            tracing::warn!(%error, "Cannot back up browser session. Original protected");
            return (session, false);
        }
        (session, true)
    }

    fn decode_tabs(raw: &[u8]) -> (Self, bool) {
        let Ok(value) = serde_json::from_slice::<Value>(raw) else {
            return (Self::default(), true);
        };
        let Some(rows) = value.get("tabs").and_then(Value::as_array) else {
            return (Self::default(), true);
        };
        let mut saved = Self::default();
        let active = value.get("activeIndex").and_then(Value::as_u64);
        let mut migrating = active.is_none_or(|n| n >= rows.len() as u64);
        let mut assigned = HashMap::new();
        let mut ambiguous = HashSet::new();
        for (index, row) in rows.iter().enumerate() {
            let Some(url) = row
                .get("url")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            else {
                migrating = true;
                continue;
            };
            let key = row
                .get("conversationId")
                .and_then(Value::as_str)
                .and_then(|id| Uuid::parse_str(id).ok())
                .filter(|id| !id.is_nil());
            if let Some(id) = key
                && assigned.insert(id, index).is_some()
            {
                // Both rows are suspect. Send the original conversation to
                // History, never guess which site should receive it.
                ambiguous.insert(id);
            }
            let title = row.get("title").and_then(Value::as_str);
            let pinned = row.get("pinned").and_then(Value::as_bool);
            migrating |= key.is_none()
                || title.is_none()
                || (row.get("pinned").is_some() && pinned.is_none());
            if Some(index as u64) == active {
                saved.active_index = saved.tabs.len();
            }
            saved.tabs.push(SavedTab {
                conversation_id: key,
                url: url.to_owned(),
                title: title.unwrap_or_default().to_owned(),
                pinned: pinned.unwrap_or_default(),
            });
        }
        if !ambiguous.is_empty() {
            migrating = true;
            for tab in &mut saved.tabs {
                tab.conversation_id = tab.conversation_id.filter(|k| !ambiguous.contains(k));
            }
        }
        (saved, migrating)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn malformed_tab_does_not_detach_same_url_neighbors() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let raw = json!({"activeIndex":3,"tabs":[
            {"url":"https://same.example/","title":"A","conversationId":a},
            null,
            {"url":"https://second.example/","conversationId":"bad","pinned":"bad"},
            {"url":"https://same.example/","title":"B","conversationId":b}
        ]});
        let (s, changed) = SavedSession::decode_tabs(raw.to_string().as_bytes());
        assert!(changed);
        assert_eq!(s.active_index, 2);
        assert_eq!(
            s.tabs.iter().map(|t| t.conversation_id).collect::<Vec<_>>(),
            [Some(a), None, Some(b)]
        );
    }

    #[test]
    fn duplicate_identity_is_unbound_on_both_sites() {
        let id = Uuid::new_v4();
        let raw = json!({"activeIndex":0,"tabs":[
            {"url":"https://a.example/","title":"A","conversationId":id},
            {"url":"https://b.example/","title":"B","conversationId":id}
        ]});
        let (s, changed) = SavedSession::decode_tabs(raw.to_string().as_bytes());
        assert!(changed);
        assert!(s.tabs.iter().all(|t| t.conversation_id.is_none()));
    }

    #[test]
    fn backup_preserves_old_session_and_future_malformed_bytes() {
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let path = root.join("session.json");
        let raw = br#"{"activeIndex":0,"tabs":[{"url":"https://a.example/","title":"old"}]}"#;
        write_profile_file(&path, raw).unwrap();
        let (s, ok) = SavedSession::load(&path);
        assert!(ok);
        assert_eq!(s.tabs[0].title, "old");
        let backup = root.join("session.json.bak");
        assert_eq!(std::fs::read(&backup).unwrap(), raw);
        write_profile_file(&path, b"{").unwrap();
        assert!(SavedSession::load(&path).1);
        assert_eq!(std::fs::read(&backup).unwrap(), raw);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 3);
        assert!(!SavedSession::load(&root).1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
