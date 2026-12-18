// Agent work goes through the MCP server. Only ordinary human input and
// screenshots use Playwright on the isolated app's own WebView2 test port.
import { chromium, expect } from "@playwright/test";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { writeFile } from "node:fs/promises";
import { GALLERY } from "../../site/canvas/js/gallery.js";
import { board, buildBoard } from "./board.mjs";
import { batches, opsName } from "./ops.mjs";

const block = (page,id) => page.locator('#page [data-id="'+id+'"]');
const click = (page,name) => page.getByRole("button",{name,exact:true}).click();
const question = "What does one extra euro on the fare earn?";
const handoff = "For the next editor: how much profit would we lose to the €35 port surcharge over a year? Add a live comparison that follows the timetable. Keep my current inputs, answer here and resolve this note.";

async function boardReview(invoke,page,shot) {
  const fresh = await invoke("canvas_create",{title:board.title});
  const built = await invoke("canvas_edit",{mode:"apply",revision:fresh.revision,operations:buildBoard,summary:"Compare the eight leases"});
  expect(built,built.error).toMatchObject({changed:true,formulaErrorCount:0});
  const read = ()=>invoke("canvas_context");
  const ref = await read();
  expect(ref.count).toBe(45);
  const figure = await invoke("canvas_inspect",{ids:["profit"]});
  expect(figure.items[0]).toMatchObject({value:30446.94,trend:"up"});
  const scrolled = await invoke("canvas_scroll",{id:"end",align:"center"});
  expect(scrolled.viewport.visible).toContain("end");
  expect(scrolled.viewport.scrollY).toBeGreaterThan(0);
  await expect(block(page,"end")).toBeInViewport();
  await expect(page.locator("iframe")).toHaveCount(0);
  await shot("board-appendix");
  const back = await invoke("canvas_scroll",{y:0});
  expect(back.viewport.scrollY).toBe(0);
  expect(back.revision).toBe(built.revision);
  const revision = built.revision;
  const proposal = await invoke("canvas_edit",{mode:"propose",revision,summary:"Budget for the third shift",operations:[
    {action:"update",id:"labour",props:{value:11900}},
    {action:"reply",id:ref.notes[0].id,text:"It adds €2,100 per month at each site."},
  ]});
  expect(proposal.pendingReplies).toBe(1);
  await invoke("canvas_edit",{mode:"apply",revision,operations:[{action:"update",id:"end",props:{text:"Checked the lease schedule"}}]});
  expect((await read()).pending[0]).toMatchObject({rebased:true,stale:false});
  await click(page,"Notes");
  await expect(page.locator(".pending-reply")).toContainText("€2,100");
  await shot("board-pending");
  await click(page,"Review proposed reply");
  await click(page,"Preview proposal");
  await expect(block(page,"profit")).toContainText("€15,746.94");
  await click(page,"Accept proposal");
  await expect(page.locator("#review")).toBeHidden();
  const undo = await invoke("canvas_revert",{action:"undo",revision:(await read()).revision});
  expect(undo.changed).toBe(true);
  const after = await invoke("canvas_inspect",{ids:["profit"],include:["notes"]});
  expect(after.items[0].value).toBe(30446.94);
  expect(after.items[0].notes[0].replies).toHaveLength(1);
  console.log("WebView2 board · 45 blocks, 9 columns, scroll to appendix and back, rebased proposal and retained reply");
}

async function dispatchReview(invoke,page,shot) {
  const fresh = await invoke("canvas_create",{title:opsName});
  let {revision} = fresh;
  for (const operations of batches) {
    const result = await invoke("canvas_edit",{mode:"apply",operations,revision});
    expect(result,result.error).toMatchObject({changed:true,formulaErrorCount:0});
    revision = result.revision;
  }
  const draft = await invoke("canvas_edit",{mode:"validate",revision,observe:["mix","stress","net","win"],operations:[
    {action:"update",id:"region",props:{value:"APAC"}},{action:"update",id:"volume",props:{value:1.2}},
  ]});
  expect(draft.valid).toBe(true);
  expect(draft.values.net).toBeCloseTo(98226.18,2);
  expect(draft.values.win).toContain("Atlas");
  expect(draft.values.mix.series[0].values).toHaveLength(3);
  const error = await invoke("canvas_edit",{mode:"validate",revision,operations:[{action:"update",id:"booked",props:{value:"=1/0"}}]});
  expect(error).toMatchObject({ok:true,valid:false,structureValid:true});
  const fork = await invoke("canvas_snapshot",{action:"fork",revision,name:"Dispatch alternative"});
  expect(fork).toMatchObject({opened:false,currentId:fresh.id,revision});
  const selection=await invoke("canvas_select",{ids:["route"]});
  expect(selection).toMatchObject({focused:"route",revision});
  await expect(block(page,"route")).toBeInViewport();
  await expect(block(page,"route").locator(".cv-viz-wire").last()).toHaveAttribute("d",/^M/);
  await shot("northstar-route");
  const {proposal,withdrawToken}=await invoke("canvas_edit",{mode:"apply",revision,operations:[{action:"delete",id:"rule"}]});
  expect(await invoke("canvas_withdraw",{proposal,withdrawToken})).toMatchObject({withdrawn:proposal,changed:false,revision});
  expect(await invoke("canvas_context")).toMatchObject({id:fresh.id,pending:[],count:34,revision});
  console.log("WebView2 dispatch · 34 blocks, APAC €98,226.18, observed charts, selection, background fork, withdrawal");
}

