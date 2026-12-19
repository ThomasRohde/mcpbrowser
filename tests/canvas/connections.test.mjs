import test from "node:test";
import assert from "node:assert/strict";
import { newDoc, toExport, fromExport } from "../../site/canvas/js/model.js";
import { prepare } from "../../site/canvas/js/commands.js";
import { calculate, remapProps } from "../../site/canvas/js/calc.js";
import { manifest, liveTable, normalizeRun, FIELDS } from "../../site/canvas/js/connections.js";
import { Runtime, records, native } from "../../site/canvas/js/runtime.js";
import { APPS } from "../../site/canvas/js/examples/apps.js";

const table=(id,live,props={})=>({action:"add",type:"table",id,props:{...props,live}});
const ctrl=(id,props)=>({action:"add",type:"control",id,props});
const docFor=app=>prepare(newDoc(),[{action:"theme",value:app.theme},...app.blocks.map(b=>({...b,action:"add"}))],"agent").doc;
const rows=[
  {id:43,title:"Secret garden",domain:"garden.local",active:false,pinned:true,duplicates:2,tools:1,status:"Pinned"},
  {id:44,title:"Long title",domain:"other.local",active:true,pinned:false,duplicates:1,tools:0,status:"Open"},
  {id:58,title:"Secret garden",domain:"garden.local",active:false,pinned:false,duplicates:2,tools:2,status:"Open"},
];

test("all five experiences are serializable, ordinary Canvas edits",()=>{
  assert.equal(APPS.length,5);
  for(const app of APPS) {
    const doc=docFor(app);
    assert.deepEqual(fromExport(JSON.stringify(toExport(doc))).blocks,doc.blocks);
    assert.equal(Object.keys(calculate(doc).errors).length,0);
    assert.ok(manifest(doc).length);
  }
  assert.equal(native,false);
});

test("data projection updates formulas, text, conditional visibility, links and charts without changing authored values",()=>{
  const doc=prepare(newDoc(),[
    table("all",{source:"tabs",view:"source"}),
    {action:"add",type:"table",id:"kept",props:{source:"all",columns:["domain","title"],filter:"pinned"}},
    {action:"add",type:"chart",id:"visual",props:{source:"all",aggregate:"count",x:"domain",kind:"bar"}},
    {action:"add",type:"text",id:"summary",props:{text:"{{COUNT(kept)}} pinned",when:"=COUNT(kept)>0"}},
  ]).doc;
  const before=JSON.stringify(doc), rt=new Runtime(()=>{});
  rt.bind(doc);
  assert.ok(calculate(rt.project(doc)).hidden.has("summary"));
  rt.data={status:"connected",tabs:rows};
  const m=calculate(rt.project(doc));
  assert.equal(m.resolved.summary.text,"1 pinned");
  assert.deepEqual(m.tables.kept.rows,[["garden.local","Secret garden"]]);
  assert.deepEqual(m.resolved.visual.series[0].values,[2,1]);
  assert.deepEqual(m.resolved.visual.sourceIndices,[[0,2],[1]]);
  assert.ok(!m.hidden.has("summary"));
  assert.equal(JSON.stringify(doc),before);
  assert.ok(!JSON.stringify(toExport(doc)).includes("Secret garden"));
  rt.suspend("unauthorized");
  assert.equal(calculate(rt.project(doc)).tables.kept.rows.length,0);
  assert.throws(()=>prepare(doc,[{action:"cells",id:"all",cells:[{row:0,column:0,value:10}]}]),/source table/);
});

test("filtered actions preserve original row identity and temporary inputs stay out of JSON",()=>{
  const doc=docFor(APPS[2]);
  const rt=new Runtime(()=>{});
  rt.bind(doc);
  rt.data={status:"connected",tabs:rows};
  rt.change("subset","Duplicates");
  const m=calculate(rt.project(doc));
  assert.deepEqual(m.tables.garden.indices,[0,2]);
  assert.equal(m.values.pinnedCount,1);
  assert.equal(m.values.duplicatesCount,2);
  assert.equal(doc.blocks.find(b=>b.id==="subset").props.value,"All tabs");
  rt.suspend("paused");
  assert.equal(rt.inputs.get("subset"),"Duplicates");
  assert.equal(rt.rows("garden",{source:"tabs"}).length,0);
  rt.suspend("unauthorized");
  assert.equal(rt.inputs.size,0);
});

