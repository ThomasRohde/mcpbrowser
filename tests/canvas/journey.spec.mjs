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
async function open(page) {
  await page.goto("./");
  await expect(page.locator("#save")).toHaveText("Saved locally");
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
    await page.locator("td").nth(1).dblclick();
    await page.locator(".inline-editor").fill("15");
    await page.locator(".inline-editor").press("Enter");
    await expect(page.locator("td").nth(1)).toHaveText("15");
    await page.reload();
    await expect(page.locator(".cv-block")).toHaveCount(1000);
  });
});
