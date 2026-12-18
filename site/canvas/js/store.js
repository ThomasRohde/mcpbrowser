// IndexedDB persistence: canvases, an append-only change log, and snapshots.

const DB_NAME = "webmcp-canvas";
const DB_VERSION = 1;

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
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
  return dbPromise;
}

const done = (tx) =>
  new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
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
  await run(["docs"], "readwrite", (tx) => tx.objectStore("docs").put(doc));
}

export async function listDocs() {
  const db = await open();
  const all = await result(db.transaction("docs").objectStore("docs").getAll());
  return all
    .map((d) => ({ id: d.id, title: d.title, blocks: d.blocks.length, updatedAt: d.updatedAt }))
    .sort((a, b) => b.updatedAt - a.updatedAt);
}

/**
 * Save a doc and append its change record in one transaction.
 * `onSeq(seq, doc)` runs once the change has its sequence number, before the
 * doc is written, so undo/redo stacks can reference it.
 */
export async function commit(doc, change, onSeq) {
  const db = await open();
  const tx = db.transaction(["docs", "changes"], "readwrite");
  let seq = null;
  const req = tx.objectStore("changes").add(change);
  req.onsuccess = () => {
    seq = req.result;
    onSeq(seq, doc);
    tx.objectStore("docs").put(doc);
  };
  await done(tx);
  return seq;
}

export async function getChange(seq) {
  const db = await open();
  return result(db.transaction("changes").objectStore("changes").get(seq));
}

export async function listChanges(docId, limit = 50) {
  const db = await open();
  const index = db.transaction("changes").objectStore("changes").index("docId");
  return new Promise((resolve, reject) => {
    const out = [];
    const req = index.openCursor(IDBKeyRange.only(docId), "prev");
    req.onsuccess = () => {
      const cur = req.result;
      if (!cur || out.length >= limit) return resolve(out);
      out.push(cur.value);
      cur.continue();
    };
    req.onerror = () => reject(req.error);
  });
}

export async function addSnapshot(snap) {
  await run(["snapshots"], "readwrite", (tx) => tx.objectStore("snapshots").put(snap));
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
export async function deleteDoc(id) {
  await run(["docs", "changes", "snapshots"], "readwrite", (tx) => {
    tx.objectStore("docs").delete(id);
    for (const name of ["changes", "snapshots"]) {
      const req = tx.objectStore(name).index("docId").openKeyCursor(IDBKeyRange.only(id));
      req.onsuccess = () => {
        const cur = req.result;
        if (!cur) return;
        tx.objectStore(name).delete(cur.primaryKey);
        cur.continue();
      };
    }
  });
}
