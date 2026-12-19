import assert from "node:assert/strict";
import { test } from "node:test";
import { calculate } from "../../site/canvas/js/calc.js";
import { copies, prepare } from "../../site/canvas/js/commands.js";
import { GALLERY, EXAMPLES } from "../../site/canvas/js/gallery.js";
import { fromExport, newDoc, toExport } from "../../site/canvas/js/model.js";

const open = id => fromExport(GALLERY.find(item => item.id === id));
const props = (doc, id) => doc.blocks.find(b => b.id === id).props;

function run(doc, controls = {}) {
  for (const [id, value] of Object.entries(controls)) props(doc, id).value = value;
  const model = calculate(fromExport(doc));
  assert.deepEqual({ ...model.errors }, {});
  return model;
}

test("gallery documents round-trip as ordinary, self-contained files", () => {
  assert.equal(new Set(GALLERY.map(item => item.id)).size, GALLERY.length);
  for (const item of GALLERY) {
    const doc = fromExport(item);
    const copy = fromExport(JSON.stringify(toExport(doc)));
    assert.deepEqual(copy, doc);
    const model = run(copy);
    for (const b of copy.blocks) {
      if (b.type === "image") {
        assert.match(b.props.src, /^data:image\/svg\+xml,/);
        assert.ok(b.props.alt);
      }
      if (b.type === "chart") {
        const { labels, series } = model.resolved[b.id];
        assert.ok(labels.length && series.length);
        assert.ok(series.every(s => s.values.length === labels.length && s.values.every(Number.isFinite)));
      }
      if (b.type === "control") {
        assert.ok(Object.values(model.deps).some(links => links.includes(b.id)), b.id + " has no effect");
        const p = b.props;
        const options = p.options || (p.kind === "toggle" ? [true, false] :
          Array.from({ length: 1 + (p.max - p.min) / p.step }, (_, i) => p.min + i * p.step));
        for (const value of options) run(structuredClone(copy), { [b.id]: value });
      }
    }
  }
});

test("the shared command path reconstructs every example and copies its data bindings", () => {
  for (const item of GALLERY) {
    const tx = prepare(newDoc(item.title), [
      { action: "theme", value: item.theme },
      ...item.blocks.map(b => ({ action: "add", ...b })),
      ...(item.threads || []).map(({ target, text, quote }) => ({ action: "comment", target, text, quote })),
    ], "agent");
    const original = open(item.id);
    assert.deepEqual(tx.doc.blocks, original.blocks);
    assert.deepEqual(tx.doc.theme, original.theme);
    assert.equal(tx.doc.threads.length, original.threads.length);
    const cloned = prepare(newDoc(), copies(tx.doc.blocks)).doc;
    const source = run(original), result = run(cloned);
    for (const [i, block] of cloned.blocks.entries()) {
      const sourceId = original.blocks[i].id;
      assert.deepEqual(result.values[block.id], source.values[sourceId]);
      if (block.type === "chart") assert.deepEqual(result.resolved[block.id].series, source.resolved[sourceId].series);
    }
  }
});

test("ferry caps each month, balances annual accounts and prices a crossing shock", () => {
  const doc = open("ferry");
  assert.equal(run(doc).values.profit, 122110);
  const { values, resolved } = run(doc, { fare: 11 });
  assert.equal(values.riders, 152325);
  assert.equal(values.profit, 214000);
  assert.equal(values.revenue - values.expenses, values.profit);
  assert.equal(values.revenue, values.riders * values.fare);
  assert.equal(resolved.season.series[1].values[6], 31 * 10 * 72);
  assert.equal(resolved.cashflow.series[0].values.reduce((sum, net) => sum + net), values.profit);
  assert.match(resolved.verdict.text, /Both targets met/);
  assert.equal(run(doc, { surcharge: true }).values.profit, values.profit - 365 * 10 * 35);
});

test("repair stages cumulatively fund the capabilities in the map", () => {
  const doc = open("repair");
  const map = props(doc, "capabilities");
  assert.deepEqual(map.nodes.map(n => n.label), props(doc, "ledger").rows.map(r => r[0]));
  for (const [stage, cost] of [["Foundation", 105], ["Pilot", 216], ["Follow-up", 240]]) {
    assert.equal(run(doc, { stage, budget: 240 }).values.headroom, 240 - cost);
  }
});

test("cover test reverses within every channel and equal weighting removes the reversal", () => {
  const doc = open("signal");
  const all = run(doc);
  assert.equal(all.values.inkRate, 440 / 5000);
  assert.equal(all.values.sunRate, 274 / 5000);
  assert.ok(all.values.balancedInk < all.values.balancedSun);
  assert.equal(props(doc, "rates").target, "channel");
  for (const channel of all.resolved.rates.labels) {
    const selected = run(doc, { channel });
    assert.ok(selected.values.sunRate > selected.values.inkRate);
    assert.deepEqual(selected.resolved.audience.labels, [channel]);
    assert.deepEqual(selected.resolved.rates.labels, all.resolved.rates.labels);
    assert.equal(selected.values.balancedInk, all.values.balancedInk);
  }
});

test("equal opposite waves cancel at every sample regardless of frequency", () => {
  const doc = open("waves");
  for (const frequency of [1, 3, 5]) {
    const { values, resolved } = run(doc, { frequency, phase: 180 });
    assert.equal(values.peak, 0);
    assert.ok(resolved.trace.series[2].values.every(v => v === 0));
  }
  assert.equal(run(doc, { phase: 0 }).values.peak, 2);
  assert.equal(run(doc, { phase: 180, strength: 50 }).values.peak, 0.5);
});

