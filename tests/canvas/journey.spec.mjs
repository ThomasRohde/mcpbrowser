import { test, expect } from "@playwright/test";
import { pathToFileURL } from "node:url";
import { GALLERY } from "../../site/canvas/js/gallery.js";

// A contract fixture for reproducible CI. It checks the public descriptors
// and real page state but is not evidence that a specific host supports them.
async function install(context) {
  await context.addInitScript(() => {
    const tools = new Map();
    Object.defineProperty(document,"modelContext",{value:{
      registerTool(t,{signal}) {
        tools.set(t.name,t);
        signal.addEventListener("abort",()=>tools.delete(t.name));
      },
    }});
    window.testTools = tools;
  });
}
const call = (page, name, args = {}) => page.evaluate(([key,params])=>window.testTools.get("canvas_"+key).execute(params),[name,args]);
const read = page => call(page,"context");
const edit = async (page,operations,mode = "apply",revision,summary) => call(page,"edit", {revision:revision || (await read(page)).revision,mode,operations,summary});
const block = (page,id) => page.locator('[data-id="'+id+'"]');
const click = (page,name) => page.getByRole("button",{name,exact:true}).click();
const text = (id,copy) => ({action:"add",type:"text",id,props:{text:copy}});
const change = (id,text) => ({action:"update",id,props:{text}});
async function open(page,expected = "Saved locally") {
  await page.goto("./");
  await expect(page.locator("#save")).toHaveText(expected);
}
async function setText(page,id,value) {
  await block(page,id).dblclick();
  const field = page.locator(".inline-editor");
  await field.fill(value);
  await field.press("Control+Enter");
  await expect(block(page,id)).toContainText(value);
}

