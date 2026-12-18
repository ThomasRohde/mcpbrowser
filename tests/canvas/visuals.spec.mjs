import { test, expect } from "@playwright/test";
import { VISUAL_TYPES } from "../../site/canvas/js/visuals.js";

// Use the same no-editor DOM as the reader. Each point event and control
// change goes to an observable log, independent of editor selection state.
async function mount(page, blocks, active = "All") {
  await page.route("**/canvas/visual-test", (route) => route.fulfill({
    contentType: "text/html",
    body: `<!doctype html><link rel="stylesheet" href="visuals.css">
      <style>
        body { --paper:white; --ink:#18212f; --surface:#f6f7fa; --accent:#3756dd;
               font:16px system-ui; color:var(--ink); margin:24px; }
        * { box-sizing:border-box; }
        figure + figure { margin-top:28px !important; }
      </style>`,
  }));
  await page.goto("visual-test");
  await page.evaluate(async ({ blocks, active }) => {
    const { visual } = await import("./js/visuals.js");
    window.events = [];
    const select = { type: "control", id: "region", props: { label: "Region", kind: "select", value: active, options: ["All", "East", "West"] } };
    for (const block of blocks) {
      document.body.append(visual(block, {
        doc: { blocks: [select, ...blocks] }, model: { values: { region: active } },
        onPoint: (b, detail) => window.events.push({ id: b.id, ...detail }),
        onChange: (id, patch) => window.events.push({ id, ...patch }),
      }));
    }
  }, { blocks, active });
}

function block(type, props = VISUAL_TYPES[type].example) {
  return { type, id: type, props: VISUAL_TYPES[type].normalize(props) };
}

function chart(kind, props = {}) {
  return {
    id: kind, type: "chart", props: {
      kind, labels: ["East", "West"], series: [{ name: "Sales", values: [38, 72] }],
      title: "Sales by region", unit: "m", height: 240, ...props,
    },
  };
}

test("diagrams and timelines validate references, dates and progress before rendering", () => {
  const nodes = [{ id: "A", label: "Design" }];
  expect(() => block("diagram", { nodes, edges: [{ from: "A", to: "B" }] })).toThrow(/two different nodes/);
  expect(() => block("diagram", { nodes: [...nodes, ...nodes] })).toThrow(/already in this diagram/);
  for (const invalid of [{ start: "2027-02-29" }, { end: "2026-03-01" }, { progress: 101 }, { progress: "40%" }]) {
    expect(() => block("timeline", { items: [{ label: "Pilot", start: "2027-03-01", ...invalid }] })).toThrow(/items\[0\]/);
  }
  for (const type of ["diagram", "timeline"]) {
    const first = block(type);
    expect(block(type, first.props)).toEqual(first);
  }
  expect(() => block("diagram", { nodes: [{ id: "x", label: "x".repeat(513) }] })).toThrow(/512/);
});

test("bar click records the exact source rows and toggles a linked filter", async ({ page }) => {
  await mount(page, [chart("bar", { target: "region", source: "views", sourceIndices: [[0], [1, 4]] })], "West");
  await page.locator("svg rect").last().click();
  expect(await page.evaluate(() => window.events)).toEqual([
    { id: "bar", index: 1, label: "West", value: 72, series: "Sales", source: "views", sourceRows: [1, 4], rowCount: 2 },
    { id: "region", value: "All" },
  ]);
});

test("keyboard inspection follows points and series, including stacked negatives", async ({ page }) => {
  await mount(page, [chart("stacked", { target: "region", series: [
    { name: "Sales", values: [38, 72] }, { name: "Cost", values: [-40, -60] },
  ] })]);
  const plot = page.getByRole("button", { name: /Sales by region/ });
  await plot.press("ArrowRight");
  await plot.press("ArrowDown");
  await expect(page.locator(".cv-viz-tip")).toHaveText(/West.*Cost.*-60m/);
  await plot.press("Enter");
  expect(await page.evaluate(() => window.events)).toEqual([
    { id: "stacked", index: 1, label: "West", series: "Cost", value: -60 },
    { id: "region", value: "West" },
  ]);
  await plot.press("Escape");
  await expect(page.locator(".cv-viz-tip")).toBeHidden();
});

test("scatter uses numeric x positions and preserves source indices on pointer selection", async ({ page }) => {
  await mount(page, [chart("scatter", {
    labels: ["10", "20", "110"], series: [{ name: "Response", values: [2, 4, 3] }],
    sourceIndices: [[7], [8], [12]],
  })]);
  const marks = page.locator("circle[r='5']");
  await expect(marks).toHaveCount(3);
  const x = await marks.evaluateAll((nodes) => nodes.map((n) => Number(n.getAttribute("cx"))));
  expect((x[1] - x[0]) / (x[2] - x[0])).toBeCloseTo(0.1);
  await marks.nth(1).click();
  expect(await page.evaluate(() => window.events[0])).toMatchObject({ label: "20", index: 1, row: 8, value: 4 });
});

test("dense line, area, pie, zero and empty views stay bounded on a phone", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 760 });
  await mount(page, [
    chart("line", { labels: Array(1000).fill("An unexpectedly long label"), series: [{ name: "Revenue", values: Array(1000).fill(0) }] }),
    chart("area"), chart("pie"), chart("pie", { series: [{ name: "Loss", values: [-1, 0] }] }),
    chart("bar", { series: [] }),
  ]);
  await expect(page.locator("polyline")).toHaveCount(2);
  await expect(page.locator(".cv-viz-empty")).toHaveCount(2);
  await page.getByRole("button", { name: /East.*38m/ }).last().click();
  expect(await page.evaluate(() => window.events[0])).toMatchObject({ id: "pie", label: "East", value: 38 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(360);
  expect(await page.locator("svg").evaluateAll((nodes) => nodes.some((n) => /NaN|Infinity/.test(n.outerHTML)))).toBe(false);
});

