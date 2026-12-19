// Addresses select a probe, never a permission. Only a positive reply from
// the dedicated controller enables native operations. The published page has
// three messages of its own and cannot use the editor's channel.
import { manifest } from "./connections.js";
import { el, button, row, modal, hint, toast, icon } from "./ui.js";

const topLevel=typeof window!=="undefined" && window===window.top;
const webview=topLevel && window.chrome?.webview;
const bundled=webview && location.origin==="https://canvas.ternlet.invalid" && location.pathname==="/" && !location.search;
const site=topLevel && location.origin==="https://thomasrohde.github.io" && ["/ternlet/canvas/","/ternlet/canvas/index.html"].includes(location.pathname);
const ternlet=!!(webview && window.__TERNLET_BRIDGE_INSTALLED__);
const bridge=(bundled || (site && ternlet)) && webview;
const pending=new Map();
const changed=new EventTarget();
let foreground=true;
let gesture;
if (bridge) bridge.addEventListener("message",e=>{
  const msg=e.data;
  if (msg?.type!=="internalResponse") return;
  if (msg.requestId==="canvas.gesture") return gesture?.(msg);
  if (!bundled) return pending.get(msg.requestId)?.(msg);
  if (msg.requestId==="canvas.changed") return changed.dispatchEvent(new CustomEvent("change",{detail:msg.result}));
  if (msg.requestId==="canvas.visibility") {
    foreground=msg.result===true;
    return changed.dispatchEvent(new Event("visibility"));
  }
  pending.get(msg.requestId)?.(msg);
});

function exchange(op,args={},signal,timeout=5000) {
  return new Promise((resolve,reject)=>{
    if (!bridge) return reject(Error("Open the built-in Canvas in Ternlet."));
    signal?.throwIfAborted();
    const requestId=crypto.randomUUID();
    const abort=()=>{
      if (op==="website") {
        try {bridge.postMessage({type:"internalRequest",op:"canvas.cancel",requestId,args:{}});} catch {}
      }
      finish({error:"Request cancelled."});
    };
    const timer=setTimeout(()=>finish({error:"Request timed out. Check the browser before retrying."}),timeout);
    function finish(msg) {
      clearTimeout(timer);
      signal?.removeEventListener("abort",abort);
      pending.delete(requestId);
      if (msg.ok) resolve(msg.result);
      else reject(Error(msg.error || "Browser unavailable."));
    }
    pending.set(requestId,finish);
    signal?.addEventListener("abort",abort,{once:true});
    try {bridge.postMessage({type:"internalRequest",op:"canvas."+op,requestId,args});}
    catch {finish({error:"Cannot reach Ternlet."});}
  });
}

const probe=bridge && await exchange(bundled?"environment":"handoff.probe",{},null,bundled?5000:1200).catch(()=>null);
export const native=!!(bundled && probe?.protocol===1 && ["built_in","installed"].includes(probe.editor));
export const handoffAvailable=!!(site && probe?.protocol===1 && probe.status==="available");
export const client={
  editor:native?probe.editor:"published",ternlet,native,handoffAvailable,
  restricted:!topLevel || probe?.status==="restricted" || (!!bundled && !native),
  older:!!(site && ternlet && !probe),
};

export function request(op,args={},signal) {
  if (!native) return Promise.reject(Error("Open the built-in Canvas in Ternlet."));
  return exchange(op,args,signal,op==="website"?18000:5000);
}

// Called synchronously in the button handler. Ternlet intercepts this fixed
// target, verifies the top frame and the user gesture, and issues a challenge.
// No document, ticket, identity or permission is encoded in the target.
export function beginTransfer(event) {
  return new Promise((resolve,reject)=>{
    if (!handoffAvailable || !event.isTrusted || gesture) return reject(Error("Use Open in Ternlet Canvas in this tab."));
    const timer=setTimeout(()=>finish({error:"Ternlet didn’t respond. Try again or save a JSON copy."}),4500);
    function finish(msg) {
      clearTimeout(timer);
      gesture=null;
      if (msg.ok && msg.result?.ticket) resolve(msg.result.ticket);
      else reject(Error(msg.error || "Could not start the transfer."));
    }
    gesture=finish;
    try {window.open("https://canvas.ternlet.invalid/#open-from-web","_blank","noopener");}
    catch {finish({error:"Ternlet could not open a new tab."});}
  });
}

