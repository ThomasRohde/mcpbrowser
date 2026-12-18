import { $, el, button, guard, hint, row, toast, confirmAction } from "./ui.js";
import { blockSummary } from "./model.js";
import { changeDiff, diffContent } from "./commands.js";
import { inspector } from "./inspector.js";

const titles = { history:"History", notes:"Notes", inspect:"Properties", layers:"Outline", agent:"Agent access", snapshots:"Snapshots", proposals:"Review" };
const when = t => new Date(t).toLocaleString(undefined,{month:"short",day:"numeric",hour:"numeric",minute:"2-digit"});
const label = text => el("strong",{text});
const entry = (...items) => el("div",{class:"entry"},...items);
const sub = (title,action,value=title) => button(null,title,action,value,"sub");
const tabs = (ui,active) => row(...["history","snapshots","proposals"].map(k=>
  button(null,titles[k],()=>ui.openPanel(k),titles[k]+(k==="proposals" && ui.s.pending.length?" "+ui.s.pending.length:""),active===k?"active sub":"sub")));

function diffs(items) {
  const box = el("div",{class:"diffs"});
  for (const {id,field,before,after} of items) {
    box.append(el("div",{},label([id,field].filter(Boolean).join(" · ")),el("del",{text:before}),el("ins",{text:after})));
  }
  if (!items.length) box.append(hint("No content differences."));
  if (items.length >= 100) box.append(hint("Showing the first 100 differences."));
  return box;
}

async function history(ui) {
  const items = await ui.s.history(100);
  const container = el("div",{},tabs(ui,"history"));
  if (!items.length) container.append(hint("Your edits and agent changes will appear here. Each can be reverted separately."));
  for (const item of items) {
    const details = el("details",{},el("summary",{text:item.summary}));
    details.ontoggle = () => {
      if (!details.open || details.childElementCount > 1) return;
      details.append(diffs(changeDiff(item)),sub("Revert change " + item.seq,async()=>{
        const result = await ui.s.step("revert",{seq:item.seq,revision:ui.s.revision});
        toast(result.skipped?.join(" ") || (result.changed?"Change reverted":"Nothing to revert"));
      },"Revert this change"));
    };
    container.append(entry(row(el("span",{class:"author " + item.actor,text:item.actor==="user"?"You":"Agent"}),item.approvedBy && "· approved",
      el("time",{text:when(item.at)+" · #"+item.seq})),details));
  }
  return container;
}

async function snapshots(ui) {
  const list = await ui.s.snapshots();
  const input = el("input",{class:"field","aria-label":"Snapshot name",placeholder:"Name this version",maxlength:120});
  const save = button("save","Save snapshot",()=>ui.s.snapshot(input.value),"Save","primary");
  input.onkeydown = e=>{if(e.key==="Enter") save.click();};
  const container = el("div",{},tabs(ui,"snapshots"),row(input,save),hint("Compare an earlier version, restore it or continue in a new copy."));
  for (const s of list) {
    const detail = el("details",{},el("summary",{text:"Compare to current"}));
    detail.ontoggle = ()=>guard(async()=>{
      if (detail.open && detail.childElementCount === 1) detail.append(diffs(diffContent(await ui.s.snapshotContent(s.id),ui.s.doc)));
    });
    container.append(entry(label(s.name),hint(when(s.at)),detail,
      row(sub("Restore",async()=>{
        const revision = ui.s.revision;
        if (await confirmAction("Restore “"+s.name+"” as a new, undoable change?","Restore")) await ui.s.restore(s.id,revision);
      }),sub("Branch",async()=>ui.s.create(null,{...await ui.s.snapshotContent(s.id),title:s.name+" copy"})))));
  }
  return container;
}

