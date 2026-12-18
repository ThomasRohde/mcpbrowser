// App shell: loads the open canvas, runs transactions, keeps the change log,
// draws the side panel, and registers the WebMCP tools.

import * as store from "./store.js";
import {
  Tx, newDoc, newId, clone, summarize, touchedIds, toExport, fromExport, scopeCss, rebaseInverse,
} from "./model.js";
import { renderDoc } from "./render.js";
import { buildTools } from "./tools.js";

const $ = (sel) => document.querySelector(sel);
const page = $("#page");
const userCss = $("#user-css");
const channel = "BroadcastChannel" in window ? new BroadcastChannel("webmcp-canvas") : null;
const UNDO_LIMIT = 200;

let doc = null;
let queue = Promise.resolve();
let pageCssText = "";
let tools = [];
let mcpApi = null;

// ---------------------------------------------------------------------------
// Transactions
// ---------------------------------------------------------------------------

/** Run one change at a time, so concurrent tool calls never interleave. */
function serial(fn) {
  const next = queue.then(fn, fn);
  queue = next.catch(() => {});
  return next;
}

/**
 * Build a change on a copy of the doc with `build(tx)`, then save the doc and
 * its change record together. Throws (and changes nothing) if `build` throws.
 * Must run inside `serial`. If another tab saved the same canvas first, the
 * doc is reloaded and `build` runs again on the fresh copy.
 */
async function commitNow({ tool, summary = null, actor = "agent", kind = "edit", ref = null, lenient = false }, build) {
  for (let attempt = 0; ; attempt++) {
    const draft = clone(doc);
    const base = doc.updatedAt;
    const tx = new Tx(draft, lenient);
    await build(tx);
    const stackOnly = kind === "undo" || kind === "redo";
    if (!tx.ops.length && !stackOnly) {
      return { changed: false, message: tx.skipped.length ? "Nothing could be applied." : "No change.", skipped: tx.skipped };
    }
    draft.updatedAt = Math.max(Date.now(), base + 1);
    const change = {
      docId: draft.id,
      at: draft.updatedAt,
      actor,
      tool,
      kind,
      ref,
      summary: summary || summarize(tx.ops),
      ops: tx.ops,
      inverse: tx.inverse(),
    };
    let seq;
    try {
      seq = await store.commit(draft, change, base, (s, d) => {
        if (kind === "undo") {
          d.undo.pop();
          d.redo.push(ref);
        } else if (kind === "redo") {
          d.redo.pop();
          d.undo.push(ref);
        } else {
          d.undo.push(s);
          d.undo = d.undo.slice(-UNDO_LIMIT);
          d.redo = [];
        }
      });
    } catch (err) {
      if (!(err instanceof store.StaleError) || attempt >= 2) throw err;
      const fresh = await store.getDoc(doc.id);
      if (!fresh) throw new Error("This canvas was deleted in another tab.");
      doc = fresh;
      render();
      continue;
    }
    doc = draft;
    render(new Set(tx.ops.flatMap(touchedIds)));
    announce();
    return { changed: true, seq, summary: change.summary, ...(tx.skipped.length ? { skipped: tx.skipped } : {}) };
  }
}

const commit = (meta, build) => serial(() => commitNow(meta, build));

/** Undo or redo the top of a stack. Target lookup and write run as one serial step. */
function step(kind, actor) {
  return serial(async () => {
    const stack = kind === "undo" ? "undo" : "redo";
    const ref = doc[stack].at(-1);
    if (ref === undefined) return { changed: false, message: `Nothing to ${kind}.` };
    const c = await store.getChange(ref);
    const ops = kind === "undo" ? c.inverse : c.ops;
    return commitNow({ tool: kind, actor, kind, ref, lenient: true, summary: `${kind} #${ref}: ${c.summary}` }, (tx) => {
      if (tx.doc[stack].at(-1) !== ref) throw new Error("History changed in another tab. Try again.");
      ops.forEach((op) => tx.apply(op));
    });
  });
}

