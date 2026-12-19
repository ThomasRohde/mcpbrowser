// Renderers plugged into renderDoc by the editor and installed applications.
// No privileged channel is included in the offline bundle.
import { el, icon } from "./ui.js";

export const sources={
  tabs:"Open tabs",favorites:"Favorites",tasks:"Agent activity",tools:"Website tools",
  preferences:"Browser preferences",website:"Website results",
};
export const actions={
  activate:"Go to tab",pin:"Pin tab",openFavorite:"Open favorite",invoke:"Run on website",
  open:"Open web address",surface:"Open in Ternlet",refresh:"Refresh data",preferences:"Review preferences",restore:"Restore preferences",
};
export const states={
  loading:"Connecting…",unavailable:"Browser unavailable",paused:"Paused",error:"Check connection",
  disconnected:"Disconnected preview",unauthorized:"Waiting for access",connected:"Connected",
};

function prompt(runtime,id,p) {
  const run=p.run;
  const noRestore=run.action==="restore" && !runtime.data.restore;
  const disabled=!runtime.connected || noRestore || (!runtime.data.actions && run.action!=="refresh");
  const title=!runtime.connected?states[runtime.data.status]:noRestore?"No previous change available":
    disabled?"Allow actions in Connections":actions[run.action];
  if (run.action==="open" && !run.url) {
    const input=el("input",{type:"search",placeholder:p.label,"aria-label":p.label,autocomplete:"off",maxlength:2000,disabled});
    const submit=el("button",{type:"submit","aria-label":"Go",disabled},icon("right"));
    const form=el("form",{class:"cv-omnibox",title,role:"search"},icon("search",21),input,submit);
    form.onsubmit=e=>{
      e.preventDefault();
      if (!input.value.trim()) return input.focus();
      runtime.run(e,id,"button",{query:input.value});
    };
    return form;
  }
  const glyph=run.action==="surface" ? ({agent:"agent",settings:"control",favorites:"star",canvas:"gallery",dashboard:"chart",newTab:"plus",sidebar:"inspect"})[run.surface]
    : ({preferences:"control",restore:"undo",refresh:"refresh",open:"expand"})[run.action];
  const btn=el("button",{class:"cv-button cv-action "+p.variant,title,disabled},icon(glyph,17),el("span",{text:p.label}));
  btn.onclick=e=>runtime.run(e,id,"button");
  return btn;
}

function readSite(runtime,id,live,area) {
  const matches=runtime.data.tools.filter(t=>t.name===live.tool && t.readOnly);
  if (!matches.length) {
    area.append(el("p",{class:"cv-live-note",text:"Open a site offering the “"+live.tool+"” tool to begin."}));
    return;
  }
  const chosen=runtime.results.get(id)?.target;
  const options=matches.map(t=>el("option",{value:t.epoch,selected:t.epoch===chosen?.epoch,
    text:t.title+" · Tab "+t.tabId+(t.status!=="Available"?" · Locked":"")}));
  const picker=el("select",{"aria-label":"Website tab"},options);
  const read=el("button",{class:"cv-button primary"},icon("refresh",16),"Read");
  const origin=el("small",{class:"cv-site-origin",dir:"ltr"});
  const message=el("p",{class:"cv-live-note",text:"Allow this site in Ternlet to use its tools."});
  const update=()=>{
    const selected=matches[picker.selectedIndex];
    const locked=selected.status!=="Available";
    origin.textContent=selected.origin;
    picker.title=selected.title+" · "+selected.origin+" · Tab "+selected.tabId;
    message.hidden=!locked;
    read.disabled=locked || (!!runtime.busy && runtime.busy!==id);
    picker.disabled=!!runtime.busy;
  };
  picker.onchange=()=>{
    runtime.siteChoices.set(id,picker.value);
    if (runtime.results.has(id)) {
      runtime.results.delete(id);
      runtime.repaint();
    }
    update();
  };
  if (matches.some(t=>t.epoch===runtime.siteChoices.get(id))) picker.value=runtime.siteChoices.get(id);
  update();
  if (runtime.busy===id && runtime.siteRequest) {
    read.textContent="Cancel";
    read.onclick=()=>runtime.siteRequest?.abort();
  } else read.onclick=e=>runtime.run(e,id,"read",{target:matches[picker.selectedIndex]});
  area.append(el("div",{class:"cv-site-picker"},picker,read),origin,message);
}