function proposals(ui) {
  const container = el("div",{},tabs(ui,"proposals"));
  if (!ui.s.pending.length) container.append(hint("Agent proposals appear here. You can try the preview before accepting."));
  for (const p of ui.s.pending) {
    const {stale,rebased,reason} = ui.s.assessment(p);
    const previewing = ui.preview?.id === p.id;
    const actions = row(!stale && (previewing
      ? button("check","Accept changes",()=>ui.command("accept"),"Accept","primary")
      : button("present","Preview proposal",()=>ui.showPreview(p.id),"Preview","primary")),
      sub("Reject",async()=>{await ui.s.review(p.id,false); ui.dismiss();}));
    const box = entry(label(p.summary),hint(when(p.at)));
    box.dataset.proposal = p.id;
    if (stale) {
      box.append(label("Approval blocked"),hint(reason + " Request a fresh proposal."));
      if (p.inverse) {
        const original = el("details",{},el("summary",{text:"View original changes"}));
        original.ontoggle = () => {
          if (original.open && original.childElementCount === 1) original.append(diffs(changeDiff(p)));
        };
        box.append(original);
      }
      box.append(actions);
    } else {
      const message = previewing ? "Previewing these changes. Adjustments to controls are temporary." :
        "Open Preview to check the result and accept it.";
      box.append(hint((rebased ? "Your latest edits are included. " : "") + message),actions,diffs(ui.s.preview(p.id).diff));
    }
    container.append(box);
  }
  return container;
}

function layers(ui) {
  const search = el("input",{class:"field",placeholder:"Find title, text, type or name…","aria-label":"Find a block"});
  const list = el("div",{class:"layer-list"});
  function update() {
    list.replaceChildren();
    for (const [id] of ui.nodes) {
      const b = ui.s.doc.blocks.find(b=>b.id===id);
      const name = blockSummary(b) || id;
      if (!(name+" "+id+" "+b.type).toLowerCase().includes(search.value.toLowerCase())) continue;
      const item = button(b.type,name,()=>{
        ui.select([id],{reveal:true});
        if (innerWidth < 800) ui.closePanel();
      },name,ui.selection.has(id)?"active":"");
      if (b.parent) item.style.paddingLeft = "24px";
      item.title = b.type + " · " + id;
      list.append(item);
    }
    if (!list.childElementCount) list.append(hint("No blocks match."));
  }
  search.oninput=update;
  update();
  return el("div",{},search,list);
}

function notes(ui) {
  const target = ui.current();
  const region = ui.region;
  const priority = t=>Number(t.resolved)*2 + Number(t.target!==target?.id);
  const threads = [...ui.s.doc.threads].reverse().sort((a,b)=>priority(a)-priority(b));
  const replies = ui.s.pending.flatMap(p => ui.s.assessment(p).replies);
  const draft = el("textarea",{class:"field",placeholder:"Leave an instruction or ask a question…",rows:3,maxlength:4000,"aria-label":"Note text"});
  const attached = target ? (ui.region ? "Selected region" : blockSummary(target) || target.id) : "Entire canvas";
  const drafts = ui.noteDrafts;
  const key = JSON.stringify([target?.id,region]);
  const quote = drafts.get(key)?.quote || ui.highlight?.text;
  const retain = (input,id) => {
    input.value = drafts.get(id)?.value || "";
    input.oninput = () => {
      if (input.value) drafts.set(id,{value:input.value,quote});
      else drafts.delete(id);
      ui.saveStatus();
    };
  };
  retain(draft,key);
  const submit = async (input,id,op,summary)=>{
    if (input.disabled) return;
    input.disabled = true;
    try {
      await ui.s.edit([{...op,text:input.value}],{summary});
      drafts.delete(id);
      ui.saveStatus();
      if (ui.panel === "notes") await ui.refreshPanel(true);
    } finally { input.disabled = false; }
  };
  const container = el("div",{},hint("Attached to " + attached),quote && el("blockquote",{text:quote}),draft,
    row(button("note","Add note",()=>submit(draft,key,{action:"comment",target:target?.id,quote,region},"Added a note"),"Add note","primary")),
    hint("Notes stay on this canvas. A connected agent can read and answer them when asked."));
  for (const t of threads) {
    const b = ui.s.doc.blocks.find(b=>b.id===t.target);
    const reply = el("input",{class:"field",placeholder:"Reply…","aria-label":"Reply to note"});
    retain(reply,t.id);
    const send = ()=>submit(reply,t.id,{action:"reply",id:t.id},"Replied to note");
    reply.onkeydown = e=>{
      if (e.key==="Enter" && !e.isComposing) guard(send);
    };
    const box = entry(row(label(t.actor==="example"?"Producer · example":t.actor==="user"?"You":"Agent"),t.actor!=="example" && el("time",{text:when(t.at)})),
      b ? sub("Show target",()=>{
        ui.select([b.id],{reveal:true});
        ui.region = t.region ? {...t.region,parent:b.id} : null;
        ui.renderPins();
        ui.refreshPanel(true);
      },(t.region ? "Region · " : "") + (blockSummary(b) || b.id)) : hint(t.target?"Original block removed":"Entire canvas"),
      t.quote && el("blockquote",{text:t.quote}),el("p",{text:t.text}),
      ...t.replies.map(r=>el("p",{},label((r.actor==="user"?"You":"Agent")+" · "),r.text)),
      ...replies.filter(r=>r.thread===t.id).map(r=>el("div",{class:"pending-reply"},
        label("Agent · Pending review"), el("p",{text:r.text}),
        sub("Review proposed reply",async()=>{
          await ui.openPanel("proposals");
          $('[data-proposal="'+r.proposal+'"]')?.scrollIntoView({block:"nearest"});
        },"Review proposal"))),
      !t.resolved && row(reply,button("right","Send reply",send)),
      sub(t.resolved?"Reopen":"Resolve",()=>ui.s.edit([{action:"resolve",id:t.id,resolved:!t.resolved}],{summary:t.resolved?"Reopened note":"Resolved note"})));
    box.dataset.thread=t.id;
    box.classList.toggle("resolved",t.resolved);
    container.append(box);
  }
  return container;
}