export async function journey(invoke,uiPort,directory) {
  if (!uiPort) throw Error("Run native.ps1 -Journey with a fresh isolated profile.");
  const host = await chromium.connectOverCDP("http://127.0.0.1:"+uiPort,{timeout:8000});
  try {
    const page = host.contexts().flatMap(c=>c.pages()).find(p=>p.url().startsWith("http://127.0.0.1:4178/canvas/"));
    expect(page).toBeTruthy();
    page.setDefaultTimeout(7500);
    const shot = name=>page.screenshot({path:join(directory,name+".png"),animations:"disabled",timeout:6000});
    const read = ()=>invoke("canvas_context");
    // The smoke test has already saved a ferry model in this WebView2 profile.
    // A second visit with the desktop startup URL must still show Canvas home.
    const saved = await read();
    await page.goto("http://127.0.0.1:4178/canvas/");
    await expect(page.locator("#home")).toBeVisible();
    await expect(page.locator("#top")).toBeHidden();
    await expect(page).toHaveURL("http://127.0.0.1:4178/canvas/");
    await expect.poll(async()=> (await read()).mode).toBe("home");
    const library = await invoke("canvas_files");
    expect(library.open).toBeNull();
    expect(library.canvases.some(file=>file.id === saved.id)).toBe(true);
    await shot("welcome");
    await page.goto("http://127.0.0.1:4178/canvas/#example=ferry");
    await expect(page.getByRole("button",{name:"Exit presentation"})).toBeVisible();
    await expect(page.locator("#top")).toBeHidden();
    const presenting = await read();
    expect(presenting.mode).toBe("present");
    await page.getByRole("slider",{name:"One-way fare"}).press("ArrowRight");
    await expect(block(page,"profit")).toContainText("€214,000");
    await page.keyboard.press("Escape");
    await expect(page.locator("#top")).toBeVisible();
    await expect(page.locator("#dock")).toBeVisible();
    expect(await read()).toMatchObject({mode:"edit",id:presenting.id});
    await page.reload();
    await expect(page.getByRole("button",{name:"Exit presentation"})).toBeVisible();
    await expect(block(page,"profit")).toContainText("€214,000");
    await click(page,"Exit presentation");
    await expect(page.locator("#top")).toBeVisible();
    expect(await read()).toMatchObject({mode:"edit",id:presenting.id});
    console.log("WebView2 URL opened in Present. Escape and Exit restored the same editor.");
    await boardReview(invoke,page,shot);
    await dispatchReview(invoke,page,shot);
    const example = GALLERY.find(g=>g.id==="ferry");
    const fresh = await invoke("canvas_create",{title:"The island line · handoff"});
    const operations = [{action:"theme",value:example.theme},...example.blocks.map(b=>({...b,action:"add"}))];
    const built = await invoke("canvas_edit",{revision:fresh.revision,mode:"apply",operations,summary:"Build a working island ferry budget"});
    expect(built.errors).toEqual({});
    const title = await invoke("canvas_edit",{revision:built.revision,mode:"apply",
      operations:[{action:"update",id:"headline",props:{text:"Two shores, one timetable"}}]});
    await expect(block(page,"headline")).toContainText("Two shores");
    await block(page,"brief").dblclick();
    const draft = page.locator(".inline-editor");
    await draft.fill(question);
    await draft.press("Control+Enter");
    await expect(block(page,"brief")).toContainText(question);
    const human = await read();
    expect(human.selected[0]).toMatchObject({id:"brief",summary:question});
    expect(human.recent[0].actor).toBe("user");
    const impact = await invoke("canvas_edit",{mode:"validate",revision:human.revision,
      operations:[{action:"update",id:"fare",props:{value:11}}],observe:["profit","riders"]});
    expect(impact.values.profit).toBe(214000);
    const proposal = await invoke("canvas_edit",{revision:human.revision,mode:"propose",summary:"Show the gain over the original €10 plan",
      operations:[{action:"add",type:"stat",id:"gain",parent:"intro",props:{label:"Change from the original budget",format:"eur",value:"=profit - 122110"}}]});
    expect(proposal.proposal).toBeTruthy();
    await click(page,"Review agent proposals");
    await click(page,"Preview proposal");
    await expect(block(page,"gain")).toContainText("€0");
    const fare = page.getByRole("slider",{name:"One-way fare"});
    await fare.press("ArrowRight");
    await expect(block(page,"gain")).toContainText("€91,890");
    await shot("review");
    await click(page,"Accept proposal");
    await expect(page.locator("#review")).toBeHidden();
    await expect(fare).toHaveValue("10");
    await fare.press("ArrowRight");
    await expect(block(page,"profit")).toContainText("€214,000");
    const revised = await read();
    expect(revised.recent[1].approvedBy).toBe("user");
    const reverted = await invoke("canvas_revert",{revision:revised.revision,action:"revert",seq:title.seq});
    expect(reverted.changed).toBe(true);
    await expect(block(page,"headline")).toContainText(example.title);
    await expect(block(page,"brief")).toContainText(question);
    await expect(fare).toHaveValue("11");
    await block(page,"profit").click();
    await click(page,"Add note (C)");
    await page.getByLabel("Note text").fill(handoff);
    await click(page,"Add note");
    await expect(page.locator("[data-thread]")).toContainText("next editor");
    await shot("handoff");
    await invoke("canvas_open",{id:(await invoke("canvas_files")).canvases.find(d=>d.id!==fresh.id).id});
    await invoke("canvas_open",{id:fresh.id});
    const again = await read();
    expect(again.notes[0]).toMatchObject({target:"profit",text:handoff});
    expect(again.recent[0].actor).toBe("user");
    await expect(block(page,"gain")).toContainText("€91,890");
    console.log("Reopened",again.id,again.revision,"gain €91,890",again.notes[0]);
  } finally { await host.close(); }
}