const undo = (actor = "agent") => step("undo", actor);
const redo = (actor = "agent") => step("redo", actor);

/**
 * Revert one earlier change without undoing later ones. Updates are undone
 * field by field: a field that changed again later is kept and reported.
 */
function revert(seq, actor = "user") {
  return serial(async () => {
    const c = await store.getChange(seq);
    if (!c || c.docId !== doc.id) throw new Error(`No change #${seq} on this canvas.`);
    const n = c.ops.length;
    return commitNow({ tool: "revert_change", actor, kind: "revert", ref: seq, lenient: true, summary: `revert #${seq}: ${c.summary}` }, (tx) => {
      c.inverse.forEach((inv, i) => {
        const op = rebaseInverse(tx.doc, c.ops[n - 1 - i], inv, tx.skipped);
        if (op) tx.apply(op);
      });
    });
  });
}

// ---------------------------------------------------------------------------
// Canvases, snapshots, import/export
// ---------------------------------------------------------------------------

function setHash(id) {
  history.replaceState(null, "", `#doc=${encodeURIComponent(id)}`);
}

const hashId = () => new URLSearchParams(location.hash.slice(1)).get("doc");

async function open(id) {
  const d = await store.getDoc(id);
  if (!d) throw new Error(`No canvas with id '${id}'.`);
  doc = d;
  setHash(d.id);
  render();
  await refreshPanel();
  return { opened: d.id, title: d.title, elements: d.blocks.length };
}

/** Create and open a canvas. Must run inside `serial`. */
async function createCanvasNow(title) {
  const d = newDoc(title && String(title).trim() ? String(title).trim() : "Untitled canvas");
  await store.putDoc(d);
  announce(d.id);
  return open(d.id);
}

// Canvas-level operations take their place in the queue before any await, so
// a later edit or snapshot always lands on the canvas they leave open.
const createCanvas = (title) => serial(() => createCanvasNow(title));

function deleteCanvas(id) {
  return serial(async () => {
    const list = await store.listDocs();
    if (!list.some((c) => c.id === id)) throw new Error(`No canvas with id '${id}'.`);
    await store.deleteDoc(id);
    announce(id);
    if (doc.id === id) {
      const rest = list.filter((c) => c.id !== id);
      if (rest.length) await open(rest[0].id);
      else await createCanvasNow();
    } else await refreshPanel();
    return { deleted: true, id, openId: doc.id };
  });
}

/** Runs in the queue, so it captures the doc after any pending edit or switch. */
function createSnapshot(name) {
  return serial(async () => {
    const snap = { id: newId("s"), docId: doc.id, name: String(name || "").trim().slice(0, 120) || new Date().toLocaleString(), at: Date.now(), canvas: clone({ title: doc.title, theme: doc.theme, css: doc.css, blocks: doc.blocks }) };
    await store.addSnapshot(snap);
    queueMicrotask(refreshPanel);
    return { id: snap.id, name: snap.name, elements: snap.canvas.blocks.length };
  });
}

function restoreSnapshot(id, actor = "user") {
  // Lookup and write share one queue slot, so later edits land after the restore.
  return serial(async () => {
    const s = await store.getSnapshot(id);
    if (!s) throw new Error(`No snapshot '${id}'.`);
    if (s.docId !== doc.id) throw new Error(`Snapshot '${id}' belongs to another canvas.`);
    return commitNow({ tool: "restore_snapshot", actor, summary: `restored snapshot '${s.name}'` }, (tx) => {
      if (s.docId !== tx.doc.id) throw new Error(`Snapshot '${id}' belongs to another canvas.`);
      tx.apply({ op: "replace", value: s.canvas });
    });
  });
}

function importJson(data, actor = "user") {
  const value = fromExport(data);
  return commit({ tool: "import_json", actor, summary: `imported '${value.title}' (${value.blocks.length} elements)` }, (tx) => tx.apply({ op: "replace", value }));
}

