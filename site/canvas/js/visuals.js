// Diagrams, time and data share one renderer in the editor and offline HTML.
// User-provided strings are always text, including inside SVG.

function field(value, name, optional = false) {
  if (optional && (value == null || value === "")) return "";
  if (typeof value !== "string" || !value.trim()) throw new Error(`${name} needs text.`);
  const limit = name.endsWith(".detail") ? 4000 : 512;
  if (value.length > limit) throw new Error(`${name} may contain up to ${limit} characters.`);
  return value.trim();
}

function array(value, name, min, max) {
  if (!Array.isArray(value) || value.length < min || value.length > max) {
    throw new Error(`${name} needs ${min}–${max} entries.`);
  }
  return value;
}

function day(value, name) {
  if (typeof value !== "string" || !/^\d{4}-\d\d-\d\d$/.test(value) ||
      !Number.isFinite(Date.parse(value)) || new Date(value).toISOString().slice(0, 10) !== value) {
    throw new Error(`${name} must be a calendar date (YYYY-MM-DD).`);
  }
  return value;
}

export const VISUAL_TYPES = {
  diagram: {
    summary: "Interactive dependency map. Nodes in a group form a column. Select a node to inspect its connections.",
    props: {
      title: "string",
      nodes: "[{id, label, group?, status?, priority?: 'high'|'medium'|'low', detail?}] (1–120 nodes)",
      edges: "[{from, to, label?}] directed pairs of node ids (up to 360)",
    },
    example: {
      title: "From request to delivery",
      nodes: [
        { id: "request", label: "Request", group: "Intake", detail: "Capture the customer’s requirements." },
        { id: "review", label: "Review", group: "Planning", status: "Bottleneck", priority: "high", detail: "Check scope and agree a delivery date." },
        { id: "deliver", label: "Delivery", group: "Fulfilment", detail: "Confirm the customer received the order." },
      ],
      edges: [{ from: "request", to: "review" }, { from: "review", to: "deliver", label: "Approved" }],
    },
    normalize(p) {
      const ids = new Set();
      const nodes = array(p.nodes, "nodes", 1, 120).map((n, i) => {
        const key = `nodes[${i}]`;
        const id = field(n?.id, `${key}.id`);
        if (ids.has(id)) throw new Error(`${key}.id '${id}' is already in this diagram.`);
        ids.add(id);
        const priority = field(n.priority, `${key}.priority`, true).toLowerCase();
        if (priority && !["low", "medium", "high"].includes(priority)) {
          throw new Error(`${key}.priority must be low, medium or high.`);
        }
        return {
          id, label: field(n.label, `${key}.label`), priority,
          group: field(n.group, `${key}.group`, true), status: field(n.status, `${key}.status`, true),
          detail: field(n.detail, `${key}.detail`, true),
        };
      });
      const edges = array(p.edges ?? [], "edges", 0, 360).map((edge, i) => {
        const key = `edges[${i}]`;
        const from = field(edge?.from, `${key}.from`);
        const to = field(edge?.to, `${key}.to`);
        if (!ids.has(from) || !ids.has(to) || from === to) {
          throw new Error(`${key} must link two different nodes in this diagram.`);
        }
        return { from, to, label: field(edge.label, `${key}.label`, true) };
      });
      return { title: field(p.title, "title", true), nodes, edges };
    },
  },
  timeline: {
    summary: "Interactive Gantt chart. Omit end for a milestone. Select a row for dates and notes.",
    props: {
      title: "string",
      items: "[{label, start:'YYYY-MM-DD', end?:'YYYY-MM-DD', progress?:0–100, group?, detail?}] (1–300 rows, inclusive dates)",
    },
    example: {
      title: "Launch plan",
      items: [
        { label: "Discovery", start: "2027-01-01", end: "2027-01-25", progress: 90, detail: "Validate the customer need." },
        { label: "Pilot", start: "2027-01-20", end: "2027-02-20", progress: 30, detail: "Test with the first ten teams." },
        { label: "Launch", start: "2027-02-28", detail: "Open registration." },
      ],
    },
    normalize(p) {
      const items = array(p.items, "items", 1, 300).map((item, i) => {
        const key = `items[${i}]`;
        const start = day(item?.start, `${key}.start`);
        const end = item.end == null || item.end === "" ? "" : day(item.end, `${key}.end`);
        if (end && end < start) throw new Error(`${key}.end precedes its start.`);
        const progress = item.progress ?? null;
        if (progress !== null && (!Number.isFinite(progress) || progress < 0 || progress > 100)) {
          throw new Error(`${key}.progress must be a percentage from 0 to 100.`);
        }
        return {
          label: field(item.label, `${key}.label`), start, end, progress,
          group: field(item.group, `${key}.group`, true), detail: field(item.detail, `${key}.detail`, true),
        };
      });
      return { title: field(p.title, "title", true), items };
    },
  },
};

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text != null) node.textContent = text;
  if (tag === "button") node.type = "button";
  return node;
}

function vector(tag, attributes = {}, text) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [k, v] of Object.entries(attributes)) node.setAttribute(k, v);
  if (text != null) node.textContent = text;
  return node;
}

