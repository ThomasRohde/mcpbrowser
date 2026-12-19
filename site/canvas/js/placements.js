import { $, el, button, row, hint, guard, toast, modal, icon } from "./ui.js";
import { contentOf, fromExport } from "./model.js";
import { renderDoc } from "./render.js";
import { native, client, handoffAvailable, Runtime, request, review, preferenceLabels } from "./runtime.js";
import { openButton, manualCopy, manualAdvice, copyNote, isOriginal, resumeButton } from "./handoff.js";
import { sources, actions, states, liveOptions } from "./live-view.js";

const slots={newTab:"New tab",dashboard:"Pinned dashboard",sidebar:"Sidebar"};
const describe={
  newTab:"Open this page whenever you create a regular tab.",
  dashboard:"Keep a pinned tab available when the browser starts.",
  sidebar:"Work beside a website in a resizable panel.",
};
const icons={newTab:"plus",dashboard:"chart",sidebar:"inspect"};
const trusted=(fn)=>e=>{if(e.isTrusted)return fn(e);};
const open=slot=>request("open",{slot});
const edit=doc=>request("edit",{doc});
const capabilities={
  tabs:"Tab titles, domains, activity, pins and duplicate counts",
  tasks:"Providers, task progress and associated tabs",
  favorites:"Favorite titles, domains and folders",
  preferences:"Appearance, search and session preferences",
  tools:"Website names, origins and available tools",
  website:"Website tools and results you choose to read",
};
const symbols={tabs:"layers",tasks:"agent",favorites:"star",preferences:"control",tools:"code",website:"embed"};
const names={tabs:"tabs",favorites:"favorites",tasks:"agent activity",tools:"tools",preferences:"preferences",website:"website results"};
function requestedData(defs) {
  const keys=new Set(defs.map(d=>d.live?.source).filter(Boolean));
  if (defs.some(d=>d.preference || ["preferences","restore"].includes(d.run?.action))) keys.add("preferences");
  return new Intl.ListFormat("en").format([...keys].map(k=>names[k]));
}
function describeAction(run) {
  if (run.surface) return "Open "+(slots[run.surface]??run.surface);
  if (run.action==="open") return run.url?"Open "+run.url:"Search or navigate from typed input";
  if (run.action==="preferences") return "Review changes to "+Object.keys(run.params).map(k=>preferenceLabels[k]).join(", ");
  if (run.action==="invoke") return "Run website tool “"+run.tool+"” after confirmation";
  return actions[run.action];
}

export function permissions(defs,granted=false,allowed=false) {
  const reads=new Set(),writes=new Set();
  for(const d of defs) {
    if (d.live) reads.add(capabilities[d.live.source]);
    if (d.live?.tool) reads.add("Read “"+d.live.tool+"” after confirmation");
    if (d.preference || ["preferences","restore"].includes(d.run?.action)) reads.add(capabilities.preferences);
    for(const run of [d.live?.run,d.live?.extra,d.run]) if (run && run.action!=="refresh") writes.add(describeAction(run));
  }
  const group=(heading,set,status)=>set.size?el("section",{class:"grant-group"},
    el("h3",{},heading,el("small",{text:status,"data-granted":status==="Granted"?"yes":null})),
    el("ul",{},[...set].map(text=>{
      const source=Object.keys(capabilities).find(k=>capabilities[k]===text);
      return el("li",{},icon(symbols[source]??(set===writes?"pointer":"embed"),16),el("span",{text}));
    }))):null;
  return {reads,writes,view:el("div",{},group("Read in this profile",reads,granted?"Granted":"Requested"),
    group("Actions on click",writes,allowed?"Granted":granted?"Off":"Optional"),
    el("details",{class:"definition-detail"},el("summary",{text:"Exact definitions"}),el("pre",{text:JSON.stringify(defs,null,2)})))};
}

function addSource(ui,d) {
  const templates={
    tabs:{title:"title",detail:"domain",search:true,run:{action:"activate"}},
    favorites:{view:"tiles",title:"title",detail:"domain",run:{action:"openFavorite"}},
    tasks:{title:"title",detail:"provider",badge:"status",run:{action:"activate"}},
    tools:{title:"name",detail:"domain",badge:"status",run:{action:"activate"}},
    preferences:{view:"table"},
  };
  const chooser=el("select",{class:"field","aria-label":"Source to add"},
    Object.keys(templates).map(value=>el("option",{value,text:sources[value]})));
  return row(chooser,button("plus","Add source",async()=>{
    const source=chooser.value;
    d.close();
    await ui.insert("table",{props:{caption:sources[source],live:{source,...templates[source]}}});
  },"Add source"));
}

function saved(ui,id,revision) {
  if (ui.s.doc.id!==id || ui.s.revision!==revision || ui.s.editing() || ui.preview)
    throw Error("The document changed. Finish editing and review it again.");
}

