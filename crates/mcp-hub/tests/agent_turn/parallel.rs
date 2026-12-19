//! Control the order of provider polls and browser replies. No sleeps or
//! provider credentials are needed to reproduce an overlapping approval.
use super::*;
use std::sync::Arc;
use tokio::sync::Barrier;

async fn assert_pending(future: &mut (impl Future + Unpin)) {
    tokio::select! {
        biased;
        _ = future => panic!("a parked or blocked provider received a result"),
        _ = std::future::ready(()) => {}
    }
}

fn save(marker: &str) -> Value {
    json!({"tools": [{
        "name":"reading", "description":marker, "code":"return document.title;"
    }]})
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_providers_author_tools_while_a_third_tab_is_visible() {
    let (public, mut rx) = start_mcp_hub().await.unwrap();
    public.update_snapshot(snapshot(3, &[1, 2]));
    let a = public.agent_channel().unwrap();
    let b = public.agent_channel().unwrap();
    a.publish(snapshot(1, &[]));
    b.publish(snapshot(2, &[]));
    let start = Arc::new(Barrier::new(3));
    let author = |hub: McpHubHandle, marker: &'static str| {
        let start = start.clone();
        tokio::spawn(async move {
            start.wait().await;
            hub.execute_tool_direct("browser_save_custom_tools", save(marker))
                .await
        })
    };
    let first = author(a.hub(), "first");
    let second = author(b.hub(), "second");
    start.wait().await;

    // Both must reach the UI before it answers either one.
    let mut replies = [None, None];
    for _ in 0..2 {
        let Some(McpCommand::Agent { stamp, command }) =
            timeout(Duration::from_secs(3), rx.recv()).await.unwrap()
        else {
            panic!("expected an embedded request");
        };
        let McpCommand::SaveCustomTools {
            tab_id,
            tools,
            response_tx,
            ..
        } = *command
        else {
            panic!("expected a tool proposal");
        };
        let i = if a.owns(stamp) { 0 } else { 1 };
        assert_eq!(tab_id, TabId(i as u64 + 1));
        assert_eq!(tools[0].description, ["first", "second"][i]);
        assert!([&a, &b][i].accepts(stamp, tab_id));
        assert!(![&b, &a][i].owns(stamp));
        assert!(replies[i].replace(response_tx).is_none());
    }
    a.set_parked(true);
    b.set_parked(true);
    replies[1]
        .take()
        .unwrap()
        .send(Ok("saved B".into()))
        .unwrap();
    b.set_parked(false);
    assert_eq!(second.await.unwrap().unwrap(), "saved B");
    assert!(!first.is_finished());
    let visible = public
        .execute_tool_direct("browser_get_page_info", json!({}))
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&visible).unwrap()["activeTab"],
        3
    );
    assert!(
        b.hub()
            .execute_tool_direct("browser_read_page", json!({"tabId":1}))
            .await
            .is_err()
    );
    drop(a);
    assert!(first.await.unwrap().is_err());
    assert!(
        replies[0]
            .take()
            .unwrap()
            .send(Ok("late A".into()))
            .is_err()
    );
    let (_, command, read) = call(&b.hub(), &mut rx, "browser_read_page", json!({})).await;
    let McpCommand::RunCdp {
        tab_id,
        response_tx,
        ..
    } = command
    else {
        panic!("expected B's read");
    };
    assert_eq!(tab_id, TabId(2));
    response_tx.send(Ok("B continued".into())).unwrap();
    assert_eq!(read.await.unwrap().unwrap(), "B continued");
}

#[tokio::test]
async fn parking_holds_replies_and_new_calls_without_revoking_approval() {
    let (public, mut rx) = start_mcp_hub().await.unwrap();
    let channel = public.agent_channel().unwrap();
    channel.publish(snapshot(1, &[]));
    let hub = channel.hub();
    let mut proposal = Box::pin(hub.execute_tool_direct("browser_save_custom_tools", save("one")));
    assert_pending(&mut proposal).await;
    let McpCommand::Agent { stamp, command } = rx.try_recv().unwrap() else {
        panic!()
    };
    channel.set_parked(true);
    assert!(channel.is_parked());
    assert!(channel.accepts(stamp, TabId(1)));
    let McpCommand::SaveCustomTools { response_tx, .. } = *command else {
        panic!()
    };
    response_tx.send(Ok("approved".into())).unwrap();
    let mut next = Box::pin(hub.execute_tool_direct("browser_read_page", json!({})));
    let mut list = Box::pin(hub.execute_tool_direct("browser_list_tabs", json!({})));
    channel.publish(snapshot(1, &[]));
    assert_pending(&mut proposal).await;
    assert_pending(&mut next).await;
    assert_pending(&mut list).await;
    assert!(rx.try_recv().is_err());
    channel.set_parked(false);
    assert_eq!(proposal.await.unwrap(), "approved");
    assert!(list.await.unwrap().contains("Page 1"));
    assert_pending(&mut next).await;
    let McpCommand::Agent { command, .. } = rx.try_recv().unwrap() else {
        panic!()
    };
    let McpCommand::RunCdp { response_tx, .. } = *command else {
        panic!()
    };
    response_tx.send(Ok("continued".into())).unwrap();
    assert_eq!(next.await.unwrap(), "continued");
}

