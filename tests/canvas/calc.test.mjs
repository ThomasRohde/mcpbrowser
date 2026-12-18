import assert from "node:assert/strict";
import { test } from "node:test";
import { calculate, parseData, remapProps } from "../../site/canvas/js/calc.js";

const block = (id, type, props) => ({ id, type, props });
const stat = (id, value, options = {}) => block(id, "stat", { value, ...options });
const input = (id, value) => block(id, "control", { value });
const table = (id, props) => block(id, "table", props);
const chart = (id, props) => block(id, "chart", props);
const run = (...blocks) => calculate({ blocks });
function check(source, expected) {
  const { errors, values } = run(stat("answer", "=" + source));
  assert.deepEqual({ ...errors }, {}, source);
  assert.equal(values.answer, expected, source);
}

test("a forward-referenced model updates values, visible text and chart without changing the source", () => {
  const blocks = [
    stat("profit", "=income - rent", { format: "usd", prefix: "Net ", suffix: " / mo" }),
    block("intro", "heading", { text: "Our {{units}} sales brought in {{ROUND(income)}}." }),
    block("note", "callout", { text: "{{IF(profit>0, 'Above', 'Below')}} target" }),
    chart("model", { series: [{ name: "Scenarios", values: ["=profit", "=profit-rent", 0], color: "#225577" }] }),
    stat("income", "=units * price", { format: "integer" }),
    input("units", 50), input("price", 13.75), input("rent", 500),
  ];
  const before = structuredClone(blocks);
  const a = run(...blocks);
  assert.deepEqual(blocks, before);
  assert.equal(a.values.income, 687.5);
  assert.equal(a.resolved.income.value, "688");
  assert.equal(a.resolved.profit.value, "Net $187.50 / mo");
  assert.equal(a.resolved.intro.text, "Our 50 sales brought in 688.");
  assert.equal(a.resolved.note.text, "Above target");
  assert.deepEqual(a.deps.profit, ["income", "rent"]);
  assert.deepEqual(a.deps.model, ["profit", "rent"]);
  assert.deepEqual(a.resolved.model.series, [{ name: "Scenarios", values: [187.5, -312.5, 0], color: "#225577" }]);
  blocks.at(-1).props.value = 700;
  const b = run(...blocks);
  assert.equal(b.values.profit, -12.5);
  assert.equal(b.resolved.note.text, "Below target");
  assert.equal(a.values.profit, 187.5);
});

test("numeric precedence, exponentiation, rounding, logs, trigonometry and laziness", () => {
  check("1 + 2 * 4 ^ 2 - 3", 30);
  check(" -2^2 + 2^-1  ", -3.5);
  check("2 ^ 3 ^ 2", 512);
  check("ABS(-2) % 3 + 0.1e2 + .75", 12.75);
  check("ROUND(-1.005, 2)", -1.01);
  check("ROUND(145.5, -1)", 150);
  check("round(sin(pi() / 2) + cos(0) + tan(0))", 2);
  check("sqrt(pow(4,2)) + floor(1.7) + ceil(0.1) + ln(exp(1)) + log10(100)", 9);
  check("IF(TRUE, 5, 1 / 0)", 5);
  check("IF(false, missing, null)", null);
  check("'O''Brien' == \"O'Brien\" AND NOT 0", true);
  check("AND(5 <> 0, '2026-03-01' < '2026-10-12', 6 >= 5)", true);
  check("true || unknown", true);
  check("false && 1 / 0", false);
  check("2 > 3 or 2 * 2 = 4 && !false", true);
  check("IF(OR(false, true), 'yes', 'no')", "yes");
});

test("typed inputs, stat literals, formatting and old documents in literal mode", () => {
  const out = run(
    input("active", true), input("period", "2026-01-03"), input("plan", "v2"),
    stat("income", "00010"), stat("price", "45.00"), stat("label", "2k"),
    stat("ratio", "=IF(active && period >= '2026-01-01' && plan == 'v2', price / 180, 0)", { format: "percent" }),
    stat("euros", "=ratio * 10000", { format: "eur" }),
    stat("units", "=ratio * 10000.22", { format: "number" }),
    stat("formulaText", "=price", { literal: true }),
    block("raw", "text", { literal: true, text: "{{price}}" }),
  );
  assert.equal(out.values.income, "00010");
  assert.equal(out.values.price, 45);
  assert.equal(out.resolved.price.value, "45.00");
  assert.equal(out.values.label, "2k");
  assert.equal(out.resolved.ratio.value, "25%");
  assert.equal(out.resolved.euros.value, "€2,500.00");
  assert.equal(out.resolved.units.value, "2,500.06");
  assert.equal(out.values.formulaText, "=price");
  assert.equal(out.resolved.raw.text, "{{price}}");
  assert.deepEqual(out.deps.raw, []);
});

