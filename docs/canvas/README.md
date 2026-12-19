# Ternlet Canvas

Make a page with live numbers, a spatial board or a story. A human and a connected agent can take turns on the same document, inspect the same calculation and leave each other specific questions. The page has no account, backend, model or API key. The browser supplies any agent integration.

## Make Ternlet yours

The built-in editor at `ternlet://canvas` can turn an editable page into a working part of the browser. Ask for a personal start page, follow agent activity in a dashboard, group your tabs, try a browser theme or pair a website with a sidebar. Each example uses the same blocks available to you and your agent.

To connect a dashboard you made on the website, open it in a regular Ternlet tab and choose **Open in Ternlet Canvas**. Choose **Connect** in the new tab when you're ready. Your web original stays in **Your canvases** on the website.

[Open a saved web canvas](handoff.md) · [Get started in Ternlet](living.md) · [Visual walkthrough](walkthrough.md) · [Connections and permissions](connections.md) · [Verification report](living-checklist.md)

## Run locally

From the repository root with Node 24 or newer, run `node tests/canvas/server.mjs` and open [Canvas on loopback](http://127.0.0.1:4178/canvas/). The server exposes just the public site. Any static server can serve `site/` without a build or package install. Use HTTPS or loopback. Opening the editor directly as a file will not work.

## Start on Canvas home

The [Canvas home page](https://thomasrohde.github.io/ternlet/canvas/) opens even when you have saved canvases. Try changing the one-way fare on **The island line**. The passengers and annual profit update immediately. **Open full model** creates a copy with your chosen fare. Trying the slider or visiting the page alone leaves your library unchanged.

Choose **New canvas** to write, sketch or import data. **Import JSON** opens a copy of an exported document. Choose **Your canvases** to continue a saved file. From the editor, use **Canvas → Home** to return here.

Each tile under **Make Ternlet yours** creates a new saved copy. Choose **Customize Home**, uncheck a template such as **Mission Control**, then choose **Save changes** to hide it in this browser. Check it again to restore it. This leaves saved canvases and installed apps intact.

To delete a saved copy, open **Your canvases**, select the trash icon beside its name and confirm **Delete canvas**. This permanently deletes the document, history, snapshots and proposals. Use **Manage apps** separately for installed copies and grants.

![Canvas home with a working ferry model and five more illustrated examples](screenshots/gallery.png)

## Open a link

Canvas opens links to examples and saved documents in **Present**. Press **Esc** or use the upper-right exit control to return to the same document with its editing toolbar. Use **Present** or **Ctrl+Enter** to present again. Input changes save in ordinary documents. Installed apps and connected documents in the native editor keep runtime inputs separate from authored defaults.

![The ferry budget fills Present, with the exit control in the top right margin](screenshots/link-presentation.png)

An address with no fragment opens Canvas home. A restored tab or bookmark with `#doc=` still opens that document. Examples on the home page open in Present. Blank pages, recovered drafts and items opened from the editor’s gallery or file menu start in the editor. Append `&mode=edit` to an example or document fragment to open directly in the editor.

## Try a handoff

1. Open [The island line](http://127.0.0.1:4178/canvas/#example=ferry) and press **Esc** to edit. Each example link creates an editable copy. The URL changes to the saved document ID.
2. Select a July bar and ask a connected agent **Why does this month earn more than June? Show me the source rows and propose a caption.** The page waits for a tool call. It cannot initiate a chat.
3. Choose **Review** and **Preview**. Try a different fare. Preview inputs are temporary. Accepting commits the proposed operations and resets those trial inputs.
4. Set the fare to €11 on the saved page. Annual profit should rise from €122,110 to €214,000. Select that number and press **C**. Leave a question about higher port fees.
5. Ask a second agent in the same browser and origin to pick up the open note. Use **History** to inspect what changed, revert individual work or save a named snapshot. Branch a snapshot to explore a different strategy.
6. Choose **Export → Interactive HTML** and open the file offline. Keep **Canvas JSON** for further editing. The [actual handoff file](examples/island-line.json) includes a resolved question and live before/after comparison. Try ten and twelve crossings per day.

![Reviewing an agent proposal in Ternlet on Windows](screenshots/webview-review.png)

The alternate [Night trains artifact](examples/night-trains.json) came from two unfamiliar agent sessions. Use **Canvas → Import JSON**. Check why the minimum jumps from 275 to 305 as you slide the original fare from €80 to €73. This comparison discounts the chosen fare by €10 against a fixed €3,200 profit target.

## When Review shows only Reject

A proposal belongs to the revision the agent read. Older releases hid **Preview** after any edit, including an unrelated change. This version checks the proposed fields against the current document. If they still fit, choose **Preview**, then **Accept** in the sidebar or the preview bar. Input changes you try in Preview last only for that preview.

If approval is blocked, read the reason and expand **View original changes** when available. Ask the agent to read the current revision and propose the change again. You can leave the first proposal pending while comparing the two. A proposal saved in an older version needs enough local history to recover its original values.

![Accepting a 90-second radio cut after another editor changed a cue](screenshots/radio-review.png)

## Try a board review

Import [Harbour Roast](examples/harbour-roast.json) through **Canvas → Import canvas JSON**. The 45-block example uses fictional leases. It includes a linked shortlist, six charts, a launch timeline, a supply diagram, a risk board and an appendix.

1. At a €6,500 rent ceiling, seven sites qualify and monthly profit totals €30,446.94. Open **Shortlist** and check Mill Lane’s €4,086.24. Choose **Weekdays only** to see the arrow change, then switch it off.
2. Select the **Monthly profit** pin. Ask a connected agent to propose increasing **Staff per site** to €11,900 and include a reply to the note in the same proposal. The pending answer appears immediately.
3. Edit an unrelated paragraph. Preview the proposal against the new page. Profit should fall to €15,746.94. Accept it, then undo the cost change. The reply remains in Notes.

![Harbour Roast with aligned figures, an attached note, a nine-column table and a folded shortlist](screenshots/harbour-roast.png)

## Test a dispatch plan

Import [Northstar Robotics](examples/northstar.json) to explore 34 blocks of fictional order data. Start with €319,300 booked. Select the APAC bar, leave the 2.5% offer on and set volume to 1.2×. Projected sales should be €98,226.18. The largest order changes from Kite to Atlas, and each product keeps its colour in the pie chart.

Clear the region filter and try changing the third order’s quantity. The callout uses `AT` with `MATCH` to follow the largest order. The sensitivity chart starts with gross sales and applies the same discount monthly, independent of the volume slider.

![Northstar dispatch dashboard with controls, formatted totals, a product breakdown and order rows](screenshots/northstar.png)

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

## Six standalone examples

The examples use fictional, simulated or synthetic material. All illustrations are embedded SVG images and all behavior lives in ordinary blocks.

| Open a fresh local copy | Try it | Evidence |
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

For connected documents, JSON and HTML carry the design and authored data. They exclude grants, browser rows, website responses and temporary inputs. CSV uses the authored calculation model. Printing captures the **visible page**, which can include private results. Check the preview before printing or sharing.

Local persistence is per origin and browser profile. A link to a saved ID only works in the profile that owns it. Clearing site data removes those records. Export backups before moving browsers or clearing storage. Review the data in any file before sharing it, including source rows behind filters.

[Agent reference](webmcp.md) · [Charts, maps and timelines](visuals.md) · [Design and trust](decisions.md) · [Verification and limitations](verification.md)
