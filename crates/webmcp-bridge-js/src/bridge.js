(() => {
  "use strict";

  if (window.__MCPBROWSER_BRIDGE_INSTALLED__) {
    return;
  }
  window.__MCPBROWSER_BRIDGE_INSTALLED__ = true;

  const initialConfig = Object.assign(
    {
      enableLegacyNavigatorCompat: true,
      enableDeclarativeForms: true,
      enableNativeWebmcpFlag: false,
    },
    window.__MCPBROWSER_INITIAL_CONFIG__ || {}
  );

  const state = {
    config: {
      enableLegacyNavigatorCompat: !!initialConfig.enableLegacyNavigatorCompat,
      enableDeclarativeForms: !!initialConfig.enableDeclarativeForms,
    },
    imperativeTools: new Map(), // name -> { descriptor, execute, source }
    declarativeTools: new Map(), // name -> { descriptor, form }
    inFlightCalls: new Map(), // callId -> AbortController
    pendingWaitPromises: new Set(),
    scanScheduled: false,
    snapshotScheduled: false,
    hasSiteToolsControl: false,
  };

  function postToHost(payload) {
    try {
      if (
        window.chrome &&
        window.chrome.webview &&
        typeof window.chrome.webview.postMessage === "function"
      ) {
        window.chrome.webview.postMessage(payload);
      }
    } catch (err) {
      // Ignore postMessage failures during unload
    }
  }

  function emitTrace(kind, summary, detail) {
    postToHost({
      type: "trace",
      kind,
      summary,
      detail: detail === undefined ? null : detail,
    });
  }

  function currentOrigin() {
    try {
      return window.location.origin || "null";
    } catch {
      return "null";
    }
  }

  function currentUrl() {
    try {
      return window.location.href || "about:blank";
    } catch {
      return "about:blank";
    }
  }

  function normalizeAnnotations(raw) {
    if (!raw || typeof raw !== "object") return {};
    const out = {};
    if (typeof raw.title === "string") out.title = raw.title;
    if (typeof raw.readOnlyHint === "boolean") out.readOnlyHint = raw.readOnlyHint;
    if (typeof raw.destructiveHint === "boolean") out.destructiveHint = raw.destructiveHint;
    if (typeof raw.idempotentHint === "boolean") out.idempotentHint = raw.idempotentHint;
    if (typeof raw.openWorldHint === "boolean") out.openWorldHint = raw.openWorldHint;
    return out;
  }

  function safeCloneJson(val) {
    if (val === undefined) return null;
    try {
      return JSON.parse(JSON.stringify(val));
    } catch {
      return String(val);
    }
  }

  function collectAllTools() {
    const list = [];
    for (const entry of state.imperativeTools.values()) {
      list.push(entry.descriptor);
    }
    if (state.config.enableDeclarativeForms) {
      for (const entry of state.declarativeTools.values()) {
        if (!state.imperativeTools.has(entry.descriptor.name)) {
          list.push(entry.descriptor);
        }
      }
    }
    list.sort((a, b) => a.name.localeCompare(b.name));
    return list;
  }

  function emitToolsSnapshot() {
    // A grant can register dozens of tools synchronously. Advertise the final
    // set once, not every partial list. The live registry changes immediately.
    if (state.snapshotScheduled) return;
    state.snapshotScheduled = true;
    queueMicrotask(() => {
      state.snapshotScheduled = false;
      postToHost({
        type: "toolsSnapshot",
        url: currentUrl(),
        origin: currentOrigin(),
        tools: collectAllTools(),
        hasSiteToolsControl: state.hasSiteToolsControl,
      });
    });
  }

  // This is a discovery hint only. Never copy page text into agent instructions,
  // activate a control, or treat a matching button as evidence of permission.
  function scanSiteToolsControl() {
    const button = document.querySelector(
      'button[aria-label="Manage site tools" i], button[aria-label="Enable site tools" i], ' +
      'button[aria-label="Site tools" i], button[aria-label="Enable WebMCP" i]'
    );
    const present = !!button && !button.closest('[hidden], [aria-hidden="true"]');
    if (state.hasSiteToolsControl !== present) {
      state.hasSiteToolsControl = present;
      emitToolsSnapshot();
    }
  }

  function registerImperativeTool(rawDescriptor, options, source) {
    if (!rawDescriptor || typeof rawDescriptor !== "object") {
      throw new TypeError("WebMCP registerTool requires a tool descriptor object.");
    }
    const name = typeof rawDescriptor.name === "string" ? rawDescriptor.name.trim() : "";
    if (!name) {
      throw new TypeError("WebMCP tool descriptor requires a non-empty string 'name'.");
    }
    const description =
      typeof rawDescriptor.description === "string" ? rawDescriptor.description : "";
    const execute = rawDescriptor.execute;
    if (typeof execute !== "function") {
      throw new TypeError(`WebMCP tool '${name}' requires an 'execute' function.`);
    }

    const signal = options && options.signal ? options.signal : null;
    if (signal && signal.aborted) {
      emitTrace("toolUnregistered", `Skipped already-aborted tool '${name}'`, { name });
      return;
    }

    const inputSchema =
      rawDescriptor.inputSchema && typeof rawDescriptor.inputSchema === "object"
        ? safeCloneJson(rawDescriptor.inputSchema)
        : { type: "object", properties: {} };

    const outputSchema =
      rawDescriptor.outputSchema && typeof rawDescriptor.outputSchema === "object"
        ? safeCloneJson(rawDescriptor.outputSchema)
        : null;

    const descriptor = {
      name,
      description,
      inputSchema,
      outputSchema,
      annotations: normalizeAnnotations(rawDescriptor.annotations),
      source,
      autoSubmit: false,
      origin: currentOrigin(),
    };

    state.imperativeTools.set(name, { descriptor, execute, source });
    emitTrace("toolRegistered", `Registered '${name}' (${source})`, {
      name,
      source,
      readOnlyHint: descriptor.annotations.readOnlyHint ?? null,
    });
    emitToolsSnapshot();

    if (signal && typeof signal.addEventListener === "function") {
      const onAbort = () => {
        const current = state.imperativeTools.get(name);
        if (current && current.execute === execute) {
          state.imperativeTools.delete(name);
          emitTrace("toolUnregistered", `Unregistered '${name}' via AbortSignal`, { name });
          emitToolsSnapshot();
        }
      };
      signal.addEventListener("abort", onAbort, { once: true });
    }
  }

  function unregisterImperativeTool(name, reason) {
    if (typeof name !== "string") return false;
    const existed = state.imperativeTools.delete(name);
    if (existed) {
      emitTrace("toolUnregistered", `Unregistered '${name}' (${reason})`, { name, reason });
      emitToolsSnapshot();
    }
    return existed;
  }

  // --- Declarative HTML <form toolname="..."> support ---

  function findLabelText(form, el) {
    const paramDesc = el.getAttribute("toolparamdescription");
    if (paramDesc && paramDesc.trim()) return paramDesc.trim();

    if (el.id) {
      const lbl = form.querySelector(`label[for="${CSS.escape(el.id)}"]`);
      if (lbl && lbl.textContent && lbl.textContent.trim()) {
        return lbl.textContent.trim();
      }
    }
    const parentLabel = el.closest("label");
    if (parentLabel && parentLabel.textContent && parentLabel.textContent.trim()) {
      return parentLabel.textContent.trim();
    }
    const aria = el.getAttribute("aria-label") || el.getAttribute("aria-description");
    if (aria && aria.trim()) return aria.trim();
    if (el.placeholder && el.placeholder.trim()) return el.placeholder.trim();
    if (el.title && el.title.trim()) return el.title.trim();
    return "";
  }

  function compileFormSchema(form) {
    const properties = {};
    const required = [];
    const radioGroups = new Map();

    const controls = form.querySelectorAll("input, select, textarea");
    for (const el of controls) {
      const fieldName = el.getAttribute("name");
      if (!fieldName) continue;
      if (el.disabled) continue;

      const tag = el.tagName.toLowerCase();
      const inputType = (el.getAttribute("type") || "text").toLowerCase();

      if (
        tag === "input" &&
        ["submit", "button", "reset", "image", "file", "hidden"].includes(inputType)
      ) {
        continue;
      }

      if (tag === "input" && inputType === "radio") {
        if (!radioGroups.has(fieldName)) {
          radioGroups.set(fieldName, {
            values: [],
            description: findLabelText(form, el),
            required: false,
            defaultValue: null,
          });
        }
        const grp = radioGroups.get(fieldName);
        if (el.value) grp.values.push(el.value);
        if (el.required) grp.required = true;
        if (el.checked) grp.defaultValue = el.value;
        continue;
      }

      const prop = {};
      const desc = findLabelText(form, el);
      if (desc) prop.description = desc;

      if (tag === "select") {
        prop.type = "string";
        const opts = Array.from(el.options)
          .map((o) => o.value)
          .filter((v) => v !== "");
        if (opts.length > 0) prop.enum = opts;
        if (el.value) prop.default = el.value;
      } else if (tag === "textarea") {
        prop.type = "string";
        if (el.value) prop.default = el.value;
      } else if (inputType === "checkbox") {
        prop.type = "boolean";
        prop.default = !!el.checked;
      } else if (inputType === "number" || inputType === "range") {
        prop.type = "number";
        if (el.min !== "") prop.minimum = Number(el.min);
        if (el.max !== "") prop.maximum = Number(el.max);
        if (el.value !== "") prop.default = Number(el.value);
      } else {
        prop.type = "string";
        if (el.value !== "") prop.default = el.value;
      }

      properties[fieldName] = prop;
      if (el.required && !required.includes(fieldName)) {
        required.push(fieldName);
      }
    }

    for (const [fieldName, grp] of radioGroups.entries()) {
      const prop = { type: "string" };
      if (grp.description) prop.description = grp.description;
      if (grp.values.length > 0) prop.enum = grp.values;
      if (grp.defaultValue !== null) prop.default = grp.defaultValue;
      properties[fieldName] = prop;
      if (grp.required && !required.includes(fieldName)) {
        required.push(fieldName);
      }
    }

    const schema = { type: "object", properties };
    if (required.length > 0) schema.required = required;
    return schema;
  }

  function scanDeclarativeForms() {
    if (!state.config.enableDeclarativeForms || !document.body) {
      return;
    }

    const forms = document.querySelectorAll("form[toolname]");
    const nextMap = new Map();

    for (const form of forms) {
      const name = (form.getAttribute("toolname") || "").trim();
      if (!name) continue;
      const description = (form.getAttribute("tooldescription") || "").trim();
      const autoSubmit = form.hasAttribute("toolautosubmit");
      const descriptor = {
        name,
        description,
        inputSchema: compileFormSchema(form),
        outputSchema: null,
        annotations: {
          readOnlyHint: (form.getAttribute("method") || "get").toLowerCase() === "get",
        },
        source: "declarativeForm",
        autoSubmit,
        origin: currentOrigin(),
      };
      nextMap.set(name, { descriptor, form });
    }

    const prevNames = Array.from(state.declarativeTools.keys()).sort().join("|");
    const nextNames = Array.from(nextMap.keys()).sort().join("|");
    const prevJson = JSON.stringify(
      Array.from(state.declarativeTools.values()).map((v) => v.descriptor)
    );
    const nextJson = JSON.stringify(
      Array.from(nextMap.values()).map((v) => v.descriptor)
    );

    state.declarativeTools = nextMap;

    if (prevJson !== nextJson) {
      if (prevNames !== nextNames) {
        emitTrace(
          "declarativeScan",
          `Discovered ${nextMap.size} declarative form tool(s)`,
          { names: Array.from(nextMap.keys()) }
        );
      }
      emitToolsSnapshot();
    }
  }

  function scheduleDeclarativeScan() {
    if (state.scanScheduled) return;
    state.scanScheduled = true;
    queueMicrotask(() => {
      state.scanScheduled = false;
      scanSiteToolsControl();
      scanDeclarativeForms();
    });
  }

  function setControlValue(el, value) {
    const tag = el.tagName.toLowerCase();
    const type = (el.getAttribute("type") || "text").toLowerCase();

    if (tag === "input" && type === "checkbox") {
      el.checked = Boolean(value);
      el.dispatchEvent(new Event("input", { bubbles: true }));
      el.dispatchEvent(new Event("change", { bubbles: true }));
      return;
    }

    if (tag === "input" && type === "radio") {
      el.checked = String(el.value) === String(value);
      if (el.checked) {
        el.dispatchEvent(new Event("input", { bubbles: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
      }
      return;
    }

    const strVal = value === null || value === undefined ? "" : String(value);
    const proto =
      tag === "textarea"
        ? HTMLTextAreaElement.prototype
        : tag === "select"
        ? HTMLSelectElement.prototype
        : HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
    if (setter) {
      setter.call(el, strVal);
    } else {
      el.value = strVal;
    }
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }

  async function executeDeclarativeForm(entry, args) {
    const { form, descriptor } = entry;
    const filled = {};

    if (args && typeof args === "object") {
      for (const [key, val] of Object.entries(args)) {
        const matches = form.querySelectorAll(`[name="${CSS.escape(key)}"]`);
        if (matches.length === 0) continue;
        for (const el of matches) {
          setControlValue(el, val);
        }
        filled[key] = val;
      }
    }

    try {
      form.scrollIntoView({ behavior: "smooth", block: "center" });
    } catch {
      // Ignore scroll errors
    }

    if (!descriptor.autoSubmit) {
      return {
        status: "prefilled",
        autoSubmitted: false,
        message: `Form '${descriptor.name}' has been populated. Waiting for human submission (toolautosubmit not set).`,
        filled,
      };
    }

    let responsePromise = null;
    const submitEvent = new Event("submit", { bubbles: true, cancelable: true });
    Object.defineProperty(submitEvent, "agentInvoked", {
      value: true,
      enumerable: true,
    });
    Object.defineProperty(submitEvent, "respondWith", {
      value: (promiseOrValue) => {
        responsePromise = Promise.resolve(promiseOrValue);
      },
      enumerable: true,
    });

    const notPrevented = form.dispatchEvent(submitEvent);

    if (responsePromise) {
      return await responsePromise;
    }

    if (notPrevented) {
      // Fall back to standard form submit if no listener prevented default or called respondWith
      try {
        form.submit();
      } catch {
        // Ignore if blocked
      }
      return {
        status: "submitted",
        autoSubmitted: true,
        filled,
      };
    }

    return {
      status: "handled",
      autoSubmitted: true,
      filled,
    };
  }

  // --- Result normalization ---

  function normalizeResult(raw) {
    if (raw && typeof raw === "object" && Array.isArray(raw.content)) {
      const blocks = [];
      for (const item of raw.content) {
        if (item && item.type === "text" && typeof item.text === "string") {
          blocks.push({ type: "text", text: item.text });
        } else if (item && item.type === "json") {
          blocks.push({ type: "json", data: safeCloneJson(item.data) });
        } else {
          blocks.push({ type: "json", data: safeCloneJson(item) });
        }
      }
      return { content: blocks, rawResult: safeCloneJson(raw) };
    }

    if (typeof raw === "string") {
      return {
        content: [{ type: "text", text: raw }],
        rawResult: raw,
      };
    }

    const cloned = safeCloneJson(raw);
    return {
      content: [
        {
          type: "text",
          text: typeof cloned === "string" ? cloned : JSON.stringify(cloned, null, 2),
        },
      ],
      rawResult: cloned,
    };
  }

  // --- Tool Invocation Dispatcher ---

  async function handleInvokeTool(callId, toolName, args) {
    const start = performance.now();
    emitTrace("invocationStart", `Calling '${toolName}'`, { callId, toolName, arguments: args });

    if (state.pendingWaitPromises.size > 0) {
      await Promise.allSettled(Array.from(state.pendingWaitPromises));
    }

    const abortController = new AbortController();
    state.inFlightCalls.set(callId, abortController);

    try {
      const imp = state.imperativeTools.get(toolName);
      if (imp) {
        const client = {
          signal: abortController.signal,
          requestUserInteraction: async (callback, message) => {
            if (typeof callback !== "function") {
              throw new TypeError("requestUserInteraction requires a callback function.");
            }
            postToHost({
              type: "userInteractionRequested",
              callId,
              toolName,
              message: typeof message === "string" ? message : null,
            });
            emitTrace("userInteraction", `Tool '${toolName}' requested user interaction`, {
              callId,
              toolName,
            });
            try {
              return await callback();
            } finally {
              postToHost({
                type: "userInteractionCompleted",
                callId,
                toolName,
              });
            }
          },
        };

        const raw = await imp.execute(args || {}, client);
        const { content, rawResult } = normalizeResult(raw);
        const durationMs = Math.round(performance.now() - start);
        postToHost({
          type: "invocationResult",
          callId,
          toolName,
          ok: true,
          content,
          rawResult,
          error: null,
          durationMs,
        });
        return;
      }

      if (state.config.enableDeclarativeForms && state.declarativeTools.has(toolName)) {
        const decl = state.declarativeTools.get(toolName);
        const raw = await executeDeclarativeForm(decl, args || {});
        const { content, rawResult } = normalizeResult(raw);
        const durationMs = Math.round(performance.now() - start);
        postToHost({
          type: "invocationResult",
          callId,
          toolName,
          ok: true,
          content,
          rawResult,
          error: null,
          durationMs,
        });
        return;
      }

      throw new Error(`WebMCP tool '${toolName}' is not registered on the active page.`);
    } catch (err) {
      const durationMs = Math.round(performance.now() - start);
      const errMsg = err instanceof Error ? err.message : String(err);
      postToHost({
        type: "invocationResult",
        callId,
        toolName,
        ok: false,
        content: [{ type: "text", text: `Error: ${errMsg}` }],
        rawResult: null,
        error: errMsg,
        durationMs,
      });
    } finally {
      state.inFlightCalls.delete(callId);
    }
  }

  // --- Install document.modelContext (Current W3C Draft) ---

  const nativeDocumentModelContext = !!document.modelContext;
  const nativeNavigatorModelContext = !!navigator.modelContext;

  const documentModelContext = {
    registerTool(descriptor, options) {
      registerImperativeTool(descriptor, options, "imperativeDocument");
    },
    unregisterTool(name) {
      return unregisterImperativeTool(name, "document.unregisterTool");
    },
    waitForToolsUntil(promise) {
      if (!promise || typeof promise.then !== "function") {
        return;
      }
      emitTrace("waitForTools", "Page registered async tool loading promise", null);
      const tracked = Promise.resolve(promise).finally(() => {
        state.pendingWaitPromises.delete(tracked);
        emitToolsSnapshot();
      });
      state.pendingWaitPromises.add(tracked);
    },
    getRegisteredTools() {
      return collectAllTools();
    },
  };

  try {
    Object.defineProperty(document, "modelContext", {
      value: documentModelContext,
      configurable: true,
      writable: false,
      enumerable: true,
    });
  } catch {
    // If native non-configurable property exists, leave native intact
  }

  // --- Install navigator.modelContext (Legacy Compat Layer) ---

  const navigatorModelContext = {
    registerTool(descriptor, options) {
      registerImperativeTool(descriptor, options, "imperativeNavigatorLegacy");
    },
    unregisterTool(name) {
      return unregisterImperativeTool(name, "navigator.unregisterTool");
    },
    provideContext(options) {
      // Remove previously registered legacy tools before adding the new batch
      for (const [key, entry] of Array.from(state.imperativeTools.entries())) {
        if (entry.source === "imperativeNavigatorLegacy") {
          state.imperativeTools.delete(key);
        }
      }
      const tools = options && Array.isArray(options.tools) ? options.tools : [];
      for (const tool of tools) {
        registerImperativeTool(tool, undefined, "imperativeNavigatorLegacy");
      }
      emitToolsSnapshot();
    },
    clearContext() {
      let removed = 0;
      for (const [key, entry] of Array.from(state.imperativeTools.entries())) {
        if (entry.source === "imperativeNavigatorLegacy") {
          state.imperativeTools.delete(key);
          removed += 1;
        }
      }
      emitTrace("toolUnregistered", `Cleared ${removed} legacy navigator tool(s)`, { removed });
      emitToolsSnapshot();
    },
  };

  function syncNavigatorCompatExposure() {
    try {
      if (state.config.enableLegacyNavigatorCompat) {
        Object.defineProperty(navigator, "modelContext", {
          value: navigatorModelContext,
          configurable: true,
          writable: false,
          enumerable: true,
        });
      } else {
        delete navigator.modelContext;
      }
    } catch {
      // Ignore if non-configurable
    }
  }

  syncNavigatorCompatExposure();

  // --- Host -> Bridge Message Listener ---

  if (
    window.chrome &&
    window.chrome.webview &&
    typeof window.chrome.webview.addEventListener === "function"
  ) {
    window.chrome.webview.addEventListener("message", (event) => {
      const msg = event && event.data ? event.data : null;
      if (!msg || typeof msg !== "object") return;

      switch (msg.type) {
        case "invokeTool":
          handleInvokeTool(msg.callId, msg.toolName, msg.arguments);
          break;
        case "cancelInvocation": {
          const ctrl = state.inFlightCalls.get(msg.callId);
          if (ctrl) {
            ctrl.abort(new DOMException("Cancelled by host", "AbortError"));
            state.inFlightCalls.delete(msg.callId);
          }
          break;
        }
        case "refreshTools":
          scanSiteToolsControl();
          scanDeclarativeForms();
          emitToolsSnapshot();
          break;
        case "updateConfig":
          state.config.enableLegacyNavigatorCompat = !!msg.enableLegacyNavigatorCompat;
          state.config.enableDeclarativeForms = !!msg.enableDeclarativeForms;
          syncNavigatorCompatExposure();
          scanDeclarativeForms();
          emitToolsSnapshot();
          break;
        case "highlightTool": {
          const entry = state.declarativeTools.get(msg.toolName);
          const target =
            (entry && entry.form && document.contains(entry.form) ? entry.form : null) ||
            document.querySelector(`form[toolname="${CSS.escape(String(msg.toolName || ""))}"]`);
          if (target && typeof target.scrollIntoView === "function") {
            target.scrollIntoView({ behavior: "smooth", block: "center" });
            const prevOutline = target.style.outline;
            const prevOffset = target.style.outlineOffset;
            const prevShadow = target.style.boxShadow;
            const prevTransition = target.style.transition;
            target.style.transition = "outline 0.2s ease, box-shadow 0.2s ease";
            target.style.outline = "3px solid #3b82f6";
            target.style.outlineOffset = "4px";
            target.style.boxShadow = "0 0 0 8px rgba(59, 130, 246, 0.24)";
            setTimeout(() => {
              target.style.outline = prevOutline;
              target.style.outlineOffset = prevOffset;
              target.style.boxShadow = prevShadow;
              target.style.transition = prevTransition;
            }, 2200);
          }
          break;
        }
      }
    });
  }

  // --- DOM Observers & Lifecycle ---

  function startDomObserver() {
    scanSiteToolsControl();
    scanDeclarativeForms();
    if (!document.documentElement) return;
    const observer = new MutationObserver(() => {
      scheduleDeclarativeScan();
    });
    observer.observe(document.documentElement, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["aria-label", "aria-hidden", "hidden", "toolname", "tooldescription", "toolautosubmit", "toolparamdescription", "name", "required"],
    });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", startDomObserver, { once: true });
  } else {
    startDomObserver();
  }

  postToHost({
    type: "bridgeReady",
    url: currentUrl(),
    origin: currentOrigin(),
    nativeDocumentModelContext,
    nativeNavigatorModelContext,
  });
})();