test.describe("contract and human handoff",()=>{
  test.beforeEach(async({context,page})=>{
    await install(context);
    await open(page);
  });

  test("construct, intervene, accept, vary, selectively revert, reopen, continue, export offline",async({page,context},info)=>{
    const ex = GALLERY.find(g=>g.id==="ferry");
    const fresh = await call(page,"create",{title:ex.title});
    const operations = [{action:"theme",value:ex.theme},...ex.blocks.map(b=>({...b,action:"add"}))];
    const plan = await edit(page,operations,"validate",fresh.revision);
    expect(plan).toMatchObject({ok:true,valid:true,errors:{}});
    expect((await read(page)).count).toBe(0);
    const built = await edit(page,operations,"apply",fresh.revision);
    expect(built.changed).toBe(true);
    await expect(block(page,"profit")).toContainText("€122,110");
    const old = await edit(page,[change("headline","Island service")]);
    await setText(page,"brief","How much does one extra euro earn?");
    const human = await read(page);
    expect(human.selected[0]).toMatchObject({id:"brief",summary:"How much does one extra euro earn?"});
    expect(human.recent[0].actor).toBe("user");
    const answer = { ...text("answer","Gain vs €10: €{{profit - 122110}}"), position:{after:"brief"},parent:"intro" };
    const proposal = await edit(page,[answer],"propose",human.revision,"Compare with the base fare");
    expect(proposal.proposal).toBeTruthy();
    await expect(block(page,"answer")).toHaveCount(0);
    await click(page,"Review agent proposals");
    await click(page,"Preview proposal");
    await expect(block(page,"answer")).toContainText("€0");
    const slider = page.getByRole("slider",{name:"One-way fare"});
    await slider.press("ArrowRight");
    await expect(block(page,"profit")).toContainText("€214,000");
    expect((await call(page,"inspect",{ids:["profit"],include:["model"]})).items[0].value).toBe(122110);
    expect((await call(page,"export",{format:"json"})).canvas.blocks.find(b=>b.id==="fare").props.value).toBe(10);
    await click(page,"Accept proposal");
    await expect(page.locator("#review")).toBeHidden();
    await expect(block(page,"profit")).toContainText("€122,110");
    await slider.press("ArrowRight");
    await expect(block(page,"answer")).toContainText("€91890");
    const now = await read(page);
    expect(now.recent[1].approvedBy).toBe("user");
    const revert = await call(page,"revert",{revision:now.revision,action:"revert",seq:old.seq});
    expect(revert.changed).toBe(true);
    await expect(block(page,"headline")).toContainText(ex.title);
    await expect(block(page,"brief")).toContainText("one extra euro");
    await expect(slider).toHaveValue("11");
    const url = page.url();
    await page.close();
    const second = await context.newPage();
    await second.goto(url);
    await expect(block(second,"profit")).toContainText("€214,000");
    const focused = await call(second,"inspect",{ids:["answer"],include:["props","model","data","geometry"]});
    expect(focused.items[0].inputs).toContain("profit");
    expect(focused.items[0].bounds.issues).toEqual([]);
    const task = await edit(second,[{action:"comment",target:"answer",text:"Check capacity next."}]);
    expect(task.changed).toBe(true);
    const html = await call(second,"export",{format:"html"});
    expect(html.html).not.toContain("Check capacity next.");
    await click(second,"Preview options");
    await click(second,"Export");
    const saved = second.waitForEvent("download");
    await click(second,"Interactive HTML");
    const file = info.outputPath("final.html");
    await (await saved).saveAs(file);
    await context.setOffline(true);
    await second.goto(pathToFileURL(file).href);
    await expect(block(second,"answer")).toContainText("€91890");
    await second.getByRole("slider",{name:"One-way fare"}).press("ArrowLeft");
    await expect(block(second,"answer")).toContainText("€0");
  });

  test("two writers synchronize, reject conflicts, never replace an active text draft",async({context,page})=>{
    await edit(page,[text("a","First"),text("b","Second")]);
    const other = await context.newPage();
    await other.goto(page.url());
    await expect(block(other,"a")).toBeVisible();
    const rev = (await read(page)).revision;
    const [x,y] = await Promise.all([edit(page,[change("b","One")],"apply",rev),edit(other,[change("b","Two")],"apply",rev)]);
    expect([x,y].filter(r=>r.ok)).toHaveLength(1);
    expect([x,y].find(r=>!r.ok).code).toBe("stale");
    await expect.poll(async()=> (await read(page)).revision === (await read(other)).revision).toBeTruthy();
    await block(page,"a").dblclick();
    const field = page.locator(".inline-editor");
    await field.fill("A draft");
    const blocked = await edit(page,[change("a","Replace")]);
    expect(blocked.ok).toBeFalsy();
    await edit(other,[change("b","Other page")]);
    await expect(block(page,"b")).toHaveText("Other page");
    await expect(field).toHaveValue("A draft");
    await expect(field).toBeFocused();
    await field.press("Control+Enter");
    await expect(block(other,"a")).toHaveText("A draft");
    await block(page,"a").dblclick();
    await field.fill("Keep me");
    await edit(other,[change("a","Concurrent edit")]);
    await expect.poll(async()=> (await read(page)).revision === (await read(other)).revision).toBeTruthy();
    await field.press("Control+Enter");
    await expect(page.getByLabel("Unsaved draft",{exact:true}).locator("textarea").or(page.locator("dialog textarea"))).toHaveValue("Keep me");
    await expect(block(page,"a")).toHaveText("Concurrent edit");
  });

  test("persists pending proposals, rejects stale acceptance and leaves rejected work out of history",async({page})=>{
    const seed = await edit(page,[text("one","Initial")]);
    const p = await edit(page,[{action:"delete",id:"one"}]);
    expect(p.proposal).toBeTruthy();
    await page.reload();
    await click(page,"Preview options");
    await click(page,"Review agent proposals");
    await click(page,"Reject");
    await expect(block(page,"one")).toBeVisible();
    expect((await read(page)).recent[0].seq).toBe(seed.seq);
    await edit(page,[change("one","Preview")],"propose");
    await edit(page,[change("one","Already changed")]);
    await expect(page.getByText(/Request a fresh proposal/)).toBeVisible();
    await expect(page.getByRole("button",{name:"Preview proposal"})).toHaveCount(0);
    await click(page,"Reject");
    await click(page,"Agent access");
    await page.getByRole("checkbox",{name:"Review all agent edits"}).check();
    const guarded = await edit(page,[change("one","Should wait")]);
    expect(guarded.proposal).toBeTruthy();
    expect((await read(page)).reviewOnly).toBe(true);
    await expect(block(page,"one")).toHaveText("Already changed");
  });

  test("interrupted calls and malformed operations have no partial effects",async({page})=>{
    const before = await read(page);
    const rejected = [
      {action:"add",type:"chart",props:{series:[{values:["bad"]}]}},
      {action:"add",type:"embed",props:{url:"file:///untrusted"}},
      {action:"css",value:"body { position: fixed }"},
      {action:"add",type:"group",id:"recursive",parent:"recursive"},
    ];
    for (const bad of rejected) {
      expect((await edit(page,[text("seed","Seed"),bad])).ok).toBe(false);
    }
    const result = await page.evaluate(async revision=>{
      const c = new AbortController();
      const p = window.testTools.get("canvas_edit").execute({mode:"apply",revision,operations:[{action:"add",type:"divider"}]}, {signal:c.signal});
      c.abort();
      return p;
    },before.revision);
    expect(result.ok).toBeFalsy();
    const after = await read(page);
    expect(after).toMatchObject({revision:before.revision,recent:[],count:0});
  });

  test("note, search, reply, history details, snapshot comparison, fork and snapshot restore",async({page})=>{
    const added = await edit(page,[text("a","Design for change")]);
    await block(page,"a").click();
    await click(page,"Add note (C)");
    await page.getByLabel("Note text").fill("Can you tighten the wording?");
    await click(page,"Add note");
    const note=(await read(page)).notes[0];
    expect(note.target).toBe("a");
    const found=await call(page,"inspect",{query:"tighten",include:["notes"]});
    expect(found.items[0].id).toBe("a");
    const snapshot=await call(page,"snapshot",{action:"save",revision:found.revision,name:"Original"});
    const reply=await edit(page,[change("a","Design for tomorrow"),{action:"resolve",id:note.id,text:"Updated"}]);
    expect((await read(page)).notes).toEqual([]);
    const compare=await call(page,"files",{snapshot:snapshot.id});
    expect(compare.diff.find(x=>x.id==="a").after).toBe("Design for tomorrow");
    const log=await call(page,"history",{seq:reply.seq});
    expect(log.diff[0].before).toBe("Design for change");
    expect(log.diff.find(d=>d.field.includes("status"))).toMatchObject({before:"Open",after:"Resolved"});
    expect(log.diff.find(d=>d.field.includes("Agent reply"))).toMatchObject({id:"a",after:"Updated"});
    const original=(await read(page)).id;
    const branch=await call(page,"snapshot",{action:"fork",revision:reply.revision,snapshot:snapshot.id,name:"Exploration"});
    expect(branch.id).not.toBe(original);
    await expect(block(page,"a")).toHaveText("Design for change");
    await call(page,"open",{id:original});
    await click(page,"History and proposals");
    await click(page,"Snapshots");
    await click(page,"Restore");
    await page.getByRole("dialog").getByRole("button",{name:"Restore"}).click();
    await expect(block(page,"a")).toHaveText("Design for change");
    await click(page,"Undo (Ctrl+Z)");
    await expect(block(page,"a")).toHaveText("Design for tomorrow");
    expect(added.seq).toBeGreaterThan(0);
  });

  test("discover types alongside formulas and simulate scenarios without saving",async({page})=>{
    const help = await call(page,"guide",{types:["stat","control"],topic:"formulas"});
    expect(help.stat.props.value).toBeTruthy();
    expect(help.control.props.value).toBeTruthy();
    expect(help.functions).toContain("CEIL");
    const start = await call(page,"create",{example:"ferry"});
    const operations = [{action:"update",id:"fare",props:{value:11}}];
    const plan = await call(page,"edit",{revision:start.revision,mode:"validate",operations,observe:["fare","profit","brief"]});
    expect(plan.values).toMatchObject({fare:11,profit:214000});
    expect(plan.values.brief.length).toBeGreaterThan(10);
    expect((await read(page)).revision).toBe(start.revision);
    await expect(block(page,"profit")).toContainText("€122,110");
    const bad=await edit(page,[{...operations[0],position:{index:1}}]);
    expect(bad.error).toContain("position");
    const wrong=await edit(page,[{action:"delete",id:"fare"}],"invalid");
    expect(wrong.ok).toBe(false);
    expect((await read(page)).pending).toHaveLength(0);
  });

  test("large page paginates results and a long table remains editable",async({page})=>{
    const ops = Array.from({length:999},(_,i)=>text("line"+i,"Line "+i));
    ops.unshift({action:"add",type:"table",id:"grid",props:{columns:["id","count"],rows:Array.from({length:10000},(_,i)=>[i,i+3])}});
    const batch = await edit(page,ops);
    expect(batch.ok).toBeTruthy();
    const last = await call(page,"inspect",{offset:997,limit:10});
    expect(last.items.map(i=>i.id)).toEqual(["line996","line997","line998"]);
    const data = await call(page,"inspect",{ids:["grid"],include:["data"],row:9999});
    expect(data.items[0].data.rows).toEqual([[9999,10002]]);
    const updated=await edit(page,[{action:"cells",id:"grid",cells:[{row:9999,column:"count",value:12000}]}]);
    expect(updated.changed).toBe(true);
    await page.locator("td").nth(1).dblclick();
    await page.locator(".inline-editor").fill("15");
    await page.locator(".inline-editor").press("Enter");
    await expect(page.locator("td").nth(1)).toHaveText("15");
    const revert=await call(page,"revert",{revision:(await read(page)).revision,action:"revert",seq:updated.seq});
    expect(revert.changed).toBe(true);
    const tail=await call(page,"inspect",{ids:["grid"],include:["data"],row:9999});
    expect(tail.items[0].data).toMatchObject({source:"grid",rows:[[9999,10002]]});
    await page.reload();
    await expect(page.locator("td").nth(1)).toHaveText("15");
    await expect(page.locator(".cv-block")).toHaveCount(1000);
  });
});

