# Everyday browsing in Ternlet

[Try the isolated Windows preview](../../tests/chrome/README.md#interactive-preview) · [See the verification report and screenshots](verification.md)

![A live page with favorites and a full tab strip](images/finished-light.png)

## Keep the pages you use

Click the star or press **Ctrl+D**. Ternlet saves the current page immediately and opens an editor with the name selected. Type a shorter name, choose or type a folder, and decide whether to show the favorite on the bar. **Done** applies your edits. Dismissing a newly saved favorite keeps the original save. Choose **Delete favorite** to remove it. On a saved page, the star opens **Edit favorite**.

The bar shows as many complete entries as fit. **»** opens **More on the bar**, the remaining items in the same order. Resize with this list open and it updates. A notice points to the chevron when a new favorite lands there. **All favorites** includes every folder and items you keep off the bar. Search either list by title, address or folder. When a site icon is unavailable, Ternlet shows a colored initial.

![More on the bar in a narrow dark window](images/more-favorites.png)

| To do this | Use |
| --- | --- |
| Open here | Click or Enter |
| Open in the background | Middle-click, Ctrl+click or Ctrl+Enter |
| Open and switch | Shift+click or Shift+Enter |
| Edit, copy or open privately | Right-click the item or use its keyboard menu |
| Reorder | Drag to the line between favorites. You can drag a result from the list onto the bar. |
| Keep a favorite without showing it | **Remove from bar · Keep favorite** |
| Remove it completely | **Delete favorite** |
| Recover a change | Right-click the bar and choose **Undo last favorites change**, or use Undo on the Favorites page |

A folder and bar membership are independent. For example, an imported link under `Travel / Copenhagen` can keep that folder while appearing on the bar. Direct toolbar entries from Chromium browsers go on the bar. Nested items stay in their folders and can be added to the bar individually. Import skips recognized duplicates and leaves the existing entry’s name, position, folder and bar choice intact.

Use **Ctrl+Shift+O** for the full Favorites page, including import, cleanup and bulk edits. Changes from that page, a permitted agent action or the native controls update the same profile. The 20 most recent favorite changes can be undone during the current run. If a favorite changes while you edit it elsewhere, reopen it to use the current version.

## Know which page is open

The address field emphasizes the host and nondefault port. Click once to select the full destination, then click again for a caret or drag over text. **Ctrl+L** and **Alt+D** also select it. Use the arrow keys to preview suggestions. **Esc** first backs out of suggestions, then restores the page address and leaves the editor. Right-click or use **Shift+F10** for editing, **Paste and go** or **Paste and search**. Submitting a search sends it to your configured search engine.

Select the icon at the left of the address to inspect the **current page**, even when there’s a draft in the field. Copy the origin to check an unfamiliar host. A connection report applies to the specific page in this tab.

![The current site, certificate and separate permission sections](images/site-information.png)

- **Connection is encrypted** requires a clean WebView2 security report. Expand **Certificate** for the issuer, subject, protocol, cipher and validity dates. Encryption protects the connection. You still need to decide whether you trust the site.
- **Not secure** warns about plain HTTP or a security issue reported by the engine. A certificate error, mixed content, a failed load and a connection still in progress have distinct explanations. If Ternlet cannot verify the connection, it says that details are unavailable.
- **Local connection**, **Local file**, **Built-in Canvas**, **Favorites**, the Playground and blank pages have separate explanations. A loopback service can use unencrypted HTTP.
- **Website permissions** lists the browser profile’s saved exceptions for this origin when the engine makes them available. **WebMCP** covers site tools and agent access separately. Open **Page tools** to inspect them or the settings button for WebMCP access. No certificate bypass is provided.

## Drag with a clear destination

| Drop here | What happens |
| --- | --- |
| Address field | A link, selected text, supported document, normal web tab or favorite becomes a selected draft. Edit or press Enter to open or search. |
| Favorites bar | A web link, tab or site icon creates or places a favorite at the marker. Dragging a saved favorite there moves it. |
| Tab strip | A web link, favorite or site icon opens a new selected tab at the marker. Dragging an existing tab moves that live page. |
| Another compatible Windows app | Drag a normal HTTP(S) site icon or web favorite outside the window to offer its URL. |

**Esc** during a drag cancels it. Only web addresses can be dropped on the strip to open a page or on the bar to save a link. The address field also accepts plain text or one local PDF, text file or common image from a fixed drive. A file drop stages a local address. No file contents go to a search provider. Script links, internal commands, credential-bearing URLs, shortcuts, network paths and multiple files are refused by the drop handler.

## Find a tab without scanning the strip

Click the tab count or press **Ctrl+Shift+A**. Type part of a title or site. A second occurrence of the same regular URL gets a **Duplicate** label. The active tab, pins, audio and agent activity have separate indicators. Use **↑/↓** to select and **Enter** to switch. Use the row menu for the same commands as the strip. **Ctrl+H** in the finder switches between open and recently closed tabs.

Open **Agents** or press **Ctrl+Shift+K** to review work across tabs. Moving a tab keeps its conversation, draft and pending reviews together. Duplicating it opens a fresh conversation beside the original. Bulk close skips tabs with running or queued work and the tabs attached to those tasks. See the [Parallel Agents guide](../agent-tasks.md).

![Finding two matching pages among fifty tabs](images/find-tabs.png)

- Small pinned groups stay visible as ordinary tabs scroll. With many pins the whole strip can scroll. Use the arrows, mouse wheel or finder. Drag toward a scrolling edge to reach a distant position. Pins and ordinary tabs stay in their own regions. Use the context menu to change regions.
- Drop a tab to preserve its live page, history, audio state and agent association. A tab’s speaker button mutes it without selecting it. Hover for its title, site and status. An InPrivate hover card omits the page title and address.
- Right-click an inactive tab to act on it. Pin, mute, copy and reload target the clicked page. Commands that need you to see the page, including site information and agent conversation, switch to it. **Duplicate** opens a fresh copy of the destination.
- The strip keeps close targets in place while you continue closing adjacent tabs. **Close other tabs**, **Close tabs to the left** and **Close tabs to the right** ask first. They keep pins, active agent targets and tabs with known in-progress downloads. Closing one of those directly asks for confirmation. Cancel is selected initially.
- If a background page asks about unsaved work, Ternlet brings that page forward. Cancelling its prompt stops a batch. Tabs already closed can be reopened individually. Closing the last tab leaves an empty tab.
- **Ctrl+Shift+T** reopens the most recently closed ordinary page near its old position, including its pin. The list retains up to 100 closed pages during this run. Reopening loads the address again. A form’s unsaved contents and back stack are retained on a live move only.
- With session restore enabled, Ternlet restores regular tabs in order, with pins and the saved selection. InPrivate pages stay out of history, restore, recent closures and MCP access. Their titles are visible in the open window. Favorites you deliberately save, downloads and messages you type in chat can persist.

## Keyboard reference

| Keys | Action |
| --- | --- |
| Ctrl+D · Ctrl+Shift+O | Save or edit · Manage favorites |
| Ctrl+Shift+B · Alt+Shift+B | Toggle the bar · Focus it, or open All favorites when hidden |
| ←/→ · Home/End on the bar | Move between items · First or last control |
| Tab · Shift+Tab · Space in the editor | Next control · Previous control · Toggle the bar switch when focused |
| Ctrl+L · Alt+D | Select the address |
| Ctrl+A / C / X / V | Select all, copy, cut or paste in a field |
| Ctrl+T · Ctrl+Shift+N · Ctrl+W | New tab · InPrivate tab · Close active tab |
| Ctrl+Tab · Ctrl+PageDown | Next tab |
| Ctrl+Shift+Tab · Ctrl+PageUp | Previous tab |
| Ctrl+1 through Ctrl+8 · Ctrl+9 | Tab by position · Last tab |
| Ctrl+Shift+A · Ctrl+H inside the finder | Search tabs · Switch to or from recently closed |
| Ctrl+Shift+K | Open the Agents overview |
| ↑/↓ · PageUp/PageDown · Ctrl+Home/End in a list | Move by one, by several, or to either end |
| Delete with an empty tab search · Shift+Delete with a query | Close the selected result |
| Ctrl+Shift+T | Reopen the last closed regular page |
| Ctrl+Shift+F10 | Active tab menu, including from page content |
| Menu key · Shift+F10 | Context menu for the focused address, favorite or list result |
| Esc | Cancel the drag, back out of editing or dismiss the active panel |
