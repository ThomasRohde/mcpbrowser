// Run with Node 24+ and a fresh runtime directory. Set Direct API to ready.json's
// baseUrl, model "fixture" (or "fixture-..."), and leave the API key empty.
// GET /state on control. POST /release/A to continue an inspection, /reset/A to
// rearm, /recover/A to let a failed retry succeed, or /shutdown to close all ports.
// These controls also take "all". No credentials, prompt logs or external assets.
import { createServer } from "node:http";
import { mkdir, rename, writeFile } from "node:fs/promises";
import { join } from "node:path";


const host = "127.0.0.1";

// Five separate origins. Reference numbers are part of each page's visible
// content and DOM. The generated tool reads them from the document at runtime.
const sites = {
  A: {
    title: "Northline Rail", marker: "NL-208", verb: "compare", accent: "#2268d6",
    icon: '<path d="M7 25V7l18 18V7M7 16h18"/>',
    section: "Journey planner", heading: "Copenhagen to Aarhus",
    subtitle: "Saturday departures from Central Station. All three trains go directly to Aarhus H.",
    label: "Featured train", detail: "The next direct train leaves at 09.12 from platform 6.",
    headers: ["Departure", "Platform", "Arrives", "Journey"],
    rows: [["09.12", "6", "11.58", "2 h 46 min"], ["10.04", "3", "12.55", "2 h 51 min"], ["11.12", "5", "13.58", "2 h 46 min"]],
    art: `<rect width="720" height="180" fill="#12396b"/>
      <path d="M0 50L120 128L445 42L623 100L720 86V180H0" fill="#1e508e"/>
      <path d="M0 89Q118 55 254 110T506 111T720 118V180H0" fill="#2b67ac"/>
      <path d="M56 115H212Q241 115 256 99L301 58Q315 43 346 43H662" stroke="#90e4ff" fill="none" stroke-width="7"/>
      <g fill="#fff" stroke="#143f7b" stroke-width="4">
        <circle cx="56" cy="115" r="11"/><circle cx="218" cy="115" r="9"/><circle cx="449" cy="43" r="9"/><circle cx="662" cy="43" r="11"/>
      </g>
      <g fill="#fff" font-weight="600" font-size="18"><text x="34" y="151">Copenhagen</text><text x="168" y="90">Odense</text><text x="418" y="81">Vejle</text><text x="617" y="81">Aarhus</text></g>`,
  },
  B: {
    title: "Tidepool Journal", marker: "TJ-042", verb: "summarize", accent: "#13796c",
    icon: '<path d="M5 11Q10 7 16 11T27 11M5 17Q10 13 16 17T27 17M5 23Q10 19 16 23T27 23"/>',
    section: "Coastal field notes", heading: "The return of eelgrass",
    subtitle: "In a sheltered inlet, small patches of green are joining up again. Field teams have tracked the meadow for three seasons.",
    label: "Field note", detail: "The meadow grew from 18 to 41 square metres over three seasons.",
    headers: ["Survey", "Area", "Water clarity"],
    rows: [["Spring 2024", "18 m²", "2.6 m"], ["Spring 2025", "27 m²", "3.1 m"], ["Spring 2026", "41 m²", "3.4 m"]],
    art: `<defs><linearGradient id="t" x2="0" y2="1"><stop stop-color="#7ac4b9"/><stop offset="1" stop-color="#104751"/></linearGradient></defs>
      <rect width="720" height="180" fill="url(#t)"/>
      <path d="M0 17Q65 -3 130 17T260 17T390 17T520 17T650 17T780 17" stroke="#d3ede6" fill="none" stroke-width="3"/>
      ${Array.from({ length: 28 }, (_, n) => {
        const height = 50 + n * 37 % 98;
        return `<path d="M${n * 27} 190q-25 -45 15 -${height}q-18 51 3 ${height}Z" fill="${["#125957","#76b267","#258576","#adc774"][n % 4]}"/>`;
      }).join("")}
      <g fill="#ebf2c3">${[0, 1, 2].map(n => `<g transform="translate(${278+n*57} ${51+(n%2)*18})"><ellipse rx="15" ry="6"/><path d="M-10 0l-11 -7v14Z"/></g>`).join("")}</g>`,
  },
  C: {
    title: "Orbit Studio", marker: "OPS-317", verb: "review", accent: "#7151c8",
    icon: '<circle cx="16" cy="16" r="5"/><ellipse cx="16" cy="16" rx="13" ry="7" transform="rotate(-45,16,16)"/>',
    section: "Project tracker", heading: "Release checklist",
    subtitle: "Three items remain for the December release. The keyboard navigation fix is ready for review.",
    label: "Priority issue", detail: "Keyboard navigation is ready for review. The sync fix is still in progress.",
    headers: ["Issue", "Owner", "Status"],
    rows: [["Keyboard navigation", "Sofia", "In review"], ["Offline sync", "Mika", "In progress"], ["Release notes", "Luca", "Planned"]],
    art: `<rect width="720" height="180" fill="#302657"/>
      <text x="36" y="57" fill="#fbf8ff" font-size="28" font-weight="600">9 of 12 issues closed</text>
      <text x="684" y="57" fill="#e1d7fe" font-size="28" text-anchor="end">75%</text>
      ${Array.from({length:12},(_,i)=>`<rect x="${36+i*54}" y="84" width="48" height="33" rx="5" fill="${i<9?"#b6b2ff":"#574d86"}"/>`).join("")}
      <text x="36" y="152" font-size="17" fill="#ece7ff">December milestone</text>`,
  },
  D: {
    title: "Harbor Guide", marker: "HG-025", verb: "explore", accent: "#ad4930",
    icon: '<path d="M5 23h22l-5 4H9zM15 5L6 19h9zM19 11l6 8h-6z"/>',
    section: "Copenhagen on foot", heading: "A day by the water",
    subtitle: "From the colored houses along the canal to quiet island cafés, follow the harbor at your own pace.",
    label: "Walking route", detail: "The canal walk takes 35 minutes. Start at the footbridge and follow the water west.",
    headers: ["Along the harbor", "Walk", "Best time"],
    rows: [["Canal houses", "12 min", "Morning"], ["Harbor baths", "18 min", "Midday"], ["Island gardens", "35 min", "Sunset"]],
    art: `<rect width="720" height="180" fill="#93ccdc"/>
      <circle cx="584" cy="50" r="35" fill="#ffe5ab"/>
      <path d="M0 112H720V180H0z" fill="#277e9b"/>
      ${["#d6764d","#f0b857","#a9473b","#f1dec2","#bf795b","#e9ac48","#973d34","#e7d8ba"].map((color,i)=> {
        const h = 50 + i*19 % 34;
        return `<g transform="translate(${i*60-6} ${118-h})"><rect width="59" height="${h}" fill="${color}"/><path d="M-2 0L29 -23L61 0Z" fill="#523b3a"/>
          ${[6,25,44].map(x=>`<path d="M${x} 12h9v12h-9zM${x} 33h9v12h-9z" fill="#fff6da"/>`).join("")}</g>`;
      }).join("")}
      <path d="M0 118H490M72 137h75m79 18h59m100 -15h83m104 24h125" stroke="#ffdda6" stroke-width="4"/>
      <path d="M563 132H672L656 146H578Z" fill="#233e56"/><path d="M613 128V53L574 128ZM618 72V128H655Z" fill="#fff7db"/>`,
  },
  E: {
    title: "Sprig Nursery", marker: "SP-109", verb: "find", accent: "#426d35",
    icon: '<path d="M16 27V12M16 19Q3 19 5 7Q16 7 16 19M16 23Q16 11 27 11Q28 23 16 23"/>',
    section: "Indoor plants", heading: "A greener windowsill",
    subtitle: "Three easy indoor plants for a north-facing room. Compare their water and light needs before choosing.",
    label: "Plant guide", detail: "The cast iron plant tolerates low light and needs the least frequent watering.",
    headers: ["Plant", "Light", "Water"],
    rows: [["Cast iron plant", "Low", "Every 14 days"], ["Parlor palm", "Filtered", "Weekly"], ["Boston fern", "Indirect", "Twice a week"]],
    art: `<rect width="720" height="180" fill="#e7e6c6"/>
      <rect y="141" width="720" height="39" fill="#c6bc90"/>
      ${[134,360,586].map((x,i)=>`<g transform="translate(${x} 111)">
        ${[-56,-25,0,22,55].map((angle,j)=>`<path transform="rotate(${angle})" d="M0 6Q-30 -54 0 -${82-((i+j)*7%25)}Q25 -66 0 6Z" fill="${["#295c3b","#619052","#477a37"][(i+j)%3]}"/>`).join("")}
        <path d="M-35 -4H35L25 46H-25Z" fill="${["#a85036","#c48b37","#35685f"][i]}"/><rect x="-38" y="-8" width="76" height="10" rx="3" fill="#704935"/></g>`).join("")}`,
  },
};

