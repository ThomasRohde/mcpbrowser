// IndexedDB persistence: canvases, an append-only change log, and snapshots.

const DB_NAME = "webmcp-canvas";
const DB_VERSION = 2;

let dbPromise = null;

function open() {
  if (dbPromise) return dbPromise;
  dbPromise = new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains("docs")) db.createObjectStore("docs", { keyPath: "id" });
      if (!db.objectStoreNames.contains("changes")) {
        db.createObjectStore("changes", { keyPath: "seq", autoIncrement: true }).createIndex("docId", "docId");
      }
      if (!db.objectStoreNames.contains("snapshots")) {
        db.createObjectStore("snapshots", { keyPath: "id" }).createIndex("docId", "docId");
      }
      if (!db.objectStoreNames.contains("proposals")) {
        db.createObjectStore("proposals", { keyPath: "id" }).createIndex("docId", "docId");
      }
    };
    req.onblocked = () => window.dispatchEvent(new Event("canvas-upgrade-blocked"));
    req.onsuccess = () => {
      req.result.onversionchange = () => { req.result.close(); dbPromise = null; };
      resolve(req.result);
    };
    req.onerror = () => reject(req.error);
  });
  return dbPromise;
}

const done = (tx) =>
  new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    // An error may bubble from a cancelled request before tx.error is set.
    // Wait for abort so the caller sees a definitive outcome and can retry.
    tx.onerror = () => {};
    tx.onabort = () => reject(tx.error || new Error("IndexedDB transaction aborted."));
  });

const result = (req) =>
  new Promise((resolve, reject) => {
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });

async function run(stores, mode, fn) {
  const db = await open();
  const tx = db.transaction(stores, mode);
  const out = fn(tx);
  await done(tx);
  return out;
}

export async function getDoc(id) {
  const db = await open();
  return result(db.transaction("docs").objectStore("docs").get(id));
}

export async function putDoc(doc) {
  await run(["docs"], "readwrite", (tx) => tx.objectStore("docs").add(doc));
}

// Check the revision and pending proposals together, after queued edits have
// settled. A second tab may have changed either without our notification yet.
export async function checkTransfer(doc) {
  const db = await open();
  const tx = db.transaction(["docs", "proposals"]);
  const [saved,pending] = await Promise.all([
    result(tx.objectStore("docs").get(doc.id)),
    result(tx.objectStore("proposals").index("docId").count(doc.id)),
  ]);
  if (!saved || saved.updatedAt !== doc.updatedAt) throw new StaleError();
  if (pending) throw Error("Accept or reject the pending proposals before opening this canvas in Ternlet.");
}

// Keep the receipt on the private doc record, outside portable content. One
// read/write transaction serializes concurrent imports and survives a lost
// acknowledgement. A retry reopens the existing copy without overwriting it.
// No schema upgrade, no extra database, no receipt left behind on deletion.
export async function receiveDoc(doc,key) {
  let accepted;
  await run(["docs"],"readwrite",tx=>{
    const docs=tx.objectStore("docs");
    const cursor=docs.openCursor();
    cursor.onsuccess=()=>{
      const current=cursor.result;
      if (!current) {
        docs.add({...doc,transferKey:key});
        accepted={id:doc.id,existing:false};
      } else if (current.value.transferKey===key) {
        accepted={id:current.key,existing:true};
      } else current.continue();
    };
  });
  return accepted;
}

export async function listDocs() {
  const db = await open();
  const all = await result(db.transaction("docs").objectStore("docs").getAll());
  return all
    .map((d) => ({ id: d.id, title: d.title, blocks: d.blocks?.length || 0, updatedAt: d.updatedAt }))
    .sort((a, b) => b.updatedAt - a.updatedAt);
}

/** Thrown when another tab saved the doc after we read it. */
export class StaleError extends Error {
  constructor() {
    super("The canvas changed in another tab.");
    this.name = "StaleError";
  }
}

// Only a fresh home revision supplies an initial document. Add it in the
// same transaction as the first write. A collision must never overwrite
// another tab's work, and a failed write must never leave a blank file.
function currentDoc(tx, id, initial) {
  const docs = tx.objectStore("docs");
  if (initial) docs.add(initial);
  return docs.get(id);
}

/**
 * Save a doc and append its change record in one transaction. Fails with
 * StaleError, and writes nothing, if the stored doc is gone or its updatedAt
 * is no longer `baseUpdatedAt`. `onSeq(seq, doc)` runs once the change has its sequence
 * number, before the doc is written, so undo/redo stacks can reference it.
 */