export function connections(ui,after,arrival) {
  const rt=ui.runtime;
  const {doc,defs}=rt.args();
  const revision=ui.s.revision;
  const d=modal("Connections");
  d.classList.add("connection-dialog","access-review");
  const heading=d.querySelector("h2");
  heading.prepend(icon("connect",19));
  heading.after(el("span",{class:"editor-location",text:native?"Built-in Canvas":"Web preview"}));
  const body=el("div",{class:"access-body"});
  const decision=el("footer",{class:"access-footer"});
  d.append(body,decision);
  const intro=el("section",{class:"access-intro"},el("h3",{class:"access-title",text:ui.s.doc.title,title:ui.s.doc.title}));
  body.append(intro);
  const status=text=>intro.append(el("p",{class:"connection-status",text}));
  if (!native) {
    if (handoffAvailable) {
      status(isOriginal(ui)?"Reopen your copy in Ternlet Canvas. If you’ve edited this original, it will open as a new copy.":
        defs.length?"Live data is off here. Open an editable copy in a new tab, then choose what it can use.":
        "Open an editable copy in the built-in editor to use browser data or install it.");
      intro.append(openButton(ui,d),hint(copyNote));
    } else {
      status(manualAdvice());
      intro.append(manualCopy(ui),hint("Only saved edits and notes go with the copy. History, snapshots and pending proposals stay here."));
    }
  } else if (arrival) status(arrival+" Choose what it can use.");
  else if (defs.length) status(rt.connected ? (rt.data.actions?"Connected · Reads and actions allowed":"Connected · Read only") :
    rt.data.permission==="revoked"?"Access was revoked. Review the requests to reconnect.":
    rt.data.permission==="changed"?"These requests changed. Review them before reconnecting.":
    rt.data.status==="unavailable"?"Ternlet couldn’t reach this source. Refresh to try again.":
    "Live data is off until you connect this canvas.");
  if (defs.length) {
    const {writes,reads,view}=permissions(defs,rt.connected,rt.data.actions);
    if (native) intro.append(hint("Access applies to this canvas and matching installed copies in this profile."));
    body.append(view);
    if (native) {
      ui.reviewingAccess=true;
      d.addEventListener("close",()=>{ui.reviewingAccess=false;},{once:true});
      const access=()=>[rt.connected,!!rt.data.actions].join("/");
      const reviewed=access();
      const allow=el("input",{type:"checkbox",checked:rt.data.actions});
      if (writes.size) {
        const label=el("label",{class:"allow-actions"},allow,"Allow these actions");
        view.querySelector(".grant-group:last-of-type").append(label);
      }
      const grantLabel=rt.connected?"Save access":"Connect";
      const pending=el("p",{class:"access-error",role:"alert",hidden:true});
      const grant=button("connect",grantLabel,trusted(async()=>{
        try {
          saved(ui,doc,revision);
          if (access()!==reviewed) throw Error("Access changed. Reopen Connections to review it.");
          grant.disabled=true;
          await request("grant",{doc,defs,actions:!!writes.size && allow.checked});
          d.close();
          await rt.refresh();
          if (rt.connected && after) await after();
          else toast(rt.connected?(rt.data.actions?"Connected with actions":"Connected · Read only"):"Access saved");
        } catch(e) {
          grant.disabled=false;
          pending.textContent=e.message;
          pending.hidden=false;
        }
      }),grantLabel,"primary");
      const revoke=button("close","Revoke access",trusted(async()=>{
        try {
          saved(ui,doc,revision);
          await request("revoke",{doc});
          d.close();
          toast("Access revoked for this document");
        } catch(e) {
          pending.textContent=e.message;
          pending.hidden=false;
        }
      }),"Revoke","danger");
      decision.append(pending);
      if (writes.size && reads.size) {
        const scope=el("p",{role:"status",class:"hint"});
        const describe=()=>{scope.textContent=allow.checked?"Actions run only when you click.":"Read only. Actions stay off.";};
        allow.onchange=describe;
        describe();
        decision.append(scope);
      }
      decision.append(row(rt.connected?revoke:button(null,"Not now",()=>d.close(),"Not now"),grant));
      if (!rt.connected && !reads.size && writes.size) {
        const scope=hint("Select Allow these actions to connect.");
        allow.onchange=()=>{grant.disabled=!allow.checked;scope.hidden=allow.checked;};
        grant.disabled=true;
        decision.prepend(scope);
      }
    }
  } else body.append(hint("Add a source to use browser data in lists, tables, formulas and charts."));
  const more=el("details",{class:"definition-detail access-options"},el("summary",{text:"Source options"}),addSource(ui,d));
  if (native && defs.length) more.append(button("refresh","Refresh sources",async()=>{await rt.refresh();d.close();connections(ui);},"Refresh"));
  if (!native && handoffAvailable) {
    more.append(manualCopy(ui,false));
    if (isOriginal(ui)) more.append(resumeButton(ui,d));
  }
  if (!defs.length) more.open=true;
  body.append(more);
  decision.hidden=!decision.childElementCount;
  if (arrival) {
    heading.tabIndex=-1;
    heading.focus({preventScroll:true});
    d.addEventListener("close",()=>ui.toolsButtons.connections.focus({preventScroll:true}),{once:true});
  }
}

