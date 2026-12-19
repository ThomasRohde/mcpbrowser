// The standard Ternlet binary, a disposable browser profile and the exact
// Pages URL. Only assets are intercepted. No native test origins or mock IPC.
import {expect} from "@playwright/test";
import {fileURLToPath} from "node:url";
import {readFile,writeFile} from "node:fs/promises";
import {join} from "node:path";
import {createHash} from "node:crypto";
import {observatory,editObservatory} from "./observatory.mjs";

const published="https://thomasrohde.github.io/ternlet/canvas/";
const builtin="https://canvas.ternlet.invalid/";
const ready={waitForReady:true,waitForTool:"canvas_context",timeoutMs:12000};
export async function journey(phase,{run,host,invoke,pages,shot,settled,click,block,workspace,switchTab,visit}) {
  const web=()=>pages().find(p=>p.url().startsWith(published));
  const destination=()=>pages().find(p=>p.url().startsWith(builtin));
  const context=()=>invoke("canvas_context");
  const info=()=>invoke("browser_get_page_info",ready);
  const checkEnvironment=async (editor,fields={})=>{
    const shared={editor,host:"ternlet",handoffAvailable:editor==="published",
      nativeConnections:editor!=="published",installationAvailable:editor==="built_in"};
    expect((await info()).canvas).toMatchObject(shared);
    expect((await invoke("ternlet_describe")).canvas.environment).toMatchObject(shared);
    expect((await invoke("ternlet_describe",{topic:"canvas"})).environment).toMatchObject(shared);
    let state,previous;
    await expect.poll(async()=>{
      state=await context();
      if (state.environment?.permission==="unknown" && state.environment.connection!==previous) {
        previous=state.environment.connection;
        console.log("Awaiting native source status",previous);
        expect(previous).not.toBe("unavailable");
      }
      return state.environment;
    },{timeout:8000}).toMatchObject({...shared,...fields});
    for (const topic of ["start","connections"]) {
      expect((await invoke("canvas_guide",{topic})).environment).toMatchObject({...shared,...fields});
    }
    return state;
  };
  const served=new Set();
  const legacy=join(run.directory,"v116.sha256");
  const fingerprint=async()=>createHash("sha256").update(JSON.stringify((await invoke("canvas_export",{format:"json"})).canvas)).digest("hex");
  const serve=async route=>{
    const url=new URL(route.request().url());
    const rel=url.pathname.slice(new URL(published).pathname.length)||"index.html";
    if(!/^[a-zA-Z0-9._/-]+$/.test(rel) || rel.includes("..")) return route.abort();
    const path=phase==="handoffLegacySave"?join(run.directory,"previous/site/canvas",rel)
      :fileURLToPath(new URL("../../site/canvas/"+rel,import.meta.url));
    served.add(rel);
    return route.fulfill({path,headers:{"Cache-Control":"no-store"}});
  };
  for(const ctx of host.contexts()) await ctx.route(published+"**",serve);
  if(phase==="handoffLegacyResume") {
    await visit("ternlet://canvas");
    await expect.poll(()=>!!destination(),{timeout:10000}).toBe(true);
    const home=destination();
    await expect(home.locator("#home")).toBeVisible({timeout:15000});
    await click(home,"Your canvases");
    await expect(home.getByRole("dialog")).toContainText("separate web library");
    await click(home,"Open web library");
    await expect.poll(()=>!!web(),{timeout:10000}).toBe(true);
    await expect(web().getByRole("dialog")).toContainText("web canvases",{timeout:15000});
    await shot(web(),"saved-library");
    await click(web(),"Open "+observatory.title);
    const stored=await checkEnvironment("published",{recommendedAction:"open_in_ternlet_canvas"});
    expect(stored.openNotes).toBe(1);
    const before=await readFile(legacy,"utf8");
    expect(await fingerprint()).toBe(before);
    const originalTab=(await workspace()).find(t=>t.active).id;
    await web().locator("#connectionNotice").getByRole("button",{name:"Open in Ternlet Canvas"}).click();
    const find=()=>pages().find(t=>t!==home && t.url().startsWith(builtin+"#doc="));
    await expect.poll(()=>!!find(),{timeout:10000}).toBe(true);
    const q=find();
    await expect(q.getByRole("dialog")).toContainText("Choose what it can use",{timeout:12000});
    const built=await checkEnvironment("built_in",{permission:"required"});
    expect(built.id).not.toBe(stored.id);
    expect(await fingerprint()).toBe(before);
    await click(q,"Connect");
    await expect(block(q,"stars")).toContainText("Coast archive");
    await expect(block(q,"pages")).toContainText("Harbor Books");
    await expect(block(q,"total")).toContainText("7");
    await settled(q,"upgraded");
    await switchTab(originalTab);
    expect(await fingerprint()).toBe(before);
    expect((await invoke("canvas_files")).snapshots.map(s=>s.name)).toEqual(["Saturday"]);
    console.log("The v1.16.0 web library survived the upgrade. Fingerprints match before restart, in the original and the new native document. Real data connected.");
    return;
  }
  await visit(published);
  await expect.poll(()=>!!web(),{timeout:10000}).toBe(true);
  await expect(web().locator("#home")).toBeVisible({timeout:15000});
  expect(served.has("js/app.js")).toBe(true);
  await info();
  console.log("The public editor is running on its normal URL with assets served from the checkout.");
  const source=(await workspace()).find(t=>t.active).id;
  if (!["handoffBefore","handoffOld","handoffLegacySave"].includes(phase))
    await checkEnvironment("published",{recommendedAction:"open_in_ternlet_canvas"});
  if (phase==="handoffPrivate") {
    const regular=pages();
    console.log("Ready for Ctrl+Shift+N in the disposable Ternlet window.");
    await expect.poll(async()=>(await invoke("browser_get_page_info")).inPrivateActive,{timeout:150000}).toBe(true);
    await expect.poll(()=>pages().some(p=>!regular.includes(p)),{timeout:10000}).toBe(true);
    const tab=pages().find(p=>!regular.includes(p));
    await tab.route(published+"**",serve);
    await tab.goto(published+"#example=my-ternlet&mode=edit",{waitUntil:"domcontentloaded"});
    await expect(tab.locator("#connectionNotice")).toContainText("regular Ternlet tab",{timeout:12000});
    await click(tab,"Connections");
    const dialog=tab.getByRole("dialog");
    await expect(dialog).toContainText("private tab");
    await expect(dialog.getByRole("button",{name:"Save Canvas JSON"})).toBeVisible();
    await expect(tab.getByRole("button",{name:/^Connect$|Open in Ternlet Canvas/})).toHaveCount(0);
    expect(await invoke("browser_get_page_info")).toMatchObject({inPrivateActive:true,canvas:null,url:"",activeTab:null});
    await shot(tab,"private");
    console.log("The disposable InPrivate tab withheld handoff and connections, offered manual export and stayed hidden from MCP.");
    return;
  }
  if(phase==="handoffHome") {
    await click(web(),"Open in Ternlet Canvas");
    await expect.poll(()=>!!destination(),{timeout:8000}).toBe(true);
    const q=destination();
    await expect(q.locator("#home")).toBeVisible();
    await expect.poll(async()=>(await info()).canvas?.editor).toBe("built_in");
    await checkEnvironment("built_in",{recommendedAction:"author_here",permission:"not_requested"});
    expect((await invoke("canvas_files")).canvases).toHaveLength(0);
    const made=await invoke("canvas_create",{example:"my-ternlet"});
    expect(made.revision,made.error).toBeTruthy();
    await expect(q.locator("#connectionNotice")).toBeVisible();
    await checkEnvironment("built_in",{permission:"required"});
    await click(q,"Review access");
    await click(q,"Connect");
    await expect(block(q,"saved")).toContainText("Coast archive");
    await checkEnvironment("built_in",{permission:"granted",actionsAllowed:false});
    console.log("The empty web home opens a fresh built-in library. Direct connected authoring and discovery passed.");
    return;
  }
  const fresh=await invoke("canvas_create",{json:observatory});
  expect(fresh.revision,fresh.error).toBeTruthy();
  const result=await invoke("canvas_edit",{mode:"apply",revision:fresh.revision,operations:editObservatory});
  expect(result,result.error).toMatchObject({changed:true,formulaErrorCount:0});
  const p=web();
  console.log("CSS viewport and Windows display scale",await p.evaluate(()=>[innerWidth,innerHeight,devicePixelRatio]));
  await expect(block(p,"total")).toContainText("7");
  await expect(p.locator("#connectionNotice")).toBeVisible();
  if(phase==="handoffPreview") {
    await expect(p.locator("#connectionNotice .open-ternlet")).toBeVisible();
    console.log("Thomas’s Observatory is ready. Click Open in Ternlet Canvas, review access and choose Connect. Close this test window when done.");
    if(run.preview) await p.waitForTimeout(run.preview*1000);
    else await new Promise(resolve=>host.once("disconnected",resolve));
    return;
  }
  if(phase==="handoffLegacySave") {
    expect((await invoke("canvas_snapshot",{revision:result.revision,action:"save",name:"Saturday"})).ok).toBe(true);
    await writeFile(legacy,await fingerprint());
    await settled(p,"original-v116");
    await click(p,"Connections");
    await expect(p.getByRole("dialog")).toContainText("Import the JSON");
    await shot(p,"original-review-v116");
    await visit(run.local+"/visit");
    await expect.poll(()=>!!web()).toBe(false);
    console.log("Saved the dashboard and snapshot in v1.16.0. Only its document fingerprint is recorded outside the editor.");
    return;
  }
  if(phase==="handoffBefore"){
    await settled(p,"before");
    await click(p,"Connections");
    await expect(p.getByRole("dialog")).toContainText("Import the JSON");
    await shot(p,"before-dialog");
    console.log("Recorded the original disconnect and permissions dialog.");
    return;
  }
  const open=p.locator("#connectionNotice").getByRole("button",{name:"Open in Ternlet Canvas",exact:true});
  if(["handoffRejected","handoffSpoof","handoffStorage","handoffSource","handoffLost","handoffInterrupted","handoffExpiry"].includes(phase))
    return (await import("./handoff-failures.mjs")).faults(phase,{p,open,source,invoke,workspace,pages,shot,click,context});
  if(phase==="handoffOld") {
    const state=await context();
    expect(state.environment).toMatchObject({editor:"published",host:"ternlet",nativeConnections:false,
      installationAvailable:false,handoffAvailable:false,recommendedAction:"update_or_import",capability:"unsupported"});
    await expect(open).toHaveCount(0);
    await click(p,"Connections");
    const d=p.getByRole("dialog");
    await expect(d).toContainText("Update Ternlet");
    await expect(d.getByRole("button",{name:"Save Canvas JSON"})).toBeVisible();
    await expect(d.getByRole("button",{name:/^Connect$|Open in Ternlet Canvas/})).toHaveCount(0);
    expect(destination()).toBeUndefined();
    await shot(p,"previous-version");
    console.log("The previous Windows release showed update and JSON guidance, with native commands unavailable.");
    return;
  }
  if(phase==="handoffLooks") {
    const narrow=async page=>{
      await page.setViewportSize({width:360,height:580});
      expect(await page.evaluate(()=>innerWidth)).toBe(360);
    };
    const inside=async node=>{
      await expect(node).toBeInViewport({ratio:0.98});
      expect(await node.evaluate(n=>{
        const {x,y,width,height}=n.getBoundingClientRect();
        return [0.12,0.5,0.9].every(f=>n.contains(document.elementFromPoint(x+width*f,y+height/2)));
      })).toBe(true);
    };
    const close=page=>page.getByRole("dialog").getByRole("button",{name:"Close",exact:true}).click();
    await settled(p,"desktop-light");
    await click(p,"More commands");
    await click(p,"Toggle dark interface");
    await expect(p.locator("html")).toHaveAttribute("data-appearance","dark");
    await settled(p,"desktop-dark");
    await narrow(p);
    await shot(p,"narrow-dark");
    await inside(open);
    await click(p,"Connections");
    const d=p.locator("dialog.access-review");
    await shot(p,"narrow-dialog");
    await inside(d.getByRole("button",{name:"Open in Ternlet Canvas"}));
    await close(p);
    await click(p,"Presentation (Ctrl+Enter)");
    await shot(p,"narrow-present");
    await inside(open);
    expect(await p.evaluate(()=>document.querySelector("#present").getBoundingClientRect().top>=
      document.querySelector("#connectionNotice").getBoundingClientRect().bottom)).toBe(true);
    await open.click();
    await shot(p,"narrow-progress").catch(()=>{});
    await expect.poll(()=>!!destination(),{timeout:8000}).toBe(true);
    const q=destination();
    await expect(q.getByRole("dialog")).toContainText("Choose what it can use",{timeout:12000});
    await expect(q.locator("html")).toHaveAttribute("data-appearance","dark");
    await shot(q,"desktop-dark-review");
    await narrow(q);
    await shot(q,"narrow-review");
    const connect=q.getByRole("button",{name:"Connect",exact:true});
    await inside(connect);
    await q.getByText("Exact definitions",{exact:true}).click();
    await inside(connect);
    await q.getByText("Exact definitions",{exact:true}).click();
    await q.getByLabel("Allow these actions").scrollIntoViewIfNeeded();
    await shot(q,"narrow-actions");
    await inside(connect);
    await connect.click();
    await expect(block(q,"stars")).toContainText("Coast archive");
    await settled(q,"narrow-connected");
    await click(q,"More commands");
    await click(q,"Toggle dark interface");
    await click(q,"Connections");
    await shot(q,"narrow-granted");
    await inside(q.getByRole("button",{name:"Save access",exact:true}));
    console.log("Full-size and narrow web, Present, native review and connected states in dark and light interfaces passed.");
    return;
  }
  if(phase==="handoffSaved") {
    const snapshot=await invoke("canvas_snapshot",{revision:result.revision,action:"save",name:"Saturday"});
    expect(snapshot.ok,snapshot.error).toBe(true);
    const original=await invoke("canvas_export",{format:"json"});
    const history=await invoke("canvas_history");
    const first=p.url();
    await p.reload();
    await expect(open).toBeVisible({timeout:15000});
    expect(p.url()).toBe(first);
    const saved=await checkEnvironment("published",{recommendedAction:"open_in_ternlet_canvas"});
    expect(saved).toMatchObject({id:fresh.id,mode:"present",openNotes:1});
    await shot(p,"saved-web");
    await open.dblclick({timeout:6000});
    await expect.poll(()=>!!destination(),{timeout:10000}).toBe(true);
    const q=destination();
    await expect(q.getByRole("dialog")).toContainText("Choose what it can use",{timeout:12000});
    const built=await checkEnvironment("built_in",{permission:"required"});
    expect(built.id).not.toBe(fresh.id);
    expect(built).toMatchObject({mode:"edit",openNotes:1,formulaErrorCount:0});
    expect((await invoke("canvas_export",{format:"json"})).canvas).toEqual(original.canvas);
    expect((await invoke("canvas_files")).snapshots).toHaveLength(0);
    await click(q,"Not now");
    const update=await invoke("canvas_edit",{revision:built.revision,mode:"apply",
      operations:[{action:"update",id:"heading",props:{text:"Native changes"}}]});
    expect(update.ok,update.error).toBe(true);
    await switchTab(source);
    await expect(p.locator("#connectionNotice")).toContainText("web original");
    expect((await invoke("canvas_files")).snapshots.map(s=>s.name)).toEqual(["Saturday"]);
    expect((await invoke("canvas_history")).changes).toEqual(history.changes);
    expect((await invoke("canvas_export",{format:"json"})).canvas).toEqual(original.canvas);
    await click(p,"Edit web original");
    await open.click();
    const retry=()=>pages().find(t=>t!==q && t.url().startsWith(builtin));
    await expect.poll(()=>!!retry(),{timeout:10000}).toBe(true);
    await expect(retry().getByRole("dialog")).toContainText("Reopened your built-in copy",{timeout:12000});
    await expect(block(retry(),"heading")).toContainText("Native changes");
    expect((await context()).id).toBe(built.id);
    expect((await invoke("canvas_files")).canvases).toHaveLength(1);
    console.log("Reloaded saved web copy in Present. Double click and retry preserved the original, history, snapshots and latest native edits without duplicating.");
    return;
  }
  if(phase==="handoffB") {
    const tasks=async()=>(await invoke("ternlet_describe",{topic:"tasks"})).items;
    const completed=async tab=> {
      const task=async()=>(await tasks()).find(t=>!t.running && t.tabId===tab);
      await expect.poll(task,{timeout:210000,intervals:[500,1000,1500]}).toBeTruthy();
      const done=await task();
      console.log("Agent turn",done.status,done.calls,"tool calls on tab",tab);
      return done;
    };
    console.log("Ready for the Use live browser data starter on the web tab.");
    expect(await completed(source)).toMatchObject({status:"Completed",calls:5});
    const invitation=p.locator("dialog.transfer-offer");
    await expect(invitation).toBeVisible();
    expect(destination()).toBeUndefined();
    await checkEnvironment("published",{recommendedAction:"await_user"});
    await shot(p,"agent-offer");
    await invitation.getByRole("button",{name:"Open in Ternlet Canvas",exact:true}).click();
    await expect.poll(()=>!!destination(),{timeout:10000}).toBe(true);
    const q=destination();
    await expect(q.getByRole("dialog")).toContainText("Choose what it can use",{timeout:12000});
    const newTab=(await workspace()).find(t=>t.active).id;
    expect(newTab).not.toBe(source);
    const arrived=await checkEnvironment("built_in",{permission:"required"});
    expect(arrived.id).not.toBe(fresh.id);
    await click(q,"Connect");
    await expect(block(q,"jobs")).toContainText("Completed");
    await expect(block(q,"stars")).toContainText("Coast archive");
    await settled(q,"agent-live");
    await click(q,"Continue with agent");
    expect(await tasks()).toHaveLength(1);
    console.log("Ready to review and send the new draft in native chat.");
    expect(await completed(newTab)).toMatchObject({status:"Completed",calls:6});
    const proposed=await context();
    expect(proposed.id).toBe(arrived.id);
    expect(proposed.pending).toHaveLength(1);
    await click(q,"Review agent proposals");
    await click(q,"Preview proposal");
    await expect(block(q,"stars")).not.toContainText("Coast archive");
    await checkEnvironment("built_in",{connection:"disconnected_preview",permission:"not_applicable",actionsAllowed:false});
    await click(q,"Accept proposal");
    await expect(block(q,"heading")).toContainText("Live workspace");
    await expect(block(q,"stars")).toContainText("Coast archive");
    await expect(block(q,"jobs").locator(".cv-item-body")).toHaveCount(2);
    await settled(q,"agent-done");
    await switchTab(source);
    await expect(block(p,"heading")).toContainText("Saturday");
    await checkEnvironment("published",{recommendedAction:"continue_in_builtin_tab"});
    console.log("Real native chat, scripted provider, web discovery and invitation, fresh task targeting, native validation, disconnected preview and proposal accepted.");
    return;
  }
  if (phase==="handoffA") {
    const webState=await checkEnvironment("published",{capability:"through_handoff",permission:"unsupported",
      recommendedAction:"open_in_ternlet_canvas",connection:"disconnected_preview"});
    expect(webState.environment.actionsAllowed).toBe(false);
    await expect(block(p,"opened").locator(".cv-stat-value")).toHaveText("—");
    expect(result.connectionGuidance).toContain("canvas_request_handoff");
    const original=await invoke("canvas_export",{format:"json"});
    await expect(p.getByText(/^Agent ·/)).toHaveCount(0,{timeout:6500});
    await settled(p,"web");
    await click(p,"Connections");
    await shot(p,"web-dialog");
    await expect(p.getByRole("dialog")).toContainText("Requested");
    await p.getByRole("dialog").getByRole("button",{name:"Close",exact:true}).click();
    await expect(open).toBeVisible();
    await open.click();
    await shot(p,"opening").catch(()=>{});
    await expect.poll(()=>!!destination(),{timeout:8000}).toBe(true);
    const q=destination();
    await expect(q.getByRole("dialog")).toContainText("Choose what it can use",{timeout:12000});
    const built=await checkEnvironment("built_in",{permission:"required",actionsAllowed:false,actionsRequested:true,
      recommendedAction:"review_connections"});
    expect(built.id).not.toBe(fresh.id);
    expect(built.title).toEqual(fresh.title);
    const actual=await invoke("canvas_export",{format:"json"});
    expect(actual.canvas).toEqual(original.canvas);
    expect(built.openNotes).toBe(1);
    expect(built.recent).toHaveLength(0);
    expect(built.pending).toHaveLength(0);
    await expect(block(q,"total")).toContainText("7");
    await expect(block(q,"long")).toContainText("Reading");
    await expect(block(q,"long")).not.toContainText("Design");
    await expect(block(q,"stars")).not.toContainText("Coast archive");
    await expect(q.getByLabel("Allow these actions")).not.toBeChecked();
    await shot(q,"review");
    await click(q,"Connect");
    await expect(block(q,"stars")).toContainText("Coast archive");
    await expect(block(q,"stars").locator(".cv-item-body").first()).toBeDisabled();
    await expect(block(q,"opened").locator(".cv-stat-value")).not.toHaveText("—");
    await expect(block(q,"activity").locator(".cv-stat-value")).toHaveText("0");
    await checkEnvironment("built_in",{permission:"granted",connection:"connected",actionsAllowed:false});
    await expect(block(q,"pages")).toContainText("Harbor Books");
    await expect(block(q,"available").locator(".cv-stat-value")).not.toHaveText("0");
    await expect(block(q,"trend").locator("svg").first()).toBeVisible();
    await settled(q,"connected");
    await click(q,"Connections");
    await q.getByLabel("Allow these actions").check();
    await click(q,"Save access");
    await expect(block(q,"stars").locator(".cv-item-body").first()).toBeEnabled();
    await expect(block(q,"pages").locator(".cv-item-extra").first()).toBeEnabled();
    await checkEnvironment("built_in",{permission:"granted",actionsAllowed:true});
    await click(q,"Connections");
    await click(q,"Revoke access");
    await expect(block(q,"stars")).toContainText("Waiting for access");
    await expect(q.locator("#page")).not.toContainText("Coast archive");
    await checkEnvironment("built_in",{permission:"revoked",actionsAllowed:false});
    await switchTab(source);
    const previous=await checkEnvironment("published",{recommendedAction:"continue_in_builtin_tab"});
    expect(previous.id).toBe(fresh.id);
    expect(await invoke("canvas_edit",{mode:"apply",revision:previous.revision,
      operations:[{action:"update",id:"heading",props:{text:"Stale edit"}}]})).toMatchObject({ok:false,code:"handoff"});
    expect((await invoke("canvas_export",{format:"json"})).canvas).toEqual(original.canvas);
    console.log("Published → built-in, new identity, exact editable copy, no grants, read, action opt-in, revocation and intact web original passed.");
    return;
  }
  throw Error("Unknown handoff phase "+phase);
}
