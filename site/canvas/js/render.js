// Renders a canvas document to DOM. Builds nodes with textContent and
// setAttribute only: agent text is never parsed as HTML.

import { scopeCss, safeUrl } from "./model.js";

const SVG_NS = "http://www.w3.org/2000/svg";

function el(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === "class") node.className = v;
    else if (k === "text") node.textContent = v;
    else node.setAttribute(k, v === true ? "" : String(v));
  }
  for (const c of children.flat()) if (c) node.append(c);
  return node;
}

function svg(tag, attrs = {}, ...children) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === "text") node.textContent = v;
    else node.setAttribute(k, String(v));
  }
  for (const c of children.flat()) if (c) node.append(c);
  return node;
}

// --- Markdown subset -------------------------------------------------------

const INLINE_RE = /(\*\*[^*]+\*\*|\*[^*\s][^*]*\*|`[^`]+`|\[[^\]]+\]\([^)\s]+\))/g;

export function inline(text) {
  const frag = document.createDocumentFragment();
  let last = 0;
  for (const m of String(text).matchAll(INLINE_RE)) {
    if (m.index > last) frag.append(text.slice(last, m.index));
    const t = m[0];
    if (t.startsWith("**")) frag.append(el("strong", { text: t.slice(2, -2) }));
    else if (t.startsWith("`")) frag.append(el("code", { text: t.slice(1, -1) }));
    else if (t.startsWith("[")) {
      const [, label, href] = t.match(/^\[([^\]]+)\]\(([^)\s]+)\)$/);
      let url = "";
      try {
        url = safeUrl(href);
      } catch {
        url = "";
      }
      frag.append(url ? el("a", { href: url, target: "_blank", rel: "noopener noreferrer", text: label }) : label);
    } else frag.append(el("em", { text: t.slice(1, -1) }));
    last = m.index + t.length;
  }
  if (last < text.length) frag.append(text.slice(last));
  return frag;
}

