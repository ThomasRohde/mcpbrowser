use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const NEW_TAB_URL: &str = "mcpbrowser://newtab";

/// Returns the root application data directory (`%LOCALAPPDATA%\mcpbrowser` on Windows).
pub fn app_data_root() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let trimmed = local.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("mcpbrowser");
        }
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".mcpbrowser-data")
}

/// Returns the profile directory (`%LOCALAPPDATA%\mcpbrowser\Profiles\<profile>`).
pub fn profile_dir(profile_name: &str) -> PathBuf {
    let safe: String = profile_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let name = if safe.is_empty() {
        "Default".to_string()
    } else {
        safe
    };
    app_data_root().join("Profiles").join(name)
}

/// Lists existing profile names under `%LOCALAPPDATA%\mcpbrowser\Profiles\`, always including `"Default"`.
pub fn list_profiles() -> Vec<String> {
    let mut names = vec!["Default".to_string()];
    let root = app_data_root().join("Profiles");
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    if !name.is_empty() && !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                        names.push(name.to_string());
                    }
                }
            }
        }
    }
    names
}

pub fn settings_path_for_profile(profile_name: &str) -> PathBuf {
    profile_dir(profile_name).join("settings.json")
}

pub fn history_path_for_profile(profile_name: &str) -> PathBuf {
    profile_dir(profile_name).join("history.json")
}

pub fn session_path_for_profile(profile_name: &str) -> PathBuf {
    profile_dir(profile_name).join("session.json")
}

pub fn chats_path_for_profile(profile_name: &str) -> PathBuf {
    profile_dir(profile_name).join("chats.json")
}

pub fn webview_userdata_dir_for_profile(profile_name: &str) -> PathBuf {
    profile_dir(profile_name).join("webview-userdata")
}

/// One-time migration from legacy CWD `.mcpbrowser-settings.json` into `%LOCALAPPDATA%\mcpbrowser\Profiles\Default\settings.json`.
pub fn migrate_legacy_settings_if_needed() {
    let target = settings_path_for_profile("Default");
    if target.exists() {
        return;
    }
    if let Ok(cwd) = std::env::current_dir() {
        let legacy = cwd.join(".mcpbrowser-settings.json");
        if legacy.exists() {
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::copy(&legacy, &target);
        }
    }
}

/// A visited webpage recorded in local browsing history (or imported from Edge).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visit_count: u64,
    pub last_visited: DateTime<Utc>,
}

/// Persistent browsing history store capped at 5,000 most-recent/frequent URLs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryStore {
    pub entries: Vec<HistoryEntry>,
}

impl HistoryStore {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn record_visit(&mut self, url: &str, title: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("about:")
            || trimmed.starts_with("mcpbrowser://")
            || trimmed.starts_with("http://127.0.0.1:")
        {
            return;
        }
        let now = Utc::now();
        if let Some(existing) = self.entries.iter_mut().find(|e| e.url == trimmed) {
            existing.visit_count += 1;
            existing.last_visited = now;
            if !title.trim().is_empty() && title != "New Tab" {
                existing.title = title.trim().to_string();
            }
        } else {
            self.entries.push(HistoryEntry {
                url: trimmed.to_string(),
                title: if title.trim().is_empty() {
                    trimmed.to_string()
                } else {
                    title.trim().to_string()
                },
                visit_count: 1,
                last_visited: now,
            });
        }
        self.trim();
    }

    pub fn merge_imported(&mut self, imported: Vec<HistoryEntry>) -> usize {
        let mut added = 0;
        for item in imported {
            if item.url.trim().is_empty() {
                continue;
            }
            if let Some(existing) = self.entries.iter_mut().find(|e| e.url == item.url) {
                existing.visit_count = existing.visit_count.max(item.visit_count);
                if item.last_visited > existing.last_visited {
                    existing.last_visited = item.last_visited;
                    if !item.title.trim().is_empty() {
                        existing.title = item.title;
                    }
                }
            } else {
                self.entries.push(item);
                added += 1;
            }
        }
        self.trim();
        added
    }

    pub fn top_sites(&self, limit: usize) -> Vec<&HistoryEntry> {
        let mut sorted: Vec<&HistoryEntry> = self.entries.iter().collect();
        sorted.sort_by(|a, b| {
            b.visit_count
                .cmp(&a.visit_count)
                .then_with(|| b.last_visited.cmp(&a.last_visited))
        });
        sorted.into_iter().take(limit).collect()
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<&HistoryEntry> {
        let q = query.trim().to_lowercase();
        let mut matches: Vec<&HistoryEntry> = self
            .entries
            .iter()
            .filter(|e| {
                q.is_empty()
                    || e.url.to_lowercase().contains(&q)
                    || e.title.to_lowercase().contains(&q)
            })
            .collect();
        matches.sort_by(|a, b| {
            b.visit_count
                .cmp(&a.visit_count)
                .then_with(|| b.last_visited.cmp(&a.last_visited))
        });
        matches.into_iter().take(limit).collect()
    }

    fn trim(&mut self) {
        if self.entries.len() > 5000 {
            self.entries
                .sort_by(|a, b| b.last_visited.cmp(&a.last_visited));
            self.entries.truncate(5000);
        }
    }
}

/// A tab saved in session restore state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTab {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
}

/// Persistent open-tabs session for restoring on next launch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSession {
    pub tabs: Vec<SavedTab>,
    pub active_index: usize,
}

impl SavedSession {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_store_records_dedupes_and_ranks_top_sites() {
        let mut store = HistoryStore::default();
        store.record_visit("https://github.com", "GitHub");
        store.record_visit("https://docs.rs", "Docs.rs");
        store.record_visit("https://github.com", "GitHub Home");
        store.record_visit(NEW_TAB_URL, "New Tab");

        assert_eq!(store.entries.len(), 2);
        let top = store.top_sites(5);
        assert_eq!(top[0].url, "https://github.com");
        assert_eq!(top[0].visit_count, 2);
        assert_eq!(top[0].title, "GitHub Home");
    }

    #[test]
    fn saved_session_roundtrip() {
        let sess = SavedSession {
            tabs: vec![
                SavedTab {
                    url: "https://github.com".into(),
                    title: "GitHub".into(),
                    pinned: true,
                },
                SavedTab {
                    url: NEW_TAB_URL.into(),
                    title: "New Tab".into(),
                    pinned: false,
                },
            ],
            active_index: 1,
        };
        let json = serde_json::to_string(&sess).unwrap();
        let parsed: SavedSession = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, sess);
    }
}
