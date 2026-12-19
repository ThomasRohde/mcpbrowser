use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use agent_host::{
    AgentKind, AgentPreferences, ClaudeCliOptions, CustomAgentProfile, DirectApiConfig, SessionSelector,
};
use chrono::{DateTime, Utc};
use mcp_hub::TabExposurePolicy;
use serde::{Deserialize, Serialize};
use webmcp_protocol::BridgeConfig;

use crate::omnibox::SearchEngine;
use crate::storage;

/// Curated color theme palettes for `Ternlet` (each tuned for both Light and Dark mode,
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

/// A saved site bookmark (created in Ternlet or imported from Microsoft Edge).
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
    /// When the bookmark was added in Ternlet (absent for older and imported entries).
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DrawerTab {
    Tools,
    Trace,
}

/// Preferred sizes in logical pixels. A smaller window constrains the displayed
/// layout without changing these preferences.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DockLayout {
    pub width: f32,
    pub drawer_height: f32,
    pub drawer_open: bool,
    pub drawer_tab: DrawerTab,
}

impl Default for DockLayout {
    fn default() -> Self {
        Self {
            width: 460.0,
            drawer_height: 356.0,
            drawer_open: false,
            drawer_tab: DrawerTab::Tools,
        }
    }
}

impl DockLayout {
    pub const CHAT_MIN_HEIGHT: f32 = 260.0;
    pub const MIN_DRAWER_HEIGHT: f32 = 120.0;

    pub fn fit_width(width: f32, available: f32) -> f32 {
        // Keep at least 320 pixels for the page, even on a smaller monitor.
        width.clamp(320.0, (available - 320.0).clamp(320.0, 820.0))
    }

    pub fn fit_drawer(height: f32, available: f32) -> f32 {
        let limit = (available - Self::CHAT_MIN_HEIGHT).max(Self::MIN_DRAWER_HEIGHT);
        height.clamp(Self::MIN_DRAWER_HEIGHT, limit)
    }
}

/// Shared policy. Individual tabs retain their provider and model selections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ParallelAgents {
    pub max_running: usize,
    pub idle_minutes: u64,
    pub notify_completion: bool,
    pub notify_attention: bool,
}

impl Default for ParallelAgents {
    fn default() -> Self {
        Self {
            max_running: 3,
            idle_minutes: 15,
            notify_completion: true,
            notify_attention: true,
        }
    }
}

impl ParallelAgents {
    pub fn limit(self) -> usize {
        self.max_running.clamp(1, 8)
    }

    pub fn idle_timeout(self) -> std::time::Duration {
        std::time::Duration::from_secs(self.idle_minutes.clamp(1, 120) * 60)
    }
}

/// Persistent user settings & origin-scoped permission memory stored in `%LOCALAPPDATA%\Ternlet\Profiles\<profile>\settings.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    /// Never replace an unreadable settings file with fallback defaults.
    #[serde(skip)]
    pub load_failed: bool,
    #[serde(default = "default_true")]
    pub dark_mode: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_undo: Option<PreferenceUndo>,
    #[serde(default)]
    pub dock: DockLayout,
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
    pub parallel_agents: ParallelAgents,
    /// Menus and last confirmed choices for this profile, never permissions or modes.
    #[serde(default, deserialize_with = "load_pickers", skip_serializing_if = "HashMap::is_empty")]
    agent_pickers: HashMap<AgentKind, AgentPreferences>,
    #[serde(default)]
    pub custom_agent: CustomAgentProfile,
    /// Opaque profile revisions let restored chats detect a changed recipient
    /// without writing URLs, commands, arguments or credentials into chats.
    #[serde(default = "uuid::Uuid::new_v4")]
    pub custom_generation: uuid::Uuid,
    #[serde(default = "uuid::Uuid::new_v4")]
    pub direct_generation: uuid::Uuid,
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

/// The complete set of settings a Canvas can propose. Deliberately separate
/// from credentials, website access, profile paths and agent configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    pub dark_mode: bool,
    pub theme_preset: ThemePreset,
    pub show_bookmarks_bar: bool,
    pub restore_session: bool,
    pub search_engine: SearchEngine,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreferenceUndo {
    before: Preferences,
    after: Preferences,
}