function favicon(site) {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32">
    <rect width="32" height="32" rx="8" fill="${site.accent}"/>
    <g stroke="white" fill="none" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round">${site.icon}</g></svg>`;
}

function page(site, path) {
  const guide = site === sites.D;
  const section = path === "/weekend" ? {
    heading: "The weekend loop", subtitle: "Walk along the quay, take the ferry across and finish at the food market.",
    headers: ["Time", "Stop", "Plan"],
    rows: [["09.00","Canal bakery","Breakfast"],["10.30","South quay","Harbor ferry"],["12.15","Food market","Lunch"]],
  } : path === "/museums" ? {
    heading: "Three waterside museums", subtitle: "An afternoon of drawings, boats and architectural models within walking distance of the harbor.",
    headers: ["Museum","Collection","Opens"],
    rows: [["Maritime Hall","Sailing craft","10.00"],["Harbor Gallery","Prints","10.30"],["Design Annex","Architecture","11.00"]],
  } : site;
  const links = guide
    ? [["/", "Harbor walk"], ["/weekend", "Weekend"], ["/museums","Museums"]]
    : [["#overview", "Overview"], ["#details","Details"]];
  return `<!doctype html><html lang="en"><head><meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${site.title}</title><link rel="icon" type="image/svg+xml" href="/favicon.svg">
  <style>
    :root{color-scheme:light dark;--paper:#fbfbfa;--ink:#21242a;--sub:#5a6069;--line:#dedfdd;--tone:${site.accent}}
    @media(prefers-color-scheme:dark){:root{--paper:#192127;--ink:#f3f5f4;--sub:#bcc6cd;--line:#39444d;--tone:color-mix(in srgb,${site.accent} 40%,white)}}
    *{box-sizing:border-box}body{margin:0;background:var(--paper);color:var(--ink);font:16px/1.5 "Segoe UI",sans-serif}
    header{border-bottom:1px solid var(--line)}nav,main{max-width:826px;margin:auto;padding:0 clamp(16px,5vw,48px)}
    nav,nav a{display:flex;align-items:center;gap:10px}nav{min-height:72px;gap:clamp(12px,3vw,27px);flex-wrap:wrap;padding-block:12px}
    a{color:var(--sub);font-size:14px;text-decoration:none}a:hover,a:focus-visible,a[aria-current]{color:var(--tone);text-decoration:underline;text-underline-offset:6px}
    nav a:first-child{margin-right:auto;font-size:19px;color:var(--ink);font-weight:650;letter-spacing:-.4px}
    main{padding-block:clamp(18px,4vw,36px)}aside{display:flex;align-items:center;justify-content:space-between;font-size:13px;font-weight:600;color:var(--tone)}
    aside span{color:var(--sub);font-weight:400}#record{color:var(--ink);font-weight:600;margin-left:5px;font-variant-numeric:tabular-nums}
    h1{font:${site===sites.B||guide?'normal clamp(35px,5vw,53px)/1.08 Georgia,serif':'650 clamp(30px,5vw,47px)/1.125 "Segoe UI",sans-serif'};margin:13px 0 10px;letter-spacing:-.035em}
    p{color:var(--sub);margin:0 0 24px;max-width:67ch}svg{display:block;width:100%;border-radius:8px}
    table{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums;margin:16px 0}th,td{border-bottom:1px solid var(--line);padding:11px 5px;text-align:left}
    th{font-weight:500;font-size:13px;color:var(--sub)}td:first-child{font-weight:600}td:last-child,th:last-child{text-align:right}
    @media(max-width:580px){nav a:first-child{width:100%}td{font-size:14px}aside{font-size:12px}}
  </style></head>
  <body><header><nav><a href="/"><img src="/favicon.svg" height="30" width="30" alt="">${site.title}</a>
  ${links.map(([href,title])=>`<a href="${href}"${href===path?' aria-current="page"':''}>${title}</a>`).join("")}
  </nav></header><main id="overview">
  <aside>${site.section}<span>${site.label} <span id="record" data-record="${site.marker}">${site.marker}</span></span></aside>
  <h1>${section.heading}</h1><p>${section.subtitle}</p>
  <svg aria-hidden="true" viewBox="0 0 720 180">${site.art}</svg>
  <table id="details"><thead><tr>${section.headers.map(cell=>`<th>${cell}</th>`).join("")}</tr></thead>
  <tbody>${section.rows.map(row=>`<tr>${row.map(cell=>`<td>${cell}</td>`).join("")}</tr>`).join("")}</tbody></table>
  </main></body></html>`;
}

