use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use webmcp_protocol::CustomToolSpec;

mod site_tools;
pub use site_tools::ProfileTools;

pub const NEW_TAB_URL: &str = "ternlet://newtab";

/// Only rewrite the former Pages entry points. Keep queries and document fragments.
pub fn moved_canvas_url(raw: &str) -> Option<String> {
    let tail = raw.trim().strip_prefix("https://thomasrohde.github.io/mcpbrowser")?;
    let boundary = tail.find(['?', '#']).unwrap_or(tail.len());
    match &tail[..boundary] {
        "" | "/" | "/index.html" | "/canvas" | "/canvas/" | "/canvas/index.html"
        | "/playground" | "/playground/" | "/playground/index.html" => {
            Some(format!("{CANVAS_URL}{}", &tail[boundary..]))
        }
        _ => None,
    }
}

pub const CANVAS_URL: &str = "https://thomasrohde.github.io/ternlet/canvas/";

#[test]
fn moved_canvas_links_preserve_the_document_and_ignore_other_paths() {
    assert_eq!(
        moved_canvas_url("https://thomasrohde.github.io/mcpbrowser/canvas/?mode=edit#doc=one"),
        Some(format!("{CANVAS_URL}?mode=edit#doc=one"))
    );
    assert!(moved_canvas_url("https://thomasrohde.github.io/mcpbrowser-copy/").is_none());
    assert!(moved_canvas_url("https://example.com/mcpbrowser/canvas/").is_none());
}

pub fn new_tab_alias(raw: &str) -> Option<String> {
    let url = raw.trim().trim_end_matches('/');
    (url.eq_ignore_ascii_case(NEW_TAB_URL) || url.eq_ignore_ascii_case("mcpbrowser://newtab"))
        .then(|| NEW_TAB_URL.to_string())
}

/// Write alongside the destination so a short write or a blocked replacement
/// cannot truncate the last good profile data. Never delete the old file first.
pub fn write_profile_file(path: &Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    atomic_write(path, data.as_ref(), |temp| std::fs::rename(temp, path))
}

fn atomic_write(
    path: &Path,
    data: &[u8],
    publish: impl FnOnce(&Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::{fs, io::Write};
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut file = fs::File::create_new(&temp)?;
    let written = file.write_all(data);
    drop(file);
    if let Err(error) = written.and_then(|_| publish(&temp)) {
        let _ = fs::remove_file(temp);
        return Err(error);
    }
    Ok(())
}

pub fn save_json(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    write_profile_file(path, serde_json::to_vec_pretty(value)?)
}

/// Returns the root application data directory (`%LOCALAPPDATA%\Ternlet` on Windows).
pub fn app_data_root() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let trimmed = local.trim();
        if !trimmed.is_empty() {
            return mcp_hub::data_root(Path::new(trimmed));
        }
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".mcpbrowser-data")
}

/// Returns the profile directory (`%LOCALAPPDATA%\Ternlet\Profiles\<profile>`).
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

/// Lists existing profile names under `%LOCALAPPDATA%\Ternlet\Profiles\`, always including `"Default"`.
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

pub fn custom_tools_skill_path_for_profile(profile_name: &str) -> PathBuf {
    profile_dir(profile_name)
        .join("skills")
        .join("custom-webmcp-authoring.md")
}

pub fn site_skills_dir_for_profile(profile_name: &str) -> PathBuf {
    profile_dir(profile_name).join("skills").join("sites")
}

/// Produce a deterministic, filesystem-safe filename slug for an origin (e.g.
/// `https://play2048.co` -> `https_play2048.co`, `http://127.0.0.1:8080` -> `http_127.0.0.1_8080`).
pub fn site_skill_slug(origin: &str) -> String {
    let trimmed = origin.trim().to_ascii_lowercase();
    let stripped = trimmed
        .replace("://", "_")
        .replace(':', "_");
    let mut slug = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_' {
            slug.push(ch);
        } else {
            slug.push('_');
        }
    }
    while slug.contains("..") {
        slug = slug.replace("..", "_");
    }
    let trimmed_slug = slug.trim_matches(['_', '.']).to_string();
    let capped: String = trimmed_slug.chars().take(96).collect();
    if capped.is_empty() {
        "site".to_string()
    } else {
        capped
    }
}

pub fn site_skill_path_for_origin(profile_name: &str, origin: &str) -> PathBuf {
    site_skills_dir_for_profile(profile_name).join(format!("{}.md", site_skill_slug(origin)))
}

/// Extract `scheme://host[:port]` from a URL (empty for `about:blank` or invalid URLs).
pub fn origin_from_url(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(idx) = trimmed.find("://") {
        let after_scheme = &trimmed[idx + 3..];
        let host_end = after_scheme
            .find(['/', '?', '#'])
            .unwrap_or(after_scheme.len());
        let host = &after_scheme[..host_end];
        if !host.is_empty() {
            return format!("{}://{}", &trimmed[..idx], host);
        }
    }
    String::new()
}

/// Extract the pathname portion of a URL (always starting with `/`, with `?query` and `#fragment` stripped).
pub fn path_from_url(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(idx) = trimmed.find("://") {
        let after_scheme = &trimmed[idx + 3..];
        let rest_start = after_scheme
            .find(['/', '?', '#'])
            .unwrap_or(after_scheme.len());
        let rest = &after_scheme[rest_start..];
        if let Some(stripped) = rest.strip_prefix('/') {
            let end = stripped.find(['?', '#']).unwrap_or(stripped.len());
            return format!("/{}", &stripped[..end]);
        }
    }
    "/".to_string()
}

/// Normalize an optional path prefix (e.g. `"document/"` -> `Some("/document")`, `"/"` or `""` -> `None`).
/// Rejects `..` traversal segments.
pub fn normalize_path_prefix(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let without_qf = trimmed
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim();
    let segments: Vec<&str> = without_qf
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if segments.is_empty() || segments.contains(&"..") {
        return None;
    }
    Some(format!("/{}", segments.join("/")))
}

