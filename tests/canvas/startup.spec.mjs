import { test, expect } from "@playwright/test";

// Mirror the project prefix used on GitHub Pages without duplicating the site.
test.beforeEach(async ({ page }) => {
  await page.route("**/mcpbrowser/**", route => route.continue({
    url: route.request().url().replace("/mcpbrowser/", "/"),
  }));
});

test("the Pages root opens Canvas and reuses the saved document on the canonical path", async ({ page }) => {
  await page.goto("/mcpbrowser/");
  await expect(page.locator("#welcome")).toBeVisible();
  await expect(page).toHaveURL(/\/mcpbrowser\/canvas\/#doc=.+/);
  const saved = new URL(page.url());
  await page.goto("/mcpbrowser/index.html" + saved.hash);
  await expect(page.locator("#save")).toHaveText("Saved locally");
  await expect(page).toHaveURL(saved.href);
});

test("example links enter Present, Escape edits, and Back skips the redirect", async ({ page }) => {
  await page.goto("/mcpbrowser/canvas/");
  await expect(page.locator("#welcome")).toBeVisible();
  const previous = page.url();
  await page.goto("/mcpbrowser/#example=ferry");
  await expect(page.locator("#page [data-id=profit]")).toContainText("€122,110");
  await expect(page.locator("body")).toHaveAttribute("data-mode", "present");
  await expect(page.locator("#top")).toBeHidden();
  await page.keyboard.press("Escape");
  await expect(page.locator("#top")).toBeVisible();
  await page.goBack();
  await expect(page).toHaveURL(previous);
  await expect(page.locator("#welcome")).toBeVisible();
});

test("old Playground bookmarks open only Canvas, preserving query and fragment", async ({ page }) => {
  await page.goto("/mcpbrowser/playground/?mode=edit#example=ferry");
  await expect(page.locator("#page [data-id=profit]")).toContainText("€122,110");
  await expect(page.locator("#top")).toBeVisible();
  await expect(page).toHaveURL(/\/mcpbrowser\/canvas\/\?mode=edit#doc=.+/);
});