test.describe("drafts and references",()=>{
  test.beforeEach(async({context,page})=>{ await install(context); await open(page); });

  test("dirty properties and unsent instructions protect the view but allow work elsewhere",async({page})=>{
    const start=await call(page,"create",{example:"ferry"});
    await block(page,"headline").click();
    await page.locator("#dock [data-action=inspect]").click();
    const input=page.getByLabel("Text",{exact:true});
    await input.fill("Human’s revised heading");
    expect((await read(page)).editing).toBe("headline");
    expect((await call(page,"create",{title:"Interrupt"})).ok).toBe(false);
    expect((await edit(page,[change("headline","Too soon")])).ok).toBe(false);
    expect((await edit(page,[change("brief","A new brief")])).changed).toBe(true);
    await block(page,"brief").click();
    await block(page,"headline").click();
    await expect(input).toHaveValue("Human’s revised heading");
    await click(page,"Apply changes");
    await click(page,"Apply changes");
    await expect(block(page,"headline")).toContainText("Human’s revised heading");
    await click(page,"Notes");
    await page.getByLabel("Note text").fill("I am thinking");
    const c=await read(page);
    expect(c.editing).toBe("$note");
    expect((await call(page,"open",{id:start.id})).ok).toBe(false);
    expect((await call(page,"snapshot",{action:"fork",name:"Interrupt",revision:c.revision})).ok).toBe(false);
    await click(page,"Close panel");
    await click(page,"Notes");
    await expect(page.getByLabel("Note text")).toHaveValue("I am thinking");
    await click(page,"Add note");
    await expect(page.locator("[data-thread]")).toContainText("I am thinking");
    expect((await read(page)).editing).toBeNull();
  });

  test("reverting an earlier input cannot break a new reference or strand an invalid slider",async({page})=>{
    const input = await edit(page,[{action:"add",type:"control",id:"price",props:{min:0,max:100,value:20}}]);
    expect((await call(page,"revert",{revision:input.revision,action:"undo"})).ok).toBe(false);
    const later = await edit(page,[{action:"add",type:"stat",id:"gross",props:{label:"Gross",value:"=price*2"}}]);
    const remove=await call(page,"revert",{action:"revert",revision:later.revision,seq:input.seq});
    expect(remove.changed).toBe(false);
    expect(remove.skipped[0]).toContain("gross");
    const limit=await edit(page,[{action:"update",id:"price",props:{max:200}}]);
    const high=await edit(page,[{action:"update",id:"price",props:{value:150}}]);
    const restore=await call(page,"revert",{action:"revert",revision:high.revision,seq:limit.seq});
    expect(restore.changed).toBe(false);
    expect(restore.skipped[0]).toContain("price");
    await page.reload();
    await expect(block(page,"gross")).toContainText("300");
    expect((await read(page)).errors).toEqual([]);
  });

  test("a removed block's instruction stays detached from a new paragraph",async({page})=>{
    await edit(page,[text("text","Old topic"),{action:"comment",target:"text",text:"Clarify the old topic"}]);
    await block(page,"text").click();
    await click(page,"Delete selection");
    await click(page,"Start writing");
    const draft=page.locator(".inline-editor");
    await draft.fill("A new subject");
    await draft.press("Control+Enter");
    await expect(block(page,"text2")).toContainText("A new subject");
    const result=await call(page,"inspect",{include:["notes"]});
    expect(result.items[0].notes).toEqual([]);
    expect(result.detached[0].target).toBe("text");
  });
});