#[tokio::test]
async fn parked_approval_expires_but_error_waits_for_capacity() {
    let (public, mut rx) = start_mcp_hub().await.unwrap();
    public.set_approval_timeout(Some(Duration::from_secs(1)));
    let channel = public.agent_channel().unwrap();
    channel.publish(snapshot(1, &[]));
    let (_, command, result) = call(
        &channel.hub(),
        &mut rx,
        "browser_delete_custom_tools",
        json!({}),
    )
    .await;
    let McpCommand::DeleteCustomTools {
        mut response_tx, ..
    } = command
    else {
        panic!()
    };
    channel.set_parked(true);
    timeout(Duration::from_secs(4), response_tx.closed())
        .await
        .unwrap();
    assert!(matches!(
        rx.recv().await,
        Some(McpCommand::PruneAbandonedApprovals)
    ));
    assert!(!result.is_finished());
    channel.set_parked(false);
    let message = result.await.unwrap().unwrap_err();
    assert!(message.contains("Timed out"), "{message}");
}

#[tokio::test]
async fn reloading_an_attachment_retires_only_its_replies_and_pending_requests() {
    let (public, mut rx) = start_mcp_hub().await.unwrap();
    let channel = public.agent_channel().unwrap();
    channel.publish(snapshot(1, &[2]));
    let hub = channel.hub();
    let (stamp_a, a, primary) = call(&hub, &mut rx, "browser_read_page", json!({})).await;
    let (stamp_b, b, attached) =
        call(&hub, &mut rx, "browser_inspect_dom", json!({"tabId":2})).await;
    let McpCommand::RunCdp {
        response_tx: reply_a,
        ..
    } = a
    else {
        panic!()
    };
    let McpCommand::RunCdp {
        response_tx: reply_b,
        ..
    } = b
    else {
        panic!()
    };
    channel.set_parked(true);
    reply_b.send(Ok("old document".into())).unwrap();
    let mut edit = Box::pin(hub.execute_tool_direct("tab2__lookup", json!({})));
    assert_pending(&mut edit).await;
    channel.invalidate_tab(TabId(2));
    channel.publish(snapshot(1, &[2]));
    assert!(channel.owns(stamp_b));
    assert!(!channel.accepts(stamp_b, TabId(2)));
    assert!(channel.accepts(stamp_a, TabId(1)));
    assert_pending(&mut edit).await;
    channel.set_parked(false);
    assert!(edit.await.is_err());
    assert!(attached.await.unwrap().is_err());
    reply_a.send(Ok("still current".into())).unwrap();
    assert_eq!(primary.await.unwrap().unwrap(), "still current");
    while let Ok(command) = rx.try_recv() {
        assert!(matches!(command, McpCommand::PruneAbandonedApprovals));
    }
}

