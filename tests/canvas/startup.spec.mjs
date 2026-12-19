import { test, expect } from "@playwright/test";
import { install, call, read, edit, text, click } from "./contract.mjs";

// Mirror the project prefix used on GitHub Pages without duplicating the site.
test.beforeEach(async ({ context }) => {
  await context.route("**/ternlet/**", route => route.continue({
    url: route.request().url().replace("/ternlet/", "/"),
  }));
});

const base = "/ternlet/canvas/";
async function home(page, url = base) {
  await page.goto(url);
  await expect(page.locator("#home")).toBeVisible();
  await expect(page).toHaveTitle("Ternlet Canvas");
  await expect(page.locator(".home-brand")).toHaveText("Ternlet Canvas");
  await expect(page.locator(".home-brand img")).toHaveJSProperty("complete",true);
  await expect(page.getByRole("link",{name:"Windows downloads"})).toHaveAttribute("href","https://github.com/ThomasRohde/ternlet/releases/latest");
  await expect(page).toHaveURL(/\/ternlet\/canvas\/$/);
  await expect(page.locator("#top")).toBeHidden();
}

test("the Pages root and the browser startup URL never reopen or overwrite recent work", async ({ page, context }) => {
  await install(context);
  await home(page,"/ternlet/");
  await expect(page.locator("#home .example")).toHaveCount(5);
  expect(await call(page,"files")).toMatchObject({open:null,canvases:[]});
  await click(page,"New canvas");
  await expect(page.locator("#welcome")).toBeVisible();
  const first = await edit(page,[{action:"title",value:"Private report"},text("draft","Saved privately")]);
  const saved = new URL(page.url());
  expect(saved.hash).toMatch(/^#doc=c_/);
  for (const url of [base, "/ternlet/"]) {
    await home(page,url);
    await page.reload();
    await expect(page.locator("#home")).toBeVisible();
    await expect(page.locator("body")).not.toContainText("Private report");
    await expect(page.locator("body")).not.toContainText("Saved privately");
    const listing = await call(page,"files");
    expect(listing.open).toBeNull();
    expect(listing.canvases.map(c=>c.title)).toEqual(["Private report"]);
  }
  await click(page,"Your canvases");
  await click(page,"Open Private report");
  await expect(page).toHaveURL(saved.href);
  expect((await read(page)).revision).toBe(first.revision);
  await expect(page.locator("#page")).toContainText("Saved privately");
  await click(page,"Canvases and files");
  await click(page,"Canvas home");
  await expect(page.locator("#home")).toBeVisible();
  await expect(page).toHaveURL(/\/ternlet\/canvas\/$/);
  await page.goto("/ternlet/index.html" + saved.hash);
  await expect(page).toHaveURL(saved.href);
  await expect(page.locator("body")).toHaveAttribute("data-mode","present");
  await expect(page.locator("#page")).toContainText("Saved privately");
});

test("the sample fare changes the real model when opened and leaves the original intact", async ({ page, context }) => {
  await install(context);
  await home(page);
  await page.keyboard.press("Escape");
  await expect(page.locator("#home")).toBeVisible();
  const slider = page.getByRole("slider",{name:/One-way fare/});
  await expect(page.locator("#demo-profit")).toHaveText("€122,110");
  await slider.press("ArrowRight");
  await expect(page.locator("#demo-profit")).toHaveText("€214,000");
  await expect(page.locator("#demo-riders")).toHaveText("152,325");
  expect((await call(page,"files")).canvases).toEqual([]);
  await click(page,"Open full model");
  await expect(page.locator("#page [data-id=profit]")).toContainText("€214,000");
  await expect(page.locator("body")).toHaveAttribute("data-mode","present");
  await page.keyboard.press("Escape");
  await expect(page.locator("#top")).toBeVisible();
  await page.goBack();
  await expect(page.locator("#home")).toBeVisible();
  await expect(page.locator("#demo-profit")).toHaveText("€122,110");
  expect((await call(page,"files")).canvases).toHaveLength(1);
  await page.goForward();
  await expect(page.locator("#page [data-id=profit]")).toContainText("€214,000");
});

test("home works at narrow widths and example copies open in Present", async ({ page }) => {
  await home(page);
  for (const width of [320,390,768,1024,1440]) {
    await page.setViewportSize({width,height:820});
    expect(await page.locator("#stage").evaluate(el=>el.scrollWidth-el.clientWidth)).toBe(0);
    await expect(page.getByRole("button",{name:"Your canvases"})).toBeVisible();
  }
  await page.setViewportSize({width:390,height:844});
  await click(page,"How it works");
  await expect(page.getByRole("dialog")).toContainText("Escape");
  await page.keyboard.press("Escape");
  await click(page,"Open example The borrowed road");
  await expect(page.locator("#present")).toContainText("1 / 4");
  await page.keyboard.press("Escape");
  await expect(page.locator("#top")).toBeVisible();
});

test("a draft stays private to its tab and only a committed write creates the document", async ({ page, context }) => {
  await install(context);
  const second=await context.newPage();
  await home(page);
  await home(second);
  const before=await read(page);
  expect(before).toMatchObject({mode:"home",count:0});
  expect((await read(second)).id).not.toBe(before.id);
  const ops=[text("first","New work")];
  expect((await edit(page,ops,"validate",before.revision)).valid).toBe(true);
  expect((await edit(page,[text("bad id","Invalid")])).ok).toBe(false);
  expect((await call(page,"files")).canvases).toEqual([]);
  expect((await edit(page,ops,"apply",before.revision)).changed).toBe(true);
  await expect(page.locator("#top")).toBeVisible();
  await expect(page.locator("#page")).toContainText("New work");
  expect(page.url()).toContain("#doc="+before.id);
  expect((await call(second,"files")).canvases).toHaveLength(1);
  await expect(second.locator("#home")).toBeVisible();
  expect((await read(second)).count).toBe(0);
  await page.reload();
  await expect(page.locator("#page")).toContainText("New work");
});

test("the first write rolls back the file and history together and can be retried", async ({ page, context }) => {
  await install(context);
  await home(page);
  const start = await read(page);
  await page.evaluate(()=>{
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function(...args) {
      const request = put.apply(this,args);
      if (this.name === "docs") {
        IDBObjectStore.prototype.put = put;
        this.transaction.abort();
      }
      return request;
    };
  });
  const ops = [text("draft","Retry me")];
  expect((await edit(page,ops,"apply",start.revision)).ok).toBe(false);
  await expect(page.locator("#home")).toBeVisible();
  expect(await call(page,"files")).toMatchObject({open:null,canvases:[]});
  expect(await read(page)).toMatchObject({revision:start.revision,count:0,recent:[]});
  expect((await edit(page,ops,"apply",start.revision)).changed).toBe(true);
  expect((await call(page,"files")).canvases).toHaveLength(1);
  expect((await read(page)).recent).toHaveLength(1);
});

test("home imports an editable copy and returns to a clean library picker", async ({ page }) => {
  await home(page);
  await click(page,"Your canvases");
  const dialog=page.getByRole("dialog");
  await expect(dialog).toContainText("No canvases saved here yet");
  await expect(dialog.getByRole("button",{name:"Delete canvas"})).toHaveCount(0);
  await click(page,"Close");
  const chooser=page.waitForEvent("filechooser");
  await click(page,"Import canvas JSON");
  await (await chooser).setFiles({
    name:"example.json", mimeType:"application/json",
    buffer:Buffer.from(JSON.stringify({title:"Travel notes",blocks:[{id:"entry",type:"text",props:{text:"Hello from Svendborg"}}]})),
  });
  await expect(page.locator("#page")).toContainText("Hello from Svendborg");
  await expect(page.locator("#title")).toHaveValue("Travel notes");
  await expect(page.locator("#top")).toBeVisible();
  await page.goBack();
  await expect(page.locator("#home")).toBeVisible();
  await click(page,"Your canvases");
  await expect(page.locator(".file-list button")).toHaveCount(1);
  await click(page,"Open Travel notes");
  await expect(page.locator("#page")).toContainText("Hello from Svendborg");
});

test("a proposal or snapshot can be the first write from the welcome page", async ({ page, context }) => {
  await install(context);
  await home(page);
  const proposed = await edit(page,[text("proposal","Ready for review")],"propose");
  expect(proposed.ok).toBe(true);
  await expect(page.locator("#pending")).toBeVisible();
  await page.reload();
  await expect(page.locator("#pending")).toBeVisible();
  await home(page);
  const fresh = await read(page);
  expect((await call(page,"snapshot",{action:"save",name:"Blank",revision:fresh.revision})).ok).toBe(true);
  await expect(page.locator("#top")).toBeVisible();
  await page.reload();
  await expect(page.locator("#welcome")).toBeVisible();
  expect(await call(page,"files")).toMatchObject({open:fresh.id,snapshots:[{name:"Blank"}]});
});

test("a blank editor link is restored on the canonical path", async ({ page }) => {
  await page.goto("/ternlet/");
  await click(page,"New canvas");
  await expect(page.locator("#welcome")).toBeVisible();
  await expect(page).toHaveURL(/\/ternlet\/canvas\/#doc=.+/);
  const saved = new URL(page.url());
  await page.goto("/ternlet/index.html" + saved.hash);
  await expect(page.locator("#save")).toHaveText("Saved locally");
  await expect(page).toHaveURL(saved.href);
});

test("example links enter Present, Escape edits, and Back skips the redirect", async ({ page }) => {
  await page.goto("/ternlet/canvas/");
  await expect(page.locator("#home")).toBeVisible();
  const previous = page.url();
  await page.goto("/ternlet/#example=ferry");
  await expect(page.locator("#page [data-id=profit]")).toContainText("€122,110");
  await expect(page.locator("body")).toHaveAttribute("data-mode", "present");
  await expect(page.locator("#top")).toBeHidden();
  await page.keyboard.press("Escape");
  await expect(page.locator("#top")).toBeVisible();
  await page.goBack();
  await expect(page).toHaveURL(previous);
  await expect(page.locator("#home")).toBeVisible();
});

test("old Playground bookmarks open only Canvas, preserving query and fragment", async ({ page }) => {
  await page.goto("/ternlet/playground/?mode=edit#example=ferry");
  await expect(page.locator("#page [data-id=profit]")).toContainText("€122,110");
  await expect(page.locator("#top")).toBeVisible();
  await expect(page).toHaveURL(/\/ternlet\/canvas\/\?mode=edit#doc=.+/);
});
