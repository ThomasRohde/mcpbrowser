# Profile storage

Ternlet uses `%LOCALAPPDATA%\Ternlet\Profiles\<profile>\`. If the older `%LOCALAPPDATA%\mcpbrowser\` directory exists and the Ternlet directory does not, the browser continues using that older root. Each profile migrates independently the first time you open it.

```text
Profiles/Default/
├── settings.json
├── history.json
├── session.json
├── chats.json
├── webview-userdata/
├── tools/
│   └── sites/
│       ├── https_www.youtube.com.json
│       ├── https_github.com.json
│       ├── https_docs.google.com_document.json
│       └── https_docs.google.com_spreadsheets.json
├── skills/
│   ├── custom-webmcp-authoring.md
│   └── sites/
│       ├── https_www.youtube.com.md
│       ├── https_github.com.md
│       ├── https_docs.google.com_document.md
│       └── https_docs.google.com_spreadsheets.md
└── custom-tools.json.bak
```

## Generated tools

Each JSON file contains one pretty-printed pack. Its `origin` and optional `pathPrefix` determine which URLs it matches. The longest matching path prefix wins at a segment boundary. The filename uses the same lowercase slug as a site skill. When two different scopes produce the same slug, the second gets a suffix such as `-2.json`. Ternlet reads the scope from the file and keeps using its assigned filename.

The pack includes the tool definitions, JavaScript, input schemas, annotations, author, timestamps, `mode` and `preferCustom`. Browser approval settings stay in `settings.json`. Page-provided WebMCP tools continue to come from the page.

An edit writes a temporary file beside the affected pack and atomically replaces that pack. Ternlet uses `tools/.lock` to coordinate writers. Deleting the last tool removes the file unless it still records an explicit site preference or other configuration. Deleting the whole pack removes those settings too. Neither action removes the companion skill.

## Migration and recovery

1. Ternlet reads the old `custom-tools.json` and creates each missing site file. For older unscoped Google Docs packs, it uses the existing app detection rules and migrates the companion skill when possible.
2. Ternlet reads back every destination and compares the full JSON with its source pack, accounting for an inferred Google app prefix. A matching file from an interrupted run is reused without rewriting it.
3. Only after verification succeeds does Ternlet rename the unchanged original to `custom-tools.json.bak`. If that name is taken, it uses `custom-tools.json.1.bak`, then the next available number. Backups are never imported on startup, so deleting a tool after migration keeps it deleted.

If migration fails, Ternlet logs the error, keeps the combined file and retries on the next launch. Readable site files take precedence, and missing packs remain available from the original. Scopes in the pending migration stay read-only so a retry cannot undo an edit or restore a deleted tool. Unrelated scopes remain editable.

If two copies differ, close Ternlet and preserve both before reconciling them. To retain the legacy version, move the conflicting site file outside `tools/sites/` and reopen the profile. To retain edits from the site file, keep a separate copy, let migration finish, then restore the edited pack with Ternlet closed. Check the pack's scope before restoring it.

Ternlet skips malformed files individually and refuses to overwrite an unreadable destination. Repair or move the affected file with Ternlet closed, then restart. For filesystem errors, check available space and write access to the profile directory.
