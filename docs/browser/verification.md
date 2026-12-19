# Ternlet browsing verification

**Ternlet v1.18.0 · Windows · 19 December 2026**

[Interaction guide](README.md) · [Run the preview and tests](../../tests/chrome/README.md) · [After saving in the original build](images/before-save.png) · [Completed light window](images/finished-light.png) · [Completed dark window](images/more-favorites.png)

## What changed

I reproduced the missing favorite with a disposable profile on `c15ee93`. The star took the collection from 51 to 52 records. The row still showed ten, and a narrow window cut the eighth item in half. Ctrl+D had no binding. The renderer stopped at ten, the old folder menu at 60, and one import path replaced existing folder and bar choices. No migration of existing favorites was necessary.

| Original restored window | Current restored window |
| --- | --- |
| [![Clipped last entry and no overflow](images/before-narrow.png)](images/before-narrow.png) | [![Seven complete entries and the other 43 available](images/more-favorites.png)](images/more-favorites.png) |

These are unedited captures of the Windows app. I inspected the initial designs, a substantial revision and a targeted pass for each surface. The final integrated review used 30 populated pages, two pins and 50 bar entries. It exposed dark transparent favicons that disappeared on icon-only pins. A neutral backing now keeps their outlines visible. I rechecked the same sites in the strip, lists and Favorites page. The light captures showing the article and tab menu predate this dark-only correction.

## Acceptance journeys

All twelve passed in the tested configuration. **Input** means automated Windows pointer or key input in the running browser. **HWND** means Win32 messages sent directly to that test window. **Inspector** means a DevTools observation or action inside a disposable WebView2 instance. Screenshots were visually reviewed. No human usability study was performed.

| # | Journey | Checks and observations |
| --- | --- | --- |
| 1 | Save a favorite | **Input.** Star and Ctrl+D updated immediately, including the overflow notice. After restart the same ID opened in Edit with the count unchanged. |
| 2 | Overflow | **Input.** With the list open, 1366 → 1920 pixels changed 7 visible + 43 remaining to 11 + 39. End reached item 50. With 350 on the bar, End reached the [last of 343 hidden items](images/overflow-end.png). All favorites also reached [a 351st, off-bar entry](images/all-end.png) and found it by domain. |
| 3 | Synchronize | **Input + MCP.** Added a page through Favorites, then approved `update_favorite` via a real stdio client. The [bar and open page](images/favorites-sync.png) showed the same renamed entry and folder. **Inspector.** A generated HTML import left seven records, five on the bar. It skipped a script and preserved the original duplicate. |
| 4 | Organize | **Input + HWND.** Edited fields and bar switch, removed from bar, deleted and undid each change. Dragging preserved two off-bar positions. Default → Work → Default across restarts matched the original seven ordered records exactly. Tested normal, middle, Ctrl and Shift clicks. |
| 5 | Inspect a site | **Input.** [Wikipedia TLS 1.3](images/site-information.png), QUIC, plain HTTP, redirect to loopback, local text, internal pages, Canvas, new tab, loading, expired certificate and DNS failure. Changing tabs dismissed the old card. Expanded and collapsed certificate details with Enter and Space. **Unit.** Mixed content, missing evidence, old document and wrong origin. |
| 6 | Drop into the address | **Input.** [WebView2 link](images/address-drop.png), page selection, tab, favorite, Chrome link and address, and Windows Forms text, URL and file all staged drafts. The file opened only after Enter. Cancel and a rejected script preserved the external test draft. A fresh WebView2 script link left the field, page and collection unchanged. The receiving form got the exact outbound web address. Dragged the identity icon onto both bar and strip, a tab onto the bar and a favorite onto the strip. |
| 7 | Inactive tab menu | **Input.** [Native menu](images/tab-menu.png) opened at the clicked tab. Pin and mute affected that tab and preserved selection. Used Ctrl+Shift+F10 from a page, address and tab search. Generated audio in the local fixture and muted its tab. |
| 8 | Move a live page | **Input + Inspector.** Swapped pins, cancelled a drag, moved an ordinary page across a scrolling edge and used Back/Forward. WebView target, load token, time origin, note and the two history entries stayed the same. After restart all 30 ordered destinations, pins and the active index matched. |
| 9 | Find and close | **Input + HWND.** [Two results among 50](images/find-tabs.png), keyboard selection of the second, domain search and a nine-step shortcut sequence across native pages and WebView2. Nine clicks at one position closed the intended adjacent pages. The [compact finder](images/compact-tabs.png) kept pinned and active indicators. |
| 10 | Recover and protect | **Input.** Middle-click and Ctrl+W, then reopen by shortcut or Recently closed. Cancel was the default before closing 35 to the right. [Close left](images/bulk-close.png) and Close others kept pins. Confirmed and restored a single pin. Closing the last tab left a blank tab. Reopen restored the page at position one. A background beforeunload prompt became visible. Cancel retained the note and Leave closed that page. A tracked download warned on close and finished with all 262,144 expected bytes. |
| 11 | Agent continuity | **HWND + MCP.** Started a Direct API turn with one attached tab. Moved the working page from second to fourth and activated an unrelated page. [Closing the working tab prompted](images/busy-tab.png). Real `browser_get_page_info` and `browser_list_tabs` retained the working page and attachment, excluding the unrelated same-origin page. Return selected the fourth tab. Only the model was simulated locally. |
| 12 | Visual integration | **Input + inspection.** Light and dark, one, three, ten, 30 and 50 tabs, 1200 × 750, 1366 × 768 and 1920 × 1080 clients. Dragged the window 220 × 140 pixels, double-clicked to maximize and restore, and used minimize, restore and maximize. Verified the site button and dropdowns over live page content. |

