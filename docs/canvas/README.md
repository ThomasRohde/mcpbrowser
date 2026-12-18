# WebMCP Canvas

Make a page with live numbers, a spatial board or a story. A human and a connected agent can take turns on the same document, inspect the same calculation and leave each other specific questions. The page has no account, backend, model or API key. The browser supplies any agent integration.

## Run locally

From the repository root with Node 24 or newer, run `node tests/canvas/server.mjs` and open [Canvas on loopback](http://127.0.0.1:4178/canvas/). The server exposes just the public site. Any static server can serve `site/` without a build or package install. Use HTTPS or loopback. Opening the editor directly as a file will not work.

![Start writing, sketch, import data or choose an illustrated example](screenshots/gallery.png)

## Open a link

Links to examples and saved documents open in **Preview** with the page filling the window and no Canvas toolbar. Open **…** in the bottom-right corner to edit, present, export or browse files. Visiting the app without a fragment resumes the last saved canvas. Blank canvases and recovered drafts go straight to editing. Choosing a canvas from the file menu or an example from the in-app gallery also opens the editor.

![An interactive ferry budget in link preview](screenshots/link-preview.png)

- Try [The island line](http://127.0.0.1:4178/canvas/#example=ferry). Move the fare slider. **Reset inputs** brings back the original inputs. **Export** downloads the current result. The example URL stays shareable and opens with the original inputs for each reader.
- Choose **Edit a copy** to keep an example or a scenario with changed inputs. For a saved document with unchanged inputs, **Edit** opens the original. Press **E** outside a form field for the same action. Use the eye button or the Preview command to return to preview.
- Links with `#doc=` work only in the browser profile that owns the document. Share the example link, an exported HTML file or the editable JSON instead. To skip preview, append `&mode=edit` to a document or example fragment, as in [this editor link](http://127.0.0.1:4178/canvas/#example=ferry&mode=edit).

## Try a handoff

1. Open [The island line](http://127.0.0.1:4178/canvas/#example=ferry) and choose **… → Edit a copy**. The URL changes to the saved document ID.
2. Select a July bar and ask a connected agent **Why does this month earn more than June? Show me the source rows and propose a caption.** The page waits for a tool call. It cannot initiate a chat.
3. Choose **Review** and **Preview**. Try a different fare. Preview inputs are temporary. Accepting commits the proposed operations and resets those trial inputs.
4. Set the fare to €11 on the saved page. Annual profit should rise from €122,110 to €214,000. Select that number and press **C**. Leave a question about higher port fees.
5. Ask a second agent in the same browser and origin to pick up the open note. Use **History** to inspect what changed, revert individual work or save a named snapshot. Branch a snapshot to explore a different strategy.
6. Choose **Export → Interactive HTML** and open the file offline. Keep **Canvas JSON** for further editing. The [actual handoff file](examples/island-line.json) includes a resolved question and live before/after comparison. Try ten and twelve crossings per day.

![Reviewing an agent proposal in the installed MCP Browser WebView2](screenshots/webview-review.png)

The alternate [Night trains artifact](examples/night-trains.json) came from two unfamiliar agent sessions. Use **Canvas → Import JSON**. Check why the minimum jumps from 275 to 305 as you slide the original fare from €80 to €73. This comparison discounts the chosen fare by €10 against a fixed €3,200 profit target.

## Work without an agent

- **Write** starts a paragraph. Double-click text or a table cell. Use Ctrl+B or Ctrl+I for inline emphasis, Ctrl+Enter to save and Escape to discard. Ctrl+S saves an active inline edit. A text draft can recover after a reload in that tab.
- Press **/** to insert after a selection or inside a selected group. Choose **Add a block** at the bottom to append. **Ctrl+K** searches blocks and commands. **?** shows shortcuts. Most Ctrl commands also accept ⌘.
- Click a block, then Shift-click others. Drag by the dotted grip, resize from the lower corner or press Alt+↑/↓ to move one block. **Arrange selection** splits columns, stacks elements or aligns and distributes placed board cards.
- **Ctrl+G** groups siblings. **Ctrl+Shift+G** ungroups. **Ctrl+D** duplicates. Copy and paste a section to reuse its controls, formulas and charts. Internal references follow copied blocks. References outside the selection stay linked where available.
- **Sketch** makes a board on the page. Draw rectangles and finish with Escape or the hint button. Click or drag on empty board space to mark a region, then insert or leave a note. Below 570 CSS pixels of board width the regular reading layout stacks cards. Sketch temporarily zooms out on small displays.
- Press **P** to edit properties and follow connections. Apply commits the form as one change. Selecting elsewhere keeps unfinished forms in this tab. Choose the same selection to return. Save or discard before closing the page.
- Import CSV, TSV or a JSON array from the table button. Double-click a source cell to change it. Use **Chart data** or **Linked view** on a table in Properties. Combine controls, formulas and filtered views using the [calculation guide](calculations.md).
- **F** clears the interface for focused reading. **Present** uses top-level sections marked as presentation frames. Left and right move through frames. With no frames the entire document stays visible. Escape exits. Use the command palette to switch the interface theme independently of the page palette.

![A selected metric with its formula and connections](screenshots/inspector.png)

## Six working examples

The examples use fictional, simulated or synthetic material. All illustrations are embedded SVG images and all behavior lives in ordinary blocks.

| Preview an example | Try it | Evidence |
| --- | --- | --- |
| [The island line](http://127.0.0.1:4178/canvas/#example=ferry) | Price a 72-seat ferry, change demand and examine every month’s capacity cap and costs. | [Budget](screenshots/ferry.png) |
| [A second life](http://127.0.0.1:4178/canvas/#example=repair) | Follow the dependencies of a repair promise. Change the funding stage and compare against budget. | [Capability map](screenshots/repair.png) |
| [Which cover won?](http://127.0.0.1:4178/canvas/#example=signal) | Select individual channels. The apparent winner across 10,000 views loses in each one. Try an equal mix. | [Analysis](screenshots/signal.png) |
| [The vanishing wave](http://127.0.0.1:4178/canvas/#example=waves) | Set equal amplitudes and a 180° phase shift, then change frequency. | [Dark interface](screenshots/waves.png) · [Phone](screenshots/phone.png) |
| [The borrowed road](http://127.0.0.1:4178/canvas/#example=tide) | Present four illustrated scenes across the changing tide. | [Page](screenshots/tide.png) · [Presentation](screenshots/presentation.png) |
| [Ninety seconds to air](http://127.0.0.1:4178/canvas/#example=air) | Cut 21 words from a radio script, audition three endings on a board and hand off the timing check. | [Script](screenshots/air.png) · [Producer notes](screenshots/notes.png) |

## What travels

| Format | Contents |
| --- | --- |
| Canvas JSON | Editable versioned source with data, formulas, embedded images and notes. Import creates a new local copy. |
| Interactive HTML | One file with the runtime, fonts, charts, controls and presentation navigation. Interactions change the open copy in memory. Comments, pending proposals, local history and the editor stay behind. External media still require consent and a network connection. |
| CSV | Select a table first. Exports all rows matching its filter, including computed columns. Formula-like text gets a protective apostrophe. |
| Print or PDF | Current printable layout. Tables show their current page. Use the HTML reader’s overview for a whole story. |

Local persistence is per origin and browser profile. A link to a saved ID only works in the profile that owns it. Clearing site data removes those records. Export backups before moving browsers or clearing storage. Review the data in any file before sharing it, including source rows behind filters.

[Agent reference](webmcp.md) · [Charts, maps and timelines](visuals.md) · [Design and trust](decisions.md) · [Verification and limitations](verification.md)