/// Segment-boundary, case-insensitive path prefix check.
/// `"/document"` matches `"/document"`, `"/document/"`, and `"/document/d/123"`,
/// but NOT `"/documents"` or `"/spreadsheets/d/123"`.
pub fn path_matches_prefix(url_path: &str, prefix: &str) -> bool {
    let Some(norm_prefix) = normalize_path_prefix(prefix) else {
        return true;
    };
    let clean_path = url_path.split(['?', '#']).next().unwrap_or("/");
    let path_lower = clean_path.to_ascii_lowercase();
    let prefix_lower = norm_prefix.to_ascii_lowercase();
    if path_lower == prefix_lower {
        return true;
    }
    path_lower
        .strip_prefix(&prefix_lower)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Built-in app-prefix detection for well-known multi-app origins where the first path segment
/// represents a completely separate standalone web application (e.g. `docs.new` ->
/// `docs.google.com/document` vs `sheets.new` -> `docs.google.com/spreadsheets`).
pub fn default_app_path_prefix(url: &str) -> Option<String> {
    let origin = origin_from_url(url);
    let host_port = origin.split("://").nth(1)?.to_ascii_lowercase();
    let host = host_port.split(':').next().unwrap_or("");
    let path = path_from_url(url);
    let mut segs = path.split('/').filter(|s| !s.is_empty());
    let mut first = segs.next()?.to_ascii_lowercase();

    // Handle Google multi-account prefix `/u/0/<app>` if ever encountered before the app segment.
    if first == "u" {
        if let Some(acct) = segs.next() {
            if acct.chars().all(|c| c.is_ascii_digit()) {
                if let Some(next_app) = segs.next() {
                    first = next_app.to_ascii_lowercase();
                }
            }
        }
    }

    let known_app = match host {
        "docs.google.com" => matches!(
            first.as_str(),
            "document" | "spreadsheets" | "presentation" | "forms" | "drawings" | "videos"
        ),
        "outlook.office.com" | "outlook.office365.com" | "outlook.live.com" => matches!(
            first.as_str(),
            "mail" | "calendar" | "people" | "files" | "to-do" | "tasks" | "bookings"
        ),
        "www.google.com" | "google.com" => matches!(
            first.as_str(),
            "maps" | "flights" | "finance" | "travel"
        ),
        h if h.ends_with(".atlassian.net") => matches!(
            first.as_str(),
            "wiki" | "jira" | "servicedesk" | "projects"
        ),
        _ => false,
    };

    if known_app {
        Some(format!("/{first}"))
    } else {
        None
    }
}

/// Combine an origin and optional path prefix into a canonical scope key
/// (e.g., `https://docs.google.com/document` or `https://play2048.co`).
pub fn format_scope_key(origin: &str, path_prefix: Option<&str>) -> String {
    let clean_origin = origin_from_url(origin);
    let base = if clean_origin.is_empty() {
        origin.trim().trim_end_matches('/').to_string()
    } else {
        clean_origin
    };
    if base.is_empty() {
        return String::new();
    }
    match path_prefix.and_then(normalize_path_prefix) {
        Some(prefix) => format!("{base}{prefix}"),
        None => base,
    }
}

/// Split a scope key (`https://docs.google.com/document` or `https://play2048.co`)
/// into `(origin, Option<normalized_path_prefix>)`.
pub fn split_scope_key(scope: &str) -> (String, Option<String>) {
    let trimmed = scope.trim();
    let origin = origin_from_url(trimmed);
    if origin.is_empty() {
        return (trimmed.to_string(), None);
    }
    let rest = &trimmed[origin.len()..];
    (origin, normalize_path_prefix(rest))
}

/// Default canonical site scope for a URL, automatically separating known multi-app origins
/// by their app path prefix (`docs.google.com/document` vs `docs.google.com/spreadsheets`)
/// while keeping single-app origins concise (`https://play2048.co`).
pub fn default_site_scope_from_url(url: &str) -> String {
    let origin = origin_from_url(url);
    if origin.is_empty() {
        return String::new();
    }
    let prefix = default_app_path_prefix(url);
    format_scope_key(&origin, prefix.as_deref())
}

/// Check whether a tab's current `(url, origin)` still satisfies an approval's expected scope.
///
/// Supports both whole-origin scopes (`https://play2048.co`, or explicit `pathPrefix: ""` on
/// `https://docs.google.com`) and path-scoped multi-app scopes (`https://docs.google.com/spreadsheets`,
/// `https://corp.example.com/crm`). Rejects navigation to a different origin or a different app path.
pub fn url_matches_approval_scope(tab_url: &str, tab_origin: &str, expected_scope: &str) -> bool {
    let current_origin = {
        let from_url = origin_from_url(tab_url);
        if !from_url.is_empty() {
            from_url
        } else {
            tab_origin.trim().to_string()
        }
    };
    let trimmed_expected = expected_scope.trim();
    if trimmed_expected.is_empty() {
        return current_origin.is_empty();
    }
    let (expected_origin, expected_prefix) = split_scope_key(trimmed_expected);
    if current_origin.is_empty() || !current_origin.eq_ignore_ascii_case(&expected_origin) {
        return false;
    }
    match expected_prefix {
        None => true,
        Some(prefix) => {
            let current_path = path_from_url(tab_url);
            path_matches_prefix(&current_path, &prefix)
                || default_app_path_prefix(tab_url)
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(&prefix))
        }
    }
}

pub fn webview_userdata_dir_for_profile(profile_name: &str) -> PathBuf {
    profile_dir(profile_name).join("webview-userdata")
}

/// One-time migration from legacy CWD `.mcpbrowser-settings.json` into `%LOCALAPPDATA%\Ternlet\Profiles\Default\settings.json`.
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
        if let Err(error) = save_json(path, self) {
            tracing::warn!(%error, file = ?path.file_name(), "Unable to save profile data");
        }
    }

    pub fn record_visit(&mut self, url: &str, title: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("about:")
            || trimmed.starts_with("ternlet://")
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

    /// Only remove entries from the UI after the profile file has been replaced.
    pub fn delete_and_save(&mut self, path: &Path, url: Option<&str>) -> std::io::Result<usize> {
        let mut next = self.clone();
        let count = match url {
            Some(url) => usize::from(next.remove(url)),
            None => next.clear(),
        };
        save_json(path, &next)?;
        *self = next;
        Ok(count)
    }

    /// Remove one URL from history. Returns true when it was there.
    pub fn remove(&mut self, url: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.url != url);
        self.entries.len() != before
    }

    /// Remove all history. Returns how many entries were removed.
    pub fn clear(&mut self) -> usize {
        let removed = self.entries.len();
        self.entries.clear();
        removed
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
        if let Err(error) = save_json(path, self) {
            tracing::warn!(%error, file = ?path.file_name(), "Unable to save profile data");
        }
    }
}