export function sendTransfer(ticket,copy) {
  if (!handoffAvailable) return Promise.reject(Error("Transfer unavailable."));
  if (!copy) return exchange("handoff.cancel",{ticket}).catch(()=>{});
  return exchange("handoff.send",{ticket,...copy},null,32000);
}

// The dialog and its controls live outside the document's CSS scope.
// Tool calls cannot click a button, answer a review or grant access.
export function review(title,content,label,signal) {
  return new Promise(resolve=>{
    if (signal?.aborted) return resolve(false);
    const d=modal(title,content);
    d.classList.add("connection-dialog");
    d.append(row(button(null,"Cancel",()=>d.close(),"Cancel"),
      button("check",label,e=>{if(e.isTrusted)d.close("approved");},label,"primary")));
    const dismiss=()=>d.close();
    signal?.addEventListener("abort",dismiss,{once:true});
    d.addEventListener("close",()=>{
      signal?.removeEventListener("abort",dismiss);
      resolve(d.returnValue==="approved");
    },{once:true});
  });
}

export function records(value,columns) {
  if (value?.structuredContent) value=value.structuredContent;
  else if (value?.content?.[0]?.type==="text") {
    try {value=JSON.parse(value.content[0].text);} catch {throw Error("Expected JSON from this tool.");}
  }
  const input=Array.isArray(value)?value:Array.isArray(value?.rows)?value.rows:[value];
  if (input.length>500) throw Error("More than 500 results. Narrow the request.");
  return input.map(record=>Object.fromEntries(columns.map(name=>{
    if (!record || !Object.hasOwn(record,name)) throw Error("Result changed. Missing field “"+name+"”.");
    const v=record[name];
    if (!(v===null || typeof v==="boolean" || Number.isFinite(v) || (typeof v==="string" && v.length<=2048)))
      throw Error("Choose a short text, number or boolean field for “"+name+"”.");
    return [name,v];
  })));
}

function argumentsFor(params,doc,row) {
  return Object.fromEntries(Object.entries(params??{}).map(([k,v])=>{
    if (v?.control) v=doc.blocks.find(b=>b.id===v.control && b.type==="control")?.props.value;
    else if (v?.field) v=row?.[v.field];
    if (v==null) throw Error("Missing parameter "+k+".");
    return [k,v];
  }));
}

export const preferenceLabels={darkMode:"Dark appearance",themePreset:"Color theme",showBookmarksBar:"Favorites bar",restoreSession:"Restore tabs after restart",searchEngine:"Search engine"};
const show=v=>typeof v==="boolean"?(v?"On":"Off"):v==="duckDuckGo"?"DuckDuckGo":v[0].toUpperCase()+v.slice(1);
function preview(before,after,palette,restoring) {
  const panel=el("div",{class:"preference-diff"});
  for(const [key,name] of Object.entries(preferenceLabels)) {
    if (before[key]===after[key]) continue;
    panel.append(el("div",{},el("span",{text:name}),el("s",{text:show(before[key])}),el("strong",{text:show(after[key])})));
  }
  if (!panel.childElementCount) throw Error("These settings are already in use.");
  const sample=el("div",{class:"preference-sample","aria-label":"Browser color preview",role:"img"},
    el("div",{},el("span",{},icon("home",14),"New tab"),icon("plus",14)),
    el("div",{},icon("left",15),icon("refresh",15),
      el("span",{},icon("search",14),"Search with "+show(after.searchEngine)),el("b",{},icon("agent",16))),
    after.showBookmarksBar && el("div",{},icon("star",14),"Favorites"));
  for (const [name,color] of Object.entries(palette)) sample.style.setProperty("--sample-"+name,color);
  sample.style.color=after.darkMode?"#f6f7fc":"#21293a";
  return el("div",{},sample,panel,hint(restoring?"Restores the last Canvas change for this profile.":
    "Applies to this profile. You can restore the most recent change in Browser Designer."));
}

export class Runtime {
  constructor(repaint) {
    this.repaint=repaint;
    this.inputs=new Map();
    this.results=new Map();
    this.queries=new Map();
    this.siteChoices=new Map();
    this.data={status:native?"loading":"disconnected"};
    this.opening=!!probe?.opening;
    this.defs=[];
    this.active=false;
    this.generation=0;
    this.updated=null;
    this.controller=new AbortController();
    if (native) {
      const visibility=()=>{
        if (document.hidden || !foreground) this.suspend("paused");
        else this.refresh();
      };
      document.addEventListener("visibilitychange",visibility);
      changed.addEventListener("visibility",visibility);
      changed.addEventListener("change",event=>{
        if (event.detail?event.detail!==this.doc?.id:!this.data.preferences) return;
        this.suspend("loading");
        this.refresh();
      });
    }
  }