const fileName = (ext) => `${(doc.title || "canvas").replace(/[^\w.-]+/g, "-").replace(/^-+|-+$/g, "").toLowerCase() || "canvas"}.${ext}`;

function escapeHtml(s) {
  return String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
}

async function exportHtml() {
  if (!pageCssText) pageCssText = await (await fetch(new URL("../page.css", import.meta.url))).text();
  const copy = page.cloneNode(true);
  copy.querySelectorAll(".cv-flash").forEach((n) => n.classList.remove("cv-flash"));
  return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escapeHtml(doc.title)}</title>
<style>
html, body { margin: 0; min-height: 100%; }
${pageCssText}
${scopeCss(doc.css)}
</style>
</head>
<body>
${copy.outerHTML}
</body>
</html>
`;
}

function download(name, text, type) {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = Object.assign(document.createElement("a"), { href: url, download: name });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

// ---------------------------------------------------------------------------
// Rendering and side panel
// ---------------------------------------------------------------------------

function render(flash) {
  renderDoc(page, userCss, doc, flash);
  document.title = `${doc.title} · WebMCP Canvas`;
  $("#title").value = doc.title;
  $("#empty").hidden = doc.blocks.length > 0;
  $("#undo").disabled = !doc.undo.length;
  $("#redo").disabled = !doc.redo.length;
  $("#stage").dataset.mode = doc.theme.mode;
  queueMicrotask(refreshPanel);
}

function node(tag, attrs = {}, ...kids) {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === "text") n.textContent = v;
    else if (k === "class") n.className = v;
    else if (k.startsWith("on")) n.addEventListener(k.slice(2), v);
    else n.setAttribute(k, v === true ? "" : v);
  }
  for (const c of kids.flat()) if (c) n.append(c);
  return n;
}

const timeFmt = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit" });
const dateFmt = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

let panelBusy = false;
let panelDirty = false;
async function refreshPanel() {
  if (!doc) return;
  if (panelBusy) {
    panelDirty = true;
    return;
  }
  panelBusy = true;
  panelDirty = false;
  try {
    const [canvases, changes, snaps] = await Promise.all([store.listDocs(), store.listChanges(doc.id, 100), store.listSnapshots(doc.id)]);

    $("#canvas-select").replaceChildren(...canvases.map((c) => node("option", { value: c.id, selected: c.id === doc.id, text: c.title })));

    const reverted = new Set(changes.filter((c) => c.kind === "revert" || c.kind === "undo").map((c) => c.ref));
    $("#changes").replaceChildren(
      ...(changes.length
        ? changes.map((c) =>
            node("li", { class: `change ${c.actor} ${reverted.has(c.seq) ? "reverted" : ""}` },
              node("div", { class: "change-head" },
                node("span", { class: "seq", text: `#${c.seq}` }),
                node("span", { class: `actor ${c.actor}`, text: c.actor }),
                node("span", { class: "tool", text: c.tool }),
                node("time", { datetime: new Date(c.at).toISOString(), title: dateFmt.format(c.at), text: timeFmt.format(c.at) })),
              node("div", { class: "change-summary", text: c.summary }),
              node("button", { class: "link", title: "Undo just this change", text: "Revert", onclick: () => revert(c.seq, "user").catch(toast) })))
        : [node("li", { class: "muted", text: "No changes yet." })]),
    );

    $("#snapshots").replaceChildren(
      ...(snaps.length
        ? snaps.map((s) =>
            node("li", { class: "snap" },
              node("div", {}, node("strong", { text: s.name }), node("div", { class: "muted", text: `${dateFmt.format(s.at)} · ${s.canvas.blocks.length} elements` })),
              node("div", { class: "row" },
                node("button", { class: "link", text: "Restore", onclick: () => restoreSnapshot(s.id, "user").catch(toast) }),
                node("button", { class: "link danger", text: "Delete", onclick: async () => { await store.deleteSnapshot(s.id); refreshPanel(); } }))))
        : [node("li", { class: "muted", text: "No snapshots yet." })]),
    );
  } finally {
    panelBusy = false;
    if (panelDirty) refreshPanel();
  }
}

