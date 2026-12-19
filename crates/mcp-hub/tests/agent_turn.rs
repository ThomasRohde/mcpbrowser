//! Integration tests at the UI queue boundary. A channel carries only tabs
//! granted by the browser. The public endpoint continues to see view selection.
use mcp_hub::{
    BrowserSnapshot, McpCommand, McpHubHandle, TabExposurePolicy, TabSummary, TabToolsSnapshot,
    TurnStamp, start_mcp_hub,
};
use serde_json::{Value, json};
use tokio::{
    sync::mpsc::UnboundedReceiver,
    time::{Duration, timeout},
};
use webmcp_protocol::{TabId, ToolContentBlock, ToolInvocationResult};

#[path = "agent_turn/parallel.rs"]
mod parallel;

fn page(id: u64) -> TabToolsSnapshot {
    let origin = format!("https://site{id}.example");
    TabToolsSnapshot{
        id:TabId(id),title:format!("Page {id}"),url:format!("{origin}/work"),site_scope:format!("{origin}/work"),origin,
        has_site_skill:true,discovery:Default::default(),
        tools:vec![serde_json::from_value(json!({"name":"lookup","description":"Look up","source":"imperativeDocument","inputSchema":{"type":"object"}})).unwrap()],
    }
}

fn snapshot(id: u64, others: &[u64]) -> BrowserSnapshot {
    let a = page(id);
    let all_tab_tools: Vec<_> = std::iter::once(a.clone())
        .chain(others.iter().copied().map(page))
        .collect();
    BrowserSnapshot {
        active_tab: a.id,
        active_url: a.url,
        active_title: a.title,
        active_origin: a.origin,
        active_site_scope: a.site_scope,
        active_tools: a.tools,
        active_has_site_skill: true,
        tabs: all_tab_tools
            .iter()
            .map(|t| TabSummary {
                id: t.id,
                title: t.title.clone(),
                url: t.url.clone(),
                origin: t.origin.clone(),
                tool_count: t.tools.len(),
                active: t.id == a.id,
            })
            .collect(),
        all_tab_tools,
        ..Default::default()
    }
}

async fn call(
    hub: &McpHubHandle,
    rx: &mut UnboundedReceiver<McpCommand>,
    name: &'static str,
    args: Value,
) -> (
    TurnStamp,
    McpCommand,
    tokio::task::JoinHandle<Result<String, String>>,
) {
    let client = hub.clone();
    let result = tokio::spawn(async move { client.execute_tool_direct(name, args).await });
    loop {
        match timeout(Duration::from_secs(3), rx.recv())
            .await
            .expect(name)
            .unwrap()
        {
            McpCommand::Agent { stamp, command } => return (stamp, *command, result),
            McpCommand::PruneAbandonedApprovals => continue,
            _ => panic!("unbound {name}"),
        }
    }
}