/// Controls whether an origin uses its cached custom AI tools or native WebMCP tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SiteToolMode {
    /// Use the saved tools on sites without native tools, or when explicitly selected.
    #[default]
    UseCustom,
    /// Native WebMCP tools are preferred; custom tools remain archived until re-enabled or deleted.
    PreferNative,
}

/// Cached set of custom AI-synthesized WebMCP tools bound to an origin (`scheme://host[:port]`)
/// and optional path prefix (e.g. `"/document"` vs `"/spreadsheets"` on `https://docs.google.com`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteCustomToolPack {
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
    #[serde(default)]
    pub mode: SiteToolMode,
    /// Older versions set useCustom on every save. Only a deliberate user
    /// selection should replace a site's own tools, including after a restart.
    #[serde(default)]
    pub prefer_custom: bool,
    #[serde(default)]
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub tools: Vec<CustomToolSpec>,
    /// Keep site-specific settings written by other versions, including when
    /// the last tool is removed. An explicit whole-pack deletion clears them.
    #[serde(flatten)]
    extra: std::collections::BTreeMap<String, serde_json::Value>,
}

impl SiteCustomToolPack {
    pub fn use_custom(&self, native_available: bool) -> bool {
        !self.tools.is_empty()
            && self.mode == SiteToolMode::UseCustom
            && (self.prefer_custom || !native_available)
    }

    /// Canonical scope key (e.g. `"https://docs.google.com/document"` or `"https://play2048.co"`).
    pub fn scope_key(&self) -> String {
        format_scope_key(&self.origin, self.path_prefix.as_deref())
    }

    fn normalized_prefix(&self) -> Option<String> {
        self.path_prefix
            .as_deref()
            .and_then(normalize_path_prefix)
    }

    /// Returns match specificity (prefix length, or `0` for origin-wide) if this pack applies to `url`.
    /// Prevents legacy unscoped packs on built-in multi-app hosts (like `docs.google.com`) from leaking
    /// across distinct apps (like `/document` vs `/spreadsheets`).
    pub fn match_specificity(&self, url: &str) -> Option<usize> {
        let url_origin = origin_from_url(url);
        if url_origin.is_empty() || !self.origin.eq_ignore_ascii_case(&url_origin) {
            return None;
        }
        let url_path = path_from_url(url);
        match self.normalized_prefix() {
            Some(prefix) => {
                if path_matches_prefix(&url_path, &prefix)
                    || default_app_path_prefix(url)
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(&prefix))
                {
                    Some(prefix.len())
                } else {
                    None
                }
            }
            None => {
                // On known multi-app paths (e.g. docs.google.com/spreadsheets), do not leak an
                // unscoped origin-wide pack from another app.
                if default_app_path_prefix(url).is_some() {
                    None
                } else {
                    Some(0)
                }
            }
        }
    }
}

/// In-memory matching and editing, also the shape of the former combined store.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomToolStore {
    #[serde(default)]
    pub packs: Vec<SiteCustomToolPack>,
}

impl CustomToolStore {
    fn pack_matches_scope(pack: &SiteCustomToolPack, origin: &str, prefix: Option<&str>) -> bool {
        if !pack.origin.eq_ignore_ascii_case(origin) {
            return false;
        }
        match (pack.normalized_prefix(), prefix.and_then(normalize_path_prefix)) {
            (None, None) => true,
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(&b),
            _ => false,
        }
    }

    /// Look up a pack by exact scope key (`"https://docs.google.com/document"` or `"https://play2048.co"`).
    pub fn get(&self, scope: &str) -> Option<&SiteCustomToolPack> {
        let trimmed = scope.trim();
        if trimmed.is_empty() {
            return None;
        }
        let (origin, prefix) = split_scope_key(trimmed);
        self.packs
            .iter()
            .find(|p| Self::pack_matches_scope(p, &origin, prefix.as_deref()))
    }

    /// Find the most-specific cached pack matching a live tab URL (longest matching `path_prefix` wins).
    pub fn match_url(&self, url: &str) -> Option<&SiteCustomToolPack> {
        self.packs
            .iter()
            .filter_map(|p| p.match_specificity(url).map(|spec| (spec, p)))
            .max_by_key(|(spec, _)| *spec)
            .map(|(_, p)| p)
    }

