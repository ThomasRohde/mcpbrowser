import { $, button, el, hint, icon, modal, row, toast } from "./ui.js";
import { beginTransfer, client, handoffAvailable, native, request, sendTransfer } from "./runtime.js";
import { download, fileName } from "./export.js";
import { toExport } from "./model.js";

export const openLabel="Open in Ternlet Canvas";
export const copyNote="Your original, history and snapshots stay in your web library.";
const needsReview="Accept or reject your pending proposals first. The copy includes saved edits and notes.";
const drafts="Finish your unsaved edits or notes before opening a copy.";
const marker=id=>"canvas-web-original-"+id;

export function isOriginal(ui) {
  if (native || !ui.s?.doc) return false;
  const id=ui.s.doc.id;
  try {return ui.originals?.has(id) || sessionStorage.getItem(marker(id))==="yes";}
  catch {return !!ui.originals?.has(id);}
}

export function manualAdvice() {
  if (client.restricted) return "This view can’t transfer or connect. Save a JSON copy before leaving a private tab. In a regular Ternlet tab, choose Open Canvas → Import JSON.";
  if (client.older) return "This version didn’t offer transfer. Update Ternlet and reopen this canvas, or save a copy and choose Open Canvas → Import JSON.";
  return "The web editor can’t use live browser data. Save a copy, then in Ternlet choose Ctrl+K → Open Canvas → Import JSON.";
}

function ready(ui) {
  if (ui.s.editing() || ui.drawing || ui.preview || $("dialog[open]:not(.transfer-progress)")) throw Error(drafts);
  if (ui.s.pending.length) throw Error(needsReview);
}

export function manualCopy(ui,primary=true) {
  return button("export","Save Canvas JSON",async e=>{
    if (!e.isTrusted) return;
    const control=e.currentTarget;
    control.parentNode.querySelector(".copy-error")?.remove();
    try {
      if (ui.s.editing() || ui.drawing || ui.preview) throw Error(drafts);
      if (ui.s.pending.length) throw Error(needsReview);
      const {doc}=ui.s;
      await ui.s.queue;
      if (ui.s.doc!==doc) throw Error("The document changed. Review it before saving a copy.");
      download(fileName(doc,"json"),JSON.stringify(toExport(doc),null,2),"application/json");
    } catch (error) {
      const warning=el("p",{class:"copy-error access-error",role:"alert",text:error.message});
      control.after(warning);
      warning.scrollIntoView({block:"nearest"});
    }
  },"Save Canvas JSON",primary?"primary":"");
}

export function openButton(ui,dialog,byAgent=false) {
  if (!handoffAvailable) return null;
  const id=ui.s.doc.id;
  const expected=byAgent && ui.s.revision;
  return button("expand",openLabel,event=>{
    if (!event.isTrusted || ui.transferring) return;
    if (ui.s.doc.id!==id || (byAgent && expected!==ui.s.revision)) {
      dialog?.close();
      return toast("The canvas changed. Check the current document before opening it.");
    }
    dialog?.close();
    return transfer(ui,event,byAgent);
  },openLabel,"primary open-ternlet");
}

// The WebMCP request ends here. A regular tool call cannot dispatch a trusted
// click, answer a permission review or wait on an old tab for the next turn.
export function offer(ui,expected,byAgent=false) {
  if (!handoffAvailable) throw Error("Read canvas_context for transfer options in this editor.");
  ui.s.check(expected);
  if (ui.offer===expected && $("dialog.transfer-offer[open]")) return {status:"awaiting_user"};
  if (ui.transferring) throw Error("A transfer is in progress. Wait for the user.");
  ready(ui);
  ui.offer=expected;
  const d=modal(ui.s.atHome?"Start in Ternlet Canvas":"Open an editable copy",el("h3",{text:ui.s.atHome?"Use live browser data":ui.s.doc.title}),
    hint(ui.s.atHome?"Build in the built-in editor to use your tabs, favorites, tasks and tools.":
      "Ternlet will open a copy in a new tab. You choose what it can read and do there."),
    !ui.s.atHome && hint(copyNote));
  d.classList.add("connection-dialog","transfer-offer");
  const open=openButton(ui,d,byAgent);
  d.append(row(button(null,"Stay here",()=>d.close(),"Stay here"),open));
  d.addEventListener("close",()=>{if (ui.offer===expected) ui.offer=null;},{once:true});
  // Default focus stays on Close. An agent's invitation must not turn an
  // unrelated Enter in the document into consent to open another editor.
  return {status:"awaiting_user",revision:expected,
    next:"Ask the user to choose Open in Ternlet Canvas. End this turn. Continue in the new tab only after rediscovering tools and reading its fresh canvas_context."};
}

