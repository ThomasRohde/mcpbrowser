import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { chromium, expect } from "@playwright/test";
import { readFile,writeFile } from "node:fs/promises";
import { APPS } from "../../site/canvas/js/examples/apps.js";
import { join } from "node:path";
const run=JSON.parse((await readFile(process.argv[3]??new URL("output/living.json",import.meta.url),"utf8")).replace(/^\uFEFF/,""));
const client=new Client({name:"living-canvas-integration",version:"1"});
const transport=new StdioClientTransport({command:run.exe,args:["--mcp-stdio-bridge","127.0.0.1:"+run.port]});
async function invoke(name,args={}) {
  const result=await client.callTool({name,arguments:args});
  if (result.isError) throw Error(JSON.stringify(result.content).slice(0,500));
  const raw=result.structuredContent??result.content[0]?.text;
  if (typeof raw!=="string") return raw;
  try {return JSON.parse(raw);} catch {return raw;}
}

const origin="https://canvas.ternlet.invalid/";
const host=await chromium.connectOverCDP("http://127.0.0.1:"+run.uiPort,{timeout:10000});
const pages=()=>host.contexts().flatMap(c=>c.pages());
const shot=(p,name)=>p.screenshot({path:join(run.directory,name+".png"),animations:"disabled",timeout:6000});
async function settled(p,name) {
  await expect(p.locator("#toast")).toBeHidden({timeout:6500});
  await p.evaluate(async()=>document.fonts.ready.then(()=>true));
  await shot(p,name);
}
const click=(p,name)=>p.getByRole("button",{name,exact:true}).click({timeout:6000});
const block=(p,id)=>p.locator('#page [data-id="'+id+'"]');
const appPage=async slot=>{
  const found=()=>pages().find(p=>p.url()===origin+"#app="+slot);
  await expect.poll(()=>!!found(),{timeout:10000}).toBe(true);
  const p=found();
  await expect(p.locator("#page .cv-root")).toBeVisible({timeout:10000});
  return p;
};
async function author(example,extra=[]) {
  const app=APPS.find(a=>a.id===example);
  const fresh=await invoke("canvas_create",{title:app.title});
  const operations=[{action:"theme",value:app.theme},...app.blocks.map(b=>({...b,action:"add"})),...extra];
  const plan={revision:fresh.revision,operations,summary:"Build "+app.title};
  const validation=await invoke("canvas_edit",{mode:"validate",...plan});
  expect(validation,JSON.stringify(validation).slice(0,320)).toMatchObject({valid:true,errors:{}});
  const built=await invoke("canvas_edit",{mode:"apply",...plan});
  expect(built,built.error).toMatchObject({changed:true,formulaErrorCount:0});
  console.log("Validated and authored",example,operations.length,"public operations");
  return fresh.id;
}
async function connect(p,actions=true) {
  await expect(p.locator("#connectionNotice")).toBeVisible();
  await click(p,"Review access");
  if(actions) await p.getByLabel("Allow these actions").check({timeout:4000});
  await shot(p,"grant");
  await click(p,"Connect");
  await expect(p.locator("#actions .connected")).toBeVisible();
}
async function place(p,slot) {
  await click(p,"Install Canvas");
  await p.locator('.install-choices input[value="'+slot+'"]').check({timeout:5000});
  await shot(p,"choose-"+slot);
  await click(p,"Install here");
  if(slot==="newTab") await click(p,"Open new tab");
  return appPage(slot);
}
async function install() {
  await smoke();
  const p=pages().find(p=>p.url().startsWith(origin));
  const guide=await invoke("canvas_guide",{topic:"connections"});
  expect(JSON.stringify(guide)).toContain("favorites");
  const id=await author("my-ternlet",[{action:"update",id:"heading",props:{eyebrow:"Studio   /   Copenhagen"}}]);
  await expect(block(p,"work")).toContainText("Waiting for access");
  expect(await p.locator("#page").textContent()).not.toContain("Coast archive");
  await connect(p);
  await expect(block(p,"saved")).toContainText("Coast archive");
  await expect(block(p,"work").locator(".cv-item")).toHaveCount(2);
  await settled(p,"personal-live");
  await click(p,"Presentation (Ctrl+Enter)");
  await shot(p,"personal-present");
  await p.keyboard.press("Escape");
  const info=await invoke("canvas_inspect",{ids:["work","saved","glance"],include:["data","model","props"]});
  expect(JSON.stringify(info)).not.toContain("Coast archive");
  expect(info.items.find(x=>x.id==="saved")).toMatchObject({connection:"connected",data:{count:0}});
  const file=await invoke("canvas_export",{format:"json"});
  expect(JSON.stringify(file)).not.toContain("Coast archive");
  await writeFile(join(run.directory,"personal.json"),JSON.stringify(file,null,2));
  const installed=await place(p,"newTab");
  await expect(block(installed,"saved")).toContainText("Coast archive");
  expect((await invoke("browser_get_page_info")).canvas).toMatchObject({
    editor:"installed",nativeConnections:true,installationAvailable:false,handoffAvailable:false
  });
  await expect(installed.locator("#top")).toBeHidden();
  await shot(installed,"new-tab");
  await writeFile(join(run.directory,"installed.json"),JSON.stringify({id}));
  console.log("Agent authoring, explicit access, redaction, installation and opening a new tab passed");
}
async function restart() {
  const p=await appPage("newTab");
  await expect(block(p,"saved")).toContainText("Coast archive");
  await expect(block(p,"heading")).toContainText("Copenhagen");
  await shot(p,"after-restart");
  console.log("Installed start page and explicit grant survived a native restart");
}
async function conversation() {
  await invoke("browser_get_page_info",{waitForReady:true,waitForTool:"canvas_context",timeoutMs:10000});
  const p=pages().find(p=>p.url().startsWith(origin));
  console.log("Ready for the Build a personal start page conversation starter with the loopback provider.");
  const tasks=async()=>(await invoke("ternlet_describe",{topic:"tasks"})).items;
  await expect.poll(async()=>(await tasks()).some(t=>!t.running),{timeout:100000,intervals:[500,1000,1500]}).toBe(true);
  const task=(await tasks())[0];
  const state=await invoke("canvas_context");
  console.log("Local model turn",task.status,task.calls,"tool calls,",state.pending.length,"proposals");
  expect(task).toMatchObject({status:"Completed",calls:6});
  expect(state.pending).toHaveLength(1);
  await click(p,"Review agent proposals");
  await click(p,"Preview proposal");
  await expect(p.locator("#review")).toBeVisible();
  await expect(block(p,"saved")).toContainText("Preview · Live data is off");
  await expect(block(p,"saved")).not.toContainText("Coast archive");
  await shot(p,"proposal");
  if (run.preview>0) {
    console.log("Reviewing the proposal without live browser data");
    await p.waitForTimeout(run.preview*1000);
  }
  await click(p,"Accept proposal");
  await expect(block(p,"work")).toContainText("Waiting for access");
  await connect(p);
  await expect(block(p,"work").getByRole("searchbox")).toBeVisible();
  await expect(block(p,"work").locator(".cv-item-extra")).toHaveCount(2);
  const app=await place(p,"newTab");
  await expect(block(app,"saved")).toContainText("Coast archive");
  await expect(block(app,"heading")).toContainText("Copenhagen");
  await shot(app,"from-conversation");
  console.log("Native conversation, discovery, validation, proposal, explicit acceptance and installation passed.");
}
const switchTab=tabId=>invoke("browser_switch_tab",{tabId});
const visit=url=>invoke("browser_navigate",{url});
const tabByTitle=async title=>(await invoke("ternlet_describe",{topic:"workspace"})).items.find(t=>t.title.includes(title))?.id;
const workspace=async()=>(await invoke("ternlet_describe",{topic:"workspace"})).items;
async function mission() {
  await smoke();
  const p=pages().find(p=>p.url().startsWith(origin));
  const source=await tabByTitle("Harbor Books");
  await author("mission-control");
  await connect(p);
  const app=await place(p,"dashboard");
  const dashboard=(await workspace()).find(t=>t.active);
  const tasks=async()=>(await invoke("ternlet_describe",{topic:"tasks"})).items;
  expect(await tasks()).toHaveLength(0);
  await expect(block(app,"tasks")).toContainText("No tasks");
  await shot(app,"empty");
  await switchTab(source);
  console.log("Ready for a UI test prompt on the bookshop tab, using the loopback fixture model.");
  await expect.poll(async()=>(await tasks()).some(t=>t.running && t.tabId===source),{timeout:120000,intervals:[400,800,1000]}).toBe(true);
  await switchTab(dashboard.id);
  await expect(block(app,"tasks")).toContainText("Harbor Books");
  await expect(block(app,"current").locator(".cv-stat-value")).toHaveText("1");
  await expect(block(app,"steps").locator(".cv-stat-value")).toHaveText("1");
  await shot(app,"running");
  await expect(block(app,"tasks")).toContainText("Completed",{timeout:30000});
  await expect(block(app,"finished").locator(".cv-stat-value")).toHaveText("1");
  await shot(app,"completed");
  await block(app,"tasks").locator(".cv-item-body").click();
  await expect.poll(async()=>(await workspace()).find(t=>t.active).id).toBe(source);
  expect((await tasks())[0]).toMatchObject({tabId:source,running:false,status:"Completed",calls:1});
  console.log("Real Direct API agent task, one real hub tool call, progress, completion and return to working tab passed");
}
async function garden() {
  await smoke();
  const p=pages().find(p=>p.url().startsWith(origin));
  const first=await tabByTitle("Harbor Books");
  await author("tab-gardener",[{action:"add",id:"address",type:"button",props:{label:"Open a page",run:{action:"open"}}}]);
  await connect(p);
  const app=await place(p,"dashboard");
  const rows=block(app,"garden").locator(".cv-item");
  await expect(rows).toHaveCount(2);
  const dashboard=(await workspace()).find(t=>t.active);
  expect(dashboard.pinned).toBe(true);
  await block(app,"address").getByRole("searchbox").fill(run.local+"/books");
  await click(app,"Go");
  await expect.poll(async()=>(await workspace()).filter(t=>t.title==="Harbor Books").length).toBe(2);
  const other=(await workspace()).find(t=>t.active).id;
  expect(other).not.toBe(first);
  await switchTab(dashboard.id);
  await expect(rows).toHaveCount(3);
  await expect(block(app,"duplicatesCount").locator(".cv-stat-value")).toHaveText("2");
  await shot(app,"garden");
  if (run.preview>0) {
    console.log("Reviewing duplicate tabs in the native dashboard");
    await app.waitForTimeout(run.preview*1000);
  }
  await block(app,"subset").locator("select").selectOption("Duplicates");
  await expect(rows).toHaveCount(2);
  await rows.first().locator(".cv-item-extra").click();
  await expect.poll(async()=>(await workspace()).find(t=>t.id===first).pinned).toBe(true);
  await rows.last().locator(".cv-item-body").click();
  await expect.poll(async()=>(await workspace()).find(t=>t.active).id).toBe(other);
  await visit(run.local+"/visit");
  await expect.poll(()=>tabByTitle("Visit Harbor")).toBe(other);
  await switchTab(dashboard.id);
  await expect(block(app,"garden")).toContainText("No tabs in this view");
  await block(app,"subset").locator("select").selectOption("All tabs");
  await expect(rows).toHaveCount(3);
  await expect(block(app,"duplicatesCount").locator(".cv-stat-value")).toHaveText("0");
  const search=block(app,"garden").getByRole("searchbox");
  await search.fill("visit");
  await expect(rows).toHaveCount(1);
  await shot(app,"filtered");
  await rows.first().locator(".cv-item-body").click();
  await expect.poll(async()=>(await workspace()).find(t=>t.active).id).toBe(other);
  console.log("Pinned dashboard and live opening, filtering, navigation, duplicates, pin and activation passed. Close the active Visit Harbor Books test tab to verify closure.");
  await expect.poll(async()=>(await workspace()).some(t=>t.id===other),{timeout:100000,intervals:[500,1000,1500]}).toBe(false);
  await switchTab(dashboard.id);
  await expect(block(app,"shown").locator(".cv-stat-value")).toHaveText("2");
  await search.fill("");
  await expect(rows).toHaveCount(2);
  await expect(block(app,"garden")).not.toContainText("Visit Harbor");
  console.log("Tab closure propagated. Dashboard is active.");
}
async function dashboard() {
  const app=await appPage("dashboard");
  await expect(block(app,"garden")).toContainText("Harbor Books");
  expect((await workspace()).filter(t=>t.title==="Tab Gardener" && t.pinned)).toHaveLength(1);
  console.log("Pinned dashboard survived browser restart");
}
async function trust() {
  await smoke();
  const p=pages().find(p=>p.url().startsWith(origin));
  const original=await author("my-ternlet");
  const byId=async id=>(await invoke("canvas_inspect",{ids:[id],include:["data","model","geometry"]})).items[0];
  const saved=block(p,"saved");
  await expect(saved).toContainText("Waiting for access");
  await click(p,"Review access");
  await click(p,"Close");
  await expect(saved).not.toContainText("Coast archive");
  await connect(p,false);
  await expect(saved).toContainText("Coast archive");
  await expect(saved.locator(".cv-item-body").first()).toBeDisabled();
  await expect(block(p,"search").getByRole("searchbox")).toBeDisabled();
  await expect(invoke("browser_read_page")).rejects.toThrow(/CDP/);
  await expect(invoke("browser_capture_screenshot",{includeImage:false})).rejects.toThrow(/CDP/);
  const file=await invoke("canvas_export",{format:"json"});
  const html=await invoke("canvas_export",{format:"html"});
  expect(typeof html.html,html.error).toBe("string");
  expect(html.html).not.toContain("Coast archive");
  expect(html.html).not.toContain("chrome.webview");
  expect(JSON.stringify(await byId("saved"))).not.toContain("Coast archive");
  // Even an import claiming the same id and supplying fake grants gets a
  // new document and cannot use the original's connections.
  const copy=await invoke("canvas_create",{json:{...file,canvas:{...file.canvas,id:original,actions:true,grants:["tabs","favorites"]}}});
  expect(copy.id).toBeTruthy();
  expect(copy.id).not.toBe(original);
  await expect(saved).toContainText("Waiting for access");
  expect((await byId("work")).connection).toBe("unauthorized");
  await expect(saved).not.toContainText("Coast archive");
  await connect(p);
  await expect(saved.locator(".cv-item-body").first()).toBeEnabled();
  await click(p,"Connections");
  await click(p,"Revoke access");
  await expect(saved).toContainText("Waiting for access");
  expect((await invoke("canvas_context")).environment).toMatchObject({permission:"revoked",actionsAllowed:false});
  await expect(saved).not.toContainText("Coast archive");
  await invoke("canvas_open",{id:original});
  await expect(saved).toContainText("Coast archive");
  await expect(saved.locator(".cv-item-body").first()).toBeDisabled();
  const revision=(await invoke("canvas_context")).revision;
  const modified=await invoke("canvas_edit",{mode:"apply",revision,operations:[
    {action:"update",id:"agent",props:{run:{action:"surface",surface:"settings"}}}
  ]});
  expect(modified.changed,modified.error).toBe(true);
  await expect(saved).toContainText("Waiting for access");
  expect((await invoke("canvas_context")).environment).toMatchObject({permission:"changed",actionsAllowed:false});
  await expect(saved).not.toContainText("Coast archive");
  console.log("Default denial, read-only access, blocked CDP, private exports, import isolation, revocation and edited definition invalidation passed");
  // The same HTML and the same JSON on the public editor's loopback origin
  // run inside a real WebView2 with WebMCP, without the built-in capability.
  const web=(await workspace()).find(t=>t.domain==="127.0.0.1" && t.title!=="Harbor Books");
  expect(web).toBeTruthy();
  await switchTab(web.id);
  const info=await invoke("browser_get_page_info",{waitForReady:true,waitForTool:"canvas_context",timeoutMs:10000});
  expect(JSON.stringify(info)).toContain("http://127.0.0.1:4178/canvas/");
  const ordinary=pages().find(t=>t.url().startsWith("http://127.0.0.1:4178/canvas/"));
  const imported=await invoke("canvas_create",{json:file});
  expect(imported.id).toBeTruthy();
  expect(imported.id).not.toBe(original);
  expect((await byId("saved")).connection).toBe("disconnected");
  await expect(block(ordinary,"saved")).toContainText("Disconnected");
  await expect(ordinary.locator("#page")).not.toContainText("Coast archive");
  await expect(block(ordinary,"search").getByRole("searchbox")).toBeDisabled();
  await click(ordinary,"Learn more");
  await expect(ordinary.getByRole("dialog")).toContainText("Open Canvas → Import JSON");
  expect((await invoke("canvas_context")).environment).toMatchObject({
    editor:"published",nativeConnections:false,handoffAvailable:false,recommendedAction:"import_json_in_ternlet"
  });
  await expect(ordinary.getByRole("button",{name:/^(Connect|Save access)$/})).toHaveCount(0);
  console.log("Ordinary WebView2 accepted the portable document through WebMCP and remained disconnected in the same profile.");
}
async function update() {
  await smoke();
  const p=pages().find(p=>p.url().startsWith(origin));
  const id=await author("my-ternlet");
  const editorId=(await workspace()).find(t=>t.active).id;
  await connect(p);
  const app=await place(p,"newTab");
  const first=(await workspace()).find(t=>t.active).id;
  await expect(block(app,"saved")).toContainText("Coast archive");
  await switchTab(editorId);
  const change=await invoke("canvas_edit",{mode:"apply",revision:(await invoke("canvas_context")).revision,
    operations:[{action:"update",id:"heading",props:{text:"Today at the studio"}}]});
  expect(change.changed,change.error).toBe(true);
  await switchTab(first);
  await expect(block(app,"heading")).toContainText("My Ternlet");
  await switchTab(editorId);
  await click(p,"Install Canvas");
  await expect(p.locator(".install-choices")).toContainText("Update My Ternlet");
  await click(p,"Install here");
  await click(p,"Done");
  await switchTab(first);
  await expect(block(app,"heading")).toContainText("Today at the studio",{timeout:8500});
  await click(app,"App options");
  await click(app,"Edit original");
  await expect.poll(async()=>(await workspace()).find(t=>t.active).id).not.toBe(first);
  await invoke("browser_get_page_info",{waitForReady:true,waitForTool:"canvas_context",timeoutMs:10000});
  expect((await invoke("canvas_context")).id).toBe(id);
  await switchTab(first);
  await click(app,"App options");
  await click(app,"Manage apps");
  const manager=()=>pages().find(page=>page.url()===origin && page!==p);
  await expect.poll(()=>!!manager()).toBe(true);
  const m=manager();
  await expect(m.getByRole("dialog")).toContainText("My Ternlet");
  const managerId=(await workspace()).find(t=>t.active).id;
  await shot(m,"management");
  await click(m,"Revoke My Ternlet");
  await expect(m.getByRole("dialog")).not.toContainText("Connected documents");
  await switchTab(first);
  await expect.poll(async()=>(await workspace()).find(t=>t.active).id).toBe(first);
  await expect.poll(()=>app.evaluate(()=>document.visibilityState)).toBe("visible");
  await expect(block(app,"saved")).toContainText("Waiting for access");
  await expect(block(app,"saved")).not.toContainText("Coast archive");
  await switchTab(managerId);
  await click(m,"Remove New tab");
  await click(m,"Remove app");
  await expect(m.getByRole("dialog")).toContainText("Standard search page");
  await expect.poll(()=>pages().filter(p=>p.url()===origin+"#app=newTab").length).toBe(0);
  console.log("Pinned copy isolation, update, re-edit, management, cross-view revocation and standard new-tab recovery passed");
}
async function designer() {
  await smoke();
  const p=pages().find(p=>p.url().startsWith(origin));
  const prefs=async()=>(await invoke("ternlet_describe",{topic:"settings"})).current;
  const initial=await prefs();
  await author("browser-designer",[{action:"update",id:"heading",props:{eyebrow:"My workspace"}}]);
  await connect(p);
  await click(p,"Presentation (Ctrl+Enter)");
  await settled(p,"designer");
  await p.getByText("Sage",{exact:true}).click();
  await p.getByLabel("Dark appearance",{exact:true}).check();
  await p.getByLabel("Search engine",{exact:true}).selectOption("duckDuckGo");
  await click(p,"Preview changes");
  await expect(p.getByRole("dialog")).toContainText("Sage");
  await expect(p.getByRole("dialog")).toContainText("Search with DuckDuckGo");
  await expect(p.locator(".preference-sample")).toBeVisible();
  await shot(p,"preview");
  expect(await prefs()).toEqual(initial);
  await click(p,"Cancel");
  expect(await prefs()).toEqual(initial);
  await click(p,"Preview changes");
  await click(p,"Apply to Ternlet");
  await expect.poll(prefs).toMatchObject({themePreset:"sage",darkMode:true,searchEngine:"duckDuckGo"});
  await expect(p.getByLabel("Dark appearance",{exact:true})).toBeChecked();
  await settled(p,"dark-applied");
  if (run.preview>0) {
    console.log("Reviewing dark Sage in the native window");
    await p.waitForTimeout(run.preview*1000);
  }
  await click(p,"Restore previous settings");
  await click(p,"Restore now");
  await expect.poll(prefs).toEqual(initial);
  await expect(p.getByLabel("Dark appearance",{exact:true})).not.toBeChecked();
  console.log("Human preview, cancel, apply to native settings and exact restore passed");
}
async function site() {
  await smoke();
  const p=pages().find(p=>p.url().startsWith(origin));
  const editor=(await workspace()).find(t=>t.active).id;
  const source=await tabByTitle("Harbor Books");
  expect(source).toBeTruthy();
  await author("site-companion");
  await connect(p);
  const panel=await place(p,"sidebar");
  const read=async(shelf,title)=>{
    await panel.getByLabel("Browse a shelf").selectOption(shelf,{timeout:5000});
    await click(panel,"Read");
    const dialog=panel.getByRole("dialog");
    await expect(dialog).toContainText(shelf);
    await expect(dialog).toContainText(run.local);
    await click(panel,"Read results");
    await expect(panel.locator(".cv-item").first()).toContainText(title,{timeout:7500});
  };
  await switchTab(source);
  const info=await invoke("browser_get_page_info",{waitForReady:true,waitForTool:"browse_shelf",timeoutMs:10000});
  expect(JSON.stringify(info)).toContain("save_book");
  const books=pages().find(p=>p.url()===run.local+"/books");
  await read("Architecture","Courtyard Houses");
  console.log("Website read passed, sidebar geometry",await panel.locator("#stage").boundingBox());
  await shot(panel,"sidebar");
  await shot(books,"bookshop");
  await read("Nature","Field Notes");
  const save=panel.locator(".cv-item-extra").first();
  await save.click();
  await expect(panel.getByRole("dialog")).toContainText("nature-0");
  await shot(panel,"confirm-tool");
  await click(panel,"Cancel");
  await expect(books.locator("#saved")).toContainText("empty");
  await save.click();
  await click(panel,"Run once");
  await expect(books.locator("#saved")).toContainText("Field Notes");
  await expect(panel.locator("#page")).toContainText("Saved “Field Notes”");
  await shot(panel,"saved");
  await read("Nature","Field Notes");
  await books.getByText("Visit the shop").click();
  await expect(panel.locator("#page")).toContainText("changed or closed",{timeout:6500});
  await expect(panel.locator("#page")).not.toContainText("Field Notes");
  await shot(panel,"lost-site");
  await switchTab(editor);
  await expect.poll(async()=>(await invoke("canvas_context")).environment,{timeout:8000}).toMatchObject({
    permission:"granted",connection:"source_unavailable",recommendedAction:"retry_source"
  });
  await switchTab(source);
  await books.getByText("Back to the catalog").click();
  await read("Fiction","The Last Ferry");
  await shot(panel,"reconnected");
  await switchTab(editor);
  await expect.poll(async()=>(await invoke("canvas_context")).environment,{timeout:8000}).toMatchObject({
    permission:"granted",connection:"awaiting_read",recommendedAction:"choose_website"
  });
  console.log("Real website discovery, bound read, cancelled write, approved write, invalidation and reconnection passed");
}
async function smoke() {
  const info=await invoke("browser_get_page_info",{waitForReady:true,waitForTool:"canvas_context",timeoutMs:10000});
  const p=pages().find(p=>p.url().startsWith(origin));
  if(!p) throw Error("Missing built-in view: "+JSON.stringify(info).slice(0,500));
  await shot(p,"home");
  await expect(p.locator("#home")).toBeVisible();
  expect((await invoke("canvas_context")).mode).toBe("home");
  expect((await invoke("ternlet_describe")).canvas.surfaces).toContain("sidebar");
  const prefs=await invoke("ternlet_describe",{topic:"settings",preview:{themePreset:"sage"}});
  expect(prefs.preview.themePreset).toBe("sage");
  expect(prefs.current.themePreset).toBe("nordic");
  expect((await invoke("ternlet_describe",{topic:"workspace",limit:1})).nextOffset).toBe(1);
  await expect(invoke("browser_inspect_dom")).rejects.toThrow(/CDP/);
  console.log("Bundled editor, MCP discovery, read-only preference preview and CDP denial passed");
}
async function library() {
  await smoke();
  const p=pages().find(p=>p.url().startsWith(origin));
  await click(p,"Browser Designer");
  await click(p,"Canvases and files");
  await click(p,"Canvas home");
  await click(p,"Mission Control");
  await click(p,"Canvases and files");
  await shot(p,"library");
  await click(p,"Delete Mission Control");
  const confirm=p.getByRole("dialog",{name:"Confirm change"});
  await expect(confirm).toContainText("Mission Control");
  await confirm.getByRole("button",{name:"Delete canvas"}).click();
  await expect(p.locator("#home")).toBeVisible();
  await p.reload();
  await expect(p.locator("#home")).toBeVisible();
  await click(p,"Your canvases");
  await expect(p.getByRole("dialog")).not.toContainText("Mission Control");
  await expect(p.getByRole("dialog")).toContainText("Browser Designer");
  await click(p,"Close");
  await expect(p.getByRole("button",{name:"Mission Control",exact:true})).toBeVisible();
  await click(p,"Customize Home");
  await shot(p,"customize");
  await p.getByRole("checkbox",{name:"Mission Control"}).uncheck();
  await click(p,"Save changes");
  await p.reload();
  await expect(p.locator("#home")).toBeVisible();
  await expect(p.getByRole("button",{name:"Mission Control",exact:true})).toHaveCount(0);
  await expect(p.getByRole("button",{name:"Browser Designer",exact:true})).toBeVisible();
  await p.locator(".home-apps").scrollIntoViewIfNeeded();
  await shot(p,"hidden");
  await click(p,"Your canvases");
  await click(p,"Delete Browser Designer");
  await click(p,"Delete canvas");
  await expect(p.getByRole("dialog")).toHaveCount(0);
  await click(p,"Your canvases");
  await expect(p.getByRole("dialog")).toContainText("No canvases saved here yet");
  await click(p,"Close");
  await click(p,"Customize Home");
  await p.getByRole("checkbox",{name:"Mission Control"}).check();
  await click(p,"Save changes");
  await expect(p.getByRole("button",{name:"Mission Control",exact:true})).toBeVisible();
  console.log("Deleted saved copies in the editor and from Home, hid a template across reload and restored it.");
}
async function feedback() {
  await smoke();
  const p=pages().find(p=>p.url().startsWith(origin));
  await author("my-ternlet");
  expect((await invoke("canvas_context")).capabilities.canvas_capture.liveData).toBe(false);
  async function capture(name,args={}) {
    await expect(invoke("browser_capture_screenshot",{includeImage:false})).rejects.toThrow(/CDP/);
    const result=await client.callTool({name:"canvas_capture",arguments:args});
    const [summary,image]=result.content;
    expect(image,summary.text.slice(0,200)).toMatchObject({type:"image",mimeType:"image/png"});
    const bytes=Buffer.from(image.data,"base64");
    const meta=JSON.parse(summary.text);
    expect(meta.width).toBe(bytes.readUInt32BE(16));
    expect(meta.height).toBe(bytes.readUInt32BE(20));
    await writeFile(join(run.directory,name+".png"),bytes);
    return image.data;
  }
  const before=await capture("disconnected",{id:"saved"});
  await connect(p,false);
  await expect(block(p,"saved")).toContainText("Coast archive");
  expect(await capture("connected",{id:"saved"})===before).toBe(true);
  await capture("editor");
  await click(p,"Presentation (Ctrl+Enter)");
  await capture("present");
  console.log("Canvas PNG available over MCP in both modes. Connected favorites did not change the captured pixels.");
}
async function broken() {
  await smoke();
  await switchTab(await tabByTitle("Harbor Books"));
  await visit("ternlet://canvas#app=dashboard");
  const missing=()=>pages().find(p=>p.url()===origin+"#app=dashboard");
  await expect.poll(()=>!!missing(),{timeout:8000}).toBe(true);
  const p=missing();
  await expect(p.locator("#page")).toContainText("This Canvas app could not open.");
  await shot(p,"recovery");
  await click(p,"Standard search");
  await expect.poll(async()=>(await workspace()).find(t=>t.active)?.domain).toBe("newtab");
  console.log("A missing application offers a standard new tab without requiring the original.");
}
async function siteErrors(locked) {
  await smoke();
  const p=pages().find(p=>p.url().startsWith(origin));
  const source=await tabByTitle("Harbor Books");
  await author("site-companion");
  await connect(p);
  await expect.poll(async()=>(await invoke("canvas_context")).environment).toMatchObject({
    permission:"granted",connection:locked?"restricted":"awaiting_read",
    recommendedAction:locked?"review_site_permission":"choose_website"
  });
  const panel=await place(p,"sidebar");
  await switchTab(source);
  const books=pages().find(p=>p.url()===run.local+"/books");
  const catalogue=block(panel,"catalogue");
  const read=panel.getByRole("button",{name:"Read",exact:true});
  const ready=async()=>{
    const info=await invoke("browser_get_page_info",{waitForReady:true,waitForTool:"browse_shelf",timeoutMs:10000});
    expect(JSON.stringify(info)).toContain("save_book");
    await expect(catalogue.locator(".cv-site-picker select")).toBeVisible({timeout:8000});
  };
  await ready();
  if(locked) {
    await expect(read).toBeDisabled();
    await expect(catalogue).toContainText("Allow this site");
    expect(await books.locator("html").getAttribute("data-reads")).toBeNull();
    console.log("A document grant did not override the website permission.");
    return;
  }
  const load=async mode=>{
    const picker=panel.getByLabel("Website tab");
    const previous=await picker.inputValue();
    const url=run.local+"/books?test="+mode;
    await visit(url);
    await expect(books).toHaveURL(url);
    await ready();
    await expect(picker).not.toHaveValue(previous,{timeout:6500});
    if (!await panel.getByRole("dialog").count()) await expect(read).toBeEnabled();
    expect(await books.locator("html").getAttribute("data-reads")).toBeNull();
  };
  const request=async()=>{
    await read.click({timeout:5000});
    await click(panel,"Read results");
  };
  await read.click();
  await load("unsafe");
  await click(panel,"Read results");
  await expect(catalogue).toContainText(/changed|no longer|Choose a tab/);
  expect(await books.locator("html").getAttribute("data-reads")).toBeNull();
  await request();
  await expect(catalogue).toContainText("<b>Plain text</b>");
  await expect(catalogue.locator(".cv-item a,.cv-item b")).toHaveCount(0);
  await load("changed");
  await expect(catalogue).not.toContainText("Plain text");
  await request();
  await expect(catalogue).toContainText("Missing field");
  await load("slow");
  await request();
  await expect(books.locator("html")).toHaveAttribute("data-reads","1");
  await click(panel,"Cancel");
  await expect(catalogue).toContainText("cancelled");
  await request();
  await expect(books.locator("html")).toHaveAttribute("data-reads","2");
  await expect(catalogue).toContainText(/expired|timed out|cancelled/,{timeout:21000});
  await load("normal");
  await request();
  await expect(catalogue).toContainText("Courtyard Houses");
  await expect(books.locator("html")).toHaveAttribute("data-reads","1");
  console.log("Stale approval, untrusted text, schema changes, cancellation, timeout, repeat protection and recovery passed.");
}
try {
  await client.connect(transport);
  const phase=process.argv[2]||"smoke";
  if(phase==="smoke") await smoke();
  else if(phase==="feedback") await feedback();
  else if(phase==="library") await library();
  else if(phase==="install") await install();
  else if(phase==="conversation") await conversation();
  else if(phase==="restart") await restart();
  else if(phase==="site") await site();
  else if(phase==="broken") await broken();
  else if(phase==="siteErrors" || phase==="locked") await siteErrors(phase==="locked");
  else if(phase==="designer") await designer();
  else if(phase==="garden") await garden();
  else if(phase==="mission") await mission();
  else if(phase==="dashboard") await dashboard();
  else if(phase==="trust") await trust();
  else if(phase==="update") await update();
  else if(phase.startsWith("handoff")) await (await import("./handoff.mjs")).journey(phase,{run,host,invoke,pages,shot,settled,click,block,workspace,switchTab,visit});
  else throw Error("Unknown journey "+phase);
} catch(e) {
  for (const [i,p] of pages().entries()) {
    if (!p.url().startsWith(origin) && !p.url().startsWith("https://thomasrohde.github.io/ternlet/canvas/")) continue;
    await shot(p,"failure-"+i).catch(()=>{});
    console.log("View",p.url(),(await p.locator("#toast").textContent({timeout:1000}).catch(()=>"")));
  }
  throw e;
} finally {
  await client.close();
  await host.close();
}
