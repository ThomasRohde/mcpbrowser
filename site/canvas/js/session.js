// The only writer. Saved revisions combine id and monotonically increasing
// timestamp. Temporary preview inputs have their own in-memory revision.
import * as store from "./store.js";
import {
  Tx, clone, contentOf, fromExport, migrate, migrateChange, newDoc, newId, rebaseInverse,
  summarize, touchedIds, validateTree,
} from "./model.js";
import { changeDiff, prepare, revision } from "./commands.js";
import { calculate } from "./calc.js";

const conflict = () => Object.assign(Error("The canvas changed. Read the current context and retry against its revision."), { code: "stale" });
const summary = tx => summarize(tx.ops).slice(0, 180);
const stackLimit = 200;

function observations(model, requested) {
  const ids = requested ?? Object.keys(model.values).slice(0,30);
  if (!Array.isArray(ids) || ids.length > 30) throw Error("Observe up to 30 element ids.");
  return Object.fromEntries(ids.map(id => {
    if (typeof id !== "string" || !Object.hasOwn(model.resolved,id)) throw Error("Unknown observation id '" + id + "'.");
    const value = model.errors[id] ? { error:model.errors[id] } :
      model.tables[id] ? { rows:model.tables[id].rows.length } :
      Object.hasOwn(model.values,id) ? model.values[id] : model.resolved[id].text ?? null;
    return [id, typeof value === "string" && value.length > 400 ? value.slice(0,399)+"…" : value];
  }));
}

export class Session {
  doc = null;
  example = null;
  trial = null;
  pending = [];
  queue = Promise.resolve();
  onChange = () => {};
  onMessage = () => {};
  onRecovery = () => {};
  editing = () => null;
  editingIds = () => new Set();
  reviewOnly = false;

  constructor() {
    this.channel = globalThis.BroadcastChannel && new BroadcastChannel("webmcp-canvas");
    this.channel?.addEventListener("message", e => this.run(async () => {
      if (e.data?.docId === this.doc?.id) await this.refresh();
      else this.onChange({ library: true });
    }).catch(this.report));
  }

  report = err => this.onMessage(err.message);

  run(fn) {
    const next = this.queue.then(fn, fn);
    this.queue = next.catch(() => {});
    return next;
  }

  announce(id = this.doc.id) { this.channel?.postMessage({ docId: id }); }
  get temporary() { return !!(this.example || this.trial); }
  get revision() { return this.trial?.revision ?? revision(this.doc); }
  check(expected) { if (expected !== this.revision) throw conflict(); }

  // A URL preview can explore an example or vary saved inputs without
  // touching storage. Keep reads, validation and exports on the visible model.
  tryInput(id, props) {
    const doc = this.doc;
    return this.run(() => {
      if (doc.id !== this.doc.id) throw conflict();
      const {doc: next} = prepare(this.doc, [{action:"update",id,props}]);
      const original = this.trial?.original ?? this.doc;
      this.trial = {original,revision:newId("trial")};
      this.doc = next;
      this.onChange({previous:doc});
    });
  }

  resetInputs() {
    return this.run(() => {
      if (!this.trial) return;
      const previous = this.doc;
      this.doc = this.trial.original;
      this.trial = null;
      this.onChange({previous});
    });
  }

  requireSaved() {
    if (this.temporary) throw Object.assign(Error("This is an unsaved preview."), {
      code:"preview", recover:"Call canvas_open with the current id to edit a local copy with these inputs. Use the returned revision.",
    });
  }

  async guard(fn) {
    try { return await fn(); }
    catch (err) {
      if (!(err instanceof store.StaleError)) throw err;
      await this.refresh();
      throw conflict();
    }
  }

  async refresh() {
    const latest = await store.getDoc(this.doc.id);
    if (!latest) {
      this.onMessage("This canvas was deleted in another tab.");
      return this.startNow();
    }
    const old = this.doc;
    this.pending = await store.listProposals(latest.id);
    if (latest.updatedAt !== old.updatedAt) {
      this.doc = migrate(latest);
      if (this.trial) this.onMessage("Saved canvas changed in another tab. Preview inputs reset.");
      this.trial = null;
      this.onChange({ remote: true, previous: old });
    } else this.onChange({ library: true });
  }

  async startNow(preview = false) {
    const list = await store.listDocs();
    for (const item of list) {
      try { return await this.openNow(item.id, preview); }
      catch (err) { if (err.code !== "incompatible") throw err; }
    }
    return this.createNow();
  }

  async openNow(id, preview = false) {
    const stored = await store.getDoc(id);
    let d;
    try { d = migrate(stored); }
    catch (err) {
      this.onRecovery(stored,err);
      throw Object.assign(Error("Could not open this canvas. The original is unchanged."),{code:"incompatible"});
    }
    if (!d) throw Error("No saved canvas with that id in this browser.");
    return this.show(d, await store.listProposals(id), preview);
  }

