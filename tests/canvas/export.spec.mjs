import { test, expect } from "@playwright/test";
import { writeFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { APPS } from "../../site/canvas/js/examples/apps.js";

// The harness origin hosts just the static assets. After export every check
// runs against an actual file: URL, offline, with no editor or tool bridge.
async function harness(page) {
  await page.route("**/canvas/reader-test", r => r.fulfill({ contentType: "text/html", body: "<!doctype html><title>Export</title>" }));
  await page.goto("reader-test");
}

async function reader(page, testInfo, source) {
  await harness(page);
  const html = await page.evaluate(async input => {
    const { exportHtml } = await import("./js/export.js");
    if (typeof input !== "string") return exportHtml(input);
    const { GALLERY } = await import("./js/gallery.js");
    return exportHtml(GALLERY.find(g => g.id === input));
  }, source);
  const path = testInfo.outputPath("portable example.html");
  await writeFile(path, html, "utf8");
  const errors = [], requests = [];
  page.on("pageerror", e => errors.push(e.message.slice(0, 240)));
  page.on("console", msg => {
    if (msg.type() === "error") errors.push(msg.text().slice(0, 240));
  });
  page.on("request", r => {
    if (/^https?:/.test(r.url())) requests.push(r.url());
  });
  await page.context().setOffline(true);
  await page.goto(pathToFileURL(path).href);
  expect(errors).toEqual([]);
  await expect(page.locator("#reader-status")).toBeHidden();
  return { html, check() {
    expect(requests).toEqual([]);
    expect(errors).toEqual([]);
  } };
}

test("the disconnected reader keeps Browser Designer interactive without host actions",async({page},info)=>{
  const {html,check}=await reader(page,info,APPS.find(a=>a.id==="browser-designer"));
  await expect(page.locator("#reader-offline")).toContainText("Disconnected copy");
  await expect(page.locator(".cv-offline")).toHaveCount(2);
  expect(html).not.toContain("chrome.webview");
  await page.getByLabel("Dark appearance").check();
  await expect(page.locator('[data-id="summary"]')).toContainText("Dark appearance");
  await expect(page.getByRole("button",{name:"Preview changes"})).toHaveCount(0);
  check();
});

test("single file carries local fonts and licenses and recalculates through a drag without losing the thumb", async ({ page }, info) => {
  const { html, check } = await reader(page, info, "ferry");
  expect(html).toContain("SIL OPEN FONT LICENSE");
  expect(html).toContain("Newsreader Project Authors");
  expect(html).toContain("Instrument Sans Project Authors");
  expect(html).not.toContain("fonts/instrument-sans.woff2");
  expect(await page.evaluate(async () => {
    await document.fonts.ready;
    return document.fonts.check('16px "Instrument Sans"') && !("canvasTools" in window);
  })).toBe(true);
  const fare = page.getByRole("slider", { name: "One-way fare" });
  await page.locator('[data-id="cover"] img').evaluate(image => image.decode());
  await fare.scrollIntoViewIfNeeded();
  const stat = page.locator('[data-id="profit"] .cv-stat-value');
  const start = await stat.textContent();
  const box = await fare.boundingBox();
  await fare.evaluate(e => { e.dataset.tracking = "true"; });
  await page.mouse.move(box.x + 8 + 4 / 14 * (box.width - 16), box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + 0.62 * box.width, box.y + box.height / 2, { steps: 5 });
  await expect(fare).toHaveAttribute("data-tracking", "true");
  await expect(stat).not.toHaveText(start);
  const during = await stat.textContent();
  await page.mouse.move(box.x + 0.85 * box.width, box.y + box.height / 2, { steps: 4 });
  await expect(stat).not.toHaveText(during);
  await page.mouse.up();
  const before = await stat.textContent();
  await page.getByRole("checkbox").check();
  await expect(stat).not.toHaveText(before);
  await page.reload();
  await expect(stat).toHaveText(start);
  check();
});

test("select and chart cross-filtering work in either direction, including narrow windows", async ({ page }, info) => {
  const { check } = await reader(page, info, "signal");
  const select = page.getByRole("combobox", { name: "Traffic channel" });
  const stat = page.locator('[data-id="inkRate"] .cv-stat-value');
  await expect(stat).toHaveText("8.8%");
  await select.selectOption("Search");
  await expect(stat).toHaveText("6%");
  await page.locator('[data-id="rates"] svg rect').last().click();
  await expect(select).toHaveValue("Social");
  await expect(stat).toHaveText("2%");
  await page.locator('[data-id="rates"] svg rect').last().click();
  await expect(select).toHaveValue("All");
  await page.setViewportSize({ width: 360, height: 760 });
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
  check();
});

test("guidance supports keys, overview, print all and a return to the same frame", async ({ page }, info) => {
  const { check } = await reader(page, info, "tide");
  const visible = page.locator(".cv-frame:visible");
  await expect(visible).toHaveCount(1);
  await expect(page.locator("#position")).toHaveText("1 / 4");
  await page.keyboard.press("ArrowRight");
  await expect(page.locator("#position")).toHaveText("2 / 4");
  await expect(visible).toContainText("Forty-three");
  await page.getByRole("button", { name: "Next frame" }).click();
  await expect(page.locator("#position")).toHaveText("3 / 4");
  await page.keyboard.press("Escape");
  await expect(visible).toHaveCount(4);
  await page.getByRole("button", { name: "Present" }).click();
  await expect(page.locator("#position")).toHaveText("3 / 4");
  await page.keyboard.press("End");
  await expect(visible).toContainText("Two cups");
  await page.emulateMedia({ media: "print" });
  await expect(visible).toHaveCount(4);
  await expect(page.locator("#reader-nav")).toBeHidden();
  await page.emulateMedia({ media: "screen" });
  await expect(visible).toHaveCount(1);
  await expect(visible).toContainText("Two cups");
  check();
});

test("raw title, markup, disabled CSS and private collaboration records stay outside the active document", async ({ page }, info) => {
  const title = 'Day 1 </title><span id="trap"> & “Return”';
  const text = 'Check </script><span id="second">, then continue.';
  const { html, check } = await reader(page, info, {
    title,
    css: "body { display:none } </style><span id='bad-css'>",
    threads: [{ id: "p", text: "PRIVATE-NOTE" }],
    pending: [{ text: "PRIVATE-DRAFT" }], undo: ["PRIVATE-REVISION"],
    blocks: [
      { id: "intro", type: "text", props: { text } },
      { id: "photo", type: "image", props: { src: "https://example.invalid/photo.png" } },
      { id: "embed", type: "embed", props: { url: "https://example.invalid/page" } },
      { id: "pad", type: "spacer", props: { height: 20 } },
    ],
  });
  expect(html).not.toMatch(/PRIVATE-|bad-css/);
  expect(await page.title()).toBe(title);
  await expect(page.locator("#trap, #second, #bad-css, iframe, img")).toHaveCount(0);
  await expect(page.locator(".cv-text")).toHaveText(text);
  await expect(page.getByRole("button", { name: /Load (image|embed) from example.invalid/ })).toHaveCount(2);
  // Programmatic clicks cannot trigger loading an external site.
  await page.locator(".cv-load").evaluateAll(buttons => buttons.forEach(b => b.click()));
  await expect(page.locator("iframe, img")).toHaveCount(0);
  check();
});

test("number, date, paged table and scoped styles stay live offline", async ({ page }, info) => {
  const { check } = await reader(page, info, {
    title: "Timetable",
    css: ".cv-stat-value { color: #155878 }",
    blocks: [
      { id: "end", type: "control", props: { kind: "date", value: "2026-03-22", label: "End date" } },
      { id: "fee", type: "control", props: { kind: "number", value: 3, min: 1, max: 10, label: "Daily fee" } },
      { id: "cost", type: "stat", props: { value: "=COUNT(days)*fee" } },
      { id: "days", type: "table", props: {
        columns: ["Date"], filter: "Date <= end",
        rows: Array.from({ length: 22 }, (_, i) => ["2026-03-" + String(i + 1).padStart(2, "0")]),
      } },
    ],
  });
  const stat = page.locator(".cv-stat-value");
  await expect(stat).toHaveText("66");
  await expect(stat).toHaveCSS("color", "rgb(21, 88, 120)");
  await page.getByRole("button", { name: "Next rows" }).click();
  await expect(page.locator("tbody tr")).toHaveCount(2);
  await page.locator('input[type="date"]').fill("2026-03-19");
  await page.keyboard.press("Tab");
  await expect(stat).toHaveText("57");
  await expect(page.locator("tbody tr")).toHaveCount(19);
  await page.getByRole("spinbutton", { name: "Daily fee" }).fill("6");
  await page.keyboard.press("Tab");
  await expect(stat).toHaveText("114");
  await expect(stat).toHaveCSS("color", "rgb(21, 88, 120)");
  check();
});

test("interrupted packaging is retryable, a download captures the starting model and a safe filename", async ({ page }, info) => {
  await harness(page);
  await page.route("**/canvas/fonts/newsreader.woff2", route => route.fulfill({ status: 503 }));
  const error = await page.evaluate(async () => {
    const { exportHtml } = await import("./js/export.js");
    try { await exportHtml({ title: "Retry", blocks: [] }); }
    catch (e) { return e.message; }
  });
  expect(error).toContain("newsreader.woff2");
  await page.unroute("**/canvas/fonts/newsreader.woff2");
  const pending = page.waitForEvent("download");
  const reserved = await page.evaluate(async () => {
    const { download, exportHtml, fileName } = await import("./js/export.js");
    const doc = { title: "Café / report", blocks: [{ id: "title", type: "text", props: { text: "Starting text" } }] };
    const html = exportHtml(doc);
    doc.blocks[0].props.text = "Later edit";
    download(fileName(doc, "html"), await html, "text/html");
    return fileName({ title: "NUL" }, "json");
  });
  expect(reserved).toBe("canvas-nul.json");
  const download = await pending;
  expect(download.suggestedFilename()).toBe("café-report.html");
  const file = info.outputPath(download.suggestedFilename());
  await download.saveAs(file);
  await page.context().setOffline(true);
  await page.goto(pathToFileURL(file).href);
  await expect(page.locator(".cv-text")).toHaveText("Starting text");
});

test("wave equations still cancel through keyboard interaction with no editor", async ({ page }, info) => {
  const { check } = await reader(page, info, "waves");
  const phase = page.locator('[data-id="phase"] input');
  for (let i = 0; i < 4; i++) await phase.press("ArrowRight");
  await expect(phase).toHaveValue("180");
  await expect(page.locator('[data-id="peak"] .cv-stat-value')).toHaveText("0");
  await expect(page.locator('[data-id="feedback"]')).toContainText("Perfect cancellation");
  await expect(page.locator("#page")).toHaveAttribute("data-mode", "dark");
  check();
});

test("diagram drill-down keeps the details and investment model", async ({ page }, info) => {
  const { check } = await reader(page, info, "repair");
  await page.getByRole("button", { name: /Product identity/ }).first().click();
  await expect(page.getByText(/Stores can scan new labels only/)).toBeVisible();
  const headroom = page.locator('[data-id="headroom"] .cv-stat-value');
  const start = await headroom.textContent();
  await page.locator('[data-id="budget"] input').press("ArrowRight");
  await expect(headroom).not.toHaveText(start);
  check();
});

test("radio story timing responds to the pace control with no producer notes attached", async ({ page }, info) => {
  const { html, check } = await reader(page, info, "air");
  expect(html).not.toContain("Propose a cut to fit");
  const runtime = page.locator('[data-id="runtime"] .cv-stat-value');
  const start = await runtime.textContent();
  await page.locator('[data-id="pace"] input').press("End");
  await expect(runtime).not.toHaveText(start);
  check();
});
