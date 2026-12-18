import { test, expect } from "@playwright/test";

// Keep the panel narrow and exercise drafts against a real Session and
// IndexedDB. This test has no host API or page automation hooks in the app.
async function open(page, sample, ids = []) {
  await page.route("**/canvas/inspector-test", route => route.fulfill({
    contentType: "text/html",
    body: `<!doctype html><link rel="stylesheet" href="page.css"><link rel="stylesheet" href="inspector.css">
      <style>
        body { margin:0; --ui-bg:#fff; --ui-ink:#18212f; --ui-muted:#495769; --ui-line:#dae0e8;
          --ui-fill:#f1f3f6; --blue:#3756dd; font:13px 'Instrument Sans',sans-serif; }
        #panelBody { width:310px; padding:16px; height:740px; overflow:auto; box-sizing:border-box; }
        .btn { display:inline-flex; justify-content:center; align-items:center; gap:5px; background:none;
          color:inherit; border:0; padding:6px; border-radius:6px; font:inherit; cursor:pointer; }
        .primary { color:white; background:var(--blue) }
      </style><div id="panelBody"></div><div id="toast" hidden></div>`,
  }));
  await page.goto("inspector-test");
  await page.evaluate(async ({ sample, ids }) => {
    const { inspector } = await import("./js/inspector.js");
    const { Session } = await import("./js/session.js");
    const { calculate } = await import("./js/calc.js");
    const { GALLERY } = await import("./js/gallery.js");
    const { BLOCK_TYPES } = await import("./js/model.js");
    const s = new Session();
    const examples = Object.entries(BLOCK_TYPES).map(([type, def]) => ({ id: type, type, props: def.example }));
    await s.create("Test", GALLERY.find(g => g.id === sample) || { title: "Test", blocks: examples });
    const panel = document.querySelector("#panelBody");
    window.ui = {
      s, model: calculate(s.doc),
      select(ids) {
        this.selection = new Set(ids);
        panel.replaceChildren(inspector(this));
      },
    };
    s.onChange = () => { ui.model = calculate(s.doc); };
    ui.select(ids);
  }, { sample, ids });
}

const field = (page, name) => page.getByLabel(name, { exact: true });
const button = (page, name) => page.getByRole("button", { name, exact: true });
async function apply(page) {
  await button(page, "Apply changes").click();
  await expect(button(page, "Apply changes")).toBeHidden();
}

test("the registry fits the sidebar and every type has a properties form", async ({ page }) => {
  await open(page);
  const issues = await page.evaluate(() => {
    const problems = [];
    for (const b of ui.s.doc.blocks) {
      ui.select([b.id]);
      const panel = document.querySelector("#panelBody");
      if (panel.scrollWidth > panel.clientWidth || !panel.querySelector("form")) problems.push(b.type);
    }
    return problems;
  });
  expect(issues).toEqual([]);
});

test("mixed styles change only the touched fields as one undoable edit", async ({ page }) => {
  await open(page, "signal", ["inkRate", "sunRate"]);
  await expect(field(page, "Text colour")).toHaveAttribute("placeholder", "Mixed");
  await field(page, "Fill").fill("#e8eaf3");
  await field(page, "Width").selectOption("4");
  await apply(page);
  const entries = await page.evaluate(async () => ({
    values: ui.s.doc.blocks.filter(b => ui.selection.has(b.id)).map(b => [b.style.color, b.style.background, b.span]),
    changes: (await ui.s.history()).length,
  }));
  expect(entries).toEqual({ values: [["#45329c", "#e8eaf3", 4], ["#c1491c", "#e8eaf3", 4]], changes: 1 });
});

test("a draft survives another edit and overlapping fields cannot overwrite it", async ({ page }) => {
  await open(page, "ferry", ["headline"]);
  const update = props => page.evaluate(props => ui.s.edit([{ action: "update", id: "headline", props }]), props);
  await field(page, "Text").fill("My route");
  await update({ eyebrow: "Three islands" });
  await button(page, "Apply changes").click();
  await expect(page.getByRole("status")).toContainText("Apply again");
  await apply(page);
  await expect(field(page, "Text")).toHaveValue("My route");
  await expect(field(page, "Eyebrow")).toHaveValue("Three islands");
  await field(page, "Text").fill("My new title");
  await update({ text: "Other version" });
  await button(page, "Apply changes").click();
  await expect(page.getByRole("status")).toContainText("changed elsewhere");
  await expect(field(page, "Text")).toHaveValue("My new title");
  await button(page, "Discard changes").click();
  await expect(field(page, "Text")).toHaveValue("Other version");

  // An author can continue typing after the first conflict prompt.
  await field(page, "Text").fill("A later draft");
  await update({ eyebrow: "Remote label" });
  await button(page, "Apply changes").click();
  await expect(page.getByRole("status")).toContainText("Apply again");
  await field(page, "Eyebrow").fill("My label");
  await button(page, "Apply changes").click();
  await expect(page.getByRole("status")).toContainText("changed elsewhere");
  await button(page, "Discard changes").click();
  await expect(field(page, "Eyebrow")).toHaveValue("Remote label");
});