export async function complete(invoke,directory,scripted) {
  const reopened = await invoke("canvas_context");
  expect(reopened.title).toBe("The island line · handoff");
  if (scripted) {
    expect(reopened.notes[0].text).toBe(handoff);
    const note = reopened.notes[0];
    const inputs = await invoke("canvas_inspect",{ids:[note.target,"plan"],include:["props","model","notes"]});
    expect(inputs.items.find(b=>b.id==="profit").value).toBe(214000);
    const continued = await invoke("canvas_edit",{revision:reopened.revision,mode:"apply",operations:[
      {action:"add",id:"port",type:"stat",position:{after:"surcharge"},props:{label:"Annual impact of €35 per crossing",value:"=sailings * SUM(plan.Days) * 35",format:"eur"}},
      {action:"resolve",id:note.id,text:"At ten crossings per day this would cost €127,750 per year."}
    ],observe:["port"]});
    expect(continued.values.port).toBe(127750);
  }
  const {ok,...json} = await invoke("canvas_export",{format:"json"});
  expect(ok).toBe(true);
  expect(json.canvas.threads[0].resolved).toBe(true);
  expect(json.canvas.threads[0].replies.length).toBeGreaterThan(0);
  expect(json.canvas.blocks.length).toBeGreaterThan(23);
  await writeFile(join(directory,"island-line.json"),JSON.stringify(json,null,2)+"\n");
  const {html} = await invoke("canvas_export",{format:"html"});
  const file = join(directory,"island-line.html");
  expect(html).not.toContain(handoff);
  await writeFile(file,html);
  const browser = await chromium.launch({channel:process.env.CHANNEL || "chrome"});
  try {
    const page = await browser.newPage({offline:true});
    await page.goto(pathToFileURL(file).href);
    await expect(page.locator('[data-id="profit"]')).toContainText("€214,000");
    await expect(page.locator('[data-id="brief"]')).toContainText(question);
    await expect(page.locator("body")).toContainText("127,750");
    await page.getByRole("slider",{name:"One-way fare"}).press("ArrowLeft");
    await expect(page.locator('[data-id="gain"]')).toContainText("€0");
    await page.getByRole("slider",{name:"Crossings per day"}).press("ArrowRight");
    await expect(page.locator("body")).toContainText("153,300");
    console.log("Continued with "+json.canvas.blocks.length+" blocks and opened export offline. €127,750 → €153,300.");
  } finally { await browser.close(); }
}