// Rows are always addressed through the calculation engine's source index,
// including when filters and computed columns affect the visible collection.
function collection(runtime,block,ctx,wrap) {
  const {id,props:p}=block, spec=p.live;
  const raw=runtime.rows(id,spec);
  const {indices,matches:taskMatches}=ctx.model.tables[id];
  const records=p.rows.map((cells,i)=>({cells,row:raw[indices?.[i]??i]})).filter(r=>!!r.row);
  const results=el("div",{class:"cv-results"});
  function paint() {
    const query=(runtime.queries.get(id)??"").toLocaleLowerCase().trim();
    const matches=query && taskMatches===undefined?records.filter(r=>r.cells.some(v=>String(v??"").toLocaleLowerCase().includes(query))):records;
    const groups=new Map();
    for(const entry of matches.slice(0,spec.limit??200)) {
      const key=spec.groupBy?String(entry.row[spec.groupBy]||"Other"):"";
      if (!groups.has(key)) groups.set(key,[]);
      groups.get(key).push(entry);
    }
    results.replaceChildren();
    if (!matches.length) results.append(el("div",{class:"cv-live-note",text:query?"No matches. Try another search.":spec.empty||"No items here yet."}));
    for(const [name,entries] of groups) {
      if (name) results.append(el("div",{class:"cv-list-group"},el("span",{text:name}),el("small",{text:entries.length})));
      const list=el("div",{class:"cv-live-items "+spec.view,role:"list"});
      for(const {row} of entries) {
        const heading=String(row[spec.title??"title"]??row[p.columns[0]]??"Untitled");
        const detail=[row[spec.detail],row[spec.meta]].filter(v=>v!=null && v!=="").join("  ·  ");
        const disabled=!runtime.data.actions;
        const title=spec.run?disabled?"Allow actions in Connections":(spec.run.label||actions[spec.run.action])+" · "+heading:heading;
        const body=el(spec.run?"button":"div",{class:"cv-item-body",title,disabled:!!spec.run && disabled});
        const letter=Array.from(heading.trim().replace(/^the\s+/i,""))[0]?.toLocaleUpperCase()||"·";
        const mark=spec.source==="tasks"?icon("agent",18):spec.source==="website"?icon("layers",17):letter;
        body.append(el("span",{class:"cv-item-mark","aria-hidden":"true"},mark),
          el("span",{class:"cv-item-copy"},el("strong",{text:heading,dir:"auto"}),detail && el("small",{text:detail,dir:"auto"})));
        if (spec.badge && row[spec.badge]!=null && row[spec.badge]!=="") body.append(el("span",{class:"cv-item-badge",text:String(row[spec.badge])}));
        if (spec.run) {
          body.append(icon("expand",15));
          body.onclick=e=>runtime.run(e,id,"row",{row});
        }
        const item=el("div",{class:"cv-item",role:"listitem","data-active":row.active===true || row.running===true},body);
        if (spec.extra) {
          const pin=spec.extra.action==="pin";
          const caption=pin && row.pinned?"Unpin tab":spec.extra.label||actions[spec.extra.action];
          const extra=el("button",{class:"cv-item-extra","aria-label":caption+" · "+heading,title:caption,
            "aria-pressed":pin?String(row.pinned):null,disabled},icon(pin?"pin":"right",16),!pin && caption);
          extra.onclick=e=>runtime.run(e,id,"extra",{row});
          item.append(extra);
        }
        list.append(item);
      }
      results.append(list);
    }
    const limit=spec.limit??200;
    const total=taskMatches??matches.length;
    if (total>limit && spec.search) results.append(el("small",{class:"cv-live-note",text:"Showing "+limit+" of "+total+". Search to narrow the list."}));
  }
  if (spec.search) {
    const placeholder="Search "+(p.caption||sources[spec.source]).toLocaleLowerCase();
    const input=el("input",{type:"search",placeholder,"aria-label":placeholder,maxlength:150,autocomplete:"off"});
    input.value=runtime.queries.get(id)??"";
    input.oninput=()=>{
      runtime.queries.set(id,input.value);
      if (taskMatches===undefined) return paint();
      const {selectionStart,selectionEnd}=input;
      runtime.repaint();
      if (document.activeElement?.type==="search") document.activeElement.setSelectionRange(selectionStart,selectionEnd);
    };
    wrap.append(el("label",{class:"cv-query"},icon("search",17),input));
  }
  wrap.append(results);
  paint();
}

function connection(runtime,block,ctx,table) {
  const {id,props:p}=block;
  if (p.run) return prompt(runtime,id,p);
  const spec=p.live;
  const result=runtime.results.get(id);
  const wrap=el("div",{class:"cv-live","data-source":spec.source});
  if (p.caption && (spec.view!=="table" || !runtime.connected)) wrap.append(el("h3",{text:p.caption}));
  if (!runtime.connected) {
    wrap.append(el("div",{class:"cv-live-note"},icon("connect",16),states[runtime.data.status]));
    return wrap;
  }
  if (spec.source==="website") {
    readSite(runtime,id,spec,wrap);
    if (result?.message || result?.error) wrap.append(el("div",{class:"cv-live-note",role:"status",text:result.message || result.error}));
    if (!result?.rows) return wrap;
  }
  if (spec.view==="source") wrap.append(el("small",{class:"cv-live-note",
    text:sources[spec.source]+" · "+p.rows.length+" rows"+(spec.source==="website"?"":" · Hidden in Present")}));
  else if (spec.view==="table") wrap.append(table());
  else collection(runtime,block,ctx,wrap);
  return wrap;
}

export function liveOptions(runtime) {
  return {
    privateValues:runtime.connected,
    waitingForResult:b=>b.props.live.source==="website" && !runtime.results.get(b.id)?.rows,
    connectionKey:({id,props:p})=>[runtime.data.status,runtime.data.actions,
      p.run?.action==="restore" && !!runtime.data.restore,
      p.live?.source==="website" && [runtime.data.tools,runtime.results.get(id),runtime.busy,!!runtime.siteRequest],
      p.live && runtime.rows(id,p.live).map(r=>r.epoch)],
    connection:(...args)=>connection(runtime,...args),
  };
}