    /// One-time migration for legacy unscoped `https://docs.google.com` packs created before
    /// path-aware multi-app scoping existed. Infers `/document`, `/spreadsheets`, `/presentation`,
    /// or `/forms` from the pack's tool names/code and migrates its companion site skill file too.
    fn migrate_legacy_multi_app_packs(
        &mut self,
        site_skills_dir: Option<&Path>,
    ) -> std::io::Result<bool> {
        let mut changed = false;
        let legacy_indices: Vec<usize> = self
            .packs
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.origin.eq_ignore_ascii_case("https://docs.google.com")
                    && p.normalized_prefix().is_none()
            })
            .map(|(ix, _)| ix)
            .collect();

        for ix in legacy_indices {
            let inferred = infer_google_docs_suite_prefix(&self.packs[ix].tools);
            let Some(prefix) = inferred else {
                continue;
            };
            let target_scope = format_scope_key("https://docs.google.com", Some(prefix));
            if self.get(&target_scope).is_some() {
                continue;
            }
            self.packs[ix].path_prefix = Some(prefix.to_string());
            changed = true;

            // Also migrate companion legacy Per-Site Skill file if present.
            let Some(site_skills_dir) = site_skills_dir else { continue };
            let old_skill = site_skills_dir.join(format!(
                "{}.md",
                site_skill_slug("https://docs.google.com")
            ));
            let new_skill = site_skills_dir.join(format!("{}.md", site_skill_slug(&target_scope)));
            if old_skill.try_exists()? {
                let updated = std::fs::read_to_string(&old_skill)?.replacen(
                    "# Site Skill — https://docs.google.com",
                    &format!("# Site Skill — {target_scope}"),
                    1,
                );
                if !new_skill.try_exists()? {
                    site_tools::create_file(&new_skill, updated.as_bytes())?;
                }
                if std::fs::read(&new_skill)? == updated.as_bytes() {
                    std::fs::remove_file(&old_skill)?;
                } else {
                    tracing::warn!(?new_skill, "Kept both differing Google Docs site skills");
                }
            }
        }

        Ok(changed)
    }

    /// Saving an edit preserves the user's existing tool preference.
    pub fn upsert_tools(
        &mut self,
        scope: &str,
        created_by: &str,
        incoming: Vec<CustomToolSpec>,
        replace_all: bool,
    ) -> usize {
        let now = Utc::now();
        let (origin, path_prefix) = split_scope_key(scope);
        if let Some(pack) = self
            .packs
            .iter_mut()
            .find(|p| Self::pack_matches_scope(p, &origin, path_prefix.as_deref()))
        {
            pack.updated_at = now;
            if !created_by.trim().is_empty() {
                pack.created_by = created_by.to_string();
            }
            if replace_all {
                pack.tools = incoming;
            } else {
                for tool in incoming {
                    if let Some(existing) = pack.tools.iter_mut().find(|t| t.name == tool.name) {
                        *existing = tool;
                    } else {
                        pack.tools.push(tool);
                    }
                }
            }
            pack.tools.sort_by(|a, b| a.name.cmp(&b.name));
            pack.tools.len()
        } else {
            let mut tools = incoming;
            tools.sort_by(|a, b| a.name.cmp(&b.name));
            let count = tools.len();
            self.packs.push(SiteCustomToolPack {
                origin,
                path_prefix,
                mode: SiteToolMode::UseCustom,
                prefer_custom: false,
                created_by: created_by.to_string(),
                created_at: now,
                updated_at: now,
                tools,
                extra: Default::default(),
            });
            self.packs.sort_by_key(|a| a.scope_key());
            count
        }
    }

    pub fn set_mode(&mut self, scope: &str, mode: SiteToolMode) -> bool {
        let (origin, path_prefix) = split_scope_key(scope);
        if let Some(pack) = self
            .packs
            .iter_mut()
            .find(|p| Self::pack_matches_scope(p, &origin, path_prefix.as_deref()))
        {
            pack.mode = mode;
            pack.prefer_custom = mode == SiteToolMode::UseCustom;
            pack.updated_at = Utc::now();
            true
        } else {
            false
        }
    }

    /// Delete a single custom tool (when `tool_name` is `Some`) or the entire scoped pack (when `None`).
    /// Keep a deliberate site preference when deleting just the last tool.
    pub fn delete(&mut self, scope: &str, tool_name: Option<&str>) -> bool {
        let (origin, path_prefix) = split_scope_key(scope);
        let Some(pos) = self
            .packs
            .iter()
            .position(|p| Self::pack_matches_scope(p, &origin, path_prefix.as_deref()))
        else {
            return false;
        };
        if let Some(name) = tool_name {
            let before = self.packs[pos].tools.len();
            self.packs[pos].tools.retain(|t| t.name != name);
            let removed = self.packs[pos].tools.len() != before;
            let pack = &self.packs[pos];
            if removed && pack.tools.is_empty() && pack.extra.is_empty()
                && !pack.prefer_custom && pack.mode == SiteToolMode::UseCustom
            {
                self.packs.remove(pos);
            } else if removed {
                self.packs[pos].updated_at = Utc::now();
            }
            removed
        } else {
            self.packs.remove(pos);
            true
        }
    }
}

fn infer_google_docs_suite_prefix(tools: &[CustomToolSpec]) -> Option<&'static str> {
    if tools.is_empty() {
        return None;
    }
    let mut corpus = String::new();
    for t in tools {
        corpus.push_str(&t.name);
        corpus.push(' ');
        corpus.push_str(&t.description);
        corpus.push(' ');
        corpus.push_str(&t.code);
        corpus.push('\n');
    }
    let lower = corpus.to_ascii_lowercase();
    let score = |keywords: &[&str]| -> usize {
        keywords
            .iter()
            .map(|kw| lower.matches(kw).count())
            .sum()
    };
    let candidates: [(&'static str, usize); 4] = [
        (
            "/document",
            score(&[
                "kix-",
                "document",
                "get_doc",
                "compose_document",
                "docs-title",
                "paragraph",
                "heading1",
            ]),
        ),
        (
            "/spreadsheets",
            score(&[
                "waffle",
                "spreadsheet",
                "get_sheet",
                "cell_value",
                "formula-bar",
                "grid-container",
                "a1notation",
            ]),
        ),
        (
            "/presentation",
            score(&[
                "punch-",
                "presentation",
                "speaker_notes",
                "slide_count",
                "add_slide",
            ]),
        ),
        (
            "/forms",
            score(&["freebird", "google forms", "form_question", "submit_form"]),
        ),
    ];
    let mut sorted = candidates;
    sorted.sort_by(|a, b| b.1.cmp(&a.1));
    if sorted[0].1 > 0 && sorted[0].1 > sorted[1].1 {
        Some(sorted[0].0)
    } else {
        None
    }
}

/// Curated default authoring skill seeded into each profile so every embedded AI agent
/// writes resilient, CSP-proof, concise custom WebMCP tools on the first try.
pub const DEFAULT_CUSTOM_TOOLS_SKILL: &str = r#"# Ternlet Custom WebMCP Tool Authoring Skill (Global)

Follow this playbook whenever building or refining custom WebMCP tools for a website that does not natively expose `document.modelContext`.

