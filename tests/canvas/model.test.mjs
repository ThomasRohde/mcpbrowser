import test from "node:test";
import assert from "node:assert/strict";
import { BLOCK_TYPES, newDoc, Tx, toExport, migrate, fromExport, rebaseInverse } from "../../site/canvas/js/model.js";
import { changeDiff, prepare, copies } from "../../site/canvas/js/commands.js";
import { calculate } from "../../site/canvas/js/calc.js";

const add = (id, type, props, other = {}) => ({ action: "add", id, type, props, ...other });
const heading = add("intro", "heading", { text: "One", eyebrow: "Initial" });
const base = prepare(newDoc(), [heading]).doc;
const update = props => ({ action: "update", id: "intro", props });
test("registry examples are renderable, round-trip and undo", () => {
  const d = newDoc();
  const tx = prepare(d, Object.entries(BLOCK_TYPES).map(([type, def]) => add("ex_" + type, type, def.example)));
  const e = toExport(tx.doc);
  assert.deepEqual(fromExport(JSON.stringify(e)), e.canvas);
  tx.inverse().forEach(op => tx.apply(op));
  assert.deepEqual(tx.doc, d);
});
test("migration preserves metadata, old source and snapshots in place", () => {
  const d = structuredClone(base);
  delete d.version;
  delete d.threads;
  delete d.blocks[0].parent;
  d.undo = [123];
  d.blocks[0].props.text = "{{units}}";
  const v2 = migrate(d);
  assert.equal(v2.id, d.id);
  assert.equal(v2.updatedAt, d.updatedAt);
  assert.deepEqual(v2.undo, d.undo);
  assert.equal(v2.blocks[0].props.literal, true);
  assert.equal(d.blocks[0].parent, undefined);
  assert.deepEqual(migrate(v2), v2);
  assert.throws(() => fromExport({version: 3, blocks: []}), /Unsupported/);
});
test("bad input rolls back the full batch with its index", () => {
  for (const bad of [add("intro","text",{}), add("x","constructor",{}), add("bad","button",{href:"javascript:void(0)",label:"Bad"}), update({typo:"ignored?"})]) {
    assert.throws(() => prepare(base, [update({text:"must not persist"}),bad]), /operations\[1\]/);
    assert.equal(base.blocks[0].props.text, "One");
  }
  assert.throws(() => prepare(base, [add("g","group",{},{parent:"g"})]), /Circular/);
  assert.throws(() => prepare(base, [add("g","group",{},{parent:"intro"})]), /Missing group/);
  assert.throws(() => prepare(base,[add("c","control",{kind:"slider",value:102})]), /within range/);
});
test("field-level revert preserves independent work and reports overlapping edits", () => {
  const tx = prepare(base, [update({text:"New",eyebrow:"Agent"})]);
  const later = prepare(tx.doc, [update({eyebrow:"Human"})]);
  const revert = new Tx(later.doc);
  revert.apply(rebaseInverse(revert.doc, tx.ops[0], tx.inverse()[0], revert.skipped));
  assert.equal(revert.doc.blocks[0].props.text, "One");
  assert.equal(revert.doc.blocks[0].props.eyebrow, "Human");
  assert.deepEqual(changeDiff({ ops: revert.ops, inverse: revert.inverse() }), [{ id:"intro",field:"text",before:"New",after:"One" }]);
  assert.match(revert.skipped[0], /eyebrow/);
});
test("group copy remaps formula dependencies, deleting the group is reversible", () => {
  const d = prepare(base, [
    add("a","group",{}), add("qty","control",{value:2},{parent:"a"}), add("amount","stat",{value:"=qty*2"},{parent:"a"}),
  ]).doc;
  const copied = copies(d.blocks.slice(1));
  const copy = prepare(d,copied).doc;
  const tx = prepare(copy,[{action:"delete",id:"a"}]);
  assert.equal(tx.doc.blocks.length,4);
  assert.equal(calculate(tx.doc).values[copied[2].id],4);
  tx.inverse().forEach(op => tx.apply(op));
  assert.deepEqual(tx.doc,copy);
});
test("edits preserve stable note attribution, replies and resolution", () => {
  const tx = prepare(base, [{action:"comment",text:"Why?",target:"intro"}]);
  const id = tx.ids[0];
  const next = prepare(tx.doc,[{action:"resolve",id,text:"Because…"}],"agent").doc;
  assert.equal(next.threads[0].resolved,true);
  assert.equal(next.threads[0].replies[0].actor,"agent");
  assert.equal(next.threads[0].actor,"user");
});
test("two thousand elements remain within model limits", () => {
  const d = prepare(newDoc(),Array.from({length:2000},(_,i)=>add("i"+i,"text",{text:"Page "+i}))).doc;
  assert.equal(Object.keys(calculate(d).errors).length,0);
  assert.throws(()=>prepare(d,[heading]),/2,000/);
});