#[tokio::test]
async fn switch_between_inspection_save_and_approval_preserves_destinations() {
    let (public, mut rx) = start_mcp_hub().await.unwrap();
    let channel = public.agent_channel().unwrap();
    let hub = channel.hub();
    public.update_snapshot(snapshot(1, &[2]));
    channel.publish(snapshot(1, &[]));
    let (stamp, cmd, read) = call(&hub, &mut rx, "browser_inspect_dom", json!({})).await;
    let McpCommand::RunCdp {
        tab_id,
        response_tx,
        ..
    } = cmd
    else {
        panic!()
    };
    assert_eq!(tab_id, TabId(1));
    public.update_snapshot(snapshot(2, &[1]));
    assert!(channel.accepts(stamp, tab_id));
    response_tx
        .send(Ok(json!({"result":{"value":"DOM 1"}}).to_string()))
        .unwrap();
    assert_eq!(read.await.unwrap().unwrap(), "DOM 1");
    assert!(
        public
            .execute_tool_direct("browser_get_page_info", json!({}))
            .await
            .unwrap()
            .contains("Page 2")
    );
    assert!(
        !hub.execute_tool_direct("browser_list_tabs", json!({}))
            .await
            .unwrap()
            .contains("Page 2")
    );
    for name in [
        "browser_get_page_info",
        "browser_read_page",
        "browser_switch_tab",
        "browser_get_site_skill",
        "browser_navigate",
    ] {
        assert!(
            hub.execute_tool_direct(name, json!({"tabId":2,"url":"https://other.example/"}))
                .await
                .is_err()
        );
    }
    let spec =
        json!({"name":"read_title","description":"Read the title","code":"return document.title;"});
    for (name, args) in [
        ("browser_save_custom_tools", json!({"tools":[spec]})),
        (
            "browser_propose_skill_update",
            json!({"scope":"site","title":"Read","ruleMarkdown":"Use read_title"}),
        ),
        ("browser_get_authoring_skill", json!({})),
        ("browser_get_site_skill", json!({})),
        ("browser_delete_custom_tools", json!({})),
    ] {
        let (stamp, cmd, result) = call(&hub, &mut rx, name, args).await;
        public.update_snapshot(snapshot(3, &[1, 2]));
        channel.publish(snapshot(1, &[]));
        let (id, tx) = match cmd {
            McpCommand::ProposeSkillUpdate {
                tab_id: Some(id),
                response_tx,
                ..
            }
            | McpCommand::GetAuthoringSkill {
                tab_id: Some(id),
                response_tx,
                ..
            }
            | McpCommand::GetSiteSkill {
                tab_id: id,
                response_tx,
                ..
            }
            | McpCommand::DeleteCustomTools {
                tab_id: id,
                response_tx,
                ..
            }
            | McpCommand::SaveCustomTools {
                tab_id: id,
                response_tx,
                ..
            } => (id, response_tx),
            _ => panic!("unexpected {name}"),
        };
        assert_eq!(id, TabId(1));
        assert!(channel.accepts(stamp, id));
        tx.send(Ok("site 1".into())).unwrap();
        assert_eq!(result.await.unwrap().unwrap(), "site 1");
    }
}

#[tokio::test]
async fn attachments_and_all_tabs_allow_explicit_targets_without_switching() {
    let (public, mut rx) = start_mcp_hub().await.unwrap();
    for policy in [
        TabExposurePolicy::ActiveTabOnly,
        TabExposurePolicy::AllTabsNamespaced,
    ] {
        let channel = public.agent_channel().unwrap();
        let hub = channel.hub();
        let mut snap = snapshot(1, &[2]);
        snap.exposure_policy = policy;
        channel.publish(snap);
        let tools = hub.list_effective_tools();
        assert!(tools.iter().any(|t| t.name == "tab2__lookup"));
        assert!(!tools.iter().any(|t| t.name == "browser_switch_tab"));
        assert!(
            hub.execute_tool_direct("tab3__lookup", json!({}))
                .await
                .is_err()
        );
        let info = hub
            .execute_tool_direct("browser_get_page_info", json!({"tabId":2}))
            .await
            .unwrap();
        assert!(info.contains("site2.example/work"));
        let (stamp, cmd, result) =
            call(&hub, &mut rx, "browser_read_page", json!({"tabId":2})).await;
        let McpCommand::RunCdp {
            tab_id,
            response_tx,
            ..
        } = cmd
        else {
            panic!()
        };
        assert_eq!(tab_id, TabId(2));
        response_tx.send(Ok("explicit".into())).unwrap();
        assert_eq!(result.await.unwrap().unwrap(), "explicit");
        channel.invalidate_tab(TabId(2));
        assert!(!channel.accepts(stamp, TabId(2)));
        assert!(channel.accepts(stamp, TabId(1)));
        assert!(
            !hub.list_effective_tools()
                .iter()
                .any(|t| t.name == "tab2__lookup")
        );
        let mut fresh = snapshot(1, &[2]);
        fresh.exposure_policy = policy;
        channel.publish(fresh);
        for (name, expected) in [("lookup", 1), ("tab2__lookup", 2)] {
            let (_, cmd, result) = call(&hub, &mut rx, name, json!({})).await;
            let McpCommand::InvokePageTool {
                tab_id,
                tool_name,
                call_id,
                response_tx,
                ..
            } = cmd
            else {
                panic!()
            };
            assert_eq!(tab_id, TabId(expected));
            response_tx
                .send(Ok(ToolInvocationResult {
                    call_id,
                    tool_name,
                    ok: true,
                    content: vec![ToolContentBlock::Text {
                        text: format!("result {expected}"),
                    }],
                    raw_result: None,
                    error: None,
                    duration_ms: 2,
                }))
                .unwrap();
            assert!(
                result
                    .await
                    .unwrap()
                    .unwrap()
                    .contains(&format!("result {expected}"))
            );
        }
    }
}

