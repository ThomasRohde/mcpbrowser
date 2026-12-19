# Testing everyday browsing on Windows

Use this checkout’s own build with an interactive Windows desktop, WebView2 Runtime and Node.js 22 or later. Run the commands from the worktree root in PowerShell.

## Interactive preview

```powershell
cargo build --release --locked --bin ternlet
.\scripts\try-browser.ps1
```

The launcher starts a loopback practice page and Ternlet. It points each child browser at `reports\chrome\preview` for its application data. Leave the PowerShell process running until you close the browser. Rerunning the command reuses the saved port and profile, so you can test persistence. Use `-Fresh` for a separate, uniquely named run. Use `-Check` to load the page in a throwaway run and exit. Neither option erases anything. The preview has sample bookmarks, including links to external sites. Use only test data.

## Repeatable regression checks

The Windows checks also require Python 3.11+ with `pywin32` installed. Use a standard English Windows layout. The test scales fixed coordinates to the current monitor and uses a 1280 × 720 logical client area. Keep the desktop unlocked. No test requires a paid provider, credentials or DevTools.

```powershell
cargo test --locked --workspace
cargo check --release --locked --bin ternlet
node --test tests/webmcp/bridge.test.mjs
foreach ($count in 0, 5, 10, 11, 50, 350) {
    python tests/chrome/native.py --bar $count
    if ($LASTEXITCODE) { throw "Failed at $count bar items" }
}
python tests/chrome/native.py --agent --bar 11
```

- `native.py` creates a new run under `reports\chrome\native-*`, verifies the Ternlet window belongs to the launched PID and targets it with Win32 messages. It leaves the profile and logs for inspection. Pass `--exe target/debug/ternlet.exe` to use a local debug build.
- The bar count excludes one extra off-bar favorite when the count is nonzero. Checks cover title search, Escape during drag, reorder, the star, editing by stable ID, switching bar membership by keyboard, middle-closing an inactive page, and a real second launch. This suite checks persistence for each size. Use the resize and End checks below to inspect the overflow list itself.
- `--agent` uses `agent.mjs` as a scripted local Direct API provider. It waits during a tab move and switch. The test cancels close requests for the attached and working pages. Ternlet performs two actual tool calls, and the fixture checks their replies for the working page, attached page and exclusion of another same-origin page. The test opens the unread result in **Agents** and verifies the selected tab and conversation.
- Win32 messages exercise the real app and its GPUI controls. Cross-process drag transfer, system focus and WebView2 link handling require separate real input checks.

## Pointer and keyboard checks

Start the preview. The harbour page is served by `fixture.mjs`. Hide the side panel with `Ctrl+B` if you need more space. Use the same profile when testing a restart.

1. Save the page with `Ctrl+D`. Rename it and choose a folder. Resize with **More on the bar** open, go to the last row with End and use the context menu. Compare with **All favorites**. Remove the entry from the bar, verify it is still saved and undo the change.
2. Drag a page link or selected text into the address field. Confirm the page stays put until Enter. Press Esc during a second drag. Try a link on the bar and on the strip, then drag a favorite, the site icon and a tab to the address field. Check the script link is refused.
3. Type in **Notes for tomorrow**. Move the tab, including near a scrolling edge. The notes and page token should stay intact. Click **Protect edits**, switch tabs and close the original from its context menu. Cancel the page’s own prompt. Check the note again, then repeat and accept. Use `Ctrl+Shift+T` to reopen the URL. The new page will have a new token.
4. Use **Download** to start a 256 KiB test file. Once Ternlet reports it in progress, try closing the source tab. Cancel the warning. Check the download finishes. **Play tone** starts a quiet continuous tone until Stop or navigation. Test mute from an inactive tab without changing system volume.
5. Check site information on **Redirect**, **Slow**, a regular HTTPS site, a certificate error, the built-in Canvas tab and the Favorites page. Switch tabs with a popup open. Old details should disappear.
6. Close Ternlet, run the launcher again and compare the saved favorites, pin order, page order and selection.

### Cross-application OLE

Run the following in a second PowerShell session. Place its window next to Ternlet. The form creates a harmless text document and writes only the text you explicitly drop onto the green target to `received.txt` in the new run directory.

```powershell
$out = New-Item -ItemType Directory -Path "reports\chrome\transfer-$([guid]::NewGuid())"
powershell.exe -STA -File .\tests\chrome\transfer.ps1 -OutputDirectory $out.FullName
```

Drag each blue label to Ternlet’s address field. Expect text, a URL and a local file URL to be selected for editing. A script should be refused. Cancel a drag with Escape over an existing draft. Drag a normal HTTP(S) identity icon from Ternlet onto the green label and compare the address. Also drag a real link and a URL from a second browser. Close the form after the check.

See the [verification report](../../docs/browser/verification.md) for what was actually observed, including the independent WebView2 state and Canvas checks.
