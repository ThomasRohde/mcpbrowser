import { test, expect } from "@playwright/test";
import { readFile, writeFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { buildBoard } from "./board.mjs";
import { install, call, read, edit, block, click, text, change, open } from "./contract.mjs";

const update = (id,props) => ({action:"update",id,props});
const inspect = async (page,id,include=[]) => (await call(page,"inspect",{ids:[id],include})).items[0];
async function build(page) {
  const result = await edit(page,buildBoard,"apply",undefined,"Compare the eight leases");
  expect(result,result.error).toMatchObject({ok:true,changed:true,formulaErrorCount:0,formulasValid:true});
  await page.evaluate(()=>document.fonts.ready);
  return result;
}

test.beforeEach(async({context,page})=>{
  await install(context);
  await open(page);
});

test("45 blocks, control units, aligned KPIs, contained pins, formats and a folded linked view",async({page},info)=>{
  await page.setViewportSize({width:1512,height:1100});
  const result = await build(page);
  expect(await read(page)).toMatchObject({count:45,formulaErrorCount:0});
  await expect(page.locator("#top .space")).toContainText("Agent · Compare");
  await expect(page.locator("#toast")).toBeHidden();
  await expect(block(page,"ceiling").locator(".cv-output")).toHaveText("6,500 €");
  const input = await block(page,"price").locator("input").boundingBox();
  const euro = await block(page,"price").locator(".cv-number-field span").boundingBox();
  expect(euro.x).toBeGreaterThanOrEqual(input.x+input.width);
  expect(euro.y).toBeGreaterThanOrEqual(input.y);
  expect(euro.y+euro.height).toBeLessThanOrEqual(input.y+input.height+1);
  const kpis = await page.locator(".cv-stat-value").evaluateAll(nodes=>nodes.map(n=>n.getBoundingClientRect().y));
  expect(kpis).toHaveLength(3);
  expect(Math.max(...kpis)-Math.min(...kpis)).toBeLessThan(1);
  expect(await inspect(page,"profit")).toMatchObject({value:30446.94,trend:"up"});
  const profit = block(page,"profit"), table = block(page,"sites"), view = block(page,"shortlist");
  await expect(profit).toContainText("€30,446.94");
  const pin = page.locator('#pins .pin[data-target="profit"]');
  async function checkPin() {
    await expect.poll(async()=>{
      const [tag,card] = await Promise.all([pin.boundingBox(),profit.boundingBox()]);
      return !!tag && tag.x >= card.x-1 && tag.x+tag.width <= card.x+card.width+1 &&
        tag.y >= card.y-1 && tag.y+tag.height <= card.y+card.height+1;
    }).toBe(true);
  }
  await checkPin();
  await expect(table.locator("tbody tr")).toHaveCount(8);
  const row = table.locator("tbody tr").first();
  for (const display of ["€5,800.00","62,000","62%","€31,752.00","€4,086.24","15.2"]) await expect(row).toContainText(display);
  await expect(view.locator("summary")).toContainText("7 rows");
  await expect(view.locator("tbody tr")).toHaveCount(0);
  await expect(table.locator(".cv-table-pan")).toBeHidden();
  expect(await table.locator(".cv-table-wrap").evaluate(n=>n.scrollWidth-n.clientWidth)).toBeLessThanOrEqual(1);
  await page.screenshot({path:info.outputPath("board.png"),animations:"disabled"});
  await click(page,"Zoom out");
  await checkPin();
  await pin.click();
  await expect(page.locator("[data-thread]")).toContainText("third shift");
  await click(page,"Close panel");
  await click(page,"Reset zoom");
  await view.locator("summary").click();
  await expect(view.locator("tbody tr")).toHaveCount(7);
  await expect(view.locator("tbody tr").first()).toContainText("€4,086.24");
  await edit(page,[update("region",{value:"Harbour"})]);
  await expect(view.locator("tbody tr")).toHaveCount(2);
  await edit(page,[update("sites",{collapsed:true})]);
  await expect(table.locator("tbody tr")).toHaveCount(0);
  await expect(table.locator("details")).not.toHaveAttribute("open","");
  await edit(page,[update("sites",{collapsed:false})]);
  await expect(table.locator("tbody tr")).toHaveCount(8);
  await edit(page,[update("weekdays",{value:true})]);
  expect((await inspect(page,"profit")).trend).toBe("down");
  await expect(profit.locator(".cv-stat-delta")).toContainText("▼");
  expect((await inspect(page,"sites",["data"])).data.rows[0][3]).toBe(5800);
  expect((await read(page)).revision).not.toBe(result.revision);
});

test("wide tables allow every column, raw source edits and numeric sorting on desktop and phone",async({page})=>{
  await build(page);
  const table = block(page,"sites"), area = table.locator(".cv-table-wrap");
  const last = table.locator("tr").first().locator("th").last();
  for (const width of [1040,390]) {
    await page.setViewportSize({width,height:820});
    const right = table.getByRole("button",{name:"Scroll columns right"});
    await expect(right).toBeVisible();
    for (let i=0;i<8 && await right.isEnabled();i++) {
      const start = await area.evaluate(n=>n.scrollLeft);
      await right.click();
      await expect.poll(()=>area.evaluate(n=>n.scrollLeft)).toBeGreaterThan(start);
    }
    await expect(right).toBeDisabled();
    const [frame,end] = await Promise.all([area.boundingBox(),last.boundingBox()]);
    expect(end.x+end.width).toBeLessThanOrEqual(frame.x+frame.width+1);
    expect(await page.locator("#stage").evaluate(n=>n.scrollWidth-n.clientWidth)).toBeLessThanOrEqual(1);
    const left = table.getByRole("button",{name:"Scroll columns left"});
    for (let i=0;i<8 && await left.isEnabled();i++) await left.click();
    await expect(left).toBeDisabled();
    await expect(table.locator(".cv-table-pan")).toContainText(/1.*of 9/);
  }
  await page.setViewportSize({width:1440,height:900});
  await table.getByRole("button",{name:"Rent",exact:true}).click();
  const rent = table.locator("tbody tr").first().locator('[data-col="3"]');
  await expect(rent).toHaveText("€4,500.00");
  await rent.dblclick();
  const raw = page.getByLabel("Edit cell");
  await expect(raw).toHaveValue("4500");
  await raw.fill("12000");
  await raw.press("Enter");
  await expect(table.locator("tbody tr").last()).toContainText("€12,000.00");
  expect((await inspect(page,"sites",["data"])).data.rows[7][3]).toBe(12000);
  const log = await call(page,"history",{seq:(await read(page)).recent[0].seq});
  expect(log.diff[0]).toMatchObject({id:"sites",field:"Row 8",row:7});
  await table.locator("tbody tr").first().locator("td").first().click();
  await click(page,"Export");
  const pending = page.waitForEvent("download");
  await click(page,"Visible data as CSV");
  const download = await pending;
  const csv = await readFile(await download.path(),"utf8");
  expect(csv).toContain('"12000"');
  expect(csv).toContain('"4086.24"');
  expect(csv).not.toContain("€");
});

test("real scroll positions expose the appendix, preserve revision and selection and never load the map",async({page},info)=>{
  await build(page);
  await block(page,"profit").click();
  const start = await read(page);
  expect(start.viewport.visible).not.toContain("end");
  const bottom = await call(page,"scroll",{id:"end",align:"center"});
  expect(bottom.viewport.visible).toContain("end");
  expect(bottom.viewport.scrollY).toBeGreaterThan(1500);
  expect(Number.isInteger(bottom.viewport.scrollY)).toBe(true);
  expect(bottom.viewport.scrollY).toBeLessThanOrEqual(bottom.viewport.maxScrollY);
  expect(bottom.bounds.y).toBeGreaterThanOrEqual(bottom.viewport.y);
  await expect(page.locator("iframe")).toHaveCount(0);
  await page.screenshot({path:info.outputPath("appendix.png"),animations:"disabled"});
  const up = await call(page,"scroll",{by:-220});
  expect(Math.abs(up.viewport.scrollY-(bottom.viewport.scrollY-220))).toBeLessThanOrEqual(1);
  expect((await call(page,"scroll",{y:bottom.viewport.scrollY})).viewport.scrollY).toBe(bottom.viewport.scrollY);
  expect((await call(page,"scroll",{y:0})).viewport.scrollY).toBe(0);
  for (const args of [{},{id:"bad"},{id:"sites",by:1},{align:"center",y:0},{y:-1},{by:"ten"}]) {
    expect((await call(page,"scroll",args)).ok).toBe(false);
  }
  const end = await read(page);
  expect(end).toMatchObject({revision:start.revision,selected:start.selected,recent:start.recent});
  expect(end.viewport.visible).toContain("headline");
});

test("offline HTML keeps a real disclosure, formatted numbers, pan buttons and a responsive arrow",async({page,context},info)=>{
  await build(page);
  const {html} = await call(page,"export",{format:"html"});
  const out = info.outputPath("harbour-roast.html");
  await writeFile(out,html);
  const {ok,...saved} = await call(page,"export",{format:"json"});
  expect(ok).toBe(true);
  expect(saved.canvas.blocks.find(b=>b.id==="sites").props.rows[0][3]).toBe(5800);
  await writeFile(info.outputPath("harbour-roast.json"),JSON.stringify(saved,null,2)+"\n");
  const offline = await context.newPage();
  await offline.setViewportSize({width:860,height:900});
  const errors = [];
  offline.on("pageerror",err=>errors.push(err.message));
  await context.setOffline(true);
  await offline.goto(pathToFileURL(out).href);
  await expect(block(offline,"shortlist").locator("tr")).toHaveCount(0);
  await block(offline,"shortlist").locator("summary").click();
  await expect(block(offline,"shortlist").locator("tbody tr")).toHaveCount(7);
  await expect(block(offline,"sites").locator(".cv-table-pan")).toBeVisible();
  await expect(block(offline,"profit")).toContainText("€30,446.94");
  await offline.getByLabel("Weekdays only").check();
  await expect(block(offline,"profit").locator(".cv-stat-delta")).toContainText("▼");
  await expect(block(offline,"shortlist").locator("tbody tr")).toHaveCount(7);
  expect(errors).toEqual([]);
});

test("formula errors and structural issues are independent and every invalid batch stays atomic",async({page})=>{
  const before = await build(page);
  const hypothetical = [update("price",{value:4.8}),update("weekdays",{value:true}),update("region",{value:"Harbour"})];
  const whatIf = await call(page,"edit",{revision:before.revision,mode:"validate",operations:hypothetical,observe:["profit","shortlist"]});
  expect(whatIf.values.shortlist.rows).toBe(2);
  expect(whatIf.values.profit).toBeCloseTo((252*.62+315*.65)*4.8*22-5800-6500-9800*2,2);
  expect((await inspect(page,"price")).value).toBe(4.2);
  const copy = "Price {{price}} per cup. Next {{ 1 + @ }}";
  const draft = await edit(page,[change("brief",copy),...Array.from({length:8},(_,i)=>
    ({action:"add",type:"stat",id:"bad"+i,props:{value:"=1/0"}}))],"validate");
  expect(draft).toMatchObject({ok:true,valid:false,structureValid:true,formulaErrorCount:9,formulasValid:false});
  expect(draft.errors.brief).toContain("at "+(copy.indexOf("@")+1)+".");
  const invalid = await edit(page,[
    change("brief","Must not persist"),
    {action:"add",type:"image",props:{src:"http://example.org/cup.png"}},
    {action:"move",id:"profit",span:7,position:{after:"missing"}},
    {action:"cells",id:"sites",cells:[{row:0,column:3,value:1},{row:9,column:"Rent",value:2},{row:0,column:"No",value:3}]},
    {...text("child","Hello"),parent:"absent"},
    update("ceiling",{value:10500}),
  ]);
  expect(invalid).toMatchObject({ok:false,code:"invalid",revision:before.revision,truncated:false});
  expect(invalid.issues.map(i=>i.operation).sort()).toEqual([1,2,3,3,4,5]);
  expect(invalid.issues[0].message).toMatch(/https:.*data:image/);
  expect(invalid.issues.filter(i=>i.operation===3).map(i=>i.cell)).toEqual([1,2]);
  const check = await read(page);
  expect(check).toMatchObject({revision:before.revision,pending:[],formulaErrorCount:0});
  expect((await inspect(page,"profit")).span).toBe(4);
  expect((await inspect(page,"sites",["data"])).data.rows[0][3]).toBe(5800);
  const tooMany = await edit(page,Array.from({length:21},(_,i)=>change("absent"+i,"Error")),"validate");
  expect(tooMany.truncated).toBe(true);
  expect(tooMany.issues).toHaveLength(20);
});

test("balanced inline links consume the rejected destination and preserve allowed parentheses",async({page})=>{
  const source = "[x](javascript:alert(1)) and [a](https://example.org/A_(B)) with **emphasis**.";
  await edit(page,[text("links",source)]);
  const links = block(page,"links");
  await expect(links).toHaveText("x and a with emphasis.");
  await expect(links.locator("a")).toHaveCount(1);
  await expect(links.locator("a")).toHaveAttribute("href","https://example.org/A_(B)");
  await expect(links.locator("strong")).toHaveText("emphasis");
});

test("scroll can reveal another presentation frame without changing the saved document",async({page})=>{
  const group = id => ({action:"add",id,type:"group",props:{frame:true,title:id}});
  await edit(page,[group("first"),group("second"),{...text("details","Later"),parent:"second"},text("draft","Outside")]);
  await page.reload();
  await expect(page.locator("#present")).toContainText("1 / 2");
  const before = await read(page);
  const scroll = await call(page,"scroll",{id:"details"});
  expect(scroll.viewport.visible).toContain("details");
  await expect(page.locator("#present")).toContainText("2 / 2");
  expect((await call(page,"scroll",{id:"draft"})).ok).toBe(false);
  expect((await read(page)).revision).toBe(before.revision);
});

test("Escape waits for a delayed IndexedDB save and commits the focused number field",async({page})=>{
  await build(page);
  await page.reload();
  await expect(page.locator("#present")).toBeVisible();
  // Hold a real readwrite transaction until the test releases it. This
  // catches the old editor rendering a stale value while the write queued.
  await page.evaluate(()=>new Promise((resolve,reject)=>{
    const req = indexedDB.open("webmcp-canvas");
    req.onerror = ()=>reject(req.error);
    req.onsuccess = ()=>{
      const db = req.result, tx = db.transaction("docs","readwrite");
      const limit = performance.now()+4000;
      window.releaseWrite = false;
      function hold() {
        if (window.releaseWrite || performance.now()>limit) return;
        tx.objectStore("docs").count().onsuccess = hold;
      }
      hold();
      tx.oncomplete = ()=>db.close();
      resolve();
    };
  }));
  await page.getByLabel("Monthly rent ceiling",{exact:true}).press("ArrowRight");
  await page.keyboard.press("Escape");
  expect(await page.locator("#top").isVisible()).toBe(false);
  await page.evaluate(()=>{window.releaseWrite=true;});
  await expect(page.locator("#top")).toBeVisible();
  await expect(block(page,"ceiling").locator(".cv-output")).toHaveText("6,600 €");
  await click(page,"Presentation (Ctrl+Enter)");
  await page.getByLabel("Price per cup",{exact:true}).fill("4.8");
  await page.keyboard.press("Escape");
  await expect(page.locator("#top")).toBeVisible();
  await page.reload();
  await expect(page.locator("#present")).toBeVisible();
  await expect(block(page,"ceiling").locator(".cv-output")).toHaveText("6,600 €");
  await expect(page.getByLabel("Price per cup",{exact:true})).toHaveValue("4.8");
});