## 1. Workflow
1. **Inspect First:** Call `browser_inspect_dom` (narrowing with `selector` when helpful) and/or `browser_read_page` to understand the live DOM, interactive controls, ARIA attributes, and state containers.
2. **Design Minimal, Composable Tools:**
   - Start with 1–2 **read-only** state tools (`readOnlyHint: true`, e.g., `get_board_state`, `get_items`) that return compact, structured JSON.
   - Add focused **action** tools (`readOnlyHint: false`, e.g., `make_move`, `submit_search`, `new_game`) with strict JSON Schema (`enum`, `required`, clear descriptions).
   - Use short `snake_case` names (`[a-z][a-z0-9_]*`).
3. **Prefer Batch & Compound Tools Where Sequential Actions Make Sense:**
   - Whenever users or agents are likely to perform repeated steps on a site (playing multiple turns in a game, filling multi-field forms, adding several items to a cart, updating multiple rows/filters), **also build a batch tool** (e.g., `play_moves({ directions: ["up", "left", "down"], stopOnNoChange: true })`, `fill_form({ fields })`, `bulk_action({ ids, action })`) instead of forcing one LLM round-trip per step.
   - Always include clean safety guardrails in batch tools: cap batch length per call (e.g., max 20–50 steps/items), support `stopOnNoChange` / `stopOnError`, wait briefly for UI/state updates between steps, and return a concise step summary plus the final state.
4. **Save with `browser_save_custom_tools`:** Your tool `code` runs as the body of `async (args) => { <code> }` via CSP-proof CDP `Runtime.evaluate` (`awaitPromise: true`, `userGesture: true`). Return a plain JSON-serializable object or string.
   - **Multi-app origins & redirects:** Known multi-app hosts (such as `docs.google.com/document` vs `docs.google.com/spreadsheets` vs `/presentation` vs `/forms`, `outlook.office.com/mail` vs `/calendar`, `*.atlassian.net/wiki` vs `/jira`) are automatically scoped by their app path prefix (`siteScope` in `browser_get_page_info`). For any other host that hosts multiple distinct web apps under separate paths (e.g., `corp.example.com/crm` vs `/billing`), pass `pathPrefix: "/crm"` to `browser_save_custom_tools` and `browser_propose_skill_update` so their tools and skills stay cleanly separated.
5. **Verify Live:** Immediately invoke your newly saved read, action, and batch tools to confirm they work on the live page. If anything fails or returns stale state, fix and re-save with `browser_save_custom_tools`.

## 2. Selector & DOM Resilience
- Prefer semantic selectors (`[aria-label]`, `[data-testid]`, `[role]`, `id`, `name`, stable structural attributes) over hashed/generated CSS class names (`.css-1a2b3c`).
- Never return giant raw HTML blobs; extract clean structured fields (numbers, arrays, statuses).
- Guard null elements and throw a clear, actionable `Error("...")` if the expected UI is missing or on a different route.

## 3. Framework & Game Interaction Patterns
- **React / Vue / Svelte controlled inputs:** Set values through the native prototype setter, then dispatch bubbling `input` and `change` events:
  ```js
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  setter.call(el, String(args.value));
  el.dispatchEvent(new Event("input", { bubbles: true }));
  el.dispatchEvent(new Event("change", { bubbles: true }));
  ```
- **Keyboard-driven apps & games (e.g., 2048):** Blur any focused input (`document.activeElement?.blur?.()`), dispatch `KeyboardEvent("keydown", { key, code, keyCode, which, bubbles: true, cancelable: true })` (plus `"keyup"`) on `window` or the game container, and poll/wait briefly (`~150 ms`) until state updates before returning.
- **Canvas / WebGL apps:** Prefer decoding persisted `localStorage` / `sessionStorage` state cross-checked with semantic HUD DOM elements (e.g. score/status labels) instead of pixel-scraping canvases.
- **Conditional confirmation modals:** After clicking destructive actions (like `New Game` or `Delete`), briefly check for a confirmation dialog button and handle it cleanly; avoid brittle positional selectors like `firstElementChild`.
- **Multi-step async UI:** Use short bounded polling loops (e.g., up to 2000 ms) instead of fixed multi-second sleeps when waiting for DOM updates.

## 4. Two-Layer Skills (Global vs. Per-Site)
`Ternlet` maintains two complementary skill layers:
- **`scope: "global"` (`custom-webmcp-authoring.md`):** Only for **reusable cross-site** engineering patterns and pitfalls that apply to many websites. Keep it lean and free of site-specific details.
- **`scope: "site"` (`skills/sites/<origin>.md`):** For **site-specific** schemas (`localStorage` keys, DOM quirks, routes, selectors) and **site usage strategy** (e.g., optimal workflows, batch sizes, rules of a game or web app). Agents read the Per-Site Skill via `browser_get_site_skill` (and automatically inside `browser_get_authoring_skill`) on future visits.
- Propose concise, non-redundant updates via `browser_propose_skill_update` with the right `scope` whenever you learn something genuinely valuable.

## Learned Lessons
"#;

/// Helper for loading, saving, resetting, and appending lessons to `custom-webmcp-authoring.md`.
pub struct CustomToolSkillStore;

impl CustomToolSkillStore {
    pub fn load_or_seed(path: &Path) -> String {
        if let Ok(raw) = std::fs::read_to_string(path) {
            if !raw.trim().is_empty() {
                return raw;
            }
        }
        Self::save(path, DEFAULT_CUSTOM_TOOLS_SKILL);
        DEFAULT_CUSTOM_TOOLS_SKILL.to_string()
    }

    pub fn save(path: &Path, content: &str) {
        if let Err(error) = write_profile_file(path, content) {
            tracing::warn!(%error, "Unable to save skill");
        }
    }

    pub fn reset_to_default(path: &Path) -> String {
        Self::save(path, DEFAULT_CUSTOM_TOOLS_SKILL);
        DEFAULT_CUSTOM_TOOLS_SKILL.to_string()
    }

    pub fn append_lesson(
        path: &Path,
        current: &str,
        title: &str,
        rationale: &str,
        rule_markdown: &str,
    ) -> String {
        let mut next = current.trim_end().to_string();
        if !next.contains("## Learned Lessons") {
            next.push_str("\n\n## Learned Lessons");
        }
        next.push_str(&format!(
            "\n\n### {}\n_{}_\n\n{}\n",
            title.trim(),
            rationale.trim(),
            rule_markdown.trim()
        ));
        Self::save(path, &next);
        next
    }
}

