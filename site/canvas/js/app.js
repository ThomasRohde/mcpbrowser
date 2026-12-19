import { $, $$, el, button, guard, toast, sep, modal } from "./ui.js";
import { Session } from "./session.js";
import { BLOCK_TYPES, contentOf, scopeCss, EXPORT_FORMAT } from "./model.js";
import { download, fileName } from "./export.js";
import { blockAt } from "./commands.js";
import { renderDoc } from "./render.js";
import { bindEditing, positionTools } from "./editor.js";
import { bindPanels } from "./panels.js";
import { exportMenu, files, gallery, help, palette, pickFile, welcome } from "./library.js";
import { buildTools, registerTools } from "./tools.js";
import { EXAMPLES } from "./gallery.js";
import { home } from "./home.js";
import { calculate } from "./calc.js";
import { native, Runtime } from "./runtime.js";
import { liveOptions } from "./live-view.js";
import { connections, install, manage, runApp, notice } from "./placements.js";
import { offer, receive } from "./handoff.js";

const slot=native && new URLSearchParams(location.hash.slice(1)).get("app");
const s = slot?null:new Session();
const stage = $("#stage"), page = $("#page"), title = $("#title");
const ui = {
  s, stage, page, nodes:new Map(), selection:new Set(), focused:null, mode:"edit",
  point:null, highlight:null, region:null, panel:null, inline:null, zoom:1,
  preview:null, tables:Object.create(null), host:null, tools:[], frame:0,
  formDrafts:new Map(), noteDrafts:new Map(),
};
if (s) ui.runtime=new Runtime(preserve=>{
  if (!s.doc || ui.preview || s.atHome) return;
  paint(s.doc,preserve);
  if (ui.mode==="edit") ui.select([...ui.selection],{keepPoint:true});
  sync();
});

function saveStatus() {
  const status = $("#save");
  if (s.atHome) { status.textContent = ""; return; }
  const draft = ui.inline?.dirty || ui.formDrafts.size || ui.noteDrafts.size || (document.activeElement===title && title.value!==s.doc?.title);
  status.toggleAttribute("data-draft",!!draft);
  status.textContent = ui.savingTitle ? "Saving…" : draft ? (ui.inline?.backedUp ? "Draft in this tab" : "Unsaved draft") : "Saved locally";
}

