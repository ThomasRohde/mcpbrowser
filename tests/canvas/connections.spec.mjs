import { test, expect } from "@playwright/test";
import { APPS } from "../../site/canvas/js/examples/apps.js";
import { install, call, read, edit, click, open } from "./contract.mjs";

test("ordinary Canvas offers five disconnected designs and manual source authoring",async({page})=>{
  await page.goto("./");
  await expect(page.locator(".app-example")).toHaveCount(5);
  await click(page,"New canvas");
  await click(page,"Connections");
  await page.getByLabel("Source to add").selectOption("tasks");
  await click(page,"Add source");
  const table=page.locator('#page [data-id="table"]');
  await expect(table).toContainText("Agent activity");
  await expect(table).toContainText("Disconnected");
  await expect(page.locator("#connectionNotice")).toContainText("Requires Ternlet");
  await page.locator('#dock [data-action="inspect"]').click();
  await page.getByLabel("Details",{exact:true}).selectOption("");
  await click(page,"Apply changes");
  await page.locator('#actions [data-action="connections"]').click();
  await expect(page.getByRole("dialog")).toContainText("Providers, task progress");
  await expect(page.getByRole("dialog")).toContainText("Go to tab");
  await expect(page.getByRole("button",{name:/^(Connect|Save access)$/})).toHaveCount(0);
  await page.getByRole("dialog").getByRole("button",{name:"Close",exact:true}).click();
  await page.reload();
  await expect(table).toContainText("Disconnected");
});

test("a web page cannot opt into the bundled channel with a fragment or a WebView-like object",async({page})=>{
  await page.addInitScript(()=>{
    window.sent=[];
    window.chrome??={};
    window.chrome.webview={addEventListener(){},postMessage:msg=>window.sent.push(msg)};
  });
  await page.goto("./#app=sidebar&example=my-ternlet");
  await expect(page.locator("#page")).toContainText("My Ternlet");
  await expect(page.locator("#page .cv-omnibox input")).toBeDisabled();
  await expect(page.locator("#appOptions")).toHaveCount(0);
  await expect(page.locator("#connectionNotice")).toContainText("Disconnected");
  await expect(page.getByRole("button",{name:"Learn more",exact:true})).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator("#top")).toBeVisible();
  expect(await page.evaluate(()=>window.sent)).toEqual([]);
});

test("contract discovers, creates, validates, repairs and inspects a connected proposal",async({context,page})=>{
  await install(context);
  await open(page);
  const guide=await call(page,"guide",{topic:"connections"});
  expect(guide.preferenceValues.themePreset).toContain("sage");
  expect(guide.sources.tabs).toContain("duplicates");
  const files=await call(page,"files");
  for(const a of APPS) expect(files.examples.some(g=>g.id===a.id)).toBe(true);
  await call(page,"create",{example:"site-companion"});
  const data=await call(page,"inspect",{ids:["catalogue"],include:["data","props","geometry"]});
  expect(data.items[0]).toMatchObject({connection:"disconnected",data:{count:0},props:{live:{tool:"browse_shelf"}}});
  expect(data.items[0].bounds).toBeUndefined();
  const live=data.items[0].props.live;
  const change=control=>[{action:"update",id:"catalogue",props:{live:{...live,params:{shelf:{control}}}}}];
  const bad=await edit(page,change("missing"),"validate");
  expect(JSON.stringify(bad)).toContain("Missing input control");
  const repaired=change("shelf");
  repaired[0].props.live.empty="Pick another shelf.";
  expect((await edit(page,repaired,"validate")).valid).toBe(true);
  await edit(page,repaired,"propose");
  const current=await read(page);
  expect(current.pending).toHaveLength(1);
  expect(current.viewport.privateLayout).toBe(true);
  expect(await page.evaluate(()=>[...window.testTools.keys()].filter(k=>/grant|install|revoke|apply_preferences/.test(k)))).toEqual([]);
});

