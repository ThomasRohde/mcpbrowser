# WebMCP Canvas • design record

## Starting point

[PR 23](https://github.com/ThomasRohde/mcpbrowser/pull/23) landed as 6375c03. Its final commits serialize snapshots, restore, create and delete. The Pages site is plain ES modules. The original deployment registered 27 tools in ChatGPT's built-in browser. A six-block report rendered from a batch, and reverting a headline edit preserved a later change to its eyebrow. The old editor has no way to add or edit those blocks by hand. Its cross-tab write retry can apply an old intent to changed data.

## One thing to work on together

Keep the fluid 12-column page. Make a board a kind of group inside that page, so a rough plan can become structured content in place. A control or a computed value is itself a named element. Relationships between elements are useful to the editor, the reader and the agent. A proposal is a previewable transaction. A comment is a persistent request at a specific place. Neither pretends the page can initiate a chat or identify a model.

1. Preserve the existing store and reversible operations. Version portable files, validate writes and compare revisions.
2. Build selection and inspection, bounded formulas, data views and the shared agent protocol.
3. Exercise authoring with six complete documents, refine the UI and package a standalone reader.
4. Test three host paths separately, get two independent critiques, then open a draft for review. No Pages deployment or browser release.

## Interaction research and design

- [WebMCP draft](https://webmachinelearning.github.io/webmcp/) and [Chrome guidance](https://developer.chrome.com/docs/ai/webmcp/best-practices) informed compact tool discovery, explicit commit boundaries and shared validation. Registration indicates capability, never agent presence. Clients vary, including whether results arrive as JSON strings.
- [Block editing in Notion](https://www.notion.com/help/keyboard-shortcuts) informs the distinction between navigating blocks and editing text. Escape leaves text, slash opens insertion, Enter edits. Keep direct mouse controls for the same actions.
- [Observable reactivity](https://observablehq.com/framework/reactivity) informs the live model. Keep expressions bounded and declarative. Show upstream inputs, downstream uses and diagnostics next to the selected element.

## Art direction

A quiet work surface surrounds a strong authored page. Instrument Sans for the instruments and default page, Newsreader for editorial voices, system mono for expressions. Local Latin variable fonts from Fontsource 5.3.1 with licenses under site/canvas/fonts. Paper #ffffff, fog #f1f3f6, ink #18212f, cobalt #3756dd for the human's focus, plum #984785 for agent edits, ochre #ffc846 for pins. Documents choose their own palette.

```text
[files   editable title   saved]                [history   notes   agent   present   export]
           +------------------------------------------------------------+
  tools    |    editable, responsive page                               |   inspector
           |    groups  /  data  /  local spatial boards                |   on demand
           +------------------------------------------------------------+
  zoom                      contextual actions beside selection
```

A permanent activity feed consumed too much width in the original. Put it behind history, surface incoming proposals at the point of work and reserve space for an inspector only when asked. Give the empty page real starting material and original gallery illustrations instead of a marketing hero. Keep presentation and standalone output free of editing affordances.

## How the pieces fit together

- **One vocabulary.** [The registry](../../site/canvas/js/model.js) owns type names, examples, normalizers and field descriptions. The insertion menu, Properties forms, renderer and agent guide use those names. A group can flow, hold a placed grid or act as a presentation frame. Copying a composition remaps its internal references. Independent copies can evolve separately.
- **One write path.** [Commands](../../site/canvas/js/commands.js) prepare a batch against a copy, then validate the whole tree. [Session](../../site/canvas/js/session.js) serializes work in one tab. [Storage](../../site/canvas/js/store.js) checks the base version inside the transaction that appends history, saves the new document and consumes any accepted proposal. BroadcastChannel prompts other tabs to reread. A failed comparison rejects stale intent. The caller must inspect current state before retrying.
- **Two kinds of experimentation.** Validation can calculate named results without changing the open document. Interactive preview runs against a disposable candidate. Acceptance checks the base again and commits only proposed operations. Human and agent edits have the same inverse operations. Selective revert skips newer conflicting fields and refuses inverses that would introduce broken references.
- **One calculation and rendering path.** [Calculations](calculations.md) resolve the graph without running source as code. Recoverable errors stay visible on the relevant block. [Rendering](../../site/canvas/js/render.js) reuses keyed elements for unchanged content. The [HTML writer](../../site/canvas/js/export.js) packages the shared modules, page, reader controls, fonts and licenses into one file. This keeps local control changes and keyboard interaction available offline.
- **Progressive discovery.** Refocus 27 tools into 11. Keep initial reads small, expand by type or relationship, and ask for geometry only where useful. Examples can be constructed with ordinary operations. A client with cached PR 23 tool names needs to rediscover them. See the [tool migration notes](webmcp.md#transition-from-pr-23).

## Reviewing after other edits

[Review](../../site/canvas/js/review.js) keeps the inverse values, original ordering for position-sensitive work and notes attached to proposed deletions. A later revision triggers a trial against the latest document. A changed field, ambiguous move, newly annotated deletion or broken reference blocks the entire proposal. Independent values and rows survive. The author sees a new diff and can try the updated preview. Acceptance rechecks the preview revision and consumes the original pending ID and base inside the same IndexedDB transaction as the write.

Older forward-only proposals can recover their original values in memory from up to 200 recent changes when the exact revision is available. If recovery fails, the stored proposal remains untouched. Proposed replies are rendered with a pending label in Notes and excluded from saved discussions and exports until acceptance. Undo or redo of an edit containing both content and comments changes only the content. Replaying a note-only operation preserves other conversations.

Selective revert reconstructs a moved block’s original neighbors by walking the local change log backward. It needs only IDs and order operations, so older index-based records also work. Later unrelated inserts and moves stay in place relative to one another. A second move of the same block, a replacement boundary or the loss of all usable neighbors can prevent a revert. Check `skipped`. Regular undo and redo still replay their exact saved operations.

## Trust and migration

The page treats imported fields and agent content as data. It builds DOM nodes for a Markdown subset, keeps SVG illustrations in image elements, scopes a restricted set of CSS declarations to the page and gates remote images and sandboxed frames behind load buttons. An embed can run its own scripts in its sandbox. Review the displayed origin before loading external content. Standalone HTML applies a content security policy and omits the editor, history, proposals and threads. It still carries the source data needed for interaction, even when a view hides some rows.

Imports and branches create new documents. The agent has no tool for permanent document deletion. Agent block deletion requires human review, and destructive history operations are restricted to the editor. Host permissions remain separate. Agent attribution records which path committed an edit. It cannot authenticate an individual or prove which model produced content.

WebMCP gives Canvas no stable caller identity. New proposals therefore include a random receipt, returned to the creating caller only. Anyone with that receipt and its matching proposal ID can withdraw that pending item. The receipt is kept in local proposal storage and excluded from context, notes, history, exports and broadcasts. Withdrawal checks the current document and receipt inside the write transaction. Withdrawing cannot approve an edit or reverse one that already committed.

IndexedDB v2 adds a proposals store. Reading a v1 record converts it in memory. The first successful edit writes v2 under the existing ID. Snapshots and old history entries are converted when used. Text that resembles a new expression stays literal. Unsupported legacy styling remains in the editable source but is disabled. A document that cannot be read is left in storage and offered as a recovery download.

**Deployment consideration.** Close older tabs if the database upgrade is blocked. Rolling back the website alone leaves a v2 database which the v1 client cannot open. Back up editable JSON before rollout and use a v2-capable client for recovery. No production migration is part of this branch.

## Progress and review

The implementation followed the roadmap above. An initial agent exercise exposed missing calculated previews and ambiguous note diffs. The next editor could then request schemas and formulas together, test outcomes by ID and see the reply and status in history. After the end-to-end handoff, two independent review rounds covered editing and data integrity, then keyboard, phone and presentation use. The [verification record](verification.md) details the fixes, evidence and remaining limits.