  show(d, pending, preview, example = null) {
    this.example = example;
    this.trial = null;
    this.pending = pending;
    this.doc = d;
    this.onChange({ opened: true, preview });
    return { id:d.id, title: d.title, revision: this.revision, elements: d.blocks.length };
  }

  openLink({id, example, preview}) {
    return this.run(async () => {
      if (example && preview) return this.show({...newDoc(),...fromExport(example)}, [], true, example.id);
      if (example) return this.createNow(null,example);
      if (id) return this.openNow(id,preview);
      return this.startNow(preview);
    });
  }

  editCopyNow() {
    if (!this.temporary) throw conflict();
    const title = this.doc.title + (this.example ? "" : " copy");
    return this.createNow(title,{...contentOf(this.doc),title});
  }

  open(id) { return this.run(() => this.openNow(id)); }

  async createNow(title = "Untitled canvas", content = null) {
    const doc = newDoc(title);
    if (content) Object.assign(doc, fromExport(content));
    await store.putDoc(doc);
    this.announce(doc.id);
    return this.openNow(doc.id);
  }

  create(title, content) { return this.run(() => this.createNow(title, content)); }

  remove(expected) {
    return this.run(() => this.guard(async () => {
      this.requireSaved();
      this.check(expected);
      await store.deleteDoc(this.doc.id, this.doc.updatedAt);
      this.announce();
      return this.startNow();
    }));
  }

  // The host can cancel up to the durable commit boundary. Once a transaction
  // has started, report its real outcome even if the request was cancelled.
  async save(tx, meta) {
    const base = this.doc;
    const { doc: draft, ops, skipped } = tx;
    const { actor, tool, kind = "edit", ref = null, proposalId, signal } = meta;
    if (!ops.length) return { changed: false, revision: this.revision, skipped };
    if (actor === "agent") {
      const locked = this.editing();
      const ids = this.editingIds();
      if (locked && ops.some(op => op.op === "replace" || ids.has(op.block?.id ?? op.id) ||
        op.key === locked || (locked === "$page" && ["theme","css"].includes(op.key)))) {
        throw Error("An author is editing this element. Propose the change or wait for them to finish.");
      }
    }
    validateTree(draft);
    draft.updatedAt = Math.max(Date.now(), base.updatedAt + 1);
    const change = {
      version: 2, docId: draft.id, at: draft.updatedAt, actor, tool, kind, ref,
      summary: String(meta.summary || summary(tx)).slice(0, 200),
      ops, inverse: tx.inverse(),
      ...(proposalId && { proposalId, approvedBy: "user" }),
    };
    signal?.throwIfAborted?.();
    const seq = await store.commit(draft, change, base.updatedAt, s => {
      if (kind === "undo") {
        draft.undo.pop();
        draft.redo.push(ref);
      } else if (kind === "redo") {
        draft.redo.pop();
        draft.undo.push(ref);
      } else {
        draft.undo = [...draft.undo, s].slice(-stackLimit);
        draft.redo = [];
      }
    }, proposalId);
    this.doc = draft;
    if (proposalId) this.pending = this.pending.filter(p => p.id !== proposalId);
    this.announce();
    this.onChange({ change: { ...change, seq }, ids: new Set(ops.flatMap(touchedIds)), previous: base });
    return { changed: true, seq, revision: this.revision, summary: change.summary, ...(skipped.length && { skipped }) };
  }

  edit(operations, options = {}) {
    const { actor = "user", mode = "apply", signal } = options;
    const docId = this.doc.id;
    return this.run(() => this.guard(async () => {
      if (docId !== this.doc.id) throw conflict();
      if (actor === "agent" || options.revision) this.check(options.revision);
      if (mode !== "validate") this.requireSaved();
      if (!["validate","propose","apply"].includes(mode)) throw Error("Mode must be apply, validate or propose.");
      const tx = prepare(this.doc, operations, actor);
      const label = String(options.summary || summary(tx)).slice(0, 180);
      const meta = { actor, tool: options.tool || "edit", summary: label, signal };
      const result = { ids: tx.ids, revision: this.revision };
      if (actor === "agent" || mode !== "apply") {
        const model = calculate(tx.doc);
        result.errors = model.errors;
        if (mode === "validate" || options.observe) result.values = observations(model,options.observe);
      }
      if (mode === "validate") return { ...result, valid: true, diff: changeDiff({ ops: tx.ops, inverse: tx.inverse() }) };
      const deletes = tx.ops.some(op => op.op === "delete");
      if (mode === "propose" || (actor === "agent" && (this.reviewOnly || deletes))) {
        if (!tx.ops.length) return { ...result, changed: false };
        if (this.pending.length >= 20) throw Error("Review existing proposals before adding another.");
        const item = { id: newId("p"), docId, base: this.doc.updatedAt, summary: label, ops: tx.ops, at: Date.now() };
        signal?.throwIfAborted?.();
        await store.addProposal(item);
        this.pending.push(item);
        this.announce();
        this.onChange({ proposal: item, library: true });
        return { ...result, changed: false, proposal: item.id, status: "Awaiting human review. No document changes yet." };
      }
      return { ...result, ...await this.save(tx, meta) };
    }));
  }

