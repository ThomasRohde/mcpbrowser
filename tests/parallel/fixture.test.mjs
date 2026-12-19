import test from "node:test";
import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";
import { startFixture } from "./fixture.mjs";

const toolNames = ["browser_read_page", "browser_inspect_dom", "browser_capture_screenshot",
  "browser_save_custom_tools", "browser_get_page_info"];

async function setup(t) {
  const { ready, close } = await startFixture();
  t.after(close);
  const control = async (path = "state") => {
    const response = await fetch(`${ready.control}/${path}`, { method: path === "state" ? "GET" : "POST" });
    assert.equal(response.status, 200);
    return response.json();
  };
  async function until(predicate) {
    const timeout = Date.now() + 4000;
    while (Date.now() < timeout) {
      const current = await control();
      if (predicate(current)) return current;
      await delay(10);
    }
    assert.fail(`Timed out awaiting local fixture state ${JSON.stringify(await control())}`);
  }

  function conversation(index, tabId) {
    const url = ready.sites[index];
    const messages = [], names = [...toolNames];
    const model = `fixture-${tabId}`;
    return {
      messages, names, url, tabId,
      prompt(text) {
        messages.push({ role: "user", content: `[Ternlet active tab ${tabId}: "Page" (${url})]\n${text}` });
      },
      result(value) {
        const { id } = messages.at(-1).tool_calls[0];
        messages.push({ role: "tool", tool_call_id: id, content: typeof value === "string" ? value : JSON.stringify(value) });
      },
      async next(signal) {
        const response = await fetch(`${ready.baseUrl}/chat/completions`, {
          method: "POST", headers: { "content-type": "application/json" }, signal,
          body: JSON.stringify({ model, messages, tools: names.map(name => ({ type: "function", function: { name } })) }),
        });
        const body = await response.json();
        if (!response.ok) throw Error(`${response.status} ${body.error.message}`);
        const message = body.choices[0].message;
        messages.push(message);
        return message.tool_calls?.[0].function ?? message.content;
      },
    };
  }
  return { ready, control, until, conversation };
}

// This helper supplies synthetic results solely to test the local provider's
// state machine. Native execution must independently produce these results.
async function inspect(chat, title, marker) {
  assert.equal((await chat.next()).name, "browser_read_page");
  chat.result(`# ${title}\nURL: ${chat.url}\n${marker}`);
  assert.equal((await chat.next()).name, "browser_inspect_dom");
  chat.result({ title, origin: new URL(chat.url).origin, elements: [{ text: marker }] });
  assert.equal((await chat.next()).name, "browser_capture_screenshot");
  chat.result({ tabId: chat.tabId, path: `C:\\private-path\\tab${chat.tabId}-demo.png`, bytes: 1900 });
}

test("five static local origins, distinct icons, real links and isolated control requests", async t => {
  const { ready, control } = await setup(t);
  assert.equal(new Set([...ready.sites.map(url => new URL(url).origin), ready.control]).size, 6);
  const markers = ["NL-208", "TJ-042", "OPS-317", "HG-025", "SP-109"];
  const icons = new Set();
  for (const [i, url] of ready.sites.entries()) {
    const html = await (await fetch(url)).text();
    assert.ok(html.includes(`data-record="${markers[i]}"`));
    assert.doesNotMatch(html, /<script|https?:\/\/|modelContext/);
    const icon = await (await fetch(`${url}favicon.svg`)).text();
    assert.match(icon, /<svg/);
    icons.add(icon);
    assert.equal((await fetch(`${url}state`)).status, 404);
  }
  assert.equal(icons.size, 5);
  for (const detail of ["weekend", "museums"]) {
    assert.match(await (await fetch(`${ready.sites[3]}${detail}`)).text(), /HG-025/);
  }
  assert.equal((await fetch(`${ready.control}/release/A`, { method: "POST", headers: { origin: ready.sites[0] } })).status, 403);
  assert.equal((await fetch(`${ready.control}/state`, { headers: { authorization: "Bearer mock" } })).status, 403);
  assert.deepEqual((await control()).released, []);
  assert.deepEqual(await control("shutdown"), { stopped: true });
});

test("overlapping providers, independent release and cancellation while held", async t => {
  const { control, until, conversation } = await setup(t);
  const a = conversation(0, 7), b = conversation(1, 8), c = conversation(2, 9);
  const abort = new AbortController();
  a.prompt("Compare the departures and create a lookup tool");
  b.prompt("Summarize the field notes and create a lookup tool");
  c.prompt("Review the release [C:hold]");
  const cDone = c.next();
  await Promise.all([inspect(a, "Northline Rail", "NL-208"), inspect(b, "Tidepool Journal", "TJ-042")]);
  const aNext = a.next();
  const bDone = assert.rejects(b.next(abort.signal), { name: "AbortError" });
  const held = await until(s => s.waiting.length === 3);
  assert.deepEqual(held.waiting, ["A", "B", "C"]);
  assert.equal(held.maxWaiting, 3);
  assert.equal(held.sessions.A.screenshot.file, "tab7-demo.png");
  assert.doesNotMatch(JSON.stringify(held), /private-path|Compare the departures/);
  await control("release/C");
  assert.match(await cDone, /OPS-317/);
  abort.abort();
  await bDone;
  const after = await until(s => s.sessions.B.phase === "cancelled");
  assert.deepEqual(after.waiting, ["A"]);
  await control("release/A");
  const save = await aNext;
  assert.equal(save.name, "browser_save_custom_tools");
  const spec = JSON.parse(save.arguments).tools[0];
  assert.equal(spec.name, "read_a");
  assert.ok(spec.annotations.readOnlyHint && spec.code.includes("document.title"));
  a.result(`Saved 1 custom tool(s) for ${new URL(a.url).origin} (1 total): read_a.`);
  assert.equal((await a.next()).name, "browser_get_page_info");
  a.names.push("read_a");
  a.result({ tools: ["read_a"] });
  assert.equal((await a.next()).name, "read_a");
  a.result({ title: "Northline Rail", marker: "NL-208" });
  assert.match(await a.next(), /NL-208/);
  const completed = await control();
  assert.equal(completed.sessions.A.phase, "completed");
  assert.deepEqual(completed.sessions.A.checks, { page: true, dom: true, screenshot: true, saved: true, tool: true });
  assert.equal(completed.sessions.B.phase, "cancelled");
});