// Observe the block, not the window. Opening the inspector and changing a
// column width both change the available plotting space without a page resize.
const resizeActions = new WeakMap();
let observer;
function observeSize(element, action) {
  observer ??= new ResizeObserver((entries) => {
    for (const { target, contentRect } of entries) {
      if (!target.isConnected) observer.unobserve(target);
      else if (contentRect.width > 0) resizeActions.get(target)?.(contentRect);
    }
  });
  resizeActions.set(element, action);
  observer.observe(element);
}

function caption(figure, title, hint) {
  if (!title && !hint) return;
  const head = el("figcaption", "cv-viz-head");
  if (title) head.append(el("strong", null, title));
  if (hint) head.append(el("span", "cv-viz-hint", hint));
  figure.append(head);
}

const palette = ["var(--accent)", "#148e7f", "#cd8119", "#a6549c", "#4382b5", "#c2554e", "#829737", "#7971b2"];
const color = (index) => `color-mix(in srgb, ${palette[index % palette.length]} 88%, var(--ink))`;
const number = new Intl.NumberFormat("en-US", { maximumSignificantDigits: 15 });
const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumSignificantDigits: 4 });

export function visual(block, context = {}) {
  const figure = el("figure", `cv-viz cv-${block.type}`);
  const point = (detail) => context.onPoint?.(block, detail);
  if (block.type === "timeline") timeline(figure, block.props, point);
  else if (block.type === "diagram") diagram(figure, block.props, point);
  else chart(figure, block.props, point, context);
  return figure;
}

// ---------- Shared chart semantics -----------------------------------------

function chart(figure, p, point, { doc, model, onChange }) {
  const series = p.series.filter((s) => s.values.length).map((s, i) => ({
    ...s, name: String(s.name ?? "").slice(0, 256), color: s.color && CSS.supports("color", s.color) ? s.color : color(i),
  }));
  const target = p.target && doc?.blocks.find((b) => b.id === p.target && b.type === "control" && b.props.kind === "select");
  const active = target ? model?.values?.[target.id] ?? target.props.value : null;
  const options = new Set(target ? target.props.options : []);
  const label = (i) => String(p.labels[i] ?? i + 1);
  const swatch = (i,fallback) => p.colors && Object.hasOwn(p.colors,label(i)) ? p.colors[label(i)] : fallback;
  const fmt = (v) => number.format(v) + (p.unit || "").slice(0, 32);
  const rows = p.sourceIndices;
  const pick = (i, s) => {
    const source = rows?.[i];
    point({
      index: i, label: label(i).slice(0, 512), series: s.name, value: s.values[i],
      ...(p.source ? { source: p.source } : {}),
      ...(source ? { row: source.length === 1 ? source[0] : undefined, sourceRows: source.slice(0, 25), rowCount: source.length } : {}),
    });
    if (target) {
      const value = active === label(i) && options.has("All") ? "All" : label(i);
      if (value !== active && options.has(value)) onChange?.(target.id, { value });
    }
  };
  let filterHint = "";
  if (p.target && !target) filterHint = "Choose a valid select control to filter";
  else if (target && p.labels.some((text) => !options.has(text))) filterHint = "Match chart labels to the filter options";
  else if (target && active && active !== "All" && options.has("All") && p.labels.includes(active)) {
    filterHint = `Select ${active} again to clear`;
  } else if (target) filterHint = "Select a value to filter";
  caption(figure, p.title || (series.length === 1 && series[0].name), filterHint);
  if (!series.length) {
    figure.append(el("div", "cv-viz-empty", "No data in this view."));
    return;
  }
  if (p.kind === "pie") {
    donut(figure, series[0], { active, label, fmt, pick, height: p.height, swatch });
    return;
  }
  if (series.length > 1) {
    const legend = el("div", "cv-viz-legend");
    for (const s of series) {
      const item = el("span", null, s.name);
      item.style.setProperty("--swatch", s.color);
      legend.append(item);
    }
    figure.append(legend);
  }
  cartesian(figure, p, series, { active, label, fmt, pick, swatch });
}

