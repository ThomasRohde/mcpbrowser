// Build the take-home examples using the same import & download controls as
// an ordinary author. Run while the static preview is available on port 4178.
import { chromium, expect } from "@playwright/test";
import { mkdir, readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { resolve } from "node:path";
import { GALLERY } from "../../site/canvas/js/gallery.js";
import { fromExport } from "../../site/canvas/js/model.js";

const dir=resolve(import.meta.dirname,process.env.EXAMPLE_DIR || "output/examples");
const base=process.env.BASE_URL || "http://127.0.0.1:4178/canvas/";
const browser = await chromium.launch({channel:process.env.CHANNEL || (process.platform==="win32"?"chrome":undefined)});
await mkdir(dir,{recursive:true});
try {
  const page=await browser.newPage();
  const reader=await browser.newPage({offline:true});
  const errors=[];
  for (const p of [page,reader]) p.on("pageerror",error=>errors.push(error.message));
  const click=name=>page.getByRole("button",{name,exact:true}).click();
  async function save(label,path) {
    await click("Export");
    const result=page.waitForEvent("download");
    await click(label);
    await (await result).saveAs(path);
  }
  await page.goto(base);
  await expect(page.locator("#save")).toHaveText("Saved locally");
  for (const example of [...GALLERY,"island-line","night-trains","harbour-roast","northstar"]) {
    const imported=typeof example==="string";
    const stem=imported ? (["island-line","night-trains"].includes(example) ? example+"-handoff" : example) : example.id;
    if (imported) {
      await click("Canvases and files");
      const choose=page.waitForEvent("filechooser");
      await click("Import canvas JSON");
      await (await choose).setFiles(resolve(import.meta.dirname,"../../docs/canvas/examples/"+example+".json"));
      await expect(page.getByRole("dialog")).toHaveCount(0);
    } else {
      await page.goto(base+"#example="+example.id);
      await expect(page.locator("#title")).toHaveValue(example.title);
      await click("Exit presentation");
    }
    const source=resolve(dir,stem+".json"), path=resolve(dir,stem+".html");
    await save("Canvas JSON",source);
    await save("Interactive HTML",path);
    const doc = fromExport(await readFile(source,"utf8"));
    await reader.goto(pathToFileURL(path).href);
    await expect(reader.locator("#page .cv-block")).toHaveCount(doc.blocks.length);
    await expect(reader.locator(".cv-error")).toHaveCount(0);
    await expect(reader.locator("#panel,#toolbar,#dock,[data-thread]")).toHaveCount(0);
    if (example==="island-line") {
      await expect(reader.locator('[data-id="profit"]')).toContainText("€214,000");
      await reader.getByRole("slider",{name:"Crossings per day"}).press("ArrowRight");
      await expect(reader.locator("body")).toContainText("153,300");
    }
    if (example==="night-trains") {
      await reader.getByRole("slider",{name:"Average fare"}).press("ArrowLeft");
      await expect(reader.locator('[data-id="ridersNeeded"]')).toContainText("279");
    }
    if (example==="harbour-roast") {
      await expect(reader.locator('[data-id="profit"]')).toContainText("€30,446.94");
      await expect(reader.locator('[data-id="shortlist"] tr')).toHaveCount(0);
      await reader.getByLabel("Weekdays only").check();
      await expect(reader.locator('[data-id="profit"]')).toContainText("▼");
    }
    if (example==="northstar") {
      await expect(reader.locator('[data-id="method"]')).toContainText("€235,643");
      await reader.getByLabel("Region",{exact:true}).selectOption("APAC");
      await expect(reader.locator('[data-id="win"]')).toContainText("Atlas");
      await expect(reader.locator(".cv-viz-donut circle").first()).toHaveAttribute("stroke","#86aeff");
    }
    console.log(stem,doc.blocks.length,"blocks opened offline");
  }
  expect(errors).toEqual([]);
} finally { await browser.close(); }
