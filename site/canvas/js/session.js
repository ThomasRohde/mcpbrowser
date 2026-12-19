// The only writer. A revision combines the document id and its monotonically
// increasing timestamp. Compare it before planning and again inside IndexedDB.
import * as store from "./store.js";
import {
  Tx, clone, contentOf, fromExport, migrate, migrateChange, newDoc, newId, rebaseInverse, toExport, EXPORT_FORMAT,
  summarize, touchedIds, validateTree,
} from "./model.js";
import { changeDiff, prepare, revision } from "./commands.js";
import { calculate } from "./calc.js";
import { displayFeedback } from "./feedback.js";
import { discussion, moveAnchors, patchThreads, previewProposal, proposalData, proposedReplies, recoverProposals } from "./review.js";

const conflict = () => Object.assign(Error("The canvas changed. Read the current context and retry against its revision."), { code: "stale" });
const summary = tx => summarize(tx.ops).slice(0, 180);
const stackLimit = 200;

// Unlike a user-selected legacy file, a handoff must be lossless. Fail
// closed if normalization would drop, truncate or rewrite authored fields.
function sameContent(a,b) {
  if (a===b) return true;
  if (!a || !b || typeof a!=="object" || typeof b!=="object" || Array.isArray(a)!==Array.isArray(b)) return false;
  const keys=Object.keys(a);
  return keys.length===Object.keys(b).length && keys.every(k=>Object.hasOwn(b,k) && sameContent(a[k],b[k]));
}

// Keep dry runs small, even when a draft links many charts to a large table.
// The full committed series and source row mappings remain in inspect.data.
function chartObservation({kind, labels, series}) {
  const count = Math.max(0,...series.map(s=>s.values.length));
  const size = Math.min(count,100);
  const short = text => text.length > 160 ? text.slice(0,159)+"…" : text;
  return {
    kind, count, truncated:count > size,
    labels:Array.from({length:size},(_,i)=>short(labels[i] ?? String(i+1))),
    series:series.map(s=>({name:short(s.name),values:s.values.slice(0,size)})),
  };
}

function observations(model, requested) {
  const ids = requested ?? Object.keys(model.values).slice(0,30);
  if (!Array.isArray(ids) || ids.length > 30) throw Error("Observe up to 30 element ids.");
  return Object.fromEntries(ids.map(id => {
    if (typeof id !== "string" || !Object.hasOwn(model.resolved,id)) throw Error("Unknown observation id '" + id + "'.");
    const props = model.resolved[id];
    const value = model.errors[id] ? { error:model.errors[id] } :
      model.tables[id] ? { rows:model.tables[id].rows.length } :
      Array.isArray(props.series) ? chartObservation(props) :
      Object.hasOwn(model.values,id) ? model.values[id] : props.text ?? null;
    return [id, typeof value === "string" && value.length > 400 ? value.slice(0,399)+"…" : value];
  }));
}

