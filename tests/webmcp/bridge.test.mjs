// Run with node --test tests/webmcp/bridge.test.mjs. Use the actual injected
// runtime with synthetic controls and a local stand-in for WebView2 messages.
import { strict as assert } from "node:assert";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../../crates/webmcp-bridge-js/src/bridge.js", import.meta.url), "utf8");
const tick = () => new Promise((resolve) => setImmediate(resolve));

function bridge(forms = []) {
  const messages = [];
  let send, options, changed;
  const document = {
    documentElement: {}, body: {},
    querySelector: () => null,
    querySelectorAll: () => forms,
  };
  class MutationObserver {
    constructor(callback) { changed = callback; }
    observe(_, value) { options = value; }
  }
  const navigator = {};
  const webview = {
    postMessage: (event) => messages.push(structuredClone(event)),
    addEventListener(_, callback) { send = (data) => callback({ data }); },
  };
  runInNewContext(source, {
    navigator, document, MutationObserver, queueMicrotask, performance, AbortController, DOMException,
    window: { chrome: { webview }, location: { origin: "https://fixture.test", href: "https://fixture.test/" } },
  });
  return {
    api: document.modelContext, navigator, send, messages,
    mutate: (attribute) => { if (options.attributeFilter.includes(attribute)) changed(); },
    tools: () => structuredClone(document.modelContext.getRegisteredTools()),
    invoke: (toolName, args = {}) => send({ type: "invokeTool", callId: "call", toolName, arguments: args }),
    cancel: () => send({ type: "cancelInvocation", callId: "call" }),
    results: () => messages.filter((event) => event.type === "invocationResult"),
  };
}

function control(name, type, extra = {}) {
  return {
    tagName: "INPUT", name, type, value: "private-marker", defaultValue: "",
    closest: () => null,
    matches(query) { return query === ":disabled" && !!this.disabled; },
    getAttribute(key) { return this[key] ?? null; },
    ...extra,
  };
}

function form(elements) {
  return {
    toolname: "search", method: "get", elements,
    querySelectorAll: () => elements,
    getAttribute(key) { return this[key] ?? null; },
    hasAttribute(key) { return key === "toolautosubmit"; },
  };
}

test("rescan keeps credentials and entered text out of tool metadata and hidden fields out of writes", async () => {
  const fields = [
    control("password", "password", { defaultValue: "private-marker" }),
    control("pin", "text", { autocomplete: "one-time-code" }),
    control("csrf", "hidden"), control("disabled", "text", { disabled: true }),
    control("query", "text"), control("note", "textarea", { tagName: "TEXTAREA" }),
    control("count", "number", { value: "42", defaultValue: "2", min: "", max: "" }),
    control("onlyOpen", "checkbox", { checked: false, defaultChecked: true }),
  ];
  const fixture = bridge([form(fields)]);
  fixture.send({ type: "refreshTools" });
  await tick();
  const [tool] = fixture.tools();
  assert.equal(tool.autoSubmit, false);
  assert.deepEqual(Object.keys(tool.inputSchema.properties), ["query", "note", "count", "onlyOpen"]);
  assert.equal(tool.inputSchema.properties.count.default, 2);
  assert.equal(tool.inputSchema.properties.onlyOpen.default, true);
  assert.ok(!JSON.stringify(fixture.messages).includes("private-marker"));
  fixture.invoke("search", { password: "unused", pin: "unused", csrf: "unused", disabled: "unused" });
  await tick();
  assert.equal(fixture.results()[0].ok, true);
  assert.deepEqual(fixture.results()[0].rawResult.filled, {});
  assert.ok(fields.slice(0, 4).every((el) => el.value === "private-marker"));
});

test("a form's read-only hint and schema track method, type and disabled changes", async () => {
  const input = control("query", "text");
  const page = form([input]);
  const fixture = bridge([page]);
  assert.equal(fixture.tools()[0].annotations.readOnlyHint, true);
  page.method = "post";
  fixture.mutate("method");
  await tick();
  assert.equal(fixture.tools()[0].annotations.readOnlyHint, false);
  input.disabled = true;
  fixture.mutate("disabled");
  await tick();
  assert.deepEqual(fixture.tools()[0].inputSchema.properties, {});
  input.disabled = false;
  input.type = "password";
  fixture.mutate("type");
  await tick();
  assert.equal(fixture.tools()[0].autoSubmit, false);
});

