// Canvas document model: block types, validation, and reversible operations.
// Everything an agent sends passes through these functions before it touches
// the page, so the renderer only ever sees clean, typed data.

import { VISUAL_TYPES } from "./visuals.js";
import { liveTable, normalizeRun, validateConnections, PREFERENCES, CHOICES } from "./connections.js";

export const ID_RE = /^[A-Za-z0-9_-]{1,40}$/;

export function newId(prefix = "b") {
  return `${prefix}_${crypto.randomUUID().slice(0, 13).replace("-", "")}`;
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
  if (v.length > 1000) throw Error("Chart series cannot exceed 1000 values.");
  return v.map((x, i) => {
    if (typeof x === "string" && x.startsWith("=")) return x;
    const n = Number(x);
    if (!Number.isFinite(n)) throw new Error(`'${name}[${i}]' is not a number.`);
    return n;
  });
}

const numberFormats = ["plain", "number", "integer", "percent", "usd", "eur"];
function columnFormats(formats = {}) {
  if (!formats || Array.isArray(formats) || typeof formats !== "object" || Object.keys(formats).length > 128) {
    throw Error("Set formats to an object mapping up to 128 column names to display formats.");
  }
  return Object.fromEntries(Object.entries(formats).map(([name,value]) =>
    [name, oneOf(value, numberFormats, "plain", "formats." + name)]));
}

/** Accepts https URLs (and http on localhost). Optionally data:image URLs. */
export function safeUrl(v, { allowData = false, name = "url", allowSameOrigin = true } = {}) {
  const s = str(v).trim();
  if (!s) return "";
  if (allowData && /^data:image\/(png|jpe?g|gif|webp|svg\+xml)[;,]/i.test(s)) return s;
  const invalid = () => Error(`'${name}' must be an https:// URL` +
    (allowData ? " or a data:image/ URL (PNG, JPEG, GIF, WebP or SVG)." : "."));
  let u;
  try {
    u = new URL(s);
  } catch {
    throw invalid();
  }
  const local = u.hostname === "localhost" || u.hostname === "127.0.0.1";
  if (u.username || u.password || (u.protocol !== "https:" && !(u.protocol === "http:" && local))) {
    throw invalid();
  }
  if (!allowSameOrigin && u.origin === globalThis.location?.origin) {
    throw new Error(`'${name}' must not point at this site.`);
  }
  return u.href;
}