function drawToolList() {
  $("#tool-count").textContent = String(tools.length);
  $("#tools").replaceChildren(
    ...tools.map((t) =>
      node("li", {},
        node("details", {},
          node("summary", {}, node("code", { text: t.name }), t.annotations?.readOnlyHint ? node("span", { class: "badge", text: "read" }) : null),
          node("p", { text: t.description })))),
  );
}

function setStatus() {
  const pill = $("#mcp-status");
  if (mcpApi) {
    pill.textContent = `WebMCP · ${tools.length} tools`;
    pill.className = "pill ok";
    pill.title = `Tools registered with ${mcpApi}.`;
  } else {
    pill.textContent = "WebMCP not found";
    pill.className = "pill warn";
    pill.title = "Open this page in MCP Browser (or another WebMCP-enabled browser) so an agent can use its tools.";
  }
}

let toastTimer = null;
function toast(err) {
  const t = $("#toast");
  t.textContent = err instanceof Error ? err.message : String(err);
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (t.hidden = true), 4000);
}

function confirmDialog(message) {
  return new Promise((resolve) => {
    const dlg = $("#confirm");
    $("#confirm-text").textContent = message;
    dlg.returnValue = "";
    dlg.addEventListener("close", () => resolve(dlg.returnValue === "yes"), { once: true });
    dlg.showModal();
  });
}

// ---------------------------------------------------------------------------
// Cross-tab sync
// ---------------------------------------------------------------------------

function announce(id = doc.id) {
  channel?.postMessage({ docId: id });
}

channel?.addEventListener("message", (e) => {
  serial(async () => {
    if (doc && e.data?.docId === doc.id) {
      const d = await store.getDoc(doc.id);
      if (d) {
        doc = d;
        render();
      } else {
        // Deleted in another tab: move to another canvas, or start a new one.
        const rest = await store.listDocs();
        if (rest.length) await open(rest[0].id);
        else {
          const fresh = newDoc("Untitled canvas");
          await store.putDoc(fresh);
          await open(fresh.id);
        }
        toast("That canvas was deleted in another tab.");
      }
    }
    await refreshPanel();
  });
});

// ---------------------------------------------------------------------------
// WebMCP registration
// ---------------------------------------------------------------------------

function registerTools() {
  if (mcpApi) return true;
  const docMc = document.modelContext;
  const navMc = navigator.modelContext;
  try {
    if (docMc && typeof docMc.registerTool === "function") {
      tools.forEach((t) => docMc.registerTool(t));
      mcpApi = "document.modelContext";
    } else if (navMc && typeof navMc.registerTool === "function") {
      tools.forEach((t) => navMc.registerTool(t));
      mcpApi = "navigator.modelContext";
    } else if (navMc && typeof navMc.provideContext === "function") {
      navMc.provideContext({ tools });
      mcpApi = "navigator.modelContext";
    }
  } catch (err) {
    console.error("WebMCP registration failed", err);
  }
  setStatus();
  return !!mcpApi;
}

// ---------------------------------------------------------------------------
// Boot
// ---------------------------------------------------------------------------

const api = {
  doc: () => doc,
  commit,
  undo: () => undo("agent"),
  redo: () => redo("agent"),
  revert,
  history: (limit) => store.listChanges(doc.id, Math.min(200, Math.max(1, Number(limit) || 20))),
  createSnapshot,
  snapshots: () => store.listSnapshots(doc.id),
  restoreSnapshot,
  exportJson: async () => toExport(doc),
  importJson,
  exportHtml,
  fileName,
  listCanvases: () => store.listDocs(),
  createCanvas,
  openCanvas: (id) => serial(() => open(String(id))),
  deleteCanvas,
  confirm: confirmDialog,
};