export function markdown(text) {
  const frag = document.createDocumentFragment();
  const paras = String(text || "").replace(/\r\n/g, "\n").split(/\n\s*\n/);
  for (const para of paras) {
    const lines = para.split("\n").filter((l) => l.trim() !== "");
    if (!lines.length) continue;
    if (lines.every((l) => /^\s*[-*] /.test(l))) {
      frag.append(el("ul", {}, lines.map((l) => el("li", {}, inline(l.replace(/^\s*[-*] /, ""))))));
    } else if (lines.every((l) => /^\s*\d+[.)] /.test(l))) {
      frag.append(el("ol", {}, lines.map((l) => el("li", {}, inline(l.replace(/^\s*\d+[.)] /, ""))))));
    } else if (lines.length === 1 && /^#{1,3} /.test(lines[0])) {
      frag.append(el("h4", {}, inline(lines[0].replace(/^#{1,3} /, ""))));
    } else {
      const p = el("p");
      lines.forEach((l, i) => {
        if (i) p.append(el("br"));
        p.append(inline(l));
      });
      frag.append(p);
    }
  }
  return frag;
}

// --- Charts ----------------------------------------------------------------

const fmt = (n, unit) => `${Number.isInteger(n) ? n : n.toFixed(1)}${unit || ""}`;

function niceStep(raw) {
  if (raw <= 0) return 1;
  const p = 10 ** Math.floor(Math.log10(raw));
  return [1, 2, 2.5, 5, 10].map((m) => m * p).find((m) => m >= raw - 1e-9);
}

function chart(p) {
  const W = 640;
  const H = p.height;
  const wrap = el("figure", { class: "cv-chart" });
  if (p.title) wrap.append(el("figcaption", { text: p.title }));
  const series = p.series.filter((s) => s.values.length);
  if (!series.length) {
    wrap.append(el("div", { class: "cv-empty-note", text: "No data yet." }));
    return wrap;
  }
  const root = svg("svg", { viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": p.title || `${p.kind} chart` });

  if (p.kind === "pie") {
    const vals = series[0].values.map((v) => Math.max(0, v));
    const total = vals.reduce((a, b) => a + b, 0) || 1;
    const r = H / 2 - 12;
    const cx = W / 2;
    const cy = H / 2;
    let a0 = -Math.PI / 2;
    vals.forEach((v, i) => {
      const a1 = a0 + (v / total) * Math.PI * 2;
      const large = a1 - a0 > Math.PI ? 1 : 0;
      const d = vals.filter((x) => x > 0).length === 1 && v > 0
        ? `M ${cx - r} ${cy} a ${r} ${r} 0 1 0 ${2 * r} 0 a ${r} ${r} 0 1 0 ${-2 * r} 0`
        : `M ${cx} ${cy} L ${cx + r * Math.cos(a0)} ${cy + r * Math.sin(a0)} A ${r} ${r} 0 ${large} 1 ${cx + r * Math.cos(a1)} ${cy + r * Math.sin(a1)} Z`;
      root.append(svg("path", { d, class: `cv-c${i % 8}`, stroke: "var(--cv-surface)", "stroke-width": 2 }, svg("title", { text: `${p.labels[i] ?? i + 1}: ${fmt(v, p.unit)}` })));
      a0 = a1;
    });
    wrap.append(root, legend(vals.map((_, i) => p.labels[i] ?? `#${i + 1}`)));
    return wrap;
  }

  const L = 44, R = 12, T = 12, B = 28;
  const all = series.flatMap((s) => s.values);
  const lo = Math.min(0, ...all);
  const hi = Math.max(0, ...all);
  const step = niceStep((hi - lo) / 4);
  const min = Math.floor(lo / step) * step;
  const max = Math.max(min + step, Math.ceil(hi / step) * step);
  const ticks = Math.round((max - min) / step);
  const n = Math.max(p.labels.length, ...series.map((s) => s.values.length));
  const y = (v) => T + (H - T - B) * (1 - (v - min) / (max - min));
  const band = (W - L - R) / n;

  for (let k = 0; k <= ticks; k++) {
    const v = min + step * k;
    root.append(svg("line", { x1: L, x2: W - R, y1: y(v), y2: y(v), class: "cv-grid" }));
    root.append(svg("text", { x: L - 6, y: y(v) + 4, "text-anchor": "end", class: "cv-axis", text: fmt(v, p.unit) }));
  }
  for (let i = 0; i < n; i++) {
    if (p.labels[i] === undefined) continue;
    root.append(svg("text", { x: L + band * (i + 0.5), y: H - 8, "text-anchor": "middle", class: "cv-axis", text: p.labels[i] }));
  }

  if (p.kind === "bar") {
    const bw = (band * 0.7) / series.length;
    series.forEach((s, si) =>
      s.values.forEach((v, i) => {
        const x = L + band * i + band * 0.15 + bw * si;
        root.append(svg("rect", { x, y: Math.min(y(v), y(0)), width: Math.max(1, bw - 2), height: Math.abs(y(v) - y(0)), rx: 3, class: `cv-c${si % 8}` }, svg("title", { text: `${s.name} · ${p.labels[i] ?? i + 1}: ${fmt(v, p.unit)}` })));
      }),
    );
  } else {
    series.forEach((s, si) => {
      const pts = s.values.map((v, i) => [L + band * (i + 0.5), y(v)]);
      root.append(svg("polyline", { points: pts.map((q) => q.join(",")).join(" "), fill: "none", "stroke-width": 2.5, class: `cv-s${si % 8}` }));
      pts.forEach(([px, py], i) => root.append(svg("circle", { cx: px, cy: py, r: 3.5, class: `cv-c${si % 8}` }, svg("title", { text: `${s.name} · ${p.labels[i] ?? i + 1}: ${fmt(s.values[i], p.unit)}` }))));
    });
  }
  wrap.append(root);
  if (series.length > 1) wrap.append(legend(series.map((s) => s.name)));
  return wrap;
}

function legend(names) {
  return el("div", { class: "cv-legend" }, names.map((n, i) => el("span", {}, el("i", { class: `cv-c${i % 8}` }), n)));
}

// --- Blocks ----------------------------------------------------------------

const RENDERERS = {
  heading: (p) => el("header", { class: "cv-heading" }, p.eyebrow && el("div", { class: "cv-eyebrow", text: p.eyebrow }), el(`h${p.level}`, {}, inline(p.text))),
  text: (p) => el("div", { class: "cv-text" }, markdown(p.text)),
  image: (p) =>
    el("figure", { class: "cv-image" },
      el("img", { src: p.src, alt: p.alt, loading: "lazy", referrerpolicy: "no-referrer", style: p.height ? `height:${p.height}px;object-fit:${p.fit}` : null }),
      p.caption && el("figcaption", { text: p.caption })),
  list: (p) => el(p.ordered ? "ol" : "ul", { class: "cv-list" }, p.items.map((i) => el("li", {}, inline(i)))),
  table: (p) =>
    el("div", { class: "cv-table-wrap" },
      el("table", { class: p.striped ? "cv-table striped" : "cv-table" },
        p.caption && el("caption", { text: p.caption }),
        p.columns.length && el("thead", {}, el("tr", {}, p.columns.map((c) => el("th", {}, inline(c))))),
        el("tbody", {}, p.rows.map((r) => el("tr", {}, r.map((c) => el("td", {}, inline(c)))))))),
  chart,
  stat: (p) =>
    el("div", { class: "cv-stat" },
      el("div", { class: "cv-stat-value", text: p.value }),
      p.label && el("div", { class: "cv-stat-label", text: p.label }),
      p.delta && el("div", { class: `cv-stat-delta ${p.trend}`, text: `${p.trend === "up" ? "▲ " : p.trend === "down" ? "▼ " : ""}${p.delta}` })),
  callout: (p) => el("aside", { class: `cv-callout ${p.tone}` }, p.title && el("strong", { text: p.title }), el("div", {}, markdown(p.text))),
  quote: (p) => el("blockquote", { class: "cv-quote" }, el("p", {}, inline(p.text)), p.cite && el("cite", { text: p.cite })),
  code: (p) => el("pre", { class: "cv-code", "data-lang": p.language || null }, el("code", { text: p.code })),
  button: (p) => el("a", { class: `cv-button ${p.variant}`, href: p.href, target: "_blank", rel: "noopener noreferrer", text: p.label }),
  embed: (p) =>
    el("iframe", {
      class: "cv-embed",
      src: p.url,
      title: p.title || "Embedded page",
      height: p.height,
      loading: "lazy",
      referrerpolicy: "no-referrer",
      // Cross-origin only (same-origin URLs are refused in the model), so
      // allow-same-origin keeps the embed working without reaching this page.
      sandbox: "allow-scripts allow-same-origin allow-popups allow-forms",
    }),
  divider: () => el("hr", { class: "cv-divider" }),
  spacer: (p) => el("div", { class: "cv-spacer", style: `height:${p.height}px` }),
};

function blockNode(b) {
  const s = b.style || {};
  const classes = ["cv-block", `cv-${b.type}-block`];
  if (s.padding) classes.push(`pad-${s.padding}`);
  if (s.border) classes.push("bordered");
  if (s.shadow) classes.push("shadowed");
  if (s.background) classes.push("filled");
  const style = [`--span:${b.span}`];
  if (s.align) style.push(`text-align:${s.align}`);
  if (s.background) style.push(`background:${s.background}`);
  if (s.color) style.push(`color:${s.color}`);
  return el("section", { class: classes.join(" "), "data-id": b.id, "data-type": b.type, style: style.join(";") }, RENDERERS[b.type](b.props));
}

const FONTS = {
  sans: 'system-ui, -apple-system, "Segoe UI", Roboto, sans-serif',
  serif: 'Georgia, "Iowan Old Style", "Times New Roman", serif',
  mono: '"Cascadia Code", ui-monospace, Consolas, monospace',
  rounded: '"Segoe UI Variable Display", ui-rounded, "Nunito", system-ui, sans-serif',
};

export function themeStyle(t) {
  const v = [`--cv-accent:${t.accent}`, `--cv-font:${FONTS[t.font]}`, `--cv-radius:${t.radius}px`, `--cv-maxw:${t.maxWidth}px`];
  if (t.background) v.push(`--cv-bg:${t.background}`);
  if (t.surface) v.push(`--cv-surface:${t.surface}`);
  if (t.text) v.push(`--cv-text:${t.text}`);
  return v.join(";");
}

/** Render `doc` into `page`. Ids in `flash` get a short highlight. */
export function renderDoc(page, styleEl, doc, flash = new Set()) {
  page.setAttribute("style", themeStyle(doc.theme));
  page.dataset.mode = doc.theme.mode;
  page.dataset.density = doc.theme.density;
  styleEl.textContent = scopeCss(doc.css);
  const grid = el("div", { class: "cv-grid-root" }, doc.blocks.map(blockNode));
  page.replaceChildren(grid);
  for (const id of flash) {
    const n = grid.querySelector(`[data-id="${CSS.escape(id)}"]`);
    if (n) {
      n.classList.add("cv-flash");
      n.addEventListener("animationend", () => n.classList.remove("cv-flash"), { once: true });
    }
  }
}