export function isColor(v) {
  const s = String(v);
  if (globalThis.CSS && s.length <= 256 && !/[;{}<>@\\]|(?:url|var|attr|env)\s*\(/i.test(s)) return CSS.supports("color",s);
  if (s.length > 100 || !/^(?:#[\da-f]{3,8}|[a-z]+|(?:rgba?|hsla?|oklch|oklab)\([. +,%/\d-]+\))$/i.test(s)) return false;
  return globalThis.CSS ? CSS.supports("color", s) : /^(?:#(?:[\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})|transparent|white|black|red|blue|green|(?:rgba?|hsla?|oklch|oklab)\(.*\))$/i.test(s);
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
  ...VISUAL_TYPES,
  group: {
    summary: "A section or spatial board. Nest other blocks using their parent field. A top-level frame is a slide.",
    props: { title: "optional visible heading", layout: "grid | board", frame: "boolean" },
    example: { title: "New section", layout: "grid", frame: false },
    normalize: (p) => ({ title: str(p.title), layout: oneOf(p.layout, ["grid", "board"], "grid", "layout"), frame: bool(p.frame) }),
  },
  control: {
    summary: "Live input. Reference its id in a formula or filter.",
    props: { label: "string", kind: "slider | number | select | toggle | date", value: "number, boolean, ISO date or selected string", min: "number", max: "number", step: "positive number", options: "string[] for select", unit: "suffix" },
    example: { label: "Visitors", kind: "slider", value: 40, min: 0, max: 100, step: 1 },
    normalize: (p) => {
      const kind = oneOf(p.kind, ["slider", "number", "select", "toggle", "date"], "slider", "kind");
      const out = { label: str(p.label), kind, unit: str(p.unit) };
      if (p.preference) {
        out.preference = oneOf(p.preference,PREFERENCES,"","preference");
        const type = ["themePreset","searchEngine"].includes(p.preference) ? "select" : "toggle";
        if (kind!==type) throw Error("Use a "+type+" for "+p.preference+".");
      }
      if (kind === "select") {
        out.options = strArr(p.options, "options");
        if (out.preference && out.options.some(v=>!CHOICES[out.preference].includes(v)))
          throw Error("Use supported options for "+out.preference+".");
        out.value = str(p.value, out.options[0]);
        if (!out.options.length || !out.options.includes(out.value)) throw Error("Choose a value from the list of options.");
        if (p.swatches) {
          if (!Array.isArray(p.swatches) || p.swatches.length!==out.options.length || p.swatches.length>24)
            throw Error("Supply one color per option for up to 24 choices.");
          out.swatches=p.swatches.map(v=>color(required(v,"swatch"),"swatch"));
        }
        if (p.labels) {
          out.labels=strArr(p.labels,"labels");
          if (out.labels.length!==out.options.length) throw Error("Supply one display label per option.");
        }
      } else if (kind === "toggle") {
        if (p.value != null && ![true, false, "true", "false"].includes(p.value)) throw Error("Toggle value must be boolean.");
        out.value = bool(p.value);
      } else if (kind === "date") {
        out.value = str(p.value);
        if (!/^\d{4}-\d{2}-\d{2}$/.test(out.value) || !Number.isFinite(Date.parse(out.value)) || new Date(out.value).toISOString().slice(0,10) !== out.value) throw Error("Use a valid YYYY-MM-DD date.");
      } else {
        const slider = kind === "slider";
        const min = num(p.min, slider ? 0 : -1e15, -1e15, 1e15, "min");
        const max = num(p.max, slider ? 100 : 1e15, -1e15, 1e15, "max");
        const step = num(p.step, 1, -1e15, 1e15, "step");
        const value = Number(p.value ?? Math.max(min, Math.min(0, max)));
        if (min >= max || step <= 0 || !Number.isFinite(value) || value < min || value > max) throw Error("Use min < max, positive step and a numeric value within range.");
        if (slider) {
          const steps = (value-min)/step;
          if (!Number.isFinite(steps) || Math.abs(steps-Math.round(steps)) > 1e-8)
            throw Error("Slider value must be min plus a whole number of steps. Adjust value or step.");
        }
        Object.assign(out, { value, min, max, step });
      }
      return out;
    },
  },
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
    example: { src: "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 640 160'%3E%3Cpath fill='%23d2e8fc' d='M0 0H640V160H0z'/%3E%3Ccircle fill='%23f8bd4f' cx='438' cy='73' r='45'/%3E%3Cpath fill='%232d5254' d='M0 47L330 140 640 56V160H0Z'/%3E%3C/svg%3E", alt: "A sun setting behind hills", caption: "" },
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
    props: { columns: "string[]", rows: "scalar[][]", caption: "string", striped: "boolean", source: "optional table id for a linked view", filter: "row expression, e.g. Region == region", computed: "array of {name,formula}", collapsed: "boolean", formats: "column name → plain | number | integer | percent | usd | eur, e.g. {Net:'eur'}" },
    example: { columns: ["Name", "Score"], rows: [["Ada", "9"], ["Linus", "7"]] },
    normalize: (p) => {
      if (p.rows !== undefined && !Array.isArray(p.rows)) throw new Error("'rows' must be an array of arrays.");
      return {
        columns: strArr(p.columns, "columns"),
        rows: (p.rows || []).map((r, i) => {
          if (!Array.isArray(r) || r.length > 128 || r.some(v => !(v == null || typeof v === "string" || typeof v === "boolean" || Number.isFinite(v)))) throw Error("Invalid table row " + i + ". Expected at most 128 scalar cells.");
          return r.slice();
        }),
        source: str(p.source), filter: str(p.filter), collapsed: bool(p.collapsed),
        formats: columnFormats(p.formats),
        computed: (p.computed ?? []).map(c => ({ name: required(c.name, "name"), formula: required(c.formula, "formula") })),
        caption: str(p.caption),
        striped: bool(p.striped, true),
        ...(p.live && liveTable(p)),
      };
    },
  },
  chart: {
    summary: "Chart from inline series or a linked table. For pie only the first series is used.",
    props: {
      kind: "bar | line | pie | area | scatter | stacked",
      source: "optional table id", x: "label column", y: "value column names, string[]", aggregate: "none | sum | mean | count", target: "optional select control id for click to filter",
      title: "string",
      labels: "string[] (x axis / slice labels)",
      colors: "Map exact labels to CSS colours for pie slices and single-series bars, e.g. {Atlas:'#b45309'}. Keys stay with labels through filtering.",
      series: "[{ name, values: (number or =formula)[], color? }]",
      height: "px, 160-600 (default 280)",
      unit: "string appended to values, e.g. '%'",
    },
    example: { kind: "bar", title: "Visitors", labels: ["Mon", "Tue", "Wed"], series: [{ name: "2026", values: [12, 19, 7] }] },
    normalize: (p) => {
      if (p.series != null && (!Array.isArray(p.series) || p.series.length > 8)) throw Error("Use up to eight series.");
      if (p.labels?.length > 1000 || p.y?.length > 8) throw Error("Use at most 1000 labels and eight value columns.");
      const palette = p.colors === undefined ? {} : p.colors;
      if (!palette || typeof palette !== "object" || Array.isArray(palette) || Object.keys(palette).length > 1000)
        throw Error("Set colors to an object mapping up to 1000 chart labels to CSS colours.");
      const colors = Object.fromEntries(Object.entries(palette).map(([label,value]) =>
        [label,color(value,"colors." + label)]).filter(([,value])=>value));
      return {
        kind: oneOf(p.kind, ["bar", "line", "pie", "area", "scatter", "stacked"], "bar", "kind"),
        ...(Object.keys(colors).length && {colors}),
        title: str(p.title),
        labels: strArr(p.labels, "labels"),
        source: str(p.source), x: str(p.x), y: strArr(p.y, "y"), target: str(p.target),
        aggregate: oneOf(p.aggregate, ["none", "sum", "mean", "count"], "none", "aggregate"),
        series: (p.series || []).slice(0, 8).map((s, i) => ({
          name: str(s && s.name, `Series ${i + 1}`),
          color: color(s?.color, "series color"),
          values: numArr(s && s.values, `series[${i}].values`),
        })),
        height: int(p.height, 280, 160, 600, "height"),
        unit: str(p.unit),
      };
    },
  },
  stat: {
    summary: "Big number with a label, good for KPI rows (use span 3 or 4).",
    props: { value: "string or =expression", format: "plain | number | integer | percent | usd | eur", prefix: "string", suffix: "string", label: "string", delta: "string, e.g. '+12%'", trend: "up | down | flat or =expression returning a signed number or one of these words" },
    example: { value: "42k", label: "Monthly users", delta: "+8%", trend: "up" },
    normalize: (p) => ({
      value: required(p.value, "value"),
      format: oneOf(p.format, numberFormats, "plain", "format"),
      prefix: str(p.prefix), suffix: str(p.suffix),
      label: str(p.label),
      delta: str(p.delta),
      trend: typeof p.trend === "string" && p.trend.startsWith("=") ? p.trend : oneOf(p.trend, ["up", "down", "flat"], "flat", "trend"),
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
    summary: "Link or Ternlet action. Use href or run.",
    props: { label: "string (required)", href: "https:// URL (required)", variant: "primary | secondary" },
    example: { label: "Read more", href: "https://example.com", variant: "primary" },
    normalize: (p) => ({
      label: required(p.label, "label"),
      ...(p.run ? {run:normalizeRun(p.run)} : {href:safeUrl(required(p.href, "href"), { name: "href" })}),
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

BLOCK_TYPES.table.props.live = "Browser source and row actions. See canvas_guide topic connections.";
BLOCK_TYPES.button.props.run = "Browser action instead of href. See canvas_guide topic connections.";
BLOCK_TYPES.control.props.preference = PREFERENCES.join(" | ");
BLOCK_TYPES.control.props.swatches = "Select only. One CSS color per option for up to 24 choices.";
BLOCK_TYPES.control.props.labels = "Select only. Optional display labels, one per option.";

export const STYLE_DOC = {
  size: "text size in px (10–120)", weight: "100–900", font: "sans | serif | mono | rounded",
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
  if (s.size != null) out.size = int(s.size, 16, 10, 120, "size");
  if (s.weight != null) out.weight = int(s.weight, 400, 100, 900, "weight");
  if (s.font) out.font = oneOf(s.font, ["sans", "serif", "mono", "rounded"], "sans", "font");
  if (s.align) out.align = oneOf(s.align, ["left", "center", "right"], "left", "style.align");
  if (s.background) out.background = color(s.background, "style.background");
  if (s.color) out.color = color(s.color, "style.color");
  if (s.padding) out.padding = oneOf(s.padding, ["none", "sm", "md", "lg"], "md", "style.padding");
  if (s.border !== undefined && s.border !== null) out.border = bool(s.border);
  if (s.shadow !== undefined && s.shadow !== null) out.shadow = bool(s.shadow);
  return out;
}

/** Validate and clean a block. Throws a readable Error on bad input. */
export function normalizeBox(box) {
  return { x: int(box.x, 0, 0, 11, "x"), y: int(box.y, 0, 0, 200, "y"), h: int(box.h, 4, 1, 80, "h") };
}

export function normalizeBlock(input) {
  if (!input || typeof input !== "object") throw new Error("Block must be an object.");
  const def = BLOCK_TYPES[input.type];
  if (typeof input.type !== "string" || !Object.hasOwn(BLOCK_TYPES, input.type)) throw new Error(`Unknown block type '${input.type}'. Use one of: ${Object.keys(BLOCK_TYPES).join(", ")}.`);
  const id = input.id === undefined || input.id === null || input.id === "" ? newId() : String(input.id);
  if (!ID_RE.test(id)) throw new Error("Block 'id' may only use letters, digits, '_' and '-' (max 40).");
  const props = input.props && typeof input.props === "object" ? input.props : {};
  return {
    id,
    type: input.type,
    parent: str(input.parent),
    ...(input.box && { box: normalizeBox(input.box) }),
    props: { ...def.normalize(props), ...(props.literal === true ? { literal: true } : {}),
      ...(props.when ? {when:required(props.when,"when")} : {}) },
    span: int(input.span, 12, 1, 12, "span"),
    style: normalizeStyle(input.style),
  };
}

// ---------------------------------------------------------------------------
// Theme and custom CSS
// ---------------------------------------------------------------------------

export const DEFAULT_THEME = {
  mode: "light",
  accent: "#3756dd",
  background: "",
  surface: "",
  text: "",
  font: "sans",
  radius: 10,
  maxWidth: 1080,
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

// Scoping alone doesn't exclude page overlays, global rules or remote URLs.
const CUSTOM_STYLE = new Set("color background-color font-family font-weight font-style font-size letter-spacing line-height text-align text-transform text-decoration text-decoration-color text-wrap border border-color border-width border-style border-radius padding padding-inline padding-block margin margin-block margin-inline gap".split(" "));

export function normalizeCss(css) {
  const s = str(css).trim();
  if (!s) return "";
  if (s.length > 50000 || /[<>@\\]|\/\*|url\s*\(|var\s*\(|attr\s*\(|!important/i.test(s)) throw Error("Use simple scoped typography, spacing and color rules only.");
  if (!globalThis.CSSStyleSheet) throw Error("CSS checking requires a browser.");
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(s);
  if (!sheet.cssRules.length || !s.endsWith("}")) throw Error("Invalid CSS rule.");
  for (const rule of sheet.cssRules) {
    if (!rule.selectorText || rule.cssRules?.length || !rule.style.length || /:has\(|::|:host|:scope/i.test(rule.selectorText)) throw Error("Use simple selectors inside the page.");
    for (const key of rule.style) {
      if (!CUSTOM_STYLE.has(key) || rule.style.getPropertyPriority(key)) throw Error("Unsupported CSS property " + key + ".");
    }
  }
  return [...sheet.cssRules].map(rule => rule.cssText).join("\n");
}

// Legacy files keep their original CSS for round-tripping, even if disabled.
export function scopeCss(css) {
  if (!css) return "";
  try { return "@scope (#page) {\n" + normalizeCss(css) + "\n}"; }
  catch { return ""; }
}

// ---------------------------------------------------------------------------
// Documents and positions
// ---------------------------------------------------------------------------

export function newDoc(title = "Untitled canvas") {
  const now = Date.now();
  return {
    version: 2,
    threads: [],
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
  threads: d.threads,
  title: d.title,
  theme: d.theme,
  css: d.css,
  blocks: d.blocks,
  createdAt: d.createdAt,
  updatedAt: d.updatedAt,
});

export function findIndex(doc, id) {
  const i = doc.blocks.findIndex((b) => b.id === id);
  if (i < 0) throw new Error(`No element with id '${id}'. Call canvas_inspect to see ids.`);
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

const META_KEYS = ["title", "theme", "css", "threads"];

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
      const old = contentOf(doc);
      Object.assign(doc, { threads: [] }, clone(op.value));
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
    if (k === "rows" && before.rows?.length === after.rows?.length && current.rows?.length === after.rows?.length &&
        same(current.columns,after.columns) && same(before.columns,after.columns) && !same(current.rows,after.rows)) {
      // Row identity is positional. Never revert an edited or reordered row
      // unless it still matches the complete value written by this change.
      let kept = 0;
      out.rows = current.rows.map((row,i)=>{
        if (same(before.rows[i],after.rows[i])) return row;
        if (same(row,after.rows[i])) return before.rows[i];
        kept++;
        return row;
      });
      if (kept) conflicts.push("Kept " + kept + " rows changed after this edit.");
      continue;
    }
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
export function rebaseInverse(doc, fwd, inv, conflicts, anchors) {
  if (fwd.op === "replace" && !same(contentOf(doc), fwd.value)) {
    conflicts.push("The document has changed since replacement. Use a snapshot or make a copy.");
    return null;
  }
  if (fwd.op === "insert") {
    const cur = doc.blocks.find(b => b.id === inv.id);
    if (!same(cur, fwd.block) || doc.blocks.some(b => b.parent === inv.id) || doc.threads.some(t => t.target === inv.id)) {
      conflicts.push("Kept missing, changed or referenced element " + inv.id + ".");
      return null;
    }
  }
  if (fwd.op === "move") {
    const ids = doc.blocks.map(b=>b.id), current = ids.indexOf(fwd.id);
    if (current < 0 || anchors?.conflict) {
      conflicts.push("Kept the later move or removal of " + fwd.id + ".");
      return null;
    }
    ids.splice(current,1);
    const left = ids.indexOf(anchors?.left), right = ids.indexOf(anchors?.right);
    if (left < 0 && right < 0 || right >= 0 && left >= right) {
      conflicts.push("Cannot locate the original neighbors of " + fwd.id + ".");
      return null;
    }
    const index = right >= 0 ? right : left + 1;
    return index === current ? null : {...inv,index};
  }
  if (fwd.op === "update" && inv.op === "update") {
    const cur = doc.blocks.find((b) => b.id === inv.block.id);
    if (!cur) {
      conflicts.push(`Element '${inv.block.id}' no longer exists.`);
      return null;
    }
    const before = inv.block;
    const after = fwd.block;
    const block = clone(cur);
    if (cur.type !== after.type || (before.type !== after.type && !same(cur.props, after.props))) {
      conflicts.push("Kept changes to " + cur.id + " after type change.");
      return null;
    }
    for (const k of ["type", "span", "parent", "box"]) {
      if (same(before[k], after[k])) continue;
      if (same(cur[k], after[k])) block[k] = before[k];
      else conflicts.push(`${cur.id}.${k} changed again later; kept the newer value.`);
    }
    block.props = mergeBack(cur.props, before.props, after.props, `${cur.id}.props`, conflicts);
    block.style = mergeBack(cur.style, before.style, after.style, `${cur.id}.style`, conflicts);
    if (same(block,cur)) return null;
    try {
      return { op:"update", block:normalizeBlock(block) };
    } catch (error) {
      conflicts.push("Kept " + cur.id + " because the earlier settings conflict with newer edits. " + error.message);
      return null;
    }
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
  const text = p.text || p.label || p.title || p.caption || p.alt || (p.src?.startsWith("data:") ? "Embedded image" : p.src) || p.url || p.code ||
    (p.items || []).map(x=>x.title || x.label || x).join(", ") || (p.columns || []).join(" | ") || (p.value == null ? "" : String(p.value));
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

export function contentOf({ title, theme, css, blocks, threads = [] }) {
  return { title, theme, css, blocks, threads };
}

export function toExport(doc) {
  return { format: EXPORT_FORMAT, version: 2, exportedAt: new Date().toISOString(), canvas: contentOf(doc) };
}

export function cleanThread(t) {
  if (!ID_RE.test(t.id || "")) throw Error("A note needs a stable id.");
  return {
    id: String(t.id), text: required(t.text, "note").slice(0, 4000), target: str(t.target),
    actor: ["agent","example"].includes(t.actor) ? t.actor : "user", at: Number(t.at) || 0, resolved: bool(t.resolved),
    ...(!t.region ? {} : { region: { ...normalizeBox(t.region), w: int(t.region.w, 4, 1, 12, "region width") } }),
    ...(t.quote ? { quote: str(t.quote).slice(0, 500) } : {}),
    replies: (t.replies || []).map(r => ({
      actor: r.actor === "agent" ? "agent" : "user", text: required(r.text, "reply").slice(0, 4000), at: Number(r.at) || 0,
    })),
  };
}

export function validateTree(doc, report = message => { throw Error(message); }) {
  if (doc.blocks.length > 2000) throw Error("Use up to 2,000 elements per document.");
  const byId = new Map(doc.blocks.map(b => [b.id, b]));
  if (byId.size !== doc.blocks.length) throw Error("Every element needs a unique id.");
  validateConnections(doc,byId,report);
  if (new Set(doc.threads.map(t => t.id)).size !== doc.threads.length) throw Error("Duplicate note id.");
  let cells = 0;
  for (const block of doc.blocks) {
    let b = block;
    for (let depth = 1; b.parent; depth++) {
      if (depth > 8) {
        report("Circular group or nesting deeper than 8 levels at " + block.id + ".", block.id);
        break;
      }
      const parent = byId.get(b.parent);
      if (parent?.type !== "group") {
        if (block === b) report("Missing group '" + b.parent + "' for " + b.id + ".", b.id);
        break;
      }
      if (block === b && parent.props.layout === "board" && b.box && b.box.x + b.span > 12)
        report("Block " + b.id + " extends beyond the board. Use box.x + span ≤ 12.", b.id);
      b = parent;
    }
    if (block.type === "table") {
      const { columns, rows, computed = [] } = block.props;
      if (rows.length > 10000 || columns.length + computed.length > 128) report("Tables support 10,000 rows and 128 columns.", block.id);
      for (const r of rows) cells += Math.max(r.length, columns.length) + computed.length;
    }
  }
  if (cells > 150000) throw Error("Use up to 150,000 cells.");
  if (new TextEncoder().encode(JSON.stringify(contentOf(doc))).length > 8 * 1024 * 1024) throw Error("Document exceeds 8 MiB.");
  return doc;
}

function readBlock(b, version) {
  const block = normalizeBlock(b);
  if (version === 1 && (block.props.text?.includes("{{") || (b.type === "stat" && block.props.value.startsWith("=")))) {
    block.props.literal = true;
  }
  return block;
}

// Upgrade only the old operations. Reinterpreting an entire mixed document
// as v1 would turn independent, later v2 formulas into plain text on revert.
export function migrateChange(c) {
  if (c.version) return c;
  function upgrade(op) {
    if (op.block) return {...op,block:readBlock(op.block,1)};
    if (op.op === "replace") return {...op,value:fromExport({version:1,canvas:op.value})};
    return op;
  }
  return {...c,version:2,ops:c.ops.map(upgrade),inverse:c.inverse.map(upgrade)};
}

export function fromExport(data) {
  let obj = data;
  if (typeof obj === "string") {
    if (obj.length > 16 * 1024 * 1024) throw Error("File too large.");
    try { obj = JSON.parse(obj); } catch { throw Error("Import is not valid JSON."); }
  }
  if (!obj || typeof obj !== "object") throw Error("Import must be an object.");
  if (obj.format && obj.format !== EXPORT_FORMAT) throw Error("Unknown document format.");
  if (obj.version != null && ![1, 2].includes(obj.version)) throw Error("Unsupported version. Try a newer Canvas.");
  const c = obj.canvas ?? obj;
  if (!Array.isArray(c.blocks)) throw Error("Import needs a 'blocks' array.");
  const blocks = c.blocks.map((b, i) => {
    try { return readBlock(b,obj.version); }
    catch (err) { throw Error("blocks[" + i + "]: " + err.message); }
  });
  return validateTree({
    title: str(c.title, "Imported canvas").slice(0, 200),
    theme: normalizeTheme(c.theme),
    css: str(c.css),
    blocks,
    threads: (c.threads || []).map(cleanThread),
  });
}

// Read migrations are non-destructive. The first successful edit writes v2
// under the same id without rebuilding history, timestamps or snapshots.
export function migrate(doc) {
  if (!doc) return null;
  return { ...doc, ...fromExport({ version: doc.version || 1, canvas: doc }), version: 2, undo: doc.undo || [], redo: doc.redo || [] };
}
