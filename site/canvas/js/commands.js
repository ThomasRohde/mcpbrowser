// Both the UI and agents submit operations here. A draft can be inspected
// without writing it, then committed once by the session.
import {
  BLOCK_TYPES, STYLE_DOC, THEME_DOC, Tx, applyOp, blockSummary, cleanThread, clone, findIndex,
  newId, normalizeBlock, normalizeCss, normalizeTheme, resolvePosition, validateTree,
} from "./model.js";
import { calculate, remapProps } from "./calc.js";

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
export const revision = d => d.id + ":" + d.updatedAt;
export const blockAt = (doc, id) => doc.blocks[findIndex(doc, id)];

export function treeIds(doc, roots) {
  const ids = new Set(roots);
  for (let i = 0; i < 9; i++) {
    const n = ids.size;
    for (const b of doc.blocks) if (ids.has(b.parent)) ids.add(b.id);
    if (ids.size === n) break;
  }
  return ids;
}

function checkKeys(input, known, label) {
  if (input === undefined) return;
  if (!input || typeof input !== "object" || Array.isArray(input)) throw Error(label + " must be an object.");
  for (const k of Object.keys(input)) if (!Object.hasOwn(known, k)) {
    throw Error("Unknown " + label + " field '" + k + "'. Choose from " + Object.keys(known).join(", ") + ".");
  }
}

function changeBlock(tx, a, cur) {
  const type = a.type ?? cur?.type;
  if (!Object.hasOwn(BLOCK_TYPES, type)) throw Error("Unknown type '" + type + "'. Call canvas_guide.");
  checkKeys(a.props, { ...BLOCK_TYPES[type].props, literal: "", when:"" }, type);
  checkKeys(a.style ?? {}, STYLE_DOC, "style");
  if (a.span != null && (!Number.isInteger(a.span) || a.span < 1 || a.span > 12)) throw Error("Width span must be an integer from 1 to 12.");
  const props = a.replaceProps || type !== cur?.type ? { ...a.props } : { ...cur.props, ...a.props };
  if (a.props?.literal === undefined && (a.props?.value != null || a.props?.text != null)) delete props.literal;
  const block = normalizeBlock({
    id: cur?.id ?? a.id, type, props, parent: a.parent ?? cur?.parent, span: a.span ?? cur?.span,
    box: a.box === undefined ? cur?.box : a.box,
    style: a.style === null ? {} : { ...cur?.style, ...a.style },
  });
  if (!cur) tx.apply({ op: "insert", block, index: resolvePosition(tx.doc, a.position) });
  else if (!same(block, cur)) tx.apply({ op: "update", block });
  return block.id;
}

function note(tx, a, actor) {
  const threads = clone(tx.doc.threads);
  const at = Date.now();
  let id;
  if (a.action === "comment") {
    if (a.target) blockAt(tx.doc, a.target);
    id = newId("n");
    threads.push(cleanThread({ id, text: a.text, target: a.target, actor, at, region: a.region, quote: a.quote }));
  } else {
    id = a.id;
    const i = threads.findIndex(t => t.id === id);
    if (i < 0) throw Error("Unknown note id. Read canvas_context for open notes.");
    const t = threads[i];
    if (a.text?.trim()) t.replies.push({ actor, at, text: a.text });
    if (a.action === "resolve") t.resolved = a.resolved !== false;
    else if (!a.text?.trim()) throw Error("Provide reply text.");
    threads[i] = cleanThread(t);
  }
  tx.apply({ op: "meta", key: "threads", value: threads });
  return id;
}

const fieldsByAction = {
  add: "id type props span parent box position style",
  update: "id type props span parent box replaceProps style",
  move: "id span parent box position",
  cells: "id cells",
  delete: "id", title: "value", theme: "value", css: "value",
  comment: "text target quote region", reply: "id text", resolve: "id text resolved",
};

const issueLimit = 20;

