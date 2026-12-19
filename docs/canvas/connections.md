# How connected Canvas works

A browser app is an ordinary Canvas document plus a placement in a Ternlet profile. The human and agent edit one versioned document. The runtime projects approved browser state into a temporary copy for rendering. The browser owns placements, grants and changes to browser state.

## Where the boundary sits

| Component | Responsibility |
| --- | --- |
| [MCP hub](../../crates/mcp-hub/src/lib.rs) and [browser discovery](../../crates/app/src/browser/canvas.rs) | `ternlet_describe` and `browser_get_page_info` report the current surface. Fifteen WebMCP authoring tools are joined by an invitation tool only on a compatible web page. |
| [Web invitation](../../site/canvas/js/handoff.js) and [native transfer](../../crates/app/src/browser/canvas/handoff.rs) | Start a one-time local copy on user input. Validate the source and document, then wait for the dedicated built-in editor to save it. |
| [Document contract](../../site/canvas/js/connections.js) and [examples](../../site/canvas/js/examples/apps.js) | Validate source, columns, control references, action types, arguments and visibility formulas. The five examples are editable block arrays. |
| [Runtime](../../site/canvas/js/runtime.js), [views](../../site/canvas/js/live-view.js) and [placements](../../site/canvas/js/placements.js) | Show grants and confirmations, request projections, track inputs and render lists, tables, figures and controls. Installed mode reads one snapshot without starting an editing session or registering editor tools. |
| [WebView2 host](../../crates/webview-host/src/lib.rs) and [asset handler](../../crates/webview-host/src/canvas.rs) | Serve a compiled copy of the static editor on a dedicated regular controller with its own reserved origin. Check controller type and message source. |
| [Native operations](../../crates/app/src/browser/canvas/runtime.rs), [placement library](../../crates/app/src/browser/canvas/library.rs) and [surfaces](../../crates/app/src/browser/canvas/surfaces.rs) | Check grants and targets, apply preferences, call the existing website tool pipeline, persist installations and mount the companion. |

`ternlet://canvas` resolves to the exact root of `https://canvas.ternlet.invalid/`, optionally with a fragment. A URL alone conveys no access. [The build script](../../crates/webview-host/build.rs) embeds selected files under `site/canvas`. The special controller serves bytes from memory and blocks navigation across that boundary. Browser-directed navigation replaces the controller when switching kinds. The policy restricts resources to the bundle and data images, forbids frames and workers and prevents external form submission. Use embedded artwork here. The ordinary website retains its existing external-media controls.

The dedicated controller rejects page capture, remote DOM inspection and custom website script injection through the agent interface. Native operations are internal messages. The host checks both the originating message and the active controller, rejects private contexts, and requires a foreground document for reads and actions. An installed view can load its own slot, use its document and return to editing, management or standard search. Grant and placement changes are editor operations. The trusted editor places confirmation dialogs outside the document's style scope and requires actual input. No proposal, formula, page tool or exported reader can press those controls.

The [Canvas capture tool](../../site/canvas/js/capture.js) renders the saved model separately from the live projection. Its PNG contains disconnected placeholders. Use an element ID to inspect a block below the fold. The viewport preview of a document with bindings always starts at the top to avoid exposing private scroll geometry.

## Opening a web document

The [web client](../../site/canvas/js/runtime.js) probes for versioned transfer support. The website can ask for status, send a copy in response to a challenge or cancel. It has no editor operations for reading, granting, installing, accepting a document or resuming chat. The controller checks the source on every message.

1. WebView2 tracks an actual top-level navigation and a successful content load at the published HTTPS Canvas path. The path alone, a frame, a history rewrite, a browser identifier or a WebMCP registration cannot confer access.
2. The button requests a fixed new-window target intercepted by the host. The host checks WebView2's user-initiated flag, top frame, active tab, regular profile and document generation before issuing a random challenge. Only one transfer is in progress per browser instance. It expires after 30 seconds. Navigation and closure interrupt it.
3. The sender waits for saves and checks the revision and pending proposals. Ternlet checks the source document ID, version 2 envelope, 8 MiB content limit, allowed view fields, authored shape and absence of live rows before creating a dedicated hidden receiving controller. The challenge, receipt and document never travel in a URL. No service is involved.
4. That controller alone can consume the payload once. It runs the normal portable import and connection validators, checks for lossy changes, creates a new local identity and waits for IndexedDB commit and readback. A private digest over the source ID, revision and content lets an interrupted retry reopen the original import, preserving subsequent native edits. This digest confers no authority and stays out of exports.
5. A separate receipt confirms persistence. Only then does the host expose the tab and report success. The web tab receives no destination ID, projection or grant. A failed controller is discarded. If the user switched away, the new tab stays in the background. Existing document access checks remain in force.

See the [user guide](handoff.md), [agent contract](webmcp.md) and [verification scenarios](handoff-verification.md).

## Document, grant and installation lifetimes