const keys = Object.keys(sites);
const say = content => ({ role: "assistant", content });

function scenario(text) {
  const prompt = text.trim().split(/\r?\n/).at(-1).trim();
  const match = prompt.match(/\[([A-E])(?::(hold|quick|fail|same|canvas))?\]$/i);
  const key = match?.[1].toUpperCase() ?? keys.find(k => prompt.toLowerCase().startsWith(`${sites[k].verb} `));
  const mode = match?.[2]?.toLowerCase() ?? "standard";
  if (!key || (["same", "canvas"].includes(mode) && key !== "E")) return null;
  const tab = [...text.matchAll(/\[Ternlet active tab (\d+):/g)].at(-1);
  return { key, mode, site: mode === "same" ? "A" : key, tabId: tab ? Number(tab[1]) : null };
}

function customSpec(run) {
  const alternate = run.mode === "same";
  return {
    name: `read_${run.site.toLowerCase()}`,
    description: `Read the current ${sites[run.site].label.toLowerCase()} and page title${alternate ? " from the header" : ""}.`,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
    annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true },
    code: alternate
      ? 'return { title: document.title, marker: document.querySelector("#record").textContent.trim() };'
      : 'return { marker: document.querySelector("[data-record]").dataset.record, title: document.title };',
  };
}

