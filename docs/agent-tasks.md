# Embedded browser tasks

Ternlet runs one embedded agent turn at a time. A turn starts when you send a prompt, even if the provider is still connecting. The working tab is independent of the selected tab. Page tools, the address bar and external MCP clients follow the selected tab. The agent panel shows the working site and links back to it. When a turn ends, the return link keeps only a tab ID and grants no access.

## What the agent can reach

| Setting | Default target | Other targets |
| --- | --- | --- |
| Active Tab Only | The original regular tab | Regular tabs explicitly attached to the prompt |
| All Tabs (Namespaced) | The original regular tab | Regular tabs addressed with an explicit `tabId` or `tabN__tool` |

Attachments are captured at submission. An attachment that leaves its authorized scope loses its attachment grant. All Tabs independently permits explicit targets. Narrowing access during a turn applies immediately. Widening it takes effect on the next prompt. InPrivate tabs never enter the inventory, prompt context or attachment list. A prompt sent from InPrivate has no default browser target. Text you type still goes to the provider.

The setting controls Ternlet's browser tools. Conversation history may contain information returned on earlier turns. A separately configured agent can have its own tools, permissions and network access. Treat provider executables and the local account as trusted. Do not share a live endpoint or bridge argument.

## Request path and security checks

1. `browser/task.rs` captures the tab ID, URL, origin and matching tool or site scope. `BrowserApp::snapshot_for` filters both the tab list and tool registrations. In the embedded snapshot, “active” means the working tab. The visible tab has no special privileges.
2. `mcp-hub/src/turn.rs` gives each turn an independent snapshot, change notifications and a private connection. HTTP uses a random path on loopback. The stdio bridge supplies a random key before JSON-RPC. In-process providers use the same routing checks. The public endpoint and Edge handoff are separate. Embedded callers cannot select the user's visible tab.
3. The hub resolves the target before sending a command to the UI. A turn ID and navigation revision accompany the command and any resulting approval. The UI checks the live tab and authorization at dispatch and approval. A document change on a secondary tab invalidates its old requests independently. Page tool descriptors, origin grants, denies, read-only rules, tool mode and explicit approval for storage changes still apply.
4. WebView2 operations, native tool calls and custom JavaScript use the resolved controller. Replies are matched by tab and request ID. A screenshot temporarily renders a hidden controller outside the window's client area. The controller returns to normal layout on completion, cancellation or timeout. If capture stalls, Ternlet asks you to open the tab and retry. A page may also require a user gesture or in-page confirmation.
5. Saving a tool or site lesson uses the approved [site scope](storage.md). A global skill proposal still requires its own profile-wide approval. The same profile's site data and cookies can be shared across tabs on the same origin.

## Navigation and cleanup

Switching the visible tab does not cancel the turn. Reloading refreshes the inventory and retires requests for the previous document. Compatible same-site navigation keeps the working tab. A different origin or incompatible path scope pauses browser access and clears old approvals. The confirmation names the destination and identifies a matching agent navigation request. A redirect to a different destination requires confirmation for that destination. Confirming does not approve any tool call.

Closing the working tab stops the task. Stop, completion, disconnection and chat changes revoke the connection and release outstanding calls and approvals. Already executed page actions cannot be undone. Retry checks the original tabs and scopes. Saved transcripts omit live bindings, so a retry after restart requires a fresh submission.

Direct API providers use the new connection on each prompt. The CLI runners resume the conversation with a fresh browser endpoint. ACP adapters configure servers at session startup, so the next turn reconnects and includes up to eight recent user or assistant messages from the current conversation, capped at 2,500 characters each. This can add startup time. Tool calls, approval decisions and adapter-internal state are not replayed.

## Verification

Run `cargo test --workspace --locked` and `node --test tests/webmcp/bridge.test.mjs` with temporary profile paths. For native verification launch the Windows binary with a fresh working directory, temporary `LOCALAPPDATA`, `APPDATA` and WebView2 data folder. Use two different local origins with unique page markers.

- Send on A, switch to B before the first tool call and leave B's Page tools open. Check that the read, DOM, links, screenshot and page tool results carry A's marker.
- Approve a custom tool and site lesson from B. Check the files under A's scope and read the lesson back. If A provides native tools, confirm that saving leaves the current mode intact. Repeat on a page without native tools to test custom execution.
- Check that cross-origin navigation waits for confirmation. Stop or close the working tab during a pending approval and check that no write occurs. Confirm that the next prompt defaults to the visible tab.