// Use ratios rather than summing the raw series so very large values still
// produce finite angles. A path with a single complete revolution is a circle.
function donut(figure, s, { active, label, fmt, pick, height, swatch: sliceColor }) {
  const max = Math.max(...s.values);
  if (max <= 0 || s.values.some((v) => v < 0)) {
    figure.append(el("div", "cv-viz-empty", "Pie charts need positive amounts and no negative values."));
    return;
  }
  const total = s.values.reduce((sum, v) => sum + v / max, 0);
  const wrap = el("div", "cv-viz-donut");
  const ring = vector("svg", { viewBox: "0 0 220 220", "aria-hidden": true });
  ring.style.setProperty("--diameter", `${height || 280}px`);
  const list = el("div", "cv-viz-key");
  if (s.values.length > 10) {
    list.setAttribute("role", "toolbar");
    list.setAttribute("aria-orientation", "vertical");
    list.setAttribute("aria-label", "Chart categories. Use up and down to move between entries.");
  }
  const main = vector("text", { x: 110, y: 108, "text-anchor": "middle", class: "cv-viz-total" });
  const sub = vector("text", { x: 110, y: 128, "text-anchor": "middle", class: "cv-viz-axis" });
  const slices = [];
  let pinned = s.values.findIndex((v, i) => active === label(i));
  function show(index) {
    main.textContent = index < 0 ? (Number.isFinite(max * total) ? tickLabel(max * total) : "—") : tickLabel(s.values[index]);
    sub.textContent = index < 0 ? "Total" : `${number.format(Math.round(s.values[index] / max / total * 1000) / 10)}%`;
    slices.forEach(({ arc, key }, i) => {
      arc.classList.toggle("cv-viz-dim", index >= 0 && index !== i);
      key.classList.toggle("cv-viz-chosen", index === i);
    });
  }
  let offset = 0;
  s.values.forEach((v, i) => {
    const share = v / max / total * 100;
    const swatch = sliceColor(i, i === 0 ? s.color : color(i));
    const arc = vector("circle", {
      cx: 110, cy: 110, r: 84, pathLength: 100, fill: "none", stroke: swatch, "stroke-width": 38,
      transform: "rotate(-90 110 110)", "stroke-dasharray": `${Math.max(0, share - Math.min(0.35, share / 8, 100 - share))} 100`,
      "stroke-dashoffset": -offset,
    });
    offset += share;
    const key = el("button", "cv-viz-slice");
    key.style.setProperty("--swatch", swatch);
    key.append(el("span", null, label(i)), el("strong", null, fmt(v)));
    if (s.values.length > 10) key.tabIndex = i === Math.max(0, pinned) ? 0 : -1;
    key.onfocus = () => {
      if (s.values.length > 10) {
        list.querySelector('[tabindex="0"]')?.setAttribute("tabindex", "-1");
        key.tabIndex = 0;
      }
      show(i);
    };
    key.onkeydown = (event) => {
      const next = { ArrowUp: i - 1, ArrowDown: i + 1, Home: 0, End: s.values.length - 1 }[event.key];
      if (!Number.isInteger(next) || event.altKey || event.ctrlKey || event.metaKey) return;
      event.preventDefault();
      event.stopPropagation();
      slices[next]?.key.focus();
    };
    key.onblur = () => show(pinned);
    for (const target of [arc, key]) {
      target.onpointerenter = () => show(i);
      target.onpointerleave = () => show(pinned);
      target.onclick = () => {
        pinned = i;
        show(pinned);
        pick(i, s);
      };
    }
    slices.push({ arc, key });
    ring.append(arc);
    list.append(key);
  });
  ring.append(main, sub);
  show(pinned);
  wrap.append(ring, list);
  figure.append(wrap);
}

// Return evenly spaced tick values and round the bounds outwards. Accumulate
// multiples by index to avoid nonterminating loops on imprecise decimal steps.
function ticks(low, high, count) {
  if (low === high) {
    const pad = Math.abs(low) / 10 || 1;
    low = low === 0 ? 0 : low - pad;
    high += pad;
  }
  const raw = (high - low) / count;
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = ([1, 2, 2.5, 5, 10].find((v) => v * power >= raw) || 10) * power;
  const a = Math.floor(low / step);
  const b = Math.ceil(high / step);
  // Subnormal numbers, enormous coordinates or values within a few ULPs.
  if (!Number.isFinite(step) || !step || !(b > a) || b - a > 20) return [low, high];
  return Array.from({ length: b - a + 1 }, (_, i) => (a + i) * step);
}

function tickLabel(v) {
  if (v !== 0 && (Math.abs(v) < 0.0001 || Math.abs(v) >= 1e15)) return v.toExponential(1);
  return compact.format(v);
}

// Compact labels can turn every grid line into the same number when a
// series varies by just a few units around a large (or microscopic) value.
function axisText(values) {
  let texts = values.map(tickLabel);
  for (let digits = 3; digits <= 17 && new Set(texts).size < values.length; digits++) {
    texts = values.map((value) => String(Number(value.toPrecision(digits))));
  }
  return texts;
}

// Keep regularly sampled axes regular. In a phase plot from 0 to 360, for
// example, an even interval count preserves the important 180-degree tick.
function labelIndices(count, getText, width) {
  const texts = Array.from({ length: count }, (_, i) => getText(i));
  const longest = Math.min(92, Math.max(34, ...texts.map((text) => text.length * 7 + 10)));
  const room = Math.max(1, Math.floor(width / longest));
  if (count <= room || (count === room + 1 && count > 5)) return texts.map((_, i) => i);
  if (room === 1) return [Math.floor((count - 1) / 2)];
  if (texts.every((text) => text.trim() && Number.isFinite(Number(text)))) {
    const intervals = [10, 8, 6, 5, 4, 3, 2].find((n) => n < room && (count - 1) % n === 0);
    if (intervals) return Array.from({ length: intervals + 1 }, (_, i) => i * (count - 1) / intervals);
  }
  const stride = Math.ceil(count / room);
  return texts.map((_, i) => i).filter((i) => i % stride === 0);
}

