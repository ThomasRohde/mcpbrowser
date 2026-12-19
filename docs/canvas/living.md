# Make part of Ternlet your own

Try an editable start page, a dashboard that stays pinned or a panel beside the tab you're using. Close the chat after installation. The page keeps working without a model.

[See all five designs](walkthrough.md) · [Agent reference](webmcp.md) · [Privacy and architecture](connections.md)

## Try it in Ternlet for Windows

1. In [Ternlet v1.16.0 or later](https://github.com/ThomasRohde/ternlet/releases/latest), press **Ctrl+K** and choose **Open Canvas**.
2. Under **Make Ternlet yours**, choose **My Ternlet**. Edit the heading or ask your configured agent for a change. You can use any of the five designs without an agent.
3. Choose **Review access**, check the data sources and optional actions, then choose **Connect**. Use **Install → Preview** to try the layout and **Esc** to return.
4. Choose **Install → New tab → Install here**. Press **Ctrl+T** to see your page. You can remove it or revoke access from **Ctrl+K → Manage Canvas apps and connections**.

The [public editor](https://thomasrohde.github.io/ternlet/canvas/) keeps its own library. From the built-in editor choose **Your canvases → Open web library** to find a design saved on the website in this profile. Choose **Open in Ternlet Canvas** on the web document, review the requests in the new tab and choose **Connect**. Leave **Allow these actions** off for read-only access. If the button is missing, see [compatible versions and manual transfer](handoff.md).

## Launch the local playground

Use Windows PowerShell or PowerShell 7 from the worktree root. The preview needs Node 24 or newer, Microsoft Edge WebView2 Runtime and the local release executable. If you have a source checkout without the executable, first build it with `cargo build --locked --release --bin ternlet`.

```powershell
.\scripts\try-canvas.ps1
```

Keep the terminal open while you use Ternlet. Close the browser, then repeat the command to reopen the same playground. Add `-Fresh` for a separate, disposable run. The default profile lives in `tests\canvas\output\preview-local`. The launcher leaves the installed program and personal Ternlet profiles alone. It starts the included bookshop and scripted agent on a single loopback port. If that port is in use, close the other preview or use `-Fresh`.

The playground trusts only the built-in editor and its local bookshop for browser tool calls when first created. Each Canvas still starts with no document grant. The Direct API model named **fixture** demonstrates a specific conversation locally, without credentials. It understands the personal start page starter. Other prompts demonstrate a page lookup. Use a configured agent for free-form prompts. Choosing a hosted model, searching the web or opening an external address can send data off the machine.

## Start with a conversation

1. Open `ternlet://canvas`. On a fresh playground it is the active tab. Wait for the Agent panel to offer **Build a personal start page**, then select it.
2. Open **Review**, preview the proposal and accept the changes you want. The local example adds a Copenhagen heading, a tab search and a pin action. You can edit the text directly.
3. Choose **Review access**. Inspect the sources and exact actions. Leave **Allow these actions** off for a read-only page. Turn it on to search, follow favorites, switch tabs and pin pages. Choose **Connect**.
4. Choose **Install**, then **Preview**. Press **Esc** to return. Choose **Install → New tab → Install here**. Use **Ctrl+T** to try the installed version.
5. Follow the Harbor Books favorite or select one of your open tabs. Changes appear in the visible page within a few seconds. Close and reopen the playground to check persistence.

The example's search box uses your selected search provider. To stay local, paste the bookshop address printed by the launcher or select the bookshop favorite.

## Try the other four designs

From the compass in the toolbar or **Ctrl+K → Open Canvas**, find **Make Ternlet yours**. Open a design, review its connections and choose the actions you want. You can try it in **Present** before installing anything.

| Design | Try this |
| --- | --- |
| Mission Control | Install as **Pinned dashboard**. Start a prompt from Harbor Books and return to the dashboard. The demo provider waits about 14 seconds after one actual browser tool call. Choose the task to return to its tab. |
| Tab Gardener | Open the same bookshop twice. Show duplicates, filter by title, pin a keeper and select a row. The count changes when you close a tab. Browser app surfaces are excluded. |
| Browser Designer | Select **Sage**, turn on dark appearance and change the search engine. Choose **Preview changes**. Inspect the colors and changed values, cancel or apply, then try **Restore previous settings**. The most recent Canvas change can be restored while those settings still match. |
| Site Companion | Install as **Sidebar**, switch to Harbor Books and choose **Nature**. Check the target tab and origin, press **Read**, then **Read results**. Choose **Save** for *Field Notes*. Check the book ID before **Run once**. Use **Visit the shop** and return to the catalog to see stale results clear. The bookshop keeps its reading list only for the life of that page. |

Drag the sidebar's left edge to resize it. Close it with the ×. Reopen it from the toolbar or **Ctrl+K → Toggle Canvas companion**. **Edit** opens its original. The companion shares space with the Agent panel. Both a dashboard and a sidebar can be installed alongside a custom new tab.

## Make another change

Open **App options → Edit original**, or use **Edit** above the sidebar. Ask an agent for a revision, review it and use **Install** on the same placement to update its saved copy. An edit does not silently replace a running app. Changing the requested connections requires a new grant. Each document has one current grant, so older copies with different definitions disconnect.

Open **Ctrl+K → Manage Canvas apps and connections** to reopen, edit or remove a placement. **Remove** restores the browser's usual behavior. **Revoke** clears a document's access across its installed copies. Remove and revoke before deleting the original if you want to retire everything. Deleting the original alone leaves installed copies in place and removes the route back to that original.

If an app cannot load, use **Standard search** or open the manager from **Ctrl+K**. Your original stays in the Canvas library. For backups, export **Canvas JSON**. Import into the built-in editor to get a new copy with no access.

## Prompts for a configured agent

- “Make me a quiet start page with favorites first. Group my open work by domain, add a search field and show only running agent tasks. Propose it before changing my page.”
- “Turn this into a pinned dashboard. Show tasks by status and a tool-call chart. Let me jump to the right tab from each task.”
- “Build a compact duplicate finder using my open tabs. Give me a pin button and keep tab closure manual.”
- “Make a control panel for my evening setup. Offer dark Sage, a hidden favorites bar and session restore. Show the changes before I apply them.”
- “Inspect the tools on my bookshop tab. Make a sidebar that reads a shelf I choose and lets me save a single selected book after confirmation.”

## Iterate on the website

Run `node tests/canvas/server.mjs` in the worktree, then open [the local editor](http://127.0.0.1:4178/canvas/). Refresh after editing `site/canvas`. No backend or Rust build is needed for this loop. In a separate shell run `npm --prefix tests/canvas test` and `npm --prefix tests/canvas run browser` after installing test dependencies. The site serves the same portable designs in a disconnected state. Rebuild Ternlet to refresh its embedded assets.

The [Windows CI workflow](../../.github/workflows/ci.yml) skips changes confined to `site/**`, `tests/canvas/**` and `docs/canvas/**`. The [Canvas workflow](../../.github/workflows/canvas.yml) checks relevant pull requests. The [Pages workflow](../../.github/workflows/pages.yml) publishes `site/` for qualifying pushes to main or manual runs. No workflow needs to run for local previews.
