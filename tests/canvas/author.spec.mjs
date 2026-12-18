// Ordinary browser journeys. No injected WebMCP interface or application hooks.
import { test, expect } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { GALLERY } from "../../site/canvas/js/gallery.js";

const click = (p,name) => p.getByRole("button",{name,exact:true}).click();
const block = (p,id) => p.locator('#page [data-id="'+id+'"]');
const selected = p=>p.locator("#page .selected");
const editor = p=>p.locator(".inline-editor");
const fill = async(p,text)=>{
  await editor(p).fill(text);
  await editor(p).press("Control+Enter");
  await expect(editor(p)).toHaveCount(0);
};
async function command(p,text,shortcut="Control+k") {
  await p.keyboard.press(shortcut);
  const search = p.getByLabel("Search commands");
  await search.fill(text);
  await search.press("Enter");
}
async function drag(p,from,to) {
  await p.mouse.move(from.x,from.y);
  await p.mouse.down();
  await p.mouse.move(to.x,to.y,{steps:10});
  await p.mouse.up();
}
async function expectAlignedTops(pair) {
  // Layout commits asynchronously. Measure both blocks in the same frame on each retry.
  await expect.poll(()=>pair.evaluateAll(nodes=>{
    const tops = nodes.map(node=>node.getBoundingClientRect().top);
    return tops.length===2 ? tops[0]-tops[1] : NaN;
  })).toBeCloseTo(0);
}
async function choose(p,button,file) {
  const wait = p.waitForEvent("filechooser");
  await click(p,button);
  await (await wait).setFiles(file);
}
async function previewAction(p,name) {
  await click(p,"Preview options");
  await click(p,name);
}
async function expectReader(p) {
  await expect(p.getByRole("button",{name:"Preview options"})).toBeVisible();
  await expect(p.locator("#top")).toBeHidden();
  await expect(p.locator("#dock")).toBeHidden();
  expect((await p.locator("#stage").boundingBox()).y).toBe(0);
}
async function save(p,button) {
  if (await p.getByRole("button",{name:"Preview options"}).isVisible()) await click(p,"Preview options");
  await click(p,"Export");
  const wait = p.waitForEvent("download");
  await click(p,button);
  return readFile(await (await wait).path(),"utf8");
}

test.beforeEach(async({page})=>{
  await page.goto("./");
  await expect(page.locator("#save")).toHaveText("Saved locally");
});

test("from a blank page, write and format, compose, group, copy and navigate",async({page:p})=>{
  await click(p,"Start writing");
  await editor(p).fill("An independent workshop");
  await editor(p).press("Control+a");
  await editor(p).press("Control+b");
  await editor(p).press("Control+Enter");
  await expect(block(p,"text").locator("strong")).toHaveText("An independent workshop");
  await command(p,"heading","/");
  await fill(p,"A better workshop");
  await expect(block(p,"heading")).toContainText("A better workshop");
  await p.keyboard.press("Alt+ArrowUp");
  await expect(p.locator(".cv-root > .cv-block").first()).toHaveAttribute("data-id","heading");
  await block(p,"text").click({modifiers:["Shift"]});
  await expect(selected(p)).toHaveCount(2);
  await click(p,"Arrange selection");
  await click(p,"Share 12 columns evenly");
  await expectAlignedTops(block(p,"heading").or(block(p,"text")));
  await p.keyboard.press("Control+g");
  await expect(selected(p)).toHaveAttribute("data-type","group");
  await expect(p.locator(".cv-root > section")).toHaveCount(1);
  await p.keyboard.press("Control+d");
  await expect(p.locator(".cv-root > section")).toHaveCount(2);
  await p.keyboard.press("Control+c");
  await p.keyboard.press("Control+v");
  await expect(p.locator(".cv-root > section")).toHaveCount(3);
  await p.keyboard.press("Control+Shift+g");
  await expect(p.locator(".cv-root > section")).toHaveCount(4);
  await p.keyboard.press("Control+z");
  await expect(p.locator(".cv-root > section")).toHaveCount(3);
  await p.keyboard.press("Control+y");
  await expect(p.locator(".cv-root > section")).toHaveCount(4);
  await p.reload();
  await expect(p.locator(".cv-root > section")).toHaveCount(4);
  await expect(p.locator("#page strong")).toHaveCount(3);
  await previewAction(p,"Edit");
  await block(p,"text").click();
  await p.keyboard.press("f");
  await expect(p.locator("#top")).toBeHidden();
  await p.keyboard.press("Escape");
  await expect(p.locator("#top")).toBeVisible();
  await command(p,"toggle dark");
  await expect(p.locator("html")).toHaveAttribute("data-appearance","dark");
  await command(p,"new canvas");
  await expect(p.locator("#welcome")).toBeVisible();
});