// Clip long category names within the halfway points to their neighbours.
// Batch the text measurements, then nudge labels at either end into view.
function labelAxis(root, indices, tx, text, width, baseline) {
  const positions = indices.map(tx);
  const labels = indices.map((i, j) => {
    const x = positions[j];
    const left = j === 0 ? 2 : (x + positions[j - 1]) / 2 + 3;
    const right = j === indices.length - 1 ? width - 2 : (x + positions[j + 1]) / 2 - 3;
    const size = Math.max(1, right - left);
    const limit = Math.max(2, Math.floor(size / 6.7));
    const name = text(i);
    const short = name.length <= limit ? name : name.slice(0, limit - 1) + "…";
    const node = vector("text", { y: baseline, "text-anchor": "middle", class: "cv-viz-axis" }, short);
    root.append(node);
    return { node, x, left, right, size };
  });
  const widths = labels.map(({ node }) => node.getComputedTextLength());
  labels.forEach(({ node, x, left, right, size }, i) => {
    const half = Math.min(size, widths[i]) / 2;
    node.setAttribute("x", Math.max(left + half, Math.min(x, right - half)));
    if (widths[i] > size) {
      node.setAttribute("textLength", size);
      node.setAttribute("lengthAdjust", "spacingAndGlyphs");
    }
  });
}

