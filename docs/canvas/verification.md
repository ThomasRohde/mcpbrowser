# Verifying Ternlet Canvas

See the [local build and acceptance report](living-checklist.md) for connected documents, installation, browser settings and WebMCP website composition. Use the [isolated launcher](living.md) to try the compiled Windows application. The earlier web journeys below remain useful regression tests.

The original verification used a local copy of the [Canvas website](https://thomasrohde.github.io/ternlet/canvas/). The Ternlet rebrand was checked separately against the local site with a fresh WebView2 profile, including the ferry handoff, board review, dispatch and offline export.

## Reproduce the checks

Use Node 24 or newer. From the repository root, start the static site in one terminal.

```sh
node tests/canvas/server.mjs
```

Open [the studio](http://127.0.0.1:4178/canvas/) in a fresh browser profile. In a second terminal run the following. Dependencies belong only to the test harness.

```sh
cd tests/canvas
npm ci
npm test
npm run browser -- --reporter=list
node examples.mjs
node screens.mjs
```

On Windows the browser suite uses installed Chrome by default. To repeat in Edge set `$env:CHANNEL = 'msedge'` in PowerShell, then run the same browser command. On Linux use `npx playwright install --with-deps chromium` before the browser step. Playwright starts its own site on port 4189. The example and screenshot scripts use port 4178. They write to ignored `output/examples` and `output/screens`. The [Canvas workflow](../../.github/workflows/canvas.yml) runs the model and browser suites on pull requests affecting the application or its tests.

## Results on Windows

| Check | Observed result |
| --- | --- |
| Node 25.9.0 | 40 passed. Expressions, transactions, migrations, limits, reference remapping, the gallery, agent handoffs and public examples. |
| Chrome | 90 Playwright tests passed. Welcome page, presentation links, direct editing, rendering, storage, the page tool contract, responsive layouts and offline files. |
| Edge | The same 90 tests passed. |
| Desktop browser and WebView2 (original verification) | 14 tools discovered through the actual stdio bridge. Rebuilt all six examples from blank documents and completed the handoff below. |
| ChatGPT in-app browser | Native discovery and invocation of page tools, round trip between UI and agent, proposal, selective revert, reopen, export and a separate chart selection test. |
| Downloaded artifacts | All six gallery files, two agent handoffs, Harbour Roast and Northstar Robotics opened offline via `file:`. All block counts matched the editable files, with no error blocks. The two handoffs responded to input changes. |

The [startup tests](../../tests/canvas/startup.spec.mjs) exercise the Pages root and the exact path used for fresh desktop starts. They save a private report, revisit both entry points, check that the report stays closed and reopen it deliberately. They also cover the live fare slider, independent tabs, Back and Forward, importing JSON, the first agent edit, proposals, snapshots and a forced storage failure. The first-write retry must save one document and one change. The v1.12.0 Windows portable build also passed the local WebView2 journey with a previously saved model.

The browser tests include ordinary UI paths without any agent and a **test-only** registration harness in [contract.mjs](../../tests/canvas/contract.mjs). It captures the public descriptors so tests can interleave calls, UI input, navigation and injected failures. Only the two host checks below establish native WebMCP behavior.

The model test accepts 2,000 elements and rejects the next. The browser test combines 1,000 elements with a 10,000-row table, edits both ends, selectively reverts and reloads. Other checks include malformed data, pre-commit cancellation, an IndexedDB abort between the history and document writes, retry, stale proposals, concurrent tabs, recovering an unsaved paragraph and narrow layouts. A real v1 database fixture exercises upgrade, old undo and redo, snapshots and later formulas. An incompatible record remains downloadable.

## Ternlet with WebView2

With the preview running and dependencies installed, from the repository root on Windows run

```powershell
pwsh -NoProfile -File ./tests/canvas/native.ps1 -Journey
```

Pass **-Exe .\dist\ternlet.exe** to check the locally packaged browser. On an in-place upgrade the executable may still be under the previous installation directory. The Ternlet 1.14.0 integration run used a release build with the same SHA-256 as the local standalone executable.

The [runner](../../tests/canvas/native.ps1) starts a separate profile under the ignored test directory, approves only the preview origin in that profile and verifies the loopback listener’s owner. [The MCP client](../../tests/canvas/native.mjs) discovers and calls tools through the executable’s `--mcp-stdio-bridge`. With `-Journey`, Playwright drives the human actions and takes screenshots through a temporary loopback debugging port belonging to the isolated WebView2 child. Run that test in a trusted local environment. The default run closes that instance at the end. Profiles, screenshots and exports remain under `tests/canvas/output/native-*`.

### Present on open

The browser tests check that links to examples and saved documents start in **Present**, including frame navigation on a phone. They verify that **Esc** and **Exit** return to the same editable document, input changes survive reloading, and blank pages and recovered drafts stay in the editor. The WebView2 journey checks both exit paths and uses WebMCP to verify the document ID and mode.

### Board review

The [Harbour Roast fixture](../../tests/canvas/board.mjs) builds 45 synthetic blocks covering all 18 types. The WebView2 test uses `canvas_scroll` to reveal the end of the document and return to the top without loading the external map. Plain inspection reads €30,446.94 profit. A proposed €2,100 staff increase per site with a reply survives an unrelated edit. Accepting changes profit to €15,746.94. Undo restores the prior figure and keeps the posted reply.

![A pending reply in Ternlet](screenshots/board-review.png)

The [board tests](../../tests/canvas/board.spec.mjs) also check all nine columns at seven grid spans, phone scrolling, formatted and raw cell values, CSV, link parsing, one-based text positions, nine simultaneous calculation faults, atomic multi-error reporting and a delayed IndexedDB write during Escape. [Review tests](../../tests/canvas/review.spec.mjs) cover acceptance and rejection, intervening edits, undo and redo, old records and a competing tab.

### Dispatch dashboard and review recovery

The [dispatch test](../../tests/canvas/ops.spec.mjs) builds [Northstar Robotics](examples/northstar.json) in seven batches. It checks every chart in dry runs, the first 100 points of a longer series, seven invalid operations, a formula failure with `valid:false`, and the empty date range. At 1.2× volume with 2.5% off, selected APAC orders total €98,226.18. Updating the third order moves the largest-order callout to Vale. The exported HTML retains colours, amounts and controls at desktop and phone widths.

The WebView2 journey builds the same 34 blocks and observes the APAC calculation without saving. It selects the lower diagram, creates a background fork and withdraws a proposed delete with the receipt. Browser tests also exercise wrong receipts, retry after withdrawal and live review in another tab. The [move tests](../../tests/canvas/review.test.mjs) cover 36 destination combinations, including later moves, additions and lost neighbors.

The radio-script test recreates a forward-only proposal from the previous release. It changes a different cue, reloads the document and previews a 61-word middle scene with an exact 90-second total. Accepting from the sidebar keeps the new cue. Conflicting edits instead expose the original proposed changes when the inverse is available.

![Preview of a radio-script change with the sidebar Accept button](screenshots/radio-review.png)

### One continuous handoff

1. A client created a blank document and added the 22-block island ferry budget and theme through public operations. A separate edit replaced its headline.
2. In the actual WebView2 page the UI driver double-clicked the brief and entered “What does one extra euro on the fare earn?”
3. The next context returned the selected brief and the latest user change. Validation at €11 forecast €214,000 profit against €122,110 originally.
4. The client proposed a calculated gain beside the original results.
5. The [human-facing preview](screenshots/webview-review.png) showed €91,890 when the fare was raised. Acceptance saved the formula and reset the trial fare to €10.
6. Raising the saved slider to €11 updated the profit and gain. History recorded human approval.
7. Reverting just the earlier headline edit retained the human question, €11 fare and accepted formula.
8. The UI attached a port-fee question to profit. The client switched documents and reopened the original. The note, history and results remained.
9. An unfamiliar agent using tool discovery picked up the open note, added three live metrics and resolved it. At ten crossings a day the €35 surcharge costs €127,750 per year. Profit falls to €86,250.
10. The exported [26-block JSON](examples/island-line.json) retains the resolved reply. In the standalone HTML opened offline, dropping the fare restored zero gain, and increasing crossings from ten to twelve raised the fee impact to €153,300.

The repeatable [scripted version](../../tests/canvas/native-journey.mjs) uses a second client and one extra metric for a 24-block result. It passed again after refinement. To repeat the unscripted handoff, add `-KeepOpen` to `-Journey`. It pauses after step 8. Give the next client access to the isolated session, then run `node tests/canvas/native.mjs complete` after the note is answered. Close only the test instance when finished.

To reproduce gallery construction separately, run `native.ps1 -KeepOpen` without `-Journey`, then `node tests/canvas/native.mjs examples`. This creates six blank documents, validates and applies public batches, checks the exported block and thread counts and writes the JSON into the isolated run directory. Close the test instance afterwards. Do not run two native harnesses concurrently because they share the connection descriptor.

### Fresh agent sessions

Two unfamiliar sessions also authored [Night trains](examples/night-trains.json) through the bridge using only discovery and public calls. The first built ten blocks with three inputs, revenue, costs, profit and a fare comparison. It left a snapshot and a question. The second reopened the model and added five blocks to explain how many riders preserve a €3,200 profit after a €10 cut. At €70 that takes 275 riders, leaving 25 berths. A €64 fare fills the train and €63 would require 305 riders.

The first sessions had trouble getting formulas alongside type schemas, testing a change without committing it and distinguishing note replies from resolution. The revised guide, `observe` results and per-field thread diffs address those cases. A third fresh session completed the ferry handoff above. Starting an external bridge process for each call added latency. A persistent MCP client can reuse its connection.

## ChatGPT built-in browser

The available browser identified itself as **ChatGPT in-app browser** (`iab`). The latest feedback build exposed **14 tools** with host-specific suffixes on a separate local origin. A three-block test displayed €48,262.50 in the table. A dry run changed the leading product from Kite to Vale and returned the chart values 92000 and 70000. Division by zero returned `valid:false`. In Present, selection required an explicit `openEditor:true`. A withdrawal left the revision and both selected IDs intact. A second proposal survived an independent paragraph edit and was accepted from the sidebar, retaining the new paragraph.

An earlier pass checked the ferry. The ferry example opened in Present. Plain inspection read 122110. Scrolling to `plan` brought the route budget into the screenshot and `y:0` returned to the top with the same revision. A dry run reported one syntax error at position 18. After Escape, a real edit folded the budget and displayed a downward arrow against a €150,000 target.

The earlier handoff test used fetched tool handles and normal browser controls. There was no registration shim in this lane.

- Built a print-run model from a blank document, changed the heading, edited the brief directly and retrieved the selection and attribution. Proposed a break-even explanation. The preview showed 65 copies covering setup and €250 surplus at 100 copies.
- Accepted, changed copies to 110 with the keyboard and observed €780 cost and €320 surplus. Reverting the earlier heading preserved the human brief, new quantity and accepted explanation. Reopening returned seven blocks and the same surplus. HTML export returned a populated file.
- After refinement, selected **Search** on [the cover chart](http://127.0.0.1:4178/canvas/#example=signal) by keyboard. Context reported the Ink series, value 6 and original source row 1. Validating 150 opens in place of 90 returned rates of 10% and 7%. The revision remained unchanged. A single guide call returned both requested schemas and formula documentation.

The in-app browser was available to the main session. Fresh agent sessions could not access that same browser, so independent continuation used WebView2. The separate Windows ChatGPT application shell and its chat composer were not automated. No claim is made about other desktop versions or host permission prompts.

## Two rounds of critique

1. **Authoring and integrity.** Independent reviewers exercised manipulation, draft loss, legacy records and inverse operations. Fixes included resizing by pointer delta, keeping repeated board copies apart, fitting sketch mode on phones, retaining pending edits, and guarding dependent fields, reused note targets and destructive history. Added upgrade and forced-abort regressions.
2. **Handoff and visual use.** Independent reviewers exercised repeated text selection, private draft highlights, competing titles, mobile controls and guided reading. Fixes addressed source offsets, hidden draft content, stale title blur, overlapping controls, keyboard focus and the space available for each frame. See the [phone](screenshots/phone.png), [presentation](screenshots/presentation.png) and [producer notes](screenshots/notes.png).

## Remaining boundaries

- Storage and tool access belong to the browser profile and origin. Two tabs can observe commits and reject conflicting writes. There is no network sync, remote presence or background agent. Shared work across profiles needs a portable copy.
- A proposal can survive independent edits. Conflicting fields, ambiguous positions and unavailable old revisions require a fresh proposal. Selective revert can skip conflicts. Diffs show up to 100 changes with excerpts. Inspect or export the full document for a large review. The undo stack retains 200 entries. Saved history consumes browser storage.
- Inline text can recover in the same tab. Unapplied Properties and unsent note drafts live in memory. Apply or discard before leaving. Snapshot, history and proposal records stay in the local database. See [migration and rollback](decisions.md#trust-and-migration) before any deployment.
- A document supports eight levels of nesting, 2,000 elements and 8 MiB of normalized source. See [calculation limits](calculations.md#diagnostics-and-limits). Search uses words and structure. Board placement snaps to a grid. Copies of groups are independent. There is no synchronized component library.
- Standalone changes last for that viewing session. External content needs permission and connectivity. Large exports may exceed a host’s result limit, so use the page’s download controls. Testing used desktop Chromium engines and emulated narrow viewports. Physical touch devices, Firefox, Safari and a full screen-reader audit remain unverified.