function send(res, status, payload, mime = "application/json") {
  res.writeHead(status, {
    "Content-Type": `${mime}; charset=utf-8`,
    "Cache-Control": "no-store",
    "X-Content-Type-Options": "nosniff",
  });
  res.end(mime === "application/json" ? JSON.stringify(payload) : payload);
}

function provider(origins) {
  const runs = new Map(), waiting = new Map();
  const released = new Set(), recovered = new Set();
  let nextId = 1, maxWaiting = 0;

  function state() {
    const history = [...runs.values()];
    return {
      sessions: Object.fromEntries(history.map(run => [run.key, run])),
      waiting: [...waiting.keys()].map(id => runs.get(id).key).sort(),
      released: [...released].sort(), maxWaiting, runs: history,
    };
  }

  function control(action, key) {
    for (const k of key === "all" ? keys : [key]) {
      if (action === "recover") recovered.add(k);
      if (action === "release") {
        released.add(k);
        for (const [id, resume] of waiting) {
          if (runs.get(id).key === k) resume(true);
        }
      }
      if (action === "reset") {
        released.delete(k);
        recovered.delete(k);
        for (const [id, run] of runs) {
          if (run.key !== k) continue;
          waiting.get(id)?.(false);
          runs.delete(id);
        }
      }
    }
    if (action === "reset" && key === "all") maxWaiting = 0;
    return state();
  }

  // The pending request is the barrier. Stopping a session closes the
  // socket, immediately removing its wait without releasing any other turn.
  function barrier(run, res, proceed) {
    run.phase = "waiting";
    run.waitingAt = Date.now();
    const resume = ok => {
      waiting.delete(run.id);
      if (!ok) {
        run.phase = "cancelled";
        run.finishedAt = Date.now();
        if (!res.destroyed) send(res, 409, { error: { message: "Local scenario reset." } });
        return;
      }
      run.releasedAt = Date.now();
      proceed();
    };
    if (res.destroyed) return resume(false);
    if (released.has(run.key)) return resume(true);
    waiting.set(run.id, resume);
    maxWaiting = Math.max(maxWaiting, waiting.size);
    res.once("close", () => waiting.get(run.id)?.(false));
  }

  function completion(data, res) {
    const invalid = (status, message) => send(res, status, { error: { message } });
    if (!/^fixture(?:-[A-Za-z0-9._-]{1,32})?$/.test(data?.model)) return invalid(403, "Use a fixture model.");
    const entries = data.messages;
    const start = Array.isArray(entries) ? entries.findLastIndex(m => m?.role === "user") : -1;
    const text = entries?.[start]?.content;
    const match = typeof text === "string" && scenario(text);
    if (!match) return invalid(400, "Choose a local task ending in [A] through [E].");

    // Correlate by the last provider-issued tool call. Identical prompts and
    // simultaneous requests can share a model and site.
    const results = entries.slice(start + 1).filter(entry => entry.role === "tool");
    const result = results.at(-1);
    let run;
    if (!result) {
      run = { id: nextId++, ...match, marker: sites[match.site].marker, model: data.model,
        requests: 0, calls: [], checks: {}, startedAt: Date.now() };
      // Retain only fixture identifiers, never the caller's full prompt.
      // Allows the restart and history journeys to verify context boundaries.
      const content = JSON.stringify(entries);
      run.contextMarkers = keys.filter(key => content.includes(sites[key].marker));
      runs.set(run.id, run);
    } else {
      run = runs.get(Number(/^parallel-(\d+)-/.exec(result.tool_call_id)?.[1]));
      if (!run || run.key !== match.key || run.mode !== match.mode || run.model !== data.model
          || run.tabId !== match.tabId || run.finishedAt || waiting.has(run.id)
          || results.length !== run.calls.length || result.tool_call_id !== `parallel-${run.id}-${run.calls.length}`) {
        return invalid(409, "Unknown or stale local tool result.");
      }
    }
    run.requests++;
    const site = sites[run.site], origin = origins[run.site], tool = customSpec(run);
    // Retain just the inventory while the HTTP request is parked. Direct API
    // clients send their whole conversation with each step.
    const inventory = new Set((data.tools ?? []).map(t => t.function?.name));
    const respond = message => send(res, 200, { choices: [{ message }] });
    function fail(reason, code = 422) {
      run.phase = "failed";
      run.reason = reason;
      run.finishedAt = Date.now();
      invalid(code, reason);
    }
    function finish(content, phase = "completed") {
      run.phase = phase;
      run.finishedAt = Date.now();
      respond(say(content));
    }
    function call(phase, name, args = {}) {
      if (!inventory.has(name)) return fail(`Missing registration for ${name}.`);
      run.phase = phase;
      run.calls.push(name);
      respond({ role: "assistant", content: null, tool_calls: [{
        id: `parallel-${run.id}-${run.calls.length}`, type: "function",
        function: { name, arguments: JSON.stringify(args) },
      }] });
    }
    if (!result) {
      if (run.mode === "canvas")
        return barrier(run, res, () => call("discovering", "ternlet_describe", {topic:"tasks"}));
      if (run.mode === "fail" && !recovered.has(run.key)) return fail("Rate limit reached. Try again later.", 429);
      const ready = () => finish(`Ready to continue with ${site.title} (${site.marker}).`);
      if (run.mode === "hold") return barrier(run, res, ready);
      if (run.mode === "quick" || run.mode === "fail") return ready();
      return call("reading", "browser_read_page");
    }

    const out = String(result.content);
    let parsed;
    try { parsed = JSON.parse(out); } catch { /* Markdown or a text response. */ }
    const checks = run.checks;
    switch (run.calls.at(-1)) {
      case "ternlet_describe":
        checks.privateTasks = parsed?.items?.length === 1 && parsed.items[0].tabId === run.tabId;
        if (!checks.privateTasks) return fail("Task discovery was not limited to this Canvas.");
        return call("creating", "canvas_create", {example:"my-ternlet"});
      case "canvas_create":
        if (out.startsWith("Error:")) return fail("Canvas creation failed.");
        return call("inspecting", "canvas_inspect", {ids:["heading"], include:["props"]});
      case "canvas_inspect":
      case "canvas_edit": {
        if (run.phase === "proposing") {
          checks.proposed = out.includes("proposal") && !out.startsWith("Error:");
          if (!checks.proposed) return fail("Canvas did not create the proposal.");
          return call("confirming", "canvas_context");
        }
        const validate = run.phase === "inspecting";
        if (!parsed?.revision || (!validate && parsed.valid !== true)) return fail("Canvas revision did not validate.");
        return call(validate ? "validating" : "proposing", "canvas_edit", {
          mode:validate ? "validate" : "propose", revision:parsed.revision,
          summary:"Personalize the Copenhagen workspace",
          operations:[{action:"update", id:"heading", props:{eyebrow:"Studio   /   Copenhagen"}}],
        });
      }
      case "canvas_context":
        checks.pending = parsed?.pending?.length === 1;
        if (!checks.pending) return fail("Expected one pending Canvas proposal.");
        return finish("I proposed a Copenhagen heading. Preview the change in Canvas before accepting it.");
      case "browser_read_page":
        checks.page = out.includes(site.marker) && out.includes(`URL: ${origin}/`);
        if (!checks.page) return fail("Page text did not match the assigned site.");
        return call("inspecting", "browser_inspect_dom", { selector: "main" });
      case "browser_inspect_dom":
        checks.dom = parsed?.origin === origin && parsed.title === site.title && out.includes(site.marker);
        if (!checks.dom) return fail("DOM did not match the assigned site.");
        return call("capturing", "browser_capture_screenshot");
      case "browser_capture_screenshot": {
        const file = parsed?.path?.split(/[\\/]/).at(-1);
        checks.screenshot = Number.isSafeInteger(parsed?.tabId) && parsed.tabId > 0
          && (!run.tabId || parsed.tabId === run.tabId) && parsed.bytes > 8 && /\.png$/i.test(file);
        if (!checks.screenshot) return fail("Screenshot metadata did not match the assigned tab.");
        run.screenshot = { tabId: parsed.tabId, bytes: parsed.bytes, file };
        return barrier(run, res, () => call("saving", "browser_save_custom_tools", { tools: [tool] }));
      }
      case "browser_save_custom_tools":
        checks.saved = out.startsWith("Saved ") && out.includes(origin) && out.includes(tool.name);
        if (out.startsWith("Error:")) {
          run.reason = /changed|conflict|stale|newer/i.test(out) ? "conflict" : "denied";
          return finish(`I checked ${site.marker}. The save was declined, so I left the current tools alone.`, "rejected");
        }
        if (!checks.saved) return fail("Save confirmation did not match the assigned site.");
        if (!inventory.has(tool.name)) {
          return call("refreshing", "browser_get_page_info", { waitForTool: tool.name, timeoutMs: 2000 });
        }
        return call("verifying", tool.name);
      case "browser_get_page_info":
        if (!inventory.has(tool.name)) return fail("The saved tool is not available on the current page.");
        return call("verifying", tool.name);
      case tool.name:
        checks.tool = out.includes(site.marker) && out.includes(site.title) && !out.startsWith("Error:");
        if (!checks.tool) return fail("The generated tool did not return this page’s reference and title.");
        return finish(`${site.detail} I saved and tested \`${tool.name}\` on ${site.title}. It returned ${site.marker}.`);
      default:
        return fail("Unexpected local tool result.");
    }
  }
  return { completion, control, state };
}

