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

## Tabs, drafts and chat history

`session.json` stores the regular tabs, their order, pin state and selected index. Each tab has a random `conversationId`. The same key identifies its chat in `chats.json`. A duplicated tab gets a fresh key, even when both URLs match. Neither a URL nor the selected index assigns a conversation to a tab. When the saved tab is missing, its conversation goes to history.

`chats.json` contains readable local text. It can include drafts, page information quoted in chat, model and reasoning choices, tool names and outcomes, timing and reported usage. Treat this file and its backups as private. Raw tool arguments, tool results, live targets, provider credentials from settings and pending authorization grants are excluded from new transcript records. Anything you or your provider writes in a message can still appear in the text. InPrivate conversations are excluded. [Parallel Agents](agent-tasks.md) explains when recent messages can be sent to a provider.

Ternlet batches chat writes, replaces the file atomically and flushes before normal shutdown. The browser session and chat file are separate writes. An unexpected exit can lose the most recent changes. An interrupted conversation can be reviewed and continued manually. Restarting never sends queued prompts or approves actions.

### Upgrading an older profile

The previous single conversation and unassigned archives stay in chat history. If a conversation contains an unreadable message, Ternlet keeps the readable messages when possible and excludes the incomplete sequence from automatic context replay. Unreadable records can still be recovered from the original file.

Before replacing data during migration or recovery, Ternlet preserves and verifies the original bytes in `session.json.bak` or `chats.json.bak`. If a different backup already exists, a unique filename ending in `.bak` keeps both. Failed reads or failed backup verification disable writes to the affected file for that run. Backups can include text you later clear from history.

For manual recovery, exit Ternlet, copy the full profile to a safe location, then inspect the copies. Preserve the matching session and chat files together. Do not copy a conversation ID between tabs or profiles. If an older version needs to read a profile, use its original files from before migration.

## Generated tools

Each JSON file contains one pretty-printed pack. Its `origin` and optional `pathPrefix` determine which URLs it matches. The longest matching path prefix wins at a segment boundary. The filename uses the same lowercase slug as a site skill. When two different scopes produce the same slug, the second gets a suffix such as `-2.json`. Ternlet reads the scope from the file and keeps using its assigned filename.

The pack includes the tool definitions, JavaScript, input schemas, annotations, author, timestamps, `mode` and `preferCustom`. Browser approval settings stay in `settings.json`. Page-provided WebMCP tools continue to come from the page.

An edit writes a temporary file beside the affected pack and atomically replaces that pack. Ternlet uses `tools/.lock` to coordinate writers. Deleting the last tool removes the file unless it still records an explicit site preference or other configuration. Deleting the whole pack removes those settings too. Neither action removes the companion skill.

## Concurrent tool and skill edits

Tasks can add different tools to the same site. Ternlet rejects a stale change to the same name or an obsolete request to replace the entire pack. Review the current tools before asking for the change again. A proposal only authorizes the site and document it was made for.

Site skills are stored as Markdown in `skills/sites/`. A writer re-reads the file under a lock before appending a lesson. Saving an editor based on older text requires reopening the current version. When two scopes have the same filename slug, a suffix disambiguates the second file and its site heading verifies ownership.

Keep the first line of a site skill in the form `# Site Skill — https://example.com`, including the path prefix if applicable. Simple legacy filenames can still be recognized without a heading. An ambiguous file without a recognizable site is left alone. To recover it, close the browser, back up the file, check its exact scope and restore the heading before reopening Ternlet.

## Migration and recovery

1. Ternlet reads the old `custom-tools.json` and creates each missing site file. For older unscoped Google Docs packs, it uses the existing app detection rules and migrates the companion skill when possible.
2. Ternlet reads back every destination and compares the full JSON with its source pack, accounting for an inferred Google app prefix. A matching file from an interrupted run is reused without rewriting it.
3. Only after verification succeeds does Ternlet rename the unchanged original to `custom-tools.json.bak`. If that name is taken, it uses `custom-tools.json.1.bak`, then the next available number. Backups are never imported on startup, so deleting a tool after migration keeps it deleted.

If migration fails, Ternlet logs the error, keeps the combined file and retries on the next launch. Readable site files take precedence, and missing packs remain available from the original. Scopes in the pending migration stay read-only so a retry cannot undo an edit or restore a deleted tool. Unrelated scopes remain editable.

If two copies differ, close Ternlet and preserve both before reconciling them. To retain the legacy version, move the conflicting site file outside `tools/sites/` and reopen the profile. To retain edits from the site file, keep a separate copy, let migration finish, then restore the edited pack with Ternlet closed. Check the pack's scope before restoring it.

Ternlet skips malformed files individually and refuses to overwrite an unreadable destination. Repair or move the affected file with Ternlet closed, then restart. For filesystem errors, check available space and write access to the profile directory.