function cartesian(figure, p, series, { active, label, fmt, pick, swatch }) {
  const H = p.height || 280;
  const stacked = p.kind === "stacked";
  const bars = stacked || p.kind === "bar";
  const byLabel = p.colors && p.kind === "bar" && series.length === 1;
  const pointColor = (s,i) => byLabel ? swatch(i,s.color) : s.color;
  const count = Math.max(...series.map((s) => s.values.length));
  const xValues = Array.from({ length: count }, (_, i) => Number(label(i)));
  const numeric = p.kind === "scatter" && xValues.every((x, i) => Number.isFinite(x) && label(i).trim());
  const totals = (sign) => Array(count).fill(0).map((_, i) =>
    series.reduce((sum, s) => sum + Math.max(0, sign * (s.values[i] ?? 0)) * sign, 0));
  const values = stacked ? [...totals(1), ...totals(-1)] : series.flatMap((s) => s.values);
  if (bars || p.kind === "area") values.push(0);
  const ys = ticks(Math.min(...values), Math.max(...values), Math.max(2, Math.floor(H / 56)));
  const yRange = ys.at(-1) - ys[0];
  const xRange = numeric ? Math.max(...xValues) - Math.min(...xValues) : 0;
  if (!Number.isFinite(yRange) || !(yRange > 0) || !Number.isFinite(xRange)) {
    figure.append(el("div", "cv-viz-empty", "Values exceed the plotting range. Scale them to smaller units."));
    return;
  }
  const yLabels = axisText(ys).map((text) => text + ((p.unit || "").length <= 6 ? p.unit || "" : ""));
  const plot = el("button", "cv-viz-plot");
  plot.style.height = `${H}px`;
  plot.setAttribute("aria-description", "Use left and right arrows for points, up and down for series. Press Enter to select.");
  const root = vector("svg", { "aria-hidden": true });
  const tip = el("span", "cv-viz-tip");
  tip.hidden = true;
  plot.append(root, tip);
  figure.append(plot);
  const top = 14, bottom = H - 31;
  const y = (v) => top + (bottom - top) * ((ys.at(-1) - v) / yRange);
  let points = [], cursor, marker;
  let pinned = null, current = null;

  // One keyboard stop per chart, even with thousands of observations.
  function show(pt) {
    current = pt || pinned || points[0][0];
    const { i, s, x, y: py } = current;
    const value = fmt(s.values[i]);
    plot.setAttribute("aria-label", [p.title?.slice(0, 256), label(i).slice(0, 512), s.name, value].filter(Boolean).join(", "));
    cursor.style.visibility = marker.style.visibility = pt ? "visible" : "hidden";
    tip.hidden = !pt;
    if (!pt) return;
    cursor.setAttribute("x1", x);
    cursor.setAttribute("x2", x);
    marker.setAttribute("cx", x);
    marker.setAttribute("cy", py);
    marker.setAttribute("fill", pointColor(s,i));
    tip.style.setProperty("--x", `${x}px`);
    tip.classList.toggle("cv-viz-tip-below", py < H / 2);
    tip.replaceChildren(el("span", null, [label(i).slice(0, 256), s.name].filter(Boolean).join(" · ")), el("strong", null, value));
  }

  function draw({ width: W }) {
    const left = Math.min(Math.round(W * 0.4), 12 + Math.max(...yLabels.map((s) => s.length)) * 7);
    const right = W - Math.min(10, W / 10);
    const width = right - left;
    const band = width / count;
    const pad = bars || count === 1 ? band / 2 : Math.min(width * 0.12, 12);
    const xs = numeric && xRange ? ticks(Math.min(...xValues), Math.max(...xValues), Math.max(2, Math.floor(width / 78))) : null;
    if (xs && !Number.isFinite(xs.at(-1) - xs[0])) xs.splice(0, xs.length, Math.min(...xValues), Math.max(...xValues));
    const valueX = (v) => left + pad + (width - 2 * pad) * ((v - xs[0]) / (xs.at(-1) - xs[0]));
    const x = (i) => xs ? valueX(xValues[i]) : left + pad + (width - 2 * pad) * (numeric ? 0.5 : i / Math.max(1, count - 1));
    root.setAttribute("viewBox", `0 0 ${W} ${H}`);
    root.replaceChildren();
    ys.forEach((v, i) => {
      root.append(vector("line", { x1: left, x2: right, y1: y(v), y2: y(v), class: v ? "cv-viz-grid" : "cv-viz-zero" }));
      root.append(vector("text", { x: left - 8, y: y(v) + 4, "text-anchor": "end", class: "cv-viz-axis" }, yLabels[i]));
    });
    const textCount = xs?.length ?? (numeric ? 1 : count);
    const xLabels = xs && axisText(xs);
    const tickText = (i) => xs ? xLabels[i] : label(i);
    const indices = labelIndices(textCount, tickText, width);
    labelAxis(root, indices, (i) => xs ? valueX(xs[i]) : x(i), tickText, W, H - 8);
    const positive = Array(count).fill(0), negative = Array(count).fill(0);
    const slot = Math.min(64, band * 0.72) / (stacked ? 1 : series.length);
    points = series.map((s, si) => {
      const data = s.values.map((v, i) => {
        const totals = v < 0 ? negative : positive;
        const base = stacked ? totals[i] : 0;
        if (stacked) totals[i] += v;
        const px = x(i) + (bars && !stacked ? slot * (si - (series.length - 1) / 2) : 0);
        return { i, s, si, x: px, y: y(base + v), base: y(base) };
      });
      if (bars) {
        const bw = slot * (series.length > 1 && !stacked ? 0.9 : 1);
        // Share geometry in dense views. Hit-testing still operates on
        // individual observations, independent of the SVG node count.
        if (data.length > 250 && !byLabel) {
          const paths = ["", ""];
          for (const pt of data) {
            const dim = active && active !== "All" && active !== label(pt.i);
            paths[dim ? 1 : 0] += `M ${pt.x} ${pt.y} V ${pt.base}`;
          }
          paths.forEach((d, i) => {
            if (d) root.append(vector("path", { d, stroke: s.color, "stroke-width": bw, opacity: i ? 0.42 : 1 }));
          });
          return data;
        }
        for (const pt of data) {
          const h = Math.abs(pt.base - pt.y);
          root.append(vector("rect", {
            x: pt.x - bw / 2, y: Math.min(pt.y, pt.base), width: bw, height: h,
            rx: stacked ? 0 : Math.min(4, bw / 6, h / 4), fill: pointColor(s,pt.i),
            opacity: active && active !== "All" && active !== label(pt.i) ? 0.42 : 1,
          }));
        }
      } else {
        const path = data.map((pt) => `${pt.x},${pt.y}`).join(" ");
        if (p.kind === "area") {
          root.append(vector("polygon", {
            points: `${data[0].x},${y(0)} ${path} ${data.at(-1).x},${y(0)}`, fill: s.color, opacity: 0.13,
          }));
        }
        if (p.kind !== "scatter") {
          root.append(vector("polyline", { points: path, fill: "none", stroke: s.color, "stroke-width": 2.4, "stroke-linejoin": "round" }));
        }
        if (p.kind === "scatter" && data.length > 250) {
          const d = data.map((pt) => `M ${pt.x} ${pt.y}h0`).join(" ");
          root.append(vector("path", { d, stroke: s.color, "stroke-width": 5, "stroke-linecap": "round", opacity: 0.75 }));
        } else if (p.kind === "scatter" || data.length === 1 || band >= 16) {
          const radius = p.kind === "scatter" ? (data.length > 120 ? 3 : 5) : 3.8;
          for (const pt of data) {
            root.append(vector("circle", {
              cx: pt.x, cy: pt.y, r: radius, fill: s.color, stroke: "var(--paper)", "stroke-width": 1.4,
              opacity: p.kind === "scatter" ? 0.84 : 1,
            }));
          }
        }
      }
      return data;
    });
    cursor = vector("line", { y1: top, y2: bottom, class: "cv-viz-cursor" });
    marker = vector("circle", { r: 6, stroke: "var(--paper)", "stroke-width": 2 });
    root.append(cursor, marker);
    if (pinned) pinned = points[pinned.si][pinned.i];
    show(pinned ?? null);
  }

  function nearest(event) {
    const matrix = root.getScreenCTM();
    if (!matrix) return current;
    const pos = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
    let best = Infinity, chosen = current;
    for (const data of points) {
      for (const pt of data) {
        const dx = pos.x - pt.x;
        const dy = bars ? Math.max(0, pos.y - Math.max(pt.y, pt.base), Math.min(pt.y, pt.base) - pos.y) : pos.y - pt.y;
        const distance = dx * dx * (p.kind === "scatter" ? 1 : 8) + (pos.y > bottom ? 0 : dy * dy);
        if (distance < best) {
          chosen = pt;
          best = distance;
        }
      }
    }
    return chosen;
  }

  observeSize(plot, draw);
  plot.onpointermove = (event) => {
    if (!current) return;
    const pt = nearest(event);
    if (tip.hidden || pt !== current) show(pt);
  };
  plot.onpointerleave = () => { if (current) show(pinned); };
  plot.onblur = () => {
    pinned = null;
    if (current) show(null);
  };
  plot.onfocus = () => { if (current && plot.matches(":focus-visible")) show(current); };
  plot.onclick = (event) => {
    if (!current) return;
    pinned = event.detail ? nearest(event) : current;
    show(pinned);
    pick(pinned.i, pinned.s);
  };
  plot.onkeydown = (event) => {
    if (!current || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key === "Escape" && tip.hidden) return;
    let { i, si } = current;
    switch (event.key) {
      case "ArrowLeft": i--; break;
      case "ArrowRight": i++; break;
      case "ArrowUp": si--; break;
      case "ArrowDown": si++; break;
      case "Home": i = 0; break;
      case "End": i = count - 1; break;
      case "Escape": pinned = null; show(null); break;
      default: return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") return;
    const data = points[Math.min(series.length - 1, Math.max(0, si))];
    show(data[Math.min(data.length - 1, Math.max(0, i))]);
  };
}

// ---------- Capability maps and flow diagrams -----------------------------

function columns(nodes, edges) {
  // Explicit group names win. For an unlabeled flow, advance one rank per
  // dependency. Cycles remain together in the final column.
  const groups = new Map();
  if (nodes.some((n) => n.group)) {
    for (const n of nodes) {
      if (!groups.has(n.group)) groups.set(n.group, []);
      groups.get(n.group).push(n);
    }
    return [...groups].map(([label, items]) => ({ label, items }));
  }
  const result = [];
  const remaining = new Set(nodes.map((n) => n.id));
  while (remaining.size) {
    const blocked = new Set(edges.filter((e) => remaining.has(e.from)).map((e) => e.to));
    let items = nodes.filter((n) => remaining.has(n.id) && !blocked.has(n.id));
    if (!items.length) items = nodes.filter((n) => remaining.has(n.id));
    items.forEach((n) => remaining.delete(n.id));
    result.push({ items });
  }
  return result;
}

function diagram(figure, p, point) {
  const groups = columns(p.nodes, p.edges);
  const items = new Map();
  const map = el("div", "cv-viz-map");
  const wires = vector("svg", { class: "cv-viz-wires", "aria-hidden": true });
  const panel = el("div", "cv-viz-insight");
  panel.setAttribute("aria-live", "polite");
  panel.hidden = true;
  let selected = null;
  caption(figure, p.title, "Select a node for details");
  figure.append(map, panel);
  map.append(wires);
  map.style.setProperty("--columns", groups.length);

  const links = p.edges.map((edge) => {
    const path = vector("path", { class: "cv-viz-wire" });
    wires.append(path);
    return { ...edge, path };
  });

  function highlight(id) {
    const related = new Set([id]);
    for (const { from, to, path } of links) {
      const connected = from === id || to === id;
      if (connected) {
        related.add(from);
        related.add(to);
      }
      path.classList.toggle("cv-viz-connected", connected);
      path.classList.toggle("cv-viz-dim", !!id && !connected);
    }
    for (const [key, { button }] of items) {
      button.classList.toggle("cv-viz-related", !!id && key !== id && related.has(key));
    }
  }

  function detail(id) {
    if (selected) items.get(selected).button.setAttribute("aria-expanded", "false");
    selected = id;
    panel.hidden = !selected;
    highlight(selected);
    if (!selected) return;

    const { node, button } = items.get(selected);
    button.setAttribute("aria-expanded", "true");
    panel.replaceChildren(el("strong", null, node.label));
    if (node.detail) panel.append(el("p", null, node.detail));
    const routes = el("div", "cv-viz-links");
    for (const { from, to, label } of links) {
      if (from !== id && to !== id) continue;
      const incoming = to === id;
      const other = incoming ? from : to;
      const next = items.get(other);
      const text = (incoming ? "← " : "→ ") + next.node.label + (label ? ` (${label})` : "");
      const go = el("button", null, text);
      go.setAttribute("aria-label", (incoming ? "From " : "To ") + text.slice(2));
      go.onclick = () => {
        next.button.focus();
        detail(other);
      };
      routes.append(go);
    }
    if (routes.childElementCount) panel.append(routes);
    placePanel();
    point({ nodeId: id, label: node.label, group: node.group, status: node.status, priority: node.priority });
  }

  function placePanel() {
    if (selected && map.classList.contains("cv-viz-linear")) items.get(selected).button.after(panel);
    else if (panel.parentElement !== figure) figure.append(panel);
  }

  groups.forEach((group, rank) => {
    const column = el("div", "cv-viz-column");
    if (group.label) column.append(el("div", "cv-viz-group", group.label));
    for (const [row,node] of group.items.entries()) {
      const button = el("button", "cv-viz-node");
      items.set(node.id, { node, button, rank, row });
      button.setAttribute("aria-expanded", "false");
      button.append(el("strong", null, node.label));
      if (node.status || node.priority) {
        const meta = el("span", "cv-viz-metadata");
        if (node.status) meta.append(el("span", null, node.status));
        if (node.priority) {
          const priority = el("span", "cv-viz-priority", node.priority);
          priority.dataset.priority = node.priority;
          priority.setAttribute("aria-label", `${node.priority} priority`);
          priority.title = `${node.priority} priority`;
          meta.append(priority);
        }
        button.append(meta);
      }
      button.onpointerenter = button.onfocus = () => highlight(selected || node.id);
      button.onpointerleave = button.onblur = () => highlight(selected);
      button.onclick = () => detail(selected === node.id ? null : node.id);
      button.onkeydown = (event) => {
        if (selected && event.key === "Escape") {
          event.stopPropagation();
          detail(null);
        }
      };
      column.append(button);
    }
    map.append(column);
  });

  // Cross intervening columns in the closest clear row gap. Avoid headings
  // entirely and reserve the lower gutter when rows have unequal heights.
  function crossing(a,b,ey,used) {
    const lo = Math.min(a.rank,b.rank), hi = Math.max(a.rank,b.rank);
    const between = [...items.values()].filter(n=>n.rank > lo && n.rank < hi).sort((u,v)=>u.top-v.top);
    const middle = (a.y + ey) / 2;
    let best, score = Infinity;
    function consider(y) {
      const overlap = used.some(lane=>lane.lo < hi && lane.hi > lo && Math.abs(y-lane.y) < 3);
      const cost = Math.abs(y-middle) + (overlap ? 18 : 0);
      if (cost < score) { best = y; score = cost; }
    }
    let floor = Math.max(...groups.slice(lo+1,hi).map(g=>items.get(g.items[0].id).top));
    for (const n of between) {
      if (floor <= n.top-5) consider(Math.min(n.top-5,Math.max(floor,middle)));
      floor = Math.max(floor,n.occupiedBottom+5);
    }
    consider(Math.max(middle,floor));
    consider(floor+4);
    consider(floor+8);
    used.push({lo,hi,y:best});
    return best;
  }

  function route(width) {
    const linear = width < groups.length * 164 - 16 || groups.length < 2;
    if (linear !== map.classList.contains("cv-viz-linear")) {
      map.classList.toggle("cv-viz-linear", linear);
      placePanel();
    }
    for (const item of items.values()) {
      const b = item.button;
      item.left = b.offsetLeft - 2;
      item.right = b.offsetLeft + b.offsetWidth + 2;
      item.top = b.offsetTop;
      item.bottom = b.offsetTop + b.offsetHeight;
      item.occupiedBottom = item.bottom;
      item.y = b.offsetTop + b.offsetHeight / 2;
    }
    // Distribute arrowheads on a busy destination instead of drawing them
    // over one another. Keep the y order of their source nodes.
    const incoming = new Map();
    for (const link of links) {
      const a = items.get(link.from), b = items.get(link.to);
      // Join adjacent steps through their vertical gap. Another wire
      // crossing this column must then treat the gap as occupied.
      link.vertical = !linear && a.rank === b.rank && Math.abs(a.row-b.row) === 1;
      if (link.vertical) {
        const [upper,lower] = a.row < b.row ? [a,b] : [b,a];
        upper.occupiedBottom = lower.top;
        continue;
      }
      if (!incoming.has(link.to)) incoming.set(link.to, []);
      incoming.get(link.to).push(link);
    }
    for (const group of incoming.values()) {
      group.sort((a, b) => items.get(a.from).y - items.get(b.from).y);
      group.forEach((link, i) => { link.offset = (i - (group.length - 1) / 2) * Math.min(12, 24 / group.length); });
    }
    const lanes = [];
    links.forEach(({ from, to, path, offset, vertical }, index) => {
      const a = items.get(from), b = items.get(to);
      if (vertical) {
        const direction = b.row > a.row ? 1 : -1;
        const bothWays = links.some(link=>link.from === to && link.to === from);
        const x = (a.left+a.right)/2 + (bothWays ? direction*7 : 0);
        const start = direction > 0 ? a.bottom+1 : a.top-1;
        const end = direction > 0 ? b.top-2 : b.bottom+2;
        path.setAttribute("d",`M ${x} ${start} V ${end} m -3 ${-4*direction} l 3 ${4*direction} l 3 ${-4*direction}`);
        return;
      }
      const delta = b.rank - a.rank;
      const dir = linear ? 1 : delta > 0 ? 1 : -1;
      const x = linear ? a.left : delta >= 0 ? a.right : a.left;
      const end = dir > 0 ? b.left : b.right;
      const ey = b.y + offset;
      let d = `M ${x} ${a.y}`;
      if (linear || !delta) {
        const rail = x - dir * (12 + index % 3 * 3);
        d += ` H ${rail} V ${ey} H ${end}`;
      } else if (Math.abs(delta) === 1) {
        const mid = (x + end) / 2;
        d += ` C ${mid} ${a.y} ${mid} ${ey} ${end} ${ey}`;
      } else {
        const lane = crossing(a,b,ey,lanes);
        d += ` H ${x + 12 * dir} V ${lane} H ${end - 12 * dir} V ${ey} H ${end}`;
      }
      path.setAttribute("d", d + ` m ${-5 * dir} -3 l ${5 * dir} 3 l ${-5 * dir} 3`);
    });
  }
  // Changing orientation can change the map height. Run layout once per
  // frame, outside the observer notification, so this never forms a loop.
  let width = 0, pending = false;
  function schedule() {
    if (pending) return;
    pending = true;
    requestAnimationFrame(() => {
      pending = false;
      if (width && map.isConnected) route(width);
    });
  }
  observeSize(map, (size) => { width = size.width; schedule(); });
  for (const { button } of items.values()) observeSize(button, schedule);
}

// ---------- Gantt timeline -------------------------------------------------

const dateLabel = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
const monthLabel = new Intl.DateTimeFormat("en-GB", { month: "short", timeZone: "UTC" });
const days = (date) => Date.parse(date) / 86400000;

// Align a medium-range roadmap to real calendar boundaries, including short
// months. Fall back to sparse dates for very long or short schedules.
function dateScale(labels, first, length, width) {
  const percent = (n) => `${100 * n / length}%`;
  const months = [];
  if (length >= 70 && length <= 750) {
    let start = 0;
    while (start < length) {
      const month = new Date((first + start) * 86400000);
      const year = month.getUTCFullYear();
      const label = monthLabel.format(month);
      const end = Math.min(length, month.setUTCMonth(month.getUTCMonth() + 1, 1) / 86400000 - first);
      months.push({ start, end, year, label });
      start = end;
    }
  }
  labels.replaceChildren();
  labels.classList.toggle("cv-viz-months", months.length > 0 && months.length * 38 <= width);
  if (labels.classList.contains("cv-viz-months")) {
    months.forEach(({ start, end, year, label }, i) => {
      const space = (end - start) / length * width;
      const showYear = space >= 65 && year !== months[i - 1]?.year;
      const tick = el("span", null, space >= 30 ? label + (showYear ? ` ${year}` : "") : "");
      tick.style.left = percent(start);
      tick.style.width = percent(end - start);
      labels.append(tick);
    });
    const guides = months.slice(1).map(({ start }) =>
      `transparent ${percent(start)}, var(--hair) ${percent(start)} calc(${percent(start)} + 1px), transparent calc(${percent(start)} + 1px)`);
    return `linear-gradient(90deg, ${guides.join(",")})`;
  }
  const steps = Math.min(length - 1, Math.max(0, Math.floor((width - 72) / 94)));
  for (let i = 0; i <= steps; i++) {
    const day = Math.round(i * (length - 1) / Math.max(1, steps));
    const tick = el("span", null, dateLabel.format((first + day) * 86400000));
    tick.style.left = percent(i && i === steps ? length : day);
    labels.append(tick);
  }
  // Endpoints are edge-aligned. Keep a readable gap even when rounded
  // calendar dates crowd the first or last label at a particular width.
  if (steps > 1) {
    const ticks = [...labels.children], boxes = ticks.map(t=>t.getBoundingClientRect());
    let right = boxes[0].right;
    for (let i=1;i<steps;i++) {
      if (boxes[i].left < right+8 || boxes[i].right > boxes.at(-1).left-8) ticks[i].remove();
      else right = boxes[i].right;
    }
  }
  return "none";
}

function timeline(figure, p, point) {
  const first = Math.min(...p.items.map((row) => days(row.start)));
  const last = Math.max(...p.items.map((row) => days(row.end || row.start)));
  const length = last + 1 - first;
  const percent = (n) => `${100 * n / length}%`;
  const labels = el("div", "cv-viz-dates");
  const header = el("div", "cv-viz-when");
  header.append(labels);
  caption(figure, p.title, "Select a row for dates");
  figure.append(header);
  observeSize(labels, ({ width }) => {
    figure.style.setProperty("--calendar", dateScale(labels, first, length, width));
  });
  let group = "";
  p.items.forEach((item, i) => {
    if (item.group !== group) {
      group = item.group;
      if (group) figure.append(el("div", "cv-viz-group", group));
    }
    const row = el("button", "cv-viz-when cv-viz-task");
    const name = el("span", "cv-viz-task-title", item.label);
    const track = el("span", "cv-viz-track");
    const bar = el("span", item.end ? "cv-viz-bar" : "cv-viz-flag");
    const start = days(item.start);
    const dates = dateLabel.format(start * 86400000) + (item.end ? " – " + dateLabel.format(days(item.end) * 86400000) : "");
    bar.style.left = item.end ? percent(start - first) : `clamp(7px, ${percent(start - first + 0.5)}, 100% - 7px)`;
    if (item.end) bar.style.width = percent(days(item.end) - start + 1);
    if (item.progress !== null) {
      const progress = el("span", "cv-viz-progress");
      progress.style.width = `${item.progress}%`;
      bar.append(progress);
      name.append(el("span", null, `${item.progress}%`));
    }
    track.append(bar);
    row.append(name, track);
    row.setAttribute("aria-expanded", "false");
    row.setAttribute("aria-description", dates);
    const note = el("div", "cv-viz-insight");
    note.hidden = true;
    note.append(el("strong", null, dates));
    if (item.detail) note.append(el("p", null, item.detail));
    row.onclick = () => {
      note.hidden = !note.hidden;
      row.setAttribute("aria-expanded", String(!note.hidden));
      if (!note.hidden) point({ index: i, label: item.label, start: item.start, end: item.end, progress: item.progress });
    };
    figure.append(row, note);
  });
}
