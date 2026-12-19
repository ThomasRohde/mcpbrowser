# Parallel Agents

Give each regular tab its own agent. You can run two Codex sessions, mix providers, or use one chat at a time. Opening another tab does not launch a provider. The side panel always shows the conversation for the tab you selected.

## Try it

1. On a train timetable, press **Ctrl+I**, choose an agent and ask it to compare departures.
2. On a museum website, ask another agent to check opening hours. Switch to a third tab and start a draft. The first two agents can continue.
3. Open **Agents** in the toolbar or press **Ctrl+Shift+K**. Use ↑ and ↓ to choose a row, Enter to visit, Tab to move through actions and Esc to dismiss. With the panel closed, the flyout temporarily makes room beside the page where the window permits.
4. Choose **Review** when a request appears. Check the provider, tab, destination and action. Your answer applies to that request. A persistent origin rule is a separate choice. In-page confirmations take you to the page that needs input.
5. Stop one task with its square button. **Stop all agents** asks for confirmation before cancelling embedded work, including queued prompts. Your conversations and drafts stay in place. Completed page actions cannot be undone by stopping an agent.

![Two reviews while browsing a fourth page](../site/parallel-agents/reviews.png)

This native screenshot uses local demonstration websites and a scripted provider.

## Reading the overview

The toolbar number counts connecting and working agents. An attention icon signals an outstanding review. The overview lists requests first, followed by active work, the queue and recent conversations. A tab with no agent activity stays out of the list.

| State | What you can do |
| --- | --- |
| Connecting or working | Keep browsing, open the row to watch progress or stop the task. |
| Queued | Wait for capacity or cancel the prompt. Earlier prompts start first. |
| Waiting for approval | Open **Review**. Check any request for a browser action, code, new lesson or provider permission separately. |
| Paused | Check the new site before choosing **Continue** or stopping. |
| Completed | Visit to clear the unread mark. Dismiss the row to hide it without deleting the chat. |
| Failed, cancelled or interrupted | Check the page and the last message before using **Retry**. A missing target or a restart requires a fresh send. A newer draft is protected. |
| Idle | Continue the conversation when ready. An idle connection can close while the tab stays open. |

External MCP requests have their own review action. They do not consume an embedded agent slot. Use the external client to stop its work.

## Limits and notifications

Open **Settings → Parallel Agents** to choose a default provider, one to eight simultaneous agents (default three), and a disconnect interval (default 15 minutes). You can independently enable completion and attention notifications. **Agent Notifications** controls sound and taskbar feedback. Pending decisions stay visible even when notifications are off.

The queue uses arrival order, including returning tasks. A waiting task normally releases its slot. Approving while the queue is full puts the continuation behind existing work. Ternlet holds the response until capacity is available. To bound resource use, up to eight blocked sessions can give up slots at once. Additional blocked sessions keep their slots. Lowering the limit lets running work finish before admitting more tasks. Availability and charges still depend on your providers.

## Page access and approvals

| Access setting | Starting target | Other targets |
| --- | --- | --- |
| Active Tab Only | The regular tab where you sent the message | Regular tabs explicitly attached with the composer’s **+** menu |
| All Tabs (Namespaced) | The same starting tab | Other regular tabs addressed with `tabId` or `tabN__tool` |

An attachment loses its attachment grant when it leaves the authorized scope. All Tabs independently permits explicit targets. Narrowing the policy applies to existing work. Widening takes effect on the next prompt. Review each origin rule carefully. Provider permissions, page permissions and proposed JavaScript are separate requests. An approved site tool can become available to another tab in the same profile. A global lesson affects the entire profile.

Switching tabs only changes what you see. **Page tools**, the trace inspector and public MCP clients follow the selected page. Embedded agents cannot select an unrelated foreground tab. A reload retires requests for the old document. A compatible page in the same site scope can continue. A different origin or incompatible path pauses access. A matching requested navigation is identified in the prompt. A redirect to a different destination requires confirmation for that actual destination. **Continue** authorizes the new destination for this task. Review any subsequent tool request independently. When switching to an unrelated site, start a new conversation if you want to keep earlier text out of view.