test("resize a block on the grid, move it by the grip and cancel a drag",async({page:p})=>{
  await click(p,"Start writing");
  await fill(p,"First");
  await click(p,"Add text");
  await fill(p,"Second");
  const first = block(p,"text"), second = block(p,"text2");
  await second.click();
  const a=await first.boundingBox(), b=await second.boundingBox();
  const handle=await p.locator("#resize").boundingBox();
  await drag(p,{x:handle.x+5,y:handle.y+5},{x:b.x+b.width/2,y:b.y+b.height});
  await expect.poll(async()=> (await second.boundingBox()).width).toBeLessThan(a.width*.6);
  const grip=await p.locator("#toolbar .grab").boundingBox();
  await drag(p,{x:grip.x+9,y:grip.y+9},{x:a.x+50,y:a.y+3});
  await expect(p.locator(".cv-root > section").first()).toHaveText("Second");
  const other=await p.locator("#resize").boundingBox();
  await p.mouse.move(other.x+4,other.y+4);
  await p.mouse.down();
  await p.mouse.move(other.x+170,other.y);
  await p.keyboard.press("Escape");
  await p.mouse.up();
  expect((await second.boundingBox()).width).toBeLessThan(a.width*.6);
});

test("draw a rough layout, mark an empty region, return to its pin and insert there",async({page:p})=>{
  await click(p,"Sketch a layout");
  const board = p.locator(".cv-board");
  await expect(board).toBeVisible();
  const box=await board.boundingBox();
  const at=(x,y)=>({x:box.x+(x+.1)*box.width/12,y:box.y+y*32+5});
  await drag(p,at(0,0),at(4,2));
  await expect(board.locator(".placed")).toHaveCount(1);
  await drag(p,at(6,1),at(10,4));
  await expect(board.locator(".placed")).toHaveCount(2);
  await p.keyboard.press("Escape");
  await expect(p.locator("#hint")).toBeHidden();
  await board.locator(".placed").first().click({modifiers:["Shift"]});
  await click(p,"Arrange selection");
  await click(p,"Align top edges");
  await expectAlignedTops(board.locator(".placed"));
  await drag(p,at(1,5),at(5,7));
  await expect(p.locator(".region")).toBeVisible();
  await p.keyboard.press("c");
  await p.getByLabel("Note text").fill("Place a comparison here");
  await click(p,"Add note");
  await expect(p.locator("[data-thread]")).toContainText("comparison");
  await click(p,"Close panel");
  await p.reload();
  await previewAction(p,"Edit");
  await click(p,"Show note 1");
  await expect(p.locator(".region")).toBeVisible();
  await click(p,"Close panel");
  await command(p,"text","/");
  await fill(p,"This year versus last year");
  const doc = JSON.parse(await save(p,"Canvas JSON")).canvas;
  expect(doc.threads[0].region).toEqual({x:1,y:5,w:5,h:3});
  expect(doc.blocks.find(b=>b.props.text==="This year versus last year")).toMatchObject({span:5,box:{x:1,y:5,h:3}});
});

test("CSV and JSON through file pickers, edit a cell, export, reimport and keep the original",async({page:p})=>{
  await choose(p,"Import data",{name:"shops.csv",mimeType:"text/csv",buffer:Buffer.from('Store,Units\n"A, North",4\nB,7\n=1+1,2')});
  await expect(p.getByRole("cell",{name:"A, North"})).toBeVisible();
  const cell=p.getByRole("cell",{name:"7",exact:true});
  await cell.dblclick();
  await editor(p).fill("17");
  await editor(p).press("Enter");
  await expect(p.getByRole("cell",{name:"17",exact:true})).toBeVisible();
  const csv=await save(p,"Visible data as CSV");
  expect(csv).toContain('"B","17"');
  expect(csv).toContain("'=1+1");
  await choose(p,"Import CSV, TSV or JSON",{name:"new.json",mimeType:"application/json",buffer:Buffer.from('[{"Store":"East","Units":19}]')});
  await expect(p.getByRole("cell",{name:"East"})).toBeVisible();
  const url = p.url();
  const json=await save(p,"Canvas JSON");
  await click(p,"Canvases and files");
  await choose(p,"Import canvas JSON",{name:"copy.json",mimeType:"application/json",buffer:Buffer.from(json)});
  await expect(p).not.toHaveURL(url);
  await expect(p.getByRole("table")).toHaveCount(2);
  await p.goto(url);
  await expect(p.getByRole("cell",{name:"17",exact:true})).toBeVisible();
});

