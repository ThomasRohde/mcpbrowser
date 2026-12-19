# Canvas handoff verification

Local Windows run, 19 December 2026. [How to try it](handoff.md#try-it-locally) · [Agent contract](webmcp.md) · [Trust boundary](connections.md#opening-a-web-document)

## What changed on screen

These are captures from WebView2 in Ternlet. The [Observatory sample](../../tests/canvas/observatory.mjs) uses a disposable profile. The website files came from the corresponding local checkout at the normal Pages address. There was no deployment.

| Step | Screenshot |
| --- | --- |
| **1. Before** This is the original v1.16.0 dialog. Its checks suggested access, yet it offered no way to connect. [Full web page](screenshots/handoff/original-v116.png) | [![Original dialog with checkmarks and import instructions](screenshots/handoff/original-review-v116.png)](screenshots/handoff/original-review-v116.png) |
| **2. Web editor** The action appears above the dashboard. [Connections](screenshots/handoff/web-dialog.png) also puts the action first. [Saved web library](screenshots/handoff/saved-library.png) | [![Web dashboard with Open in Ternlet Canvas](screenshots/handoff/web.png)](screenshots/handoff/web.png) |
| **3. Opening** The web tab waits for the save. An [agent invitation](screenshots/handoff/agent-offer.png) requires the same user click. [Recovery after a rejected copy](screenshots/handoff/rejected.png) | [![Opening an editable copy](screenshots/handoff/opening.png)](screenshots/handoff/opening.png) |
| **4. Built-in review** The new document requests reads. The separate option for actions starts unchecked. | [![Requested reads and optional actions with a Connect button](screenshots/handoff/review.png)](screenshots/handoff/review.png) |
| **5. Connected** The new tab shows three pages, three favorites, two actual agent tasks and 31 registered tools. The accepted change to the heading appears only here. | [![Thomas’s Observatory showing the test profile’s data](screenshots/handoff/agent-done.png)](screenshots/handoff/agent-done.png) |

Desktop captures used Windows at 150% scaling with a 1020 × 787 CSS viewport. For the narrow checks we set the WebView2 viewport to 360 × 580. We also tested a long title at 320 × 480 in Chrome. The first refinement moved the action and explanation above permissions, grouped reads and actions and kept the decision buttons visible while scrolling. The final pass bounded long titles and shortened the continuation draft.

| Web review | Built-in review | Optional actions | After approval |
| --- | --- | --- | --- |
| ![Web review in dark appearance](screenshots/handoff/narrow-dialog.png) | ![Built-in review in dark appearance](screenshots/handoff/narrow-review.png) | ![Action opt-in and fixed footer](screenshots/handoff/narrow-actions.png) | ![Read-only access in light appearance](screenshots/handoff/narrow-granted.png) |

The [narrow presentation](screenshots/handoff/narrow-present.png) retains the document’s own colors while showing the action in the surrounding interface.

## Results

| Journey | Verified behavior |
| --- | --- |
| A · Web to built-in | Created and edited an Observatory. The complete portable content matched after save and readback. The document had a fresh ID, one note, a seven-hour calculation, linked rows, embedded artwork, formulas, chart, control, conditional warning and action definitions. Live favorites and tabs appeared only after approval. |
| B · Chat | The native chat used a scripted loopback Direct API provider. Five tool calls on the web tab led to a human invitation. The continuation draft stayed unsent until explicitly submitted. A new task made six calls on the built-in tab, rediscovered tools and validated and proposed an edit. Preview had no live rows. Acceptance changed only the new copy. |
| C · Saved document | Saved in the v1.16.0 executable with that tag's website, closed it and opened the same test profile in the new build. **Open web library** found the document. Its portable content fingerprint matched before restart, on reopening, in the built-in copy and on returning to the original. A separate reload, double click and retry retained native edits, one built-in document and the original's history and snapshot. |
| D · Permissions | Initial denial, read-only grant, separate action opt-in, revocation, changed definitions, restricted website access, app restart and revocation across installed copies passed. A real InPrivate tab on a local development build offered manual export, withheld both native buttons and exposed no active tab to MCP. |
| E · Other browsers | Real ordinary Chrome edited, saved, reloaded and downloaded an editable copy. The previous Windows versions with the updated web assets gave update and export guidance. Generic WebMCP, restricted and unrecognized host responses were also tested with controlled fixtures. |
| F · Recovery | Rejected malformed JSON, unknown versions and fields, a mismatched document, attempted grant and live row injection, invalid actions and replay. Tested a frame, fabricated challenge, history rewrite, source and destination interruptions, storage refusal, lost acknowledgement and 30-second expiry. A retry recovered a single saved copy with no grant. |
| G · Built-in | Opened a clean built-in workspace from web Home, authored and connected a design there. Tested direct discovery, installation, restart, app update and removal, website read and action approval, cancellation, timeout, preferences restore and the standalone export. |

The browser host, library, grant decisions, tool routing and agent task records were real. [Failure injection](../../tests/canvas/handoff-failures.mjs) deliberately interferes with messages or storage **inside the test pages**. The chat responses were deterministic. No personal dashboard, hosted Claude or ChatGPT session, standalone Edge session, production deployment or signed installer was used. External-client behavior beyond the documented tool contract remains host-dependent.

## Repeat the checks

The run passed 214 Rust tests, 49 Canvas unit tests, 8 bridge tests and 110 Chrome tests. Three optional authenticated Claude/Codex tests were ignored. The native journeys below are additional integration checks.

```powershell
cargo test --locked --offline --workspace
npm --prefix tests/canvas test
node --test tests/webmcp/bridge.test.mjs
npm --prefix tests/canvas run browser
```

With the [local build and test dependencies](handoff.md#try-it-locally) available, start `node tests/canvas/server.mjs` in another terminal. Use a fresh profile per independent case. The harness verifies the loopback processes belong to the launched Ternlet and its WebView2 child.

```powershell
$exe = '.\target\release\ternlet.exe'
$cases = 'handoffA','handoffSaved','handoffHome','handoffLooks','handoffRejected',
         'handoffStorage','handoffInterrupted','handoffLost','handoffSource',
         'handoffSpoof','handoffExpiry','trust','designer','broken'
foreach ($case in $cases) {
    .\tests\canvas\living.ps1 -Exe $exe -Phases $case
}
.\tests\canvas\living.ps1 -Exe $exe -Phases install,restart
foreach ($case in 'update','site','siteErrors','locked') {
    .\tests\canvas\living.ps1 -Exe $exe -Phases $case -Interactive
}
.\tests\canvas\native.ps1 -Exe $exe -Journey
```

Run `.\tests\canvas\living.ps1 -Exe $exe -Phases handoffB -Interactive` from the repository root. Choose **Use live browser data** in the disposable window when prompted. The harness handles the two page confirmations and opens the chat draft. Check that the selected tab is built-in and the provider says **fixture**, then send the draft. For `handoffPrivate`, press **Ctrl+Shift+N** in the disposable window when prompted. The installed sidebar and cross-tab visibility checks use `-Interactive` so Windows can lay out and display the active view.

For the upgrade, provide a verified local v1.16.0 executable and the local Git tag. Use `-Phases handoffLegacySave,handoffLegacyResume -PreviousExe $previous` on a single `living.ps1` invocation with the new `-Exe`. Run `handoffOld` with the previous executable to check fallback behavior against the new website.
