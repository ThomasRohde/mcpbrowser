import test from "node:test";
import assert from "node:assert/strict";
import { newDoc, rebaseInverse, Tx } from "../../site/canvas/js/model.js";
import { prepare } from "../../site/canvas/js/commands.js";
import { moveAnchors, previewProposal, proposalData, recoverProposals } from "../../site/canvas/js/review.js";

const add = id => ({action:"add",type:"text",id,props:{text:id}});
const base = prepare(newDoc(),[add("a"),add("b"),add("c"),{
  action:"add",id:"data",type:"table",props:{columns:["Cost"],rows:[[1],[2]]},
}]).doc;
function propose(operations) {
  return {docId:base.id,base:base.updatedAt,...proposalData(base,prepare(base,operations,"agent"))};
}
const after = (...ops) => ({...prepare(base,ops).doc,updatedAt:base.updatedAt+1});
const ids = tx => tx.doc.blocks.map(b=>b.id);

test("replay inserts at the same gap or appends after unrelated work, refusing ambiguous moves",()=>{
  const changes = propose([{...add("new"),position:{after:"b"}},add("last")]);
  assert.deepEqual(ids(previewProposal(after(add("other")),changes)),["a","b","new","c","data","other","last"]);
  assert.throws(()=>previewProposal(after({...add("other"),position:{after:"b"}}),changes),/insertion point/);
  const move = propose([{action:"move",id:"a",position:{after:"c"}}]);
  assert.deepEqual(ids(previewProposal(after({action:"title",value:"Changed"}),move)),["b","c","a","data"]);
  assert.throws(()=>previewProposal(after({action:"move",id:"a",position:{after:"b"}}),move),/order/);
});

test("replay merges independent rows and fields but blocks an edited row or a renamed column",()=>{
  const row = (index,value) => ({action:"cells",id:"data",cells:[{row:index,column:"Cost",value}]});
  const changes = propose([row(0,20),{action:"update",id:"a",props:{text:"One"}}]);
  const kept = after(row(1,30),{action:"update",id:"a",span:3});
  const result = previewProposal(kept,changes);
  assert.deepEqual(result.doc.blocks.at(-1).props.rows,[[20],[30]]);
  assert.equal(result.doc.blocks[0].span,3);
  assert.equal(result.doc.blocks[0].props.text,"One");
  assert.throws(()=>previewProposal(after(row(0,100)),changes),/row/);
  assert.throws(()=>previewProposal(after({action:"update",id:"data",props:{columns:["Rent"]}}),changes),/columns/);
  const conflict = after({action:"update",id:"a",props:{text:"Human"}});
  assert.throws(()=>previewProposal(conflict,changes),/text/);
  assert.deepEqual(conflict.blocks.at(-1).props.rows,[[1],[2]]);
});

test("a missing legacy revision is never guessed",async()=>{
  const item = propose([{action:"delete",id:"c"}]);
  delete item.inverse;
  const doc = after({action:"title",value:"Changed"});
  await recoverProposals(doc,[item],async()=>{});
  assert.throws(()=>previewProposal(doc,item),/unavailable/);
  assert.equal(doc.blocks.length,4);
});

test("old moves restore relative order for every pair of destinations despite a later insertion and sibling move",async()=>{
  const move=(id,index)=>({action:"move",id,position:{index}});
  const seed=prepare(newDoc(),[..."abcdef"].map(add)).doc;
  const entry=(tx,seq)=>({seq,at:seq,ops:tx.ops,inverse:tx.inverse()});
  for (let first=0;first<6;first++) for(let second=0;second<6;second++) {
    const earlier=prepare(seed,[move("b",first),move("d",second)]);
    const target=entry(earlier,1);
    const later=prepare(earlier.doc,[{...add("x"),position:{index:2}},move("f",1)]);
    const tx=new Tx({...later.doc,updatedAt:2});
    const unaffected=ids(tx).filter(id=>id!=="b" && id!=="d");
    const plan=await moveAnchors(tx.doc,target,async(id,visit)=>{visit(entry(later,2));visit(target);});
    for (const [i,raw] of target.inverse.entries()) {
      const op=rebaseInverse(tx.doc,target.ops.at(-1-i),raw,tx.skipped,plan.get(i));
      if (op) tx.apply(op);
    }
    assert.deepEqual(tx.skipped,[]);
    assert.deepEqual(ids(tx).filter(id=>id!=="x" && id!=="f"),[..."abcde"]);
    assert.deepEqual(ids(tx).filter(id=>id!=="b" && id!=="d"),unaffected);
  }
});

test("a missing move history or lost neighbors cannot silently use a stale numeric index",async()=>{
  const earlier=prepare(base,[{action:"move",id:"a",position:{after:"b"}}]);
  const later=prepare(earlier.doc,[{action:"delete",id:"b"},{action:"delete",id:"c"},{action:"delete",id:"data"},add("unrelated")]);
  const target={seq:10,at:10,ops:earlier.ops,inverse:earlier.inverse()};
  const doc={...later.doc,updatedAt:11};
  const removed={seq:11,at:11,ops:later.ops,inverse:later.inverse()};
  for (const log of [[],[removed,target]]) {
    const plan=await moveAnchors(doc,target,async(id,visit)=>log.every(visit));
    const conflicts=[];
    assert.equal(rebaseInverse(doc,target.ops[0],target.inverse[0],conflicts,plan.get(0)),null);
    assert.match(conflicts.join(" "),/neighbors of a/);
    assert.deepEqual(doc.blocks.map(b=>b.id),["a","unrelated"]);
  }
});