test("each example fits a phone, deck has guided steps and desktop charts remain linked",async({page:p})=>{
  await p.setViewportSize({width:360,height:800});
  for (const {id,title} of GALLERY) {
    await p.goto("./#example="+id);
    await expect(p.locator("#title")).toHaveValue(title);
    await expect(p.locator("body")).toHaveAttribute("data-mode","preview");
    await expectReader(p);
    await expect(p.locator("#page .cv-block").first()).toBeVisible();
    const overflow = await p.evaluate(()=>["html","#top","#stage","#page"].filter(s=>{
      const n = document.querySelector(s);
      return n.scrollWidth > n.clientWidth+2;
    }));
    expect(overflow,id).toEqual([]);
  }
  await p.setViewportSize({width:1400,height:910});
  await p.goto("./#example=tide");
  await expect(p.locator("#title")).toHaveValue("The borrowed road");
  await previewAction(p,"Presentation (Ctrl+Enter)");
  await expect(p.locator("#present")).toContainText("1 / 4");
  await p.keyboard.press("ArrowRight");
  await expect(p.locator("#present")).toContainText("2 / 4");
  await expect(p.locator(".cv-root > .cv-block:visible")).toHaveCount(1);
  await p.keyboard.press("Escape");
  await expect(p.locator("body")).toHaveAttribute("data-mode","preview");
  await expect(p.locator(".cv-root > .cv-block:visible")).toHaveCount(4);
  await p.goto("./#example=signal");
  await expect(block(p,"inkRate")).toContainText("8.8%");
  await p.getByRole("combobox",{name:"Traffic channel"}).selectOption("Newsletter");
  await expect(block(p,"inkRate")).toContainText("12%");
  await expect(block(p,"sunRate")).toContainText("15%");
});

test("an inline draft survives reload, remains local until saved and Escape discards it",async({page:p})=>{
  await click(p,"Start writing");
  await editor(p).fill("Rescue this paragraph");
  await expect(p.locator("#save")).toHaveText("Draft in this tab");
  await p.reload();
  await expect(editor(p)).toHaveValue("Rescue this paragraph");
  await editor(p).press("Control+s");
  await expect(block(p,"text")).toHaveText("Rescue this paragraph");
  await expect(p.locator("#save")).toHaveText("Saved locally");
  await p.reload();
  await expect(editor(p)).toHaveCount(0);
  await previewAction(p,"Edit");
  await block(p,"text").dblclick();
  await editor(p).fill("Throw this away");
  await editor(p).press("Escape");
  await p.reload();
  await expect(editor(p)).toHaveCount(0);
  await expect(block(p,"text")).toHaveText("Rescue this paragraph");
});

test("resize uses pointer delta and ignores clicks, including captions and legends",async({page:p})=>{
  await p.goto("./#example=ferry&mode=edit");
  const chart=block(p,"cashflow");
  await chart.getByText("Monthly operating profit (€)").click();
  await chart.evaluate(n=>n.scrollIntoView({block:"center"}));
  const size=await chart.boundingBox();
  await p.locator("#resize").click({clickCount:3});
  expect((await chart.boundingBox()).height).toBeCloseTo(size.height);
  const h=await p.locator("#resize").boundingBox();
  await drag(p,{x:h.x+4,y:h.y+5},{x:h.x+85,y:h.y+6});
  const data = JSON.parse(await save(p,"Canvas JSON")).canvas;
  expect(data.blocks.find(b=>b.id==="cashflow").props.height).toBe(236);
  await block(p,"cover").dblclick();
  await expect(p.locator("#panel")).toBeVisible();
  await expect(block(p,"cover").locator("img")).toBeVisible();
});