// Seed the actual three-store schema shipped by PR 23 before loading v2.
async function legacy(page,unreadable=false) {
  await page.goto("../");
  await page.evaluate(bad=>new Promise((resolve,reject)=>{
    const req=indexedDB.open("webmcp-canvas",1);
    req.onupgradeneeded=()=>{
      const db=req.result;
      db.createObjectStore("docs",{keyPath:"id"});
      db.createObjectStore("changes",{keyPath:"seq",autoIncrement:true}).createIndex("docId","docId");
      db.createObjectStore("snapshots",{keyPath:"id"}).createIndex("docId","docId");
    };
    req.onerror=()=>reject(req.error);
    req.onsuccess=()=>{
      const db=req.result;
      const tx=db.transaction(["docs","changes","snapshots"],"readwrite");
      const heading = text=>({id:"old",type:"heading",props:{level:1,text,eyebrow:"Original"},span:12,style:{}});
      const canvas={title:"Old shore",theme:{accent:"color(display-p3 0.1 0.3 0.8)"},css:".cv-heading { position:fixed }",
        blocks:[heading("{{Customer}}"),{id:"rate",type:"stat",props:{label:"Literal",value:"=account",delta:"",trend:"flat"},style:{},span:6}]};
      tx.objectStore("docs").put({...canvas,id:"c_old",createdAt:100,updatedAt:123,undo:[1],redo:[]});
      if (bad) tx.objectStore("docs").put({...canvas,id:"c_bigger",title:"Long series",createdAt:120,updatedAt:200,undo:[],redo:[],
        blocks:[{type:"chart",id:"chart1",span:12,style:{},props:{series:[{name:"A",values:Array(1001).fill(1)}]}}]});
      tx.objectStore("changes").add({docId:"c_old",actor:"agent",at:123,kind:"edit",summary:"Inserted placeholder",ops:[
        {op:"update",block:heading("{{Customer}}")}],inverse:[{op:"update",block:heading("Before")}]});
      tx.objectStore("snapshots").add({id:"s_old",name:"Version one",docId:"c_old",at:122,canvas});
      tx.oncomplete=()=>{db.close();resolve();};
      tx.onabort=()=>reject(tx.error);
    };
  }),unreadable);
}
const stored=(page,id)=>page.evaluate(async id=>(await import("./js/store.js")).getDoc(id),id);

