# Open a saved web canvas in Ternlet

If you made a dashboard on the web, open it in the same regular Ternlet profile where you saved it. **Open in Ternlet Canvas** makes an editable copy in a new tab. Choose **Connect** there to turn on the requested reads. Leave **Allow these actions** off unless you want buttons that can change something in the browser.

This feature needs [Ternlet for Windows v1.17.0 or later](https://github.com/ThomasRohde/ternlet/releases/latest) and the [updated website](https://thomasrohde.github.io/ternlet/canvas/). The [local preview](#try-it-locally) runs both without changing your installation.

## Find your dashboard

- **From a bookmark** open the same saved web document. For a dashboard, look above the page for **Open in Ternlet Canvas**. You can also find it in **Connections**, including for a canvas without live sources.
- **From the built-in editor** choose **Your canvases → Open web library**. Pick a document and open a copy. The two libraries are separate. A document saved in another browser or profile is still there.
- **Starting fresh** use **Ctrl+K → Open Canvas** or enter `ternlet://canvas`. The website also offers **Open in Ternlet Canvas** from Home. This opens a fresh workspace without adding a blank file.

## What comes with you

The copy includes the saved title, layout, styling, blocks, local data, formulas, charts, controls, linked views, notes and replies, supported embedded artwork, connection definitions and action definitions. The editor keeps the interface appearance, zoom and compatible selection and scroll state where possible. A web presentation opens for editing. External frames and remote images remain subject to the built-in editor’s restrictions.

Finish drafts and accept or reject pending proposals before opening a copy. If another tab changed the document, check the latest saved version before trying again. Undo history and snapshots stay with the original. Temporary browser data, site results, access grants and installations stay out of the copy.

Your original remains editable in its web library. The two versions do not sync. Reopening the **same saved web revision** finds its existing built-in copy, including changes you made there. A newly edited web revision makes a separate copy. If you close a tab or an error interrupts the transfer, return to the original and retry. A saved copy can also be found in **Your canvases** in the built-in editor.

## Review and connect

**Requested** describes what the design asks to read. **Optional** describes actions you can enable separately. Choose **Not now** to inspect the design first. Use **Review access** or **Connections** when ready. A dash in a live metric means it has no live value yet. A connected metric can legitimately show zero.

Change your mind in **Connections → Revoke access**. If the requests change, review them again. A website source still needs an appropriate open tab, site permission and an explicit **Read** confirmation. Installed copies with exactly matching requests share the same document’s grant in this profile.

## Continue with an agent

Ask for a connected dashboard or use **Use live browser data**. An agent can invite you to open the existing document. Choose **Stay here** to decline. The invitation alone opens nothing and grants nothing.

After opening the copy, use **Continue with agent** when offered. Check the draft in chat and send it when ready. An existing unsent draft is preserved. The next turn uses the new tab. Ternlet stops an active turn tied to the web original and keeps the conversation. To deliberately resume editing there with tools, choose **Edit web original**. External clients may need you to select the built-in tab and start a new turn. See [agent guidance](webmcp.md#check-the-editor-before-building).

## If the button is missing

| Where you are | Next step |
| --- | --- |
| Ternlet v1.16.0 or v1.16.1 with the updated website | Update to v1.17.0 or later and reopen the same page. You can also save a copy as described below. |
| Chrome, Edge, another WebMCP host or an in-app browser | Keep editing on the web, or use **Connections → Save Canvas JSON**. In a regular Ternlet tab choose **Ctrl+K → Open Canvas → Import JSON** and review the requests there. |
| InPrivate | Direct transfer and live access are unavailable. A file saved manually remains on disk after the private tab closes. |
| Built-in Canvas | You're already in the editor that can connect. Review the requested access directly. |
| Installed app | Choose **App options → Edit original** to change the document or its access. |
| Standalone HTML | This is a portable, disconnected view. Use the editable original or its Canvas JSON to make changes. |

The editor checks available features. A host that offers WebMCP can support editing without supporting handoff. There is no shared storage between independent browsers. A cross-browser handoff would require another trusted transport, pairing or a service. A user-controlled file is the fallback.

## Try it locally

On Windows with WebView2, Rust, Node and the repository's build prerequisites, run these commands from the repository root. Skip the first two if you already have this build and the test dependencies.

```powershell
cargo build --locked --release --bin ternlet
npm --prefix tests/canvas ci
.\scripts\try-canvas-handoff.ps1
```

This launches an isolated Ternlet profile with **Thomas’s Observatory**, sample bookmarks and tabs, plus a scripted local chat provider. Keep the terminal open while testing. Use sample data only. The preview uses a temporary loopback debugging port and serves the checkout's files at the usual web address inside this window. Close the preview window to stop the fixture. The profile and test evidence stay under `tests/canvas/output`. For a repeatable startup check, add `-Check`.

[See screenshots and verification details](handoff-verification.md) · [Connections and permissions](connections.md)

## What ships where

A site-only update to `site/canvas/` can deliver clearer disconnected guidance, manual export, capability reporting and an invitation when the host supports it. The Pages workflow publishes `site/` on matching changes to main. Changes confined to `site/**`, `tests/canvas/**` and `docs/canvas/**` skip the full Windows CI workflow. The Canvas workflow covers relevant pull requests.

A Windows build supplies the native transfer, gesture and tab checks, compiled receiver, built-in library link, browser discovery, permission status and chat continuation. The built-in files are embedded at compile time. Updating the website alone cannot add the receiver to a previous release. Public bookmarks keep their addresses and libraries.
