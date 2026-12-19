# Living Canvas delivery and verification

Local branch `codex/living-canvas` from `d33feed`. No public changes.
[Try the build](living.md) · [Walkthrough](walkthrough.md) · [Architecture and permissions](connections.md) · [Agent tools](webmcp.md)

Verified on Windows on 19 December 2026. All five milestones and ten local journeys passed. The external ChatGPT host remains unverified.

## Baseline

The original Chrome gallery, Present, editor and narrow view were captured with
`screens.mjs`. The unmodified WebView2 journey ran against a disposable profile.
The former exit strip and the new Present view are [shown together](walkthrough.md#8-present-on-the-open-web).

## Plan

1. Reclaim the viewport in Present, tighten editor and gallery, keep static CI independent.
2. Expose bounded browser discovery and reversible preferences through the native host.
3. Extend the existing block and formula model with live sources and explicit actions.
   Keep results outside the document, history, agent readback and exports.
4. Bundle a trusted local editor. Install reviewed copies into profile slots for
   new tabs, a dashboard and a resizable companion. Keep a native escape route.
5. Compose five ordinary examples, exercise all paths and ship local evidence.

## Design direction

Instrument Sans for controls and data, Newsreader for reading and editorial titles.
Ink #192335, slate #53647a, frost #f2f5f8, white #ffffff and blue #3158cb
for editor actions. Use the tern's red sparingly on Home. Preserve each document's
paper, illustration and colors in Present, including the surrounding space.

    Home     [tern / files]       Editor    [title / state / tools]
             [create | try]                 [rail | paper | properties]
             [example strip]      Present   [document          ↙]
             [browser designs]              [frames if needed]

Keep the working ferry on Home. Replace the oversized welcome treatment with
a smaller two-line invitation and give the model room. Use an edge control
instead of another floating toolbar over the document. For the connected
examples use typography, useful rows and plots, with different visual rhythms.

## Acceptance

The native harness uses the actual Windows binary and stdio MCP bridge. Playwright takes the user's part for document review, grants and installation inside a disposable WebView2 profile. Windows interaction starts the real chat turn, closes a test tab and exercises the companion's resize, hide, reopen and Edit controls. The scripted local provider supplies model messages. It never writes a document or installation itself.

- [x] 1. Author, install and restart a personal new tab (native, 14 public operations, reviewed grant, relaunched)
- [x] 2. Open, navigate, close and activate live tabs (native, including a dashboard restart)
- [x] 3. Observe a real task and return to its tab (native Direct API, deterministic loopback replies, one browser tool call)
- [x] 4. Preview, cancel, apply dark Sage and DuckDuckGo, restore all prior preferences (native)
- [x] 5. Install, browse, reopen, resize and edit a sidebar (Windows, 452 to about 324 CSS px)
- [x] 6. Discover a website tool, supply parameters and recover from loss (native WebMCP, Harbor Books fixture)
- [x] 7. Deny imports, read-only grant, revoke, edit privileged definitions, verify CDP denial and private exports (native)
- [x] 8. Edit, present and reopen standalone export (existing Chrome suite)
- [x] 9. Verify immersive Present with keyboard, pointer, touch and narrow widths (Chrome at 320, 390, 1366 and 1920 CSS px)
- [x] 10. Author a connected document through agent operations (stdio batches plus six actual agent calls, validation, proposal review, acceptance and installation)

## Results

| Check | Evidence |
| --- | --- |
| Rust workspace | 207 passed. The three ignored tests require configured Claude or Codex agents. Includes exact grant matching, profile separation, corrupt library recovery, startup, private tab exclusion, target expiry and preference restoration. |
| Canvas model | 49 passed. Includes all five public document round trips, projection, formulas, conditional blocks, argument validation, no synthetic actions and executable documentation examples. |
| Chrome | 102 passed. Covers ordinary authoring, an older IndexedDB fixture, recovery, concurrent edits, review, undo, offline HTML, responsive controls and absence of native privileges. Browser contract tests inject a WebMCP interface. Dense layout checks supply test rows to the renderer. |
| WebMCP bridge | 8 Node tests passed. The real local website in WebView2 also registered all 14 Canvas tools. The original ferry, 45-block board, 34-block dispatch, continuation and offline export journey passed. |
| Windows release | Optimized x64 build in `target\release\ternlet.exe`. Verified two local launcher starts using the same profile and loopback port. The installed browser and personal data directories were left alone. |
| Native negative cases | Missing app to standard search, pinned copy versus original, update, re-edit, revoke across views and remove. Locked website, stale confirmation after navigation, markup as text, changed schema, cancel, timeout, no duplicate call and reconnect all passed. In the same profile the ordinary WebView2 editor imported the connected JSON through WebMCP and remained disconnected. |

The local release build is 51,013,120 bytes. SHA-256 for the tested executable is `9108BCE0609F939E0C67406D81A70E69F9011272604ABD57E2BF013FA310A882`. The binary is a local, ignored Cargo artifact. Use the launcher to isolate the profile.

The five designs were inspected after refinement. The final review covered 1366 × 768 and 1920 × 1080, 320 and 390 CSS pixel widths, light and dark surfaces, large titles, a real resizable sidebar, focus, touch targets, hover and reduced motion. Chrome used 1×, 1.25× and 1.5× device scales. Native captures used the machine's 150% display. Only the Chrome checks simulated additional scales. Targeted fixes covered single-page scrolling, narrow controls, a background WebView2 that needed a visibility signal, stale results and clear labeling in proposal preview. Closing a tab preserves the active search until the user clears it.

## Reproduce locally

On Windows, start `node tests/canvas/server.mjs` in another terminal. Use Node 24 or newer, Chrome and the Windows Rust prerequisites. The original run used cached locked Rust dependencies with `--offline`. Install test dependencies once with `npm --prefix tests/canvas ci`.

```powershell
cargo test --locked --workspace
cargo build --locked --release --bin ternlet
node --test tests/webmcp/bridge.test.mjs
npm --prefix tests/canvas test
npm --prefix tests/canvas run browser -- --reporter=list
.\scripts\try-canvas.ps1 -Check
$exe = '.\target\release\ternlet.exe'
.\tests\canvas\native.ps1 -Exe $exe -Journey
.\tests\canvas\living.ps1 -Exe $exe -Interactive -Phases install,restart
foreach ($phase in 'trust','update','broken','designer','site','locked','siteErrors') {
    .\tests\canvas\living.ps1 -Exe $exe -Interactive -Phases $phase
}
```

For the following interactive checks, wait for the corresponding message in the terminal. Use only the temporary Ternlet window with the local `fixture` provider.

| `living.ps1 -Exe $exe -Interactive` arguments | Human step |
| --- | --- |
| `-Phases conversation,restart` | Choose **Build a personal start page** in the Agent panel. The harness detects the finished turn, checks the proposal and exercises review through restart. |
| `-Phases mission` | On Harbor Books choose **Explain this page’s WebMCP tools**. Watch the dashboard find the task and return to the tab. |
| `-Phases garden,dashboard` | When prompted, close only the active **Visit Harbor Books** tab. The harness checks the remaining count and restart. |
| `-Phases site -HoldSeconds 90` | Drag the panel edge, hide and reopen the companion, then choose **Edit**. |

The integration harness uses a temporary loopback debugging port and checks its owner. Run one native journey at a time. Isolated profiles, screenshots and logs are under the ignored `tests/canvas/output` directory. The regular playground launcher does not request a debugging port. The [tracked walkthrough](walkthrough.md) contains the screen captures needed to review this work without retaining test profiles.

## Scope and limitations

- The model replies and bookshop are deterministic loopback fixtures. No hosted model or third-party site was used for authoring or tool composition. A private-tab check triggered the browser's existing default DuckDuckGo navigation. The tab was closed without submitting a query or Canvas data.
- ChatGPT desktop / in-app WebMCP was not verified. Automatic approval review refused to open the loopback editor in that host because it would make local Canvas content available to the connector. Chrome contract checks and Ternlet's own WebView2 results apply only to those environments.
- One installation per placement, one current grant per document and one preference restore point per profile. Activity is bounded to this session and open tabs. The sidebar shares the Agent dock. Website calls always need a live tab and a fresh confirmation. Automatic per-site activation and toolbar popovers are deferred.
- Existing public documents remain on their original origin. Move a copy with JSON and review access again. The built-in editor restricts remote media. Printing a live page includes what the user sees. For sharing, use disconnected HTML or JSON.
- The local workflow filters were reviewed, with no remote CI, release, upload or Pages deployment. A future host check can use a separately authorized test origin.
