import test from "node:test";
import assert from "node:assert/strict";
import { newDoc } from "../../site/canvas/js/model.js";
import { prepare } from "../../site/canvas/js/commands.js";
import { previewProposal, proposalData, recoverProposals } from "../../site/canvas/js/review.js";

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
