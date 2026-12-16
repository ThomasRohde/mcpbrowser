use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use webmcp_protocol::CustomToolSpec;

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

pub fn custom_tools_path_for_profile(profile_name: &str) -> PathBuf {
    profile_dir(profile_name).join("custom-tools.json")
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

/// Controls whether an origin uses its cached custom AI tools or native WebMCP tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SiteToolMode {
    /// Custom AI-synthesized tools are active for this origin.
    #[default]
    UseCustom,
    /// Native WebMCP tools are preferred; custom tools remain archived until re-enabled or deleted.
    PreferNative,
}

/// Cached set of custom AI-synthesized WebMCP tools bound to a single origin (`scheme://host[:port]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteCustomToolPack {
    pub origin: String,
    #[serde(default)]
    pub mode: SiteToolMode,
    #[serde(default)]
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub tools: Vec<CustomToolSpec>,
}

/// Persistent per-profile cache of custom AI-synthesized site tools (`custom-tools.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomToolStore {
    #[serde(default)]
    pub packs: Vec<SiteCustomToolPack>,
}

impl CustomToolStore {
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

    pub fn get(&self, origin: &str) -> Option<&SiteCustomToolPack> {
        let target = origin.trim();
        if target.is_empty() {
            return None;
        }
        self.packs
            .iter()
            .find(|p| p.origin.eq_ignore_ascii_case(target))
    }

    pub fn upsert_tools(
        &mut self,
        origin: &str,
        created_by: &str,
        incoming: Vec<CustomToolSpec>,
        replace_all: bool,
    ) -> usize {
        let now = Utc::now();
        let target = origin.trim().to_string();
        if let Some(pack) = self
            .packs
            .iter_mut()
            .find(|p| p.origin.eq_ignore_ascii_case(&target))
        {
            pack.updated_at = now;
            pack.mode = SiteToolMode::UseCustom;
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
                origin: target,
                mode: SiteToolMode::UseCustom,
                created_by: created_by.to_string(),
                created_at: now,
                updated_at: now,
                tools,
            });
            self.packs.sort_by(|a, b| a.origin.cmp(&b.origin));
            count
        }
    }

    pub fn set_mode(&mut self, origin: &str, mode: SiteToolMode) -> bool {
        if let Some(pack) = self
            .packs
            .iter_mut()
            .find(|p| p.origin.eq_ignore_ascii_case(origin.trim()))
        {
            pack.mode = mode;
            pack.updated_at = Utc::now();
            true
        } else {
            false
        }
    }

    /// Delete a single custom tool (when `tool_name` is `Some`) or the entire origin pack (when `None`).
    /// Removes the origin pack automatically if its last tool is deleted. Returns `true` if anything changed.
    pub fn delete(&mut self, origin: &str, tool_name: Option<&str>) -> bool {
        let target = origin.trim();
        let Some(pos) = self
            .packs
            .iter()
            .position(|p| p.origin.eq_ignore_ascii_case(target))
        else {
            return false;
        };
        if let Some(name) = tool_name {
            let before = self.packs[pos].tools.len();
            self.packs[pos].tools.retain(|t| t.name != name);
            let removed = self.packs[pos].tools.len() != before;
            if self.packs[pos].tools.is_empty() {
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

/// Curated default authoring skill seeded into each profile so every embedded AI agent
/// writes resilient, CSP-proof, concise custom WebMCP tools on the first try.
pub const DEFAULT_CUSTOM_TOOLS_SKILL: &str = r#"# mcpbrowser Custom WebMCP Tool Authoring Skill (Global)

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
`mcpbrowser` maintains two complementary skill layers:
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
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, content);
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
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, content);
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
        assert!(store.get("https://play2048.co").is_none());
    }

    #[test]
    fn custom_tool_skill_store_seeds_appends_and_resets() {
        let tmp = std::env::temp_dir().join(format!(
            "mcpbrowser-skill-test-{}.md",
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
            "mcpbrowser-site-skill-test-{}.md",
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
