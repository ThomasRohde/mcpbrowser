import { $, $$, el, button, guard, toast, sep, confirmAction, modal, hint } from "./ui.js";
import { blockSummary, BLOCK_TYPES, clone, newId, normalizeBlock } from "./model.js";
import { blockAt, copies, treeIds } from "./commands.js";
import { bindGestures } from "./gestures.js";

const fields = { heading:"text", text:"text", callout:"text", quote:"text", code:"code", stat:"value", list:"items", button:"label", group:"title", image:"caption" };
export const fieldFor = block => fields[block?.type];
const interactive = "input,select,button,textarea,summary,a,[role=button],[contenteditable]";
const clipboardTag = "WebMCP Canvas blocks\n";

function selectedRoots(ui) {
  return ui.s.doc.blocks.filter(b => {
    if (!ui.selection.has(b.id)) return false;
    for (let p = b.parent; p; p = blockAt(ui.s.doc, p).parent) if (ui.selection.has(p)) return false;
    return true;
  });
}

function toolbar(ui) {
  const bar = $("#toolbar");
  const resize = $("#resize");
  const b = ui.current();
  const multi = ui.selection.size > 1;
  bar.hidden = resize.hidden = true;
  if (ui.mode !== "edit" || !b || ui.preview || ui.drawing) return;
  const btn = button;
  const parent = b.parent && blockAt(ui.s.doc,b.parent);
  const items = ui.inline ? [
    ...(["text","heading","callout","quote"].includes(b.type) ? [
      btn("bold","Bold (Ctrl+B)","bold"),btn("italic","Italic (Ctrl+I)","italic"),btn("code","Inline code","inline-code"),sep(),
    ] : []),
    btn("close","Cancel edit (Escape)","cancel"),btn("check","Save edit (Ctrl+Enter)","commit","Done","primary"),
  ] : [
    btn("grab","Drag to move","grab","","grab"),sep(),
    multi ? el("strong",{text:ui.selection.size+" selected"}) : btn("edit","Edit (Enter)","edit",b.type,"type"),
    parent && btn("up","Select containing group","parent"),
    btn("inspect","Properties (P)","inspect"),btn("note","Add note (C)","note"),
    multi ? btn("group","Group (Ctrl+G)","group") : b.type === "group" && btn("group","Ungroup (Ctrl+Shift+G)","ungroup"),
    btn("copy","Duplicate (Ctrl+D)","duplicate"),btn("trash","Delete selection","delete"),
  ];
  bar.replaceChildren(...items.filter(Boolean));
  bar.hidden = false;
  resize.hidden = multi || !!ui.inline;
  positionTools(ui);
}

export function positionTools(ui) {
  const bar = $("#toolbar");
  const n = ui.nodes.get(ui.focused);
  if (!n || bar.hidden) return;
  const stage = ui.stage.getBoundingClientRect();
  const box = n.getBoundingClientRect();
  const r = $("#resize");
  const offscreen = box.bottom < stage.top + 6 || box.top > stage.bottom - 8 || box.right < stage.left || box.left > stage.right;
  bar.style.visibility = offscreen ? "hidden" : "";
  bar.style.maxWidth = Math.max(100,stage.width - 14) + "px";
  bar.style.left = Math.max(stage.left + 6, Math.min(box.left,stage.right - bar.offsetWidth - 8)) + "px";
  const above = box.top - bar.offsetHeight - 10;
  const top = above >= stage.top + 5 ? above : box.bottom + bar.offsetHeight + 10 < stage.bottom ? box.bottom + 10 : stage.top + 6;
  bar.style.top = top + "px";
  r.style.visibility = offscreen || box.right > stage.right || box.bottom > stage.bottom ? "hidden" : "";
  r.style.left = box.right - 6 + "px";
  r.style.top = box.bottom - 6 + "px";
}

