// Canvas document model: block types, validation, and reversible operations.
// Everything an agent sends passes through these functions before it touches
// the page, so the renderer only ever sees clean, typed data.

const ID_RE = /^[A-Za-z0-9_-]{1,40}$/;

export function newId(prefix = "b") {
  return `${prefix}_${Math.random().toString(36).slice(2, 7)}${Date.now().toString(36).slice(-3)}`;
}

export const clone = (v) => (v === undefined ? undefined : structuredClone(v));

const str = (v, d = "") => (v === undefined || v === null ? d : String(v));

function required(v, name) {
  if (v === undefined || v === null || String(v).trim() === "") {
    throw new Error(`'${name}' is required.`);
  }
  return String(v);
}

function oneOf(v, list, d, name) {
  if (v === undefined || v === null || v === "") return d;
  if (!list.includes(v)) throw new Error(`'${name}' must be one of: ${list.join(", ")}.`);
  return v;
}

function num(v, d, min, max, name) {
  if (v === undefined || v === null || v === "") return d;
  const n = Number(v);
  if (!Number.isFinite(n)) throw new Error(`'${name}' must be a number.`);
  return Math.min(max, Math.max(min, n));
}

const int = (v, d, min, max, name) => Math.round(num(v, d, min, max, name));
const bool = (v, d = false) => (v === undefined || v === null ? d : v === true || v === "true");

function strArr(v, name) {
  if (v === undefined || v === null) return [];
  if (!Array.isArray(v)) throw new Error(`'${name}' must be an array.`);
  return v.map((x) => str(x));
}

function numArr(v, name) {
  if (!Array.isArray(v)) throw new Error(`'${name}' must be an array of numbers.`);
  return v.map((x, i) => {
    const n = Number(x);
    if (!Number.isFinite(n)) throw new Error(`'${name}[${i}]' is not a number.`);
    return n;
  });
}

/** Accepts https URLs (and http on localhost). Optionally data:image URLs. */
export function safeUrl(v, { allowData = false, name = "url", allowSameOrigin = true } = {}) {
  const s = str(v).trim();
  if (!s) return "";
  if (allowData && /^data:image\/(png|jpe?g|gif|webp|svg\+xml)[;,]/i.test(s)) return s;
  let u;
  try {
    u = new URL(s, location.href);
  } catch {
    throw new Error(`'${name}' is not a valid URL.`);
  }
  const local = u.hostname === "localhost" || u.hostname === "127.0.0.1";
  if (u.protocol !== "https:" && !(u.protocol === "http:" && local)) {
    throw new Error(`'${name}' must be an https:// URL.`);
  }
  if (!allowSameOrigin && u.origin === location.origin) {
    throw new Error(`'${name}' must not point at this site.`);
  }
  return u.href;
}