function setupChrome() {
  $("#actions").append(
    button("agent","Agent access","agent","WebMCP","host"),
    button("history","History and proposals","history"),
    button("note","Notes","notes"),
    button("connect","Connections","connections"),
    ...(native?[button("install","Install Canvas","install","Install")]:[]),
    sep(),button("present","Presentation (Ctrl+Enter)","present","Present"),
    button("export","Export","export","Export","primary"),button("more","More commands","palette"));
  $("#dock").append(
    button("plus","Insert a block (/)","insert","","primary"),
    button("text","Add text","text"), button("board","Sketch a layout (R)","draw"),
    button("table","Import CSV, TSV or JSON","data"),sep(),
    button("layers","Outline","layers"),button("inspect","Properties (P)","inspect"),sep(),
    button("undo","Undo (Ctrl+Z)","undo"),button("redo","Redo (Ctrl+Y)","redo"));
  $("#zoom").append(
    button("minus","Zoom out","out"),button(null,"Reset zoom","reset","100%"),button("plus","Zoom in","in"),sep(),
    button("focus","Focus mode (F)","focus"),button("help","Keyboard shortcuts (?)","help"));
  ui.toolsButtons = Object.fromEntries($$("[data-action]").map(n=>[n.dataset.action,n]));
  ui.toolsButtons.notes.append(el("small",{hidden:true}));
  document.documentElement.dataset.appearance = localStorage.getItem("canvas-ui") || (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light");
  s.reviewOnly = localStorage.getItem("canvas-review") === "yes";
  welcome(ui);
}

function sync() {
  const d = s.doc;
  if (!d) return;
  const btn = ui.toolsButtons;
  btn.undo.disabled = !d.undo.length;
  btn.redo.disabled = !d.redo.length;
  btn.present.disabled = !d.blocks.length;
  btn.connections.classList.toggle("connected",ui.runtime.connected);
  btn.connections.title=ui.runtime.connected?"Connected to Ternlet":"Connections";
  for (const k of ["history","notes","agent","inspect","layers"]) btn[k].classList.toggle("active",ui.panel === k);
  const pending = s.pending.length;
  let review = $("#pending");
  if (pending && !review) {
    review = button("check","Review agent proposals","proposals","Review","proposal");
    review.id = "pending";
    $("#actions").prepend(review);
  }
  if (review) {
    review.hidden = !pending;
    $("span",review).textContent = "Review " + pending;
  }
  const count = d.threads.filter(t=>!t.resolved).length;
  const bubble = $("small",btn.notes);
  bubble.textContent = count;
  bubble.hidden = !count;
  btn.agent.classList.toggle("available", !!ui.host);
  btn.agent.title = ui.host ? ui.tools.length + " WebMCP tools registered" : "Agent access · No host detected";
  btn.reset.querySelector("span").textContent = Math.round(ui.zoom*100)+"%";
  document.body.dataset.mode = ui.mode;
  document.body.classList.toggle("previewing",!!ui.preview);
  saveStatus();
  if (document.activeElement !== title) title.value = d.title;
  if (!ui.receiving) document.title = s.atHome ? "Ternlet Canvas" : d.title + " · Ternlet Canvas";
  requestAnimationFrame(()=>{positionTools(ui); renderPins();});
}

function renderPins() {
  const pins = $("#pins");
  pins.replaceChildren();
  if (ui.mode !== "edit" || ui.preview || !s.doc) return;
  const origin = $("#sheet").getBoundingClientRect();
  const used = new Map();
  for (const [i,t] of s.doc.threads.filter(t=>!t.resolved).entries()) {
    const n = ui.nodes.get(t.target);
    if (!n) continue;
    const rect = n.getBoundingClientRect();
    const pin = button("note","Show note " + (i+1),async()=>{
      ui.select([t.target]);
      ui.region = t.region ? {...t.region,parent:t.target} : null;
      ui.renderPins();
      await ui.openPanel("notes");
      $('[data-thread="' + t.id + '"]')?.scrollIntoView({block:"center"});
    },"","pin");
    pin.dataset.target = t.target;
    pin.title = t.text;
    const offset = used.get(t.target)||0;
    const board = t.region && n.querySelector(".cv-board");
    const grid = board?.getBoundingClientRect();
    const spatial = grid && board.clientWidth>570;
    const top = spatial ? grid.top+t.region.y*32*ui.zoom : rect.top;
    const right = spatial ? grid.left+grid.width*(t.region.x+t.region.w)/12 : rect.right;
    const across = Math.max(1,Math.floor(rect.width/ui.zoom/30));
    pin.style.top = (top-origin.top)/ui.zoom + (spatial ? 0 : Math.floor(offset/across)*30) + "px";
    pin.style.left = Math.max(0,(right-origin.left)/ui.zoom-28-(spatial ? 0 : offset%across*30))+"px";
    used.set(t.target,offset+1);
    pins.append(pin);
  }
  if (ui.region) {
    const g = ui.region;
    const board = ui.nodes.get(g.parent)?.querySelector(".cv-board");
    if (!board || board.clientWidth<=570) return;
    const rect = board.getBoundingClientRect();
    const mark = el("div",{class:"region"});
    Object.assign(mark.style,{
      left:(rect.left-origin.left+rect.width*g.x/12)/ui.zoom+"px", top:(rect.top-origin.top)/ui.zoom+32*g.y+"px",
      width:rect.width*g.w/(12*ui.zoom)+"px",height:32*g.h+"px",
    });
    pins.append(mark);
  }
}

function trial(id, props) {
  if (!ui.preview && ui.runtime.temporaryInputs) return ui.runtime.change(id,props.value,id);
  const doc = ui.preview?.draft || s.doc;
  const draft = { ...doc, blocks:doc.blocks.map(b=>b.id===id?{...b,props:{...b.props,...props}}:b) };
  paint(draft,id);
}
function inputChanged(id,props) {
  if (!ui.preview && ui.runtime.temporaryInputs) return ui.runtime.change(id,props.value);
  if (ui.preview) {
    Object.assign(blockAt(ui.preview.draft,id).props,props);
    return paint(ui.preview.draft);
  }
  guard(async()=>{
    try {
      await s.edit([{action:"update",id,props}],{summary:"Changed " + (blockAt(s.doc,id).props.label || id)});
    } catch (e) { render(); throw e; }
  });
}
function paint(doc,preserve) {
  const runtime=ui.runtime;
  const presented=ui.preview?doc:runtime.project(doc);
  const view = renderDoc(page,$("#custom"),presented,{
    ...(ui.preview ? {previewConnections:true} : liveOptions(runtime)),
    editable:ui.mode==="edit" && !ui.preview, tables:ui.preview?.tables ?? ui.tables, preserve:preserve || ui.inline?.id,
    onInput:trial, onChange:inputChanged, onError:toast,
    onPoint:(b,detail)=>{
      if (ui.mode !== "edit" || ui.preview || runtime.active) return;
      ui.select([b.id]);
      ui.point = { ...detail, id:b.id };
    },
  });
  ui.nodes = view.nodes;
  ui.model = presented===doc?view.model:calculate(doc);
  if (doc === s.doc) ui.committed = ui.model;
  if (ui.preview) $("#connectionNotice").hidden=true;
  else notice(runtime,()=>connections(ui),ui);
  if (ui.mode === "present") applyFrame();
}

function activity(message) {
  const status = $("#top .space");
  status.textContent = message;
  clearTimeout(ui.activityTimer);
  ui.activityTimer = setTimeout(()=>{status.textContent = "";},4800);
}

function render(event = {}) {
  const was = ui.committed;
  const doc = ui.preview?.draft || s.doc;
  const empty = !doc.blocks.length;
  $("#home").hidden = !s.atHome;
  $("#welcome").hidden = !empty || s.atHome;
  $("#sheet").hidden = empty;
  $("#sheet").style.maxWidth = doc.theme.maxWidth+"px";
  $("#sheet").style.zoom = ui.mode === "present" ? 1 : ui.zoom;
  $("#append").hidden = empty;
  paint(doc);
  if (event.previous && ui.point && JSON.stringify(was?.resolved[ui.point.id]) !== JSON.stringify(ui.committed.resolved[ui.point.id])) ui.point = null;
  if (ui.mode === "edit" && !ui.preview) ui.select([...ui.selection],{keepPoint:true});
  if (ui.mode !== "edit" || ui.preview) $("#toolbar").hidden = $("#resize").hidden = true;
  if (event.change?.actor === "agent") {
    const ids = [...event.ids];
    for (const id of ids) {
      const n = ui.nodes.get(id);
      if (!n) continue;
      n.classList.add("agent-edit");
      setTimeout(()=>n.classList.remove("agent-edit"),2000);
    }
    activity("Agent · " + event.change.summary);
  }
  sync();
  ui.refreshPanel();
}

function onChange(event) {
  ui.runtime.bind(s.doc);
  if (ui.runtime.active) ui.point=ui.highlight=null;
  // An agent can turn the unsaved starting revision into a document with
  // a first edit, proposal or snapshot, without issuing canvas_create.
  const leavingHome = ui.mode === "home" && !s.atHome;
  if (event.opened || leavingHome) {
    $("#continueAgent")?.remove();
    $("#toast").hidden = true;
    $("#top .space").textContent = "";
    if (s.atHome) {
      if (!ui.receiving && location.hash) history.replaceState(null,"",location.pathname+location.search);
      home(ui);
    } else if (!ui.receiving) {
      const link = "#doc="+encodeURIComponent(s.doc.id);
      if (leavingHome && !location.hash) history.pushState(null,"",link);
      else history.replaceState(null,"",link);
    }
    ui.selection.clear();
    ui.savedDrafts ??= new Map();
    let drafts = ui.savedDrafts.get(s.doc.id);
    if (!drafts) {
      drafts = {formDrafts:new Map(),noteDrafts:new Map()};
      if (!s.atHome) ui.savedDrafts.set(s.doc.id,drafts);
    }
    Object.assign(ui,drafts);
    Object.assign(ui,{ focused:null,region:null,highlight:null,point:null,inline:null,mode:s.atHome?"home":"edit",frame:0,zoom:1,beforeDrawing:null,tables:Object.create(null),preview:null });
    page.replaceChildren();
    ui.closePanel();
    ui.setDrawing(false);
    $("#review").hidden = $("#present").hidden = true;
    stage.scrollTop=stage.scrollLeft=0;
    if (s.doc.css && !scopeCss(s.doc.css)) toast("Custom CSS was preserved but is disabled. Check Page design.");
  }
  if (ui.preview && ui.preview.revision !== s.revision) {
    ui.preview = null;
    $("#review").hidden = true;
    toast("Page changed. Review the latest version.");
  }
  if (event.proposal) activity("New proposal · " + event.proposal.summary);
  if (event.library && !leavingHome) {
    if (ui.preview && !s.pending.some(p=>p.id === ui.preview.id)) dismiss();
    sync();
    ui.refreshPanel();
  } else {
    render(event);
    if (event.opened && !s.atHome) ui.recover();
  }
}

function showPreview(id) {
  const {item,tx} = s.preview(id);
  $("#toast").hidden = true;
  ui.preview = { id, revision:s.revision, draft:tx.doc, tables:Object.create(null) };
  const b = $("#review");
  b.hidden = false;
  b.replaceChildren(el("strong",{text:"Preview"}),el("span",{text:item.summary}),
    button("close","Close preview","dismiss"),button(null,"Reject proposal","reject","Reject"),
    button("check","Accept proposal","accept","Accept","primary"));
  render();
  const first = item.ops.find(op=>op.block)?.block.id;
  ui.nodes.get(first)?.scrollIntoView({block:"center"});
}

function dismiss() {
  ui.preview = null;
  $("#review").hidden = true;
  render();
}

function frames() {
  return s.doc.blocks.filter(b=>!b.parent && b.type==="group" && b.props.frame);
}

function revealFrame(node) {
  if (ui.mode !== "present" || node.getClientRects().length) return;
  const index = frames().findIndex(b => ui.nodes.get(b.id)?.contains(node));
  if (index < 0) throw Error("That element is outside the presentation frames. Exit Present to view it.");
  ui.frame = index;
  applyFrame();
}

function applyFrame() {
  const list = frames();
  ui.frame = Math.max(0,Math.min(list.length-1,ui.frame));
  for (const n of $(".cv-root").children) n.hidden = !!list.length && n.dataset.id !== list[ui.frame].id;
  const bar = $("#present");
  bar.hidden = false;
  const {background, text, mode} = s.doc.theme;
  stage.style.setProperty("--paper-view", background || (mode === "dark" ? "#161e2d" : "#fff"));
  stage.style.setProperty("--ink-view", text || (mode === "dark" ? "#f2f4ff" : "#172236"));
  bar.toggleAttribute("data-frames", list.length > 1);
  bar.toggleAttribute("data-gutter", stage.clientWidth - s.doc.theme.maxWidth >= (list.length > 1 ? 390 : 112));
  const hasControls = !!$('[data-action="next"]',bar);
  if (hasControls !== (list.length > 1) || !$('[aria-label="Exit presentation"]',bar)) {
    const exit = button("collapse","Exit presentation","exit");
    exit.setAttribute("aria-keyshortcuts","Escape");
    exit.title = "Return to editing (Esc)";
    exit.append(el("span",{text:"Edit · Esc"}));
    bar.replaceChildren(
      ...(list.length > 1 ? [button("left","Previous frame","previous"),el("span",{"aria-live":"polite"}),button("right","Next frame","next"),sep()] : []),
      exit);
  }
  if (list.length > 1) {
    const prev = $('[data-action="previous"]',bar), next = $('[data-action="next"]',bar);
    const active = document.activeElement;
    $('span[aria-live]',bar).textContent = (ui.frame+1)+" / "+list.length;
    prev.disabled = ui.frame===0;
    next.disabled = ui.frame===list.length-1;
    if (active===prev && prev.disabled) next.focus({preventScroll:true});
    if (active===next && next.disabled) prev.focus({preventScroll:true});
  }
}
function mode(name) {
  ui.closePanel();
  ui.setDrawing(false);
  ui.select([]);
  ui.mode=name;
  for (const n of $(".cv-root").children) n.hidden=false;
  ui.frame=0;
  $("#present").hidden = name==="edit";
  if (name==="focus") $("#present").replaceChildren(button("focus","Exit focus","exit","Exit focus"));
  render();
  if (name==="present") stage.scrollTop=0;
  stage.focus();
}

async function draw() {
  if (ui.drawing) return ui.setDrawing(false);
  let b = ui.current();
  while (b && b.props.layout !== "board") b = b.parent && blockAt(s.doc,b.parent);
  if (ui.panel) ui.closePanel();
  if (s.doc.theme.maxWidth < 630) return toast("Increase page width to at least 630 px in Page design to sketch on a board.");
  if (!b) {
    ui.append=true;
    await ui.insert("group",{props:{layout:"board",title:"Storyboard"}});
    b = ui.current();
  }
  const board = ui.nodes.get(b.id).querySelector(".cv-board");
  if (board.clientWidth <= 570 && ui.zoom > .5) {
    ui.beforeDrawing=ui.zoom;
    zoom(.5);
  }
  if (board.clientWidth <= 570) {
    ui.setDrawing(false);
    return toast("Widen the board to sketch on its grid.");
  }
  board.scrollIntoView({block:"center"});
  ui.setDrawing(true);
}

function zoom(factor) {
  ui.zoom = Math.max(.5,Math.min(2,factor));
  $("#sheet").style.zoom=ui.zoom;
  sync();
}

async function review(accept) {
  if (!ui.preview) return;
  const id = ui.preview.id;
  await s.review(id,accept,ui.preview.revision);
  dismiss();
  ui.closePanel();
  toast(accept?"Proposal accepted":"Proposal rejected");
}

function command(k) {
  return guard(async()=>{
    if (!s.doc) return;
    if (ui.preview && !["accept","reject","dismiss","proposals"].includes(k)) return toast("Close the preview to edit the page.");
    const actions = {
      ...ui.editActions,
      connections:()=>connections(ui), install:()=>install(ui), manage:()=>native && manage(ui),
      handoff:()=>offer(ui,s.revision),
      insert:()=>{ui.append=false; palette(ui,true);}, append:()=>{ui.append=true; palette(ui,true);},
      palette:()=>palette(ui,false),new:()=>s.create(),files:()=>files(ui),gallery:()=>{
        const d = modal("Examples");
        d.classList.add("gallery-modal"); d.append(gallery(ui,()=>d.close()));
      },
      help,export:()=>exportMenu(ui),data:()=>pickFile(ui,"data"),"image-file":()=>pickFile(ui,"image"),
      undo:()=>s.step("undo"),redo:()=>s.step("redo"), draw,
      in:()=>zoom(ui.zoom+.1),out:()=>zoom(ui.zoom-.1),reset:()=>zoom(1),
      focus:()=>mode("focus"),present:()=>mode("present"),
      exit:()=>{
        const id = s.doc.id;
        // A number field commits on blur. Let queued input changes reach
        // storage before showing the saved editor.
        if (stage.contains(document.activeElement)) document.activeElement.blur();
        return s.run(()=>{ if (s.doc.id === id) mode("edit"); });
      },
      previous:()=>{ ui.frame--;applyFrame();stage.scrollTop=0; }, next:()=>{ui.frame++;applyFrame();stage.scrollTop=0;},
      accept:()=>review(true),reject:()=>review(false),dismiss,
      note:async()=>{await ui.openPanel("notes");$("#panelBody textarea")?.focus();},
      snapshot:async()=>{await ui.openPanel("snapshots");$("#panelBody input")?.focus();},
      theme:()=>{ui.select([]);return ui.openPanel("inspect");},
      dark:()=>{
        const root = document.documentElement;
        root.dataset.appearance = root.dataset.appearance==="dark"?"light":"dark";
        localStorage.setItem("canvas-ui",root.dataset.appearance);
      },
    };
    if (Object.hasOwn(actions,k)) return actions[k]();
    if (["history","snapshots","notes","proposals","agent","layers","inspect"].includes(k)) {
      if (ui.panel === k) return ui.closePanel();
      return ui.openPanel(k);
    }
    if (Object.hasOwn(BLOCK_TYPES,k)) return ui.insert(k);
  });
}

function wire() {
  $(".skip").onclick = e=>{ e.preventDefault(); stage.focus(); };
  document.addEventListener("click",e=>{
    const action = e.target.closest("[data-action]")?.dataset.action;
    if (action) command(action);
  });
  let titleBase;
  title.onfocus = ()=>{titleBase = {id:s.doc?.id,title:s.doc?.title};};
  title.onkeydown = e=>{
    if (e.key==="Escape") {title.value=s.doc.title;title.blur();}
    if (e.key==="Enter") title.blur();
  };
  title.onchange = ()=>guard(async()=>{
    const next = title.value.trim();
    try {
      if (next && next !== s.doc.title && next !== titleBase?.title && !ui.preview) {
        ui.savingTitle=true;
        saveStatus();
        if (s.doc.id!==titleBase?.id || s.doc.title!==titleBase.title) throw Error("The title changed while you were editing it.");
        await s.edit([{action:"title",value:next}],{revision:s.revision});
      }
    } catch (error) {
      const field = el("input",{class:"field","aria-label":"Your unsaved title",value:next});
      modal("Unsaved title",el("p",{text:error.message+" Copy your draft to keep it."}),field);
      field.select();
    } finally { ui.savingTitle=false; title.value=s.doc.title; saveStatus(); }
  });
  title.oninput = saveStatus;
  title.onblur = ()=>queueMicrotask(saveStatus);
  s.editing = ()=>ui.inline?.id || (document.activeElement === title?"title":
    ui.formDrafts.size ? [...ui.formDrafts.values()][0].ids[0] || "$page" : ui.noteDrafts.size ? "$note" : null);
  s.editingIds = ()=>new Set([ui.inline?.id,...[...ui.formDrafts.values()].flatMap(d=>d.ids)].filter(Boolean));
  window.addEventListener("beforeunload",e=>{
    if (ui.savingTitle || (document.activeElement===title && title.value!==s.doc?.title) ||
      (ui.inline?.dirty && !ui.inline.backedUp) || [...(ui.savedDrafts?.values() || [])].some(d=>d.formDrafts.size || d.noteDrafts.size)) {
      e.preventDefault();
      e.returnValue = true;
    }
  });
  s.onChange = onChange;
  s.onMessage = toast;
  s.onRecovery = (stored,error)=>{
    modal("Original canvas kept",el("p",{text:"“" + stored.title + "” cannot be opened in this version. " + error.message}),
      el("p",{text:"The original and its history are still in this browser. Download the source to recover or adapt a copy."}),
      button("files","Download original JSON",()=>{
        const file = {format:EXPORT_FORMAT, version:stored.version || 1, canvas:contentOf(stored)};
        download(fileName(stored,"json"),JSON.stringify(file,null,2),"application/json");
      },"Download original JSON","primary"));
  };
  window.addEventListener("hashchange",()=>guard(()=>openLink(false)));
  window.addEventListener("canvas-upgrade-blocked",()=>{ $("#save").textContent="Close older Canvas tabs to finish upgrading"; });
  new ResizeObserver(()=>{
    renderPins();
    positionTools(ui);
    if (ui.mode === "present") applyFrame();
  }).observe(stage);
  new ResizeObserver(renderPins).observe($("#sheet"));
  page.addEventListener("toggle",renderPins,true);
}

async function openLink(initial) {
  const params = new URLSearchParams(location.hash.slice(1));
  if (!initial && native && params.has("app")) return location.reload();
  const example = EXAMPLES.find(g=>g.id === params.get("example"));
  const id = params.get("doc");
  if (!initial && !params.has("example") && !id && location.hash && location.hash !== "#home") return;
  if (!initial) await ui.finish();
  try {
    if (example) await s.create(null,example);
    else if (params.has("example")) throw Error("Unknown example.");
    else if (id) await s.open(id);
    else {
      await s.start();
      if (native && params.has("manage")) await manage(ui);
      if (!native && params.has("library")) await files(ui);
    }
  } catch (error) {
    if (!s.doc || s.atHome) await s.start();
    else history.replaceState(null,"","#doc="+encodeURIComponent(s.doc.id));
    toast(error);
    return;
  }
  // Use the existing Present command. Blank pages and recovered drafts need the editor.
  const requested = params.get("mode") ?? new URLSearchParams(location.search).get("mode");
  if (requested !== "edit" && s.doc.blocks.length && !ui.inline && !ui.formDrafts.size && !ui.noteDrafts.size && !$("dialog[open]")) {
    mode("present");
  }
}

async function boot() {
  Object.assign(ui,{command,render,sync,renderPins,showPreview,dismiss,saveStatus,revealFrame,enterEditor:()=>mode("edit")});
  setupChrome();
  bindPanels(ui);
  bindEditing(ui);
  wire();
  const arriving=native && location.hash==="#receive";
  const ready = arriving ? receive(ui,message=>connections(ui,null,message)) : openLink(true);
  // The host exposes the destination as a normal tab only after persistence.
  if (arriving) await ready;
  ui.tools = buildTools(ui,ready);
  const register = async () => {
    if (ui.host) return;
    ui.host = await registerTools(ui.tools);
    if (ui.host) sync();
  };
  guard(register);
  for (const delay of [500,1800,4000]) setTimeout(()=>guard(register),delay);
  await ready;
}

(slot?runApp(slot):boot()).catch(err=>{
  console.error(err);
  $("#save").textContent = "Could not open";
  toast(err);
});