function run(tx, a, actor) {
  if (!a || typeof a.action !== "string" || !Object.hasOwn(fieldsByAction,a.action)) throw Error("Unknown action. Call canvas_guide for supported operations.");
  const allowed = fieldsByAction[a.action].split(" ");
  for (const k of Object.keys(a)) if (k !== "action" && !allowed.includes(k)) {
    throw Error("Unexpected field '" + k + "' on " + a.action + ". Use " + allowed.join(", ") + ".");
  }
  if (a.position != null) {
    checkKeys(a.position,{before:1,after:1,index:1},"position");
    if (Object.keys(a.position).length !== 1 || !(a.position.before || a.position.after || Number.isInteger(a.position.index)))
      throw Error("Choose exactly one position: before, after or index.");
  }
  if (a.box != null) checkKeys(a.box,{x:1,y:1,h:1},"box");
  if (a.region != null) {
    checkKeys(a.region,{x:1,y:1,h:1,w:1,parent:1},"region");
    const board = blockAt(tx.doc,a.target);
    if (board.props.layout !== "board" || (a.region.parent && a.region.parent !== a.target) || a.region.x+a.region.w > 12)
      throw Error("Set target to the board id and use a region within its 12 columns.");
  }
  const { doc } = tx;
  switch (a.action) {
    case "add": return changeBlock(tx, a);
    case "update": return changeBlock(tx, a, blockAt(doc, a.id));
    case "cells": {
      const current = blockAt(doc,a.id);
      if (current.type !== "table" || current.props.source || current.props.live) throw Error("Edit a source table. Linked views and calculated columns are read-only.");
      if (!Array.isArray(a.cells) || !a.cells.length || a.cells.length>10000) throw Error("Send 1–10,000 cell edits.");
      const {columns} = current.props;
      const rows = clone(current.props.rows);
      const failures = [];
      for (const [i,c] of a.cells.entries()) {
        try {
          checkKeys(c,{row:1,column:1,value:1},"cell");
          const col = typeof c?.column === "string" ? columns.indexOf(c.column) : c?.column;
          if (!Number.isInteger(c?.row) || !rows[c.row] || !Number.isInteger(col) || col<0 || col>=columns.length ||
              !(c.value === null || typeof c.value === "string" || typeof c.value === "boolean" || Number.isFinite(c.value))) {
            throw Error("Use an existing zero-based source row, column name or index, and a scalar value.");
          }
          if (typeof c.column==="string" && columns.lastIndexOf(c.column)!==col) throw Error("Ambiguous column name. Use its index.");
          rows[c.row][col] = c.value;
        } catch (error) {
          failures.push({cell:i, message:error.message});
          if (failures.length > issueLimit) break;
        }
      }
      if (failures.length) throw Object.assign(Error("Invalid cells."), { failures });
      return changeBlock(tx,{props:{rows}},current);
    }
    case "move": {
      const current = blockAt(doc, a.id);
      if (a.parent !== undefined || a.box !== undefined || a.span !== undefined) changeBlock(tx, a, current);
      if (a.position) {
        const index = resolvePosition(doc, a.position, a.id);
        if (index !== findIndex(doc, a.id)) tx.apply({ op: "move", id: a.id, index });
      }
      return a.id;
    }
    case "delete": {
      blockAt(doc, a.id);
      const ids = treeIds(doc, [a.id]);
      for (const b of doc.blocks.slice().reverse()) if (ids.has(b.id)) tx.apply({ op: "delete", id: b.id });
      return a.id;
    }
    case "title": {
      if (typeof a.value !== "string") throw Error("Provide a title string.");
      const title = String(a.value || "").trim().slice(0, 200);
      if (!title) throw Error("Set value to a non-empty title.");
      tx.apply({ op: "meta", key: "title", value: title });
      break;
    }
    case "theme":
      if (a.value == null) throw Error("Provide a theme object.");
      checkKeys(a.value, THEME_DOC, "theme");
      tx.apply({ op: "meta", key: "theme", value: normalizeTheme({ ...doc.theme, ...a.value }) });
      break;
    case "css":
      if (typeof a.value !== "string") throw Error("Provide a CSS string.");
      tx.apply({ op: "meta", key: "css", value: normalizeCss(a.value) });
      break;
    case "comment": case "resolve": case "reply": return note(tx, a, actor);
    default: throw Error("Unknown action. Call canvas_guide for supported operations.");
  }
}

export function prepare(doc, operations, actor = "user") {
  if (!Array.isArray(operations) || operations.length < 1 || operations.length > 2000) throw Error("Send 1–2,000 operations.");
  const tx = new Tx(clone(doc));
  tx.ids = [];
  const issues = [], origins = new Map();
  function report(message, operation, cell) {
    if (issues.length > issueLimit) return;
    const action = String(operations[operation]?.action || "unknown").slice(0,40);
    const path = operation == null ? "document" : "operations[" + operation + "] (" + action + ")" +
      (cell == null ? "" : ".cells[" + cell + "]");
    issues.push({ operation, cell, path, message:message.slice(0,500) });
  }
  for (const [i,a] of operations.entries()) {
    const checkpoint = tx.ops.length;
    try {
      const id = run(tx, a, actor);
      tx.ids.push(id);
      if (id) origins.set(id, i);
    } catch (err) {
      // A move can change a block before its position is checked. Roll back
      // just this operation in the scratch document and keep checking.
      while (tx.ops.length > checkpoint) {
        applyOp(tx.doc, tx.inverses.pop());
        tx.ops.pop();
      }
      if (err.failures) for (const item of err.failures) report(item.message, i, item.cell);
      else report(err.message, i);
      if (issues.length > issueLimit) break;
    }
  }
  // Parents may be added after their children in the same batch.
  if (issues.length <= issueLimit) {
    try { validateTree(tx.doc, (message, id) => report(message, origins.get(id))); }
    catch (err) { report(err.message); }
  }
  if (issues.length) {
    const truncated = issues.length > issueLimit;
    if (truncated) issues.pop();
    const message = issues.map(issue => issue.path + ": " + issue.message).join("\n");
    throw Object.assign(Error(message), { issues, truncated });
  }
  return tx;
}