test("upgrade in place with unchanged source until first write, old undo and later formulas intact",async({page,context})=>{
  await install(context);
  await legacy(page);
  await open(page,"Preview");
  await expect(block(page,"old")).toContainText("{{Customer}}");
  await expect(block(page,"rate")).toContainText("=account");
  await expect(page.locator("#custom")).toHaveText("");
  expect((await stored(page,"c_old")).version).toBeUndefined();
  const files=await call(page,"files");
  expect(files).toMatchObject({open:"c_old",revision:"c_old:123",snapshots:[{id:"s_old",name:"Version one"}]});
  await click(page,"Preview options");
  await click(page,"Edit");
  await click(page,"Undo (Ctrl+Z)");
  await expect(block(page,"old")).toContainText("Before");
  expect(await stored(page,"c_old")).toMatchObject({version:2,createdAt:100,redo:[1]});
  await click(page,"Redo (Ctrl+Y)");
  await expect(block(page,"old")).toContainText("{{Customer}}");
  const add=await edit(page,[{action:"add",type:"stat",id:"new",props:{value:"=21*2"}}]);
  const revert=await call(page,"revert",{revision:add.revision,action:"revert",seq:1});
  expect(revert.changed).toBe(true);
  await page.reload();
  await expect(block(page,"new")).toHaveText("42");
  await expect(block(page,"old")).toContainText("Before");
  const backup=(await call(page,"export",{format:"json"})).canvas;
  expect(backup.css).toContain("position:fixed");
  expect(backup.blocks.find(b=>b.id==="rate").props.literal).toBe(true);
  const fork=await call(page,"snapshot",{action:"fork",name:"Old version",snapshot:"s_old",revision:revert.revision});
  expect(fork.id).not.toEqual("c_old");
  await expect(block(page,"old")).toContainText("{{Customer}}");
  await expect(block(page,"new")).toHaveCount(0);
});