test("a second duplicate of a board card finds another free row",async({page:p})=>{
  await click(p,"Sketch a layout");
  const board = p.locator(".cv-board");
  const box=await board.boundingBox();
  await drag(p,{x:box.x+5,y:box.y+6},{x:box.x+268,y:box.y+90});
  await expect(board.locator(".placed")).toHaveCount(1);
  await p.keyboard.press("Escape");
  const first = board.locator(".placed").first();
  for (const n of [2,3]) {
    await first.click();
    await p.keyboard.press("Control+d");
    await expect(board.locator(".placed")).toHaveCount(n);
  }
  const positions=await board.locator(".placed").evaluateAll(ns=>ns.map(n=>n.getBoundingClientRect().y));
  expect(new Set(positions).size).toBe(3);
});

test("sketch fits the page on a phone and returns to a readable layout",async({page:p})=>{
  await p.setViewportSize({width:390,height:844});
  await click(p,"Sketch a layout");
  const board = p.locator(".cv-board");
  await expect(p.locator("#hint")).toBeVisible();
  const box=await board.boundingBox();
  await drag(p,{x:box.x+10,y:box.y+10},{x:box.x+150,y:box.y+68});
  await expect(board.locator(".placed")).toHaveCount(1);
  await p.locator("#hint").click();
  await expect(p.locator("#hint")).toBeHidden();
  await expect(p.locator("#sheet")).toHaveCSS("zoom","1");
});

test("phone selection tools clear the dock and presentation preserves focus and reading space",async({page:p})=>{
  for (const [width,height] of [[390,844],[375,667],[650,768]]) {
    await p.setViewportSize({width,height});
    await p.goto("./#example=air");
    await previewAction(p,"Edit a copy");
    await block(p,"cover").click();
    const bar=await p.locator("#toolbar").boundingBox(),dock=await p.locator("#dock").boundingBox();
    expect(bar.y+bar.height).toBeLessThan(dock.y);
    await p.locator("#dock [data-action=inspect]").click();
    await expect(p.locator("#panel")).toBeVisible();
    await click(p,"Close panel");
  }
  await p.setViewportSize({width:320,height:568});
  await p.goto("./#example=tide");
  await expect(p.locator("#title")).toHaveValue("The borrowed road");
  await previewAction(p,"Presentation (Ctrl+Enter)");
  const next=p.getByRole("button",{name:"Next frame"});
  await next.focus();
  await p.keyboard.press("Enter");
  await expect(next).toBeFocused();
  await p.keyboard.press("Enter");
  await expect(p.locator("#present")).toContainText("3 / 4");
  const nav=await p.locator("#present").boundingBox(),page=await p.locator("#stage").boundingBox();
  expect(nav.height).toBeLessThan(58);
  expect(page.y+page.height).toBeLessThanOrEqual(nav.y);
  await p.keyboard.press("Enter");
  await expect(p.getByRole("button",{name:"Previous frame"})).toBeFocused();
  await p.keyboard.press("Escape");
  await p.goto("./#example=ferry");
  await expect(p.locator("#title")).toHaveValue("The island line");
  await previewAction(p,"Presentation (Ctrl+Enter)");
  await p.getByRole("slider",{name:"One-way fare"}).press("ArrowRight");
  await expect(block(p,"profit")).toContainText("€214,000");
  await p.keyboard.press("Escape");
  await expectReader(p);
});