InPrivate pages stay out of agent snapshots, attachments, reports and session restore. Chat there is temporary and has no Ternlet browser target. Typed messages still go to the provider. Providers may have separate tools, credentials and network access. The browser’s access setting governs only its own tools. Use trusted providers and keep pairing tokens and bridge arguments private.

## Close, reopen and restart

- Pinning or moving a tab keeps its conversation. Duplicating it opens an independent chat. Two tabs with identical URLs can have different providers, histories and drafts.
- Closing active or queued work asks for confirmation. A closed regular conversation goes to history. **Ctrl+Shift+T** can reopen a recently closed tab with its chat. Reopening a saved chat in another tab requires deliberate selection. It restores messages without transferring a browser authorization.
- Enable **Restore previous tabs on startup** to bring back tabs and conversations together. A task in progress at shutdown is marked interrupted. Ternlet never replays an action or restores a pending approval. A retry without verified original targets loads the prompt for review. A newer draft is left in place.
- An older, unassociated chat goes into history. If a browser session is missing or cannot be restored, its conversations remain available in history. See [profile storage and recovery](storage.md).

## Canvas

A Canvas tab can run a task while you work on another site. Built-in Canvas discovery uses the requesting task’s accessible tabs and its actual WebView2 controller. The activity feed in a connected dashboard observes tasks under the dashboard’s independent grant. Transcripts and pending approvals stay out of that feed.

Opening an editable copy through [Canvas handoff](canvas/handoff.md) preserves the web original. A successful transfer ends any remaining turn on that source. **Continue with agent** offers a fixed draft in the destination tab, preserving any existing text. Check the draft, provider and new document before sending. Connecting data, enabling actions and installing an app still require your decisions.

## Implementation and trust boundaries

| Area | How it works |
| --- | --- |
| `browser/sessions.rs` and `browser/provider.rs` | A map keyed by runtime `TabId` owns inputs, selection, message lists, event receivers, permissions and usage. A connection generation and, for reusable connections, a turn ID gate late events. Token and cost totals reflect only information a provider reports. |
| `browser/scheduler.rs` and `browser/lifecycle.rs` | A FIFO queue admits starts and resumptions. A waiting channel is gated before handing its slot to someone else. The provider receives its answer only after reacquiring capacity and checking the request again. |
| `browser/task.rs` and `mcp-hub/src/turn.rs` | Each prompt captures the starting scope and attachments. A private endpoint publishes a filtered inventory. HTTP uses an unpredictable loopback path. The stdio bridge authenticates before JSON-RPC. In-process providers share the same target checks. Each embedded command carries a turn and document revision. |
| `browser.rs` and `webview-host` | The UI checks the live tab, scope, document, registration and origin policy. The resolved controller executes the operation. Replies match the tab and request ID. A screenshot can temporarily render a background controller off-screen. If capture stalls, open the tab and retry. A page may still require an in-page gesture. |
| `browser/transcript.rs` and `storage/session.rs` | A profile-local random identity links restored tabs to conversations. Save requests are coalesced. Revision checks prevent an older background save from overwriting the final flush. |
| `browser/overview.rs` | Toolbar, tab indicators and accessible actions consume a compact status projection. One timer updates active labels. The panel renders only the selected chat. |
| `browser/tool_versions.rs` and `storage/skills.rs` | Per-name and whole-pack revisions reject conflicting proposals and preserve deletions. Under a file lock, new lessons merge with the current file. A stale manual edit must be reviewed again. |

Direct API and CLI adapters can reuse a provider conversation with a fresh browser binding. ACP adapters that fix their servers at startup use a new connection. A fresh same-site connection can receive up to eight recent user or assistant messages, truncated to 2,500 characters each. Credentials, access grants, internal state and tool actions are excluded from this replay. A site change or an incompatible recipient resets the replay boundary. Cancellation revokes the private channel and outstanding approvals. Browser-side cancellation cannot undo an operation already executed by the site.

See the [isolated verification guide](../tests/parallel/README.md) for the automated and Windows journeys.