test("incompatible legacy content stays downloadable without blocking the other documents",async({page})=>{
  await legacy(page,true);
  await open(page,"Preview");
  await expect(page.getByRole("dialog",{name:"Original canvas kept"})).toContainText("Long series");
  const wait=page.waitForEvent("download");
  await click(page,"Download original JSON");
  const {readFile}=await import("node:fs/promises");
  const data=JSON.parse(await readFile(await (await wait).path(),"utf8"));
  expect(data.version).toBe(1);
  expect(data.canvas.blocks[0].props.series[0].values).toHaveLength(1001);
  expect((await stored(page,"c_bigger")).updatedAt).toBe(200);
  await click(page,"Close");
  await expect(block(page,"old")).toContainText("{{Customer}}");
});

test("interrupt between recording history and saving the document rolls back both stores",async({page,context})=>{
  await install(context);
  await open(page);
  const start = await read(page);
  await page.evaluate(()=>{
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function(...args) {
      if (this.name==="docs") {
        IDBObjectStore.prototype.put=put;
        const request=put.apply(this,args);
        this.transaction.abort();
        return request;
      }
      return put.apply(this,args);
    };
  });
  const fail=await edit(page,[text("absent","Must roll back")]);
  expect(fail.ok).toBe(false);
  await page.reload();
  const stable=await read(page);
  expect(stable).toMatchObject({revision:start.revision,count:0,recent:[]});
  expect((await edit(page,[text("real","Retry")])).changed).toBe(true);
  expect((await read(page)).recent).toHaveLength(1);
});

test("the second occurrence stays selected and unpublished draft highlights are private",async({page,context})=>{
  await install(context);
  await open(page);
  await edit(page,[text("copy","Hello repeat and repeat world")]);
  await block(page,"copy").click();
  await block(page,"copy").locator("p").evaluate(node=>{
    const range=document.createRange();
    range.setStart(node.firstChild,17);
    range.setEnd(node.firstChild,23);
    getSelection().removeAllRanges();
    getSelection().addRange(range);
  });
  await expect.poll(async()=> (await read(page)).highlight).toMatchObject({id:"copy",start:17,end:23,text:"repeat"});
  await page.keyboard.press("Enter");
  await page.keyboard.insertText("TWO");
  const input=page.locator(".inline-editor");
  await expect(input).toHaveValue("Hello repeat and TWO world");
  await input.press("Control+a");
  const result = await read(page);
  expect(result.highlight).toBeNull();
  expect(JSON.stringify(result)).not.toContain("TWO");
  await input.press("Control+Enter");
  await expect(block(page,"copy")).toHaveText("Hello repeat and TWO world");
});

test("a concurrent title change cannot be overwritten by blurring a stale field",async({page,context})=>{
  await install(context);
  await open(page);
  const remote=await context.newPage();
  await remote.goto(page.url());
  const title=page.getByLabel("Canvas title");
  await title.fill("Local pending");
  expect((await edit(remote,[{action:"title",value:"Remote title"}])).changed).toBe(true);
  await expect.poll(async()=> (await read(page)).title).toBe("Remote title");
  await title.press("Enter");
  await expect(page.getByLabel("Your unsaved title")).toHaveValue("Local pending");
  await expect(title).toHaveValue("Remote title");
  expect((await read(remote)).title).toBe("Remote title");
});