## Builds and tests

The locally built Windows executable is `target/release/ternlet.exe`. Start it with [try-browser.ps1](../../scripts/try-browser.ps1) to keep sample data separate. The executable alone uses the normal profile. For downloaded builds, compare the installer or standalone executable with the [v1.18.0 release checksums](https://github.com/ThomasRohde/ternlet/releases/download/v1.18.0/SHA256SUMS.txt).

| Check | Result |
| --- | --- |
| `cargo test --workspace --locked --offline` | 236 passed. Three live Claude and Codex integration tests ignored by design. |
| `cargo check --release --locked --offline --bin ternlet` and release build with the same options | Passed. Clippy also completed during development with style warnings. |
| `node --test tests/webmcp/bridge.test.mjs` | 8 passed. |
| Canvas `npm test` and `npm run browser` from `tests/canvas` | 49 Node tests and 110 browser tests passed. |
| Canvas Windows journeys | Native editor, smoke, handoff, interrupted, rejected and changed-source scenarios all passed. Used checkout assets at the expected origin in the test WebView. No publication. |
| [Native regression script](../../tests/chrome/README.md#repeatable-regression-checks) | Six runs with 0, 5, 10, 11, 50 and 350 bar entries, plus a separate working-agent run. All passed, including a real restart for each. |
| Preview | Launched twice with the same profile and local port. `-Check` passed on Windows PowerShell 5.1 and PowerShell 7. |

The full native matrix and six Windows Canvas runs used `df95c52` before the final dark icon change. I reran the workspace suite and release check after the icon fix. On the corrected local build at `beb382e` I repeated the 50-item and agent runs, both launcher checks, the 350-item list and the script-drop check. Developer logs and additional screenshots are local under `reports/chrome/`. The [testing guide](../../tests/chrome/README.md) includes the repeatable checks and a separate Windows Forms drop source and receiver.

## Coverage boundaries

- **Display.** One physical 3840 × 2160 monitor at 150%, maximized client 3840 × 2088. For 100% and 125% I sent [WM_DPICHANGED](https://learn.microsoft.com/en-us/windows/win32/hidpi/wm-dpichanged) to the test window and checked the layout and hit target. WebView2 remained on the 150% display. Physical transitions between monitors, screen reader coverage and frame timing remain untested.
- **Editing and privacy.** Verified first click, caret, drag selection, suggestions, Escape, clipboard shortcuts, keyboard menus and Paste and go. Paste and search reached the provider’s challenge page. A private fixture was absent from regular history, session, recently closed and the MCP tab list. Address undo did not recover its draft. Open private tabs are visible in the window. Explicit saves, downloads and chat messages can persist.
- **Site information.** Permission exceptions are read-only here. Security details depend on the running engine. Mixed-content and missing-evidence cases used supplied events in Rust tests. I did not load a live mixed-content page or override a certificate error.
- **Closing and persistence.** A website must request an unsaved-work prompt and the engine must allow it. The tab close queue handles individual and batch closes. Quitting the whole application bypasses that queue. Download protection starts at WebView2’s download event. A close before that event had no warning. Live moves retain content. Restoring opens a fresh page. With `session.json` temporarily locked, the latest selected tab was persisted after release.
- **Diagnostics.** Some runs logged a busy handoff port with a successful fallback and a missing GPUI test font. Capturing a native menu occasionally logged Windows status `0x00000000`. It did not prevent the menu command and did not recur in a separate check without screen capture.

## Integration

This branch started at `c15ee93`. When Canvas handoff landed on main I rebased this work onto `28dc80a` (1.17.0). I reconciled navigation, popup routing and close handling in `crates/app/src/browser.rs` and `crates/webview-host/src/lib.rs`. The Canvas open gesture runs before ordinary links. An abandoned close leaves handoff intact. The other overlapping paths were the lockfile, README and changelog. There is no diff in Canvas modules or tests. The native handoff check verified a new editable identity with no inherited grants, explicit access, revocation and an unchanged source.

## Design references and future work

The star and editor follow [Firefox bookmark conventions](https://support.mozilla.org/en-US/kb/bookmarks-firefox). Navigation and search draw on [Edge shortcuts](https://support.microsoft.com/en-gb/edge/keyboard-shortcuts-in-microsoft-edge), [Chrome tabs](https://support.google.com/chrome/answer/2391819), [Vivaldi Quick Commands](https://help.vivaldi.com/desktop/shortcuts/quick-commands/) and [Arc for Windows](https://resources.arc.net/hc/en-us/articles/22513842649623-Arc-for-Windows-2023-2026-Release-Notes).

Implementation references include [WebView2 navigation](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/navigation-events), [visible security state](https://chromedevtools.github.io/devtools-protocol/tot/Security/), [permission settings](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2profile4), [page close](https://chromedevtools.github.io/devtools-protocol/tot/Page/#method-close), [OLE drag targets](https://learn.microsoft.com/en-us/windows/win32/api/ole2/nf-ole2-registerdragdrop) and [window clipping](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowrgn).

Possible follow-ups include optional compact folders, vertical tabs and tab groups. Hover cards use text and icons so Ternlet does not capture page contents for previews.

Article visible in some screenshots courtesy of [Wikipedia contributors, Copenhagen](https://en.wikipedia.org/wiki/Copenhagen) ([history](https://en.wikipedia.org/w/index.php?title=Copenhagen&action=history)).