  preview(id) {
    const item = this.pending.find(p => p.id === id);
    if (!item) throw Error("This proposal is no longer pending.");
    if (item.docId !== this.doc.id || item.base !== this.doc.updatedAt) throw conflict();
    const tx = new Tx(clone(this.doc));
    for (const op of item.ops) tx.apply(op);
    validateTree(tx.doc);
    return { tx, item, diff: changeDiff({ ops: tx.ops, inverse: tx.inverse() }) };
  }

  review(id, accept) {
    return this.run(() => this.guard(async () => {
      if (accept) {
        this.requireSaved();
        const { item, tx } = this.preview(id);
        return this.save(tx, { actor: "agent", tool: "proposal", proposalId: id, summary: item.summary });
      }
      if (!this.pending.some(p => p.id === id)) throw Error("No such proposal.");
      await store.rejectProposal(id);
      this.pending = this.pending.filter(p => p.id !== id);
      this.announce();
      this.onChange({ library: true });
    }));
  }

  history(limit = 50) { return store.listChanges(this.doc.id, limit); }
  snapshots() { return store.listSnapshots(this.doc.id); }
  list() { return store.listDocs(); }

  step(kind, { seq, actor = "user", revision: expected, signal } = {}) {
    const id = this.doc.id;
    return this.run(() => this.guard(async () => {
      this.requireSaved();
      if (id !== this.doc.id) throw conflict();
      if (actor === "agent" || expected) this.check(expected);
      if (actor === "agent" && this.reviewOnly) throw Error("The author has restricted changes to proposals. Ask them to change history.");
      if (!["undo", "redo", "revert"].includes(kind)) throw Error("Choose undo, redo or revert.");
      const ref = kind === "revert" ? seq : this.doc[kind].at(-1);
      if (!Number.isInteger(ref)) throw Error("No change to " + kind + ".");
      const saved = await store.getChange(ref);
      if (!saved || saved.docId !== id) throw Error("No such change on this canvas.");
      const c = migrateChange(saved);
      const tx = new Tx(clone(this.doc));
      for (const [i, raw] of (kind === "redo" ? c.ops : c.inverse).entries()) {
        const op = kind === "revert" ? rebaseInverse(tx.doc, c.ops.at(-1 - i), raw, tx.skipped) : raw;
        if (!op) continue;
        if (kind === "revert" && op.op === "insert" && tx.doc.blocks.some(b => b.id === op.block.id)) {
          tx.skipped.push("An element with that id already exists.");
          continue;
        }
        tx.apply(op);
      }
      if (kind === "revert" && tx.ops.length) {
        // A field may be individually unchanged yet no longer removable.
        // Test the whole inverse, so references removed together are fine.
        const before = calculate(this.doc), after = calculate(tx.doc);
        const ids = new Set(tx.doc.blocks.map(b=>b.id));
        const lost = new Set(this.doc.blocks.filter(b=>!ids.has(b.id)).map(b=>b.id));
        const dependencies = tx.doc.blocks.filter(b=>lost.has(b.props.target) ||
          after.deps[b.id]?.some(input=>lost.has(input)) || (after.errors[b.id] && !before.errors[b.id]));
        if (dependencies.length) {
          tx.skipped.push("Revert would break " + dependencies.slice(0,5).map(b=>b.id).join(", ") + ". Update those references first.");
          return { changed:false, revision:this.revision, skipped:tx.skipped };
        }
      }
      if (actor === "agent" && tx.ops.some(op=>op.op==="delete" || op.op==="replace")) {
        throw Error("This history change would remove or replace content. Propose explicit edits or ask the author to use History.");
      }
      return this.save(tx, { actor, signal, tool: kind, kind, ref, summary: kind + " #" + ref + " · " + c.summary });
    }));
  }

  snapshot(name, expected = this.revision) {
    return this.run(() => this.guard(async () => {
      this.requireSaved();
      this.check(expected);
      const s = {
        version: 2, id: newId("s"), docId: this.doc.id,
        at: Date.now(), name: String(name || "").trim().slice(0, 120) || new Date().toLocaleString(),
        canvas: contentOf(this.doc),
      };
      await store.addSnapshot(s, this.doc.updatedAt);
      this.announce();
      this.onChange({ library: true });
      return { id: s.id, name: s.name, revision: this.revision };
    }));
  }

  async snapshotContent(id) {
    const s = await store.getSnapshot(id);
    if (!s || s.docId !== this.doc.id) throw Error("Snapshot not found on this canvas.");
    return fromExport({ version: s.version || 1, canvas: s.canvas });
  }

  restore(id, expected) {
    return this.run(() => this.guard(async () => {
      this.requireSaved();
      this.check(expected);
      const tx = new Tx(clone(this.doc));
      tx.apply({ op: "replace", value: await this.snapshotContent(id) });
      return this.save(tx, { actor: "user", tool: "restore", summary: "Restored snapshot" });
    }));
  }
}