test("the selected point survives cross-filtering and the agent can fill a human board region",async({page,context})=>{
  await install(context);
  await open(page);
  await call(page,"create",{example:"signal"});
  const plot=block(page,"rates").locator(".cv-viz-plot");
  await plot.press("ArrowRight");
  await plot.press("Enter");
  await expect(page.getByRole("combobox",{name:"Traffic channel"})).toHaveValue("Search");
  const point=await read(page);
  expect(point.point).toMatchObject({id:"rates",label:"Search",source:"sample",sourceRows:[1],value:6});
  await block(page,"audience").locator(".cv-viz-plot").click({modifiers:["Shift"]});
  expect((await read(page)).selected.map(b=>b.id)).toEqual(["rates","audience"]);
  const board=await call(page,"create",{title:"Comparison"});
  const created=await edit(page,[{action:"add",type:"group",id:"board",props:{layout:"board"}}],"apply",board.revision);
  const a=await page.locator(".cv-board").boundingBox();
  await page.mouse.move(a.x+a.width/3+5,a.y+40);
  await page.mouse.down();
  await page.mouse.move(a.x+a.width*.71,a.y+155,{steps:5});
  await page.mouse.up();
  const region=(await read(page)).region;
  expect(region).toMatchObject({parent:"board",x:4,y:1,w:5,h:4});
  const {parent,w,x,y,h}=region;
  const placed=await edit(page,[{...text("comparison","North · 17%     South · 23%"),parent,span:w,box:{x,y,h}}],"apply",created.revision);
  expect(placed.changed).toBe(true);
  const bounds=(await call(page,"inspect",{ids:["comparison"],include:["geometry"]})).items[0].bounds;
  expect(Math.abs(bounds.x-a.x-a.width/3)).toBeLessThan(6);
  expect(bounds.issues).toEqual([]);
});

test("agents can inspect, validate and keep a linked preview without polluting the library",async({context,page})=>{
  await install(context);
  await page.goto("./#example=signal");
  await expect(page.locator("body")).toHaveAttribute("data-mode","preview");
  const start = await read(page);
  expect(start).toMatchObject({temporary:true,mode:"preview",example:"signal"});
  expect((await call(page,"files")).canvases).toEqual([]);
  const chart = page.getByRole("button",{name:/Opens per 100 views/});
  await chart.press("ArrowRight");
  await chart.press("Enter");
  await expect(block(page,"inkRate")).toContainText("6%");
  const trial = await read(page);
  expect(trial.point).toMatchObject({source:"sample",sourceRows:[1],label:"Search"});
  expect(trial.revision).not.toBe(start.revision);
  const inspect = await call(page,"inspect",{ids:["inkRate"],include:["model"]});
  expect(inspect.items[0].value).toBe(0.06);
  const ops = [{action:"cells",id:"sample",cells:[{row:1,column:"Ink opens",value:150}]}];
  expect((await edit(page,ops,"validate",start.revision)).code).toBe("stale");
  const plan=await call(page,"edit",{revision:trial.revision,mode:"validate",operations:ops,observe:["inkRate","sunRate"]});
  expect(plan.values).toEqual({inkRate:0.1,sunRate:0.07});
  expect(await edit(page,ops,"apply",trial.revision)).toMatchObject({ok:false,code:"preview",recover:expect.stringContaining("canvas_open")});
  expect((await call(page,"files")).canvases).toEqual([]);
  const saved=await call(page,"open",{id:trial.id});
  expect(saved.ok).toBe(true);
  expect(saved.id).not.toBe(trial.id);
  expect((await read(page)).mode).toBe("edit");
  await expect(block(page,"inkRate")).toContainText("6%");
  expect((await edit(page,ops,"apply",saved.revision)).changed).toBe(true);
  await expect(block(page,"inkRate")).toContainText("10%");
});

test("temporary URL inputs stay out of history and yield to newer saved changes",async({context,page})=>{
  await install(context);
  await open(page);
  const doc = await call(page,"create",{example:"ferry"});
  const other = await context.newPage();
  await other.goto(page.url());
  await expect(other.locator("#save")).toHaveText("Preview");
  const fare=other.getByRole("slider",{name:"One-way fare"});
  await fare.press("ArrowRight");
  await expect(block(other,"profit")).toContainText("€214,000");
  expect((await read(other)).recent).toEqual([]);
  expect((await stored(other,doc.id)).blocks.find(b=>b.id==="fare").props.value).toBe(10);
  expect((await read(page)).revision).toBe(doc.revision);
  const kept = await edit(page,[{action:"update",id:"fare",props:{value:12}}]);
  await expect(fare).toHaveValue("12");
  await expect(other.locator("#save")).toHaveText("Preview");
  expect((await read(other)).revision).toBe(kept.revision);
  await click(other,"Preview options");
  await click(other,"Edit");
  await expect(other.locator("#dock")).toBeVisible();
  expect((await read(other)).id).toBe(doc.id);
});
