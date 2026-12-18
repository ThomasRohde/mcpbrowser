import { chromium } from "@playwright/test";
import { mkdir } from "node:fs/promises";
import { resolve } from "node:path";
import { GALLERY } from "../../site/canvas/js/gallery.js";

const browser = await chromium.launch({channel:process.env.CHANNEL || (process.platform==="win32"?"chrome":undefined)});
const dir = resolve(import.meta.dirname,process.env.CAPTURE_DIR || "output/screens");
await mkdir(dir,{recursive:true});
try {
  const page = await browser.newPage({viewport:{width:1440,height:960},colorScheme:"light",reducedMotion:"reduce"});
  page.on("pageerror",err=>{console.error(err);process.exitCode=1;});
  page.on("console",msg=>{if(msg.type()==="error") console.error(msg.text());});
  const base = process.env.BASE_URL || "http://127.0.0.1:4178/canvas/";
  const shot = async name=>{
    await page.evaluate(async () => {
      await document.fonts.ready;
      await Promise.all([...document.images].filter(n=>n.getBoundingClientRect().width).map(n=>n.decode()));
    });
    await page.screenshot({path:resolve(dir,name+".png"),animations:"disabled"});
  };
  await page.goto(base);
  await page.locator("#welcome .example").first().waitFor({timeout:5000});
  await shot("gallery");
  const open = async id=>{
    await page.goto("about:blank");
    await page.goto(base + "#example=" + id);
    await page.locator("#page .cv-block").first().waitFor({timeout:5000});
    if (id==="ferry") await shot("link-preview");
    await page.getByRole("button",{name:"Preview options",exact:true}).click();
    await page.getByRole("button",{name:"Edit a copy",exact:true}).click();
    await page.locator("body[data-mode=edit]").waitFor({timeout:5000});
  };
  for (const {id} of GALLERY) {
    await page.emulateMedia({colorScheme:id==="waves"?"dark":"light",reducedMotion:"reduce"});
    await open(id);
    await shot(id);
    if (id==="air") {
      await page.locator('[data-id="middle"]').click();
      await page.locator('[data-action="notes"]').click();
      await shot("notes");
    }
    if (id==="ferry") {
      await page.locator('[data-id="profit"]').click();
      await page.locator('#dock [data-action="inspect"]').click();
      await shot("inspector");
    }
    if (id==="tide") {
      await page.locator('[data-action="present"]').click();
      await shot("presentation");
    }
  }
  await page.setViewportSize({width:390,height:844});
  await page.emulateMedia({colorScheme:"dark",reducedMotion:"reduce"});
  await open("waves");
  await shot("phone");
} finally {
  await browser.close();
}
