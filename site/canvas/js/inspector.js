// An inspector draft lives only in this form. Apply sends one transaction,
// including when the same style is being set on several different blocks.
import { BLOCK_TYPES, DEFAULT_THEME, STYLE_DOC, blockSummary, newId, scopeCss } from "./model.js";
import { prepare, treeIds } from "./commands.js";
import { calculate, FORMULA_HELP } from "./calc.js";
import { button, confirmAction, el, hint, icon } from "./ui.js";
import { sources, states, actions } from "./live-view.js";

const mixed = Symbol("mixed");
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const cap = str => str[0].toUpperCase() + str.slice(1);
const title = b => b.props.label || b.props.title || b.props.caption || blockSummary(b) || cap(b.type);
const fonts = [["sans", "Sans"], ["serif", "Serif"], ["mono", "Mono"], ["rounded", "Rounded"]];
const numberChoices = [["plain", "As entered"], "number", "integer", "percent", ["usd", "US dollars"], ["eur", "Euros"]];
const cols = (...children) => el("div", { class: "ip-cols" }, ...children);
const stack = (...children) => el("div", { class: "ip-stack" }, ...children);
const small = text => el("span", { class: "ip-label", text });
const options = choices => choices.map(item => {
  const [value, text] = Array.isArray(item) ? item : [item, cap(item)];
  return el("option", { value: String(value), text });
});
const ref = name => /^[a-z_]\w*$/i.test(name) && !/^(?:not|true|false|null)$/i.test(name)
  ? name : "[" + name.replaceAll("]", "]]") + "]";
const lines = value => String(value).split("\n").map(v => v.trim()).filter(Boolean);

function fold(name, open, ...contents) {
  return el("details", { class: "ip-fold", open },
    el("summary", {}, icon("right", 14), el("span", { text: name })), stack(...contents));
}

function delta(current, original) {
  return Object.fromEntries(Object.entries(current).filter(([key, value]) => value !== mixed && !same(value, original[key])));
}

// A newer revision may be used only after another deliberate Apply, and
// only if none of the fields being written have also changed elsewhere.
function independent(ops, base, current) {
  if (base.id !== current.id) return false;
  const before = new Map(base.blocks.map(b => [b.id, b]));
  const after = new Map(current.blocks.map(b => [b.id, b]));
  const matches = (patch, a, b) => Object.keys(patch).every(k => same(a?.[k], b?.[k]));
  return ops.every(({ action, value, id, props, style, ...other }) => {
    if (action === "theme") return matches(value, base.theme, current.theme);
    if (action === "css") return base.css === current.css;
    const a = before.get(id), b = after.get(id);
    return action === "update" && a && b && a.type === b.type && matches(other, a, b)
      && matches(props ?? {}, a.props, b.props)
      && (style === null ? same(a.style, b.style) : matches(style ?? {}, a.style, b.style));
  });
}

