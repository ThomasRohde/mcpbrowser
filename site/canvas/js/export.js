// Produce a single file with the same model, interpreter, styles and renderer
// as this editor. No editor, agent bindings or storage code travel with it.
import { fromExport, scopeCss } from "./model.js";

export function fileName(doc, ext) {
  const title = String(doc.title || "").normalize("NFC").toLowerCase();
  const slug = title.slice(0, 100).replace(/[^\p{L}\p{N}_-]+/gu, "-").replace(/^-+|-+$/g, "");
  const reserved = /^(con|prn|aux|nul|com\d|lpt\d)$/i.test(slug);
  return (reserved ? "canvas-" : "") + (slug || "canvas") + "." + ext;
}

export function download(name, text, mime) {
  const url = URL.createObjectURL(new Blob([text], { type: mime }));
  const link = Object.assign(document.createElement("a"), { href: url, download: name });
  document.body.append(link);
  try { link.click(); }
  finally {
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 30000);
  }
}

const escape = (text) => text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
const json = (value) => JSON.stringify(value).replaceAll("<", "\\u003c");

function base64(bytes) {
  let binary = "";
  for (let i = 0; i < bytes.length; i += 8192) binary += String.fromCharCode(...bytes.subarray(i, i + 8192));
  return btoa(binary);
}

async function load(path) {
  const url = new URL(path, import.meta.url);
  const response = await fetch(url, { mode: "same-origin", redirect: "error" });
  if (!response.ok || response.headers.get("content-type")?.includes("text/html")) {
    throw Error(`Cannot package ${path}. Reload the editor and try again.`);
  }
  return response;
}

const modules = ["render.js", "model.js", "calc.js", "visuals.js", "connections.js"];
const fonts = ["instrument-sans", "newsreader"];

export async function packagedStyles() {
  const text = async (path) => (await load(path)).text();
  const [page, visuals, faces] = await Promise.all([
    text("../page.css"), text("../visuals.css"),
    Promise.all(fonts.map(async name => {
      const prefix = "../fonts/" + name;
      const [bytes, license] = await Promise.all([load(prefix + ".woff2").then(r => r.arrayBuffer()), text(prefix + "-OFL.txt")]);
      return { name, license, url: "data:font/woff2;base64," + base64(new Uint8Array(bytes)) };
    })),
  ]);
  let css = page + "\n" + visuals;
  for (const { name, url } of faces) css = css.replaceAll("fonts/" + name + ".woff2", url);
  if (/<\/style/i.test(css)) throw Error("Unexpected reader stylesheet. Reload and retry.");
  return { css, licenses: faces.map(f => f.license).join("\n\n") };
}

// data: modules don't have a directory. Map the shared modules to bare
// specifiers, leaving their executable source and dependency graph intact.
async function bundle() {
  const imports = {};
  const [styles,files]=await Promise.all([
    packagedStyles(),Promise.all(modules.map(async name => (await load("./" + name)).text())),
  ]);
  modules.forEach((name, i) => {
    const source = files[i].replace(/\bfrom\s+["']\.\/([^"']+)["']/g, (_, dep) => {
      if (!modules.includes(dep)) throw Error(`Missing reader module '${dep}'.`);
      return `from "canvas/${dep}"`;
    });
    imports["canvas/" + name] = "data:text/javascript;base64," + base64(new TextEncoder().encode(source));
  });
  return { imports, ...styles };
}

// This function is embedded verbatim. It receives only validated page data
// and the shared renderer. Reader interactions last until the file is closed.
function read(doc, renderDoc) {
  const byId = id => document.getElementById(id);
  const page = byId("page"), status = byId("reader-status");
  const controls = new Map(doc.blocks.filter(b => b.type === "control").map(b => [b.id, b]));
  const tables = Object.create(null);
  function change(id, props, preserve) {
    const block = controls.get(id);
    if (!block) return;
    block.props = { ...block.props, ...props };
    draw(preserve);
  }
  function draw(preserve) {
    const result = renderDoc(page, byId("custom-style"), doc, {
      preserve, tables,
      onInput: (id, props) => change(id, props, id),
      onChange: (id, props) => change(id, props),
      onError: message => { status.textContent = message; status.hidden = false; },
    });
    status.hidden = true;
    return result;
  }
  const { nodes } = draw();
  if (doc.blocks.some(b=>b.props.preference || b.props.run || b.props.live))
    byId("reader-offline").hidden=false;
  document.body.style.backgroundColor = getComputedStyle(page).backgroundColor;
  const roots = doc.blocks.filter(b => !b.parent);
  const frames = roots.filter(b => b.type === "group" && b.props.frame).map(b => nodes.get(b.id));
  if (!frames.length) return;

  const nav = byId("reader-nav"), toggle = byId("mode"), prev = byId("previous"), next = byId("next");
  nav.hidden = false;
  nav.dataset.mode = doc.theme.mode;
  document.body.classList.add("has-frames");
  const story = roots.length === frames.length;
  if (story) page.classList.add("story");
  let guided = story, current = 0;

  function show(index, presenting) {
    guided = presenting;
    current = Math.max(0, Math.min(frames.length - 1, index));
    page.classList.toggle("guided", guided);
    frames.forEach((frame, i) => frame.toggleAttribute("data-current", i === current));
    toggle.textContent = guided ? "Overview" : "Present";
    prev.disabled = current === 0;
    next.disabled = current === frames.length - 1;
    prev.hidden = next.hidden = !guided;
    byId("position").textContent = guided ? (current + 1) + " / " + frames.length
      : frames.length + (frames.length === 1 ? " frame" : " frames");
    if (guided) window.scrollTo(0, 0);
  }
  prev.onclick = () => show(current - 1, true);
  next.onclick = () => show(current + 1, true);
  toggle.onclick = () => {
    show(current, !guided);
    if (!guided) frames[current].scrollIntoView({ block: "start" });
  };
  byId("print").onclick = () => window.print();
  document.addEventListener("keydown", event => {
    if (!guided || event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.target.closest("#page input, #page select, #page button, #page summary, #page a, #page [tabindex]")) return;
    switch (event.key) {
      case "ArrowLeft": case "PageUp": show(current - 1, true); break;
      case "ArrowRight": case "PageDown": show(current + 1, true); break;
      case "Home": show(0, true); break;
      case "End": show(frames.length - 1, true); break;
      case "Escape": toggle.click(); break;
      default: return;
    }
    event.preventDefault();
  });
  show(0, guided);
}

