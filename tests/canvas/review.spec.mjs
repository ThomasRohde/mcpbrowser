import { test, expect } from "@playwright/test";
import { install, call, read, edit, block, click, text, change, open } from "./contract.mjs";

const history = async (page,action) => call(page,"revert",{revision:(await read(page)).revision,action});
const inspect = async (page,id,include=[]) => (await call(page,"inspect",{ids:[id],include})).items[0];
async function preview(page,id) {
  await click(page,"Review agent proposals");
  const box = page.locator('[data-proposal="'+id+'"]');
  await box.getByRole("button",{name:"Preview proposal"}).click();
  await expect(page.locator("#review")).toBeVisible();
}
async function accept(page) {
  await click(page,"Accept proposal");
  await expect(page.locator("#review")).toBeHidden();
}

test.beforeEach(async({context,page})=>{
  await install(context);
  await open(page);
});

test("replies appear in Notes during review, acceptance posts once, mixed undo and redo keep the conversation",async({page})=>{
  const seed = await edit(page,[text("a","One"),text("b","Two"),{action:"comment",target:"a",text:"What will it cost?"}]);
  const id = seed.ids[2];
  const pending = await edit(page,[change("a","One plus a shift"),{action:"reply",id,text:"Another €2,100 per month."}],"propose");
  expect(pending).toMatchObject({changed:false,pendingReplies:1,revision:seed.revision});
  expect((await read(page)).pending[0]).toMatchObject({stale:false,pendingReplies:1});
  await click(page,"Notes");
  await expect(page.locator(".pending-reply")).toContainText("Another €2,100");
  const request = await call(page,"inspect",{query:"another",include:["notes"]});
  expect(request.items[0].notes[0]).toMatchObject({replies:[],pendingReplies:[{proposal:pending.proposal,text:"Another €2,100 per month."}]});
  expect((await call(page,"export",{format:"json"})).canvas.threads[0].replies).toEqual([]);
  await edit(page,[change("b","Still separate"),{action:"comment",target:"b",text:"Please keep me."}]);
  expect((await read(page)).pending[0]).toMatchObject({stale:false,rebased:true});
  await click(page,"Review proposed reply");
  await click(page,"Preview proposal");
  await expect(block(page,"a")).toHaveText("One plus a shift");
  await expect(block(page,"b")).toHaveText("Still separate");
  await accept(page);
  expect((await read(page)).pending).toHaveLength(0);
  for (const [action,value] of [["undo","One"],["redo","One plus a shift"],["undo","One"]]) {
    expect((await history(page,action)).changed).toBe(true);
    await expect(block(page,"a")).toHaveText(value);
    const notes = (await inspect(page,"a",["notes"])).notes;
    expect(notes[0].replies.map(x=>x.text)).toEqual(["Another €2,100 per month."]);
    expect(notes[0].pendingReplies).toBeUndefined();
    expect((await inspect(page,"b",["notes"])).notes[0].text).toBe("Please keep me.");
  }
  const rejected = await edit(page,[change("a","Rejected"),{action:"reply",id,text:"Withdraw this"}],"propose");
  await preview(page,rejected.proposal);
  await click(page,"Reject proposal");
  await expect(page.locator("#review")).toBeHidden();
  expect((await call(page,"inspect",{query:"Withdraw"})).total).toBe(0);
  expect((await inspect(page,"a",["notes"])).notes[0].replies).toHaveLength(1);
});