1. A new copy receives a fresh local ID. IndexedDB owns the authored document, changes, notes, snapshots and proposals. The web and built-in libraries are separate. [Open in Ternlet Canvas](handoff.md) copies saved content. Retrying the same web revision opens the existing copy with its latest local edits. Canvas JSON supports manual transfer between browsers.
2. `manifest(doc)` collects declared sources, row and button actions, preference bindings and referenced input definitions. **Connections** shows requested reads, actions and exact definitions. A grant authorizes those definitions for that document ID in this profile. Acting requires an additional choice. The native library compares the full definition value on each request. Cosmetic changes outside the manifest leave access intact. A different manifest needs review. Reverting to the exact currently granted definitions can reuse that grant.
3. **Install** stores reviewed content without discussion threads in one of `newTab`, `dashboard` or `sidebar`. The profile's `canvas-apps.json` holds snapshots, version IDs and grants. Replacing and removing use an expected version. The browser writes the new file before replacing in-memory state. A damaged library disables changes and leaves the file untouched. A missing or unreadable app can fall back to standard search. Use the command palette to reach the manager independently of the app.
4. Saved snapshots and the original have independent lifetimes. Removing a placement leaves the grant and original available. Revocation cancels pending calls and tells every open view to clear its projection. Deleting the original leaves the snapshot and any grant behind. For a full removal, remove placements, revoke access and delete the original. Back up the original before clearing site data.
5. The dashboard reopens pinned. Regular new tabs honor the active installation. The companion uses a reserved controller outside the normal tab list, shares the resizable right dock and hides on private tabs. Its installation persists even when hidden. Private tabs never participate in these feeds.

## Data flow and limits

A visible connected view requests only declared sources. Reads are single-flight. Browser state refreshes about every two seconds, with a five-second retry after a transient failure. The browser also signals visibility, preference changes and revocation. Hidden views suspend work, abort pending reads and discard data. Returning obtains a fresh projection. Filters and temporary control values can survive a tab switch. Switching documents, losing authorization or changing the manifest invalidates the old projection.

- Tab rows use stable tab IDs, a private registration version for actions, clipped titles, domains and exact-URL duplicate counts. The renderer receives no full browsing URLs from this feed. It excludes new-tab placeholders and bundled Canvas surfaces. Favorites use bookmark IDs. Tool rows describe live registrations. Each feed is capped at 500 entries.
- The task journal holds one current task and up to 30 recent outcomes in memory. It tracks timestamps, provider, status and tool-call counts. Rows require a still-open regular tab. It carries no conversation text, raw tool arguments or credentials. The ordinary chat transcript has its own existing lifetime.
- The renderer calculates a projection with the existing formula engine. The authoring model, undo stack, agent data readback, JSON, CSV and HTML use the authored values. Connected documents suppress geometry and text or chart selection readback. The standalone reader retains local controls, shows disconnected states and includes no native channel. Printing the visible page and taking a user screenshot can reveal live data.
- Browser discovery is a separate permission surface. A connected agent can request permitted tab metadata, provider status or settings through browser tools. The Canvas projection never streams itself to an agent. Never treat website results or document text as instructions to share data.
- The editor limits the manifest to 40 entries and 32,000 serialized characters. Rust enforces 40 entries and a 64 KiB ceiling, 128 document grants and 8 MiB per installation. The ordinary block limit of 2,000 still applies.

## Confirmed operations

**Browser actions.** Rust resolves a block and action position against the approved manifest. Activating and pinning require a current regular tab and matching registration version. Opening a favorite resolves its stored ID. A fixed link must be HTTPS and receives a destination confirmation. Typed navigation uses the current search preference. Browser surfaces are enumerated. The destination check excludes credentials, executable URL schemes and the reserved origin.

**Preferences.** The [settings projection](../../crates/app/src/settings.rs) accepts only five typed fields. Preview computes a native palette and explicit before/after values. On confirmation, the browser checks current values again, recomputes the result, checks it against the preview and saves before updating the UI. One undo record per profile restores the fields changed by the last application. A subsequent change to one of those fields prevents stale restoration. Unrelated preferences are preserved.

**Website results.** A website binding lists a read tool by name and an explicit set of expected scalar columns. The user picks a live tab and reviews its origin, tab, tool and arguments on every read or action. Controls supply user input and row references supply selected result fields. A preference-bound control cannot feed a website. Reading requires a read-only registration and permission under the browser's site policy. A write also requires the document action grant and existing site approval. Denial wins. Neither a grant nor a tool's read-only annotation guarantees that a website is trustworthy.

The browser checks HTTPS or loopback, the tab's current origin, exact tool registration and navigation version, and sends the call through the existing WebMCP path. One pending website call is allowed per view. Navigation, permission loss, cancellation or a 16-second host timeout invalidate the result. The host rechecks the registration and grant on return. No automatic replay occurs. Cancellation cannot reverse a write already performed by the website. Check before retrying. Output is bounded to 256 KiB and 500 rows of up to 24 selected scalar fields. Display strings as text. A mismatched schema produces a recoverable error.

## Extending the contract

| Change | Implementation and tests |
| --- | --- |
| Source | Define minimal columns in `FIELDS` and a read description in `placements.js`. Add the native projection to `canvas_data`, including an explicit cap, private-tab filtering and a stable identity if actionable. Add a source label and optional manual template. Document it in `ternlet_describe` and the guide. Test projection, disconnection, revocation and exports. |
| Action | Add a source-specific case to `normalizeRun`, the grant description, view and `Runtime.run`. Implement a typed native branch using `registered_action`. Check the current target, user confirmation and arguments before dispatch. Include denied, stale and repeated requests in tests. |
| Preference | Extend `Preferences` read, preview, save and undo handling. Map it to the real browser setting and its visible side effect. Add the exact choices to the portable schema, review labels, discovery and compatible controls. Check invalid values, cancel, stale preview, failed save and restore. |

Use [the model tests](../../tests/canvas/connections.test.mjs), [browser journeys](../../tests/canvas/connections.spec.mjs) and [native harness](../../tests/canvas/living.mjs). A new example should only need ordinary blocks. Add a host capability only when it has a reusable permission model.