function wireUi() {
  $("#undo").addEventListener("click", () => undo("user").catch(toast));
  $("#redo").addEventListener("click", () => redo("user").catch(toast));
  $("#canvas-select").addEventListener("change", (e) => serial(() => open(e.target.value)).catch(toast));
  $("#new-canvas").addEventListener("click", () => createCanvas().catch(toast));
  $("#title").addEventListener("change", (e) => {
    const t = e.target.value.trim().slice(0, 200);
    if (!t || t === doc.title) return void (e.target.value = doc.title);
    commit({ tool: "set_title", actor: "user" }, (tx) => tx.apply({ op: "meta", key: "title", value: t })).catch(toast);
  });
  $("#toggle-panel").addEventListener("click", () => document.body.classList.toggle("panel-hidden"));
  for (const tab of document.querySelectorAll("[data-tab]")) {
    tab.addEventListener("click", () => {
      document.querySelectorAll("[data-tab]").forEach((t) => t.setAttribute("aria-selected", String(t === tab)));
      document.querySelectorAll("[data-pane]").forEach((p) => (p.hidden = p.dataset.pane !== tab.dataset.tab));
    });
  }
  $("#snapshot-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const input = $("#snapshot-name");
    createSnapshot(input.value).then(() => (input.value = "")).catch(toast);
  });
  $("#export-json").addEventListener("click", () => download(fileName("json"), JSON.stringify(toExport(doc), null, 2), "application/json"));
  $("#export-html").addEventListener("click", async () => download(fileName("html"), await exportHtml(), "text/html"));
  $("#import-file").addEventListener("change", async (e) => {
    const f = e.target.files[0];
    e.target.value = "";
    if (f) importJson(await f.text(), "user").catch(toast);
  });
  $("#delete-canvas").addEventListener("click", async () => {
    const { id, title } = doc; // capture now: another canvas may open while the dialog is up
    if (await confirmDialog(`Delete '${title}' with its history and snapshots? This cannot be undone.`)) deleteCanvas(id).catch(toast);
  });
  document.addEventListener("keydown", (e) => {
    if (!(e.ctrlKey || e.metaKey) || e.target.matches("input, textarea")) return;
    const k = e.key.toLowerCase();
    if (k === "z" && !e.shiftKey) { e.preventDefault(); undo("user").catch(toast); }
    else if (k === "y" || (k === "z" && e.shiftKey)) { e.preventDefault(); redo("user").catch(toast); }
  });
  window.addEventListener("hashchange", () => {
    const id = hashId();
    if (id && id !== doc?.id) serial(() => open(id)).catch(toast);
  });
}

let markReady;
const ready = new Promise((r) => (markReady = r));

async function boot() {
  wireUi();
  // Tool calls that arrive before the first canvas is loaded wait for it.
  tools = buildTools(api).map((t) => ({ ...t, execute: (args, client) => ready.then(() => t.execute(args || {}, client)) }));
  drawToolList();
  // Exposed for the browser console and for automated tests.
  window.canvasTools = Object.fromEntries(tools.map((t) => [t.name, (args = {}) => t.execute(args, null)]));

  // Register before the first await, so agents see the tools as soon as the
  // page loads. Tools that need a doc wait on the boot queue below.
  if (!registerTools()) {
    for (const ms of [300, 1000, 3000]) setTimeout(registerTools, ms);
  }

  await serial(async () => {
    const want = hashId();
    let d = want ? await store.getDoc(want) : null;
    if (!d) {
      const list = await store.listDocs();
      d = list.length ? await store.getDoc(list[0].id) : null;
    }
    if (!d) {
      d = newDoc("My first canvas");
      await store.putDoc(d);
    }
    await open(d.id);
  });
  markReady();
}

boot().catch((err) => {
  console.error(err);
  toast(err);
});