export async function startFixture() {
  const servers = [];
  let closing;
  const close = () => closing ??= Promise.all(servers.map(server => new Promise(resolve => {
    server.close(resolve);
    server.closeAllConnections();
  })));

  function listen(handler) {
    return new Promise((resolve, reject) => {
      const server = createServer(async (req, res) => {
        if (req.headers.host !== `${host}:${server.address()?.port}` || req.headers.authorization) {
          return send(res, 403, {});
        }
        try {
          await handler(req, res);
        } catch {
          if (!res.headersSent && !res.destroyed) send(res, 400, { error: { message: "Invalid local request." } });
        }
      });
      servers.push(server);
      server.once("error", reject);
      server.listen(0, host, () => resolve(`http://${host}:${server.address().port}`));
    });
  }

  try {
    const origins = {};
    for (const key of keys) {
      const site = sites[key];
      origins[key] = await listen((req, res) => {
        const path = req.url.split("?")[0];
        if (req.method !== "GET") return send(res, 405, {});
        if (path === "/favicon.svg" || path === "/favicon.ico") return send(res, 200, favicon(site), "image/svg+xml");
        if (path !== "/" && !(key === "D" && ["/weekend", "/museums"].includes(path))) return send(res, 404, {});
        res.setHeader("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'");
        send(res, 200, page(site, path), "text/html");
      });
    }
    const model = provider(origins);
    const control = await listen(async (req, res) => {
      if (req.headers.origin || req.headers["sec-fetch-site"] === "cross-site") return send(res, 403, {});
      if (req.method === "GET" && req.url === "/state") return send(res, 200, model.state());
      if (req.method !== "POST") return send(res, 404, {});
      const command = req.url.match(/^\/(release|reset|recover)\/([A-E]|all)$/);
      if (command) return send(res, 200, model.control(command[1], command[2]));
      if (req.url === "/shutdown") {
        res.once("finish", close);
        return send(res, 200, { stopped: true });
      }
      if (req.url !== "/v1/chat/completions") return send(res, 404, {});
      if (!req.headers["content-type"]?.startsWith("application/json")) return send(res, 415, {});
      const chunks = [];
      let bytes = 0;
      for await (const chunk of req) {
        bytes += chunk.length;
        if (bytes > 2_000_000) return send(res, 413, {});
        chunks.push(chunk);
      }
      model.completion(JSON.parse(Buffer.concat(chunks).toString("utf8")), res);
    });
    const ready = { baseUrl: `${control}/v1`, sites: keys.map(key => `${origins[key]}/`), control };
    return { ready, close };
  } catch (error) {
    await close();
    throw error;
  }
}

if (import.meta.main) {
  const directory = process.argv[2];
  if (!directory) throw Error("Provide an isolated runtime directory.");
  await mkdir(directory, { recursive: true });
  const { ready, close } = await startFixture();
  try {
    const temporary = join(directory, `ready-${process.pid}.tmp`);
    await writeFile(temporary, JSON.stringify(ready), { flag: "wx" });
    await rename(temporary, join(directory, "ready.json"));
    process.once("SIGINT", close);
    process.once("SIGTERM", close);
  } catch (error) {
    await close();
    throw error;
  }
}