test("linked examples stay shareable, interactive and unsaved until Edit a copy",async({page:p,context})=>{
  const link = "./#example=ferry";
  await p.goto(link);
  const fare = p.getByRole("slider",{name:"One-way fare"});
  await expectReader(p);
  await expect(p).toHaveURL(/#example=ferry$/);
  await p.keyboard.press("Tab");
  await expect(p.getByRole("link",{name:"Skip to canvas"})).toBeFocused();
  await p.keyboard.press("Enter");
  await expect(p.locator("#stage")).toBeFocused();
  await expect(p).toHaveURL(/#example=ferry$/);
  await expect(p.locator("#title")).toBeDisabled();
  await p.keyboard.press("Shift+Tab");
  await expect(p.getByRole("button",{name:"Preview options"})).toBeFocused();
  await p.keyboard.press("Enter");
  await expect(p.getByRole("button",{name:"Edit a copy"})).toBeVisible();
  await p.keyboard.press("Escape");
  await expect(p.getByRole("dialog")).toHaveCount(0);
  await expect(p.getByRole("button",{name:"Preview options"})).toBeFocused();
  await expect(p.locator("#append")).toBeHidden();
  await block(p,"brief").dblclick();
  await expect(editor(p)).toHaveCount(0);
  await expect(p.locator("#toolbar")).toBeHidden();
  await fare.press("ArrowRight");
  await expect(block(p,"profit")).toContainText("€214,000");
  expect(JSON.parse(await save(p,"Canvas JSON")).canvas.blocks.find(b=>b.id==="fare").props.value).toBe(11);
  await click(p,"Preview options");
  await expect(p.getByRole("dialog")).toContainText("Temporary inputs");
  await click(p,"Reset preview inputs");
  await expect(fare).toHaveValue("10");
  await expect(block(p,"profit")).toContainText("€122,110");
  await p.reload();
  await expect(p).toHaveURL(/#example=ferry$/);
  await expectReader(p);
  await previewAction(p,"Canvases and files");
  await expect(p.getByRole("button",{name:"Open The island line"})).toHaveCount(0);
  await expect(p.getByRole("button",{name:"Delete canvas"})).toHaveCount(0);
  await click(p,"Close");
  await fare.press("ArrowRight");
  await previewAction(p,"Edit a copy");
  await expect(p).toHaveURL(/#doc=c_/);
  await expect(p.locator("#dock")).toBeVisible();
  await expect(p.locator("#title")).toBeEnabled();
  await expect(fare).toHaveValue("11");
  const saved = p.url();
  const other = await context.newPage();
  await other.goto(saved);
  await expectReader(other);
  await expect(block(other,"profit")).toContainText("€214,000");
  await other.goto(link);
  await expect(block(other,"profit")).toContainText("€122,110");
  await previewAction(other,"Canvases and files");
  await expect(other.getByRole("button",{name:"Open The island line"})).toHaveCount(1);
});

test("saved links and the last page open in preview, direct editing stays available",async({page:p})=>{
  await click(p,"Open example The island line");
  await expect(block(p,"profit")).toContainText("€122,110");
  await expect(p.locator("#dock")).toBeVisible();
  const url = p.url();
  await p.reload();
  await expectReader(p);
  await previewAction(p,"Presentation (Ctrl+Enter)");
  await p.getByRole("slider",{name:"One-way fare"}).press("ArrowRight");
  await p.keyboard.press("Escape");
  await expect(p.locator("body")).toHaveAttribute("data-mode","preview");
  await expect(block(p,"profit")).toContainText("€214,000");
  await previewAction(p,"Edit a copy");
  await expect(p).not.toHaveURL(url);
  await expect(p.locator("#title")).toHaveValue("The island line copy");
  await expect(block(p,"profit")).toContainText("€214,000");
  await p.goto(url);
  await expect(block(p,"profit")).toContainText("€122,110");
  await p.keyboard.press("e");
  await expect(p.locator("#dock")).toBeVisible();
  await expect(p).toHaveURL(url);
  await click(p,"Preview");
  await expect(p.locator("#dock")).toBeHidden();
  await previewAction(p,"Edit");
  await expect(p.locator("#dock")).toBeVisible();
  await p.goto("./");
  await expect(p.locator("#title")).toHaveValue("The island line copy");
  await expectReader(p);
  await p.goto(url+"&mode=edit");
  await expect(p.locator("#top")).toBeVisible();
  await expect(p.locator("#dock")).toBeVisible();
  await expect(block(p,"profit")).toContainText("€122,110");
  await p.reload();
  await expect(p.locator("#dock")).toBeVisible();
  await p.goto("./?mode=preview#example=ferry");
  await expectReader(p);
  await expect(block(p,"profit")).toContainText("€122,110");
  await p.goto("./?mode=edit#example=waves");
  await expect(p.locator("#title")).toHaveValue("The vanishing wave");
  await expect(p.locator("#dock")).toBeVisible();
});

test("a missing local document never silently shows a different saved canvas",async({page:p})=>{
  await click(p,"Open example The island line");
  await expect(block(p,"profit")).toBeVisible();
  await p.goto("about:blank");
  await p.goto("./#doc=unavailable");
  await expect(p.getByRole("status").filter({hasText:"No saved canvas"})).toBeVisible();
  await expect(p.locator("#welcome")).toBeVisible();
  await expect(block(p,"profit")).toHaveCount(0);
});