test("typed columns, local name shadowing, projection, filters and chart provenance", () => {
  const base = table("tickets", {
    columns: ["Region", "Plan", "qty", "Unit cost"],
    rows: [
      ["North", "A", 3, 5], ["West", "B", 2, 4], ["North", "A", 6, 8],
      ["North", "C", 4, 8], ["North", "C", 0, 3],
    ],
    computed: [
      { name: "Gross", formula: "=qty * [Unit cost]" },
      { name: "Total", formula: "Gross - $qty" },
    ],
    filter: "region == 'All' || Region == region",
  });
  const view = table("selected", { source: "tickets", columns: ["Plan", "Total"], filter: "=qty > 0 && Total >= 0" });
  const chartProps = { source: "selected", x: "Plan", y: ["Total"], series: [{ color: "#af2031" }] };
  const out = run(
    view, input("region", "North"), input("qty", 1), base,
    stat("units", "=SUM(tickets.qty)"),
    stat("sum", "=SUM(selected.Total)"), stat("median", "=MEDIAN(selected.Total)"),
    stat("ticket", "=AT(tickets.[Unit cost], 2)"),
    stat("spread", "=MAX(selected.Total) - MIN(selected.Total)"),
    stat("split", "=AVERAGE(selected.Total) / MEAN(selected.Total)"),
    stat("count", "=COUNT(selected)"), stat("labels", "=COUNT(selected.Plan)"),
    chart("totals", { ...chartProps, aggregate: "sum", target: "region" }),
    chart("averages", { ...chartProps, aggregate: "mean" }),
    chart("counts", { source: "selected", x: "Plan", aggregate: "count" }),
    chart("raw", chartProps),
  );
  assert.deepEqual({ ...out.errors }, {});
  assert.deepEqual(out.deps.tickets, ["qty", "region"]);
  assert.deepEqual(out.deps.selected, ["tickets"]);
  assert.deepEqual(out.deps.totals, ["selected"]);
  assert.deepEqual(out.tables.selected, { columns: ["Plan", "Total"], rows: [["A", 14], ["A", 47], ["C", 31]], indices: [0, 2, 3] });
  assert.equal(out.values.units, 13);
  assert.equal(out.values.sum, 92);
  assert.equal(out.values.median, 31);
  assert.equal(out.values.ticket, 8);
  assert.equal(out.values.spread, 33);
  assert.equal(out.values.split, 1);
  assert.equal(out.values.count, 3);
  assert.equal(out.values.labels, 3);
  assert.deepEqual(out.resolved.totals.labels, ["A", "C"]);
  assert.deepEqual(out.resolved.totals.series, [{ name: "Total", values: [61, 31], color: "#af2031" }]);
  assert.deepEqual(out.resolved.totals.sourceIndices, [[0, 2], [3]]);
  assert.deepEqual(out.resolved.averages.series[0].values, [30.5, 31]);
  assert.deepEqual(out.resolved.counts.series, [{ name: "Count", values: [2, 1] }]);
  assert.deepEqual(out.resolved.raw.series[0].values, [14, 47, 31]);
  assert.deepEqual(out.resolved.raw.sourceIndices, [[0], [2], [3]]);
});

test("empty rows, blank aggregates and a word budget over a human-authored script", () => {
  const out = run(
    block("script", "text", { text: " The  night\nis {{tone}}. " }), input("tone", "deep blue"),
    table("notes", { columns: ["Note", "N"], rows: [["before launch", 8], [null, ""], ["after", 2], ["", null]] }),
    table("empty", { source: "notes", filter: "false" }),
    stat("words", "=WORDS(script) + WORDS(notes.Note)"),
    stat("total", "=SUM(empty.N)"), stat("mean", "=AVERAGE(empty.N)"),
    stat("median", "=MEDIAN(notes.N)"), stat("n", "=COUNT(notes.Note)"),
    stat("missing", "=AT(notes.Note, 0)"),
  );
  assert.equal(out.values.words, 8);
  assert.equal(out.values.total, 0);
  assert.equal(out.values.n, 2);
  assert.equal(out.values.median, 5);
  assert.match(out.errors.mean, /at least one/);
  assert.match(out.errors.missing, /existing row/);
});

