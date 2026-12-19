import { el } from "./render.js";

export { el };
export const $ = (selector, root = document) => root.querySelector(selector);
export const $$ = (selector, root = document) => Array.from(root.querySelectorAll(selector));

const icons = {
  connect: "M8 3v5m8-5v5M5 8h14v3a7 7 0 0 1-14 0ZM12 18v4",
  install: "M3 4h18v16H3ZM3 9h18M12 12v5m-2.5-2.5h5",
  pin: "m14 3 7 7-3 1-4 5-2 2-6-6 2-2 5-4Z M9 15l-6 6",
  refresh: "M4 10a8 8 0 0 1 14-4l2 3m0-5v5h-5M20 14a8 8 0 0 1-14 4l-2-3m0 5v-5h5",
  star: "m12 3 2.8 5.9 6.5 1-4.7 4.5 1.1 6.5-5.7-3-5.7 3 1.1-6.5-4.7-4.5 6.5-1Z",
  home: "M3 10 12 3l9 7v11h-7v-7h-4v7H3z",
  expand: "M6 18 18 6M6 6h12v12",
  import: "M12 3v12m-5-5 5 5 5-5M4 14v6h16v-6",
  files: "M3 5h7l3 3h8v11H3Z M3 10h18",
  down: "m6 9 6 6 6-6", right: "m9 6 6 6-6 6", left: "m15 6-6 6 6 6",
  up: "m6 15 6-6 6 6", plus: "M5 12h14M12 5v14", minus: "M5 12h14",
  pointer: "M5 3l15 10-7 1-4 7Z",
  add: "M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2ZM12 8v8M8 12h8",
  chart: "M4 3v17h17M9 15V9m5 6V5m5 10v-4",
  stat: "M4 9h16M4 15h16M10 4 7 20M17 4l-3 16",
  control: "M3 7h3m6 0h9M3 17h9m6 0h3M12 7a3 3 0 1 1-6 0 3 3 0 0 1 6 0m6 10a3 3 0 1 1-6 0 3 3 0 0 1 6 0",
  table: "M3 4h18v16H3ZM3 10h18M3 15h18M10 10v10",
  group: "M4 2v20M20 2v20M2 5h20M2 19h20",
  board: "M4 8V4h4m8 0h4v4M4 16v4h4m8 0h4v-4M9 9h6v6H9Z",
  layers: "m3 8 9-5 9 5-9 5ZM3 12l9 5 9-5M3 16l9 5 9-5",
  heading: "M5 4v16M19 4v16M5 12h14", text: "M5 7V4h14v3M12 4v16M8 20h8",
  list: "M8 6h12M8 12h12M8 18h12M3 6h.1M3 12h.1M3 18h.1",
  quote: "M10 6H5v6h5c0 3-2 5-4 6M20 6h-5v6h5c0 3-2 5-4 6",
  callout: "M12 7v5m0 4h.01M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0",
  image: "M3 4h18v16H3ZM3 17l6-6 4 4 3-3 5 5M16 8h.1",
  diagram: "M8 3h8v5H8ZM2 16h7v5H2Zm13 0h7v5h-7ZM12 8v4M5 16v-4h14v4",
  timeline: "M4 3v17h17M8 6h6M10 10h9M15 14h6",
  code: "m7 7-5 5 5 5m10-10 5 5-5 5M14 4l-4 16",
  divider: "M3 12h18", spacer: "M4 4h16M4 20h16M12 8v8",
  button: "M3 7h18v10H3ZM8 12h8", embed: "M12 4H4v16h16v-8M14 4h6v6m0-6-10 10",
  note: "M5 4h14q2 0 2 2v10q0 2-2 2h-9l-5 4v-4q-2 0-2-2V6q0-2 2-2ZM8 9h8m-8 4h5",
  history: "M3 10a9 9 0 1 1 1 7M3 5v5h5m4-3v6l4 2",
  agent: "M5 6h14q2 0 2 2v10H3V8q0-2 2-2ZM9 11v2m6-2v2M12 3v3M8 21h8",
  present: "M6 4l13 8-13 8Z", export: "M12 15V3m-5 5 5-5 5 5M4 13v7h16v-7",
  undo: "M8 5 3 10l5 5M4 10h10q6 0 6 5t-6 5", redo: "m16 5 5 5-5 5m4-5H10q-6 0-6 5t6 5",
  close: "M6 6l12 12M6 18 18 6", check: "m4 12 5 5L20 6",
  more: "M5 12h.3M12 12h.3M19 12h.3",
  inspect: "M3 4h18v16H3ZM14 4v16",
  copy: "M8 8h12v13H8ZM16 8V3H3v13h5",
  trash: "M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7",
  edit: "m4 16 12-12 4 4L8 20H4ZM14 6l4 4",
  gallery: "M3 4h8v7H3ZM15 4h6v7h-6ZM3 15h8v5H3Zm12 0h6v5h-6Z",
  search: "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0m-2 5 6 6",
  grab: "M9 5h.2M15 5h.2M9 12h.2M15 12h.2M9 19h.2M15 19h.2",
  focus: "M4 9V4h5m6 0h5v5M4 15v5h5m6 0h5v-5",
  collapse: "M9 3v6H3m12-6v6h6M3 15h6v6m6 0v-6h6",
  dark: "M19 16A9 9 0 0 1 8 4a9 9 0 1 0 11 12Z",
  alignLeft: "M4 5h16M4 10h10M4 15h16M4 20h12",
  alignCenter: "M4 5h16M7 10h10M4 15h16M6 20h12",
  alignRight: "M4 5h16M10 10h10M4 15h16M8 20h12",
  bold: "M6 4h7a4 4 0 1 1 0 8H6ZM6 12h8a4 4 0 1 1 0 8H6Z",
  italic: "M10 4h9M5 20h9M15 4 9 20",
  save: "M20 12v8H4V4h12M9 10l3 3 9-9",
  help: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M9 9a3 3 0 1 1 4 3c-1 .4-1 1-1 2m0 3h.1",
};