export class Session {
  doc = null;
  atHome = false;
  pending = [];
  assessments = new WeakMap();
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
  get revision() { return revision(this.doc); }
  check(expected) { if (expected !== this.revision) throw conflict(); }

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
    this.pending = await this.proposalsFor(latest);
    if (latest.updatedAt !== old.updatedAt) {
      this.doc = migrate(latest);
      this.onChange({ remote: true, previous: old });
    } else this.onChange({ library: true });
  }

  async proposalsFor(doc) {
    const items = await store.listProposals(doc.id);
    await recoverProposals(doc,items,store.visitChanges);
    return items;
  }

  // The home page never chooses a saved document for the user. Give tools
  // a private, empty starting revision without adding files on every visit.
  start() { return this.run(() => this.startNow()); }
  startNow() {
    this.doc = newDoc();
    this.atHome = true;
    this.pending = [];
    this.onChange({ opened:true });
  }

  async openNow(id) {
    const stored = await store.getDoc(id);
    let d;
    try { d = migrate(stored); }
    catch (err) {
      this.onRecovery(stored,err);
      throw Object.assign(Error("Could not open this canvas. The original is unchanged."),{code:"incompatible"});
    }
    if (!d) throw Error("No saved canvas with that id in this browser.");
    this.pending = await this.proposalsFor(d);
    this.doc = d;
    this.atHome = false;
    this.onChange({ opened: true });
    return { id, title: d.title, revision: this.revision, elements: d.blocks.length };
  }

  open(id) { return this.run(() => this.openNow(id)); }

  async createNow(title = "Untitled canvas", content = null, open = true) {
    const doc = newDoc(title);
    if (content) Object.assign(doc, fromExport(content));
    await store.putDoc(doc);
    this.announce(doc.id);
    if (!open) {
      this.onChange({ library:true });
      return {id:doc.id,title:doc.title,revision:revision(doc),elements:doc.blocks.length};
    }
    return this.openNow(doc.id);
  }

  create(title, content) { return this.run(() => this.createNow(title, content)); }

  transfer(id) {
    return this.run(()=>this.guard(async()=>{
      if (this.doc.id!==id || this.editing()) throw conflict();
      if (this.atHome) return {start:true};
      if (this.pending.length) throw Error("Review all pending proposals before opening a copy.");
      await store.checkTransfer(this.doc);
      const {format,version,canvas}=toExport(this.doc);
      validateTree(canvas);
      return {format,version,doc:id,revision:this.doc.updatedAt,content:JSON.stringify(canvas)};
    }));
  }

  receive(copy) {
    return this.run(async()=>{
      if (copy.start) return this.startNow();
      if (copy.format!==EXPORT_FORMAT || copy.version!==2 || typeof copy.content!=="string")
        throw Error("Unsupported transfer format.");
      const canvas=JSON.parse(copy.content);
      const content=fromExport({format:copy.format,version:copy.version,canvas});
      if (!sameContent(canvas,JSON.parse(JSON.stringify(content)))) throw Error("The new editor cannot preserve this version.");
      const bytes=new TextEncoder().encode(JSON.stringify([copy.source,copy.revision,copy.content]));
      const key=Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes)),v=>v.toString(16).padStart(2,"0")).join("");
      const doc={...newDoc(),...content,id:"c_"+crypto.randomUUID().replaceAll("-","")};
      const saved=await store.receiveDoc(doc,key);
      if (!saved.existing) this.announce(saved.id);
      await this.openNow(saved.id);
      return saved;
    });
  }

  remove({id,updatedAt}) {
    return this.run(async () => {
      // The library may be open on Home or over a different document.
      // Delete only the exact revision shown when the user chose this row.
      await store.deleteDoc(id,updatedAt);
      this.announce(id);
      if (this.doc.id===id) this.startNow();
      else this.onChange({library:true});
    });
  }

  // The host can cancel up to the durable commit boundary. Once a transaction
  // has started, report its real outcome even if the request was cancelled.
  async save(tx, meta) {
    const base = this.doc;
    const { doc: draft, ops, skipped } = tx;
    const { actor, tool, kind = "edit", ref = null, proposal, signal } = meta;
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
      ...(proposal && { proposalId:proposal.id, approvedBy: "user" }),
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
    }, proposal, this.atHome ? base : undefined);
    this.atHome = false;
    this.doc = draft;
    if (proposal) this.pending = this.pending.filter(p => p.id !== proposal.id);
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
      if (!["validate","propose","apply"].includes(mode)) throw Error("Mode must be apply, validate or propose.");
      const tx = prepare(this.doc, operations, actor);
      const label = String(options.summary || summary(tx)).slice(0, 180);
      const meta = { actor, tool: options.tool || "edit", summary: label, signal };
      const result = { ids: tx.ids, revision: this.revision };
      if (actor==="agent" && tx.doc.blocks.some(({props:p})=>p.live || p.run || p.preference))
        result.hasConnections=true;
      if (actor === "agent" || mode !== "apply") {
        const model = calculate(tx.doc);
        result.errors = model.errors;
        result.formulaErrorCount = Object.keys(model.errors).length;
        result.formulasValid = result.formulaErrorCount === 0;
        if (mode === "validate" || options.observe) result.values = observations(model,options.observe);
        if (mode === "validate") Object.assign(result,displayFeedback(tx,model,options.observe));
      }
      if (mode === "validate") return { ...result, valid:result.formulasValid, structureValid:true,
        diff: changeDiff({ ops: tx.ops, inverse: tx.inverse() }) };
      const deletes = tx.ops.some(op => op.op === "delete");
      if (mode === "propose" || (actor === "agent" && (this.reviewOnly || deletes))) {
        if (!tx.ops.length) return { ...result, changed: false };
        if (this.pending.length >= 20) throw Error("Review existing proposals before adding another.");
        const item = { id: newId("p"), docId, base: this.doc.updatedAt, summary: label, at: Date.now(),
          ...(actor === "agent" && {withdrawToken:crypto.randomUUID()}), ...proposalData(this.doc,tx) };
        signal?.throwIfAborted?.();
        await store.addProposal(item, this.atHome ? this.doc : undefined);
        this.atHome = false;
        this.pending.push(item);
        this.announce();
        this.onChange({ proposal: item, library: true });
        const pendingReplies = proposedReplies(item).length;
        return { ...result, changed:false, proposal:item.id, withdrawToken:item.withdrawToken, pendingReplies,
          status:pendingReplies ? "Replies are visible in Notes as pending. Acceptance posts them once. Rejection removes them." :
            "Awaiting human review. No document changes yet." };
      }
      return { ...result, ...await this.save(tx, meta) };
    }));
  }

  assessment(item) {
    const cached = this.assessments.get(item);
    if (cached?.revision === this.revision) return cached.state;
    const state = { stale:false, rebased:false, replies:proposedReplies(item) };
    if (item.base !== this.doc.updatedAt) {
      try {
        previewProposal(this.doc,item);
        state.rebased = true;
      } catch (error) {
        state.stale = true;
        state.reason = error.message;
      }
    }
    this.assessments.set(item,{revision:this.revision,state});
    return state;
  }

  preview(id) {
    const item = this.pending.find(p => p.id === id);
    if (!item) throw Error("This proposal is no longer pending.");
    const tx = previewProposal(this.doc,item);
    return { tx, item, diff: changeDiff({ ops: tx.ops, inverse: tx.inverse() }) };
  }

  review(id, accept, expected = this.revision) {
    return this.run(() => this.guard(async () => {
      if (accept) {
        this.check(expected);
        const { item, tx } = this.preview(id);
        return this.save(tx, { actor: "agent", tool: "proposal", proposal:item, summary: item.summary });
      }
      if (!this.pending.some(p => p.id === id)) throw Error("No such proposal.");
      await store.rejectProposal(id);
      this.pending = this.pending.filter(p => p.id !== id);
      this.announce();
      this.onChange({ library: true });
    }));
  }

  history(limit = 50) { return store.listChanges(this.doc.id, limit); }
  withdraw(id, token, signal) {
    const docId = this.doc.id;
    return this.run(async () => {
      if (docId !== this.doc.id) throw conflict();
      signal?.throwIfAborted?.();
      await store.withdrawProposal(docId,id,token);
      this.pending = this.pending.filter(p => p.id !== id);
      this.announce();
      this.onChange({ library:true });
      return {withdrawn:id,changed:false,revision:this.revision};
    });
  }

  snapshots() { return store.listSnapshots(this.doc.id); }
  list() { return store.listDocs(); }

  step(kind, { seq, actor = "user", revision: expected, signal } = {}) {
    const id = this.doc.id;
    return this.run(() => this.guard(async () => {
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
      const mixed = c.ops.some(op => !discussion(op));
      const positions = kind === "revert" && c.ops.some(op=>op.op==="move") ?
        await moveAnchors(this.doc,c,store.visitChanges) : null;
      for (const [i, raw] of (kind === "redo" ? c.ops : c.inverse).entries()) {
        // Discussion in a mixed edit stays attached across undo/redo. An
        // explicit selective revert can still address the whole change.
        if (discussion(raw) && kind !== "revert") {
          if (mixed) continue;
          const previous = (kind === "redo" ? c.inverse : c.ops).at(-1-i);
          const value = patchThreads(tx.doc.threads,previous.value,raw.value,tx.skipped);
          tx.apply({...raw,value});
          continue;
        }
        const op = kind === "revert" ? rebaseInverse(tx.doc, c.ops.at(-1 - i), raw, tx.skipped, positions?.get(i)) : raw;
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
      this.check(expected);
      const s = {
        version: 2, id: newId("s"), docId: this.doc.id,
        at: Date.now(), name: String(name || "").trim().slice(0, 120) || new Date().toLocaleString(),
        canvas: contentOf(this.doc),
      };
      await store.addSnapshot(s, this.doc.updatedAt, this.atHome ? this.doc : undefined);
      this.atHome = false;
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
      this.check(expected);
      const tx = new Tx(clone(this.doc));
      tx.apply({ op: "replace", value: await this.snapshotContent(id) });
      return this.save(tx, { actor: "user", tool: "restore", summary: "Restored snapshot" });
    }));
  }
}