function select(ui, ids, { reveal = false, focus = false, keepPoint = false } = {}) {
  const chosen = ids.filter(id => ui.nodes.has(id));
  const changed = [...ui.selection].join(",") !== chosen.join(",");
  ui.selection = new Set(chosen);
  ui.focused = chosen.at(-1) || null;
  if (!keepPoint && changed) ui.point = null;
  if (changed) {
    ui.region = null;
    ui.highlight = null;
    if (["inspect","layers","notes"].includes(ui.panel)) ui.refreshPanel(true);
    $("#live").textContent = chosen.length ? chosen.length + " selected. " + blockSummary(ui.current()) : "Selection cleared";
  }
  for (const [id, n] of ui.nodes) {
    n.classList.toggle("selected", ui.selection.has(id));
    n.tabIndex = id === (ui.focused || ui.s.doc.blocks[0]?.id) ? 0 : -1;
  }
  toolbar(ui);
  const n = ui.nodes.get(ui.focused);
  if (reveal) n?.scrollIntoView({block:"center",inline:"nearest"});
  if (focus) n?.focus({preventScroll:true});
  positionTools(ui);
}

function textSelection(ui) {
  if (ui.inline) {
    const { input, id, key } = ui.inline;
    const { selectionStart:start,selectionEnd:end } = input;
    return end > start ? {id,field:key,start,end,text:input.value.slice(start,end).slice(0,2000),draft:true} : null;
  }
  const range = getSelection();
  if (!range?.rangeCount || range.isCollapsed || !ui.page.contains(range.anchorNode)) return null;
  const node = range.anchorNode.parentElement?.closest(".cv-block");
  if (!node || !node.contains(range.focusNode)) return null;
  return { id:node.dataset.id, text:range.toString().slice(0,2000) };
}

function beginInline(ui, cell, replaceText) {
  const b = ui.current();
  if (!b || ui.inline || ui.preview || ui.mode !== "edit") return;
  const n = ui.nodes.get(b.id);
  let key = fields[b.type];
  let original;
  if (cell && b.type === "table") {
    const row = Number(cell.dataset.row), col = Number(cell.dataset.col);
    if (b.props.source || col >= b.props.columns.length) return toast("Edit this cell in its source table or computed column.");
    original = b.props.rows[row][col];
    key = "rows";
  } else {
    if (!key || ui.selection.size !== 1) return ui.openPanel("inspect");
    original = b.props[key];
  }
  const value = Array.isArray(original) ? original.join("\n") : String(original ?? "");
  const input = el("textarea", { class:"inline-editor", rows:1, "aria-label":"Edit " + (cell ? "cell" : b.type), spellcheck:b.type !== "code" });
  input.value = replaceText ?? value;
  const host = cell || n;
  ui.inline = { id:b.id, key, input, host, block:b, cell, value, original, docId:ui.s.doc.id };
  if (cell) cell.replaceChildren(input);
  else {
    const type = n.querySelector("h1,h2,h3,.cv-stat-value,.cv-quote,.cv-text,.cv-code,.cv-callout");
    if (type) input.style.font = getComputedStyle(type).font;
    if (b.type === "group") n.querySelector(".cv-section").prepend(input);
    else n.replaceChildren(input);
  }
  n.classList.add("editing");
  const grow = () => {
    input.style.height = "auto";
    input.style.height = (input.scrollHeight + 4) + "px";
    ui.highlight = textSelection(ui);
    positionTools(ui);
  };
  input.oninput = grow;
  input.onblur = () => { if (ui.inline?.input === input) guard(() => finish(ui)); };
  input.onkeydown = e => {
    if (e.isComposing) return;
    if (e.key === "Escape") { e.preventDefault(); finish(ui,true); }
    else if (e.key === "Enter" && (cell || e.ctrlKey || e.metaKey || (!e.shiftKey && ["heading","stat","group","button"].includes(b.type)))) {
      e.preventDefault(); guard(() => finish(ui));
    } else if ((e.ctrlKey || e.metaKey) && ["b","i"].includes(e.key.toLowerCase())) {
      e.preventDefault(); format(ui,e.key.toLowerCase() === "b" ? "**" : "*");
    }
  };
  input.focus();
  if (replaceText == null) {
    const selected = ui.highlight?.text;
    if (selected && value.includes(selected)) input.setSelectionRange(value.indexOf(selected),value.indexOf(selected)+selected.length);
    else input.select();
  }
  grow();
  toolbar(ui);
}

