# Living Canvas delivery

Local branch `codex/living-canvas` from `d33feed`. No public changes.
The original Chrome gallery, Present, editor and narrow view were captured with
`screens.mjs`. The unmodified WebView2 journey ran against a disposable profile.

## Plan

1. Reclaim the viewport in Present, tighten editor and gallery, keep static CI independent.
2. Expose bounded browser discovery and reversible preferences through the native host.
3. Extend the existing block and formula model with live sources and explicit actions.
   Keep results outside the document, history, agent readback and exports.
4. Bundle a trusted local editor. Install reviewed copies into profile slots for
   new tabs, a dashboard and a resizable companion. Keep a native escape route.
5. Compose five ordinary examples, exercise all paths and ship local evidence.

## Design direction

Instrument Sans for controls and data, Newsreader for reading and editorial titles.
Ink #192335, slate #53647a, frost #f2f5f8, white #ffffff and blue #3158cb
for editor actions. Use the tern's red sparingly on Home. Preserve each document's
paper, illustration and colors in Present, including the surrounding space.

    Home     [tern / files]       Editor    [title / state / tools]
             [create | try]                 [rail | paper | properties]
             [example strip]      Present   [document          ↙]
             [browser designs]              [frames if needed]

Keep the working ferry on Home. Replace the oversized welcome treatment with
a smaller two-line invitation and give the model room. Use an edge control
instead of another floating toolbar over the document. For the connected
examples use typography, useful rows and plots, with different visual rhythms.

## Acceptance

The original model suite (40) and browser journeys (90) passed after the first
polish pass. Discovery and preference tests passed in the Rust workspace (201
passed, 3 ignored). A dedicated WebView2 smoke journey verified bundled
assets, MCP registration, preference preview and rejection of the DOM probe.

- [ ] 1. Author, install and restart a personal new tab
- [ ] 2. Open, navigate, close and activate live tabs
- [ ] 3. Observe real task state and return to its tab
- [ ] 4. Preview, apply and restore appearance
- [ ] 5. Install, browse, reopen, resize and edit a sidebar
- [ ] 6. Discover a website tool, supply parameters and recover from loss
- [ ] 7. Deny imports by default, grant and revoke, isolate private data
- [ ] 8. Edit, present and reopen standalone export
- [x] 9. Verify immersive Present with keyboard, pointer, touch and narrow widths (Chrome at 320, 390, 1366 and 1920 CSS px)
- [ ] 10. Author a connected document through agent operations

Record verification, limitations, and the final visual review before handoff.
