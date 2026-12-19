//! Native boundary for the built-in Canvas. Discovery is intentionally a projection,
//! never a serialization of AppSettings, messages or agent configuration.
mod handoff;
mod library;
mod runtime;
mod surfaces;
use super::{
    AgentKind, AgentTask, BrowserApp, TabExposurePolicy, TabId, TabState, ThemePreset, Uuid,
    storage,
};
use crate::{omnibox::SearchEngine, settings::Preferences};
use mcp_hub::{CanvasEnvironment, ToolDiscovery};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct CanvasHost {
    library: library::Library,
    handoff: Option<handoff::Transfer>,
    pub(super) sidebar: bool,
    companion_created: bool,
    foreground: Option<TabId>,
    showing_sidebar: bool,
    pending: HashMap<TabId, runtime::SiteCall>,
    current: Option<Activity>,
    recent: Vec<Activity>,
}

pub(super) fn slot_url(slot: &str) -> String {
    format!("{}#app={slot}", webview_host::canvas::CANVAS)
}

pub(super) fn address(url: &str) -> String {
    if webview_host::canvas::is_canvas(url) {
        url.replacen(webview_host::canvas::CANVAS, "ternlet://canvas", 1)
    } else {
        url.to_string()
    }
}

// A bounded session journal. Never retain prompts, responses, raw tool names,
// page data, CLI arguments or credentials here.
struct Activity {
    id: Uuid,
    tab: TabId,
    provider: AgentKind,
    status: &'static str,
    steps: usize,
    started: chrono::DateTime<chrono::Local>,
}

impl CanvasHost {
    pub(super) fn start_task(&mut self, tab: Option<TabId>, provider: AgentKind) {
        self.current = tab.map(|tab| Activity {
            id: Uuid::new_v4(),
            tab,
            provider,
            status: "Running",
            steps: 0,
            started: chrono::Local::now(),
        });
    }

    pub(super) fn task_step(&mut self) {
        if let Some(task) = &mut self.current {
            task.steps += 1;
        }
    }

