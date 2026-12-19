// Shared by the editor and the portable reader. Only DOM text nodes, never
// arbitrary HTML, are produced from the document or calculated values.
import { scopeCss, safeUrl, blockSummary } from "./model.js";
import { visual } from "./visuals.js";
import { calculate, formatted } from "./calc.js";

export function el(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === "class") node.className = v;
    else if (k === "text") node.textContent = v;
    else node.setAttribute(k, v === true ? "" : String(v));
  }
  for (const c of children.flat()) if (c || c === 0) node.append(c);
  return node;
}

// --- Markdown subset -------------------------------------------------------

const INLINE_RE = /(\*\*[^*]+\*\*|\*[^*\s][^*]*\*|`[^`]+`|\[[^\[\]]+\]\()/g;

export function inline(text) {
  const frag = document.createDocumentFragment();
  let last = 0;
  const pattern = new RegExp(INLINE_RE);
  let m;
  while ((m = pattern.exec(text))) {
    if (m.index > last) frag.append(text.slice(last, m.index));
    const t = m[0];
    if (t.startsWith("**")) frag.append(el("strong", { text: t.slice(2, -2) }));
    else if (t.startsWith("`")) frag.append(el("code", { text: t.slice(1, -1) }));
    else if (t.startsWith("[")) {
      // Consume the entire balanced destination, even when it is rejected.
      const start = m.index + t.length;
      let end = start, depth = 1;
      while (end < text.length && end - start <= 4096 && !/\s/.test(text[end])) {
        if (text[end] === "(") depth++;
        if (text[end] === ")" && --depth === 0) break;
        end++;
      }
      if (depth || end === start) {
        frag.append(t);
        last = start;
        continue;
      }
      const label = t.slice(1,-2), href = text.slice(start,end);
      let url = "";
      try {
        url = safeUrl(href);
      } catch {
        url = "";
      }
      frag.append(url ? el("a", { href: url, target: "_blank", rel: "noopener noreferrer", text: label }) : label);
      pattern.lastIndex = last = end + 1;
      continue;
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

const RENDERERS = {
  heading: (p) => el("header", { class: "cv-heading" }, p.eyebrow && el("div", { class: "cv-eyebrow", text: p.eyebrow }), el(`h${p.level}`, {}, inline(p.text))),
  text: (p) => el("div", { class: "cv-text" }, markdown(p.text)),
  image: p => external(p, true),
  list: (p) => el(p.ordered ? "ol" : "ul", { class: "cv-list" }, p.items.map((i) => el("li", {}, inline(i)))),
  stat: (p) =>
    el("div", { class: "cv-stat" },
      el("div", { class: "cv-stat-value", text: p.value }),
      p.label && el("div", { class: "cv-stat-label", text: p.label }),
      (p.delta || p.trend === "up" || p.trend === "down") && el("div", { class: `cv-stat-delta ${p.trend}`, text: `${p.trend === "up" ? "▲ " : p.trend === "down" ? "▼ " : ""}${p.delta}` })),
  callout: (p) => el("aside", { class: `cv-callout ${p.tone}` }, p.title && el("strong", { text: p.title }), el("div", {}, markdown(p.text))),
  quote: (p) => el("blockquote", { class: "cv-quote" }, el("p", {}, inline(p.text)), p.cite && el("cite", { text: p.cite })),
  code: (p) => el("pre", { class: "cv-code", "data-lang": p.language || null }, el("code", { text: p.code })),
  button: (p) => el("a", { class: `cv-button ${p.variant}`, href: p.href, target: "_blank", rel: "noopener noreferrer", text: p.label }),
  embed: p => external(p, false),
  divider: () => el("hr", { class: "cv-divider" }),
  spacer: (p) => el("div", { class: "cv-spacer", style: `height:${p.height}px` }),
};


const fonts = {
  sans: '"Instrument Sans", system-ui, sans-serif',
  serif: 'Newsreader, Georgia, serif',
  mono: '"Cascadia Code", ui-monospace, Consolas, monospace',
  rounded: '"Segoe UI Variable Display", ui-rounded, system-ui, sans-serif',
};

function external(p, image) {
  const src = image ? p.src : p.url;
  const figure = el("figure", { class: "cv-image" });
  const load = () => {
    const media = image ? el("img", { alt: p.alt, src, referrerpolicy: "no-referrer" })
      : el("iframe", { title: p.title || "Embedded page", src, sandbox: "allow-scripts", referrerpolicy: "no-referrer" });
    if (p.height) media.style.height = p.height + "px";
    if (image) media.style.objectFit = p.fit;
    figure.replaceChildren(media);
    if (p.caption) figure.append(el("figcaption", { text: p.caption }));
  };
  if (image && src.startsWith("data:")) load();
  else {
    const launch = el("button", { class: "cv-load", text: "Load " + (image ? "image" : "embed") + " from " + new URL(src).hostname });
    launch.addEventListener("click", e => { if (e.isTrusted) load(); });
    figure.append(launch);
  }
  return figure;
}

const sliderNumber = new Intl.NumberFormat("en-US", { maximumFractionDigits: 15 });
function control({ id, props: p }, ctx) {
  if (p.swatches) {
    const buttons=p.options.map((value,i)=>{
      const radio=el("input",{type:"radio",name:"swatch-"+id,value,checked:p.value===value});
      radio.onchange=()=>ctx.onChange?.(id,{value});
      return el("label",{},radio,el("span",{style:"background-color:"+p.swatches[i]}),p.labels?.[i]??value);
    });
    return el("fieldset",{class:"cv-swatches"},el("legend",{class:"cv-label",text:p.label||id}),buttons);
  }
  const out = el("span", { class: "cv-output", "aria-hidden": true });
  const input = p.kind === "select" ? el("select", {}, p.options.map((v,i) => el("option", { value: v, text: p.labels?.[i]??v })))
    : el("input", { type: ({ slider: "range", toggle: "checkbox" })[p.kind] || p.kind, min: p.min, max: p.max, step: p.step });
  input.setAttribute("aria-label", p.label || id);
  input.value = p.value;
  input.checked = !!p.value;
  const value = () => p.kind === "toggle" ? input.checked : ["slider", "number"].includes(p.kind) ? input.valueAsNumber : input.value;
  const update = () => {
    if (p.kind === "slider") {
      const space = p.unit && !/^[\s%°‰]/.test(p.unit) ? " " : "";
      out.textContent = sliderNumber.format(value()) + space + p.unit;
      input.setAttribute("aria-valuetext", out.textContent);
      input.style.setProperty("--progress", 100 * (value() - p.min) / (p.max - p.min) + "%");
    }
  };
  update();
  input.addEventListener("input", () => {
    update();
    if (p.kind === "slider") ctx.onInput?.(id, { value: value() });
  });
  input.addEventListener("change", () => {
    if (!input.validity.valid || (p.kind !== "toggle" && input.value === "")) {
      input.value = p.value;
      ctx.onError?.("Enter a value within the control's range.");
      return;
    }
    ctx.onChange?.(id, { value: value() });
  });
  return el("label", { class: "cv-control cv-" + p.kind },
    el("span", { class: "cv-label", text: p.label || id }), out,
    p.kind === "number" && p.unit ? el("span",{class:"cv-number-field"},input,el("span",{text:p.unit})) : input);
}

// Keep native scrolling for touch and keyboard. Show controls on overflow
// so all columns are discoverable even with hidden system scrollbars.
function columnNavigation(scope, grid, count) {
  const left = el("button", { text: "‹", "aria-label": "Scroll columns left" });
  const right = el("button", { text: "›", "aria-label": "Scroll columns right" });
  const range = el("span");
  const nav = el("div", { class: "cv-page-buttons cv-table-pan", hidden: true }, left, range, right);
  left.onclick = () => { scope.scrollLeft -= Math.max(1, scope.clientWidth * .85); sync(); };
  right.onclick = () => { scope.scrollLeft += Math.max(1, scope.clientWidth * .85); sync(); };
  function sync() {
    if (!scope.isConnected) return observer.disconnect();
    const max = scope.scrollWidth - scope.clientWidth;
    nav.hidden = !scope.clientWidth || max <= 1;
    scope.classList.toggle("pan-left", !nav.hidden && scope.scrollLeft > 1);
    scope.classList.toggle("pan-right", !nav.hidden && scope.scrollLeft < max-1);
    if (nav.hidden) return;
    left.disabled = scope.scrollLeft <= 1;
    right.disabled = scope.scrollLeft >= max - 1;
    const box = scope.getBoundingClientRect();
    const visible = Array.from(grid.querySelectorAll("th")).filter(th => {
      const rect = th.getBoundingClientRect();
      return rect.right > box.left + 1 && rect.left < box.right - 1;
    });
    if (visible.length) {
      const first = visible[0].cellIndex + 1, last = visible.at(-1).cellIndex + 1;
      range.textContent = (first === last ? "Column " + first : "Columns " + first + "–" + last) + " of " + count;
    }
  }
  const observer = new ResizeObserver(sync);
  observer.observe(scope);
  observer.observe(grid);
  scope.addEventListener("scroll", sync, { passive: true });
  return nav;
}

function table(block, ctx) {
  const p = block.props;
  const state = ctx.tables[block.id] ??= { page: 0, sort: -1, asc: true };
  if (state.collapsed !== p.collapsed || state.open === undefined) {
    state.collapsed = p.collapsed;
    state.open = !p.collapsed;
  }
  if (state.sort >= p.columns.length) state.sort = -1;
  const perPage = 20;
  const indices = ctx.model.tables[block.id]?.indices;
  const rows = p.rows.map((cells, i) => ({ cells, index: indices?.[i] ?? i }));
  const pages = Math.ceil(rows.length / perPage) || 1;
  state.page = Math.min(state.page, pages - 1);
  const title = p.caption || "Data";
  const container = el("details", { class: "cv-table-area", open: state.open });
  const scope = el("div", { class: "cv-table-wrap", tabindex: "0", role: "region", "aria-label": title });
  const grid = el("table", { "aria-label": title, class: p.striped ? "striped" : "" });
  grid.style.setProperty("--columns", Math.max(1,p.columns.length));
  const prev = el("button", { text: "‹", "aria-label": "Previous rows" });
  const more = el("button", { text: "›", "aria-label": "Next rows" });
  const label = el("span");
  function paint() {
    const { page, sort, asc } = state;
    if (sort >= 0) rows.sort((a, b) => {
      const x = a.cells[sort], y = b.cells[sort];
      const diff = typeof x === "number" && typeof y === "number" ? x-y
        : String(x ?? "").localeCompare(String(y ?? ""), "en", { numeric: true });
      return asc ? diff : -diff;
    });
    const head = el("tr", {}, p.columns.map((c, i) => {
      const btn = el("button", { text: c + (sort === i ? asc ? " ↑" : " ↓" : ""), title: "Sort " + c });
      btn.onclick = () => {
        Object.assign(state, { sort: i, asc: sort === i ? !asc : true, page: 0 });
        paint();
        grid.querySelectorAll("th button")[i].focus();
      };
      return el("th", { scope: "col", class: rows.some(r => typeof r.cells[i] === "number") ? "numeric" : "",
        "aria-sort": sort === i ? asc ? "ascending" : "descending" : "none" }, btn);
    }));
    const cells = rows.slice(page * perPage, (page + 1) * perPage).map(({ cells, index }) =>
      el("tr", {}, cells.map((v, col) => {
        const td = el("td", { "data-row": index, "data-col": col, class: typeof v === "number" ? "numeric" : "" },
          typeof v === "number" ? formatted(v, Object.hasOwn(p.formats, p.columns[col]) ? p.formats[p.columns[col]] : "auto")
            : ctx.privateValues || ctx.plainInterpolation ? String(v ?? "") : inline(String(v ?? "")));
        td.onclick = () => ctx.onPoint?.(block, { row: index, column: p.columns[col], value: v });
        return td;
      })));
    grid.replaceChildren(el("thead", {}, head), el("tbody", {}, cells));
    if (!rows.length) grid.append(el("caption", { text: "No matching rows" }));
    prev.disabled = page === 0;
    more.disabled = page === pages - 1;
    label.textContent = (page + 1) + " / " + pages;
  }
  prev.onclick = () => { state.page--; paint(); };
  more.onclick = () => { state.page++; paint(); };
  if (state.open) paint();
  container.ontoggle = () => {
    if (!container.isConnected) return;
    state.open = container.open;
    if (!state.open) grid.replaceChildren();
    else if (!grid.firstChild) paint();
  };
  scope.append(grid);
  container.append(el("summary", {}, title, el("span", { text: rows.length + (rows.length === 1 ? " row" : " rows") })),
    columnNavigation(scope, grid, p.columns.length), scope);
  if (pages > 1) container.append(el("nav", { class: "cv-page-buttons" }, prev, label, more));
  return container;
}

function body(block, ctx, original) {
  const { id, type, props: p } = block;
  const error = ctx.model.errors[id];
  const warning = error && el("div", { class: "cv-error" }, el("strong", { text: p.label || p.title || id }), el("span", { text: error }));
  if (type === "group") return el("div", { class: "cv-section" },
    warning,
    p.title && el("h2", { class: "cv-section-title", text: p.title }),
    el("div", { class: "cv-grid cv-" + p.layout, "data-group": id }));
  if (warning) return warning;
  if (p.live || p.run) {
    if (ctx.connection) return ctx.connection(block,ctx,()=>table(block,ctx));
    return el("div",{class:"cv-offline"},el("strong",{text:p.caption || p.label || "Browser data"}),
      el("span",{text:ctx.previewConnections?"Preview · Live data is off":"Live data is off in this copy"}));
  }
  // Browser titles and website results must never turn into Markdown links.
  if ((ctx.privateValues || ctx.plainInterpolation) && original.text !== p.text) {
    if (type==="heading") return el("header",{class:"cv-heading"},p.eyebrow && el("div",{class:"cv-eyebrow",text:p.eyebrow}),el("h"+p.level,{text:p.text}));
    if (type==="quote") return el("blockquote",{class:"cv-quote"},el("p",{text:p.text}),p.cite && el("cite",{text:p.cite}));
    if (type==="callout") return el("aside",{class:"cv-callout "+p.tone},p.title && el("strong",{text:p.title}),el("div",{text:p.text}));
    if (type==="text") return el("div",{class:"cv-text",text:p.text});
  }
  if (type === "control") return control(block, ctx);
  if (type === "table") return table(block, ctx);
  if (["chart", "diagram", "timeline"].includes(type)) return visual(block, ctx);
  return RENDERERS[type](p);
}

// Use the very same body renderer off-document for dry runs. No runtime
// inputs, live rows, action handlers or reads from the current editor DOM.
export function renderedText(block, doc, model, missing, plainInterpolation = false) {
  const props=displayProps(block,model,missing);
  const root=body({...block,props},{doc,model,plainInterpolation,tables:Object.create(null),previewConnections:true},block.props);
  // innerText on a detached element loses block boundaries and <br>s.
  for (const n of root.querySelectorAll("[hidden],title,desc")) n.remove();
  for (const n of root.querySelectorAll("br,div,p,h1,h2,h3,h4,li,tr,summary,cite,figcaption")) n.before("\n");
  for (const n of root.querySelectorAll("th,td")) n.after("\t");
  for (const input of root.querySelectorAll("input,select")) {
    const value=input.tagName==="SELECT"?input.selectedOptions[0]?.textContent:
      input.type==="checkbox"?String(input.checked):["range","radio"].includes(input.type)?"":input.value;
    input.replaceWith(value?" "+value:"");
  }
  return root.textContent.trim();
}

function styleBlock(node, b) {
  const s = b.style;
  node.className = ["cv-block", "cv-" + b.type + "-block", "pad-" + (s.padding || (s.background || s.border ? "md" : "none")),
    s.border && "bordered", s.shadow && "shadowed", s.background && "filled", b.box && "placed", b.props.frame && "cv-frame"].filter(Boolean).join(" ");
  node.style.cssText = "";
  node.style.setProperty("--span", b.span);
  if (b.box) {
    node.style.setProperty("--x", b.box.x + 1);
    node.style.setProperty("--y", b.box.y + 1);
    node.style.setProperty("--h", b.box.h);
  }
  if (s.align) node.style.textAlign = s.align;
  if (s.font) node.style.fontFamily = fonts[s.font];
  if (s.size) node.style.setProperty("--size", "clamp(" + Math.min(s.size, 26) + "px, " + (s.size / 6.4) + "cqi, " + s.size + "px)");
  if (s.weight) node.style.setProperty("--weight", s.weight);
  if (s.background) node.style.backgroundColor = s.background;
  if (s.color) {
    node.style.setProperty("--ink", s.color);
    node.style.setProperty("--muted", "color-mix(in srgb, var(--ink) 84%, transparent)");
    node.classList.add("custom-ink");
    node.style.color = s.color;
  }
}

export function themeStyle(page, t) {
  page.style.cssText = "";
  page.dataset.mode = t.mode;
  page.dataset.density = t.density;
  for (const [k,v] of Object.entries({
    accent: t.accent, font: fonts[t.font], radius: t.radius + "px", maxw: t.maxWidth + "px",
    paper: t.background, surface: t.surface, ink: t.text,
  })) if (v) page.style.setProperty("--" + k, v);
}

// An empty projection is not a measurement of zero. Use the existing
// calculation graph to mark live metrics in the view only. Keep authored
// formulas, local data, the inspector and validation results intact.
export function missingInputs(doc,model,ctx = {}) {
  const missing=new Set(doc.blocks.filter(b=>b.props.live &&
    (!ctx.privateValues || ctx.waitingForResult?.(b))).map(b=>b.id));
  if (!missing.size) return missing;
  const users=new Map();
  for (const [id,deps] of Object.entries(model.deps)) for (const dep of deps) {
    if (!users.has(dep)) users.set(dep,[]);
    users.get(dep).push(id);
  }
  for (const id of missing) for (const linked of users.get(id)??[]) missing.add(linked);
  return missing;
}

function displayProps(b,model,missing) {
  const props=model.resolved[b.id] ?? b.props;
  if (b.type==="stat" && missing.has(b.id) && !b.props.literal && String(b.props.value).startsWith("="))
    return {...props,value:"—",trend:"",delta:""};
  return props;
}

// Reconcile keyed nodes. An agent editing another part of the page must
// never destroy the current selection, slider capture or inline draft.
export function renderDoc(page, styleEl, doc, options = {}) {
  const model = options.model ?? calculate(doc);
  const ctx = { tables: Object.create(null), ...options, model, doc };
  const missing=missingInputs(doc,model,ctx);
  themeStyle(page, doc.theme);
  styleEl.textContent = scopeCss(doc.css);
  const old = new Map(Array.from(page.querySelectorAll(".cv-block"), n => [n.dataset.id, n]));
  const children = new Map();
  const controls = new Map(doc.blocks.filter(b => b.type === "control").map(b => [b.id, b.props]));
  for (const b of doc.blocks) {
    if (!children.has(b.parent)) children.set(b.parent, []);
    children.get(b.parent).push(b);
  }
  if (!page.firstElementChild) page.append(el("div", { class: "cv-grid cv-root", "data-group": "" }));
  const nodes = new Map();
  function draw(grid, parent) {
    let cursor = grid.firstElementChild;
    for (const b of children.get(parent) ?? []) {
      const props=displayProps(b,model,missing);
      const key = JSON.stringify([b.type, props, model.errors[b.id], controls.get(props.target), model.tables[b.id]?.indices,model.tables[b.id]?.matches,
        ctx.privateValues, ctx.previewConnections, (props.live || props.run) && ctx.connectionKey?.(b)]);
      const n = old.get(b.id) ?? el("section", { "data-id": b.id });
      nodes.set(b.id, n);
      const tableOwner = b.type === "table" ? ctx.tables : null;
      if ((n._bodyKey !== key || n._tableOwner !== tableOwner) && b.id !== ctx.preserve) {
        const active = n.contains(document.activeElement) && document.activeElement.matches("input,select");
        n.dataset.type = b.type;
        n._tableOwner = tableOwner;
        n._bodyKey = key;
        n.replaceChildren(body({ ...b, props }, ctx, b.props));
        if (active) (n.querySelector("input[type=radio]:checked")??n.querySelector("input,select"))?.focus({ preventScroll: true });
      }
      styleBlock(n, b);
      n.classList.toggle("cv-hidden",!ctx.editable && (model.hidden.has(b.id) ||
        (props.live?.view==="source" && props.live.source!=="website" && ctx.privateValues && !model.errors[b.id])));
      if (ctx.editable) {
        n.tabIndex = -1;
        n.setAttribute("aria-label", b.type + " " + blockSummary({...b,props}));
      } else {
        n.removeAttribute("tabindex");
        n.removeAttribute("aria-label");
      }
      if (cursor !== n) grid.insertBefore(n, cursor);
      cursor = n.nextElementSibling;
      if (b.type === "group") draw(n.querySelector(".cv-grid"), b.id);
    }
    while (cursor) {
      const next = cursor.nextElementSibling;
      cursor.remove();
      cursor = next;
    }
  }
  draw(page.firstElementChild, "");
  return { model, nodes };
}