/// Summary metadata for a persisted Per-Site Skill file under `skills/sites/<slug>.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteSkillSummary {
    pub origin: String,
    pub path: PathBuf,
    pub bytes: usize,
}

/// Helper for managing Per-Site Skill playbooks (`skills/sites/<origin-slug>.md`).
pub struct SiteSkillStore;

impl SiteSkillStore {
    pub fn load(path: &Path) -> Option<String> {
        let raw = std::fs::read_to_string(path).ok()?;
        if raw.trim().is_empty() {
            None
        } else {
            Some(raw)
        }
    }

    pub fn exists_non_empty(path: &Path) -> bool {
        Self::load(path).is_some()
    }

    pub fn save(path: &Path, content: &str) {
        if let Err(error) = write_profile_file(path, content) {
            tracing::warn!(%error, "Unable to save skill");
        }
    }

    pub fn delete(path: &Path) -> bool {
        if path.exists() {
            std::fs::remove_file(path).is_ok()
        } else {
            false
        }
    }

    pub fn append_lesson(
        path: &Path,
        origin: &str,
        title: &str,
        rationale: &str,
        rule_markdown: &str,
    ) -> String {
        let base = Self::load(path).unwrap_or_else(|| {
            format!(
                "# Site Skill — {}\n\nSite-specific DOM notes, state schemas, tool usage tips, and workflows for `{}`.\n",
                origin.trim(),
                origin.trim()
            )
        });
        let mut next = base.trim_end().to_string();
        next.push_str(&format!(
            "\n\n## {}\n_{}_\n\n{}\n",
            title.trim(),
            rationale.trim(),
            rule_markdown.trim()
        ));
        Self::save(path, &next);
        next
    }