export function notice(runtime,onReview,ui) {
  const bar=$("#connectionNotice");
  const {status,permission}=runtime.data;
  const original=ui && isOriginal(ui);
  bar.hidden=!original && (!runtime.active || ["connected","paused","loading"].includes(status));
  const signature=[status,permission,original,runtime.doc?.id,JSON.stringify(runtime.defs)].join("/");
  if (bar.hidden || bar._notice===signature) return;
  bar._notice=signature;
  bar.classList.toggle("web-transfer",!!(handoffAvailable && ui));
  if (handoffAvailable && ui) {
    const data=requestedData(runtime.defs);
    const heading=original?"You’re viewing the web original":data?"Connect your "+data:"Use browser actions with this canvas";
    const text=original?"Continue in your built-in copy. Changes here stay separate.":copyNote;
    bar.replaceChildren(icon(original?"copy":"connect",20),el("div",{},el("strong",{text:heading}),el("p",{text})),
      original?resumeButton(ui):openButton(ui));
    return;
  }
  const label=client.editor==="installed"?"Edit original":native?"Review access":"Learn more";
  const message=native?(permission==="revoked"?"Access revoked":permission==="changed"?"Requests changed":status==="unauthorized"?"Browser data is off":states[status]):
    client.restricted?"Disconnected · Use a regular Ternlet tab":client.older?"Disconnected · Update Ternlet to open a live copy":
    "Disconnected · Requires Ternlet’s built-in Canvas";
  bar.replaceChildren(icon("connect",17),el("span",{text:message}),button(null,label,trusted(onReview),label));
}

export async function install(ui) {
  if (!native) return connections(ui);
  if (!ui.s.doc.blocks.length) return toast("Add a block before installing.");
  const {doc,defs}=ui.runtime.args();
  const revision=ui.s.revision;
  saved(ui,doc,revision);
  if (defs.length && !ui.runtime.connected) return connections(ui,()=>install(ui));
  const {slots:installed,damaged}=await request("inventory");
  saved(ui,doc,revision);
  const d=modal("Install Canvas",el("h3",{text:ui.s.doc.title}));
  d.classList.add("connection-dialog");
  if (damaged) return d.append(hint("The installation library needs recovery. Your original file is untouched."));
  const preferred=installed.find(i=>i.doc===doc)?.slot ?? "newTab";
  const choices=el("div",{class:"install-choices"});
  for(const [slot,name] of Object.entries(slots)) {
    const current=installed.find(i=>i.slot===slot);
    const input=el("input",{type:"radio",name:"slot",value:slot,checked:slot===preferred});
    choices.append(el("label",{},icon(icons[slot],20),el("span",{},el("strong",{text:name}),
      el("small",{text:describe[slot]}),current && el("small",{text:(current.doc===doc?"Update ":"Replace ")+current.title})),input));
  }
  d.append(choices,hint("Ternlet saves a copy. Editing your original won’t change it until you install an update."));
  if (defs.length) d.append(el("details",{class:"definition-detail"},
    el("summary",{text:ui.runtime.data.actions?"Connected · Read and act":"Connected · Read only"}),permissions(defs,true,ui.runtime.data.actions).view));
  const apply=button("check","Install here",trusted(async()=>{
    const slot=$("input:checked",choices).value;
    const existing=installed.find(i=>i.slot===slot);
    if (existing && existing.doc!==doc && !await review("Replace "+slots[slot],hint("Replace “"+existing.title+"”? Its editable original stays in Canvas."),"Replace")) return;
    saved(ui,doc,revision);
    const content=structuredClone({...contentOf(ui.s.doc),threads:[]});
    apply.disabled=true;
    try {
      await request("install",{slot,doc,defs,content,version:existing?.version});
      d.close();
      if (slot==="newTab") {
        const done=modal("New tab installed",hint("Create a tab with Ctrl+T to see your page."));
        done.append(row(button(null,"Done",()=>done.close(),"Done"),button("plus","Open new tab",trusted(()=>{done.close();return open(slot);}),"Open new tab","primary")));
      } else toast("Installed in "+slots[slot]);
    } finally { apply.disabled=false; }
  }),"Install here","primary");
  d.append(row(button("present","Preview app",()=>{d.close();ui.command("present");},"Preview"),
    button("gallery","Manage apps",()=>{d.close();return manage(ui);},"Manage"),apply));
}