test("an unrelated edit, undo, redo, reload and a second approval leave a clean delete reviewable",async({page})=>{
  await edit(page,[text("a","Content"),text("old","Remove me"),text("other","Independent")]);
  const remove = await edit(page,[{action:"delete",id:"old"}]);
  const newCopy = await edit(page,[change("a","Suggested")],"propose");
  await edit(page,[change("other","Kept")]);
  for (const action of ["undo","redo"]) {
    expect((await history(page,action)).changed).toBe(true);
    expect((await read(page)).pending.map(p=>p.stale)).toEqual([false,false]);
  }
  await page.reload();
  await click(page,"Exit presentation");
  await preview(page,newCopy.proposal);
  await accept(page);
  await preview(page,remove.proposal);
  await expect(block(page,"old")).toHaveCount(0);
  await accept(page);
  await expect(block(page,"old")).toHaveCount(0);
  await expect(block(page,"other")).toHaveText("Kept");
  await expect(block(page,"a")).toHaveText("Suggested");
  await click(page,"Undo (Ctrl+Z)");
  await expect(block(page,"old")).toHaveText("Remove me");
  await expect(block(page,"other")).toHaveText("Kept");
});

test("overlapping edits and new dependents are blocked, undoing the conflict restores review",async({page})=>{
  await edit(page,[text("a","Before"),text("b","Protected"),{action:"add",type:"stat",id:"cost",props:{value:"42"}}]);
  const request = await edit(page,[change("a","After"),change("b","Should stay protected")],"propose");
  const remove = await edit(page,[{action:"delete",id:"cost"}]);
  await edit(page,[change("a","Newer"),{action:"add",type:"stat",id:"gross",props:{value:"=cost*2"}}]);
  const pending = (await read(page)).pending;
  expect(pending.find(p=>p.id===request.proposal).stale).toBe(true);
  expect(pending.find(p=>p.id===remove.proposal).reason).toMatch(/gross/);
  await click(page,"Review agent proposals");
  await expect(page.getByRole("button",{name:"Preview proposal"})).toHaveCount(0);
  const conflict = page.locator('[data-proposal="'+request.proposal+'"]');
  await expect(conflict).toContainText("Approval blocked");
  await conflict.getByText("View original changes").click();
  await expect(conflict.locator("ins").first()).toHaveText("After");
  await expect(page.getByRole("button",{name:"Accept proposal"})).toHaveCount(0);
  await expect(block(page,"a")).toHaveText("Newer");
  await expect(block(page,"b")).toHaveText("Protected");
  await click(page,"Undo (Ctrl+Z)");
  await expect(page.getByRole("button",{name:"Preview proposal"})).toHaveCount(2);
  await edit(page,[{action:"comment",text:"Keep the source",target:"cost"}]);
  expect((await read(page)).pending.find(p=>p.id===remove.proposal).stale).toBe(true);
});

test("the published radio script proposal can be previewed after unrelated changes and a reload",async({page},info)=>{
  await call(page,"create",{example:"air"});
  const trim="For thirty years Mara has watched for two little white circles in the upper right corner of the screen. The first is a warning. At the second she switches projectors without losing a frame. Once, during a snowstorm, a room full of children applauded the change. They knew about the circles. She laughed so hard she nearly missed the next one.";
  const p=await edit(page,[change("middle",trim)],"propose",undefined,"Trim the changeover scene to fit 90 s");
  await edit(page,[change("firstCue","Station ident · 5 s\nOpening · studio mic")]);
  // Simulate the forward-only format shipped before the board feedback.
  await page.evaluate(id=>new Promise((resolve,reject)=>{
    const req=indexedDB.open("webmcp-canvas");
    req.onsuccess=()=>{
      const db=req.result, tx=db.transaction("proposals","readwrite"), store=tx.objectStore("proposals");
      const item=store.get(id);
      item.onsuccess=()=>{ const {inverse,order,notes,withdrawToken,...old}=item.result; store.put(old); };
      tx.oncomplete=()=>{db.close();resolve();};
      tx.onabort=()=>reject(tx.error);
    };
  }),p.proposal);
  await page.reload();
  await click(page,"Exit presentation");
  expect((await read(page)).pending[0]).toMatchObject({rebased:true,stale:false});
  expect(await page.evaluate(async ()=>(await (await import("./js/store.js")).listProposals(location.hash.split("=")[1]))[0].inverse)).toBeUndefined();
  await preview(page,p.proposal);
  await expect(page.getByRole("button",{name:"Accept proposal"})).toBeVisible();
  await expect(page.getByRole("button",{name:"Accept changes"})).toBeVisible();
  await expect(block(page,"desk")).toContainText("On time");
  await expect(block(page,"middle")).toHaveText(trim);
  await page.screenshot({path:info.outputPath("radio-review.png"),animations:"disabled"});
  await click(page,"Accept changes");
  await expect(page.locator("#review")).toBeHidden();
  await expect(block(page,"middle")).toHaveText(trim);
  await expect(block(page,"firstCue")).toContainText("studio mic");
});

