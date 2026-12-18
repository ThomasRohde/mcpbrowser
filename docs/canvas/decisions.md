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