impl Preferences {
    pub fn read(s: &AppSettings) -> Self {
        Self {
            dark_mode: s.dark_mode, theme_preset: s.theme_preset,
            show_bookmarks_bar: s.show_bookmarks_bar, restore_session: s.restore_session,
            search_engine: s.search_engine,
        }
    }

    pub fn preview(self, changes: &serde_json::Value) -> Result<Self, String> {
        let fields = changes.as_object().ok_or("Expected preference changes")?;
        let mut next = serde_json::json!(self);
        for (key, value) in fields {
            if next.get(key).is_none() {
                return Err("Unsupported preference".into());
            }
            next[key] = value.clone();
        }
        serde_json::from_value(next).map_err(|_| "Invalid preference value".into())
    }

    pub fn restore(self, s: &AppSettings) -> Result<Self, String> {
        let undo = s.canvas_undo.as_ref().ok_or("No previous Canvas change")?;
        let mut restored = serde_json::json!(self);
        let before = serde_json::json!(undo.before);
        let after = serde_json::json!(undo.after);
        for (key, old) in before.as_object().unwrap() {
            if old != &after[key] {
                if restored[key] != after[key] {
                    return Err("This preference changed since application. Review current settings first.".into());
                }
                restored[key] = old.clone();
            }
        }
        serde_json::from_value(restored).map_err(|_| "Invalid previous configuration".into())
    }

    pub fn save(self, s: &mut AppSettings, path: &Path, undo: bool) -> Result<(), String> {
        let before = Self::read(s);
        if self == before { return Ok(()); }
        let mut next = s.clone();
        next.canvas_undo = (!undo).then_some(PreferenceUndo { before, after: self });
        next.dark_mode = self.dark_mode;
        next.theme_preset = self.theme_preset;
        next.show_bookmarks_bar = self.show_bookmarks_bar;
        next.restore_session = self.restore_session;
        next.search_engine = self.search_engine;
        next.save_to(path).map_err(|_| "Could not save preferences. No change applied.")?;
        *s = next;
        Ok(())
    }
}

// A stale cache from another version must not reset the rest of the profile.
fn load_pickers<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<HashMap<AgentKind, AgentPreferences>, D::Error> {
    let value = serde_json::Value::deserialize(input)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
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
            load_failed: false,
            dark_mode: true,
            canvas_undo: None,
            dock: DockLayout::default(),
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
            parallel_agents: ParallelAgents::default(),
            agent_pickers: HashMap::new(),
            custom_agent: CustomAgentProfile::default(),
            direct_generation: uuid::Uuid::new_v4(),
            custom_generation: uuid::Uuid::new_v4(),
            direct_api: DirectApiConfig::default(),
            claude_cli: ClaudeCliOptions::default(),
            auto_update: AutoUpdateConfig::default(),
            bookmarks: Vec::new(),
            download_folder: None,
        }
    }
}

impl AppSettings {
    #[cfg(test)]
    pub fn cached_agent_selectors(&self) -> Vec<SessionSelector> {
        self.selectors_for(self.selected_agent)
    }

    pub fn selectors_for(&self, kind: AgentKind) -> Vec<SessionSelector> {
        if kind.uses_claude_cli() {
            return self.claude_cli.selectors();
        }
        self.agent_pickers
            .get(&kind)
            .map(AgentPreferences::selectors)
            .unwrap_or_default()
    }

    /// Record only validated menu choices, and avoid rewriting settings on
    /// every notification from an adapter.
    #[cfg(test)]
    pub fn remember_agent_selectors(&mut self, selectors: &[SessionSelector]) -> bool {
        self.remember_selectors_for(self.selected_agent, selectors)
    }

    pub fn remember_selectors_for(
        &mut self,
        kind: AgentKind,
        selectors: &[SessionSelector],
    ) -> bool {
        if kind == AgentKind::DirectApi {
            return false;
        }
        if kind.uses_claude_cli() {
            let before = self.claude_cli.clone();
            for selector in selectors {
                self.claude_cli.apply(&selector.config_id, &selector.current_id);
            }
            return before != self.claude_cli;
        }
        let preferences = AgentPreferences::from_selectors(selectors);
        if preferences == AgentPreferences::default() {
            return self.agent_pickers.remove(&kind).is_some();
        }
        if self.agent_pickers.get(&kind) == Some(&preferences) {
            return false;
        }
        self.agent_pickers.insert(kind, preferences);
        true
    }