    pub(super) fn end_task(&mut self, status: &'static str) {
        if let Some(mut task) = self.current.take() {
            task.status = status;
            self.recent.insert(0, task);
            self.recent.truncate(30);
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Query {
    topic: Option<String>,
    offset: usize,
    limit: Option<usize>,
    tab_id: Option<u64>,
    preview: Option<Value>,
}

fn page(q: &Query, items: Vec<Value>) -> Value {
    let count = items.len();
    let limit = q.limit.unwrap_or(15).clamp(1, 50);
    let next = q.offset.saturating_add(limit);
    json!({"total":count, "nextOffset":(next < count).then_some(next),
        "items":items.into_iter().skip(q.offset).take(limit).collect::<Vec<_>>()})
}

fn clipped(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(160).collect()
}

fn domain(url: &str) -> String {
    if webview_host::canvas::is_canvas(url) {
        return "Ternlet Canvas".into();
    }
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default()
}

fn safe_title(title: &str, url: &str) -> String {
    if title.is_empty()
        || title == url
        || title.starts_with("https://")
        || title.starts_with("http://")
    {
        domain(url)
    } else {
        clipped(title)
    }
}

fn tab_rows(tabs: &[&TabState], active: TabId) -> Vec<Value> {
    let mut duplicates = HashMap::new();
    for t in tabs {
        *duplicates.entry(t.url.as_str()).or_insert(0usize) += 1;
    }
    tabs.iter().map(|t| json!({
        "id":t.id.0, "title":safe_title(&t.title,&t.url), "domain":domain(&t.url),
        "active":t.id==active, "pinned":t.pinned, "duplicates":duplicates[&t.url.as_str()],
        "tools":t.tools.len(), "status":if t.loading {"Loading"} else if t.pinned {"Pinned"} else {"Open"},
        "copies":if duplicates[&t.url.as_str()]>1 {format!("{} copies",duplicates[&t.url.as_str()])} else {String::new()}
    })).collect()
}

impl BrowserApp {
    fn activity_rows(&self, tabs: &[&TabState]) -> Vec<Value> {
        self.canvas.current.iter().chain(&self.canvas.recent).filter_map(|a|{
            let tab = tabs.iter().find(|t| t.id == a.tab)?;
            let state = match a.status {
                "Running" if self.agent_task.as_ref().is_some_and(|t| t.paused.is_some()) => "Paused",
                "Running" if self.queued_prompt.is_some() => "Connecting",
                "Running" if !self.agent_permissions.is_empty() || self.pending_approvals.iter().any(|p| p.turn.is_some()) => "Needs approval",
                other => other,
            };
            Some(json!({"id":a.id.to_string(),"tabId":a.tab.0,"title":safe_title(&tab.title,&tab.url),
                "domain":domain(&tab.url), "provider":a.provider.short_label(), "status":state,
                "running":a.status=="Running","calls":a.steps,"started":a.started.format("%H:%M").to_string()}))
        }).collect()
    }

    // Neither a matching URL nor a site's tool names confer native access.
    // Only the dedicated controller can be a built-in editor or installed app.
    fn canvas_environment(&self, tab: &TabState) -> Option<CanvasEnvironment> {
        use webview_host::canvas::{CANVAS, RECEIVE, is_canvas, is_published};
        if tab.is_inprivate {
            return None;
        }
        let host = self.webview_host.as_ref();
        if is_canvas(&tab.url) {
            return Some(if tab.url == RECEIVE || tab.loading {
                CanvasEnvironment::Opening
            } else if !host.is_some_and(|h| h.canvas_active(tab.id)) {
                CanvasEnvironment::Restricted
            } else if tab.url.strip_prefix(CANVAS).is_some_and(|s| s.starts_with("#app=")) {
                CanvasEnvironment::Installed
            } else {
                CanvasEnvironment::BuiltIn
            });
        }
        if is_published(&tab.url) {
            let handoff = !tab.loading
                && tab.native_tools.iter().any(|t| t.name == "canvas_request_handoff")
                && host.is_some_and(|h| h.canvas_source(tab.id, &tab.url).is_some());
            return Some(CanvasEnvironment::Published { handoff });
        }
        None
    }

    pub(super) fn discovery_for(&self, tab: &TabState) -> ToolDiscovery {
        ToolDiscovery { canvas: self.canvas_environment(tab), ..tab.discovery() }
    }

    pub(super) fn describe_ternlet(&self, args: Value, embedded: bool) -> Result<Value, String> {
        let q: Query = serde_json::from_value(args).map_err(|_| "Invalid discovery query")?;
        let topic = q.topic.as_deref().unwrap_or("overview");
        if q.preview.is_some() && topic != "settings" {
            return Err("Use preview with topic settings".into());
        }
        let task = if embedded {
            Some(self.agent_task.as_ref().ok_or("Turn ended")?)
        } else {
            None
        };
        let active = task.and_then(AgentTask::id).unwrap_or(self.active_tab_id);
        let policy = task
            .map(AgentTask::policy)
            .unwrap_or(self.settings.tab_exposure_policy);
        let tabs: Vec<_> = self
            .tabs
            .iter()
            .filter(|t| !t.is_inprivate && task.is_none_or(|a| a.allows(t)))
            .filter(|t| q.tab_id.is_none_or(|id| id == t.id.0))
            .collect();
        if q.tab_id.is_some() && tabs.is_empty() {
            return Ok(json!({"status":"unauthorized","reason":"Tab unavailable in this context"}));
        }
        let target = q.tab_id.map(TabId).unwrap_or(active);
        let environment = if matches!(topic, "overview" | "canvas") {
            if target != active && !embedded && policy != TabExposurePolicy::AllTabsNamespaced {
                return Ok(json!({"status":"unauthorized","reason":"Select the tab first"}));
            }
            match tabs.iter().find(|t| t.id == target) {
                Some(tab) => self.canvas_environment(tab),
                None => Some(CanvasEnvironment::Restricted),
            }
        } else {
            None
        };
        let prefs = Preferences::read(&self.settings);
        Ok(match topic {
            "overview" => json!({
                "product":"Ternlet", "version":env!("CARGO_PKG_VERSION"),
                "topics":["settings","workspace","agents","tasks","tools","canvas"],
                "workspace":{"tabs":tabs.len(), "exposure":policy.label(),"private":"unavailable"},
                "canvas":{"status":"supported","open":"ternlet://canvas","environment":environment.map(CanvasEnvironment::describe),
                    "surfaces":["newTab","dashboard","sidebar"]},
                "next":"Use topic canvas to build a live document. Use topic settings with preview for a read-only comparison. Never request credentials."
            }),
            "settings" => json!({
                "current":prefs, "preview":q.preview.as_ref().map(|patch| prefs.preview(patch)).transpose()?,
                "themes":ThemePreset::ALL.map(|t|json!({"id":t,"name":t.label(),"swatch":format!("#{:06x}",t.swatch_hex())})),
                "searchEngines":SearchEngine::ALL,
                "canRestore":prefs.restore(&self.settings).is_ok(),
                "apply":"Only the user can apply or restore reviewed settings in Canvas.",
                "example":{"topic":"settings","preview":{"themePreset":"sage","darkMode":false}}
            }),
            "workspace" => page(&q, tab_rows(&tabs, active)),
            "tasks" => page(&q, self.activity_rows(&tabs)),
            "agents" => {
                let current = self.settings.selected_agent;
                let choices = [
                    AgentKind::Antigravity,
                    AgentKind::GitHubCopilot,
                    AgentKind::ClaudeCode,
                    AgentKind::OpenAiCodex,
                    AgentKind::GeminiCli,
                    AgentKind::DirectApi,
                    AgentKind::CustomAcp,
                ];
                json!({"selected":current,"connected":self.agent_connected_name.is_some(),
                    "providers":choices.map(|p|json!({"id":p, "label":p.display_name(),
                        "status":if p==current && self.agent_connected_name.is_some() {"connected"}
                        else if matches!(p,AgentKind::DirectApi|AgentKind::CustomAcp) {"requires configuration"}
                        else if p.is_installed() {"available"} else {"unavailable"}}))})
            }
            "tools" => {
                let mut tools = Vec::new();
                for tab in tabs {
                    if !embedded
                        && tab.id != active
                        && policy != TabExposurePolicy::AllTabsNamespaced
                    {
                        if q.tab_id.is_some() {
                            return Ok(
                                json!({"status":"unauthorized","reason":"Select the tab first"}),
                            );
                        }
                        continue;
                    }
                    for t in &tab.tools {
                        let blocked = self.settings.denied_origins.contains(&t.origin)
                            || self
                                .settings
                                .denied_origins
                                .contains(&storage::split_scope_key(&t.origin).0);
                        tools.push(json!({"tabId":tab.id.0,"name":clipped(&t.name),"source":t.source,
                            "origin":clipped(&t.origin),"readOnly":t.is_read_only(),
                            "status":if blocked {"disabled"} else if self.settings.approved_origins.contains(&t.origin)
                                || (t.is_read_only() && self.settings.auto_approve_readonly) {"available"} else {"approval required"}}));
                    }
                }
                page(&q, tools)
            }
            "canvas" => json!({
                "environment":environment.map(CanvasEnvironment::describe),
                "first":"Check this tab and canvas_context.environment before building. Browser tools do not enable native bindings. Preserve the web original. Never navigate it away.",
                "open":"For a fresh start use Ctrl+K → Open Canvas in Ternlet. Existing web documents stay in the web library.",
                "transfer":"If handoffAvailable, offer canvas_request_handoff with the current revision, then end this turn. The user opens a new tab. There, rediscover browser_get_page_info with waitForTool canvas_context and read the new id and revision. If unsupported, follow canvas_context guidance.",
                "author":["canvas_context","canvas_guide","canvas_create","canvas_edit","canvas_inspect"],
                "sources":["tabs","favorites","tasks","preferences","tools","website"],
                "actions":["activate","openFavorite","open","pin","surface","refresh","preferences","restore","invoke"],
                "surfaces":["newTab","dashboard","sidebar"],
                "examples":["my-ternlet","mission-control","tab-gardener","browser-designer","site-companion"],
                "start":if environment==Some(CanvasEnvironment::BuiltIn) {
                    json!({"tool":"canvas_create","arguments":{"example":"my-ternlet"}})
                } else {Value::Null},
                "permissions":{"standalone":"disconnected","private":"disabled","grant":"user only, per profile and document",
                    "website":"user chooses a live registration and approves the arguments"},
                "favorites":"Use the favorites tools on ternlet://favorites, or bind favorites for the user. No history or cookies in feeds.",
                "example":"In the built-in editor use canvas_guide with topic connections and canvas_edit (validate then propose). Create only for a new document. Only the user reviews connections, enables actions or installs. Use App options → Edit original for an installed app."
            }),
            _ => return Err("Unknown topic. Start with ternlet_describe({})".into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_public_projection() {
        let mut a = TabState::new(TabId(1), "https://example.test/a?token=hidden".into());
        a.title = a.url.clone();
        let b = TabState::new(TabId(2), a.url.clone());
        let rows = tab_rows(&[&a, &b], a.id);
        assert_eq!(rows[0]["duplicates"], 2);
        assert_eq!(rows[1]["copies"], "2 copies");
        assert_eq!(address(&slot_url("newTab")), "ternlet://canvas#app=newTab");
        assert_eq!(address(&a.url), a.url);
        assert!(!json!(rows).to_string().contains("hidden"));
        let slice = page(
            &Query {
                limit: Some(1),
                ..Default::default()
            },
            rows,
        );
        assert_eq!(slice["nextOffset"], 1);
    }

    #[test]
    fn no_private_or_duplicate_task_records() {
        let mut host = CanvasHost::default();
        host.start_task(None, AgentKind::OpenAiCodex);
        host.end_task("Stopped");
        assert!(host.recent.is_empty());
        host.start_task(Some(TabId(2)), AgentKind::OpenAiCodex);
        host.task_step();
        host.end_task("Completed");
        host.end_task("Stopped");
        assert_eq!(host.recent.len(), 1);
        assert_eq!(host.recent[0].steps, 1);
        assert_eq!(host.recent[0].status, "Completed");
    }

    #[test]
    fn navigation_invalidates_row_targets() {
        let mut tab = TabState::new(TabId(7), "https://example.test/".into());
        let first = tab.binding_epoch;
        tab.reset_tools();
        assert_ne!(first, tab.binding_epoch);
    }

    #[test]
    fn startup_respects_installations_and_excludes_private_tabs() {
        use crate::browser::{NEW_TAB_URL, startup_tabs};
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let path = dir.join("settings.json");
        let mut host = CanvasHost::load(&path);
        let doc = json!({"blocks":[{"id":"a"}],"title":"First"});
        for slot in ["dashboard", "newTab"] {
            host.library.install(slot, "c_work", &doc).unwrap();
        }
        let loaded = CanvasHost::load(&path);
        let (tabs, active) = startup_tabs(Default::default(), "", "", &loaded);
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[active].url, slot_url("newTab"));
        assert!(
            tabs.iter()
                .any(|t| t.pinned && t.url == slot_url("dashboard"))
        );
        let mut private = vec![
            TabState::new(TabId(1), NEW_TAB_URL.into()),
            TabState::new(TabId(2), slot_url("newTab")),
        ];
        private.iter_mut().for_each(|t| t.is_inprivate = true);
        loaded.restore_tabs(&mut private);
        assert!(
            private[..2]
                .iter()
                .all(|t| t.is_new_tab() && t.is_inprivate)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
