import { $, guard, toast } from "./ui.js";
import { blockAt } from "./commands.js";

const clamp = (x, min, max) => Math.min(max, Math.max(min, x));
const px = n => n + "px";
function show(rect, label) {
  const box = $("#ghost");
  box.hidden = false;
  Object.assign(box.style,{ left:px(rect.left), top:px(rect.top), width:px(rect.width), height:px(rect.height) });
  box.dataset.label = label;
}

function track(event, move, done) {
  const controller = new AbortController();
  const options = {signal:controller.signal};
  document.body.classList.add("dragging");
  function finish(ok) {
    controller.abort();
    document.body.classList.remove("dragging");
    $("#ghost").hidden = true;
    $("#stage").classList.remove("snapping");
    guard(()=>done(ok));
  }
  window.addEventListener("pointermove", e => {
    if (e.pointerId === event.pointerId) move(e);
  },options);
  window.addEventListener("pointerup", e => {
    if (e.pointerId === event.pointerId) { move(e); finish(true); }
  },options);
  window.addEventListener("pointercancel",()=>finish(false),options);
  window.addEventListener("blur",()=>finish(false),options);
  window.addEventListener("keydown", e => {
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); finish(false); }
  },{...options,capture:true});
  event.preventDefault();
}

function gridInfo(grid, zoom) {
  const {left,top,width} = grid.getBoundingClientRect();
  const gap = parseFloat(getComputedStyle(grid).columnGap) * zoom || 0;
  return { left,top,width, gap, col:(width+gap)/12, row:32*zoom, spatial:grid.classList.contains("cv-board") && width/zoom > 570 };
}
function drawRect(g,span,box) {
  return {left:g.left + g.col * box.x,top:g.top + box.y * g.row,width:g.col * span - g.gap,height:g.row * box.h};
}

function size(ui,e) {
  const b = ui.current();
  const n = ui.nodes.get(b.id);
  const grid = n.parentElement;
  const g = gridInfo(grid,ui.zoom);
  const rect = n.getBoundingClientRect();
  const rev = ui.s.revision;
  const media = n.querySelector("img,iframe,.cv-spacer,.cv-viz-plot");
  const initial = b.props.height || media?.getBoundingClientRect().height/ui.zoom || rect.height/ui.zoom;
  let action;
  $("#stage").classList.add("snapping");
  track(e,p=>{
    const dx = p.clientX-e.clientX, dy=p.clientY-e.clientY;
    if (Math.max(Math.abs(dx),Math.abs(dy)) < 4) {
      action=null;
      $("#ghost").hidden=true;
      return;
    }
    const span = Math.abs(dx)<4 ? b.span : clamp(Math.round((rect.width + dx + g.gap)/g.col),1,12-(g.spatial ? b.box?.x || 0 : 0));
    const h = clamp((b.box?.h || 4) + Math.round(dy/g.row),1,80);
    action = {action:"update",id:b.id,span};
    const limits = {image:[40,1200],chart:[160,600],embed:[100,1200],spacer:[8,400]};
    if (g.spatial) action.box = {...b.box,h};
    else if (Math.abs(dy)>=4 && limits[b.type]) action.props = {height:clamp(Math.round(initial+dy/ui.zoom),...limits[b.type])};
    show({left:rect.left,top:rect.top,width:span*g.col - g.gap,height:g.spatial ? h*g.row : action.props ? rect.height+(action.props.height-initial)*ui.zoom : rect.height},
      span+" / 12"+(g.spatial ? " · "+h+" rows" : ""));
  },ok=>ok && action && ui.s.edit([action],{revision:rev,summary:"Resized " + b.type}));
}

