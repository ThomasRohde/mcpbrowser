// Agent work goes through the MCP server. Only ordinary human input and
// screenshots use Playwright on the isolated app's own WebView2 test port.
import { chromium, expect } from "@playwright/test";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { writeFile } from "node:fs/promises";
import { GALLERY } from "../../site/canvas/js/gallery.js";

const block = (page,id) => page.locator('#page [data-id="'+id+'"]');
const click = (page,name) => page.getByRole("button",{name,exact:true}).click();
const question = "What does one extra euro on the fare earn?";
const handoff = "For the next editor: how much profit would we lose to the €35 port surcharge over a year? Add a live comparison that follows the timetable. Keep my current inputs, answer here and resolve this note.";

export async function journey(invoke,uiPort,directory) {
  if (!uiPort) throw Error("Run native.ps1 -Journey with a fresh isolated profile.");
  const host = await chromium.connectOverCDP("http://127.0.0.1:"+uiPort,{timeout:8000});
  try {
    const page = host.contexts().flatMap(c=>c.pages()).find(p=>p.url().startsWith("http://127.0.0.1:4178/canvas/"));
    expect(page).toBeTruthy();
    page.setDefaultTimeout(7500);
    const shot = name=>page.screenshot({path:join(directory,name+".png"),animations:"disabled",timeout:6000});
    const read = ()=>invoke("canvas_context");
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