test("copying a composition rewrites identifiers, never quoted words, static text or column names", () => {
  const map = { a: "sum-a", data: "data2", A: "newValue", f: "f2", date: "when" };
  assert.deepEqual(remapProps("stat", { value: "=IF(a>0,SUM(data.A), 'a')" }, map), { value: "=IF([sum-a]>0,SUM(data2.A), 'a')" });
  assert.equal(remapProps("text", { text: "a {{ a + A }} {{ f }} {{'a'}}" }, map).text, "a {{ [sum-a] + newValue }} {{ f2 }} {{'a'}}");
  assert.equal(remapProps("text", { text: "{{a}}", literal: true }, map).text, "{{a}}");
  assert.equal(remapProps("stat", { value: "=unfinished(a +" }, map).value, "=unfinished(a +");
  const p = { source: "data", columns: ["A"], computed: [{ name: "date", formula: "a + A + $a" }], filter: " = date != f" };
  const copy = remapProps("table", p, map, ["a", "A"]);
  assert.deepEqual(copy, { ...p, source: "data2", computed: [{ name: "date", formula: "a + A + $[sum-a]" }], filter: " = date != f2" });
  assert.equal(p.computed[0].formula, "a + A + $a");
  assert.deepEqual(remapProps("chart", { source: "data", target: "f", series: [{ values: ["=a", 9] }] }, map),
    { source: "data2", target: "f2", series: [{ values: ["=[sum-a]", 9] }] });
});

test("cycles, malformed rows and untrusted formulas produce local, actionable errors", () => {
  const out = run(
    stat("a", "=b"), stat("b", "=a"),
    table("orders", { columns: ["Amount"], rows: [[5], [0]], computed: [{ name: "Unit", formula: "1/Amount" }] }),
    stat("total", "=SUM(orders.Unit)"),
    table("self", { source: "self" }),
    table("ambiguous", { columns: ["a", "a"], rows: [[1, 2]] }), stat("test", "=SUM(ambiguous.a)"),
    stat("bad", "=unknown * 4"), stat("unknownFn", "=fetch('example')"),
    stat("member", "=constructor.constructor('return 42')()"),
    stat("global", "=Math.sin(1)"), stat("sideEffect", "=5;alert(1)"),
    stat("infinite", "=1e999"), stat("domain", "=sqrt(-1)"), stat("overflow", "=1e308*10"),
    stat("safe", "=6 * 7"),
  );
  assert.equal(out.values.safe, 42);
  assert.match(out.errors.a, /Circular reference.*a → b → a/);
  assert.match(out.errors.self, /Circular reference/);
  assert.match(out.errors.orders, /Row 2.*Division by zero/);
  assert.match(out.errors.total, /orders: Row 2/);
  assert.match(out.errors.test, /occurs twice/);
  assert.match(out.errors.bad, /Unknown input/);
  assert.match(out.errors.unknownFn, /Unknown function/);
  for (const id of ["member", "global", "sideEffect", "infinite", "domain", "overflow"]) assert.ok(out.errors[id], id);
});

test("reserved JS object keys and escaped names remain inert ids and columns", () => {
  const t = parseData('[{"__proto__":8,"constructor":7,"toString":1},{"constructor":0,"a]b":5}]', "json");
  assert.deepEqual(t.rows[1], [null, 0, null, 5]);
  const out = run(table("constructor", t), input("__proto__", 3), input("true", 4), input("x-y", 9),
    stat("toString", "=__proto__ + [true] + [x-y] + SUM(constructor.__proto__) + SUM(constructor.[a]]b])"));
  assert.deepEqual({ ...out.errors }, {});
  assert.equal(out.values.toString, 29);
  assert.equal(out.values.__proto__, 3);
  assert.equal(JSON.parse(JSON.stringify(out)).values.__proto__, 3);
  assert.equal(Object.getPrototypeOf(out.values), null);
});

test("CSV/TSV and JSON keep types, leading zeros, quotes, line breaks and formula-like text", () => {
  const csv = '\uFEFFcode,price,item,notes,flag\r\n\r\n0001,12.5,"Smith, A.","a""b\r\nc",TRUE\r\n0002,2e2,=profit,,false\r\n';
  assert.deepEqual(parseData(csv), {
    columns: ["code", "price", "item", "notes", "flag"],
    rows: [["0001", 12.5, "Smith, A.", 'a"b\r\nc', true], ["0002", 200, "=profit", null, false]],
  });
  assert.deepEqual(parseData("A,B,C\n,,\n10000000000000001,030,").rows, [[null, null, null], ["10000000000000001", "030", null]]);
  assert.deepEqual(parseData("A\tB\n5\t6", "tsv").rows, [[5, 6]]);
  const data = { columns: ["A", "B"], rows: [["1", null], [2, true]] };
  assert.deepEqual(parseData(JSON.stringify(data), "json"), data);
  assert.deepEqual(parseData(JSON.stringify([data.columns, ...data.rows])), data);
  assert.deepEqual(parseData('[{"A":"1"},{"A":2,"B":true}]'), data);
});

