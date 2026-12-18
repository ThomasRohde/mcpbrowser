use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use agent_host::{AgentKind, ClaudeCliOptions, CustomAgentProfile, DirectApiConfig};
use chrono::{DateTime, Utc};
use mcp_hub::TabExposurePolicy;
use serde::{Deserialize, Serialize};
use webmcp_protocol::BridgeConfig;

use crate::omnibox::SearchEngine;
use crate::storage;

/// Curated color theme palettes for `mcpbrowser` (each tuned for both Light and Dark mode,
/// avoiding harsh jet-black buttons on white backgrounds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemePreset {
    /// Soft Nordic slate-blue (default — calm, low-glare contrast).
    #[default]
    Nordic,
    /// Clean sky/ocean blue.
    Ocean,
    /// Calm botanical sage/emerald.
    Sage,
    /// Soft muted indigo/lavender.
    Lavender,
    /// Warm paper & muted amber/terracotta.
    Warm,
    /// Soft neutral graphite gray (toned-down monochrome).
    Graphite,
}

impl ThemePreset {
    pub const ALL: [Self; 6] = [
        Self::Nordic,
        Self::Ocean,
        Self::Sage,
        Self::Lavender,
        Self::Warm,
        Self::Graphite,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Nordic => "Nordic",
            Self::Ocean => "Ocean",
            Self::Sage => "Sage",
            Self::Lavender => "Lavender",
            Self::Warm => "Warm",
            Self::Graphite => "Graphite",
        }
    }

    /// Representative RGB hex swatch shown in the Settings theme selector.
    pub fn swatch_hex(self) -> u32 {
        match self {
            Self::Nordic => 0x3B6B9B,
            Self::Ocean => 0x2563EB,
            Self::Sage => 0x2D7A5F,
            Self::Lavender => 0x5B5FC7,
            Self::Warm => 0xB45309,
            Self::Graphite => 0x525B66,
        }
    }
}

/// A saved site bookmark (created in mcpbrowser or imported from Microsoft Edge).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    /// Stable id used by the Favorites page and its agent tools. Filled in on load
    /// for bookmarks saved before ids existed.
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Whether this bookmark appears directly on the horizontal Favorites Bar.
    /// Defaults to `true` when absent so bookmarks migrated from v0.1.0 stay visible on the bar.
    #[serde(default = "default_true")]
    pub on_bar: bool,
    /// When the bookmark was added in mcpbrowser (absent for older and imported entries).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_at: Option<DateTime<Utc>>,
}

impl Bookmark {
    /// New bookmark with a fresh id, added now.
    pub fn new(
        title: impl Into<String>,
        url: impl Into<String>,
        folder: Option<String>,
        on_bar: bool,
    ) -> Self {
        Self {
            id: new_bookmark_id(),
            title: title.into(),
            url: url.into(),
            folder,
            on_bar,
            added_at: Some(Utc::now()),
        }
    }
}

/// Short random id for a bookmark (8 hex chars; easy for an agent to quote back).
pub fn new_bookmark_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_string()
}

/// Persistent auto-update preferences for checking GitHub Releases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoUpdateConfig {
    /// Automatically check GitHub Releases on startup and periodically in the background.
    #[serde(default = "default_true")]
    pub auto_check: bool,
    /// Interval between automatic background checks in hours (1, 6, 24, or 168).
    #[serde(default = "default_update_interval_hours")]
    pub check_interval_hours: u64,
    /// When true, automatically download & SHA-256 verify the installer before prompting to install.
    #[serde(default)]
    pub auto_download: bool,
    /// Include GitHub pre-releases (e.g. `v1.3.0-rc.1`).
    #[serde(default)]
    pub include_prereleases: bool,
    /// Tag name the user chose to skip (e.g. `"v1.3.0"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_version: Option<String>,
    /// Last successful check timestamp (used to avoid redundant startup checks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checked_utc: Option<DateTime<Utc>>,
}

fn default_update_interval_hours() -> u64 {
    6
}

impl Default for AutoUpdateConfig {
    fn default() -> Self {
        Self {
            auto_check: true,
            check_interval_hours: default_update_interval_hours(),
            auto_download: false,
            include_prereleases: false,
            skipped_version: None,
            last_checked_utc: None,
        }
    }
}