function format(ui, token) {
  const input = ui.inline?.input;
  if (!input) return;
  const a = input.selectionStart, b = input.selectionEnd;
  const inner = input.value.slice(a,b);
  input.setRangeText(token + inner + token, a,b,"select");
  input.setSelectionRange(a + token.length,b + token.length);
  input.focus();
  input.dispatchEvent(new Event("input"));
}

async function finish(ui, cancel = false) {
  const edit = ui.inline;
  if (!edit) return;
  const {input, id, key, value, block, cell} = edit;
  const next = input.value;
  ui.inline = null;
  ui.highlight = null;
  const n = ui.nodes.get(id);
  if (n) { n._bodyKey = null; n.classList.remove("editing"); }
  if (cancel || next === value) { ui.render(); return; }
  let patch;
  try {
    const current = ui.s.doc.blocks.find(b => b.id === id);
    if (edit.docId !== ui.s.doc.id || current?.type !== block.type ||
        JSON.stringify(current.props[key]) !== JSON.stringify(block.props[key])) {
      throw Error("Another edit changed this field. Your draft was kept here to copy.");
    }
    if (cell) {
      const rows = clone(block.props.rows);
      const numeric = next.trim() !== "" && Number.isFinite(Number(next));
      rows[+cell.dataset.row][+cell.dataset.col] = numeric && typeof edit.original === "number" ? Number(next) : next;
      patch = {rows};
    } else patch = { [key]: key === "items" ? next.split("\n") : next };
    await ui.s.edit([{action:"update",id,props:patch}],{summary:"Edited " + (cell ? "table cell" : block.type)});
    if (n && !n._bodyKey) ui.render();
  } catch (err) {
    ui.render();
    const draft = el("textarea", {class:"field",rows:5,"aria-label":"Unsaved draft"});
    draft.value = next;
    modal("Unsaved draft",hint(err.message),draft);
    draft.select();
  }
}

async function insert(ui, type, custom) {
  const existing = new Set(ui.s.doc.blocks.map(b => b.id));
  const base = type === "stat" ? "metric" : type === "control" ? "input" : type;
  let id = base;
  for (let i=2;existing.has(id);i++) id = base + i;
  const picked = ui.current();
  const region = ui.region;
  const currentGroup = picked?.type === "group" && !ui.append ? picked.id : picked?.parent || "";
  const parent = region?.parent ?? (ui.append ? "" : currentGroup);
  const position = picked && !ui.append && !region && parent === picked.parent ? { after:picked.id } : undefined;
  ui.append = false;
  const action = {
    action:"add", id, type, props:clone(BLOCK_TYPES[type].example), parent, position,
    ...(["stat","control"].includes(type) && {span:4}),
    ...(region && { box:{x:region.x,y:region.y,h:region.h},span:region.w }),
    ...custom,
  };
  if (parent && blockAt(ui.s.doc,parent).props.layout === "board" && !action.box) {
    const y = Math.max(0,...ui.s.doc.blocks.filter(b=>b.parent === parent).map(b=>(b.box?.y||0)+(b.box?.h||4)));
    action.box = {x:0,y,h:5};
    action.span ??= 4;
  }
  await ui.s.edit([action],{summary:"Added " + (action.props?.layout === "board" ? "board" : type)});
  ui.select([id],{focus:true,reveal:true});
  if (!custom && ["heading","text","quote"].includes(type)) beginInline(ui);
  else if (!custom && !["divider","spacer","group"].includes(type)) ui.openPanel("inspect");
}

function copy(ui) {
  const ids = treeIds(ui.s.doc,ui.selection);
  return ui.s.doc.blocks.filter(b=>ids.has(b.id));
}

async function paste(ui, source) {
  if (!source.length) return;
  const roots = new Set(source.map(b => b.id));
  const parent = ui.current()?.parent ?? "";
  const ops = copies(source,parent,ui.current()?.id);
  await ui.s.edit(ops,{summary:"Copied " + ops.length + " blocks"});
  ui.select(ops.filter((a,i)=>!roots.has(source[i].parent)).map(a=>a.id),{reveal:true});
}

