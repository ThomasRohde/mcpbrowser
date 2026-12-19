import { test, expect } from "@playwright/test";

for (const [width,height,deviceScaleFactor,hasTouch] of [[1366,768,1,false],[1920,1080,1.25,false],[390,844,1.5,true],[320,568,1,true]]) {
  test("paper and controls use the viewport at "+width,async ({browser},info)=>{
    const context=await browser.newContext({
      baseURL:info.project.use.baseURL, viewport:{width,height}, deviceScaleFactor,
      hasTouch, colorScheme:hasTouch?"dark":"light", reducedMotion:"reduce",
    });
    try {
      const p=await context.newPage();
      await p.goto("./#example=ferry");
      const exit=p.getByRole("button",{name:"Exit presentation"});
      await expect(exit).toBeVisible();
      const stage=p.locator("#stage");
      expect((await stage.boundingBox()).height).toBe(height);
      expect(await stage.evaluate(n=>n.scrollWidth-n.clientWidth)).toBe(0);
      const b=await exit.boundingBox(), root=await p.locator(".cv-root").boundingBox();
      expect(b.x+b.width).toBeLessThanOrEqual(width);
      expect(b.y+b.height<=root.y || b.x>=root.x+root.width).toBe(true);
      await p.screenshot({path:info.outputPath("paper.png"),scale:"css"});
      if (hasTouch) {
        expect(Math.min(b.width,b.height)).toBeGreaterThanOrEqual(44);
        await exit.tap();
      } else {
        await exit.hover();
        await expect(exit.locator("span")).toHaveCSS("opacity","1");
        await p.locator("#stage").focus();
        await p.keyboard.press("Tab");
        await expect(exit).toBeFocused();
        await stage.focus();
        await p.keyboard.press("PageDown");
        await expect.poll(()=>stage.evaluate(n=>n.scrollTop)).toBeGreaterThan(0);
        await p.keyboard.press("Escape");
      }
      await expect(p.locator("#top")).toBeVisible();
      await expect(p.locator("#present")).toBeHidden();
    } finally {await context.close();}
  });
}