#[tokio::test]
async fn navigation_waits_for_confirmation_and_reload_retires_stale_approvals() {
    let (public, mut rx) = start_mcp_hub().await.unwrap();
    let channel = public.agent_channel().unwrap();
    let hub = channel.hub();
    channel.publish(snapshot(1, &[]));
    let (stamp, cmd, nav) = call(
        &hub,
        &mut rx,
        "browser_navigate",
        json!({"url":"https://new.example/"}),
    )
    .await;
    let McpCommand::Navigate {
        tab_id,
        response_tx,
        url,
    } = cmd
    else {
        panic!()
    };
    assert_eq!(tab_id, TabId(1));
    channel.invalidate();
    tokio::task::yield_now().await;
    response_tx.send(Ok(url)).unwrap();
    tokio::task::yield_now().await;
    assert!(!nav.is_finished());
    assert!(!channel.accepts(stamp, tab_id));
    let mut next = snapshot(1, &[]);
    next.active_url = "https://new.example/".into();
    channel.publish(next.clone());
    assert!(nav.await.unwrap().unwrap().contains("new.example"));
    let (stamp, cmd, result) = call(&hub, &mut rx, "browser_delete_custom_tools", json!({})).await;
    let McpCommand::DeleteCustomTools { response_tx, .. } = cmd else {
        panic!()
    };
    channel.invalidate();
    channel.publish(next);
    assert!(!channel.accepts(stamp, tab_id));
    assert!(result.await.unwrap().is_err());
    assert!(response_tx.send(Ok("late".into())).is_err());
}

#[tokio::test]
async fn close_or_stop_revokes_delayed_clients_before_reconnect_on_new_tab() {
    let (public, mut rx) = start_mcp_hub().await.unwrap();
    let channel = public.agent_channel().unwrap();
    let old = channel.hub();
    assert!(
        old.execute_tool_direct("browser_list_tabs", json!({}))
            .await
            .is_err()
    );
    channel.publish(snapshot(1, &[]));
    let (stamp, cmd, pending) = call(&old, &mut rx, "browser_read_page", json!({})).await;
    let McpCommand::RunCdp { response_tx, .. } = cmd else {
        panic!()
    };
    drop(channel);
    let new = public.agent_channel().unwrap();
    new.publish(snapshot(2, &[]));
    assert_ne!(old.endpoint_url(), new.hub().endpoint_url());
    assert!(!new.accepts(stamp, TabId(1)));
    assert!(pending.await.unwrap().is_err());
    assert!(response_tx.send(Ok("late".into())).is_err());
    assert!(
        old.execute_tool_direct("browser_get_page_info", json!({}))
            .await
            .is_err()
    );
    assert!(
        !old.list_effective_tools()
            .iter()
            .any(|t| t.name == "lookup")
    );
    let (_, cmd, task) = call(&new.hub(), &mut rx, "browser_read_page", json!({})).await;
    let McpCommand::RunCdp {
        tab_id,
        response_tx,
        ..
    } = cmd
    else {
        panic!()
    };
    assert_eq!(tab_id, TabId(2));
    response_tx.send(Ok("new".into())).unwrap();
    assert_eq!(task.await.unwrap().unwrap(), "new");
}