test("each journal frame has its own illustration, headline and editable passage", () => {
  const { blocks } = open("tide");
  const frames = blocks.filter(b => b.type === "group" && b.props.frame && !b.parent);
  assert.equal(frames.length, 4);
  for (const frame of frames) {
    const children = blocks.filter(b => b.parent === frame.id);
    assert.deepEqual(children.map(b => b.type).sort(), ["heading", "image", "text"]);
  }
});

test("the producer's cut fits exactly and the cue sheet follows the script", () => {
  const doc = open("air");
  for (const note of doc.threads) {
    const target = props(doc, note.target);
    if (note.quote) assert.ok(target.text.includes(note.quote));
  }
  assert.ok(doc.threads.some(t => !t.resolved && t.target === "middle"));
  const first = run(doc);
  assert.equal(first.values.runtime, 100.5);
  assert.equal(first.values.budget, 61);
  props(doc, "middle").text = "Mara watches for two circles in the corner of the screen. The first is a warning. At the second she switches projectors without losing a frame. Once, during a snowstorm, a room of children spotted the change and applauded. She laughed so hard she nearly missed the next one. Tomorrow the film arrives on a drive the size of her hand.";
  const cut = run(doc);
  assert.equal(cut.values.count, cut.values.budget);
  assert.equal(cut.values.runtime, 90);
  assert.equal(cut.resolved.cues.series[0].values.reduce((sum, seconds) => sum + seconds), 90);
  assert.equal(run(doc, { quiet: 5 }).values.runtime, 91);
  assert.equal(run(open("air")).values.count, 82); // untouched source
});

test("alternate endings forecast the exact result without editing the running script", () => {
  const doc = open("air");
  assert.equal(props(doc, "alternates").layout, "board");
  const cards = doc.blocks.filter(b => b.parent === "alternates");
  assert.deepEqual(cards.map(b => b.box.x), [0, 4, 8]);
  for (const { id } of cards) {
    const draft = structuredClone(doc);
    const forecast = run(draft).resolved[id + "_time"].text;
    props(draft, "closing").text = props(draft, id + "_copy").text;
    assert.ok(forecast.endsWith(run(draft).values.runtime + " s"));
  }
  const before = run(doc);
  props(doc, "usher_copy").text += " Two words.";
  const after = run(doc);
  assert.equal(after.values.runtime, before.values.runtime);
  assert.match(after.resolved.usher_time.text, /94 s$/);
  assert.equal(after.resolved.father_time.text, before.resolved.father_time.text);
});

// Each guide section starts with a different document. Keep their examples
// executable even when sections move or another worked example is added.
async function guideExamples(heading) {
  const {readFile}=await import("node:fs/promises");
  const guide=await readFile(new URL("../../docs/canvas/webmcp.md",import.meta.url),"utf8");
  const section=guide.split(/^## /m).find(text=>text.startsWith(heading));
  assert.ok(section,"Missing example section "+heading);
  return [...section.matchAll(/```json\s*([\s\S]*?)```/g)].map(m=>JSON.parse(m[1]));
}

test("the documented start page proposal runs against an ordinary My Ternlet import",async()=>{
  const [proposal]=await guideExamples("Build a connected page");
  const base=fromExport(EXAMPLES.find(item=>item.id==="my-ternlet"));
  const result=prepare(base,proposal.operations,"agent").doc;
  assert.equal(proposal.mode,"validate");
  assert.equal(props(result,"heading").eyebrow,"Studio   /   Copenhagen");
  assert.equal(props(result,"work").live.extra.action,"pin");
  assert.equal(props(result,"work").live.search,true);
  assert.deepEqual(fromExport(toExport(result)).blocks,result.blocks);
  run(result);
});

test("portable handoffs and public starter examples stay executable",async()=>{
  const {readFile}=await import("node:fs/promises");
  const doc = path=>readFile(new URL("../../docs/canvas/"+path,import.meta.url),"utf8");
  const ferry = fromExport(await doc("examples/island-line.json"));
  const train = fromExport(await doc("examples/night-trains.json"));
  const roast = fromExport(await doc("examples/harbour-roast.json"));
  const dispatch = fromExport(await doc("examples/northstar.json"));
  assert.equal(dispatch.blocks.length,34);
  assert.equal(run(dispatch).values.booked,319300);
  assert.match(run(dispatch).resolved.method.text,/€235,643/);
  assert.equal(run(dispatch,{volume:1.2,region:"APAC"}).values.net.toFixed(2),"98226.18");
  assert.equal(roast.blocks.length,45);
  assert.equal(run(roast).values.profit,30446.94);
  assert.equal(run(roast,{weekdays:true}).resolved.profit.trend,"down");
  assert.equal(run(ferry).values.profit,214000);
  assert.equal(run(ferry).values.gain,91890);
  assert.equal(run(train).values.ridersNeeded,275);
  assert.equal(run(train,{fare:73}).values.ridersNeeded,305);
  for (const artifact of [train,ferry]) {
    assert.equal(artifact.threads[0].resolved,true);
    assert.ok(artifact.threads[0].replies.length);
  }
  const batches=await guideExamples("Build a model in one batch");
  const first=prepare(newDoc(),batches[0].operations).doc;
  const second=prepare(first,batches[1].operations).doc;
  assert.equal(run(first).values.net,250);
  assert.equal(run(second).values.net,320);
});