export function inspector(ui) {
  const base = ui.s.doc;
  const baseRevision = ui.s.revision;
  let revision = baseRevision;
  const selected = base.blocks.filter(b => ui.selection.has(b.id));
  const drafts = ui.formDrafts;
  const ids = selected.map(b=>b.id);
  const draftKey = [...ids].sort().join(",");
  if (drafts?.has(draftKey)) return drafts.get(draftKey).form;
  const one = selected.length === 1 ? selected[0] : null;
  const p = one ? structuredClone(one.props) : {};
  const page = { ...base.theme };
  const draft = { css: base.css, parent: one?.parent, box: { x: 0, y: 0, h: 4, ...one?.box } };
  const common = get => selected.length && selected.every(b => get(b) === get(selected[0])) ? get(selected[0]) : mixed;
  const original = Object.fromEntries(Object.keys(STYLE_DOC).map(key => [key, common(b => b.style[key])]));
  const style = { ...original };
  draft.span = common(b => b.span);
  const byId = new Map(base.blocks.map(b => [b.id, b]));
  const tables = base.blocks.filter(b => b.type === "table");
  const controls = base.blocks.filter(b => b.type === "control");
  const form = el("form", { class: "cv-inspector", autocomplete: "off", "aria-label": "Properties" });
  const body = el("div", { class: "ip-body" });
  const message = el("div", { class: "ip-message", role: "status", hidden: true });
  const apply = button("check", "Apply changes", null, "Apply", "primary");
  apply.type = "submit";
  const footer = el("div", { class: "ip-footer", hidden: true }, message,
    cols(button(null, "Discard changes", refresh, "Discard"), apply));
  const opened = new Map();
  const added = new WeakSet();
  let previewTimer;
  form.append(body, footer);

  function operations() {
    if (!selected.length) {
      const theme = delta(page, base.theme), ops = [];
      if (Object.keys(theme).length) ops.push({ action: "theme", value: theme });
      if (draft.css !== base.css) ops.push({ action: "css", value: draft.css });
      return ops;
    }
    const patch = {};
    for (const key of Object.keys(style)) {
      if (style[key] !== mixed && style[key] !== original[key]) patch[key] = style[key] ?? null;
    }
    const changes = {};
    if (Object.keys(patch).length) changes.style = patch;
    if (draft.span !== mixed && draft.span !== common(b => b.span)) changes.span = draft.span;
    if (one) {
      const props = delta(p, one.props);
      if (p.literal && ("text" in props || "value" in props)) props.literal = true;
      if (Object.keys(props).length) changes.props = props;
      if (draft.parent !== one.parent) changes.parent = draft.parent;
      if (byId.get(draft.parent)?.props.layout === "board") {
        if (draft.parent !== one.parent || draft.place) changes.box = draft.box;
      } else if (draft.parent !== one.parent) changes.box = null;
    }
    return Object.keys(changes).length ? selected.map(b => ({ action: "update", id: b.id, ...changes })) : [];
  }

  function status(text = "", error = false) {
    message.textContent = text;
    message.hidden = !text;
    message.classList.toggle("ip-warning", error);
  }

  function changed(redraw = false) {
    // A previous conflict check covered only the fields in that draft.
    revision = baseRevision;
    form.dataset.dirty = "true";
    drafts?.set(draftKey,{ids,form});
    ui.saveStatus?.();
    footer.hidden = false;
    status();
    if (redraw) draw();
    clearTimeout(previewTimer);
    if (!one || base.blocks.length > 500) return;
    previewTimer = setTimeout(() => {
      if (!form.isConnected) return;
      try {
        const ops = operations();
        if (!ops.length) return;
        const preview = calculate(prepare(base, ops).doc);
        const error = preview.errors[one.id];
        if (error) status(error, true);
        else if (one.type === "stat") status("Result   " + preview.resolved[one.id].value);
        else if (one.type === "table") status(preview.tables[one.id].rows.length + " matching rows");
      } catch (error) { status(error.message, true); }
    }, 220);
  }

  function refresh() {
    clearTimeout(previewTimer);
    drafts?.delete(draftKey);
    ui.saveStatus?.();
    if (form.isConnected) form.replaceWith(inspector(ui));
  }

  function action(glyph, label, name) {
    return button(glyph, label, () => {
      if (form.dataset.dirty) return status("Apply or discard your draft first.", true);
      return ui.command(name);
    });
  }

  form.onsubmit = async event => {
    event.preventDefault();
    if (apply.disabled || footer.hidden) return;
    clearTimeout(previewTimer);
    const ops = operations();
    if (!ops.length) return refresh();
    if (revision !== ui.s.revision) {
      if (!independent(ops, base, ui.s.doc)) {
        return status("These fields changed elsewhere. Copy your draft before choosing Discard to load the latest version.", true);
      }
      revision = ui.s.revision;
      return status("Other fields changed while you worked. Apply again to keep those changes and add yours.", true);
    }
    apply.disabled = true;
    body.inert = true;
    const summary = !selected.length ? "Updated page design" : one ? "Edited " + one.type + " · " + title(one)
      : "Styled " + selected.length + " elements";
    try {
      await ui.s.edit(ops, { summary, revision });
      refresh();
    } catch (err) {
      status(err.message, true);
      apply.disabled = false;
      body.inert = false;
    }
  };
  form.onkeydown = event => {
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      form.requestSubmit();
    }
  };

  // Keep the draft independent of the current selection and document. A
  // dependent picker can refresh the form without losing sibling inputs.
  function field(obj, key, label, opts = {}) {
    const { choices, rows, type = "text", format, parse, after, redraw, ...attrs } = opts;
    const value = obj[key];
    const mixedValue = value === mixed;
    const input = choices ? el("select", {}, mixedValue && el("option", { text: "Mixed", disabled: true, value: "" }), options(choices))
      : rows ? el("textarea", { rows }) : el("input", { type });
    const check = type === "checkbox";
    if (check) {
      input.indeterminate = mixedValue;
      input.checked = value === true;
    } else {
      input.value = mixedValue ? "" : format ? format(value) : value ?? "";
    }
    for (const [k,v] of Object.entries(attrs)) if (v !== undefined) input.setAttribute(k, v);
    if (mixedValue && !choices && !check) input.placeholder = "Mixed";
    input.setAttribute("aria-label", label);
    input[choices || check ? "onchange" : "oninput"] = () => {
      obj[key] = check ? input.checked : parse ? parse(input.value)
        : type === "number" ? input.value === "" ? null : input.valueAsNumber : input.value;
      after?.(obj[key]);
      changed(redraw);
    };
    const caption = small(label);
    return check ? el("label", { class: "ip-check" }, input, caption)
      : el("label", { class: "ip-field" }, caption, input);
  }

  const pick = (obj, key, label, choices, extra) => field(obj, key, label, { choices, ...extra });
  const number = (obj, key, label, min, max, extra) => field(obj, key, label, { type: "number", min, max, ...extra });
  const toggle = (obj, key, label) => field(obj, key, label, { type: "checkbox" });
  const list = (obj, key, label, extra) => field(obj, key, label,
    { rows: 4, format: items => (items ?? []).join("\n"), parse: lines, ...extra });

  function color(obj, key, label, after) {
    const value = obj[key];
    const swatch = el("input", { type: "color", "aria-label": "Pick " + label.toLowerCase() });
    const text = el("input", { type: "text", spellcheck: "false", "aria-label": label, placeholder: value === mixed ? "Mixed" : "Auto" });
    const sync = () => {
      swatch.value = /^#[0-9a-f]{6}$/i.test(text.value) ? text.value : "#808080";
      swatch.classList.toggle("ip-auto", !text.value);
    };
    text.value = value === mixed ? "" : value || "";
    sync();
    text.oninput = () => { obj[key] = text.value.trim(); after?.(obj[key]); sync(); changed(); };
    swatch.oninput = () => { text.value = swatch.value; text.oninput(); };
    return el("div", { class: "ip-field" }, small(label), el("div", { class: "ip-color" }, swatch, text));
  }

  function buttons(obj, key, name, items) {
    const strip = el("div", { class: "ip-segments", role: "group", "aria-label": name });
    const sync = () => items.forEach(([v], i) => strip.children[i].setAttribute("aria-pressed", obj[key] === v));
    for (const [value, label, glyph] of items) {
      strip.append(button(glyph, label, () => { obj[key] = value; sync(); changed(); }, glyph ? "" : label));
    }
    sync();
    return strip;
  }

  function theme() {
    const restore = button("undo", "Reset page theme", () => { Object.assign(page, DEFAULT_THEME); changed(true); }, "Reset theme");
    body.append(
      buttons(page, "mode", "Page appearance", [["light", "Light"], ["dark", "Dark"]]),
      fold("Page", true, pick(page, "font", "Typeface", fonts), pick(page, "density", "Spacing", ["compact", "normal", "airy"]),
        cols(number(page, "maxWidth", "Max width (px)", 480, 1600), number(page, "radius", "Radius (px)", 0, 32))),
      fold("Palette", true,
        cols(color(page, "accent", "Accent"), color(page, "text", "Text")),
        cols(color(page, "background", "Paper"), color(page, "surface", "Surface")),
        hint("Custom colours override Light and Dark. Clear a value to use the page default."), restore),
      fold("Custom CSS", !!draft.css && !scopeCss(draft.css),
        draft.css && !scopeCss(draft.css) && hint("The saved rules are disabled. Update them to use supported styles."),
        field(draft, "css", "Scoped rules", { rows: 7, class: "ip-code", spellcheck: false, placeholder: "h1 { letter-spacing: -.03em }" }),
        hint("Simple text, colour and spacing rules apply inside the page only.")),
    );
  }

  function styleControls() {
    const hasType = selected.some(b => ["text", "heading", "list", "quote", "stat", "callout"].includes(b.type));
    const reset = button("undo", "Reset style", () => {
      for (const k of Object.keys(style)) style[k] = null;
      changed(true);
    }, "Reset style");
    return fold("Style", !one || !["chart", "table", "diagram", "timeline"].includes(one.type),
      hasType && buttons(style, "align", "Alignment", [["left", "Align left", "alignLeft"], ["center", "Align center", "alignCenter"], ["right", "Align right", "alignRight"]]),
      hasType && pick(style, "font", "Typeface", [["", "Inherit"], ...fonts]),
      hasType && cols(number(style, "size", "Size (px)", 10, 120, { placeholder: "Auto" }),
        number(style, "weight", "Weight", 100, 900, { placeholder: "Auto" })),
      cols(color(style, "color", "Text colour"), color(style, "background", "Fill")),
      pick(style, "padding", "Padding", [["", "Auto"], ["none", "None"], ["sm", "Small"], ["md", "Medium"], ["lg", "Large"]]),
      cols(toggle(style, "border", "Border"), toggle(style, "shadow", "Shadow")), reset);
  }

  function layout() {
    const width = pick(draft, "span", "Width", Array.from({ length: 12 }, (_, i) =>
      [i + 1, (i + 1) + " / 12" + ({ 3: " · Quarter", 4: " · Third", 6: " · Half", 12: " · Full" }[i + 1] || "")]), { parse: Number });
    if (!one) return fold("Layout", true, width);
    const children = one.type === "group" ? treeIds(base, [one.id]) : new Set();
    const groups = base.blocks.filter(b => b.type === "group" && !children.has(b.id));
    const siblings = base.blocks.filter(b => b.parent === one.parent);
    const index = siblings.indexOf(one);
    const up = action("up", "Move earlier", "earlier"), down = action("down", "Move later", "later");
    up.disabled = index === 0;
    down.disabled = index === siblings.length - 1;
    const position = el("div", { class: "ip-field" }, small("Position"),
      el("div", { class: "ip-value" }, el("span", { text: (index + 1) + " of " + siblings.length }), up, down));
    const auto = (name, label, min, max) => number(draft.box, name, label, min, max, { after: () => { draft.place = true; } });
    const onBoard = byId.get(draft.parent)?.props.layout === "board";
    return fold("Layout", true, cols(width, position),
      groups.length > 0 && pick(draft, "parent", "Inside", [["", "Page"], ...groups.map(b => [b.id, title(b) + " · " + b.id])], { redraw: true }),
      onBoard && cols(auto("x", "Column (0–11)", 0, 11), auto("y", "Row (0–200)", 0, 200)),
      onBoard && auto("h", "Height in rows", 1, 80));
  }

  function expression(obj, key, label, mode, columns = []) {
    const item = field(obj, key, label, {
      rows: one.type === "heading" ? 2 : mode === "text" ? 5 : 3, class: mode === "text" ? "" : "ip-code",
      placeholder: mode === "value" ? "=units * price" : mode === "filter" ? "Amount > 0" : "",
      spellcheck: mode === "text",
    });
    const input = item.querySelector("textarea");
    const refs = columns.map(c => [ref(c), "Row · " + c]);
    for (const b of base.blocks) {
      if (b === one && key !== "trend") continue;
      const name = ref(b.id);
      if (b.type === "control" || b.type === "stat") {
        refs.push([(columns.includes(b.id) ? "$" : "") + name, title(b) + " · " + b.id]);
      } else if (b.type === "table") {
        refs.push(["COUNT(" + name + ")", "Count rows · " + title(b)]);
        for (const c of ui.model.tables[b.id]?.columns || []) {
          refs.push([`SUM(${name}.${ref(c)})`, "Sum " + c + " · " + title(b)]);
        }
      }
      if (refs.length > 250) break;
    }
    if (!refs.length) return item;
    const insert = el("select", { "aria-label": "Insert reference into " + label, class: "ip-insert" },
      el("option", { value: "", text: "+ Insert reference" }), options(refs));
    insert.onchange = () => {
      if (!insert.value) return;
      if (mode === "value" && !input.value.startsWith("=")) input.value = "=";
      const replacement = mode === "text" ? "{{" + insert.value + "}}" : insert.value;
      input.setRangeText(replacement, input.selectionStart, input.selectionEnd, "end");
      insert.value = "";
      input.oninput();
      input.focus();
    };
    return el("div", { class: "ip-expression" }, item, insert);
  }

  function controlFields() {
    const kind = pick(p, "kind", "Input type", ["slider", "number", "select", "toggle", "date"], {
      redraw: true,
      after: value => {
        if (value === "select") {
          p.options ??= ["Low", "High"];
          p.value = p.options[0];
        } else if (value === "toggle") p.value = false;
        else if (value === "date") p.value = new Date().toISOString().slice(0, 10);
        else if (typeof p.value !== "number") Object.assign(p, { value: 50, min: 0, max: 100, step: 1 });
      },
    });
    const fields = [field(p, "label", "Label"), kind];
    if (p.kind === "toggle") fields.push(toggle(p, "value", "Switched on"));
    else if (p.kind === "date") fields.push(field(p, "value", "Date", { type: "date" }));
    else if (p.kind === "select") {
      const choices = () => p.options.map(v => [v, v]);
      const choice = pick(p, "value", "Selected option", choices());
      const select = choice.querySelector("select");
      fields.push(list(p, "options", "Options, one per line", {
        after: values => {
          if (!values.includes(p.value)) p.value = values[0] ?? "";
          select.replaceChildren(...options(choices()));
          select.value = p.value;
        },
      }), choice);
    } else {
      fields.push(cols(number(p, "value", "Value", undefined, undefined, { step: "any" }), field(p, "unit", "Unit")),
        el("div", { class: "ip-triple" }, ...["min", "max", "step"].map(k =>
          number(p, k, cap(k), undefined, undefined, { step: "any" }))));
    }
    return fields;
  }

  function tableChoice(obj, own, after) {
    const sources = tables.filter(b => b !== one);
    const choices = sources.map(b => [b.id, title(b) + " · " + b.id]);
    if (own) choices.unshift(["", own]);
    if (obj.source && !byId.has(obj.source)) choices.push([obj.source, "Missing · " + obj.source]);
    return pick(obj, "source", "Data source", choices, { after, redraw: true });
  }

  function defaults(source) {
    const { columns = [], rows = [] } = ui.model.tables[source] || {};
    const x = columns[0] || "";
    const numeric = v => typeof v === "number" || (typeof v === "string" && v.trim() && Number.isFinite(Number(v)));
    const y = columns.filter((_, i) => i > 0 && rows.length && rows.every(r => numeric(r[i]))).slice(0, 1);
    return { source, x, y, aggregate: y.length ? "none" : "count" };
  }

  function multiChoice(obj, key, label, choices, max) {
    // Keep stale references visible so a renamed source column can be unlinked.
    const missing = obj[key].filter(name => !choices.includes(name));
    const items = [...missing, ...choices].map(name => {
      const check = el("input", { type: "checkbox", checked: obj[key].includes(name) });
      check.onchange = () => {
        if (check.checked && obj[key].length >= max) {
          check.checked = false;
          footer.hidden = false;
          return status("Choose up to " + max + " columns.", true);
        }
        obj[key] = check.checked ? [...obj[key], name] : obj[key].filter(x => x !== name);
        changed();
      };
      return el("label", { class: "ip-check" }, check, el("span", { text: missing.includes(name) ? "Missing · " + name : name }));
    });
    return el("fieldset", { class: "ip-options" }, el("legend", { text: label }), ...items);
  }

  function chartFields() {
    const fields = [
      field(p, "title", "Chart title"),
      cols(pick(p, "kind", "Chart type", ["bar", "line", "area", "stacked", "pie", "scatter"], {redraw:true}),
        number(p, "height", "Height (px)", 160, 600)),
      tableChoice(p, "Manual values", source => {
        if (source) Object.assign(p, defaults(source));
        else if (!p.series.length) p.series = [{ name: "Series 1", values: [] }];
      }),
    ];
    if (p.source) {
      const columns = ui.model.tables[p.source]?.columns ?? [];
      fields.push(pick(p, "x", "Labels", columns.map(c => [c,c]), {redraw:true}),
        pick(p, "aggregate", "Group matching labels", [["none", "Keep rows separate"], ["sum", "Sum"], ["mean", "Average"], ["count", "Count rows"]], { redraw: true }),
        p.aggregate !== "count" && multiChoice(p, "y", "Value columns", columns, 8));
    } else {
      fields.push(list(p, "labels", "Labels, one per line"),
        ...repeated(p.series, "series", 8,
          i => ({ name: "Series " + (i + 1), values: [] }),
          s => [field(s, "name", "Series name"), color(s, "color", "Series colour"),
            list(s, "values", "Values or formulas, one per line", { class: "ip-code" })]));
    }
    if (p.kind === "pie" || (p.kind === "bar" && (p.source ? p.aggregate === "count" || p.y.length === 1 : p.series.length === 1))) {
      const table = ui.model.tables[p.source];
      const column = table?.columns.indexOf(p.x);
      const labels = p.source ? table?.rows.map(r=>String(r[column] ?? "")) || [] :
        Array.from({length:p.series[0]?.values.length || 0},(_,i)=>p.labels[i] ?? String(i+1));
      const names = [...new Set([...Object.keys(p.colors || {}), ...labels.slice(0,1000)])];
      if (names.length) {
        const category = el("select",{"aria-label":"Chart category"},options(names.map(v=>[v,v || "(blank)"])));
        const swatch = el("div",{});
        category.onchange = () => {
          const name = category.value;
          const current = {value:Object.hasOwn(p.colors || {},name) ? p.colors[name] : ""};
          swatch.replaceChildren(color(current,"value","Category colour",value=>{
            p.colors = {...p.colors,[name]:value};
            if (!value) delete p.colors[name];
          }));
        };
        category.onchange();
        fields.push(fold("Category colours",false,category,swatch,hint("Colours follow the label when you filter or sort. Clear a colour to use the palette.")));
      }
    }
    const filters = controls.filter(b => b.props.kind === "select");
    fields.push(field(p, "unit", "Value suffix"),
      (filters.length > 0 || !!p.target) && pick(p, "target", "Filter on click", [["", "No filter"], ...filters.map(b => [b.id, title(b) + " · " + b.id])]),
      filters.length > 0 && hint("Choose a dropdown whose options match the chart labels. Include All to reset the filter."));
    return fields;
  }

  function linked(type) {
    return button(type, type === "chart" ? "Chart data" : "Linked view", async () => {
      if (form.dataset.dirty) return status("Apply or discard your draft first.", true);
      const id = newId();
      const props = type === "chart" ? { ...defaults(one.id), title: p.caption || "Chart" }
        : { source: one.id, caption: "View of " + title(one) };
      await ui.s.edit([{ action: "add", id, type, props, position: { after: one.id }, parent: one.parent }], {
        revision, summary: type === "chart" ? "Created chart from table" : "Created linked table",
      });
      ui.select([id], { reveal: true });
    }, type === "chart" ? "Chart data" : "Linked view");
  }

  function tableFields() {
    if (p.live) return [
      field(p,"caption","Title"),
      pick(p.live,"view","Show as",["list","tiles","table",["source","Data only"]]),
      toggle(p.live,"search","Search list"),
      pick(p.live,"title","Row title",p.columns.map(k=>[k,k])),
      pick(p.live,"detail","Details",[["","None"],...p.columns.map(k=>[k,k])]),
      field(p.live,"empty","Empty message"),
      cols(linked("chart"),linked("table")),
    ];
    const source = p.source ? ui.model.tables[p.source]?.columns || [] : p.columns;
    const columns = [...source, ...p.computed.map(c => c.name)];
    return [
      field(p, "caption", "Table title"),
      cols(toggle(p, "striped", "Stripe rows"), toggle(p, "collapsed", "Start folded")),
      cols(linked("chart"), linked("table")),
      p.source ? stack(tableChoice(p, "", () => { p.columns = []; }),
        multiChoice(p, "columns", "Visible columns · blank shows all", columns, 128))
        : stack(hint("Double-click a source cell to edit it. Each new row appears at the end of the data."),
          cols(button("plus", "Add row", () => {
            p.rows.push(p.columns.map((_, i) => p.rows.some(r => typeof r[i] === "number") ? 0 : ""));
            changed(true);
          }, "Row"),
            button("plus", "Add column", () => {
              p.columns.push("Field " + (p.columns.length + 1));
              for (const r of p.rows) r.push("");
              changed(true);
            }, "Column")),
          fold(p.columns.length + " columns · " + p.rows.length + " rows", false,
            ...p.columns.map((_, i) => field(p.columns, i, "Column " + (i + 1))))),
      expression(p, "filter", "Row filter", "filter", columns),
      fold("Column formats", false,
        hint("Only the display changes. Formulas and CSV use the original numbers."),
        ...columns.map(name => {
          const current = { format: Object.hasOwn(p.formats || {}, name) ? p.formats[name] : "" };
          return pick(current, "format", "Format · " + name, [["", p.source ? "Inherit" : "Automatic"], ...numberChoices], {
            after: value => {
              p.formats = { ...p.formats, [name]: value };
              if (!value) delete p.formats[name];
            },
          });
        })),
      ...repeated(p.computed, "calculation", 128, i => ({ name: "Result " + (i + 1), formula: "" }),
        (c, i) => [field(c, "name", "Column name"), expression(c, "formula", "Formula", "column", columns.slice(0, source.length + i))]),
    ];
  }

  function repeated(items, name, limit, create, fields, onRemove) {
    return [
      ...items.map((item, index) => {
        const label = item.name || item.label || cap(name) + " " + (index + 1);
        const remove = button("trash", "Remove " + name, () => {
          items.splice(index, 1);
          onRemove?.(item);
          changed(true);
        }, "Remove " + name);
        return fold(label, added.has(item), ...fields(item, index), remove);
      }),
      items.length < limit && button("plus", "Add " + name, () => {
        const item = create(items.length);
        added.add(item);
        items.push(item);
        changed(true);
      }, "Add " + name),
    ];
  }

  function diagramFields() {
    const nodes = p.nodes.map(n => [n.id, n.label || n.id]);
    return [
      field(p, "title", "Diagram title"),
      fold("Nodes", true, ...repeated(p.nodes, "node", 120, () => ({ id: newId("node"), label: "" }),
        n => [field(n, "label", "Node label"), field(n, "group", "Group"),
          cols(field(n, "status", "Status"), pick(n, "priority", "Priority", [["", "None"], "low", "medium", "high"])),
          field(n, "detail", "Details", { rows: 3 })],
        removed => { p.edges = p.edges.filter(e => e.to !== removed.id && e.from !== removed.id); })),
      fold("Connections", false, ...repeated(p.edges, "connection", 360,
        () => ({ from: p.nodes[0]?.id, to: p.nodes[1]?.id, label: "" }),
        edge => [pick(edge, "from", "From", nodes), pick(edge, "to", "To", nodes), field(edge, "label", "Link label")])),
    ];
  }

  function content() {
    const text = () => expression(p, "text", "Text", "text");
    const name = key => field(p, key, cap(key));
    switch (one.type) {
      case "text": return [text(), hint("Use **bold**, *italic* or {{quantity * price}}.")];
      case "heading": return [text(), pick(p, "level", "Level", [[1, "Heading 1"], [2, "Heading 2"], [3, "Heading 3"]], { parse: Number }), name("eyebrow")];
      case "quote": return [text(), field(p, "cite", "Source")];
      case "callout": return [name("title"), text(), pick(p, "tone", "Tone", ["info", "success", "warning", "danger"])];
      case "list": return [list(p, "items", "Items, one per line"), toggle(p, "ordered", "Numbered")];
      case "code": return [name("language"), field(p, "code", "Code", { rows: 8, class: "ip-code", spellcheck: false })];
      case "button": return [name("label"), !p.run && field(p, "href", "Link URL"), pick(p, "variant", "Button style", ["primary", "secondary"])];
      case "embed": return [name("title"), field(p, "url", "Page URL"), number(p, "height", "Height (px)", 100, 1200)];
      case "image": return [
        p.src.startsWith("data:") ? fold("Embedded image", false, field(p, "src", "Image URL", { rows: 3, spellcheck: false }))
          : field(p, "src", "Image URL"), field(p, "alt", "Alternative text"), name("caption"),
        cols(number(p, "height", "Height (px)", 0, 1200), pick(p, "fit", "Fit", ["cover", "contain"])),
        hint("Use a height of 0 for the original proportions."),
      ];
      case "spacer": return [number(p, "height", "Height (px)", 8, 400)];
      case "stat": {
        const mode = { trend: ["flat", "up", "down"].includes(p.trend) ? p.trend : "formula" };
        return [
          name("label"), expression(p, "value", "Value or formula", "value"),
          pick(p, "format", "Format", numberChoices), cols(name("prefix"), name("suffix")),
          cols(field(p, "delta", "Change label"), pick(mode, "trend", "Trend", ["flat", "up", "down", "formula"], {
            redraw: true, after: value => { p.trend = value === "formula" ? "=" : value; },
          })),
          mode.trend === "formula" && stack(expression(p, "trend", "Trend formula", "value"),
            hint("Start with = and compare this figure to a target. Positive points up, negative points down and zero hides the arrow.")),
        ];
      }
      case "group": return [field(p, "title", "Section title"), pick(p, "layout", "Layout type", ["grid", "board"]),
        !draft.parent && toggle(p, "frame", "Presentation frame")];
      case "diagram": return diagramFields();
      case "chart": return chartFields();
      case "table": return tableFields();
      case "control": return controlFields();
      case "timeline": return [field(p, "title", "Timeline title"),
        ...repeated(p.items, "event", 300, () => ({ label: "", start: new Date().toISOString().slice(0,10) }),
          item => [field(item, "label", "Event label"), field(item, "group", "Group"),
            field(item, "start", "Start date", { type: "date" }), field(item, "end", "End date", { type: "date" }),
            hint("Leave the end date empty for a milestone."), number(item, "progress", "Progress (%)", 0, 100),
            field(item, "detail", "Details", { rows: 3 })])];
      default: return Object.keys(BLOCK_TYPES[one.type].props).map(name);
    }
  }

  function links(label, ids) {
    if (!ids.length) return null;
    return stack(small(label), el("div", { class: "ip-links" }, ids.map(id => {
      const b = byId.get(id);
      if (!b) return hint("Missing reference · " + id);
      const label = title(b);
      const go = button(b.type, "Select " + label + " · " + id, async () => {
        if (form.dataset.dirty && !(await confirmAction("Discard your draft and select “" + label + "”?", "Discard"))) return;
        ui.select([id], { reveal: true });
      }, label);
      const value = ui.model.resolved[id]?.value ?? id;
      go.append(el("code", { text: String(value) }));
      return go;
    })));
  }

  function dependencies() {
    const { deps, errors } = ui.model;
    const reads = deps[one.id] ?? [];
    const uses = base.blocks.filter(b => deps[b.id]?.includes(one.id)).map(b => b.id);
    if (!reads.length && !uses.length && !errors[one.id]) return null;
    return fold("Connections", true, links("Reads from", reads), links("Used by", uses));
  }

  function draw() {
    const host = form.parentElement;
    const scroll = host?.scrollTop;
    const focused = document.activeElement?.getAttribute("aria-label");
    for (const section of body.querySelectorAll("details")) opened.set(section.firstElementChild.textContent, section.open);
    body.replaceChildren();
    if (!selected.length) theme();
    else {
      const top = el("div", { class: "ip-head" },
        icon(one?.type || "layers"), el("strong", { text: one ? cap(one.type) : selected.length + " selected" }),
        one && el("code", { text: one.id, title: "Element ID" }));
      body.append(top);
      if (one) {
        if (p.live || p.run || p.preference) {
          const last=ui.runtime?.results.get(one.id)?.updated ?? (p.live?.source!=="website" && ui.runtime?.updated);
          const status=states[ui.runtime?.status(one.id)??"disconnected"];
          body.append(fold("Browser connection",true,
            el("strong",{text:p.live?sources[p.live.source]:p.run?actions[p.run.action]:p.preference}),
            hint(status+(last?" · "+new Date(last).toLocaleTimeString():"")),
            el("pre",{class:"ip-examples",text:JSON.stringify(p.live||p.run||p.preference,null,2)}),
            button("connect","Review connections",()=>ui.command("connections"),"Review connections")));
        }
        const error = ui.model.errors[one.id];
        if (error) body.append(el("p", { class: "ip-warning", text: error }));
        const fields = content();
        if (p.literal) fields.push(toggle(p, "literal", "Keep formulas as plain text"));
        if (fields.length) body.append(fold("Content", true, ...fields));
        body.append(fold("Visibility",!!p.when,field(p,"when","Show when"),hint("Use a formula like =COUNT(work)>0 in Present and installed apps. Leave empty to always show.")));
        if (one.type === "group") {
          const children = base.blocks.filter(b => b.parent === one.id);
          if (children.length) body.append(fold("Inside section", false, links("Children", children.map(b => b.id))));
        }
      }
      const refs = one && dependencies();
      if (refs) body.append(refs);
      body.append(layout(), styleControls());
      if (one && ["stat","table","chart","text","heading","callout","quote"].includes(one.type)) {
        body.append(fold("Formula guide", false,
          hint("Start a value with = or insert {{expression}} in text. Use element IDs as names."),
          el("code", { class: "ip-examples", text: FORMULA_HELP.examples.join("\n") }), hint(FORMULA_HELP.functions)));
      }
      body.append(el("div", { class: "ip-actions" },
        action("note", "Add note", "note"),
        action("copy", "Duplicate selection", "duplicate"),
        !one && action("group", "Group selection", "group"),
        one?.type === "group" && action("layers", "Ungroup", "ungroup"),
        action("trash", "Delete selection", "delete")));
    }
    for (const section of body.querySelectorAll("details")) {
      const key = section.firstElementChild.textContent;
      if (opened.has(key)) section.open = opened.get(key);
    }
    if (host) {
      if (focused) Array.from(body.querySelectorAll("[aria-label]")).find(n => n.getAttribute("aria-label") === focused)?.focus({ preventScroll: true });
      host.scrollTop = scroll;
    }
  }
  draw();
  return form;
}