test("reusing an execute function keeps the new registration after the old grant ends", () => {
  const { api, tools } = bridge();
  const old = new AbortController();
  const latest = new AbortController();
  const tool = { name: "inspect", execute() {} };
  api.registerTool(tool, { signal: old.signal });
  api.registerTool(tool, { signal: latest.signal });
  old.abort();
  assert.equal(tools().length, 1);
  latest.abort();
  assert.equal(tools().length, 0);
});

test("cancelling while waiting for initialization never invokes the tool", async () => {
  const fixture = bridge();
  let release, calls = 0;
  fixture.api.waitForToolsUntil(new Promise((resolve) => { release = resolve; }));
  fixture.api.registerTool({ name: "submit", execute() { calls++; } });
  fixture.invoke("submit");
  fixture.cancel();
  await tick();
  assert.equal(fixture.results()[0].ok, false);
  release();
  await tick();
  assert.equal(calls, 0);
  assert.equal(fixture.results().length, 1);
});

test("a delayed call cannot run a replacement tool with the same name", async () => {
  const fixture = bridge();
  let release, calls = 0;
  fixture.api.waitForToolsUntil(new Promise((resolve) => { release = resolve; }));
  const execute = () => { calls++; };
  fixture.api.registerTool({ name: "read", annotations: { readOnlyHint: true }, execute });
  fixture.invoke("read");
  fixture.api.registerTool({ name: "read", annotations: { readOnlyHint: false }, execute });
  release();
  await tick();
  assert.equal(calls, 0);
  assert.equal(fixture.results().length, 1);
  assert.match(fixture.results()[0].error, /changed while waiting/);
});

test("a delayed form call survives rescans but not element, schema or method changes", async () => {
  for (const change of ["rescan", "replace", "schema", "method"]) {
    const forms = [form([control("password", "password")])];
    const fixture = bridge(forms);
    let release;
    fixture.api.waitForToolsUntil(new Promise((resolve) => { release = resolve; }));
    fixture.invoke("search");
    if (change === "replace") forms[0] = form([control("password", "password")]);
    if (change === "schema") forms[0].elements.push(control("note", "text"));
    if (change === "method") forms[0].method = "post";
    fixture.send({ type: "refreshTools" });
    release();
    await tick();
    assert.equal(fixture.results().length, 1);
    assert.equal(fixture.results()[0].ok, change === "rescan", change);
    if (change !== "rescan") assert.match(fixture.results()[0].error, /changed while waiting/);
  }
});

test("cancellation reports once even if the page ignores its signal and returns late", async () => {
  const fixture = bridge();
  let finish, signal;
  fixture.api.registerTool({
    name: "slow",
    execute(_, client) {
      signal = client.signal;
      return new Promise((resolve) => { finish = resolve; });
    },
  });
  fixture.invoke("slow");
  fixture.cancel();
  await tick();
  assert.equal(signal.aborted, true);
  assert.equal(fixture.results()[0].ok, false);
  finish("late result");
  await tick();
  assert.equal(fixture.results().length, 1);
});

test("live compatibility changes affect both discovery and dispatch", async () => {
  const fixture = bridge([form([control("name", "text")])]);
  let calls = 0;
  fixture.navigator.modelContext.registerTool({ name: "old", execute() { calls++; } });
  fixture.api.registerTool({ name: "modern", execute() {} });
  const enable = (enabled) => fixture.send({
    type: "updateConfig", enableDeclarativeForms: enabled, enableLegacyNavigatorCompat: enabled,
  });
  enable(false);
  assert.deepEqual(fixture.tools().map((t) => t.name), ["modern"]);
  fixture.invoke("old");
  await tick();
  assert.equal(fixture.results()[0].ok, false);
  assert.equal(calls, 0);
  enable(true);
  assert.deepEqual(fixture.tools().map((t) => t.name), ["modern", "old", "search"]);
});