test("diagram connectors reflow with their container, drilldown follows labelled links", async ({ page }) => {
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.addInitScript(() => {
    window.layoutErrors = [];
    window.addEventListener("error", (event) => window.layoutErrors.push(event.message));
  });
  await mount(page, [block("diagram")]);
  await page.getByRole("button", { name: /Review/ }).click();
  await expect(page.getByText("Check scope and agree a delivery date.")).toBeVisible();
  const wire = page.locator(".cv-viz-wire").first();
  await expect(wire).toHaveAttribute("d", /^M/);
  const oldPath = await wire.getAttribute("d");
  await page.locator("figure").evaluate((n) => { n.style.width = "288px"; });
  await expect(wire).not.toHaveAttribute("d", oldPath);
  await page.getByRole("button", { name: "To Delivery (Approved)" }).click();
  await expect(page.getByText("Confirm the customer received the order.")).toBeVisible();
  expect(await page.evaluate(() => window.events.at(-1))).toMatchObject({ id: "diagram", nodeId: "deliver", label: "Delivery" });
  expect(errors).toEqual([]);
  expect(await page.evaluate(() => window.layoutErrors)).toEqual([]);
});

test("untrusted labels stay text, cyclic dependencies terminate and calendar drilldown is precise", async ({ page }) => {
  await mount(page, [block("diagram", {
    nodes: [{ id: "x", label: "<img src=x>" }, { id: "y", label: "Supply" }],
    edges: [{ from: "x", to: "y" }, { from: "y", to: "x" }],
  }), block("timeline")]);
  await expect(page.locator("img")).toHaveCount(0);
  await expect(page.locator(".cv-viz-wire")).toHaveCount(2);
  await page.getByRole("button", { name: /Pilot/ }).press("Enter");
  await expect(page.getByText(/20 Jan 2027 – 20 Feb 2027/)).toBeVisible();
  await expect(page.getByText("Test with the first ten teams.")).toBeVisible();
  expect(await page.evaluate(() => window.events[0])).toMatchObject({ index: 1, progress: 30, end: "2027-02-20" });
});

test("dense marks retain point selection without thousands of DOM nodes", async ({ page }) => {
  const labels = Array.from({ length: 1000 }, (_, i) => String(i + 1));
  const series = Array.from({ length: 8 }, (_, i) => ({
    name: "Set " + i, values: labels.map((_, n) => n % 17 + i),
  }));
  await mount(page, ["scatter", "stacked"].map((kind) => chart(kind, { labels, series })));
  const plots = page.locator(".cv-viz-plot");
  await expect(page.locator("svg path")).toHaveCount(16);
  expect(await page.locator("svg *").count()).toBeLessThan(160);
  for (const plot of await plots.all()) {
    await plot.press("End");
    await plot.press("ArrowDown");
    await plot.press("Enter");
  }
  expect(await page.evaluate(() => window.events)).toEqual(["scatter", "stacked"].map((id) => ({
    id, index: 999, label: "1000", series: "Set 1", value: 999 % 17 + 1,
  })));
});

test("a sampled phase plot keeps cancellation at 180 visible alongside all twelve month names", async ({ page }) => {
  await page.setViewportSize({ width: 524, height: 760 });
  const months = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ");
  const angles = Array.from({ length: 25 }, (_, i) => i * 15);
  await mount(page, [
    chart("bar", { labels: months, series: [{ name: "Monthly", values: months.map((_, i) => i) }] }),
    chart("area", { labels: angles.map(String), series: [{ name: "Phase", values: angles.map((a) => Math.abs(Math.cos(a * Math.PI / 360))) }] }),
  ]);
  const plots = page.locator(".cv-viz-plot");
  await expect(plots.first().getByText("Jun", { exact: true })).toHaveCount(1);
  const labels = await plots.first().locator("text").allTextContents();
  expect(labels.slice(-12)).toEqual(months);
  await expect(plots.last().getByText("180", { exact: true })).toHaveCount(1);
});

test("plot ticks remain distinct for a small variation at a large baseline", async ({ page }) => {
  await page.setViewportSize({ width: 468, height: 500 });
  await mount(page, [chart("line", {
    labels: ["January report", "February report", "March report"],
    series: [{ name: "Totals", values: [123456789, 123456792, 123456789] }],
  })]);
  const labels = page.locator("svg text[text-anchor=end]");
  await expect(labels.first()).toBeVisible();
  const ticks = await labels.allTextContents();
  expect(ticks.length).toBeGreaterThan(1);
  expect(new Set(ticks).size).toBe(ticks.length);
  const x = await page.locator("svg text[text-anchor=middle]").evaluateAll((nodes) =>
    nodes.map((n) => n.getBoundingClientRect().toJSON()));
  expect(x.length).toBeGreaterThan(1);
  for (let i = 1; i < x.length; i++) expect(x[i].left).toBeGreaterThan(x[i - 1].right);
});

test("a long pie key keeps a single tab stop and allows keyboard selection", async ({ page }) => {
  await mount(page, [chart("pie", {
    labels: Array.from({ length: 32 }, (_, i) => "Category " + (i + 1)),
    series: [{ name: "Orders", values: Array.from({ length: 32 }, (_, i) => 32 - i) }],
  })]);
  const choices = page.getByRole("toolbar").getByRole("button");
  await choices.first().press("End");
  await expect(choices.last()).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.locator("button[tabindex='0']")).toHaveCount(1);
  expect(await page.evaluate(() => window.events[0])).toMatchObject({ label: "Category 32", value: 1 });
});