export async function commit(doc, change, baseUpdatedAt, onSeq, proposal, initial) {
  const db = await open();
  const tx = db.transaction(["docs", "changes", "proposals"], "readwrite");
  let seq = null;
  let stale = false;
  const check = currentDoc(tx, doc.id, initial);
  check.onsuccess = () => {
    const cur = check.result;
    // A missing doc was deleted in another tab: never recreate it here.
    if (!cur || cur.updatedAt !== baseUpdatedAt) {
      stale = true;
      tx.abort();
      return;
    }
    if (proposal) {
      const pending = tx.objectStore("proposals").get(proposal.id);
      pending.onsuccess = () => {
        // The immutable proposal may predate the revision being committed.
        // Check both the reviewed proposal and the current document.
        if (pending.result?.docId !== doc.id || pending.result.base !== proposal.base) {
          stale = true;
          tx.abort();
        } else tx.objectStore("proposals").delete(proposal.id);
      };
    }
    const req = tx.objectStore("changes").add(change);
    req.onsuccess = () => {
      seq = req.result;
      onSeq(seq, doc);
      tx.objectStore("docs").put(doc);
    };
  };
  try {
    await done(tx);
  } catch (err) {
    if (stale) throw new StaleError();
    throw err;
  }
  return seq;
}

export async function getChange(seq) {
  const db = await open();
  return result(db.transaction("changes").objectStore("changes").get(seq));
}

export async function visitChanges(docId, visit) {
  const db = await open();
  const index = db.transaction("changes").objectStore("changes").index("docId");
  return new Promise((resolve, reject) => {
    const req = index.openCursor(IDBKeyRange.only(docId), "prev");
    req.onsuccess = () => {
      const cur = req.result;
      try {
        if (!cur || !visit(cur.value)) return resolve();
        cur.continue();
      } catch (error) { reject(error); }
    };
    req.onerror = () => reject(req.error);
  });
}

export async function listChanges(docId, limit = 50) {
  const out = [];
  if (limit > 0) await visitChanges(docId, change => out.push(change) < limit);
  return out;
}

async function addAtRevision(store, record, updatedAt, initial) {
  const db = await open();
  const tx = db.transaction(["docs", store], "readwrite");
  const req = currentDoc(tx, record.docId, initial);
  let stale = false;
  req.onsuccess = () => {
    if (!req.result || req.result.updatedAt !== updatedAt) {
      stale = true;
      tx.abort();
    } else tx.objectStore(store).add(record);
  };
  try { await done(tx); }
  catch (err) { if (stale) throw new StaleError(); throw err; }
}

export const addSnapshot = (snap, base, initial) => addAtRevision("snapshots", snap, base, initial);
export const addProposal = (item, initial) => addAtRevision("proposals", item, item.base, initial);
export const rejectProposal = (id) => run(["proposals"], "readwrite", tx => tx.objectStore("proposals").delete(id));

// The host supplies no persistent agent identity. Only the creation response
// carries the receipt. Check it and remove the still-pending item atomically.
export async function withdrawProposal(docId, id, token) {
  const invalid = () => Error("Use the proposal id and withdrawToken from its original canvas_edit response while it is pending.");
  if (typeof id !== "string" || typeof token !== "string" || !token) throw invalid();
  let removed = false;
  await run(["proposals"], "readwrite", tx => {
    const proposals = tx.objectStore("proposals");
    const req = proposals.get(id);
    req.onsuccess = () => {
      if (req.result?.docId !== docId || req.result.withdrawToken !== token) return;
      proposals.delete(id);
      removed = true;
    };
  });
  if (!removed) throw invalid();
}

export async function listProposals(docId) {
  const db = await open();
  return result(db.transaction("proposals").objectStore("proposals").index("docId").getAll(IDBKeyRange.only(docId)));
}

export async function getSnapshot(id) {
  const db = await open();
  return result(db.transaction("snapshots").objectStore("snapshots").get(id));
}

export async function listSnapshots(docId) {
  const db = await open();
  const all = await result(db.transaction("snapshots").objectStore("snapshots").index("docId").getAll(IDBKeyRange.only(docId)));
  return all.sort((a, b) => b.at - a.at);
}

export async function deleteSnapshot(id) {
  await run(["snapshots"], "readwrite", (tx) => tx.objectStore("snapshots").delete(id));
}

/** Delete a canvas with all of its changes and snapshots. */
export async function deleteDoc(id, base) {
  const db = await open();
  const tx = db.transaction(["docs", "changes", "snapshots", "proposals"], "readwrite");
  const check = tx.objectStore("docs").get(id);
  let stale = false;
  check.onsuccess = () => {
    if (check.result?.updatedAt !== base) {
      stale = true;
      return tx.abort();
    }
    tx.objectStore("docs").delete(id);
    for (const name of ["changes", "snapshots", "proposals"]) {
      const req = tx.objectStore(name).index("docId").openKeyCursor(IDBKeyRange.only(id));
      req.onsuccess = () => {
        const cur = req.result;
        if (!cur) return;
        tx.objectStore(name).delete(cur.primaryKey);
        cur.continue();
      };
    }
  };
  try { await done(tx); }
  catch (err) { if (stale) throw new StaleError(); throw err; }
}