    pub fn matches_custom_agent(&self, profile: &CustomAgentProfile) -> bool {
        self.custom_agent.command == profile.command
            && self.custom_agent.args == profile.args
            && self.custom_agent.env_lines == profile.env_lines
    }

    pub fn set_custom_agent(&mut self, profile: CustomAgentProfile) -> bool {
        let changed = !self.matches_custom_agent(&profile);
        if changed {
            self.custom_generation = uuid::Uuid::new_v4();
            self.agent_pickers.remove(&AgentKind::CustomAcp);
        }
        self.custom_agent = profile;
        changed
    }

    pub fn set_direct_api(&mut self, config: DirectApiConfig) {
        if self.direct_api.base_url != config.base_url || self.direct_api.api_key != config.api_key
        {
            self.direct_generation = uuid::Uuid::new_v4();
        }
        self.direct_api = config;
    }

    pub fn default_path() -> PathBuf {
        storage::settings_path_for_profile("Default")
    }

    /// Only Default chooses the startup profile. Its appearance and browser settings
    /// must come from the same file before either GPUI or WebView2 starts.
    pub fn load_active(path_for: impl Fn(&str) -> PathBuf) -> (String, Self) {
        let root = Self::load_from(&path_for("Default"));
        let name = root.active_profile.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("Default") {
            return ("Default".into(), root);
        }
        let mut active = Self::load_from(&path_for(name));
        active.active_profile = name.to_owned();
        (name.to_owned(), active)
    }