async function arrange(ui, action) {
  const { s } = ui;
  const roots = selectedRoots(ui);
  if (!roots.length) return;
  const first = roots[0];
  const parent = first.parent;
  const ops = [];
  let ids = [];
  if (action === "group") {
    if (roots.some(b => b.parent !== parent)) throw Error("Choose blocks in the same section.");
    const id = newId("group");
    ops.push({ action:"add",type:"group",id,parent,props:{layout:"grid"},position:{before:first.id} });
    for (const b of roots) ops.push({action:"update",id:b.id,parent:id,box:null});
    ids = [id];
  } else if (action === "ungroup") {
    if (first.type !== "group") throw Error("Choose a group to ungroup.");
    for (const b of s.doc.blocks.filter(b => b.parent === first.id)) {
      ops.push({action:"move",id:b.id,position:{before:first.id},parent,box:null});
      ids.push(b.id);
    }
    ops.push({action:"delete",id:first.id});
  } else if (action === "delete") {
    const count = treeIds(s.doc,roots.map(b=>b.id)).size;
    const revision = s.revision;
    if (count > 1 && !await confirmAction("Remove " + count + " blocks, including nested content? You can undo this.","Remove")) return;
    s.check(revision);
    for (const b of roots) ops.push({action:"delete",id:b.id});
  } else {
    const list = s.doc.blocks.filter(b=>b.parent === parent);
    const offset = action === "earlier" ? -1 : 1;
    const near = list[list.indexOf(first)+offset];
    if (!near) return;
    ops.push({action:"move",id:first.id,position:{[offset === -1 ? "before" : "after"]:near.id}});
    ids = [first.id];
  }
  await s.edit(ops,{summary:({group:"Grouped blocks",ungroup:"Ungrouped blocks",delete:"Removed selection"})[action]||"Moved block"});
  ui.select(ids,{reveal:true,focus:true});
}

function shortcuts(ui,e) {
  if (e.defaultPrevented || e.isComposing || $("dialog[open]")) return;
  if (ui.preview) { if (e.key === "Escape") ui.command("dismiss"); return; }
  const key = e.key.toLowerCase();
  const mod = e.ctrlKey || e.metaKey;
  if (e.target.closest("input,textarea,select,[contenteditable]")) return;
  if (ui.mode !== "edit") {
    if (key === "escape") ui.command("exit");
    else if (ui.mode === "present" && !e.target.closest(".cv-viz")) {
      if (key === "arrowright" || key === "pagedown") ui.command("next");
      if (key === "arrowleft" || key === "pageup") ui.command("previous");
    }
    return;
  }
  if (e.target.closest(".cv-viz") && !mod && key !== "escape") return;
  let cmd;
  if (mod) cmd = ({z:e.shiftKey?"redo":"undo",y:"redo",k:"palette",d:"duplicate",g:e.shiftKey?"ungroup":"group",a:"all",s:"snapshot",enter:"present"})[key];
  else if (e.altKey) cmd = ({arrowup:"earlier",arrowdown:"later"})[key];
  else if (!e.target.closest("button,a,summary,[role=button]")) cmd = ({"/":"insert","?":"help",enter:"edit",delete:"delete",backspace:"delete",p:"inspect",c:"note",f:"focus",r:"draw",escape:"escape"})[key];
  else if (key === "escape") cmd = "escape";
  if (cmd) { e.preventDefault(); ui.command(cmd); return; }
  if (key === "escape" || mod || e.altKey || !["arrowup","arrowdown","arrowleft","arrowright"].includes(key)) return;
  if (!ui.stage.contains(e.target)) return;
  e.preventDefault();
  const list = [...ui.nodes.keys()];
  const i = list.indexOf(ui.focused);
  const next = list[i + (["arrowup","arrowleft"].includes(key) ? -1 : 1)];
  if (next) ui.select(e.shiftKey ? [...ui.selection,next] : [next],{reveal:true,focus:true});
}