test("page design supports a dark palette and reports unsafe CSS without committing", async ({ page }) => {
  await open(page);
  await button(page, "Dark").click();
  await page.getByText("Custom CSS", { exact: true }).click();
  await field(page, "Scoped rules").fill("p { position: fixed }");
  await button(page, "Apply changes").click();
  await expect(page.getByRole("status")).toContainText("Unsupported CSS");
  expect(await page.evaluate(() => ui.s.doc.theme.mode)).toBe("light");
  await field(page, "Scoped rules").fill("p { letter-spacing: 0.1em }");
  await apply(page);
  expect(await page.evaluate(() => ui.s.doc.theme.mode)).toBe("dark");
});

test("insert a formula reference, apply it, then jump to its upstream input", async ({ page }) => {
  await open(page, "ferry", ["profit"]);
  await field(page, "Value or formula").fill("=10 * ");
  await field(page, "Insert reference into Value or formula").selectOption("fare");
  await expect(field(page, "Value or formula")).toHaveValue("=10 * fare");
  await apply(page);
  expect(await page.evaluate(() => ui.model.values.profit)).toBe(100);
  await button(page, "Select One-way fare · fare").click();
  await expect(field(page, "Value")).toHaveValue("10");
});

test("editing dropdown options preserves an existing choice or selects the first new value", async ({ page }) => {
  await open(page, "ferry", ["market"]);
  const options = field(page, "Options, one per line");
  const choice = field(page, "Selected option");
  await options.fill("Low\nExpected\nHigh");
  await expect(choice).toHaveValue("Expected");
  await options.fill("Down 20%\nUp 25%");
  await expect(choice).toHaveValue("Down 20%");
  await choice.selectOption("Up 25%");
  await apply(page);
  expect(await page.evaluate(() => ui.model.values.market)).toBe("Up 25%");
});

test("a new computed column opens immediately and can use existing row fields", async ({ page }) => {
  await open(page, "ferry", ["plan"]);
  await button(page, "Add calculation").click();
  await field(page, "Column name").last().fill("Baseline");
  await field(page, "Formula").last().fill("Days * ");
  await field(page, "Insert reference into Formula").last().selectOption("Daily");
  await apply(page);
  const table = await page.evaluate(() => ui.model.tables.plan);
  expect(table.columns.at(-1)).toBe("Baseline");
  expect(table.rows[0].at(-1)).toBe(31 * 175);
});

test("chart and filter controls create real links to table columns", async ({ page }) => {
  await open(page, "ferry", ["plan"]);
  await field(page, "Row filter").fill("Net > 0");
  await apply(page);
  await button(page, "Chart data").click();
  await field(page, "Days").uncheck();
  await field(page, "Net").check();
  await field(page, "Chart type").selectOption("area");
  await apply(page);
  const chart = await page.evaluate(() => ui.model.resolved[[...ui.selection][0]]);
  expect(chart.source).toBe("plan");
  expect(chart.kind).toBe("area");
  expect(chart.labels).toEqual(["May", "Jun", "Jul", "Aug", "Sep"]);
  expect(chart.series[0].name).toBe("Net");
  expect(chart.series[0].values.every(n => n > 0)).toBe(true);
  await field(page, "Chart type").selectOption("pie");
  await page.getByText("Category colours",{exact:true}).click();
  await field(page,"Chart category").selectOption("Jul");
  await field(page,"Category colour").fill("#ffb178");
  await apply(page);
  expect(await page.evaluate(()=>ui.model.resolved[[...ui.selection][0]].colors)).toEqual({Jul:"#ffb178"});
});

test("edit a column format and a live trend with a reference to the figure itself",async({page})=>{
  await open(page,"ferry",["plan"]);
  await page.getByText("Column formats",{exact:true}).click();
  await field(page,"Format · Sales").selectOption("eur");
  await field(page,"Format · Net").selectOption("integer");
  await apply(page);
  expect(await page.evaluate(()=>ui.s.doc.blocks.find(b=>b.id==="plan").props.formats)).toEqual({Sales:"eur",Net:"integer"});
  await page.evaluate(()=>ui.select(["profit"]));
  await field(page,"Trend").selectOption("formula");
  await field(page,"Insert reference into Trend formula").selectOption("profit");
  const formula = field(page,"Trend formula");
  await expect(formula).toHaveValue("=profit");
  await formula.fill("=profit - 150000");
  await apply(page);
  expect(await page.evaluate(()=>ui.model.resolved.profit.trend)).toBe("down");
  await page.evaluate(()=>ui.s.edit([{action:"update",id:"fare",props:{value:11}}]));
  expect(await page.evaluate(()=>ui.model.resolved.profit.trend)).toBe("up");
  await page.evaluate(()=>ui.select(["plan"]));
  await page.getByText("Column formats",{exact:true}).click();
  await field(page,"Format · Sales").selectOption("");
  await apply(page);
  expect(await page.evaluate(()=>ui.s.doc.blocks.find(b=>b.id==="plan").props.formats)).toEqual({Net:"integer"});
});