function agent(ui) {
  const on = !!ui.host;
  const check = el("input",{type:"checkbox",checked:ui.s.reviewOnly});
  check.onchange = () => {
    ui.s.reviewOnly = check.checked;
    localStorage.setItem("canvas-review",check.checked?"yes":"no");
  };
  return el("div",{},
    label(on ? ui.tools.length + " tools registered" : "No WebMCP host detected"),
    hint(on ? "This browser exposes page tools. Use the host’s chat to ask about your selection or notes." : "You can edit everything here. Use MCP Browser or a compatible host for agent actions."),
    el("label",{class:"row"},check,"Review all agent edits"),
    hint("Applies to this tab. Deletions always need review. Opening or creating a canvas can change your view."),
    entry(label("Try it"),el("p",{text:"Select a chart point, then ask your agent to explain it and propose a caption."})),
    ...ui.tools.map(t=>el("details",{},el("summary",{},el("code",{text:t.name})),hint(t.description))));
}

const views = { inspect:inspector, history, notes, layers, agent, snapshots, proposals };
export function bindPanels(ui) {
  const panel = $("#panel"), body = $("#panelBody");
  let generation = 0;
  ui.closePanel = ()=>{
    generation++;
    ui.panel = null;
    panel.hidden = true;
    body.replaceChildren();
    ui.sync();
  };
  ui.refreshPanel = (force = false) => guard(async()=>{
    const k = ui.panel;
    if (!k) return;
    if (!force && k === "inspect" && $(".cv-inspector[data-dirty]",body)) return;
    if (!force && k === "notes" && body.contains(document.activeElement) && document.activeElement?.value) return;
    if (k === "inspect") $("#panelHead h2").textContent = ui.selection.size ? "Properties" : "Page design";
    const token = ++generation;
    const scroll = body.scrollTop;
    const content = await views[k](ui);
    if (token !== generation) return;
    body.replaceChildren(content);
    body.scrollTop = force ? 0 : scroll;
  });
  ui.openPanel = async k=>{
    if (ui.preview && k!=="proposals") ui.dismiss();
    ui.panel=k;
    $("#panelHead").replaceChildren(el("h2",{text:k==="inspect" && !ui.selection.size?"Page design":titles[k]}),
      button("close","Close panel",()=>{ui.closePanel();ui.stage.focus();}));
    panel.hidden=false;
    await ui.refreshPanel(true);
    ui.sync();
    const node = ui.nodes.get(ui.focused);
    if (node && window.innerWidth > 860) {
      const {top,bottom} = node.getBoundingClientRect();
      const stage = ui.stage.getBoundingClientRect();
      if (bottom > stage.bottom - 42 || top < stage.top + 6) node.scrollIntoView({block:"center",inline:"nearest"});
    }
  };
}
