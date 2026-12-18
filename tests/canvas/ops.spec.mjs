import { test, expect } from "@playwright/test";
import { writeFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { batches } from "./ops.mjs";
import { install, call, read, edit, block, click, text, change, open } from "./contract.mjs";

test.beforeEach(async({context,page})=>{
  await install(context);
  await open(page);
});

test("scroll and select stay separate, preserve revisions and require permission to leave Present",async({page})=>{
  const seed = await edit(page,Array.from({length:42},(_,i)=>text("item"+i,"Item "+i)));
  const select = args=>call(page,"select",args);
  const result = await select({ids:["item40","item41"]});
  expect(result).toMatchObject({ok:true,ids:["item40","item41"],focused:"item41",revision:seed.revision});
  expect(result.viewport.scrollY).toBeGreaterThan(0);
  await expect(block(page,"item41")).toHaveClass(/selected/);
  expect((await select({ids:["item0","missing"]})).ok).toBe(false);
  await call(page,"scroll",{y:0});
  expect((await read(page)).selected.map(b=>b.id)).toEqual(result.ids);
  expect((await select({ids:["item38"],reveal:false})).viewport.scrollY).toBe(0);
  expect((await select({ids:[]})).focused).toBe(null);
  await click(page,"Presentation (Ctrl+Enter)");
  expect(await select({ids:["item1"]})).toMatchObject({ok:false,error:expect.stringMatching(/openEditor/)});
  expect((await read(page)).mode).toBe("present");
  expect((await select({ids:["gone"],openEditor:true})).ok).toBe(false);
  expect((await read(page)).mode).toBe("present");
  expect(await select({ids:["item1"],openEditor:true})).toMatchObject({mode:"edit",revision:seed.revision,focused:"item1"});
  await block(page,"item1").dblclick();
  await page.locator(".inline-editor").fill("keep this");
  expect((await select({ids:["item41"]})).ok).toBe(false);
  await expect(page.locator(".inline-editor")).toHaveValue("keep this");
});

test("a fork stays in the background by default, opening it is explicit",async({page})=>{
  const original=await read(page);
  const first=await edit(page,[text("status","Baseline")]);
  const snapshot=await call(page,"snapshot",{action:"save",revision:first.revision,name:"Baseline"});
  const latest=await edit(page,[change("status","Current")]);
  const args={action:"fork",revision:latest.revision,name:"Plan B",snapshot:snapshot.id};
  expect((await call(page,"snapshot",{...args,open:"false"})).ok).toBe(false);
  const fork=await call(page,"snapshot",args);
  expect(fork).toMatchObject({ok:true,currentId:original.id,opened:false,revision:latest.revision});
  expect(fork.forkRevision).not.toEqual(fork.revision);
  await expect(block(page,"status")).toHaveText("Current");
  expect(page.url()).toContain(original.id);
  const opened=await call(page,"open",{id:fork.id});
  expect(opened.revision).toBe(fork.forkRevision);
  await expect(block(page,"status")).toHaveText("Baseline");
});

test("only a proposal's private receipt can withdraw it and its pending note, even after unrelated edits",async({page})=>{
  const seed=await edit(page,[text("stay","Keep me"),text("note","First"),{action:"comment",target:"note",text:"A question"}]);
  const remove=await edit(page,[{action:"delete",id:"stay"},{action:"reply",id:seed.ids[2],text:"Pending answer"}]);
  const other=await edit(page,[change("note","Other")],"propose");
  const latest=await edit(page,[text("end","End")]);
  expect(remove.withdrawToken).toBeTruthy();
  const receipt={proposal:remove.proposal,withdrawToken:remove.withdrawToken};
  for (const result of [await read(page),await call(page,"inspect",{include:["notes","props"]}),
    await call(page,"history"),await call(page,"export",{format:"json"})])
    expect(JSON.stringify(result)).not.toContain(receipt.withdrawToken);
  for (const args of [{proposal:remove.proposal},{...receipt,withdrawToken:""},{...receipt,withdrawToken:other.withdrawToken}])
    expect((await call(page,"withdraw",args)).ok).toBe(false);
  await click(page,"Review agent proposals");
  await page.locator('[data-proposal="'+remove.proposal+'"]').getByRole("button",{name:"Preview proposal"}).click();
  expect((await call(page,"withdraw",receipt)).ok).toBe(false);
  await click(page,"Close preview");
  await page.reload();
  await click(page,"Exit presentation");
  expect(await call(page,"withdraw",receipt)).toMatchObject({ok:true,withdrawn:remove.proposal,revision:latest.revision,changed:false});
  expect((await call(page,"withdraw",receipt)).ok).toBe(false);
  const state=await read(page);
  expect(state.pending.map(p=>p.id)).toEqual([other.proposal]);
  await expect(block(page,"stay")).toHaveText("Keep me");
  expect(JSON.stringify(await call(page,"inspect",{include:["notes"]}))).not.toContain("Pending answer");
  expect((await call(page,"history")).changes).toHaveLength(2);
});

const move = (id,position)=>({action:"move",id,position});
const order = async page=>(await call(page,"inspect")).items.map(b=>b.id).join("");
const revert = async (page,seq)=>call(page,"revert",{revision:(await read(page)).revision,action:"revert",seq});

test("reverting three old moves restores the group while preserving later sibling moves, insertions and edits",async({page})=>{
  await edit(page,[..."abcdefgh"].map(id=>text(id,id)));
  const raised=await edit(page,[move("f",{index:0}),move("e",{index:0}),move("d",{index:0})]);
  expect(await order(page)).toBe("defabcgh");
  await edit(page,[move("h",{index:0}),{...text("x","new"),position:{before:"a"}},change("e","later")]);
  expect(await order(page)).toBe("hdefxabcg");
  await page.reload();
  await click(page,"Exit presentation");
  const restored=await revert(page,raised.seq);
  expect(restored).toMatchObject({ok:true,changed:true});
  expect(restored.skipped).toBeUndefined();
  expect(await order(page)).toBe("hxabcdefg");
  await expect(block(page,"e")).toHaveText("later");
  await click(page,"Undo (Ctrl+Z)");
  expect(await order(page)).toBe("hdefxabcg");
  await click(page,"Redo (Ctrl+Y)");
  expect(await order(page)).toBe("hxabcdefg");
});

test("a later deliberate move is protected, even if a sibling edit put it back at its old index",async({page})=>{
  await edit(page,[..."abcde"].map(id=>text(id,id)));
  const earlier=await edit(page,[move("b",{after:"c"})]);
  await edit(page,[move("b",{after:"d"})]);
  await edit(page,[move("a",{after:"e"})]);
  expect(await order(page)).toBe("cdbea");
  const result=await revert(page,earlier.seq);
  expect(result.changed).toBe(false);
  expect(result.skipped.join(" ")).toMatch(/later move.*b/);
  expect(await order(page)).toBe("cdbea");
  await click(page,"Undo (Ctrl+Z)");
  await click(page,"Undo (Ctrl+Z)");
  expect((await revert(page,earlier.seq)).changed).toBe(true);
  expect(await order(page)).toBe("abcde");
});

const update = (id,value)=>({action:"update",id,props:{value}});
const chartIds = ["market","mix","stress","size","split","demand"];
async function build(page) {
  let result;
  for (const batch of batches) {
    result=await edit(page,batch,"apply",result?.revision);
    expect(result,result.error).toMatchObject({ok:true,changed:true,formulaErrorCount:0});
  }
  expect((await read(page)).count).toBe(34);
  await page.evaluate(()=>document.fonts.ready);
  return result.revision;
}

test("all charts can be inspected hypothetically and the largest order follows the underlying numbers",async({page})=>{
  const revision=await build(page);
  const simulate = operations=>call(page,"edit",{revision,mode:"validate",operations,observe:[...chartIds,"win","net","booked","method"]});
  const initial=await simulate([update("volume",1)]);
  expect(initial).toMatchObject({ok:true,valid:true,structureValid:true,formulaErrorCount:0,values:{booked:319300,net:311317.5}});
  expect(initial.values.stress.series[0].values[12]).toBeCloseTo(319300*.975**12,6);
  expect(initial.values.method).toContain("€235,643");
  expect(initial.values.win).toContain("Kite · **€68,250.00**");
  const scenario=await simulate([update("region","APAC"),update("volume",1.2)]);
  expect(scenario.valid).toBe(true);
  expect(scenario.values.net).toBeCloseTo(98226.18,2);
  expect(scenario.values.mix).toMatchObject({kind:"pie",count:3,truncated:false,labels:["Kite","Atlas","Luma"]});
  expect(scenario.values.mix.series[0].values.reduce((sum,n)=>sum+n)).toBeCloseTo(scenario.values.net,2);
  expect(scenario.values.split.series.map(s=>s.name)).toEqual(["Net","Saving"]);
  expect(scenario.values.size.labels).toEqual(["2","4","2"]);
  expect(scenario.values.demand.series[0].values).toEqual([2,4,2]);
  expect(scenario.values.market.series[0].values).toEqual([119000,83954,116346]);
  expect(scenario.values.win).toContain("Atlas");
  const empty=await simulate([update("cutoff","2026-09-10")]);
  expect(empty).toMatchObject({valid:true,values:{net:0,mix:{count:0,labels:[]}}});
  expect(empty.values.win).toContain("No shipments");
  const broken=await simulate([{action:"update",id:"stress",props:{series:[{values:["=1/0"]}]}}]);
  expect(broken).toMatchObject({valid:false,structureValid:true,formulasValid:false,formulaErrorCount:1});
  expect(broken.values.stress.error).toContain("IF");
  const invalid=await simulate([...Array.from({length:6},()=>update("volume",13)),{action:"update",id:"mix",props:{colors:{Kite:"url(https://example.org/)"}}}]);
  expect(invalid).toMatchObject({ok:false,valid:false,structureValid:false});
  expect(invalid.issues.map(i=>i.operation)).toEqual([0,1,2,3,4,5,6]);
  const bounded=await simulate([{action:"update",id:"stress",props:{series:[{values:Array(105).fill("=net")}]}}]);
  expect(bounded.values.stress).toMatchObject({count:105,truncated:true});
  expect(bounded.values.stress.series[0].values).toHaveLength(100);
  expect(bounded.values.stress.labels[99]).toBe("100");
  expect((await read(page)).revision).toBe(revision);
  await expect(block(page,"win")).toContainText("Kite");
  await edit(page,[{action:"cells",id:"orders",cells:[{row:2,column:"Units",value:10}]}]);
  await expect(block(page,"win")).toContainText("Vale");
  await expect(block(page,"win")).toContainText("€156,853.13");
});

async function checkLayout(page) {
  const box=async(id,selector)=> (selector ? block(page,id).locator(selector) : block(page,id)).boundingBox();
  const field=await box("discount","input"), unit=await box("discount",".cv-number-field span");
  expect(unit.x).toBeGreaterThanOrEqual(field.x+field.width);
  expect(Math.abs(unit.y+unit.height/2-field.y-field.height/2)).toBeLessThan(2);
  expect((await box("link")).height).toBeLessThan((await box("math")).height);
  expect((await box("guide")).height).toBeLessThan(100);
  await expect(block(page,"orders").locator("tbody tr").nth(2)).toContainText("€48,262.50");
  await expect(block(page,"mix").locator(".cv-viz-slice").filter({hasText:"Kite"})).toHaveCSS("--swatch","#86aeff");
  await expect(page.locator("iframe")).toHaveCount(0);
}

test("34-block operations dashboard preserves the layout, chart filter and formatted amounts offline",async({page,context},info)=>{
  await page.setViewportSize({width:1440,height:1040});
  await build(page);
  await checkLayout(page);
  await page.screenshot({path:info.outputPath("northstar-editor.png"),animations:"disabled"});
  const selected=await call(page,"select",{ids:["route"]});
  expect(selected.focused).toBe("route");
  await expect(page.locator("#toolbar")).toBeVisible();
  await expect.poll(()=>page.evaluate(()=>{
    const bar=document.querySelector("#toolbar").getBoundingClientRect(), zoom=document.querySelector("#zoom").getBoundingClientRect();
    return bar.left >= zoom.right || bar.bottom <= zoom.top;
  })).toBe(true);
  const out=info.outputPath("northstar.html");
  const {ok,...saved}=await call(page,"export",{format:"json"});
  expect(ok).toBe(true);
  await writeFile(info.outputPath("northstar.json"),JSON.stringify(saved,null,2)+"\n");
  await writeFile(out,(await call(page,"export",{format:"html"})).html);
  const offline=await context.newPage();
  const errors=[];
  offline.on("pageerror",err=>errors.push(err.message));
  await offline.setViewportSize({width:1240,height:942});
  await context.setOffline(true);
  await offline.goto(pathToFileURL(out).href);
  await expect(block(offline,"net")).toContainText("€311,317.50");
  await offline.evaluate(()=>document.fonts.ready);
  await checkLayout(offline);
  await offline.screenshot({path:info.outputPath("northstar.png"),animations:"disabled"});
  const route=block(offline,"route");
  await expect(route.locator(".cv-viz-wire").last()).toHaveAttribute("d",/^M/);
  const crossing=await route.evaluate(node=>{
    const path=[...node.querySelectorAll(".cv-viz-wire")].at(-1).getAttribute("d");
    const lower=node.querySelectorAll(".cv-viz-column")[1].querySelectorAll(".cv-viz-node")[1];
    return {y:Number(path.match(/ V ([\d.]+) H/)[1]),min:lower.offsetTop+lower.offsetHeight,max:node.querySelector(".cv-viz-map").clientHeight};
  });
  // The direct Assemble → Test arrow occupies the middle row gap.
  await expect(route.locator(".cv-viz-wire").nth(1)).toHaveAttribute("d",/^M [\d.]+ [\d.]+ V [\d.]+ m/);
  expect(crossing.y).toBeGreaterThan(crossing.min);
  expect(crossing.y).toBeLessThan(crossing.max);
  await route.screenshot({path:info.outputPath("dispatch-flow.png"),animations:"disabled"});
  const dates=offline.locator(".cv-viz-dates span");
  await expect(dates.first()).toBeVisible();
  expect(await dates.evaluateAll(items=>items.every((node,i)=>!i ||
    node.getBoundingClientRect().left-items[i-1].getBoundingClientRect().right >= 7))).toBe(true);
  await block(offline,"region").locator("select").selectOption("APAC");
  await expect(block(offline,"win")).toContainText("Atlas");
  await expect(block(offline,"mix").locator(".cv-viz-donut circle").first()).toHaveAttribute("stroke","#86aeff");
  await block(offline,"volume").locator("input").press("ArrowRight");
  await expect(block(offline,"net")).toContainText("€85,947.91");
  await expect(block(offline,"method")).toContainText("€61,958");
  await offline.setViewportSize({width:390,height:844});
  await expect(block(offline,"route").locator(".cv-viz-map")).toHaveClass(/cv-viz-linear/);
  expect(await offline.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await offline.screenshot({path:info.outputPath("northstar-mobile.png"),animations:"disabled"});
  expect(errors).toEqual([]);
});