test("a proposal rejected in a second tab cannot be consumed by an old preview",async({page,context})=>{
  await edit(page,[text("a","Before"),text("b","Unrelated")]);
  const p = await edit(page,[change("a","After")],"propose");
  await edit(page,[change("b","Keep this")]);
  await preview(page,p.proposal);
  const tab = await context.newPage();
  await tab.goto(page.url());
  await expect(tab.locator("#present")).toBeVisible();
  // Directly remove the stored item to exercise the transaction check
  // before BroadcastChannel has a chance to dismiss the stale preview.
  await tab.evaluate(async id=>(await import("./js/store.js")).rejectProposal(id),p.proposal);
  await click(page,"Accept proposal");
  await expect(page.locator("#review")).toBeHidden();
  await expect(block(page,"a")).toHaveText("Before");
  expect((await read(page)).pending).toHaveLength(0);
  await expect(block(page,"b")).toHaveText("Keep this");
});

test("mixed edit keeps a new comment, without changing ordinary note-only undo",async({page})=>{
  await edit(page,[text("a","Before"),text("b","Other")]);
  await edit(page,[{action:"comment",target:"b",text:"Temporary"}]);
  await edit(page,[change("a","After"),{action:"comment",target:"a",text:"Retain this note"}]);
  for (const [action,count] of [["undo",2],["undo",1],["redo",2],["redo",2]]) {
    expect((await history(page,action)).changed).toBe(true);
    expect((await read(page)).openNotes).toBe(count);
    expect((await inspect(page,"a",["notes"])).notes.map(t=>t.text)).toEqual(["Retain this note"]);
  }
  await expect(block(page,"a")).toHaveText("After");
});

test("preview disclosure state is private, even with identical table content",async({page})=>{
  await edit(page,[text("a","Before"),{action:"add",type:"table",id:"table",props:{columns:["N"],rows:[[1]],collapsed:true}}]);
  const table = block(page,"table");
  await table.locator("summary").click();
  await expect(table.locator("tbody tr")).toHaveCount(1);
  const p = await edit(page,[change("a","After")],"propose");
  await preview(page,p.proposal);
  await expect(table.locator("tbody tr")).toHaveCount(0);
  await click(page,"Close preview");
  await expect(table.locator("tbody tr")).toHaveCount(1);
  await click(page,"Close panel");
  await call(page,"create",{json:(await call(page,"export",{format:"json"}))});
  await expect(table.locator("tbody tr")).toHaveCount(0);
});

test("withdrawal from another tab dismisses the active preview without changing saved content",async({page,context})=>{
  const seed=await edit(page,[text("status","Original")]);
  const pending=await edit(page,[change("status","Proposed")],"propose");
  const receipt={proposal:pending.proposal,withdrawToken:pending.withdrawToken};
  const tab=await context.newPage();
  await tab.goto(page.url());
  await expect(tab.locator("#present")).toBeVisible();
  await preview(page,pending.proposal);
  await expect(block(page,"status")).toHaveText("Proposed");
  expect(await call(tab,"withdraw",receipt)).toMatchObject({ok:true,revision:seed.revision,changed:false});
  await expect(page.locator("#review")).toBeHidden();
  await expect(block(page,"status")).toHaveText("Original");
  expect((await read(page)).pending).toHaveLength(0);
  expect((await call(tab,"withdraw",receipt)).ok).toBe(false);
  expect((await call(page,"history")).changes).toHaveLength(1);
});