// A copied group carries its descendants, including local formula references.
// Outside references keep pointing at their original elements.
export function copies(blocks, destination, after, sourceTables = {}) {
  const ids = Object.fromEntries(blocks.map(b => [b.id, newId()]));
  const { tables } = calculate({ blocks });
  return blocks.map(b => {
    const nested = Object.hasOwn(ids, b.parent);
    const parent = nested ? ids[b.parent] : destination ?? b.parent;
    const prop = remapProps(b.type, b.props, ids, tables[b.props.source]?.columns ?? sourceTables[b.props.source]?.columns);
    const result = {
      ...b, action: "add", id: ids[b.id], props: prop, parent,
      ...(!nested && b.box && { box: { ...b.box, y: Math.min(200, b.box.y + b.box.h) } }),
      ...(after && { position: { after } }),
    };
    after = result.id;
    return result;
  });
}

function excerpts(before, after) {
  const str = v => v === undefined ? "—" : typeof v === "string" ? v : JSON.stringify(v);
  const a = str(before), b = str(after);
  let at = 0;
  while (at < a.length && a[at] === b[at]) at++;
  const cut = s => {
    if (s.length <= 160) return s;
    const start = Math.max(0,Math.min(s.length-158,at-45));
    return (start ? "…" : "") + s.slice(start,start+158) + (start+158 < s.length ? "…" : "");
  };
  return { before:cut(a), after:cut(b) };
}

export function diffContent(a, b, limit = 100) {
  const diff = [];
  const push = (id, field, before, after, row) => {
    if (diff.length >= limit || same(before, after)) return;
    if (field === "rows" && Array.isArray(before) && Array.isArray(after)) {
      push(id, "Row count", before.length, after.length);
      for (let i=0; i<Math.max(before.length,after.length) && diff.length<limit; i++)
        push(id,"Row " + (i+1),before[i],after[i],i);
      return;
    }
    diff.push({ id, field, ...(row != null && {row}), ...excerpts(before,after) });
  };
  const fields = (id, label, old, updated) => {
    for (const key of new Set([...Object.keys(old || {}), ...Object.keys(updated || {})])) {
      push(id, label + key, old?.[key], updated?.[key]);
    }
  };
  push("", "Title", a.title, b.title);
  fields("", "Theme · ", a.theme, b.theme);
  push("", "Custom CSS", a.css, b.css);
  const old = new Map(a.blocks.map(item => [item.id, item]));
  const next = new Map(b.blocks.map(item => [item.id, item]));
  for (const item of a.blocks) if (!next.has(item.id)) push(item.id, "Removed " + item.type, blockSummary(item), undefined);
  for (const item of b.blocks) {
    const was = old.get(item.id);
    if (!was) { push(item.id, "Added " + item.type, undefined, blockSummary(item)); continue; }
    for (const k of ["type", "span", "parent", "box"]) push(item.id, k, was[k], item[k]);
    fields(item.id, "", was.props, item.props);
    fields(item.id, "Style · ", was.style, item.style);
  }
  const order = [...old.keys()].filter(k => next.has(k));
  const reordered = [...next.keys()].filter(k => old.has(k));
  reordered.forEach((k, i) => { if (order[i] !== k && diff.length < limit) push(k, "Order", order.indexOf(k) + 1, i + 1); });
  const previous = new Map((a.threads || []).map(t=>[t.id,t]));
  const current = new Map((b.threads || []).map(t=>[t.id,t]));
  for (const id of new Set([...previous.keys(), ...current.keys()])) {
    const from = previous.get(id), to = current.get(id);
    const target = to?.target || from?.target;
    push(target,"Note " + id,from?.text,to?.text);
    if (from && to) push(target,"Note " + id + " · status",from.resolved ? "Resolved" : "Open",to.resolved ? "Resolved" : "Open");
    const l = from?.replies || [], r = to?.replies || [];
    for (let i=0; i<Math.max(l.length,r.length) && diff.length<limit; i++) {
      const by = (r[i] ?? l[i]).actor === "agent" ? "Agent" : "Author";
      push(target,by + " reply " + (i+1) + " · " + id,l[i]?.text,r[i]?.text);
    }
  }
  return diff;
}

export function changeDiff(change) {
  const diff = [];
  const empty = { blocks: [], threads: [] };
  for (const [i, op] of change.ops.entries()) {
    const inv = change.inverse.at(-1 - i);
    if (op.op === "move") diff.push({ id: op.id, field: "Order", before: inv.index + 1, after: op.index + 1 });
    else if (op.op === "replace") diff.push(...diffContent(inv.value, op.value));
    else if (op.op === "meta") diff.push(...diffContent({ ...empty, [op.key]: inv.value }, { ...empty, [op.key]: op.value }));
    else diff.push(...diffContent({ ...empty, blocks: inv.block ? [inv.block] : [] }, { ...empty, blocks: op.block ? [op.block] : [] }));
    if (diff.length >= 100) break;
  }
  return diff.slice(0,100);
}