function drag(ui,e) {
  if (ui.inline || !ui.current()) return;
  const roots = ui.roots();
  const first = roots[0];
  const n = ui.nodes.get(first.id);
  const g = gridInfo(n.parentElement,ui.zoom);
  const rev = ui.s.revision;
  let ops;
  track(e,p=>{
    ops = [];
    if (g.spatial && first.box && roots.every(b=>b.parent === first.parent && b.box)) {
      const dx = clamp(Math.round((p.clientX-e.clientX)/g.col),-Math.min(...roots.map(b=>b.box.x)),12-Math.max(...roots.map(b=>b.box.x+b.span)));
      const dy = clamp(Math.round((p.clientY-e.clientY)/g.row),-Math.min(...roots.map(b=>b.box.y)),200-Math.max(...roots.map(b=>b.box.y)));
      ops = roots.map(b=>({action:"update",id:b.id,box:{...b.box,x:b.box.x+dx,y:b.box.y+dy}}));
      const box = ops[0].box;
      show(drawRect(g,first.span,box),"Column "+(1+box.x)+" · Row "+(1+box.y));
      return;
    }
    const stage = ui.stage.getBoundingClientRect();
    if (p.clientY < stage.top + 34) ui.stage.scrollTop -= 20;
    if (p.clientY > stage.bottom - 34) ui.stage.scrollTop += 20;
    const target = document.elementFromPoint(p.clientX,p.clientY);
    const node = target?.closest(".cv-block");
    if (!node || roots.some(b=>ui.nodes.get(b.id).contains(node))) { $("#ghost").hidden=true; return; }
    const dest = blockAt(ui.s.doc,node.dataset.id);
    const r = node.getBoundingClientRect();
    const relative = (p.clientY-r.top)/r.height;
    const inside = dest.type === "group" && relative > .18 && relative < .82;
    const after = relative > .5;
    const parent = inside ? dest.id : dest.parent;
    let position = inside ? null : {[after?"after":"before"]:dest.id};
    for (const b of roots) {
      ops.push({action:"move",id:b.id,position,parent,...(parent !== b.parent && {box:null})});
      position = {after:b.id};
    }
    show(inside ? r : {left:r.left,top:(after?r.bottom:r.top)-2,width:r.width,height:4},
      inside ? "Into section" : (after?"After ":"Before ") + dest.type);
  },ok=>ok && ops?.length && ui.s.edit(ops,{revision:rev,summary:"Moved selection"}));
}

function region(ui, e, grid) {
  const g = gridInfo(grid,ui.zoom);
  if (!g.spatial) { toast("Widen the board to sketch on its grid."); return; }
  const startX = clamp(Math.floor((e.clientX-g.left)/g.col),0,11);
  const startY = clamp(Math.floor((e.clientY-g.top)/g.row),0,200);
  let region;
  track(e,p=>{
    const endX = clamp(Math.floor((p.clientX-g.left)/g.col),0,11);
    const endY = clamp(Math.floor((p.clientY-g.top)/g.row),0,200);
    region = {
      x:Math.min(startX,endX), y:Math.min(startY,endY), parent:grid.dataset.group,
      w:Math.abs(startX-endX)+1, h:Math.min(80,Math.abs(startY-endY)+1),
    };
    if (region.w === 1 && region.h === 1) { region.w = Math.min(4,12-startX); region.h = 4; }
    show(drawRect(g,region.w,region),region.w+" columns · "+region.h+" rows");
  },async ok=>{
    if (!ok) return;
    ui.suppressClick = true;
    setTimeout(()=>{ui.suppressClick=false;},0);
    const creating = ui.drawing;
    ui.select([region.parent]);
    ui.region = region;
    ui.renderPins();
    if (ui.panel === "notes") ui.refreshPanel(true);
    if (creating) {
      await ui.insert("text",{props:{text:"Sketch " + (ui.s.doc.blocks.filter(b=>b.parent===region.parent).length+1)},style:{border:true,padding:"sm"}});
    } else toast("Region selected. Press / to insert or C to leave a note.");
  });
}

export function bindGestures(ui) {
  ui.setDrawing = active => {
    if (!active && ui.beforeDrawing != null) {
      ui.zoom = ui.beforeDrawing;
      ui.beforeDrawing = null;
      $("#sheet").style.zoom=ui.zoom;
      ui.sync();
    }
    ui.drawing = active;
    document.body.classList.toggle("drawing",active);
    $("#hint").hidden = !active;
    $("#hint").textContent = "Drag rectangles · Tap to finish";
    $("#hint").onclick = ()=>ui.setDrawing(false);
    ui.select([...ui.selection]);
    $('[data-action="draw"]')?.setAttribute("aria-pressed",String(active));
  };
  $("#resize").onpointerdown = e=>size(ui,e);
  $("#toolbar").addEventListener("pointerdown",e=>{
    if (e.target.closest(".grab")) drag(ui,e);
  });
  ui.page.addEventListener("pointerdown",e=>{
    if (e.button !== 0 || ui.preview || ui.mode !== "edit") return;
    if (e.target.classList.contains("cv-board")) region(ui,e,e.target);
    else if (!ui.drawing && !ui.inline && !e.target.closest("button,input,textarea,select,summary,a,[role=button]")) {
      const b = e.target.closest(".cv-board > .cv-block");
      if (b && b.classList.contains("selected") && e.target === b) drag(ui,e);
    }
  });
}