test("grants follow exact capabilities and parameter definitions, never cosmetic edits",()=>{
  const doc=docFor(APPS[4]);
  const before=manifest(doc);
  const title=prepare(doc,[{action:"title",value:"New title"}]).doc;
  assert.deepEqual(manifest(title),before);
  const choices=prepare(doc,[{action:"update",id:"shelf",props:{options:["Architecture","Design"]}}]).doc;
  assert.notDeepEqual(manifest(choices),before);
  const change=structuredClone(doc);
  change.blocks.find(b=>b.id==="catalogue").props.live.extra.tool="archive_book";
  assert.notDeepEqual(manifest(change),before);
  const remap=remapProps("table",{...doc.blocks.find(b=>b.id==="catalogue").props,when:"=COUNT(catalogue)>0"},{catalogue:"newtable",shelf:"other"});
  assert.equal(remap.live.params.shelf.control,"other");
  assert.equal(remap.when,"=COUNT(newtable)>0");
  assert.equal(remap.live.extra.params.bookId.field,"id");
});

test("only typed sources, result columns, explicit actions and known arguments are valid",()=>{
  for (const source of ["__proto__","constructor","cookies","history","filesystem","javascript"]) assert.throws(()=>liveTable({live:{source}}));
  assert.throws(()=>liveTable({live:{source:"tabs",run:{action:"openFavorite"}}}));
  assert.throws(()=>liveTable({live:{source:"tabs",exec:"run"}}));
  assert.throws(()=>liveTable({live:{source:"tabs"},rows:[[1]]}));
  assert.throws(()=>liveTable({live:{source:"website",tool:"query"},columns:["x","x"]}));
  assert.throws(()=>liveTable({live:{source:"website",tool:"query"},columns:["__proto__"]}));
  assert.throws(()=>liveTable({live:{source:"website",tool:"query",params:{x:{field:"secret"}}},columns:["id"]}));
  for (const url of ["file:///test","javascript:void(0)","http://insecure.invalid","https://name:pass@example.org"]) assert.throws(()=>normalizeRun({action:"open",url}));
  assert.throws(()=>normalizeRun({action:"preferences",params:{autoApproveReadonly:true}}));
  assert.throws(()=>normalizeRun({action:"preferences",params:{darkMode:"true"}}));
  assert.throws(()=>normalizeRun({action:"preferences",params:{themePreset:"typo"}}));
  assert.equal(liveTable({live:{source:"tabs",detail:""}}).live.detail,undefined);
  assert.throws(()=>prepare(newDoc(),[ctrl("option",{kind:"select",value:"no",options:["no","yes"]}),
    {action:"add",type:"button",id:"apply",props:{label:"Apply",run:{action:"preferences",params:{darkMode:{control:"option"}}}}}]),/compatible control/);
  assert.throws(()=>normalizeRun({action:"surface",surface:"system"}));
  assert.throws(()=>normalizeRun({action:"refresh",execute:true}));
  assert.throws(()=>normalizeRun({action:"open",params:{url:{field:"domain"}}}));
  assert.equal(normalizeRun({action:"open",url:"https://example.test"}).url,"https://example.test/");
  assert.deepEqual(liveTable({live:{source:"tasks"}}).columns,FIELDS.tasks);
});

test("validate catches a missing control and refuses a website parameter linked to a browser preference",()=>{
  const live={source:"website",tool:"search",params:{q:{control:"user"}}};
  assert.throws(()=>prepare(newDoc(),[table("items",live,{columns:["title"]})]),/Missing input control/);
  assert.throws(()=>prepare(newDoc(),[ctrl("user",{kind:"toggle",value:true,preference:"darkMode"}),table("items",live,{columns:["title"]})]),/cannot receive a browser preference/);
});

test("website results accept only bounded scalar records and discard extra keys",()=>{
  assert.deepEqual(records({rows:[{a:1,extra:"x"}]},["a"]),[{a:1}]);
  assert.deepEqual(records({structuredContent:{a:"<b>raw</b>"}},["a"]),[{a:"<b>raw</b>"}]);
  assert.deepEqual(records({content:[{type:"text",text:'{"a":false}'}]},["a"]),[{a:false}]);
  for (const value of [null,{},[{b:1}],{a:"a".repeat(2049)},{a:{nested:true}},{a:[1]},Array(501).fill({a:"x"})]) assert.throws(()=>records(value,["a"]));
});

test("no start, refresh, bind, or synthetic event causes an action",async()=>{
  let renders=0;
  const rt=new Runtime(()=>renders++);
  rt.bind(docFor(APPS[0]));
  rt.data={status:"connected",actions:true,tabs:[]};
  await rt.refresh();
  await rt.run({isTrusted:false},"search","button",{query:"example.org"});
  assert.equal(rt.busy,null);
  assert.equal(renders,0);
});
