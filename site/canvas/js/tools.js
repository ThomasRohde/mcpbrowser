// WebMCP tool definitions. Each tool is a thin wrapper over the app API in
// app.js; every write goes through one transaction so it lands in the change
// log and can be undone or reverted.

import {
  BLOCK_TYPES, STYLE_DOC, THEME_DOC, normalizeBlock, normalizeTheme, normalizeCss,
  resolvePosition, findIndex, blockSummary, publicDoc,
} from "./model.js";

const TYPE_REF = Object.entries(BLOCK_TYPES)
  .map(([k, d]) => `${k}{${Object.keys(d.props).join(", ")}}`)
  .join("; ");

const positionSchema = {
  type: "object",
  description: "Where to place the element. Give one of: index (0 = top, -1 = end), before (element id), after (element id). Default: end of the canvas.",
  properties: { index: { type: "integer" }, before: { type: "string" }, after: { type: "string" } },
};

const styleSchema = {
  type: "object",
  description: "Optional block styling. Set a key to null to remove it.",
  properties: {
    align: { type: "string", enum: ["left", "center", "right"] },
    background: { type: "string", description: "CSS color" },
    color: { type: "string", description: "CSS text color" },
    padding: { type: "string", enum: ["none", "sm", "md", "lg"] },
    border: { type: "boolean" },
    shadow: { type: "boolean" },
  },
};

const propsSchema = {
  type: "object",
  description: `Props for the block type. Types and their props: ${TYPE_REF}. Call list_block_types for details and examples.`,
  additionalProperties: true,
};

const spanSchema = { type: "integer", minimum: 1, maximum: 12, description: "Width in a 12-column grid (12 = full width, 6 = half, 4 = third, 3 = quarter). Default 12." };

// --- element operations (shared by single tools and batch_apply) ----------

function addEl(tx, a) {
  const block = normalizeBlock({ id: a.id, type: a.type, props: a.props, span: a.span, style: a.style });
  tx.apply({ op: "insert", block, index: resolvePosition(tx.doc, a.position) });
  return block.id;
}

function updateEl(tx, a) {
  if (!a.id) throw new Error("'id' is required.");
  const cur = tx.doc.blocks[findIndex(tx.doc, a.id)];
  const style = a.style === null ? {} : { ...cur.style, ...(a.style || {}) };
  for (const k of Object.keys(style)) if (style[k] === null) delete style[k];
  const props = a.replaceProps ? a.props || {} : { ...cur.props, ...(a.props || {}) };
  const block = normalizeBlock({ id: cur.id, type: a.type || cur.type, props, span: a.span ?? cur.span, style });
  tx.apply({ op: "update", block });
  return block.id;
}

function moveEl(tx, a) {
  if (!a.id) throw new Error("'id' is required.");
  findIndex(tx.doc, a.id);
  tx.apply({ op: "move", id: a.id, index: resolvePosition(tx.doc, a.position, a.id) });
  return a.id;
}

function deleteEl(tx, a) {
  if (!a.id) throw new Error("'id' is required.");
  tx.apply({ op: "delete", id: a.id });
  return a.id;
}

const ACTIONS = { add: addEl, update: updateEl, move: moveEl, delete: deleteEl };

const RO = { readOnlyHint: true };
const RW = { readOnlyHint: false };