    pub fn list_for_profile(profile_name: &str) -> Vec<SiteSkillSummary> {
        let dir = site_skills_dir_for_profile(profile_name);
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Ok(raw) = std::fs::read_to_string(&path) else {
                continue;
            };
            if raw.trim().is_empty() {
                continue;
            }
            let origin = raw
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("# Site Skill — "))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    path.file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("site")
                        .to_string()
                });
            out.push(SiteSkillSummary {
                origin,
                path,
                bytes: raw.len(),
            });
        }
        out.sort_by(|a, b| a.origin.cmp(&b.origin));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_writes_replace_whole_files_and_clean_up_failed_replacements() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let file = root.join("profile.json");
        write_profile_file(&file, "long original value").unwrap();
        write_profile_file(&file, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        let blocked = root.join("blocked");
        std::fs::create_dir(&blocked).unwrap();
        assert!(write_profile_file(&blocked, "cannot replace a directory").is_err());
        assert!(blocked.is_dir());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_saved_packs_yield_to_native_tools_unless_explicitly_selected() {
        let scope = "https://example.test";
        let mut store: CustomToolStore = serde_json::from_value(serde_json::json!({
            "packs": [{
                "origin":scope, "mode":"useCustom",
                "createdAt":"2026-01-01T00:00:00Z", "updatedAt":"2026-01-01T00:00:00Z",
                "tools":[{"name":"read_parts","description":"Inspect","inputSchema":{"type":"object"},
                          "annotations":{}, "code":"return {};"}]
            }]
        })).unwrap();
        let saved = store.get(scope).unwrap();
        assert!(saved.use_custom(false));
        assert!(!saved.use_custom(true));
        let tools = saved.tools.clone();
        store.set_mode(scope, SiteToolMode::UseCustom);
        let mut restored: CustomToolStore = serde_json::from_str(&serde_json::to_string(&store).unwrap()).unwrap();
        assert!(restored.get(scope).unwrap().use_custom(true));
        restored.set_mode(scope, SiteToolMode::PreferNative);
        restored.upsert_tools(scope, "agent", tools.clone(), true);
        let archived = restored.get(scope).unwrap();
        assert_eq!(archived.tools, tools);
        assert!(!archived.use_custom(true));
        assert!(!archived.use_custom(false));
    }

    #[test]
    fn custom_tool_store_roundtrip_mode_and_delete() {
        let mut store = CustomToolStore::default();
        let tool = CustomToolSpec {
            name: "get_board_state".into(),
            description: "Read the 4x4 2048 grid".into(),
            input_schema: serde_json::json!({ "type": "object", "properties": {} }),
            annotations: webmcp_protocol::ToolAnnotations {
                read_only_hint: Some(true),
                ..Default::default()
            },
            code: "return { score: 0 };".into(),
        };
        let count = store.upsert_tools("https://play2048.co", "Antigravity", vec![tool], false);
        assert_eq!(count, 1);
        assert_eq!(
            store.get("https://play2048.co").unwrap().mode,
            SiteToolMode::UseCustom
        );

        assert!(store.set_mode("https://play2048.co", SiteToolMode::PreferNative));
        assert_eq!(
            store.get("https://play2048.co").unwrap().mode,
            SiteToolMode::PreferNative
        );

        let json = serde_json::to_string(&store).unwrap();
        let parsed: CustomToolStore = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.packs.len(), 1);
        assert_eq!(parsed.packs[0].tools[0].name, "get_board_state");

        assert!(store.delete("https://play2048.co", Some("get_board_state")));
        assert_eq!(store.get("https://play2048.co").unwrap().mode, SiteToolMode::PreferNative);
        assert!(store.delete("https://play2048.co", None));
        assert!(store.get("https://play2048.co").is_none());
    }

    #[test]
    fn custom_tool_skill_store_seeds_appends_and_resets() {
        let tmp = std::env::temp_dir().join(format!(
            "Ternlet-skill-test-{}.md",
            uuid::Uuid::new_v4().simple()
        ));
        let seeded = CustomToolSkillStore::load_or_seed(&tmp);
        assert!(seeded.contains("Custom WebMCP Tool Authoring Skill"));

        let updated = CustomToolSkillStore::append_lesson(
            &tmp,
            &seeded,
            "2048 Animation Wait",
            "Learned on play2048.co",
            "- Wait 150ms after dispatching arrow keydown before scraping tile positions.",
        );
        assert!(updated.contains("### 2048 Animation Wait"));
        assert!(std::fs::read_to_string(&tmp).unwrap().contains("150ms"));

        let reset = CustomToolSkillStore::reset_to_default(&tmp);
        assert!(!reset.contains("2048 Animation Wait"));
        assert!(reset.contains("Batch & Compound Tools"));
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn site_skill_slug_and_store_roundtrip() {
        assert_eq!(site_skill_slug("https://play2048.co"), "https_play2048.co");
        assert_eq!(
            site_skill_slug("http://127.0.0.1:8080"),
            "http_127.0.0.1_8080"
        );
        assert!(!site_skill_slug("https://evil.test/../../etc").contains(".."));

        let tmp = std::env::temp_dir().join(format!(
            "Ternlet-site-skill-test-{}.md",
            uuid::Uuid::new_v4().simple()
        ));
        assert!(!SiteSkillStore::exists_non_empty(&tmp));
        let content = SiteSkillStore::append_lesson(
            &tmp,
            "https://play2048.co",
            "Corner Strategy & Batch Moves",
            "Learned while playing 2048",
            "- Keep the highest tile in a corner and batch 3–5 moves via `play_moves`.",
        );
        assert!(content.contains("# Site Skill — https://play2048.co"));
        assert!(content.contains("## Corner Strategy & Batch Moves"));
        assert!(SiteSkillStore::exists_non_empty(&tmp));
        assert!(SiteSkillStore::delete(&tmp));
        assert!(!SiteSkillStore::exists_non_empty(&tmp));
    }

    #[test]
    fn history_deletion_retains_entries_until_the_file_is_replaced() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let file = root.join("history.json");
        let blocked = root.join("blocked");
        let mut store = HistoryStore::default();
        let url = "https://example.test/one";
        store.record_visit(url, "One");
        store.record_visit("https://example.test/two", "Two");
        save_json(&file, &store).unwrap();
        std::fs::create_dir(&blocked).unwrap();
        for target in [Some(url), None] {
            assert!(store.delete_and_save(&blocked, target).is_err());
            assert_eq!(store.entries, HistoryStore::load(&file).entries);
            assert_eq!(store.delete_and_save(&file, target).unwrap(), 1);
            assert_eq!(store.entries, HistoryStore::load(&file).entries);
        }
        assert!(store.entries.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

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

        assert!(store.remove("https://docs.rs"));
        assert!(!store.remove("https://docs.rs"));
        assert_eq!(store.entries.len(), 1);
        assert_eq!(store.clear(), 1);
        assert!(store.entries.is_empty());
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

    #[test]
    fn multi_app_origins_isolate_docs_sheets_slides_outlook_and_custom_prefixes() {
        // Google Workspace apps under docs.google.com get distinct automatic scopes
        assert_eq!(
            default_site_scope_from_url("https://docs.google.com/document/d/1abc/edit"),
            "https://docs.google.com/document"
        );
        assert_eq!(
            default_site_scope_from_url("https://docs.google.com/spreadsheets/d/1xyz/edit#gid=0"),
            "https://docs.google.com/spreadsheets"
        );
        assert_eq!(
            default_site_scope_from_url("https://docs.google.com/presentation/d/1pqr/edit"),
            "https://docs.google.com/presentation"
        );
        assert_eq!(
            default_site_scope_from_url("https://docs.google.com/forms/d/1fgh/edit"),
            "https://docs.google.com/forms"
        );
        // Multi-account /u/0/ prefix is handled cleanly
        assert_eq!(
            default_site_scope_from_url("https://docs.google.com/u/0/spreadsheets/d/1xyz/edit"),
            "https://docs.google.com/spreadsheets"
        );
        // Outlook & Atlassian multi-app hosts
        assert_eq!(
            default_site_scope_from_url("https://outlook.office.com/mail/inbox"),
            "https://outlook.office.com/mail"
        );
        assert_eq!(
            default_site_scope_from_url("https://outlook.office.com/calendar/view/week"),
            "https://outlook.office.com/calendar"
        );
        assert_eq!(
            default_site_scope_from_url("https://acme.atlassian.net/wiki/spaces/ENG"),
            "https://acme.atlassian.net/wiki"
        );
        assert_eq!(
            default_site_scope_from_url("https://acme.atlassian.net/jira/your-work"),
            "https://acme.atlassian.net/jira"
        );
        // Single-app origins remain concise origin-only scopes
        assert_eq!(
            default_site_scope_from_url("https://play2048.co/game"),
            "https://play2048.co"
        );
        assert_eq!(
            default_site_scope_from_url("https://github.com/ThomasRohde/ternlet"),
            "https://github.com"
        );

        // Segment-boundary matching prevents /crm from matching /crm-legacy
        assert!(path_matches_prefix("/crm", "/crm"));
        assert!(path_matches_prefix("/crm/deals/42", "/crm"));
        assert!(!path_matches_prefix("/crm-legacy/deals", "/crm"));

        // Separate cached packs under docs.google.com do not collide
        let mut store = CustomToolStore::default();
        let doc_tool = CustomToolSpec {
            name: "compose_document".into(),
            description: "Write into Google Docs".into(),
            input_schema: serde_json::json!({ "type": "object" }),
            annotations: Default::default(),
            code: "return { ok: true };".into(),
        };
        let sheet_tool = CustomToolSpec {
            name: "get_sheet_cells".into(),
            description: "Read Google Sheets cells".into(),
            input_schema: serde_json::json!({ "type": "object" }),
            annotations: Default::default(),
            code: "return { cells: [] };".into(),
        };
        store.upsert_tools(
            "https://docs.google.com/document",
            "Antigravity",
            vec![doc_tool],
            false,
        );
        store.upsert_tools(
            "https://docs.google.com/spreadsheets",
            "Antigravity",
            vec![sheet_tool],
            false,
        );

        let docs_match = store
            .match_url("https://docs.google.com/document/d/999/edit")
            .expect("docs pack should match");
        assert_eq!(docs_match.scope_key(), "https://docs.google.com/document");
        assert_eq!(docs_match.tools[0].name, "compose_document");

        let sheets_match = store
            .match_url("https://docs.google.com/spreadsheets/d/888/edit")
            .expect("sheets pack should match");
        assert_eq!(
            sheets_match.scope_key(),
            "https://docs.google.com/spreadsheets"
        );
        assert_eq!(sheets_match.tools[0].name, "get_sheet_cells");

        assert!(
            store
                .match_url("https://docs.google.com/presentation/d/777/edit")
                .is_none(),
            "slides should not inherit docs or sheets tools"
        );

        // Explicit custom pathPrefix on any enterprise host beats origin-wide fallback
        let generic_tool = CustomToolSpec {
            name: "get_portal_user".into(),
            description: "Generic portal tool".into(),
            input_schema: serde_json::json!({ "type": "object" }),
            annotations: Default::default(),
            code: "return {};".into(),
        };
        let crm_tool = CustomToolSpec {
            name: "list_crm_deals".into(),
            description: "CRM deals tool".into(),
            input_schema: serde_json::json!({ "type": "object" }),
            annotations: Default::default(),
            code: "return [];".into(),
        };
        store.upsert_tools("https://corp.example.com", "Agent", vec![generic_tool], false);
        store.upsert_tools("https://corp.example.com/crm", "Agent", vec![crm_tool], false);

        assert_eq!(
            store
                .match_url("https://corp.example.com/crm/deals/1")
                .unwrap()
                .tools[0]
                .name,
            "list_crm_deals"
        );
        assert_eq!(
            store
                .match_url("https://corp.example.com/crm-legacy/deals/1")
                .unwrap()
                .tools[0]
                .name,
            "get_portal_user"
        );
    }

    #[test]
    fn legacy_unscoped_google_docs_pack_migrates_without_leaking_to_sheets() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "Ternlet-migrate-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);

        let mut store = CustomToolStore::default();
        store.upsert_tools(
            "https://docs.google.com",
            "Antigravity",
            vec![CustomToolSpec {
                name: "get_doc_state".into(),
                description: "Reads active Google Doc title and kix-appview-editor state".into(),
                input_schema: serde_json::json!({ "type": "object" }),
                annotations: Default::default(),
                code: "return document.querySelector('.kix-appview-editor') ? 'ok' : '';".into(),
            }],
            false,
        );

        // Even BEFORE migration, an unscoped docs.google.com pack must never leak onto /spreadsheets
        assert!(
            store
                .match_url("https://docs.google.com/spreadsheets/d/abc/edit")
                .is_none()
        );

        let old_skill = tmp_dir.join(format!("{}.md", site_skill_slug("https://docs.google.com")));
        SiteSkillStore::save(
            &old_skill,
            "# Site Skill — https://docs.google.com\n\nGoogle Docs notes.\n",
        );

        assert!(store.migrate_legacy_multi_app_packs(Some(&tmp_dir)).unwrap());
        assert!(store.get("https://docs.google.com").is_none());
        let migrated = store
            .match_url("https://docs.google.com/document/d/abc/edit")
            .expect("migrated pack should match Google Docs");
        assert_eq!(migrated.scope_key(), "https://docs.google.com/document");
        assert!(
            store
                .match_url("https://docs.google.com/spreadsheets/d/abc/edit")
                .is_none()
        );

        let new_skill = tmp_dir.join(format!(
            "{}.md",
            site_skill_slug("https://docs.google.com/document")
        ));
        assert!(!old_skill.exists());
        let migrated_md = std::fs::read_to_string(&new_skill).unwrap();
        assert!(migrated_md.starts_with("# Site Skill — https://docs.google.com/document"));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn post_approval_scope_validation_handles_origin_multi_app_and_navigation_away() {
        // 1. Standard whole-origin site
        assert!(url_matches_approval_scope(
            "https://play2048.co/game",
            "https://play2048.co",
            "https://play2048.co"
        ));
        assert!(url_matches_approval_scope(
            "https://play2048.co/settings",
            "https://play2048.co",
            "https://play2048.co"
        ));
        assert!(!url_matches_approval_scope(
            "https://evil.example/game",
            "https://evil.example",
            "https://play2048.co"
        ));

        // 2. Auto-scoped multi-app site (Google Sheets) with pathPrefix omitted or explicit "/spreadsheets"
        let sheets_url = "https://docs.google.com/spreadsheets/d/1abc/edit?gid=0#gid=0";
        let auto_scope = default_site_scope_from_url(sheets_url);
        assert_eq!(auto_scope, "https://docs.google.com/spreadsheets");
        assert!(url_matches_approval_scope(
            sheets_url,
            "https://docs.google.com",
            &auto_scope
        ));
        // Hash/query update on the same sheet still passes
        assert!(url_matches_approval_scope(
            "https://docs.google.com/spreadsheets/d/1abc/edit?gid=99#gid=99",
            "https://docs.google.com",
            "https://docs.google.com/spreadsheets"
        ));
        // Multi-account /u/0/spreadsheets URL also matches "/spreadsheets"
        assert!(url_matches_approval_scope(
            "https://docs.google.com/u/0/spreadsheets/d/1abc/edit",
            "https://docs.google.com",
            "https://docs.google.com/spreadsheets"
        ));

        // 3. Explicit pathPrefix: "" whole-origin override on a multi-app origin
        assert!(url_matches_approval_scope(
            sheets_url,
            "https://docs.google.com",
            "https://docs.google.com"
        ));

        // 4. Custom enterprise pathPrefix with segment-boundary enforcement
        assert!(url_matches_approval_scope(
            "https://corp.example.com/crm/deals/42",
            "https://corp.example.com",
            "https://corp.example.com/crm"
        ));
        assert!(!url_matches_approval_scope(
            "https://corp.example.com/crm-legacy/deals/42",
            "https://corp.example.com",
            "https://corp.example.com/crm"
        ));

        // 5. Navigating away (different app path on same origin, or different origin) cancels approval
        assert!(!url_matches_approval_scope(
            "https://docs.google.com/document/d/999/edit",
            "https://docs.google.com",
            "https://docs.google.com/spreadsheets"
        ));
        assert!(!url_matches_approval_scope(
            "https://sheets.other.example/spreadsheets/d/1abc/edit",
            "https://sheets.other.example",
            "https://docs.google.com/spreadsheets"
        ));
    }
}