export function isColor(v) {
  const s = String(v);
  return !/url\s*\(|[;{}<>]/i.test(s) && CSS.supports("color", s);
}

function color(v, name) {
  if (v === undefined || v === null || v === "") return "";
  if (!isColor(v)) throw new Error(`'${name}' is not a valid CSS color.`);
  return String(v);
}

// ---------------------------------------------------------------------------
// Block types
// ---------------------------------------------------------------------------

export const BLOCK_TYPES = {
  heading: {
    summary: "Section heading.",
    props: { text: "string (required)", level: "1 | 2 | 3 (default 2)", eyebrow: "small label above the heading" },
    example: { text: "Quarterly results", level: 1, eyebrow: "Report" },
    normalize: (p) => ({ text: required(p.text, "text"), level: int(p.level, 2, 1, 3, "level"), eyebrow: str(p.eyebrow) }),
  },
  text: {
    summary:
      "Rich text. Safe Markdown subset: **bold**, *italic*, `code`, [link](https://...), lines starting with '- ' or '1. ' become lists, '## ' a subheading, a blank line starts a new paragraph.",
    props: { text: "string" },
    example: { text: "Hello **world**.\n\n- one\n- two" },
    normalize: (p) => ({ text: str(p.text) }),
  },
  image: {
    summary: "Image from an https:// or data:image/ URL.",
    props: { src: "URL (required)", alt: "string", caption: "string", height: "px, 40-1200 (default auto)", fit: "cover | contain" },
    example: { src: "https://picsum.photos/960/400", alt: "Landscape", caption: "A caption" },
    normalize: (p) => ({
      src: safeUrl(required(p.src, "src"), { allowData: true, name: "src" }),
      alt: str(p.alt),
      caption: str(p.caption),
      height: int(p.height, 0, 0, 1200, "height"),
      fit: oneOf(p.fit, ["cover", "contain"], "cover", "fit"),
    }),
  },
  list: {
    summary: "Bulleted or numbered list.",
    props: { items: "string[] (Markdown inline allowed)", ordered: "boolean" },
    example: { items: ["First", "Second"], ordered: false },
    normalize: (p) => ({ items: strArr(p.items, "items"), ordered: bool(p.ordered) }),
  },
  table: {
    summary: "Data table.",
    props: { columns: "string[]", rows: "string[][]", caption: "string", striped: "boolean (default true)" },
    example: { columns: ["Name", "Score"], rows: [["Ada", "9"], ["Linus", "7"]] },
    normalize: (p) => {
      if (p.rows !== undefined && !Array.isArray(p.rows)) throw new Error("'rows' must be an array of arrays.");
      return {
        columns: strArr(p.columns, "columns"),
        rows: (p.rows || []).map((r, i) => strArr(r, `rows[${i}]`)),
        caption: str(p.caption),
        striped: bool(p.striped, true),
      };
    },
  },
  chart: {
    summary: "Bar, line or pie chart rendered as SVG. For pie, only the first series is used.",
    props: {
      kind: "bar | line | pie (default bar)",
      title: "string",
      labels: "string[] (x axis / slice labels)",
      series: "[{ name: string, values: number[] }]",
      height: "px, 160-600 (default 280)",
      unit: "string appended to values, e.g. '%'",
    },
    example: { kind: "bar", title: "Visitors", labels: ["Mon", "Tue", "Wed"], series: [{ name: "2026", values: [12, 19, 7] }] },
    normalize: (p) => {
      if (p.series !== undefined && !Array.isArray(p.series)) throw new Error("'series' must be an array.");
      return {
        kind: oneOf(p.kind, ["bar", "line", "pie"], "bar", "kind"),
        title: str(p.title),
        labels: strArr(p.labels, "labels"),
        series: (p.series || []).slice(0, 8).map((s, i) => ({
          name: str(s && s.name, `Series ${i + 1}`),
          values: numArr(s && s.values, `series[${i}].values`),
        })),
        height: int(p.height, 280, 160, 600, "height"),
        unit: str(p.unit),
      };
    },
  },
  stat: {
    summary: "Big number with a label, good for KPI rows (use span 3 or 4).",
    props: { value: "string (required)", label: "string", delta: "string, e.g. '+12%'", trend: "up | down | flat" },
    example: { value: "42k", label: "Monthly users", delta: "+8%", trend: "up" },
    normalize: (p) => ({
      value: required(p.value, "value"),
      label: str(p.label),
      delta: str(p.delta),
      trend: oneOf(p.trend, ["up", "down", "flat"], "flat", "trend"),
    }),
  },
  callout: {
    summary: "Highlighted note box.",
    props: { title: "string", text: "string (Markdown subset)", tone: "info | success | warning | danger" },
    example: { title: "Note", text: "Remember to save.", tone: "info" },
    normalize: (p) => ({ title: str(p.title), text: str(p.text), tone: oneOf(p.tone, ["info", "success", "warning", "danger"], "info", "tone") }),
  },
  quote: {
    summary: "Block quote.",
    props: { text: "string (required)", cite: "string" },
    example: { text: "Simplicity is prerequisite for reliability.", cite: "Edsger W. Dijkstra" },
    normalize: (p) => ({ text: required(p.text, "text"), cite: str(p.cite) }),
  },
  code: {
    summary: "Preformatted code. Shown as text, never run.",
    props: { code: "string", language: "string label" },
    example: { code: "console.log('hi')", language: "js" },
    normalize: (p) => ({ code: str(p.code), language: str(p.language) }),
  },
  button: {
    summary: "Link styled as a button. Opens in a new tab.",
    props: { label: "string (required)", href: "https:// URL (required)", variant: "primary | secondary" },
    example: { label: "Read more", href: "https://example.com", variant: "primary" },
    normalize: (p) => ({
      label: required(p.label, "label"),
      href: safeUrl(required(p.href, "href"), { name: "href" }),
      variant: oneOf(p.variant, ["primary", "secondary"], "primary", "variant"),
    }),
  },
  embed: {
    summary: "Another https:// page in a sandboxed iframe (no access to this page or its tools).",
    props: { url: "https:// URL (required)", height: "px, 100-1200 (default 400)", title: "string" },
    example: { url: "https://www.openstreetmap.org/export/embed.html?bbox=12.4,55.6,12.7,55.75", height: 360, title: "Map" },
    normalize: (p) => ({
      url: safeUrl(required(p.url, "url"), { name: "url", allowSameOrigin: false }),
      height: int(p.height, 400, 100, 1200, "height"),
      title: str(p.title),
    }),
  },
  divider: {
    summary: "Horizontal rule.",
    props: {},
    example: {},
    normalize: () => ({}),
  },
  spacer: {
    summary: "Empty vertical space.",
    props: { height: "px, 8-400 (default 32)" },
    example: { height: 48 },
    normalize: (p) => ({ height: int(p.height, 32, 8, 400, "height") }),
  },
};

export const STYLE_DOC = {
  align: "left | center | right",
  background: "CSS color",
  color: "CSS color (text)",
  padding: "none | sm | md | lg",
  border: "boolean",
  shadow: "boolean",
};

function normalizeStyle(input) {
  const s = input && typeof input === "object" ? input : {};
  const out = {};
  if (s.align) out.align = oneOf(s.align, ["left", "center", "right"], "left", "style.align");
  if (s.background) out.background = color(s.background, "style.background");
  if (s.color) out.color = color(s.color, "style.color");
  if (s.padding) out.padding = oneOf(s.padding, ["none", "sm", "md", "lg"], "md", "style.padding");
  if (s.border !== undefined && s.border !== null) out.border = bool(s.border);
  if (s.shadow !== undefined && s.shadow !== null) out.shadow = bool(s.shadow);
  return out;
}

/** Validate and clean a block. Throws a readable Error on bad input. */
export function normalizeBlock(input) {
  if (!input || typeof input !== "object") throw new Error("Block must be an object.");
  const def = BLOCK_TYPES[input.type];
  if (!def) throw new Error(`Unknown block type '${input.type}'. Use one of: ${Object.keys(BLOCK_TYPES).join(", ")}.`);
  const id = input.id === undefined || input.id === null || input.id === "" ? newId() : String(input.id);
  if (!ID_RE.test(id)) throw new Error("Block 'id' may only use letters, digits, '_' and '-' (max 40).");
  const props = input.props && typeof input.props === "object" ? input.props : {};
  return {
    id,
    type: input.type,
    props: def.normalize(props),
    span: int(input.span, 12, 1, 12, "span"),
    style: normalizeStyle(input.style),
  };
}

// ---------------------------------------------------------------------------
// Theme and custom CSS
// ---------------------------------------------------------------------------

export const DEFAULT_THEME = {
  mode: "light",
  accent: "#4f46e5",
  background: "",
  surface: "",
  text: "",
  font: "sans",
  radius: 12,
  maxWidth: 960,
  density: "normal",
};

export const THEME_DOC = {
  mode: "light | dark",
  accent: "CSS color",
  background: "CSS color ('' = mode default)",
  surface: "CSS color for cards ('' = mode default)",
  text: "CSS color ('' = mode default)",
  font: "sans | serif | mono | rounded",
  radius: "corner radius px, 0-32",
  maxWidth: "page width px, 480-1600",
  density: "compact | normal | airy",
};

export function normalizeTheme(t) {
  const s = { ...DEFAULT_THEME, ...(t || {}) };
  return {
    mode: oneOf(s.mode, ["light", "dark"], "light", "mode"),
    accent: color(s.accent, "accent") || DEFAULT_THEME.accent,
    background: color(s.background, "background"),
    surface: color(s.surface, "surface"),
    text: color(s.text, "text"),
    font: oneOf(s.font, ["sans", "serif", "mono", "rounded"], "sans", "font"),
    radius: int(s.radius, 12, 0, 32, "radius"),
    maxWidth: int(s.maxWidth, 960, 480, 1600, "maxWidth"),
    density: oneOf(s.density, ["compact", "normal", "airy"], "normal", "density"),
  };
}

/**
 * Agent CSS is wrapped in `@scope (#page)` so it can only style the canvas,
 * not the app chrome. We parse it once to make sure it cannot break out of
 * the scope block.
 */
export function normalizeCss(css) {
  const s = str(css);
  if (s.length > 50000) throw new Error("CSS is too long (max 50,000 characters).");
  if (/[<]|@import/i.test(s)) throw new Error("CSS must not contain '<' or @import.");
  if (!s.trim()) return "";
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(scopeCss(s));
  const rules = sheet.cssRules;
  const ok = rules.length === 1 && rules[0].cssText.trim().startsWith("@scope");
  if (!ok) throw new Error("CSS has unbalanced braces. It must stay inside the canvas.");
  return s;
}

export const scopeCss = (css) => (css ? `@scope (#page) {\n${css}\n}` : "");

// ---------------------------------------------------------------------------
// Documents and positions
// ---------------------------------------------------------------------------

export function newDoc(title = "Untitled canvas") {
  const now = Date.now();
  return {
    id: newId("c"),
    title: String(title).slice(0, 200) || "Untitled canvas",
    theme: { ...DEFAULT_THEME },
    css: "",
    blocks: [],
    createdAt: now,
    updatedAt: now,
    undo: [],
    redo: [],
  };
}

export const publicDoc = (d) => ({
  id: d.id,
  title: d.title,
  theme: d.theme,
  css: d.css,
  blocks: d.blocks,
  createdAt: d.createdAt,
  updatedAt: d.updatedAt,
});

export function findIndex(doc, id) {
  const i = doc.blocks.findIndex((b) => b.id === id);
  if (i < 0) throw new Error(`No element with id '${id}'. Call list_elements to see ids.`);
  return i;
}

/** Resolve {index} | {before} | {after} to an index in the list without `movingId`. */
export function resolvePosition(doc, pos, movingId) {
  const ids = doc.blocks.map((b) => b.id).filter((id) => id !== movingId);
  if (!pos || typeof pos !== "object") return ids.length;
  if (pos.before) {
    const i = ids.indexOf(pos.before);
    if (i < 0) throw new Error(`No element with id '${pos.before}'.`);
    return i;
  }
  if (pos.after) {
    const i = ids.indexOf(pos.after);
    if (i < 0) throw new Error(`No element with id '${pos.after}'.`);
    return i + 1;
  }
  if (pos.index !== undefined && pos.index !== null) {
    const n = Math.trunc(Number(pos.index));
    if (!Number.isFinite(n)) throw new Error("'position.index' must be a number.");
    return n < 0 ? Math.max(0, ids.length + 1 + n) : Math.min(n, ids.length);
  }
  return ids.length;
}

const META_KEYS = ["title", "theme", "css"];

/**
 * Apply one operation to `doc` in place and return its inverse.
 * Ops: insert {block, index}, delete {id}, update {block}, move {id, index},
 *      meta {key, value}, replace {value: {title, theme, css, blocks}}.
 */
export function applyOp(doc, op) {
  switch (op.op) {
    case "insert": {
      if (doc.blocks.some((b) => b.id === op.block.id)) throw new Error(`Id '${op.block.id}' is already used.`);
      const i = Math.max(0, Math.min(op.index ?? doc.blocks.length, doc.blocks.length));
      doc.blocks.splice(i, 0, clone(op.block));
      return { op: "delete", id: op.block.id };
    }
    case "delete": {
      const i = findIndex(doc, op.id);
      const [b] = doc.blocks.splice(i, 1);
      return { op: "insert", block: b, index: i };
    }
    case "update": {
      const i = findIndex(doc, op.block.id);
      const old = doc.blocks[i];
      doc.blocks[i] = clone(op.block);
      return { op: "update", block: old };
    }
    case "move": {
      const i = findIndex(doc, op.id);
      const [b] = doc.blocks.splice(i, 1);
      const j = Math.max(0, Math.min(op.index, doc.blocks.length));
      doc.blocks.splice(j, 0, b);
      return { op: "move", id: op.id, index: i };
    }
    case "meta": {
      if (!META_KEYS.includes(op.key)) throw new Error(`Unknown meta key '${op.key}'.`);
      const old = clone(doc[op.key]);
      doc[op.key] = clone(op.value);
      return { op: "meta", key: op.key, value: old };
    }
    case "replace": {
      const old = { title: doc.title, theme: doc.theme, css: doc.css, blocks: doc.blocks };
      Object.assign(doc, clone(op.value));
      return { op: "replace", value: clone(old) };
    }
    default:
      throw new Error(`Unknown operation '${op.op}'.`);
  }
}

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/** Three-way merge of plain objects: undo fields that still hold `after`. */
function mergeBack(current, before, after, label, conflicts) {
  const out = { ...current };
  for (const k of new Set([...Object.keys(before || {}), ...Object.keys(after || {})])) {
    if (same(before?.[k], after?.[k])) continue;
    if (same(current?.[k], after?.[k])) {
      if (before?.[k] === undefined) delete out[k];
      else out[k] = clone(before[k]);
    } else conflicts.push(`${label}.${k} changed again later; kept the newer value.`);
  }
  return out;
}

/**
 * Turn the inverse of an old op into one that fits the current doc, so a
 * revert only undoes what that op changed. Returns null when nothing is left.
 */
export function rebaseInverse(doc, fwd, inv, conflicts) {
  if (fwd.op === "update" && inv.op === "update") {
    const cur = doc.blocks.find((b) => b.id === inv.block.id);
    if (!cur) {
      conflicts.push(`Element '${inv.block.id}' no longer exists.`);
      return null;
    }
    const before = inv.block;
    const after = fwd.block;
    const block = clone(cur);
    for (const k of ["type", "span"]) {
      if (same(before[k], after[k])) continue;
      if (same(cur[k], after[k])) block[k] = before[k];
      else conflicts.push(`${cur.id}.${k} changed again later; kept the newer value.`);
    }
    block.props = mergeBack(cur.props, before.props, after.props, `${cur.id}.props`, conflicts);
    block.style = mergeBack(cur.style, before.style, after.style, `${cur.id}.style`, conflicts);
    return same(block, cur) ? null : { op: "update", block };
  }
  if (fwd.op === "meta" && inv.op === "meta") {
    const cur = doc[inv.key];
    if (inv.key === "theme") {
      const theme = mergeBack(cur, inv.value, fwd.value, "theme", conflicts);
      return same(theme, cur) ? null : { op: "meta", key: "theme", value: theme };
    }
    if (same(cur, fwd.value)) return inv;
    conflicts.push(`${inv.key} changed again later; kept the newer value.`);
    return null;
  }
  return inv;
}

/** Ids of blocks an op touches, for highlighting. */
export const touchedIds = (op) =>
  op.op === "insert" || op.op === "update" ? [op.block.id] : op.op === "move" ? [op.id] : [];

/** Collects ops and their inverses. In lenient mode a failing op is skipped. */
export class Tx {
  constructor(doc, lenient = false) {
    this.doc = doc;
    this.lenient = lenient;
    this.ops = [];
    this.inverses = [];
    this.skipped = [];
  }
  apply(op) {
    try {
      this.inverses.push(applyOp(this.doc, op));
      this.ops.push(op);
      return true;
    } catch (err) {
      if (!this.lenient) throw err;
      this.skipped.push(err.message);
      return false;
    }
  }
  inverse() {
    return this.inverses.slice().reverse();
  }
}

/** Compact one-line description of a block, for lists and change logs. */
export function blockSummary(b) {
  const p = b.props || {};
  const text = p.text || p.value || p.label || p.title || p.caption || p.alt || p.url || p.src || p.code || (p.items || []).join(", ") || (p.columns || []).join(" | ");
  const s = String(text || "").replace(/\s+/g, " ").trim();
  return s.length > 60 ? `${s.slice(0, 57)}...` : s;
}

export function opSummary(op) {
  switch (op.op) {
    case "insert": return `added ${op.block.type} '${blockSummary(op.block) || op.block.id}'`;
    case "delete": return `deleted ${op.id}`;
    case "update": return `updated ${op.block.type} ${op.block.id}`;
    case "move": return `moved ${op.id} to #${op.index}`;
    case "meta": return op.key === "title" ? `renamed to '${op.value}'` : `changed ${op.key}`;
    case "replace": return "replaced whole canvas";
    default: return op.op;
  }
}

export function summarize(ops) {
  if (!ops.length) return "no change";
  if (ops.length === 1) return opSummary(ops[0]);
  return `${opSummary(ops[0])} and ${ops.length - 1} more`;
}

// ---------------------------------------------------------------------------
// Import / export
// ---------------------------------------------------------------------------

export const EXPORT_FORMAT = "webmcp-canvas";

export function toExport(doc) {
  return { format: EXPORT_FORMAT, version: 1, exportedAt: new Date().toISOString(), canvas: { title: doc.title, theme: doc.theme, css: doc.css, blocks: doc.blocks } };
}

/** Validate an export (or a bare {title, blocks, ...} object) for import. */
export function fromExport(data) {
  let obj = data;
  if (typeof obj === "string") {
    try {
      obj = JSON.parse(obj);
    } catch {
      throw new Error("Import is not valid JSON.");
    }
  }
  if (!obj || typeof obj !== "object") throw new Error("Import must be an object.");
  const c = obj.canvas && typeof obj.canvas === "object" ? obj.canvas : obj;
  if (!Array.isArray(c.blocks)) throw new Error("Import needs a 'blocks' array.");
  const seen = new Set();
  const blocks = c.blocks.map((b, i) => {
    try {
      const nb = normalizeBlock(b);
      if (seen.has(nb.id)) nb.id = newId();
      seen.add(nb.id);
      return nb;
    } catch (err) {
      throw new Error(`blocks[${i}]: ${err.message}`);
    }
  });
  return {
    title: str(c.title, "Imported canvas").slice(0, 200),
    theme: normalizeTheme(c.theme),
    css: normalizeCss(c.css),
    blocks,
  };
}
