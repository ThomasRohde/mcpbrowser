import { test, expect } from "@playwright/test";

// Keep the tour link relative to the project root used on GitHub Pages.
test.beforeEach(async ({ context }) => {
  await context.route("**/ternlet/**", route => route.continue({
    url: route.request().url().replace("/ternlet/", "/"),
  }));
});

test("The public Canvas home links to Parallel Agents and back", async ({ page }) => {
  await page.goto("/ternlet/canvas/");
  await page.getByRole("link", { name: "Parallel Agents" }).click();
  await expect(page).toHaveURL(/\/ternlet\/parallel-agents\/$/);
  await expect(page.locator("footer")).toContainText("Ternlet v1.19.0");
  await expect(page.getByRole("link", { name: "Download Ternlet for Windows" }))
    .toHaveAttribute("href", "https://github.com/ThomasRohde/ternlet/releases/latest");
  await page.getByRole("link", { name: "Open Canvas" }).click();
  await expect(page.locator("#home")).toBeVisible();
});

for (const [width, colorScheme] of [[320, "light"], [390, "dark"], [1120, "dark"], [1440, "light"]]) {
  test.describe("Parallel Agents at " + width + "px", () => {
    test.use({ viewport: { width, height: 900 }, colorScheme });
    test("Keyboard navigation, image assets and viewport fit", async ({ page }) => {
      await page.goto("/ternlet/parallel-agents/");
      await page.getByRole("radio", { name: "Assign tasks" }).focus();
      for (const [i, file] of ["queue.png", "reviews.png", "restart.png"].entries()) {
        if (i) await page.keyboard.press("ArrowRight");
        await expect(page.getByRole("radio").nth(i)).toBeChecked();
        const figure = page.locator("figure:visible");
        await expect(figure).toHaveCount(1);
        await expect(figure.locator("a")).toHaveAttribute("href", file);
        const size = await figure.locator("img").evaluate(async image => {
          await image.decode();
          await document.fonts.ready;
          return [image.naturalWidth, image.naturalHeight, document.documentElement.scrollWidth];
        });
        expect(size).toEqual([2220, 1380, width]);
      }
    });
  });
}