export function buildTools(api) {
  const write = (tool, summary, fn) => api.commit({ tool, summary }, fn);

  return [
    // ----- read -----
    {
      name: "get_canvas",
      description: "Read the open canvas: id, title, theme, custom CSS, and every element (id, type, props, span, style) in page order.",
      inputSchema: { type: "object", properties: {} },
      annotations: RO,
      execute: async () => ({ ...publicDoc(api.doc()), url: location.href }),
    },
    {
      name: "list_elements",
      description: "List the elements on the open canvas in page order, with id, type, width (span) and a short text summary. Cheaper than get_canvas.",
      inputSchema: { type: "object", properties: {} },
      annotations: RO,
      execute: async () => ({
        title: api.doc().title,
        elements: api.doc().blocks.map((b, index) => ({ index, id: b.id, type: b.type, span: b.span, summary: blockSummary(b) })),
      }),
    },
    {
      name: "get_element",
      description: "Read one element by id, with all of its props and style.",
      inputSchema: { type: "object", properties: { id: { type: "string" } }, required: ["id"] },
      annotations: RO,
      execute: async ({ id }) => {
        const d = api.doc();
        const index = findIndex(d, id);
        return { index, ...d.blocks[index] };
      },
    },
    {
      name: "list_block_types",
      description: "Describe every element type with its props and an example, plus the style, theme and layout options.",
      inputSchema: { type: "object", properties: {} },
      annotations: RO,
      execute: async () => ({
        layout: "Elements flow top to bottom in a 12-column grid. 'span' sets the width (1-12); elements wrap to the next row when a row is full.",
        types: Object.fromEntries(Object.entries(BLOCK_TYPES).map(([k, d]) => [k, { summary: d.summary, props: d.props, example: d.example }])),
        style: STYLE_DOC,
        theme: THEME_DOC,
        css: "set_css takes plain CSS. It is scoped to the canvas root (#page). Elements have class 'cv-block', 'cv-<type>-block' and data-id='<id>'.",
      }),
    },

    // ----- write -----
    {
      name: "add_element",
      description: `Add an element to the canvas. Types: ${Object.keys(BLOCK_TYPES).join(", ")}. Returns the new id. Use batch_apply to add many at once.`,
      inputSchema: {
        type: "object",
        properties: {
          type: { type: "string", enum: Object.keys(BLOCK_TYPES) },
          props: propsSchema,
          span: spanSchema,
          style: styleSchema,
          position: positionSchema,
          id: { type: "string", description: "Optional custom id (letters, digits, _ and -)." },
        },
        required: ["type"],
      },
      annotations: RW,
      execute: async (a) => {
        let id;
        const r = await write("add_element", null, (tx) => { id = addEl(tx, a); });
        return { ...r, id };
      },
    },
    {
      name: "update_element",
      description: "Change an element. 'props' and 'style' are merged into the current values unless replaceProps is true. You can also change 'type' or 'span'.",
      inputSchema: {
        type: "object",
        properties: {
          id: { type: "string" },
          props: propsSchema,
          replaceProps: { type: "boolean", description: "Replace all props instead of merging." },
          type: { type: "string", enum: Object.keys(BLOCK_TYPES) },
          span: spanSchema,
          style: styleSchema,
        },
        required: ["id"],
      },
      annotations: RW,
      execute: async (a) => write("update_element", null, (tx) => { updateEl(tx, a); }),
    },
    {
      name: "move_element",
      description: "Move an element to a new position.",
      inputSchema: { type: "object", properties: { id: { type: "string" }, position: positionSchema }, required: ["id", "position"] },
      annotations: RW,
      execute: async (a) => write("move_element", null, (tx) => { moveEl(tx, a); }),
    },
    {
      name: "delete_element",
      description: "Delete an element. It can be restored with undo or revert_change.",
      inputSchema: { type: "object", properties: { id: { type: "string" } }, required: ["id"] },
      annotations: RW,
      execute: async (a) => write("delete_element", null, (tx) => { deleteEl(tx, a); }),
    },
    {
      name: "batch_apply",
      description:
        "Apply several element operations as one change (all or nothing). Each operation has 'action' (add | update | move | delete) and the same fields as the single tools. Later operations can refer to ids created by earlier ones (set 'id' on add). Best tool for building a whole section or page.",
      inputSchema: {
        type: "object",
        properties: {
          summary: { type: "string", description: "Short description for the change log." },
          operations: {
            type: "array",
            items: {
              type: "object",
              properties: {
                action: { type: "string", enum: Object.keys(ACTIONS) },
                id: { type: "string" },
                type: { type: "string", enum: Object.keys(BLOCK_TYPES) },
                props: propsSchema,
                replaceProps: { type: "boolean" },
                span: spanSchema,
                style: styleSchema,
                position: positionSchema,
              },
              required: ["action"],
            },
          },
        },
        required: ["operations"],
      },
      annotations: RW,
      execute: async ({ operations, summary }) => {
        if (!Array.isArray(operations) || !operations.length) throw new Error("'operations' must be a non-empty array.");
        let ids = [];
        const r = await write("batch_apply", summary, (tx) => {
          ids = []; // the builder can run again after a cross-tab retry
          operations.forEach((o, i) => {
            const fn = ACTIONS[o && o.action];
            if (!fn) throw new Error(`operations[${i}]: unknown action '${o && o.action}'.`);
            try {
              ids.push(fn(tx, o));
            } catch (err) {
              throw new Error(`operations[${i}] (${o.action}): ${err.message}`);
            }
          });
        });
        return { ...r, ids };
      },
    },
    {
      name: "clear_canvas",
      description: "Remove every element (theme and CSS stay). Can be undone.",
      inputSchema: { type: "object", properties: {} },
      annotations: { readOnlyHint: false, destructiveHint: true },
      execute: async () => write("clear_canvas", "cleared the canvas", (tx) => {
        for (const b of tx.doc.blocks.slice()) tx.apply({ op: "delete", id: b.id });
      }),
    },

    // ----- style -----
    {
      name: "set_title",
      description: "Rename the open canvas.",
      inputSchema: { type: "object", properties: { title: { type: "string" } }, required: ["title"] },
      annotations: RW,
      execute: async ({ title }) => {
        const t = String(title || "").trim().slice(0, 200);
        if (!t) throw new Error("'title' is required.");
        return write("set_title", null, (tx) => tx.apply({ op: "meta", key: "title", value: t }));
      },
    },
    {
      name: "set_theme",
      description: `Change the canvas theme. Only the keys you give change. Keys: ${Object.entries(THEME_DOC).map(([k, v]) => `${k} (${v})`).join("; ")}. Set reset: true to start from the default theme.`,
      inputSchema: {
        type: "object",
        properties: {
          reset: { type: "boolean" },
          mode: { type: "string", enum: ["light", "dark"] },
          accent: { type: "string" },
          background: { type: "string" },
          surface: { type: "string" },
          text: { type: "string" },
          font: { type: "string", enum: ["sans", "serif", "mono", "rounded"] },
          radius: { type: "integer", minimum: 0, maximum: 32 },
          maxWidth: { type: "integer", minimum: 480, maximum: 1600 },
          density: { type: "string", enum: ["compact", "normal", "airy"] },
        },
      },
      annotations: RW,
      execute: async ({ reset, ...patch }) => {
        normalizeTheme({ ...api.doc().theme, ...patch }); // fail fast on bad input
        let theme;
        // Merge inside the transaction, so concurrent patches build on each other.
        const r = await write("set_theme", null, (tx) => {
          theme = normalizeTheme({ ...(reset ? {} : tx.doc.theme), ...patch });
          tx.apply({ op: "meta", key: "theme", value: theme });
        });
        return { ...r, theme };
      },
    },
    {
      name: "set_css",
      description:
        "Replace the canvas custom CSS (empty string clears it). The CSS is scoped to the canvas, so it cannot style the app around it. Target elements with [data-id=\"<id>\"], .cv-<type>-block, or tags inside them. Prefer set_theme and element style for simple changes.",
      inputSchema: { type: "object", properties: { css: { type: "string" } }, required: ["css"] },
      annotations: RW,
      execute: async ({ css }) => {
        const clean = normalizeCss(css);
        return write("set_css", clean ? "changed custom CSS" : "cleared custom CSS", (tx) => tx.apply({ op: "meta", key: "css", value: clean }));
      },
    },

    // ----- history -----
    {
      name: "undo",
      description: "Undo the last change on the open canvas.",
      inputSchema: { type: "object", properties: {} },
      annotations: RW,
      execute: async () => api.undo(),
    },
    {
      name: "redo",
      description: "Redo the last undone change.",
      inputSchema: { type: "object", properties: {} },
      annotations: RW,
      execute: async () => api.redo(),
    },
    {
      name: "get_history",
      description: "Read the change log of the open canvas, newest first. Each entry has seq (use with revert_change), time, actor (agent or user), tool and summary.",
      inputSchema: { type: "object", properties: { limit: { type: "integer", minimum: 1, maximum: 200, default: 20 } } },
      annotations: RO,
      execute: async ({ limit = 20 } = {}) => ({
        canUndo: api.doc().undo.length > 0,
        canRedo: api.doc().redo.length > 0,
        changes: (await api.history(limit)).map((c) => ({ seq: c.seq, at: new Date(c.at).toISOString(), actor: c.actor, tool: c.tool, kind: c.kind, summary: c.summary })),
      }),
    },
    {
      name: "revert_change",
      description: "Revert one earlier change by its seq (from get_history) without undoing the changes after it. Parts that no longer apply are skipped and reported.",
      inputSchema: { type: "object", properties: { seq: { type: "integer" } }, required: ["seq"] },
      annotations: RW,
      execute: async ({ seq }) => api.revert(Number(seq), "agent"),
    },
    {
      name: "create_snapshot",
      description: "Save a named snapshot of the whole canvas that you can restore later.",
      inputSchema: { type: "object", properties: { name: { type: "string" } }, required: ["name"] },
      annotations: RW,
      execute: async ({ name }) => api.createSnapshot(name),
    },
    {
      name: "list_snapshots",
      description: "List saved snapshots of the open canvas.",
      inputSchema: { type: "object", properties: {} },
      annotations: RO,
      execute: async () => ({
        snapshots: (await api.snapshots()).map((s) => ({ id: s.id, name: s.name, at: new Date(s.at).toISOString(), elements: s.canvas.blocks.length })),
      }),
    },
    {
      name: "restore_snapshot",
      description: "Replace the canvas with a saved snapshot. This is one change, so undo brings back the current state.",
      inputSchema: { type: "object", properties: { id: { type: "string" } }, required: ["id"] },
      annotations: RW,
      execute: async ({ id }) => api.restoreSnapshot(id, "agent"),
    },

    // ----- files -----
    {
      name: "export_json",
      description: "Export the open canvas as JSON (format 'webmcp-canvas'). Use import_json to load it again, here or in another browser.",
      inputSchema: { type: "object", properties: {} },
      annotations: RO,
      execute: async () => api.exportJson(),
    },
    {
      name: "import_json",
      description: "Replace the open canvas content with JSON from export_json (or an object with title, theme, css and blocks). One change, so it can be undone.",
      inputSchema: {
        type: "object",
        properties: { json: { description: "The export as a JSON string or object." } },
        required: ["json"],
      },
      annotations: { readOnlyHint: false, destructiveHint: true },
      execute: async ({ json }) => api.importJson(json, "agent"),
    },
    {
      name: "export_html",
      description: "Export the open canvas as one standalone HTML file (as a string) with its styles inlined.",
      inputSchema: { type: "object", properties: {} },
      annotations: RO,
      execute: async () => ({ filename: api.fileName("html"), html: await api.exportHtml() }),
    },

    // ----- canvases -----
    {
      name: "list_canvases",
      description: "List all canvases saved in this browser, newest first, and which one is open.",
      inputSchema: { type: "object", properties: {} },
      annotations: RO,
      execute: async () => ({ openId: api.doc().id, canvases: await api.listCanvases() }),
    },
    {
      name: "create_canvas",
      description: "Create a new empty canvas and open it.",
      inputSchema: { type: "object", properties: { title: { type: "string" } } },
      annotations: RW,
      execute: async ({ title } = {}) => api.createCanvas(title),
    },
    {
      name: "open_canvas",
      description: "Open another canvas by id (see list_canvases).",
      inputSchema: { type: "object", properties: { id: { type: "string" } }, required: ["id"] },
      annotations: RW,
      execute: async ({ id }) => api.openCanvas(id),
    },
    {
      name: "delete_canvas",
      description: "Delete a canvas with its history and snapshots. This cannot be undone.",
      inputSchema: { type: "object", properties: { id: { type: "string" } }, required: ["id"] },
      annotations: { readOnlyHint: false, destructiveHint: true },
      execute: async ({ id }, client) => {
        const message = `An agent wants to delete the canvas '${(await api.listCanvases()).find((c) => c.id === id)?.title ?? id}' and its history.`;
        if (client && typeof client.requestUserInteraction === "function") {
          const ok = await client.requestUserInteraction(() => api.confirm(message), "Confirm canvas delete");
          if (!ok) return { deleted: false, reason: "The user said no." };
        }
        return api.deleteCanvas(id);
      },
    },
  ];
}