const readerStyles = `
body { margin: 0; font: 14px/1.4 "Instrument Sans", system-ui, sans-serif; }
#reader-status { padding: 1em; background: #fcf1d0; color: #382f1a; text-align: center; }
#reader-offline { padding: .8em; background: #edf2f8; color: #2e465d; text-align: center; }
@media screen {
  .has-frames { padding-bottom: 82px; }
  #page.guided {
    display: grid; grid-template-columns: minmax(0, 1fr);
    align-content: center; min-height: calc(100svh - 82px);
  }
  .guided > .cv-root > :not([data-current]) { display: none !important; }
  .guided > .cv-root > [data-current] { grid-column: 1 / -1 !important; }
  #reader-nav:not([hidden]) {
    position: fixed; z-index: 1; bottom: max(14px, env(safe-area-inset-bottom)); left: 50%; transform: translateX(-50%);
    display: flex; align-items: center; gap: 4px; padding: 5px;
    background: #fff; color: #18212f; border: 1px solid #18212f24; border-radius: 16px;
    box-shadow: 0 5px 26px #18212f1a; white-space: nowrap; font-size: 13px;
  }
  #reader-nav button {
    background: none; color: inherit; border: 0; padding: 0 10px; height: 38px; min-width: 38px;
    font: inherit; font-weight: 580; border-radius: 11px; cursor: pointer;
  }
  #reader-nav button:enabled:hover { background: #e8edfb; }
  #reader-nav[data-mode="dark"] { background: #222c40; color: #f5f7ff; border-color: #ffffff38; }
  #reader-nav[data-mode="dark"] button:enabled:hover { background: #394863; }
  #reader-nav button:focus-visible { outline: 2px solid #3756dd; }
  #reader-nav button:disabled { opacity: .35; cursor: default; }
  #reader-nav svg { display: block; margin: auto; }
  #position { padding: 0 4px; font-variant-numeric: tabular-nums; }
  @media (max-width: 340px) {
    #reader-nav button { padding: 0 5px; min-width: 32px; }
  }
}
@media print {
  #reader-nav, #reader-status { display: none; }
  .story > .cv-root { display: block; }
}`;

const license = `Ternlet Canvas reader · MIT License

Copyright (c) 2026 mcpbrowser contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

let assets;
export async function exportHtml(doc) {
  // Snapshot before IO. Keep comments, pending work, revision ids and undo
  // stacks out of the reader, even if a caller passes a whole session record.
  const content = fromExport({ version: doc.version ?? 2, canvas: {
    title: doc.title, theme: doc.theme, css: doc.css, blocks: doc.blocks,
  } });
  if (!scopeCss(content.css)) content.css = "";
  delete content.threads;
  const { imports, css, licenses } = await (assets ??= bundle().catch(err => {
    assets = null;
    throw err;
  }));
  const nonce = base64(crypto.getRandomValues(new Uint8Array(18)));
  const csp = `default-src 'none'; script-src 'nonce-${nonce}' 'strict-dynamic'; style-src 'nonce-${nonce}'; style-src-attr 'unsafe-inline'; font-src data:; img-src data: https: http://localhost:* http://127.0.0.1:*; frame-src https: http://localhost:* http://127.0.0.1:*; form-action 'none'; base-uri 'none'`;
  const arrow = path => `<svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true"><path d="${path}" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${csp}">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer">
<title>${escape(content.title)}</title>
<style nonce="${nonce}">${css}\n${readerStyles}</style>
<style nonce="${nonce}" id="custom-style"></style>
<script nonce="${nonce}" type="importmap">${json({ imports })}</script>
</head>
<body>
<div id="reader-status" role="status">Open this interactive document in a current browser with JavaScript enabled.</div>
<div id="reader-offline" hidden>Disconnected copy · Controls use saved defaults. To use live data, open the editable original in Ternlet Canvas.</div>
<main id="page"></main>
<nav id="reader-nav" aria-label="Presentation" hidden>
<button id="previous" title="Previous frame (←)" aria-label="Previous frame">${arrow("M11 4 6 9l5 5")}</button>
<span id="position" aria-live="polite"></span>
<button id="next" title="Next frame (→)" aria-label="Next frame">${arrow("M7 4l5 5-5 5")}</button>
<button id="mode">Overview</button>
<button id="print" aria-label="Print all frames" title="Print all frames">Print</button>
</nav>
<template id="licenses"><pre>${escape(license + "\n\n" + licenses)}</pre></template>
<script type="application/json" id="content">${json(content)}</script>
<script nonce="${nonce}" type="module">
import { renderDoc } from "canvas/render.js";
import { fromExport } from "canvas/model.js";
(${read.toString()})(fromExport(JSON.parse(document.getElementById("content").textContent)), renderDoc);
</script>
</body>
</html>`;
}