// Local renderer exercise only. Supply snapshots directly to the production
// projection to exercise extreme data without suggesting that Chrome is Ternlet.
async function layout(page,example) {
  await page.route("**/canvas/layout-test",r=>r.fulfill({contentType:"text/html",body:`<!doctype html>
    <link rel="stylesheet" href="page.css"><link rel="stylesheet" href="visuals.css"><link rel="stylesheet" href="living.css">
    <style>body{margin:0}button{border:0;background:none}</style><style id="custom"></style>
    <main id="page"></main>`}));
  await page.goto("layout-test");
  await page.evaluate(async example=>{
    const { Runtime }=await import("./js/runtime.js");
    const { liveOptions }=await import("./js/live-view.js");
    const { fromExport }=await import("./js/model.js");
    const { renderDoc }=await import("./js/render.js");
    const runtime=new Runtime(()=>{});
    const doc={...fromExport({version:2,canvas:example}),id:"c_sample"};
    const domains=["fieldwork.local","reference.local","notes.local"];
    const titles=["Island line · crossing costs","The archives of the North Atlantic research society · 2026 season","An exceptionally long title "+("coast".repeat(22))];
    const tabs=Array.from({length:12},(_,i)=>({id:i+1,title:titles[i%3],domain:domains[i%3],pinned:!i,active:i===1,
      duplicates:i%3===0?2:1,tools:1,status:i?"Open":"Pinned",copies:i%3===0?"2 copies":""}));
    const tasks=tabs.slice(0,7).map((t,i)=>({id:String(i),tabId:t.id,title:t.title,domain:t.domain,
      provider:i>1?"Copilot":"Codex",status:["Running","Needs approval","Failed"][i]??"Completed",running:i<2,calls:i,started:"10:0"+i}));
    const favorites=tabs.slice(0,4).map((t,i)=>({...t,folder:["Studio","Reference","Studio","This week"][i]}));
    const tools=[{tabId:1,epoch:"1",name:"browse_shelf",title:"Harbor Books",origin:"https://bookshop.local",
      domain:"bookshop.local",status:"Available",access:"Read",readOnly:true}];
    const preferences=[{themePreset:"sage",darkMode:true,showBookmarksBar:false,searchEngine:"duckDuckGo",restoreSession:true}];
    runtime.bind(doc);
    runtime.data={status:"connected",actions:true,tabs,tasks,favorites,tools,preferences,restore:null};
    runtime.results.set("catalogue",{target:tools[0],rows:[
      {id:"1",title:"The Last Ferry",author:"Pia Dahl",status:"Saved"},
      {id:"2",title:titles[1],author:"Research Institute for the North Atlantic",status:"New"}]});
    const container=document.querySelector("#page");
    const draw=()=>renderDoc(container,document.querySelector("#custom"),runtime.project(doc),{
      ...liveOptions(runtime),onChange:(id,{value})=>runtime.change(id,value)});
    runtime.repaint=draw;
    draw();
    document.body.style.backgroundColor=getComputedStyle(container).backgroundColor;
    await Promise.all([...document.images].map(img=>img.decode()));
    await document.fonts.ready;
  },example);
}

for(const [width,height,scale] of [[320,760,1],[390,844,1.5],[1366,768,1.25],[1920,1080,1]]) {
  test.describe("Snapshot layout at "+width,()=>{
    test.use({viewport:{width,height},deviceScaleFactor:scale});
    test("live layouts handle long names, groups, controls and scrolling",async({page},info)=>{
      const errors=[];
      page.on("pageerror",e=>errors.push(e.message));
      for(const example of APPS) {
        await layout(page,example);
        if (example.id==="mission-control")
          await expect(page.locator(".cv-chart svg .cv-viz-axis").first()).toBeVisible();
        const metrics=await page.evaluate(()=>({
          width:document.documentElement.scrollWidth,
          clipped:[...document.querySelectorAll(".cv-block,.cv-item,.cv-site-picker,.cv-action,.cv-grid")].filter(
            e=>e.clientWidth && e.scrollWidth>e.clientWidth+2).map(e=>e.dataset.id||e.className),
          errors:[...document.querySelectorAll(".cv-error")].map(e=>e.textContent),
        }));
        await page.screenshot({path:info.outputPath(example.id+".png"),fullPage:true,scale:"css"});
        expect.soft(metrics,example.id).toEqual({width,clipped:[],errors:[]});
        if(example.id==="tab-gardener") {
          await page.getByLabel("Show",{exact:true}).selectOption("Duplicates");
          await expect(page.locator(".cv-item")).toHaveCount(4);
          await page.getByRole("searchbox").fill("no matches");
          await expect(page.locator(".cv-results")).toContainText("No matches");
        }
        if(example.id==="browser-designer") {
          await page.locator("input[type=radio]:checked").focus();
          await page.keyboard.press("ArrowRight");
          await expect(page.locator("input[type=radio]:checked")).toHaveValue("lavender");
          await expect(page.locator("input[type=radio]:checked")).toBeFocused();
          await page.getByLabel("Dark appearance").uncheck();
          await expect(page.locator('[data-id="summary"]')).toContainText("Light");
        }
      }
      expect(errors).toEqual([]);
    });
  });
}
