// A proposal never owns the current document. Retain the old values of the
// operations it touches, then preview and commit against the latest revision.
import { Tx, applyOp, clone, migrateChange, normalizeBlock, rebaseInverse, validateTree } from "./model.js";
import { calculate } from "./calc.js";

const same = (a,b) => JSON.stringify(a) === JSON.stringify(b);
export const discussion = op => op.op === "meta" && op.key === "threads";
const positioned = op => op.op === "insert" || op.op === "move";

// Thread operations in the persisted log hold the whole array. Only replay
// the changed conversations so an old undo cannot erase newer discussions.
export function patchThreads(current, before, after, conflicts) {
  if (same(current,before)) return after;
  const threads = current.slice();
  const previous = new Map(before.map(t => [t.id,t]));
  const next = new Map(after.map(t => [t.id,t]));
  for (const id of new Set([...previous.keys(), ...next.keys()])) {
    const from = previous.get(id), to = next.get(id);
    if (same(from,to)) continue;
    const i = threads.findIndex(t => t.id === id);
    const now = threads[i];
    if (same(now,from)) {
      if (!from) threads.push(to);
      else if (!to) threads.splice(i,1);
      else threads[i] = to;
    } else if (now && from && to && same({...now, replies:from.replies},from) &&
        same(now.replies.slice(0,from.replies.length),from.replies) &&
        same(to.replies.slice(0,from.replies.length),from.replies)) {
      // Appending a reply or changing status can preserve later replies.
      threads[i] = {...to, replies:[...now.replies, ...to.replies.slice(from.replies.length)]};
    } else {
      conflicts.push("The conversation on note " + id + " changed.");
    }
  }
  return threads;
}

export function proposalData(doc, tx) {
  const ops = tx.ops;
  const deleted = new Set(ops.filter(op => op.op === "delete").map(op => op.id));
  return {
    ops, inverse:tx.inverse(),
    ...(ops.some(positioned) && { order:doc.blocks.map(b => b.id) }),
    ...(deleted.size && { notes:doc.threads.filter(t => deleted.has(t.target)) }),
  };
}

export function proposedReplies(item) {
  const replies = [];
  if (!item.inverse) return replies;
  for (const [i,op] of item.ops.entries()) {
    if (!discussion(op)) continue;
    const before = new Map(item.inverse.at(-1-i).value.map(t => [t.id,t.replies.length]));
    for (const t of op.value) {
      for (const reply of t.replies.slice(before.get(t.id) || 0))
        replies.push({...reply, thread:t.id, proposal:item.id});
    }
  }
  return replies;
}

// Legacy proposals have only the forward operations. Reconstruct their
// preconditions in memory from the local undo log when the base is provable.
// A missing or very old base remains review-blocked. Never rewrite storage.
export async function recoverProposals(doc, items, visitChanges) {
  const missing = new Set(items.filter(p => !p.inverse));
  if (!missing.size) return;
  const base = clone(doc);
  function recover(at) {
    for (const item of missing) {
      if (item.base !== at) continue;
      missing.delete(item);
      try {
        const tx = new Tx(clone(base));
        for (const op of item.ops) tx.apply(op.block ? {...op,block:normalizeBlock(op.block)} : op);
        validateTree(tx.doc);
        Object.assign(item,proposalData(base,tx));
      } catch {
        // A proposal from a different schema may no longer be valid.
      }
    }
  }
  recover(doc.updatedAt);
  if (!missing.size) return;
  let previous = Infinity, count = 0, complete = true;
  const stop = () => { complete = false; return false; };
  await visitChanges(doc.id, change => {
    if (change.at > doc.updatedAt) return true;
    if ((!count && change.at !== doc.updatedAt) || change.at >= previous || count >= 200) return stop();
    previous = change.at;
    recover(change.at);
    if (!missing.size) return stop();
    try {
      for (const op of migrateChange(change).inverse) applyOp(base,op);
    } catch { return stop(); }
    count++;
    return true;
  });
  if (complete && count) recover(doc.createdAt);
}