async function transfer(ui,event,byAgent) {
  const {s}=ui;
  const id=s.doc.id;
  if (ui.preview || ui.formDrafts.size || ui.noteDrafts.size || ui.drawing) return toast(drafts);
  if (s.pending.length) {
    toast(needsReview);
    if (ui.mode!=="edit") ui.enterEditor();
    return ui.openPanel("proposals");
  }
  ui.transferring=true;
  const challenge=beginTransfer(event);
  const d=modal("Opening Ternlet Canvas",el("div",{class:"transfer-title"},icon("copy",20),
    el("strong",{text:s.atHome?"A new workspace":s.doc.title})),
    el("p",{role:"status",text:s.atHome?"Preparing the built-in editor…":"Saving an editable copy in a new tab…"}),
    hint(s.atHome?"You choose when to connect.":copyNote));
  d.classList.add("connection-dialog","transfer-progress");
  d.setAttribute("aria-busy","true");
  // A second click lands on the backdrop. Once sent, the editor may already
  // be committing the copy, so there is no misleading Close or Cancel action.
  d.setAttribute("closedby","none");
  d.addEventListener("cancel",e=>e.preventDefault());
  d.querySelector("header button").remove();
  const progress=d.querySelector("[role=status]");
  progress.tabIndex=-1;
  progress.focus();
  let ticket;
  try {
    ticket=await challenge;
    await ui.finish();
    await s.queue;
    ready(ui);
    const copy=await s.transfer(id);
    if (!d.open || s.doc.id!==id || (!copy.start && s.doc.updatedAt!==copy.revision))
      throw Error("The canvas changed. Review it and try again.");
    if (copy.start) copy.agent=byAgent;
    else copy.view={
      top:Math.max(0,ui.stage.scrollTop),left:Math.max(0,ui.stage.scrollLeft),zoom:ui.zoom,
      selected:[...ui.selection].slice(0,50),appearance:document.documentElement.dataset.appearance,
      reviewOnly:s.reviewOnly,agent:byAgent,
    };
    const accepted=await sendTransfer(ticket,copy);
    if (!accepted?.accepted) throw Error("The new tab didn’t confirm the copy. Try again.");
    (ui.originals??=new Set()).add(id);
    if (!copy.start) {
      try {sessionStorage.setItem(marker(id),"yes");} catch {}
    } else {
      $("#home .open-ternlet")?.replaceWith(resumeButton(ui));
    }
    d.close();
    if (s.doc.id===id) {
      ui.render();
      toast(copy.start?"Continue in the built-in editor.":"Your editable copy is ready in Ternlet Canvas.");
    }
  } catch (error) {
    if (ticket) sendTransfer(ticket,null);
    d.close();
    if (!d.isConnected && s.doc.id!==id) return;
    if ($("dialog[open]") || s.doc.id!==id) return toast(error);
    const retry=modal("Your web canvas is safe",el("p",{role:"alert",text:error.message}),
      hint("Your original is still here. Retrying won’t overwrite your built-in copy."));
    retry.classList.add("connection-dialog","transfer-retry");
    retry.append(row(!s.atHome && manualCopy(ui,false),openButton(ui,retry,byAgent)));
  } finally {ui.transferring=false;}
}

export function resumeButton(ui,dialog) {
  return button(null,"Edit web original",e=>{
    if (!e.isTrusted) return;
    dialog?.close();
    ui.originals?.delete(ui.s.doc.id);
    try {sessionStorage.removeItem(marker(ui.s.doc.id));} catch {}
    if (ui.s.atHome) e.currentTarget.replaceWith(openButton(ui));
    ui.render();
    toast("Edits here won’t change the built-in copy.");
  },"Edit web original");
}

function continuation(ui) {
  const id=ui.s.doc.id;
  const bar=el("div",{id:"continueAgent",class:"chrome"},
    icon("agent"),el("span",{text:"Continue this conversation in the built-in tab."}),
    button(null,"Continue with agent",async e=>{
      if (!e.isTrusted || ui.s.doc.id!==id) return;
      await request("continue");
      bar.remove();
      toast("Check the message in chat before sending.");
    },"Continue with agent"),
    button("close","Dismiss invitation",()=>bar.remove()));
  $("#workspace").before(bar);
}

// Only the compiled editor calls take. No key is supplied by the URL and no
// browser data, destination id or grant is returned to the published page.
export async function receive(ui,onReview) {
  const {s}=ui;
  ui.receiving=true;
  let receipt,copy,saved;
  try {
    const delivery=await request("handoff.take");
    receipt=delivery.receipt;
    copy=delivery.payload;
    saved=await s.receive(copy);
    await request("handoff.accepted",{receipt});
  } catch {
    if (receipt) await request("handoff.failed",{receipt}).catch(()=>{});
    ui.receiving=false;
    await s.start();
    await ui.runtime.enteredEditor();
    modal("Couldn’t finish opening the canvas",hint("Your web original is safe. Return to its tab and try again. A copy already saved here will reopen without being overwritten."));
    return;
  }
  ui.receiving=false;
  const doc=s.doc.id;
  history.replaceState(null,"",s.atHome?location.pathname:"#doc="+s.doc.id);
  ui.sync();
  await ui.runtime.enteredEditor();
  if (s.doc.id!==doc) return;
  if (copy.start) {
    if (copy.agent) continuation(ui);
    return toast("Ready in the built-in editor.");
  }
  const view=copy.view;
  if (!saved.existing) {
    document.documentElement.dataset.appearance=view.appearance;
    s.reviewOnly ||= view.reviewOnly;
    ui.zoom=view.zoom;
    ui.render();
    ui.select(view.selected.filter(id=>ui.nodes.has(id)));
    ui.stage.scrollTo(view.left,view.top);
  }
  const message=saved.existing?"Reopened your built-in copy. Your edits here are intact.":"Your editable copy is ready in Ternlet Canvas.";
  if (view.agent) continuation(ui);
  if (ui.runtime.active && !ui.runtime.connected) onReview(message);
  else toast(message);
}