test("incompatible limits, ranged controls and formulas copied from outside a selection",()=>{
  const make = value=>add("price","control",{min:0,max:100,step:10,value});
  assert.throws(()=>prepare(base,[make(25)]),/whole number/);
  const initial = prepare(base,[make(20)]).doc;
  const raised = prepare(initial,[{action:"update",id:"price",props:{max:200}}]);
  const later = prepare(raised.doc,[{action:"update",id:"price",props:{value:150}}]).doc;
  const conflicts = [];
  assert.equal(rebaseInverse(later,raised.ops[0],raised.inverse()[0],conflicts),null);
  assert.match(conflicts[0],/newer edits/);
  const data = prepare(initial,[add("input","table",{columns:["price"],rows:[[100],[150]]}),
    add("linked","table",{source:"input",computed:[{name:"Gross",formula:"price*2"}]})]).doc;
  const ops = copies(data.blocks.filter(b=>["price","linked"].includes(b.id)),null,null,calculate(data).tables);
  const model = calculate(prepare(data,ops).doc);
  assert.deepEqual(model.tables[ops[1].id].rows,[[100,200],[150,300]]);
});

test("history reflects a changed cell far beyond the first screen and an edit late in a paragraph",()=>{
  const original = prepare(base,[add("data","table",{columns:["Units"],rows:Array.from({length:500},(_,i)=>[i])})]).doc;
  const rows = structuredClone(original.blocks[1].props.rows);
  rows[450][0] = 9;
  const tx = prepare(original,[{action:"update",id:"data",props:{rows}}]);
  assert.deepEqual(changeDiff({ops:tx.ops,inverse:tx.inverse()}),[{id:"data",field:"Row 451",row:450,before:"[450]",after:"[9]"}]);
  const para = prepare(base,[update({text:"a".repeat(300)+"old ending"})]).doc;
  const rewritten = prepare(para,[update({text:"a".repeat(300)+"new ending"})]);
  const [detail] = changeDiff({ops:rewritten.ops,inverse:rewritten.inverse()});
  assert.match(detail.before,/old ending/);
  assert.match(detail.after,/new ending/);
});

test("trend formulas can reference the figure, its variance or explicit directions without creating a value cycle",()=>{
  const doc = prepare(newDoc(),[
    add("cost","control",{kind:"number",value:9000}),
    add("profit","stat",{value:"=10000-cost",trend:"=variance"}),
    add("variance","stat",{value:"=profit-1000",trend:"=IF(variance<0,'down','up')"}),
    add("direct","stat",{value:"=profit",trend:"=direct-500"}),
  ]).doc;
  const first = calculate(doc);
  assert.deepEqual(Object.keys(first.errors),[]);
  assert.equal(first.resolved.profit.trend,"flat");
  assert.equal(first.resolved.variance.trend,"up");
  assert.equal(first.resolved.direct.trend,"up");
  assert.deepEqual(first.deps.direct,["profit"]);
  assert.deepEqual(first.deps.profit,["cost","variance"]);
  const lower = calculate(prepare(doc,[{action:"update",id:"cost",props:{value:10200}}]).doc);
  assert.equal(lower.resolved.profit.trend,"down");
  assert.equal(lower.resolved.variance.trend,"down");
  const duplicate = copies(doc.blocks);
  const out = calculate(prepare(doc,duplicate).doc);
  assert.equal(out.resolved[duplicate[1].id].trend,"flat");
  assert.deepEqual(out.deps[duplicate[1].id],[duplicate[0].id,duplicate[2].id]);
  const bad = calculate(prepare(doc,[{action:"update",id:"profit",props:{trend:"='rising'"}}]).doc);
  assert.match(bad.errors.profit,/Trend.*number/);
  assert.equal(bad.values.variance,0);
  assert.equal(bad.errors.variance,undefined);
});

test("column formats survive export and are inherited or overridden by column name, including unusual keys",()=>{
  const formats = Object.fromEntries([["Fit-out","eur"],["constructor","integer"],["__proto__","plain"]]);
  const doc = prepare(newDoc(),[
    add("data","table",{columns:["Fit-out","constructor","__proto__"],rows:[[6100,4.7,7300]],formats}),
    add("slice","table",{source:"data",columns:["constructor","Fit-out"],formats:{"Fit-out":"number"}}),
    add("sum","stat",{value:"=SUM(slice.[Fit-out])"}),
  ]).doc;
  const model = calculate(fromExport(toExport(doc)));
  assert.equal(model.resolved.slice.formats["Fit-out"],"number");
  assert.equal(model.resolved.data.formats["Fit-out"],"eur");
  assert.equal(model.resolved.slice.formats.constructor,"integer");
  assert.equal(model.resolved.data.formats.__proto__,"plain");
  assert.deepEqual(model.tables.slice.rows,[[4.7,6100]]);
  assert.equal(model.values.sum,6100);
  for (const invalid of ["eur",[],{Net:"unsupported"}]) {
    assert.throws(()=>prepare(doc,[{action:"update",id:"data",props:{formats:invalid}}]),/formats/);
  }
});

test("invalid moves are rolled back before validating subsequent operations and forward parents",()=>{
  assert.throws(()=>prepare(base,[
    {action:"move",id:"intro",parent:"missing",position:{after:"absent"}},
    add("kid","heading",{text:"Child"},{parent:"later"}),
    add("later","group",{}),
    add("orphan","text",{text:"No parent"},{parent:"missing"}),
    add("bad","text",{text:"Also missing"},{parent:"missing"}),
  ]),error=>{
    assert.deepEqual(error.issues.map(i=>i.operation),[0,3,4]);
    assert.match(error.message,/absent/);
    return true;
  });
  assert.equal(base.blocks[0].parent,"");
});