  bind(doc) {
    const defs=manifest(doc);
    const signature=JSON.stringify([doc.id,defs]);
    this.doc=doc;
    if (this.signature===signature) return;
    this.signature=signature;
    this.defs=defs;
    this.active=!!defs.length;
    this.queries.clear();
    this.suspend(native?"loading":"disconnected",false);
    if (native && this.active) this.refresh();
  }

  suspend(status,render=true) {
    this.generation++;
    this.controller.abort();
    this.siteRequest?.abort();
    this.siteRequest=null;
    this.controller=new AbortController();
    clearTimeout(this.timer);
    this.reading=null;
    if (status!=="paused") this.inputs.clear();
    this.results.clear();
    this.siteChoices.clear();
    if (status!=="paused") this.queries.clear();
    this.data={status};
    this.updated=null;
    this.busy=null;
    if (render && this.active) this.repaint();
  }

  args() {return {doc:this.doc.id,defs:this.defs};}
  get connected() {return this.data.status==="connected";}
  get temporaryInputs() {return native && this.active;}
  status(id) {
    if (!this.connected) return this.data.status;
    const live=this.defs.find(item=>item.id===id)?.live;
    if (live?.source==="website") {
      const tools=this.data.tools?.filter(t=>t.name===live.tool && t.readOnly)??[];
      if (!tools.length) return "source_unavailable";
      if (!tools.some(t=>t.status==="Available")) return "restricted";
      const result=this.results.get(id);
      if (result?.error) return "source_unavailable";
      if (!result?.rows) return "awaiting_read";
    }
    return this.data.status;
  }

  // WebView2 can still report #receive as the sender for the first message
  // after replaceState. Keep reads paused until the host sees the editor.
  async enteredEditor() {
    if (!this.opening) return;
    try {
      for (const delay of [0,16,32,64,128,256,512]) {
        if (delay) await new Promise(resolve=>setTimeout(resolve,delay));
        if (!(await request("environment")).opening) break;
      }
    } catch { /* refresh handles an unavailable host and retries */ }
    this.opening=false;
    await this.refresh();
  }

  async refresh() {
    if (!native || !this.active || this.opening || document.hidden || !foreground || location.hash==="#receive") return;
    if (this.reading) return this.reading;
    const generation=this.generation;
    clearTimeout(this.timer);
    this.reading=(async()=>{
      try {
        const data=await request("read",this.args(),this.controller.signal);
        if (generation!==this.generation) return;
        this.updated=Date.now();
        const different=JSON.stringify(data)!==JSON.stringify(this.data);
        this.data=data;
        if (!this.connected) {
          if (data.status!=="paused") {this.inputs.clear();this.queries.clear();}
          this.results.clear();
        }
        for(const [id,r] of this.results) {
          if (r.target && !this.data.tools?.some(t=>t.epoch===r.target.epoch && t.name===r.target.name && t.status==="Available"))
            this.results.set(id,{error:"The site changed or closed. Choose a tab again."});
        }
        if (different) this.repaint();
      } catch {
        if (generation!==this.generation) return;
        this.results.clear();
        this.inputs.clear();
        this.data={status:"unavailable"};
        this.repaint();
      } finally {
        if (generation===this.generation) {
          this.reading=null;
          if (!document.hidden && foreground && !["unauthorized","paused"].includes(this.data.status))
            this.timer=setTimeout(()=>this.refresh(),this.connected?2000:5000);
        }
      }
    })();
    return this.reading;
  }

  rows(id,live) {
    return live.source==="website"?this.results.get(id)?.rows??[]:this.data[live.source]??[];
  }

