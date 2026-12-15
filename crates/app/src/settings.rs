use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use agent_host::{AgentKind, CustomAgentProfile, DirectApiConfig};
use mcp_hub::TabExposurePolicy;
use serde::{Deserialize, Serialize};
use webmcp_protocol::BridgeConfig;

/// A saved WebMCP site bookmark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

/// Persistent user settings & origin-scoped permission memory stored in `.mcpbrowser-settings.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_true")]
    pub dark_mode: bool,
    #[serde(default)]
    pub bridge_config: BridgeConfig,
    #[serde(default)]
    pub tab_exposure_policy: TabExposurePolicy,
    #[serde(default = "default_true")]
    pub auto_approve_readonly: bool,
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
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
}

fn default_true() -> bool {
    true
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
            bridge_config: BridgeConfig::default(),
            tab_exposure_policy: TabExposurePolicy::ActiveTabOnly,
            auto_approve_readonly: true,
            approved_origins: BTreeSet::new(),
            denied_origins: BTreeSet::new(),
            selected_agent: default_agent_kind(),
            custom_agent: CustomAgentProfile::default(),
            direct_api: DirectApiConfig::default(),
            bookmarks: Vec::new(),
        }
    }
}

impl AppSettings {
    pub fn default_path() -> PathBuf {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(".mcpbrowser-settings.json")
    }

    pub fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save_to(&self, path: &Path) {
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
        s.bridge_config.enable_native_webmcp_flag = true;
        s.tab_exposure_policy = TabExposurePolicy::AllTabsNamespaced;
        s.approved_origins.insert("https://example.com".into());
        s.denied_origins.insert("https://untrusted.test".into());
        s.selected_agent = AgentKind::DirectApi;
        s.custom_agent.command = "my-acp".into();
        s.direct_api.base_url = "http://localhost:11434/v1".into();
        s.direct_api.model = "qwen3:8b".into();
        s.bookmarks.push(Bookmark {
            title: "WebMCP Demo".into(),
            url: "https://demo.webmcp.dev".into(),
        });

        let json = serde_json::to_string(&s).unwrap();
        let loaded: AppSettings = serde_json::from_str(&json).unwrap();
        assert!(loaded.bridge_config.enable_native_webmcp_flag);
        assert_eq!(loaded.tab_exposure_policy, TabExposurePolicy::AllTabsNamespaced);
        assert!(loaded.approved_origins.contains("https://example.com"));
        assert!(loaded.denied_origins.contains("https://untrusted.test"));
        assert_eq!(loaded.selected_agent, AgentKind::DirectApi);
        assert_eq!(loaded.direct_api.model, "qwen3:8b");
        assert_eq!(loaded.bookmarks.len(), 1);
        assert_eq!(loaded.bookmarks[0].title, "WebMCP Demo");
    }
}