    pub fn load_from(path: &Path) -> Self {
        let mut settings: Self = match std::fs::read(path) {
            Ok(raw) => match serde_json::from_slice(&raw) {
                Ok(settings) => settings,
                Err(_) => return Self { load_failed: true, ..Self::default() },
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(_) => return Self { load_failed: true, ..Self::default() },
        };
        settings.ensure_bookmark_ids();
        for bookmark in &mut settings.bookmarks {
            if let Some(url) = storage::moved_canvas_url(&bookmark.url) {
                bookmark.url = url;
            }
        }
        settings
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

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if self.load_failed {
            return Err(std::io::Error::other("Could not read the original settings.json"));
        }
        storage::save_json(path, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_changes_preview_persist_and_restore_only_reviewed_fields() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let file = dir.join("settings.json");
        let mut s = AppSettings::default();
        let original = Preferences::read(&s);
        for invalid in [r#"{"darkMode":"true"}"#,r#"{"themePreset":"bad"}"#,
            r#"{"approvedOrigins":[]}"#,r#"{"directApi":{}}"#,r#"{"searchEngine":null}"#] {
            assert!(original.preview(&serde_json::from_str(invalid).unwrap()).is_err());
        }
        let next = original.preview(&serde_json::json!({"themePreset":"sage","darkMode":false})).unwrap();
        assert_eq!(Preferences::read(&s),original);
        s.load_failed = true;
        assert!(next.save(&mut s,&file,false).is_err());
        assert_eq!(Preferences::read(&s),original);
        s.load_failed = false;
        next.save(&mut s,&file,false).unwrap();
        let mut saved = AppSettings::load_from(&file);
        assert_eq!(Preferences::read(&saved),next);
        saved.theme_preset = ThemePreset::Warm;
        assert!(Preferences::read(&saved).restore(&saved).is_err());
        saved.theme_preset = ThemePreset::Sage;
        saved.restore_session = false;
        Preferences::read(&saved).restore(&saved).unwrap().save(&mut saved,&file,true).unwrap();
        assert_eq!(saved.theme_preset,original.theme_preset);
        assert!(saved.dark_mode && !saved.restore_session && saved.canvas_undo.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn dock_layout_survives_restart_and_is_profile_local() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let file = dir.join("settings.json");
        storage::write_profile_file(&file, r#"{"darkMode":false}"#).unwrap();
        let mut settings = AppSettings::load_from(&file);
        assert_eq!(settings.dock, DockLayout::default());
        settings.dock = DockLayout {
            width: 568.5,
            drawer_height: 421.0,
            drawer_open: true,
            drawer_tab: DrawerTab::Trace,
        };
        settings.save_to(&file).unwrap();
        let restored = AppSettings::load_from(&file);
        assert_eq!(restored.dock, settings.dock);
        assert!(!restored.dark_mode);
        let other = AppSettings::load_from(&dir.join("other.json"));
        assert_eq!(other.dock, DockLayout::default());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn dock_resizing_leaves_room_for_the_page_and_chat() {
        assert_eq!(DockLayout::fit_width(200.0, 900.0), 320.0);
        assert_eq!(DockLayout::fit_width(780.0, 900.0), 580.0);
        assert_eq!(DockLayout::fit_width(780.0, 1480.0), 780.0);
        assert_eq!(DockLayout::fit_width(950.0, 1480.0), 820.0);
        assert_eq!(DockLayout::fit_drawer(-5.0, 600.0), 120.0);
        assert_eq!(DockLayout::fit_drawer(480.0, 600.0), 340.0);
        assert_eq!(DockLayout::fit_drawer(480.0, 800.0), 480.0);
    }

    #[test]
    fn unreadable_settings_are_not_overwritten_with_defaults() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let file = dir.join("settings.json");
        let broken = r#"{"bookmarks":[{"title":"keep this"}"#;
        storage::write_profile_file(&file, broken).unwrap();
        let fallback = AppSettings::load_from(&file);
        assert!(fallback.load_failed);
        assert!(fallback.save_to(&file).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), broken);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn active_profile_drives_theme_and_ignores_nested_profile_choices() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let path = |name: &str| dir.join(format!("{name}.json"));
        let mut root = AppSettings::default();
        root.active_profile = "Work".into();
        root.dark_mode = true;
        root.save_to(&path("Default")).unwrap();
        let mut work = AppSettings::default();
        work.dark_mode = false;
        work.active_profile = "Another".into();
        work.save_to(&path("Work")).unwrap();
        let (name, settings) = AppSettings::load_active(path);
        assert_eq!(name, "Work");
        assert_eq!(settings.active_profile, name);
        assert!(!settings.dark_mode);
        assert!(AppSettings::load_from(&path("Default")).dark_mode);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn picker_cache_roundtrips_per_profile_and_per_agent() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let path = dir.join("settings.json");
        let mut settings = AppSettings::default();
        assert!(settings.agent_pickers.is_empty());
        settings.selected_agent = AgentKind::CustomAcp;
        let custom = ClaudeCliOptions {
            model: "sonnet".into(),
            effort: "medium".into(),
        }.selectors();
        assert!(settings.remember_agent_selectors(&custom));
        assert!(!settings.remember_agent_selectors(&custom));
        settings.selected_agent = AgentKind::GitHubCopilot;
        assert!(settings.cached_agent_selectors().is_empty());
        let copilot = ClaudeCliOptions {
            model: "opus".into(),
            effort: "high".into(),
        }.selectors();
        assert!(settings.remember_agent_selectors(&copilot));
        settings.save_to(&path).unwrap();
        let mut restored = AppSettings::load_from(&path);
        assert_eq!(restored.selected_agent, AgentKind::GitHubCopilot);
        assert_eq!(restored.cached_agent_selectors(), copilot);
        restored.selected_agent = AgentKind::CustomAcp;
        assert_eq!(restored.cached_agent_selectors(), custom);
        let other_profile = AppSettings::load_from(&dir.join("other.json"));
        assert!(other_profile.agent_pickers.is_empty());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn custom_adapter_changes_drop_only_its_own_choices() {
        let mut settings = AppSettings::default();
        settings.selected_agent = AgentKind::CustomAcp;
        let menu = settings.claude_cli.selectors();
        settings.remember_agent_selectors(&menu);
        let mut profile = settings.custom_agent.clone();
        profile.system_context = "Changed wording".into();
        assert!(!settings.set_custom_agent(profile.clone()));
        assert_eq!(settings.cached_agent_selectors(), menu);
        profile.command = "another-adapter".into();
        assert!(settings.set_custom_agent(profile));
        assert!(settings.cached_agent_selectors().is_empty());
    }

    #[test]
    fn old_or_malformed_picker_data_cannot_reset_other_settings() {
        for raw in [
            r#"{"selectedAgent":"openAiCodex","restoreSession":false}"#,
            r#"{"selectedAgent":"openAiCodex","restoreSession":false,"agentPickers":{"openAiCodex":42}}"#,
        ] {
            let settings: AppSettings = serde_json::from_str(raw).unwrap();
            assert_eq!(settings.selected_agent, AgentKind::OpenAiCodex);
            assert!(!settings.restore_session);
            assert!(settings.cached_agent_selectors().is_empty());
        }
    }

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