/// Persistent user settings & origin-scoped permission memory stored in `%LOCALAPPDATA%\mcpbrowser\Profiles\<profile>\settings.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_true")]
    pub dark_mode: bool,
    #[serde(default)]
    pub theme_preset: ThemePreset,
    #[serde(default)]
    pub search_engine: SearchEngine,
    #[serde(default = "default_true")]
    pub restore_session: bool,
    #[serde(default = "default_true")]
    pub show_bookmarks_bar: bool,
    /// Predict URLs from browsing history while typing in the address bar.
    #[serde(default = "default_true")]
    pub address_bar_suggestions: bool,
    #[serde(default = "default_profile_name")]
    pub active_profile: String,
    #[serde(default)]
    pub edge_import_dismissed: bool,
    #[serde(default)]
    pub bridge_config: BridgeConfig,
    #[serde(default)]
    pub tab_exposure_policy: TabExposurePolicy,
    #[serde(default = "default_true")]
    pub auto_approve_readonly: bool,
    /// How long an agent tool call waits for you to approve it, in seconds. `0` = wait forever.
    #[serde(default = "default_approval_timeout_secs")]
    pub approval_timeout_secs: u64,
    #[serde(default = "default_true")]
    pub agent_attention_sound: bool,
    #[serde(default = "default_true")]
    pub agent_attention_taskbar: bool,
    #[serde(default)]
    pub approved_origins: BTreeSet<String>,
    #[serde(default)]
    pub denied_origins: BTreeSet<String>,
    #[serde(default = "default_agent_kind")]
    pub selected_agent: AgentKind,
    #[serde(default)]
    pub custom_agent: CustomAgentProfile,
    #[serde(default)]
    pub direct_api: DirectApiConfig,
    /// Model and Effort picker values for the Claude Code CLI agent.
    #[serde(default)]
    pub claude_cli: ClaudeCliOptions,
    #[serde(default)]
    pub auto_update: AutoUpdateConfig,
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
    /// Folder for new downloads. `None` means the system Downloads folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_folder: Option<PathBuf>,
}

fn default_true() -> bool {
    true
}

fn default_approval_timeout_secs() -> u64 {
    mcp_hub::DEFAULT_APPROVAL_TIMEOUT_SECS
}

/// Approval wait choices shown in Settings: `(seconds, label)`. `0` means no timeout.
pub const APPROVAL_TIMEOUT_CHOICES: [(u64, &str); 5] = [
    (120, "2 min"),
    (300, "5 min"),
    (900, "15 min"),
    (3600, "1 hour"),
    (0, "Never"),
];

impl AppSettings {
    /// Approval timeout as a `Duration`, or `None` when approvals never time out.
    pub fn approval_timeout(&self) -> Option<std::time::Duration> {
        (self.approval_timeout_secs > 0)
            .then(|| std::time::Duration::from_secs(self.approval_timeout_secs))
    }

    /// Short label for the current approval timeout (e.g. `"5 min"`, `"Never"`).
    pub fn approval_timeout_label(&self) -> String {
        APPROVAL_TIMEOUT_CHOICES
            .iter()
            .find(|(secs, _)| *secs == self.approval_timeout_secs)
            .map(|(_, label)| label.to_string())
            .unwrap_or_else(|| format!("{}s", self.approval_timeout_secs))
    }
}

fn default_profile_name() -> String {
    "Default".to_string()
}

fn default_agent_kind() -> AgentKind {
    if AgentKind::Antigravity.is_installed() {
        AgentKind::Antigravity
    } else if AgentKind::GitHubCopilot.is_installed() {
        AgentKind::GitHubCopilot
    } else if AgentKind::ClaudeCode.is_installed() {
        AgentKind::ClaudeCode
    } else if AgentKind::OpenAiCodex.is_installed() {
        AgentKind::OpenAiCodex
    } else {
        AgentKind::DirectApi
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            dark_mode: true,
            theme_preset: ThemePreset::default(),
            search_engine: SearchEngine::default(),
            restore_session: true,
            show_bookmarks_bar: true,
            address_bar_suggestions: true,
            active_profile: default_profile_name(),
            edge_import_dismissed: false,
            bridge_config: BridgeConfig::default(),
            tab_exposure_policy: TabExposurePolicy::ActiveTabOnly,
            auto_approve_readonly: true,
            approval_timeout_secs: default_approval_timeout_secs(),
            agent_attention_sound: true,
            agent_attention_taskbar: true,
            approved_origins: BTreeSet::new(),
            denied_origins: BTreeSet::new(),
            selected_agent: default_agent_kind(),
            custom_agent: CustomAgentProfile::default(),
            direct_api: DirectApiConfig::default(),
            claude_cli: ClaudeCliOptions::default(),
            auto_update: AutoUpdateConfig::default(),
            bookmarks: Vec::new(),
            download_folder: None,
        }
    }
}

impl AppSettings {
    pub fn default_path() -> PathBuf {
        storage::settings_path_for_profile("Default")
    }

