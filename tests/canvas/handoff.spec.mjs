// Chromium regressions for the normal website, plus controlled *web* bridge
// responses. Native journeys live in handoff.mjs and use stock Ternlet.
import {test,expect} from "@playwright/test";
import {fileURLToPath} from "node:url";
import {readFile} from "node:fs/promises";
import {install,read,call,click,edit,block} from "./contract.mjs";
import {observatory,editObservatory} from "./observatory.mjs";

const url="https://thomasrohde.github.io/ternlet/canvas/";
const label="Open in Ternlet Canvas";
const action=p=>p.getByRole("button",{name:label,exact:true});

async function website(page,{bridge,webmcp=true,link=""}={}) {
  await page.route(url+"**",async route=>{
    const rel=new URL(route.request().url()).pathname.slice(new URL(url).pathname.length)||"index.html";
    if(!/^[a-zA-Z0-9._/-]+$/.test(rel) || rel.includes("..")) return route.abort();
    await route.fulfill({path:fileURLToPath(new URL("../../site/canvas/"+rel,import.meta.url))});
  });
  if(webmcp) await install(page.context());
  if(bridge) await page.addInitScript(status=>{
    const listeners=new Set();
    window.__TERNLET_BRIDGE_INSTALLED__=true;
    window.sent=[];
    window.chrome??={};
    const reply=msg=>queueMicrotask(()=>listeners.forEach(listener=>listener({data:{type:"internalResponse",...msg}})));
    Object.defineProperty(window.chrome,"webview",{value:{
      addEventListener:(type,fn)=>{if(type==="message") listeners.add(fn);},
      postMessage:msg=>{
        window.sent.push(msg);
        const {op,requestId}=msg;
        if(op==="canvas.handoff.probe" && status!=="legacy")
          reply({requestId,ok:true,result:{protocol:1,status}});
        if(op==="canvas.handoff.send")
          reply({requestId,ok:false,error:"The receiving editor could not save this copy."});
      },
    }});
    window.open=target=>{
      window.target=target;
      reply({requestId:"canvas.gesture",ok:true,result:{ticket:"fixture-only"}});
    };
  },bridge);
  await page.goto(url+link);
  await expect(page.locator(link?"#page":"#home")).toBeVisible();
  if(webmcp) await page.waitForFunction(()=>window.testTools?.has("canvas_context"));
}
async function create(page) {
  const d=await call(page,"create",{json:observatory});
  expect(d.ok,d.error).toBe(true);
  await expect(block(page,"heading")).toContainText("Observatory");
  return d;
}

test("ordinary Chrome edits, saves, reopens and exports a real web canvas without a native invitation",async({page})=>{
  await website(page,{webmcp:false,link:"#example=my-ternlet&mode=edit"});
  await expect(action(page)).toHaveCount(0);
  await expect(page.getByRole("button",{name:"Install Canvas"})).toHaveCount(0);
  const title=page.getByLabel("Canvas title");
  await title.fill("A personal web start page");
  await title.press("Enter");
  await expect(page.locator("#save")).toHaveText("Saved locally");
  await expect(page).toHaveTitle(/A personal web start page/);
  await page.reload();
  await expect(page.locator("#connectionNotice")).toContainText("built-in Canvas");
  await click(page,"Learn more");
  const dialog=page.getByRole("dialog");
  await expect(dialog.getByRole("button",{name:"Connect",exact:true})).toHaveCount(0);
  await expect(dialog).toContainText("A personal web start page");
  const download=page.waitForEvent("download");
  await click(page,"Save Canvas JSON");
  const file=JSON.parse(await readFile(await (await download).path(),"utf8"));
  expect(file.canvas.title).toBe("A personal web start page");
  expect(file.canvas.blocks.some(b=>b.props.live)).toBe(true);
  expect(file.canvas).not.toHaveProperty("id");
});

for(const [bridge,host,capability,recommendedAction] of [
  [undefined,"webmcp","unsupported","import_json_in_ternlet"],
  ["legacy","ternlet","unsupported","update_or_import"],
  ["restricted","ternlet","restricted","use_regular_tab"],
  ["unrecognized","ternlet","unsupported","import_json_in_ternlet"],
]) test("registration alone cannot enable transfer in "+(bridge||"another WebMCP host"),async({page})=>{
  await website(page,{bridge});
  await create(page);
  const env=(await read(page)).environment;
  expect(env).toMatchObject({editor:"published",host,capability,recommendedAction,
    handoffAvailable:false,nativeConnections:false,installationAvailable:false,permission:"unsupported",
    actionsAllowed:false,connection:"disconnected_preview"});
  expect((await call(page,"guide",{topic:"connections"})).environment).toEqual(env);
  expect(await page.evaluate(()=>window.testTools.has("canvas_request_handoff"))).toBe(false);
  await click(page,"Connections");
  await expect(action(page)).toHaveCount(0);
  await expect(page.getByRole("dialog")).toContainText("Save Canvas JSON");
  if(bridge) expect(await page.evaluate(()=>window.sent.map(m=>m.op))).toEqual(["canvas.handoff.probe"]);
});