// Recover positions in the revision where the edit actually happened. The
// append-only log also covers old documents with index-only move records.
// Replay just ids, never the tables or images carried by an inverse insert.
export async function moveAnchors(doc, change, visitChanges) {
  const shadow = {blocks:doc.blocks.map(({id})=>({id}))};
  const moved = new Set(), active = new Map(), anchors = new Map();
  function rewind(op) {
    if (op.op === "replace") return false;
    try {
      if (op.op === "insert") applyOp(shadow,{...op,block:{id:op.block.id}});
      if (op.op === "delete" || op.op === "move") applyOp(shadow,op);
      return true;
    } catch { return false; }
  }
  let found = change.at === doc.updatedAt, previous;
  if (!found) await visitChanges(doc.id,later=>{
    if (later.at > doc.updatedAt) return true;
    if (previous === undefined ? later.at !== doc.updatedAt : later.at >= previous) return false;
    previous = later.at;
    if (later.seq === change.seq) {
      found = later.at === change.at;
      return false;
    }
    if (later.seq < change.seq) return false;
    // The most recent undo or redo of an edit decides whether that later
    // move is still intentional. Its physical operations always rewind.
    const stack = later.kind === "undo" || later.kind === "redo";
    if (stack && !active.has(later.ref)) active.set(later.ref,later.kind === "redo");
    const protect = stack ? later.ref <= change.seq : active.get(later.seq) !== false;
    for (const [i,op] of later.inverse.entries()) {
      if (!rewind(op)) return false;
      if (!protect) continue;
      if (op.op === "move" || op.op === "delete") moved.add(op.id);
      if (op.op === "insert" || (op.op === "update" && op.block.parent !== later.ops.at(-1-i).block.parent))
        moved.add(op.block.id);
    }
    return true;
  });
  if (!found) return anchors;
  for (const [i,op] of change.inverse.entries()) {
    if (op.op === "move" && shadow.blocks[change.ops.at(-1-i).index]?.id !== op.id) return new Map();
    if (!rewind(op)) return new Map();
    if (op.op !== "move") continue;
    if (moved.has(op.id)) {
      anchors.set(i,{conflict:true});
      continue;
    }
    // Other elements deliberately moved later cannot identify the old gap.
    // Each inverse in a batch sees the preceding inverse's restored order.
    const neighbor = step => {
      for (let j=op.index+step; shadow.blocks[j]; j+=step) {
        const {id} = shadow.blocks[j];
        if (!moved.has(id)) return id;
      }
    };
    anchors.set(i,{left:neighbor(-1),right:neighbor(1)});
  }
  return anchors;
}

function adjustPosition(order, doc, op) {
  // Numerical positions are safe to reuse only while the same gap exists.
  // End insertions can still append after an unrelated addition.
  const current = doc.blocks.map(b => b.id);
  if (op.op === "move") {
    if (!same(order,current)) throw Error("The order changed around " + op.id + ".");
    order.splice(order.indexOf(op.id),1);
    order.splice(op.index,0,op.id);
    return op;
  }
  let index = current.length;
  if (op.index < order.length) {
    index = current.indexOf(order[op.index]);
    if (index < 0 || current[index-1] !== order[op.index-1]) throw Error("The insertion point changed.");
  }
  order.splice(op.index,0,op.block.id);
  return {...op,index};
}

function adapt(tx, item, order, op, i) {
  const old = item.inverse.at(-1-i);
  if (positioned(op)) return adjustPosition(order,tx.doc,op);
  if (op.op === "delete") {
    const block = tx.doc.blocks.find(b => b.id === op.id);
    if (!block || !same(normalizeBlock(block),normalizeBlock(old.block))) throw Error("The element " + op.id + " changed.");
    if (order) order.splice(order.indexOf(op.id),1);
    return op;
  }
  if (discussion(op)) {
    const value = patchThreads(tx.doc.threads,old.value,op.value,tx.skipped);
    for (const t of value) {
      if (t.target && !tx.doc.threads.some(x=>x.id===t.id) && !tx.doc.blocks.some(b=>b.id===t.target))
        throw Error("The note target " + t.target + " disappeared.");
    }
    return {...op,value};
  }
  // Apply the same field-level comparison as selective revert, in the
  // opposite direction. A single conflict blocks the entire proposal.
  if (op.op !== "update" && op.op !== "meta") throw Error("The document changed.");
  if (old.block?.type === "table" && !same(old.block.props.rows,op.block.props.rows)) {
    const table = tx.doc.blocks.find(b => b.id === op.block.id);
    if (!same(old.block.props.columns,table?.props.columns)) throw Error("The source columns changed.");
  }
  return rebaseInverse(tx.doc,old,op,tx.skipped);
}

export function previewProposal(doc,item) {
  if (item.docId !== doc.id) throw Error("This proposal belongs to another canvas.");
  const rebase = item.base !== doc.updatedAt;
  const tx = new Tx(clone(doc));
  const order = item.order?.slice();
  if (rebase) {
    if (!item.inverse) throw Error("The original proposal revision is unavailable.");
    if (item.notes) {
      const removed = new Set(item.ops.filter(op => op.op === "delete").map(op=>op.id));
      if (!same(item.notes,doc.threads.filter(t=>removed.has(t.target)))) throw Error("A note on a deletion target changed.");
    }
  }
  for (const [i,original] of item.ops.entries()) {
    const op = rebase ? adapt(tx,item,order,original,i) : original;
    if (!op || tx.skipped.length) throw Error(tx.skipped[0] || "This edit has already been made.");
    tx.apply(op);
  }
  validateTree(tx.doc);
  if (rebase) {
    const before = calculate(doc), after = calculate(tx.doc);
    const lost = new Set(tx.ops.filter(op => op.op === "delete").map(op=>op.id));
    const broken = tx.doc.blocks.find(b => (after.errors[b.id] && !before.errors[b.id]) ||
      lost.has(b.props.target) || after.deps[b.id]?.some(id => lost.has(id)));
    if (broken) throw Error("The change would break " + broken.id + ".");
  }
  return tx;
}