test("same-origin collision uses separate call IDs, different code and reports a stale save", async t => {
  const { control, until, conversation } = await setup(t);
  const first = conversation(0, 1), second = conversation(0, 2);
  first.prompt("Read the train number [A]");
  second.prompt("Add an alternative train lookup [E:same]");
  await Promise.all([first, second].map(chat => inspect(chat, "Northline Rail", "NL-208")));
  const replies = Promise.all([first.next(), second.next()]);
  await until(s => s.waiting.length === 2);
  await control("release/all");
  const [a, e] = (await replies).map(reply => JSON.parse(reply.arguments).tools[0]);
  assert.equal(a.name, e.name);
  assert.notEqual(a.code, e.code);
  assert.notEqual(first.messages.at(-1).tool_calls[0].id, second.messages.at(-1).tool_calls[0].id);
  second.result("Error: Tool changed during approval.");
  await second.next();
  const state = await control();
  assert.equal(state.sessions.E.phase, "rejected");
  assert.equal(state.sessions.E.reason, "conflict");
  assert.equal(state.sessions.A.phase, "saving");
  const reset = await control("reset/E");
  assert.ok(!reset.sessions.E && reset.sessions.A);
});

test("the latest user message selects each turn, with a controlled 429 retry", async t => {
  const { conversation, control } = await setup(t);
  const chat = conversation(1, 8);
  chat.prompt("A short check [B:quick]");
  assert.match(await chat.next(), /TJ-042/);
  chat.prompt("Try again [B:fail]");
  await assert.rejects(chat.next(), /429/);
  const retry = (await control()).sessions.B;
  assert.deepEqual(retry.contextMarkers, ["B"]);
  assert.ok(!JSON.stringify(retry).includes("A short check"));
  await control("recover/B");
  chat.prompt("Try again [B:fail]");
  assert.match(await chat.next(), /TJ-042/);
  chat.prompt("Read the notes [B]");
  assert.equal((await chat.next()).name, "browser_read_page");
  assert.deepEqual((await control()).runs.map(run => run.phase), ["completed", "failed", "completed", "reading"]);
  assert.deepEqual((await control("reset/all")).runs, []);
});

test("reset invalidates in-flight results without consuming another turn's reply", async t => {
  const { conversation, control, until } = await setup(t);
  const old = conversation(0, 3), current = conversation(0, 3);
  old.prompt("Compare services");
  assert.equal((await old.next()).name, "browser_read_page");
  await control("reset/A");
  current.prompt("Compare services");
  assert.equal((await current.next()).name, "browser_read_page");
  const reply = `URL: ${current.url}\nNL-208`;
  old.result(reply);
  await assert.rejects(old.next(), /409/);
  current.result(reply);
  assert.equal((await current.next()).name, "browser_inspect_dom");
  assert.equal((await control()).runs.length, 1);

  const held = conversation(4, 9);
  held.prompt("Hold a second [E:hold]");
  const reset = assert.rejects(held.next(), /409/);
  await until(s => s.waiting.includes("E"));
  await control("reset/E");
  await reset;
  assert.deepEqual((await control()).waiting, []);
});

test("mismatched page, DOM and screenshot prevent any proposal", async t => {
  const { conversation, control } = await setup(t);
  await control("release/all");
  for (const wrong of ["page", "dom", "screenshot"]) {
    const chat = conversation(1, 8);
    chat.prompt("Check the journal [B]");
    await chat.next();
    chat.result(`URL: ${chat.url}\n${wrong === "page" ? "NL-208" : "TJ-042"}`);
    if (wrong !== "page") {
      await chat.next();
      chat.result({ title: "Tidepool Journal", origin: new URL(chat.url).origin, marker: wrong === "dom" ? "NL-208" : "TJ-042" });
    }
    if (wrong === "screenshot") {
      await chat.next();
      chat.result({ tabId: 7, path: "tab7-test.png", bytes: 2000 });
    }
    await assert.rejects(chat.next(), /422/);
    const state = (await control()).sessions.B;
    assert.equal(state.phase, "failed");
    assert.equal(state.checks[wrong], false);
    assert.ok(!state.calls.includes("browser_save_custom_tools"));
  }
});