#[tokio::test]
async fn navigation_and_shutdown_each_win_over_parked_operations() {
    let (public, mut rx) = start_mcp_hub().await.unwrap();
    let channel = public.agent_channel().unwrap();
    channel.publish(snapshot(1, &[]));
    let hub = channel.hub();
    channel.set_parked(true);
    let mut old = Box::pin(hub.execute_tool_direct("browser_delete_custom_tools", json!({})));
    assert_pending(&mut old).await;
    channel.invalidate();
    channel.publish(snapshot(1, &[]));
    assert_pending(&mut old).await;
    channel.set_parked(false);
    assert!(old.await.is_err());
    assert!(rx.try_recv().is_err());

    let (stamp, command, nav) = call(
        &hub,
        &mut rx,
        "browser_navigate",
        json!({"url":"https://next.example/"}),
    )
    .await;
    channel.set_parked(true);
    channel.invalidate();
    assert!(channel.owns(stamp));
    assert!(!channel.accepts(stamp, TabId(1)));
    drop(channel);
    assert!(
        timeout(Duration::from_secs(2), nav)
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
    let McpCommand::Navigate { response_tx, .. } = command else {
        panic!()
    };
    assert!(response_tx.is_closed());
}

#[tokio::test]
async fn two_channels_calling_one_attached_canvas_keep_distinct_destinations_and_replies() {
    let (public, mut rx) = start_mcp_hub().await.unwrap();
    let author = public.agent_channel().unwrap();
    let canvas = public.agent_channel().unwrap();
    let unrelated = public.agent_channel().unwrap();
    let mut a = snapshot(1, &[2]);
    let mut c = snapshot(2, &[]);
    let mut registration = c.active_tools[0].clone();
    registration.name = "canvas_context".into();
    a.all_tab_tools[1].tools = vec![registration.clone()];
    c.active_tools = vec![registration];
    c.all_tab_tools[0].tools.clone_from(&c.active_tools);
    // The primary page has a literal tool with the same spelling as an
    // attachment alias. The explicit destination must always win.
    a.active_tools[0].name = "tab2__canvas_context".into();
    a.all_tab_tools[0].tools.clone_from(&a.active_tools);
    author.publish(a);
    canvas.publish(c);
    unrelated.publish(snapshot(3, &[]));
    let tools = author.hub().list_effective_tools();
    assert_eq!(
        tools
            .iter()
            .filter(|t| t.name == "tab2__canvas_context")
            .count(),
        1
    );
    assert!(tools.iter().any(|t| t.name == "tab1__tab2__canvas_context"));
    let info = author
        .hub()
        .execute_tool_direct(
            "browser_get_page_info",
            json!({"waitForTool":"tab1__tab2__canvas_context", "timeoutMs":10}),
        )
        .await
        .unwrap();
    let info: Value = serde_json::from_str(&info).unwrap();
    assert_eq!(info["waitTimedOut"], false);
    assert_eq!(info["webmcpTools"][0]["name"], "tab1__tab2__canvas_context");
    assert!(
        unrelated
            .hub()
            .execute_tool_direct("tab2__canvas_context", json!({}))
            .await
            .is_err()
    );

    let (left, first, left_result) =
        call(&author.hub(), &mut rx, "tab2__canvas_context", json!({})).await;
    let (right, second, right_result) =
        call(&canvas.hub(), &mut rx, "canvas_context", json!({})).await;
    assert_ne!(left, right);
    assert!(author.owns(left) && canvas.owns(right));
    assert_eq!(first.embedded_target(), Some(TabId(2)));
    assert_eq!(second.embedded_target(), Some(TabId(2)));
    let answer = |cmd, marker: &str| {
        let McpCommand::InvokePageTool {
            call_id,
            tool_name,
            response_tx,
            ..
        } = cmd
        else {
            panic!()
        };
        assert_eq!(tool_name, "canvas_context");
        response_tx
            .send(Ok(ToolInvocationResult {
                call_id: call_id.clone(),
                tool_name,
                ok: true,
                content: vec![ToolContentBlock::Text {
                    text: marker.into(),
                }],
                raw_result: None,
                error: None,
                duration_ms: 1,
            }))
            .unwrap();
        call_id
    };
    let second_id = answer(second, "canvas");
    assert_eq!(right_result.await.unwrap().unwrap(), "canvas");
    assert!(!left_result.is_finished());
    let first_id = answer(first, "author");
    assert_ne!(first_id, second_id);
    assert_eq!(left_result.await.unwrap().unwrap(), "author");
}

#[tokio::test]
async fn identical_site_and_tool_names_never_authorize_another_tabs_result() {
    let (public, mut rx) = start_mcp_hub().await.unwrap();
    let a = public.agent_channel().unwrap();
    let b = public.agent_channel().unwrap();
    let first = snapshot(1, &[]);
    let mut second = first.clone();
    second.active_tab = TabId(2);
    second.tabs[0].id = TabId(2);
    second.all_tab_tools[0].id = TabId(2);
    a.publish(first);
    b.publish(second);
    let (_, left, one) = call(&a.hub(), &mut rx, "lookup", json!({})).await;
    let (_, right, two) = call(&b.hub(), &mut rx, "lookup", json!({})).await;
    let split = |command| {
        let McpCommand::InvokePageTool {
            call_id,
            tab_id,
            response_tx,
            ..
        } = command
        else {
            panic!("expected a WebMCP request")
        };
        (tab_id, call_id, response_tx)
    };
    let (tab_a, id_a, reply_a) = split(left);
    let (tab_b, id_b, reply_b) = split(right);
    assert_eq!((tab_a, tab_b), (TabId(1), TabId(2)));
    let result = |call_id| {
        Ok(ToolInvocationResult {
            call_id,
            tool_name: "lookup".into(),
            ok: true,
            content: vec![ToolContentBlock::Text {
                text: "private".into(),
            }],
            raw_result: None,
            error: None,
            duration_ms: 0,
        })
    };
    // Deliberately swap the two responses at the UI boundary.
    reply_a.send(result(id_b)).unwrap();
    reply_b.send(result(id_a)).unwrap();
    for task in [one, two] {
        let error = task.await.unwrap().unwrap_err();
        assert!(error.contains("different tool call") && !error.contains("private"));
    }
}