export function bindEditing(ui) {
  ui.current = () => ui.s.doc?.blocks.find(b=>b.id === ui.focused);
  ui.select = (ids,opts) => select(ui,ids,opts);
  ui.insert = (type,custom) => insert(ui,type,custom);
  ui.finish = cancel => finish(ui,cancel);
  ui.roots = () => selectedRoots(ui);
  ui.editActions = {
    edit: () => beginInline(ui,ui.point?.row != null && ui.point?.id === ui.focused ?
      $$("td",ui.nodes.get(ui.focused)).find(n => +n.dataset.row === ui.point.row && ui.current().props.columns?.[+n.dataset.col] === ui.point.column) : null),
    commit: () => finish(ui), cancel: () => finish(ui,true),
    bold: () => format(ui,"**"), italic: () => format(ui,"*"), "inline-code": () => format(ui,"`"),
    duplicate: () => paste(ui,copy(ui)), parent: () => ui.select([ui.current()?.parent],{focus:true}),
    all: () => ui.select(ui.s.doc.blocks.filter(b=>!b.parent).map(b=>b.id)),
    escape: () => {
      if (ui.drawing) ui.setDrawing(false);
      else if (ui.panel) ui.closePanel();
      else { ui.select([]); ui.region = null; ui.stage.focus(); }
    },
    ...Object.fromEntries(["delete","group","ungroup","earlier","later"].map(k=>[k,()=>arrange(ui,k)])),
  };
  $("#toolbar").onpointerdown = e => { if (!e.target.closest(".grab")) e.preventDefault(); };
  ui.stage.addEventListener("scroll",()=>positionTools(ui),{passive:true});
  window.addEventListener("resize",()=>positionTools(ui));
  new ResizeObserver(()=>positionTools(ui)).observe(ui.page);
  document.addEventListener("selectionchange", () => {
    if (ui.mode !== "edit" || ui.preview) return;
    const data = textSelection(ui);
    if (data && !ui.selection.has(data.id)) ui.select([data.id]);
    ui.highlight = data;
  });
  document.addEventListener("keydown", e => shortcuts(ui,e));
  document.addEventListener("copy", e => {
    if (!ui.selection.size || ui.mode !== "edit" || ui.preview || ui.inline || !getSelection().isCollapsed || e.target.closest("input,textarea,select") || $("dialog[open]")) return;
    e.preventDefault();
    e.clipboardData.setData("text/plain",clipboardTag + JSON.stringify(copy(ui)));
    toast("Selection copied");
  });
  document.addEventListener("paste",e=>{
    if (ui.mode !== "edit" || ui.inline || ui.preview || e.target.closest("input,textarea,select") || $("dialog[open]")) return;
    const text = e.clipboardData.getData("text/plain");
    if (!text) return;
    e.preventDefault();
    guard(() => {
      if (text.startsWith(clipboardTag)) return paste(ui,JSON.parse(text.slice(clipboardTag.length)).map(normalizeBlock));
      return ui.insert("text",{props:{text}});
    });
  });
  ui.page.addEventListener("dblclick",e=>{
    if (e.target.closest(interactive) || ui.mode !== "edit" || ui.preview) return;
    const n = e.target.closest(".cv-block");
    if (n) { ui.select([n.dataset.id]); beginInline(ui,e.target.closest("td")); }
  });
  ui.page.addEventListener("click",e=>{
    if (ui.preview || ui.mode !== "edit" || ui.drawing || ui.inline || !(e.shiftKey || e.ctrlKey || e.metaKey)) return;
    const node = e.target.closest(".cv-block");
    if (!node) return;
    e.preventDefault();
    e.stopPropagation();
    const choice = new Set(ui.selection);
    const id = node.dataset.id;
    if (choice.has(id)) choice.delete(id); else choice.add(id);
    ui.select([...choice]);
  },true);
  ui.stage.addEventListener("click",e=>{
    if (ui.mode !== "edit" || ui.preview || ui.suppressClick || ui.drawing || e.target.closest(interactive)) return;
    const n = e.target.closest(".cv-block");
    if (!n) { if (!e.target.closest("#welcome")) ui.select([]); return; }
    ui.select([n.dataset.id]);
  });
  bindGestures(ui);
}