    pub fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => {
                let mut s: Self = serde_json::from_str(&raw).unwrap_or_default();
                s.ensure_bookmark_ids();
                s
            }
            Err(_) => Self::default(),
        }
    }

    /// Give every bookmark a unique id (idempotent; fixes missing and duplicate ids).
    pub fn ensure_bookmark_ids(&mut self) -> bool {
        let mut seen = BTreeSet::new();
        let mut changed = false;
        for bm in &mut self.bookmarks {
            if bm.id.is_empty() || !seen.insert(bm.id.clone()) {
                loop {
                    let id = new_bookmark_id();
                    if seen.insert(id.clone()) {
                        bm.id = id;
                        break;
                    }
                }
                changed = true;
            }
        }
        changed
    }

    pub fn save_to(&self, path: &Path) {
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
    fn settings_roundtrip_preserves_origins_policy_and_direct_api() {
        let mut s = AppSettings::default();
        assert!(s.agent_attention_sound);
        assert!(s.agent_attention_taskbar);
        assert_eq!(s.theme_preset, ThemePreset::Nordic);
        s.theme_preset = ThemePreset::Sage;
        s.agent_attention_sound = false;
        s.agent_attention_taskbar = false;
        s.bridge_config.enable_native_webmcp_flag = true;
        s.tab_exposure_policy = TabExposurePolicy::AllTabsNamespaced;
        s.approved_origins.insert("https://example.com".into());
        s.denied_origins.insert("https://untrusted.test".into());
        s.selected_agent = AgentKind::DirectApi;
        s.custom_agent.command = "my-acp".into();
        s.direct_api.base_url = "http://localhost:11434/v1".into();
        s.direct_api.model = "qwen3:8b".into();
        s.auto_update.check_interval_hours = 24;
        s.auto_update.auto_download = true;
        s.auto_update.skipped_version = Some("v1.3.0".into());
        s.bookmarks.push(Bookmark::new(
            "WebMCP Demo",
            "https://demo.webmcp.dev",
            Some("Favorites".into()),
            true,
        ));

        let json = serde_json::to_string(&s).unwrap();
        let loaded: AppSettings = serde_json::from_str(&json).unwrap();
        assert!(loaded.bridge_config.enable_native_webmcp_flag);
        assert_eq!(loaded.tab_exposure_policy, TabExposurePolicy::AllTabsNamespaced);
        assert!(loaded.approved_origins.contains("https://example.com"));
        assert!(loaded.denied_origins.contains("https://untrusted.test"));
        assert_eq!(loaded.selected_agent, AgentKind::DirectApi);
        assert_eq!(loaded.direct_api.model, "qwen3:8b");
        assert_eq!(loaded.auto_update.check_interval_hours, 24);
        assert!(loaded.auto_update.auto_download);
        assert_eq!(loaded.auto_update.skipped_version.as_deref(), Some("v1.3.0"));
        assert_eq!(loaded.bookmarks.len(), 1);
        assert_eq!(loaded.bookmarks[0].title, "WebMCP Demo");
        assert!(!loaded.agent_attention_sound);
        assert!(!loaded.agent_attention_taskbar);
        assert_eq!(loaded.theme_preset, ThemePreset::Sage);

        // Legacy settings JSON without notification/theme fields defaults cleanly
        let legacy: AppSettings = serde_json::from_str("{}").unwrap();
        assert!(legacy.agent_attention_sound);
        assert!(legacy.agent_attention_taskbar);
        assert_eq!(legacy.theme_preset, ThemePreset::Nordic);
        assert_eq!(legacy.approval_timeout_secs, 300);
        assert_eq!(legacy.approval_timeout_label(), "5 min");
    }

    #[test]
    fn download_folder_defaults_to_system_and_roundtrips() {
        let s = AppSettings::default();
        assert_eq!(s.download_folder, None);
        let raw = serde_json::to_string(&s).unwrap();
        assert!(!raw.contains("downloadFolder"));

        let mut s = AppSettings::default();
        s.download_folder = Some(PathBuf::from(r"D:\Downloads\mcp"));
        let raw = serde_json::to_string(&s).unwrap();
        let loaded: AppSettings = serde_json::from_str(&raw).unwrap();
        assert_eq!(loaded.download_folder, Some(PathBuf::from(r"D:\Downloads\mcp")));
    }

    #[test]
    fn approval_timeout_roundtrips_and_can_be_disabled() {
        let mut s = AppSettings::default();
        assert_eq!(
            s.approval_timeout(),
            Some(std::time::Duration::from_secs(300))
        );
        s.approval_timeout_secs = 0;
        assert_eq!(s.approval_timeout(), None);
        assert_eq!(s.approval_timeout_label(), "Never");

        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"approvalTimeoutSecs\":0"));
        let loaded: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.approval_timeout(), None);

        s.approval_timeout_secs = 45;
        assert_eq!(s.approval_timeout_label(), "45s");
    }

    #[test]
    fn old_bookmarks_without_ids_get_unique_ids_on_load() {
        let dir = std::env::temp_dir().join(format!("mcpb-ids-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(
            &path,
            r#"{"bookmarks":[{"title":"A","url":"https://a.test"},{"title":"B","url":"https://b.test","id":"dup"},{"title":"C","url":"https://c.test","id":"dup"}]}"#,
        )
        .unwrap();
        let mut s = AppSettings::load_from(&path);
        let ids: BTreeSet<String> = s.bookmarks.iter().map(|b| b.id.clone()).collect();
        assert_eq!(ids.len(), 3);
        assert!(s.bookmarks.iter().all(|b| !b.id.is_empty()));
        assert_eq!(s.bookmarks[1].id, "dup");
        assert!(!s.ensure_bookmark_ids(), "second pass changes nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