export function icon(name, size = 18) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  for (const [k,v] of Object.entries({
    viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", "stroke-width": ["more","grab"].includes(name) ? 3.2 : 1.8,
    "stroke-linecap": "round", "stroke-linejoin": "round", width: size, height: size, "aria-hidden": true,
  })) svg.setAttribute(k, v);
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", icons[name] || icons.add);
  svg.append(path);
  return svg;
}

export function button(name, label, action, text = "", cls = "") {
  const b = el("button", {
    type: "button", class: "btn " + cls, title: label, "aria-label": label,
    "data-action": typeof action === "string" ? action : null,
  }, name && icon(name), text && el("span", { text }));
  if (typeof action === "function") b.onclick = e => guard(() => action(e));
  return b;
}

export const sep = () => el("span", { class: "sep", "aria-hidden": true });
export const hint = text => el("p", { class: "hint", text });
export const row = (...items) => el("div", { class: "row" }, ...items);
let timeout;
export function toast(message) {
  const t = $("#toast");
  t.textContent = message instanceof Error ? message.message : String(message);
  t.hidden = false;
  clearTimeout(timeout);
  timeout = setTimeout(() => { t.hidden = true; }, 4800);
}
export async function guard(fn) {
  try { return await fn(); }
  catch (err) { toast(err); return null; }
}

export function modal(title, ...children) {
  const d = el("dialog", { class: "modal", "aria-label": title });
  const close = () => d.close();
  d.append(el("header", {}, el("h2", { text: title }), button("close", "Close", close)), ...children);
  d.addEventListener("close", () => d.remove(), {once: true});
  d.addEventListener("click", e => {
    if (d.getAttribute("closedby")==="none") return;
    const rect = d.getBoundingClientRect();
    if (e.target === d && (e.clientX < rect.left || e.clientX > rect.right || e.clientY < rect.top || e.clientY > rect.bottom)) close();
  });
  document.body.append(d);
  d.showModal();
  return d;
}

export function confirmAction(message, ok = "Continue") {
  return new Promise(resolve => {
    const d = modal("Confirm change", el("p", {text:message}),
      row(button(null, "Cancel", () => d.close(), "Cancel"), button(null, ok, () => d.close("yes"), ok, "primary")));
    d.addEventListener("close", () => resolve(d.returnValue === "yes"), {once:true});
  });
}
