# Continue in mcpbrowser — Edge Companion Extension

This lightweight Manifest V3 Microsoft Edge extension transfers **100% of your live signed-in Edge sessions** (including `HttpOnly` and Edge 127+ App-Bound Encrypted `v20` cookies) into **mcpbrowser** in one click.

## One-Time Setup (15 Seconds)

1. Open `edge://extensions` in Microsoft Edge.
2. Enable **Developer mode** (left sidebar toggle).
3. Click **Load unpacked** and select this `extensions/edge-handoff` folder.
4. In **mcpbrowser**, open **Settings → Continue from Microsoft Edge** and click **Copy Pairing Token**.
5. Open the extension popup in Edge and paste the token once (the server URL defaults to `http://127.0.0.1:47891` and your token persists across restarts!).
6. Click **Sync ALL Edge Logins to mcpbrowser** — every signed-in website (YouTube, Google, GitHub, Microsoft 365, etc.) transfers immediately and reloads your active tab!

## Security

- Listens strictly on `127.0.0.1` (loopback only).
- Every request requires your persistent per-machine 256-bit `Bearer` pairing token stored locally in `%LOCALAPPDATA%\mcpbrowser\handoff-token`.
