import {test,expect} from "@playwright/test";
import {install,click,call,read,edit} from "./contract.mjs";

test.beforeEach(async({page,context})=>{
  await install(context);
  await page.goto("./");
  await expect(page.locator("#home")).toBeVisible();
});

const files=async page=>(await call(page,"files")).canvases;
const mission=page=>page.getByRole("button",{name:"Mission Control",exact:true});

test("delete the open copy with its history, snapshot and proposal, leave the Home template",async({page})=>{
  await click(page,"Mission Control");
  const {id}=await read(page);
  await edit(page,[{action:"update",id:"heading",props:{text:"One copy"}}]);
  const {revision}=await read(page);
  expect((await call(page,"snapshot",{action:"save",revision,name:"Before"})).ok).toBe(true);
  expect((await edit(page,[{action:"title",value:"Draft name"}],"propose")).proposal).toBeTruthy();
  await click(page,"Canvases and files");
  await click(page,"Delete Mission Control");
  await expect(page.getByRole("dialog",{name:"Confirm change"})).toContainText("Mission Control");
  await click(page,"Cancel");
  expect((await read(page)).id).toBe(id);
  await click(page,"Delete Mission Control");
  await click(page,"Delete canvas");
  await expect(page.locator("#home")).toBeVisible();
  await expect(mission(page)).toBeVisible();
  await page.reload();
  await expect(page.locator("#home")).toBeVisible();
  expect(await files(page)).toEqual([]);
  const counts=await page.evaluate(async id=>{
    const db=await new Promise((ok,no)=>{
      const req=indexedDB.open("webmcp-canvas");
      req.onsuccess=()=>ok(req.result);
      req.onerror=()=>no(req.error);
    });
    try {
      return await Promise.all(["changes","snapshots","proposals"].map(store=>new Promise((ok,no)=>{
        const req=db.transaction(store).objectStore(store).index("docId").count(id);
        req.onsuccess=()=>ok(req.result);
        req.onerror=()=>no(req.error);
      })));
    } finally {db.close();}
  },id);
  expect(counts).toEqual([0,0,0]);
});

test("delete a different canvas from the editor or Home without switching documents",async({page})=>{
  await click(page,"Mission Control");
  await call(page,"create",{example:"browser-designer"});
  const before=await read(page);
  await click(page,"Canvases and files");
  await click(page,"Delete Mission Control");
  await click(page,"Delete canvas");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect((await read(page)).revision).toBe(before.revision);
  expect((await files(page)).map(d=>d.title)).toEqual(["Browser Designer"]);
  await click(page,"Canvases and files");
  await click(page,"Canvas home");
  await click(page,"Your canvases");
  await click(page,"Delete Browser Designer");
  await click(page,"Delete canvas");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(await files(page)).toEqual([]);
  expect((await read(page)).mode).toBe("home");
});

test("a stale delete confirmation cannot discard a more recent edit in another tab",async({page,context})=>{
  await click(page,"Mission Control");
  const other=await context.newPage();
  await other.goto(page.url());
  await expect(other.locator("#page")).toContainText("Mission Control");
  await click(page,"Canvases and files");
  await click(page,"Delete Mission Control");
  expect((await edit(other,[{action:"title",value:"Changed elsewhere"}])).changed).toBe(true);
  await click(page,"Delete canvas");
  await expect(page.locator("#toast")).toContainText("Could not delete");
  expect((await files(page)).map(d=>d.title)).toEqual(["Changed elsewhere"]);
});

test("hide and restore Mission Control on narrow Home without changing the saved copy",async({page})=>{
  await page.setViewportSize({width:320,height:700});
  await click(page,"Mission Control");
  const {id}=await read(page);
  await click(page,"Canvases and files");
  await click(page,"Canvas home");
  const option=page.getByRole("checkbox",{name:"Mission Control"});
  await click(page,"Customize Home");
  await option.uncheck();
  await click(page,"Cancel");
  await expect(mission(page)).toBeVisible();
  await click(page,"Customize Home");
  await option.uncheck();
  await click(page,"Save changes");
  await page.reload();
  await expect(page.locator("#home")).toBeVisible();
  await expect(mission(page)).toHaveCount(0);
  await expect(page.locator(".app-example")).toHaveCount(4);
  expect((await files(page)).map(d=>d.id)).toEqual([id]);
  expect(await page.locator("#stage").evaluate(n=>n.scrollWidth-n.clientWidth)).toBeLessThan(2);
  await click(page,"Customize Home");
  await expect(option).not.toBeChecked();
  for(const item of await page.getByRole("checkbox").all()) await item.uncheck();
  await click(page,"Save changes");
  await expect(page.locator(".app-example")).toHaveCount(0);
  await click(page,"Customize Home");
  await option.check();
  await click(page,"Save changes");
  await expect(mission(page)).toBeVisible();
  await click(page,"Your canvases");
  await click(page,"Open Mission Control");
  expect((await read(page)).id).toBe(id);
});