  // This ephemeral projection is never handed to Session, the authoring
  // inspector, undo/proposals, canvas_inspect, JSON or the HTML exporter.
  project(doc) {
    if (!this.connected && !this.inputs.size) return doc;
    const blocks=doc.blocks.map(b=>{
      const p=b.props;
      if (p.live) {
        const rows=this.rows(b.id,p.live).map(row=>p.columns.map(k=>row[k]??null));
        // Task lists drive warnings and counters. Keep the transient search
        // on this projection only, never on a saved document or grant.
        const tasks=p.live.source==="tasks" && ["list","tiles"].includes(p.live.view);
        return {...b,props:{...p,rows,...(tasks && {taskQuery:this.queries.get(b.id)??""})}};
      }
      if (b.type==="control") {
        const value=this.inputs.get(b.id)??this.data.preferences?.[0]?.[p.preference];
        if (value!=null && (!p.options || p.options.includes(value))) return {...b,props:{...p,value}};
      }
      return b;
    });
    return {...doc,blocks};
  }

  change(id,value,preserve) {
    this.inputs.set(id,value);
    for (const d of this.defs) {
      if (!Object.values(d.live?.params??{}).some(p=>p?.control===id)) continue;
      if (this.busy===d.id) this.siteRequest?.abort();
      this.results.delete(d.id);
    }
    this.repaint(preserve);
  }

  async run(event,id,part,{row,query,target}={}) {
    if (!event.isTrusted || this.busy || !this.connected) return;
    const d=this.defs.find(item=>item.id===id);
    if (!d) return;
    const run=({button:d.run,row:d.live?.run,extra:d.live?.extra,read:d.live})[part];
    if (!run) return;
    const generation=this.generation;
    const current=()=>generation===this.generation && !document.hidden && foreground;
    const args={...this.args(),block:id,part};
    const signal=this.controller.signal;
    let pendingSite=false;
    try {
      this.busy=id;
      if (run.action==="refresh") {await this.refresh();toast("Sources refreshed");return;}
      if (part!=="read" && !this.data.actions) throw Error("Allow actions in Connections first.");
      const projected=this.project(this.doc);
      const params=argumentsFor(run.params,projected,row);
      if (run.tool) {
        const selected=target??this.results.get(id)?.target;
        const t=this.data.tools.find(t=>t.epoch===selected?.epoch && t.name===run.tool);
        if (!t) throw Error("The selected tab no longer offers “"+run.tool+"”. Read from an available site again.");
        if (t.status!=="Available") throw Error("Allow this site in Ternlet to use “"+run.tool+"”.");
        const summary=el("div",{},el("strong",{text:t.origin}),hint(t.title+" · Tab "+t.tabId),
          el("p",{text:"Tool: "+t.name}),el("pre",{text:JSON.stringify(params,null,2)}),
          hint("These parameters go to the selected site. The site controls what the tool does."));
        if (!await review(part==="read"?"Read from website":"Run website action",summary,part==="read"?"Read results":"Run once",signal) || !current()) return;
        pendingSite=true;
        if (part==="read") this.results.delete(id);
        this.siteRequest=new AbortController();
        this.repaint();
        const value=await request("website",{...args,params,target:t.tabId,epoch:t.epoch},this.siteRequest.signal);
        if (!current()) return;
        if (part==="read") this.results.set(id,{target:t,rows:records(value,d.columns),updated:Date.now()});
        else {
          const message=value?.message ?? value?.structuredContent?.message;
          this.results.set(id,{target:t,message:typeof message==="string"?message.slice(0,200):"Action complete. Read again for updated results."});
        }
        return;
      }
      if (["preferences","restore"].includes(run.action)) {
        const before=this.data.preferences[0];
        const restoring=run.action==="restore";
        Object.assign(args,{before,params});
        const {after,palette}=await request("preview",args,signal);
        if (!current() || !await review(restoring?"Restore preferences":"Preview preferences",
          preview(before,after,palette,restoring),restoring?"Restore now":"Apply to Ternlet",signal)) return;
        args.after=after;
      } else if (run.action==="open") {
        if (run.url && !await review("Open website",el("p",{text:run.url}),"Open in new tab",signal)) return;
        args.query=query;
      } else if (row) {
        args.target=row.tabId??row.id;
        args.epoch=row.epoch;
      }
      if (!current()) return;
      await request("action",args,signal);
      if (["preferences","restore"].includes(run.action)) { this.inputs.clear(); toast("Preferences updated"); }
      if (current()) await this.refresh();
    } catch (e) {
      if (!current()) return;
      if (pendingSite) {
        this.results.set(id,{error:e.message});
        await this.refresh();
      }
      else toast(e);
    } finally {
      if (generation===this.generation) {
        this.busy=null;
        if (run.tool) {this.siteRequest=null;this.repaint();}
      }
    }
  }
}