test("data import refuses malformed or oversized inputs with a meaningful message", () => {
  for (const [source, expected] of [
    ["", /header/], ["A,\n1,2", /column 2/], ["A, A \n1,2", /unique/],
    ["A,B\n1", /Record 2/], ['A,B\n"a,x', /Unclosed/], ['A\n"a"x', /after/], ['A\nx"a"', /Unexpected quote/],
    ["{bad}", /Invalid JSON/], ['[{"id":{"x":1}}]', /nested/], ['[["id"],[]]', /Row 1/],
    ['[{"a":1},null]', /object per row/], ['[{"a":1e999}]', /nonfinite/],
    ["A\n" + "1\n".repeat(10001), /10000 rows/], ["1,".repeat(128) + "2", /128 columns/],
    ["A,".repeat(15) + "B\n" + ("1,".repeat(15) + "2\n").repeat(10000), /150000 cells/],
  ]) assert.throws(() => parseData(source), expected);
});

test("10k rows recalculate shared denominators, retain original indices and cap chart points", () => {
  const data = table("sales", {
    columns: ["Day", "price"], rows: Array.from({ length: 10000 }, (_, i) => [i % 7, 10]),
  });
  const shares = table("shares", {
    source: "sales", computed: [{ name: "Share", formula: "price / SUM(sales.price)" }], filter: "Day > 4",
  });
  const out = run(data, shares, stat("share", "=ROUND(SUM(shares.Share), 4)"),
    chart("raw", { source: "sales", x: "Day", y: ["price"] }),
    chart("summary", { source: "sales", x: "Day", y: ["price"], aggregate: "sum" }));
  assert.match(out.errors.raw, /1000 chart points/);
  assert.equal(out.values.share, 0.2856);
  assert.equal(out.tables.shares.indices.at(-1), 9995);
  assert.deepEqual(out.resolved.summary.series[0].values, [14290, 14290, 14290, 14290, 14280, 14280, 14280]);
  assert.equal(out.resolved.summary.sourceIndices.at(-1).length, 1428);
});

test("work limits, nesting limits and dependency depth protect independent blocks", () => {
  const out = run(
    stat("long", "=" + " ".repeat(2049) + "7"),
    stat("tokens", "=" + "1+".repeat(260) + "1"),
    stat("deep", "=" + "(".repeat(60) + "1" + ")".repeat(60)),
    block("many", "text", { text: "{{1}}".repeat(129) }),
    block("huge", "text", { text: "x".repeat(1000) }),
    block("repeat", "text", { text: "{{huge}}".repeat(100) }),
    ...Array.from({ length: 120 }, (_, i) => stat("s" + i, "=s" + (i + 1))),
    table("table", { columns: ["N"], rows: Array.from({ length: 10000 }, () => [2]) }),
    table("costly", { source: "table", computed: [{ name: "M", formula: "SUM(N, table.N)" }] }),
    stat("literal", "8"),
  );
  assert.match(out.errors.long, /2,048/);
  assert.match(out.errors.tokens, /complex/);
  assert.match(out.errors.deep, /nested/);
  assert.match(out.errors.many, /128/);
  assert.match(out.errors.repeat, /too much text/);
  assert.match(out.errors.s95, /too deep/);
  assert.match(out.errors.costly, /Calculation limit/);
  assert.equal(out.values.literal, 8);
});

test("FORMAT returns text without changing its input, MATCH and AT follow the first largest visible order",()=>{
  check("FORMAT(48262.5,'eur')","€48,262.50");
  check("FORMAT(319300,'USD',0)","$319,300");
  check("FORMAT(0.975,'percent',2)","97.50%");
  check("FORMAT(1010,'number',1)","1,010.0");
  const orders = table("orders",{columns:["Product","Revenue"],rows:[["One",900],["Two",3000],["Three",3000]]});
  const selection=table("view",{source:"orders",filter:"Revenue > 1000"});
  const best = block("win","callout",{text:"{{AT(view.Product,MATCH(MAX(view.Revenue),view.Revenue))}} · {{FORMAT(MAX(view.Revenue),'eur')}}"});
  const total=stat("total","=SUM(orders.Revenue)");
  const model=run(orders,selection,best,total);
  assert.equal(model.resolved.win.text,"Two · €3,000.00");
  assert.equal(model.values.total,6900);
  orders.props.rows[0][1]=10000;
  assert.equal(run(orders,selection,best).resolved.win.text,"One · €10,000.00");
  for (const [expression,reason] of [
    ["FORMAT(1, 'fancy')",/FORMAT expects/],["FORMAT(1, 'usd', 13)",/digits/],
    ["FORMAT(1, 'usd', 1.5)",/digits/],["FORMAT('word','usd')",/number/],
    ["MATCH(3, '3')",/column/],["MATCH('3000',orders.Revenue)",/no exact match/],
  ]) assert.match(run(orders,stat("bad","="+expression)).errors.bad,reason);
});