test("offer is revision-bound and user-only, covers drafts and review, declines without moving anything",async({page})=>{
  await website(page,{bridge:"available"});
  const d=await create(page);
  const invite=revision=>call(page,"request_handoff",{revision});
  const edits=await edit(page,editObservatory,"validate");
  expect(edits).toMatchObject({hasConnections:true,valid:true});
  expect(edits.connectionGuidance).toContain("canvas_request_handoff");
  const changed=await edit(page,editObservatory);
  expect(await invite(d.revision)).toMatchObject({ok:false,code:"stale"});
  const title=page.getByLabel("Canvas title");
  await title.fill("An unsaved draft");
  expect((await read(page)).environment.recommendedAction).toBe("finish_edits");
  expect((await invite(changed.revision)).ok).toBe(false);
  await title.press("Enter");
  await expect(page.locator("#save")).toHaveText("Saved locally");
  const proposal=await edit(page,[{action:"update",id:"heading",props:{text:"Consider this"}}],"propose");
  expect(proposal.proposal).toBeTruthy();
  expect((await read(page)).environment.recommendedAction).toBe("review_proposals");
  expect((await invite(proposal.revision)).ok).toBe(false);
  await action(page).click();
  await expect(page.getByRole("button",{name:"Preview proposal"})).toBeVisible();
  expect((await read(page)).pending).toHaveLength(1);
  await click(page,"Preview proposal");
  expect((await read(page)).environment.connection).toBe("disconnected_preview");
  expect((await invite(proposal.revision)).ok).toBe(false);
  await click(page,"Reject proposal");
  const now=await read(page);
  expect(now.title).toBe("An unsaved draft");
  expect(await invite(now.revision)).toMatchObject({ok:true,status:"awaiting_user"});
  expect(await invite(now.revision)).toMatchObject({ok:true,status:"awaiting_user"});
  await expect(page.getByRole("dialog")).toHaveCount(1);
  expect((await read(page)).environment.recommendedAction).toBe("await_user");
  expect((await edit(page,editObservatory)).code).toBe("handoff");
  await page.getByRole("dialog").getByRole("button",{name:label}).evaluate(b=>b.click());
  expect(await page.evaluate(()=>window.target)).toBeUndefined();
  await click(page,"Stay here");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect((await read(page)).environment.recommendedAction).toBe("open_in_ternlet_canvas");
  expect(await page.evaluate(()=>window.sent.map(m=>m.op))).toEqual(["canvas.handoff.probe"]);
});

test("a failed host commit retains all edits and offers a retry without putting content in the URL",async({page})=>{
  await website(page,{bridge:"available"});
  const d=await create(page);
  await edit(page,editObservatory);
  const before=await call(page,"export",{format:"json"});
  const here=page.url();
  await action(page).dblclick();
  const dialog=page.getByRole("dialog",{name:"Your web canvas is safe"});
  await expect(dialog).toContainText("could not save");
  const data=await page.evaluate(()=>({target:window.target,copies:window.sent.filter(m=>m.op==="canvas.handoff.send")}));
  expect(data.target).toBe("https://canvas.ternlet.invalid/#open-from-web");
  expect(data.copies).toHaveLength(1);
  expect(JSON.parse(data.copies[0].args.content)).toEqual(before.canvas);
  expect(page.url()).toBe(here);
  expect((await read(page)).id).toBe(d.id);
  await dialog.getByRole("button",{name:label}).click();
  await expect(dialog).toContainText("could not save");
  expect(await page.evaluate(()=>window.sent.filter(m=>m.op==="canvas.handoff.send").length)).toBe(2);
  expect((await call(page,"export",{format:"json"})).canvas).toEqual(before.canvas);
});

test("the invitation remains reachable with a long title and a retry preserves agent continuation",async({page})=>{
  await page.setViewportSize({width:320,height:480});
  await website(page,{bridge:"available"});
  await create(page);
  const title=page.getByLabel("Canvas title");
  await title.fill("Observatory ".repeat(16));
  await title.press("Enter");
  await expect(page.locator("#save")).toHaveText("Saved locally");
  const primary=page.getByRole("dialog").getByRole("button",{name:label});
  await click(page,"Connections");
  await expect(primary).toBeInViewport({ratio:1});
  await page.keyboard.press("Escape");
  expect((await call(page,"request_handoff",{revision:(await read(page)).revision})).ok).toBe(true);
  await expect(primary).toBeInViewport({ratio:1});
  await primary.click();
  await expect(page.getByRole("dialog")).toContainText("could not save");
  await primary.click();
  await expect(page.getByRole("dialog")).toContainText("could not save");
  expect(await page.evaluate(()=>window.sent.filter(m=>m.op==="canvas.handoff.send").map(m=>m.args.view.agent))).toEqual([true,true]);
});