export async function manage(ui) {
  const {slots:installed,granted,damaged}=await request("inventory");
  const docs=await ui.s.list();
  const d=modal("Canvas apps");
  d.classList.add("connection-dialog");
  if (damaged) d.append(hint("The installation library could not be read. The original file is untouched."));
  const reload=()=>{d.close();return manage(ui);};
  for(const [slot,name] of Object.entries(slots)) {
    const app=installed.find(i=>i.slot===slot);
    const section=el("section",{class:"app-slot"},el("h3",{},icon(icons[slot]),name),
      hint(app?.title || (slot==="newTab"?"Standard search page":"No app installed")));
    if (app) section.append(row(
      button("expand",slot==="sidebar"?"Toggle sidebar":"Open "+name,trusted(()=>{d.close();return open(slot);}),slot==="sidebar"?"Toggle":"Open"),
      button("edit","Edit "+name,trusted(()=>{d.close();return edit(app.doc);}),"Edit"),
      button("trash","Remove "+name,trusted(async()=>{
        if (!await review("Remove "+name,hint("Restore standard browser behavior? Your original and its access stay in Canvas."),"Remove app")) return;
        await request("remove",{slot,version:app.version});
        return reload();
      }),"Remove")));
    d.append(section);
  }
  if (granted.length) d.append(el("h3",{text:"Connected documents"}));
  for (const doc of granted) {
    const name=docs.find(item=>item.id===doc)?.title??installed.find(item=>item.doc===doc)?.title??doc;
    d.append(row(el("span",{text:name}),button("close","Revoke "+name,trusted(async()=>{
      await request("revoke",{doc});return reload();
    }),"Revoke")));
  }
  d.append(hint("Choose Install in a document to place it here or publish an update locally."),row(
    button("search","Standard search",trusted(()=>{d.close();return open("search");}),"Standard search"),
    button("gallery","Canvas home",trusted(()=>{d.close();return ui.s.start();}),"Canvas home")));
}

// App mode never starts an authoring session or registers WebMCP edit tools.
// All interaction is ephemeral. The only document comes from the native slot.
export async function runApp(slot) {
  document.body.dataset.mode="app";
  window.addEventListener("hashchange",()=>location.reload());
  const stage=$("#stage"), sheet=$("#sheet"), page=$("#page");
  sheet.hidden=false;
  stage.setAttribute("aria-label",slots[slot]??"Canvas app");
  const menu=button("more","App options",trusted(options));
  menu.id="appOptions";
  sheet.prepend(menu);
  let app,doc;
  function options() {
    const d=modal("Canvas app");
    d.append(row(app && button("edit","Edit original",trusted(()=>{d.close();return edit(app.doc);}),"Edit"),
      button("gallery","Manage apps",trusted(()=>{d.close();return open("manage");}),"Manage apps"),
      button("refresh","Reload app",()=>location.reload(),"Reload")));
  }
  document.addEventListener("keydown",e=>{
    if (e.key==="Escape" && !$("dialog[open]") && !e.target.closest("select,input")) options();
  });
  const tables=Object.create(null);
  const runtime=new Runtime(draw);
  function draw(preserve) {
    const change=(id,{value},keep)=> {
      if (runtime.temporaryInputs) return runtime.change(id,value,keep);
      doc.blocks.find(b=>b.id===id).props.value=value;
      draw(keep);
    };
    renderDoc(page,$("#custom"),runtime.project(doc),{
      ...liveOptions(runtime),tables,preserve,onError:toast,
      onInput:(id,p)=>change(id,p,id),onChange:(id,p)=>change(id,p),
    });
    notice(runtime,()=>edit(app.doc));
    const style=getComputedStyle(page);
    stage.style.backgroundColor=style.backgroundColor;
    menu.style.color=style.color;
    menu.toggleAttribute("data-gutter",stage.clientWidth-doc.theme.maxWidth>104);
  }
  try {
    app=await request("bootstrap",{slot});
    doc={...fromExport({version:2,canvas:app.content}),id:app.doc};
    if (!doc.blocks.length) throw Error("Empty app");
    document.title=doc.title;
    document.documentElement.dataset.appearance=doc.theme.mode;
    runtime.bind(doc);
    draw();
    new ResizeObserver(()=>menu.toggleAttribute("data-gutter",stage.clientWidth-doc.theme.maxWidth>104)).observe(stage);
  } catch {
    page.replaceChildren(el("h2",{text:"This Canvas app could not open."}),hint("Retry, manage the installation or use a regular search tab."),
      row(button("refresh","Retry",()=>location.reload(),"Retry"),
        button("gallery","Manage apps",trusted(()=>open("manage")),"Manage apps"),
        button("search","Standard search",trusted(()=>open("search")),"Standard search","primary")));
  }
}
