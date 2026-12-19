//! Describe what the current tab exposes without treating an empty registry as
//! evidence that a site lacks WebMCP. Page hints never grant access.
use super::{BrowserSnapshot, SharedHubState, TabExposurePolicy, active_tool_alias};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::{Instant, timeout_at};
use webmcp_protocol::ToolDescriptor;

/// Host capabilities for this tab. The editor separately reports per-document
/// permissions and previews, which can change without navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasEnvironment {
    Published { handoff: bool },
    BuiltIn,
    Installed,
    Opening,
    Restricted,
}

impl CanvasEnvironment {
    pub fn describe(self) -> Value {
        let (editor, action) = match self {
            Self::Published { handoff: true } => ("published", "open_in_ternlet_canvas"),
            Self::Published { handoff: false } => ("published", "check_transfer_options"),
            Self::BuiltIn => ("built_in", "check_canvas_context"),
            Self::Installed => ("installed", "edit_original"),
            Self::Opening => ("opening", "wait"),
            Self::Restricted => ("restricted", "use_regular_tab"),
        };
        json!({
            "editor":editor,"host":"ternlet",
            "nativeConnections":matches!(self, Self::BuiltIn | Self::Installed),
            "installationAvailable":self == Self::BuiltIn,
            "handoffAvailable":matches!(self, Self::Published { handoff:true }),
            "recommendedAction":action,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToolDiscovery {
    pub loading: bool,
    pub has_site_tools_control: bool,
    pub native_count: usize,
    pub canvas: Option<CanvasEnvironment>,
}

impl ToolDiscovery {
    /// Fixed host text only, never copy a page-supplied label into the prompt.
    pub fn guidance(self, custom_active: bool) -> Option<&'static str> {
        if self.loading {
            Some(
                "The tab is loading. Call browser_get_page_info with waitForReady true before deciding which tools are available.",
            )
        } else if custom_active && self.native_count > 0 {
            Some(
                "Custom tools are selected instead of the site's registered WebMCP tools. Ask the user to choose Tools → Use native tools, then refresh browser_get_page_info. The saved tools are retained.",
            )
        } else if self.native_count == 0 && self.has_site_tools_control {
            Some(
                "The page has a Site tools control. For site actions, ask the user to enable the required access there in this tab, then refresh browser_get_page_info. Avoid custom tools or storage edits as a workaround. Reloading may end access.",
            )
        } else {
            None
        }
    }
}

#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wait {
    #[serde(default)]
    wait_for_ready: bool,
    wait_for_tool: Option<String>,
    timeout_ms: Option<u64>,
}

pub(super) async fn page_info(shared: &SharedHubState, args: Value) -> Result<String, String> {
    let explicit = args.get("tabId").is_some();
    let wait: Wait = serde_json::from_value(args.clone())
        .map_err(|e| format!("Invalid page info options: {e}"))?;
    let tool = wait.wait_for_tool.as_deref().map(str::trim);
    if tool == Some("") {
        return Err("waitForTool must be a non-empty tool name.".into());
    }
    let deadline =
        Instant::now() + Duration::from_millis(wait.timeout_ms.unwrap_or(5000).clamp(1, 15000));
    let mut target = None;
    loop {
        // Subscribe before reading to avoid losing the final registration. Do
        // not hold the snapshot lock across an await or wait on another tab.
        let changed = shared.snapshot_changed.notified();
        let data = {
            let snap = shared.snapshot.read().expect("snapshot lock poisoned");
            let id = if explicit {
                super::resolve_in_snapshot(&snap, shared.agent.is_some(), &args)?
            } else {
                snap.active_tab
            };
            let namespaced = id == snap.active_tab
                && (shared.agent.is_some()
                    || snap.exposure_policy == TabExposurePolicy::AllTabsNamespaced);
            let targeted;
            let snap = if id != snap.active_tab {
                let tab = snap
                    .all_tab_tools
                    .iter()
                    .find(|t| t.id == id)
                    .ok_or("Target tab no longer available")?;
                targeted = BrowserSnapshot {
                    active_tab: id,
                    active_title: tab.title.clone(),
                    active_url: tab.url.clone(),
                    active_origin: tab.origin.clone(),
                    active_site_scope: tab.site_scope.clone(),
                    active_has_site_skill: tab.has_site_skill,
                    active_tools: tab.tools.clone(),
                    discovery: tab.discovery,
                    exposure_policy: snap.exposure_policy,
                    ..Default::default()
                };
                &targeted
            } else {
                &*snap
            };
            if *target.get_or_insert(id) != id {
                return Err(
                    "The active tab changed while waiting. Check browser_get_page_info again."
                        .into(),
                );
            }
            let exposed = explicit || snap.tabs.iter().any(|t| t.id == snap.active_tab);
            let pending = exposed
                && ((wait.wait_for_ready && snap.discovery.loading)
                    || tool.is_some_and(|name| {
                        !snap.active_tools.iter().any(|t| {
                            active_tool_alias(snap, &t.name, namespaced)
                                .as_deref()
                                .unwrap_or(&t.name)
                                == name
                        })
                    }));
            if !pending || Instant::now() >= deadline {
                Some(describe(snap, exposed, pending, namespaced))
            } else {
                None
            }
        };
        if let Some(data) = data {
            return serde_json::to_string_pretty(&data).map_err(|e| e.to_string());
        }
        let _ = timeout_at(deadline, changed).await;
    }
}

fn describe(snap: &BrowserSnapshot, exposed: bool, timed_out: bool, namespaced: bool) -> Value {
    let (tools, discovery) = if exposed {
        (snap.active_tools.as_slice(), snap.discovery)
    } else {
        (&[][..], ToolDiscovery::default())
    };
    let custom = tools.iter().any(|t| t.source.is_custom());
    let scope = if snap.active_site_scope.is_empty() {
        &snap.active_origin
    } else {
        &snap.active_site_scope
    };
    json!({
        "activeTab": exposed.then_some(snap.active_tab),
        "title": if exposed { &snap.active_title } else { "" },
        "url": if exposed { &snap.active_url } else { "" },
        "origin": if exposed { &snap.active_origin } else { "" },
        "siteScope": if exposed { scope } else { "" },
        "inPrivateActive": !exposed && !snap.tabs.is_empty(),
        "exposurePolicy": snap.exposure_policy,
        "toolMode": if custom { "custom" } else { "native" },
        "hasSiteSkill": exposed && snap.active_has_site_skill,
        "canvas": discovery.canvas.map(CanvasEnvironment::describe),
        "loading": discovery.loading,
        "waitTimedOut": timed_out,
        "hasSiteToolsControl": discovery.has_site_tools_control,
        "nativeToolCount": discovery.native_count,
        "toolHint": discovery.guidance(custom),
        "webmcpTools": tools.iter().map(|t| json!({
            "name": active_tool_alias(snap, &t.name, namespaced).as_deref().unwrap_or(&t.name),
            "description": t.description, "source": t.source,
            "isCustom": t.source.is_custom(), "readOnly": t.is_read_only(),
        })).collect::<Vec<_>>(),
    })
}

/// A common adapter error is to stringify an entire array or object. Report
/// the field before prompting for approval. Never silently parse and execute it.
pub(super) fn check_container_args(tool: &ToolDescriptor, args: &Value) -> Result<(), String> {
    let Some(properties) = tool
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
    else {
        return Ok(());
    };
    for (key, schema) in properties {
        if args.get(key).is_some_and(Value::is_string) {
            let expected = match schema.get("type").and_then(Value::as_str) {
                Some("array") => "an array",
                Some("object") => "an object",
                _ => continue,
            };
            return Err(format!(
                "Tool '{}' is registered. Argument '{key}' requires {expected}, but received a string. Pass the JSON value directly without quotes. The tool did not run.",
                tool.name
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TabSummary, start_mcp_hub};
    use webmcp_protocol::TabId;

    fn page() -> BrowserSnapshot {
        BrowserSnapshot {
            active_url: "https://example.test/workshop".into(),
            tabs: vec![TabSummary {
                id: TabId(1),
                title: "Test".into(),
                url: "https://example.test/workshop".into(),
                origin: "https://example.test".into(),
                tool_count: 0,
                active: true,
            }],
            ..Default::default()
        }
    }

    fn descriptor(source: &str) -> ToolDescriptor {
        serde_json::from_value(json!({
            "name": "inspect", "description": "Inspect", "source": source,
            "inputSchema": {"type":"object","properties":{
                "parts":{"type":"array"}, "filters":{"type":"object"},
                "literal":{"type":"string"}, "either":{"type":["string","array"]}
            }}
        }))
        .unwrap()
    }

    #[test]
    fn distinguishes_opt_in_custom_override_and_registered_tools() {
        let mut snap = page();
        assert_eq!(describe(&snap, true, false, false)["toolHint"], Value::Null);
        snap.discovery.has_site_tools_control = true;
        let info = describe(&snap, true, false, false);
        assert!(info["toolHint"].as_str().unwrap().contains("Site tools"));
        assert_eq!(info["webmcpTools"], json!([]));
        snap.active_tools = vec![descriptor("customCached")];
        snap.discovery.native_count = 38;
        let info = describe(&snap, true, false, false);
        assert_eq!(info["nativeToolCount"], 38);
        assert_eq!(info["toolMode"], "custom");
        assert!(
            info["toolHint"]
                .as_str()
                .unwrap()
                .contains("Use native tools")
        );
        assert_eq!(info["webmcpTools"].as_array().unwrap().len(), 1);
        snap.active_tools = vec![descriptor("imperativeDocument")];
        snap.discovery.native_count = 1;
        let info = describe(&snap, true, false, false);
        assert_eq!(info["toolHint"], Value::Null);
        assert_eq!(info["toolMode"], "native");
    }

    #[test]
    fn canvas_capabilities_follow_the_target_controller() {
        let mut snap = page();
        for (host, native, handoff, install) in [
            (
                CanvasEnvironment::Published { handoff: true },
                false,
                true,
                false,
            ),
            (
                CanvasEnvironment::Published { handoff: false },
                false,
                false,
                false,
            ),
            (CanvasEnvironment::Opening, false, false, false),
            (CanvasEnvironment::BuiltIn, true, false, true),
            (CanvasEnvironment::Installed, true, false, false),
            (CanvasEnvironment::Restricted, false, false, false),
        ] {
            snap.discovery.canvas = Some(host);
            for namespaced in [false, true] {
                let info = describe(&snap, true, false, namespaced);
                assert_eq!(info["canvas"]["nativeConnections"], native);
                assert_eq!(info["canvas"]["handoffAvailable"], handoff);
                assert_eq!(info["canvas"]["installationAvailable"], install);
            }
        }
    }

    #[test]
    fn private_tabs_hide_even_the_discovery_hint() {
        let mut snap = page();
        snap.discovery = ToolDiscovery {
            loading: true,
            has_site_tools_control: true,
            native_count: 38,
            canvas: Some(CanvasEnvironment::BuiltIn),
        };
        snap.active_tools = vec![descriptor("customCached")];
        let info = describe(&snap, false, false, false);
        assert_eq!(info["webmcpTools"], json!([]));
        assert!(info["canvas"].is_null());
        assert_eq!(info["hasSiteToolsControl"], false);
        assert_eq!(info["nativeToolCount"], 0);
        assert_eq!(info["loading"], false);
        assert_eq!(info["toolHint"], Value::Null);
        assert_eq!(info["url"], "");
    }

    #[tokio::test]
    async fn wait_observes_ready_and_live_registrations_without_another_turn() {
        let (hub, _commands) = start_mcp_hub().await.unwrap();
        let mut snap = page();
        snap.discovery.loading = true;
        hub.update_snapshot(snap.clone());
        let ready = hub.execute_tool_direct("browser_get_page_info", json!({"waitForReady":true}));
        let available = hub.execute_tool_direct(
            "browser_get_page_info",
            json!({"waitForReady":true,"waitForTool":"inspect"}),
        );
        tokio::pin!(ready, available);
        tokio::select! {
            biased;
            x = &mut ready => panic!("Still loading {x:?}"),
            x = &mut available => panic!("Missing registration {x:?}"),
            _ = std::future::ready(()) => {}
        }
        snap.discovery.loading = false;
        hub.update_snapshot(snap.clone());
        let info: Value = serde_json::from_str(&ready.await.unwrap()).unwrap();
        assert_eq!(info["waitTimedOut"], false);
        assert_eq!(info["webmcpTools"], json!([]));
        snap.active_tools = vec![descriptor("imperativeDocument")];
        snap.discovery.native_count = 1;
        hub.update_snapshot(snap);
        let info: Value = serde_json::from_str(&available.await.unwrap()).unwrap();
        assert_eq!(info["waitTimedOut"], false);
        assert_eq!(info["webmcpTools"][0]["name"], "inspect");
    }

    #[tokio::test]
    async fn wait_is_bounded_and_never_switches_target_tabs() {
        let (hub, _commands) = start_mcp_hub().await.unwrap();
        let mut snap = page();
        hub.update_snapshot(snap.clone());
        let expired = hub
            .execute_tool_direct(
                "browser_get_page_info",
                json!({"waitForTool":"missing","timeoutMs":5}),
            )
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&expired).unwrap()["waitTimedOut"],
            true
        );
        let pending =
            hub.execute_tool_direct("browser_get_page_info", json!({"waitForTool":"missing"}));
        tokio::pin!(pending);
        tokio::select! {
            biased;
            x = &mut pending => panic!("Missing registration {x:?}"),
            _ = std::future::ready(()) => {}
        }
        snap.active_tab = TabId(2);
        hub.update_snapshot(snap);
        assert!(pending.await.unwrap_err().contains("active tab changed"));
    }

    #[tokio::test]
    async fn quoted_containers_are_not_confused_with_registration_or_run() {
        let (hub, mut commands) = start_mcp_hub().await.unwrap();
        let mut snap = page();
        let tool = descriptor("customCached");
        check_container_args(
            &tool,
            &json!({"parts":[{"id":"ball"}],"filters":{},"literal":"[1]","either":"[]"}),
        )
        .unwrap();
        snap.active_tools = vec![tool];
        hub.update_snapshot(snap);
        for (field, args) in [
            ("parts", json!({"parts":"[{\"id\":\"ball\"}]"})),
            ("filters", json!({"filters":"{}"})),
        ] {
            let error = hub.execute_tool_direct("inspect", args).await.unwrap_err();
            assert!(
                error.contains(field)
                    && error.contains("received a string")
                    && error.contains("is registered")
            );
        }
        let missing = hub
            .execute_tool_direct("absent", json!({}))
            .await
            .unwrap_err();
        assert!(missing.contains("not registered"));
        assert!(commands.try_recv().is_err());
    }
}
