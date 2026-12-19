// Portable data contract. No host imports, browser results or permissions.
export const FIELDS = {
  tabs:["id","title","domain","active","pinned","duplicates","tools","status","copies"],
  tasks:["id","tabId","title","domain","provider","status","running","calls","started"],
  favorites:["id","title","domain","folder","onBar"],
  preferences:["themePreset","darkMode","showBookmarksBar","restoreSession","searchEngine"],
  tools:["tabId","title","domain","name","source","readOnly","status","access"],
  website:[],
};
export const PREFERENCES = FIELDS.preferences;
export const CHOICES = {
  themePreset:["nordic","ocean","sage","lavender","warm","graphite"],
  searchEngine:["google","duckDuckGo","bing","perplexity","kagi"],
  darkMode:[true,false],showBookmarksBar:[true,false],restoreSession:[true,false],
};
const key = /^[a-zA-Z_][\w-]{0,63}$/;
const safeKey = v => typeof v==="string" && key.test(v) && !["__proto__","prototype","constructor"].includes(v);
const string = (v,limit=120)=>{
  if (typeof v!=="string" || v.length>limit) throw Error("Expected text up to "+limit+" characters.");
  return v;
};
function fields(obj,allowed) {
  if (!obj || Array.isArray(obj) || typeof obj!=="object") throw Error("Expected a connection object.");
  for (const k of Object.keys(obj)) if (!allowed.includes(k)) throw Error("Unknown connection field: "+k);
}
function choice(v,list) {
  if (!list.includes(v)) throw Error("Choose one of "+list.join(", ")+".");
  return v;
}
function toolName(v) {
  if (typeof v!=="string" || !/^[\w.-]{1,96}$/.test(v)) throw Error("Use the exact WebMCP tool name.");
  return v;
}
function params(args={},columns=[]) {
  fields(args,Object.keys(args));
  if (Object.keys(args).length>16) throw Error("Pass at most 16 parameters.");
  return Object.fromEntries(Object.entries(args).map(([k,v])=>{
    if (!safeKey(k)) throw Error("Invalid parameter name.");
    if (typeof v==="string") return [k,string(v,500)];
    if (typeof v==="boolean" || Number.isFinite(v)) return [k,v];
    fields(v,["control","field"]);
    if (Object.keys(v).length!==1) throw Error("Choose one control or row field.");
    if (v.control && /^[\w-]{1,40}$/.test(v.control)) return [k,{control:string(v.control)}];
    return [k,{field:choice(v.field,columns)}];
  }));
}

export function normalizeRun(r,source,columns) {
  const available = source ? ({
    tabs:["activate","pin"], tasks:["activate"], favorites:["openFavorite"],
    website:["invoke"], tools:["activate"], preferences:[],
  })[source] : ["open","surface","refresh","preferences","restore"];
  const action=choice(r?.action,available);
  const out={action};
  if (r.label!=null) out.label=string(r.label,40);
  if (action==="surface") out.surface=choice(r.surface,["agent","settings","favorites","canvas","newTab","dashboard","sidebar"]);
  if (action==="open" && r.url) {
    const url=new URL(string(r.url,2048));
    if (url.protocol!=="https:" || url.username || url.password) throw Error("Use an HTTPS destination without credentials.");
    out.url=url.href;
  }
  if (action==="invoke") {
    out.tool=toolName(r.tool);
    out.params=params(r.params,columns);
  }
  if (action==="preferences") {
    out.params=params(r.params);
    for (const [k,v] of Object.entries(out.params)) {
      choice(k,PREFERENCES);
      if (!v?.control) choice(v,CHOICES[k]);
    }
    if (!Object.keys(out.params).length) throw Error("Specify preferences to review.");
  }
  fields(r,Object.keys(out));
  return out;
}

export function liveTable(p) {
  const spec=p.live;
  const source=choice(spec?.source,Object.keys(FIELDS));
  if (p.source || p.rows?.length) throw Error("Live tables cannot include saved rows or another source. Link a separate table to this id.");
  const columns=source==="website"?p.columns:FIELDS[source];
  if (!Array.isArray(columns) || !columns.length || columns.length>24 || !columns.every(safeKey) ||
      new Set(columns).size!==columns.length) throw Error("Supply 1–24 distinct result field names as columns.");
  const live={source,view:choice(spec.view??"list",["list","tiles","table","source"])};
  if (source==="website") {
    live.tool=toolName(spec.tool);
    live.params=params(spec.params);
  }
  const optional=["title","detail","meta","badge","groupBy"];
  for(const k of optional) if (spec[k]!==undefined && spec[k]!=="") live[k]=choice(spec[k],columns);
  for(const k of ["run","extra"]) if(spec[k]) live[k]=normalizeRun(spec[k],source,columns);
  if (spec.search!=null) live.search=choice(spec.search,[true,false]);
  if (spec.limit!=null) {
    if (!Number.isInteger(spec.limit) || spec.limit<1 || spec.limit>200) throw Error("Choose a row limit between 1 and 200.");
    live.limit=spec.limit;
  }
  if (spec.empty!=null) live.empty=string(spec.empty,240);
  fields(spec,[...Object.keys(live),...optional]);
  return {live,columns:columns.slice(),rows:[]};
}

// Grant identity includes definitions and the controls an action can read.
// Neither titles of unrelated blocks nor a person's current inputs confer authority.
export function manifest(doc) {
  const defs=[];
  for(const {id,props:p} of doc.blocks) {
    if (p.live) defs.push({id,caption:p.caption,columns:p.columns,live:p.live});
    if (p.run) defs.push({id,label:p.label,run:p.run});
    if (p.preference) defs.push({id,preference:p.preference,input:p});
  }
  const inputs=new Set(defs.flatMap(d=>[d.live,d.run,d.live?.run,d.live?.extra]
    .flatMap(run=>Object.values(run?.params??{}).map(v=>v?.control).filter(Boolean))));
  for (const {id,type,props} of doc.blocks) {
    if (type==="control" && inputs.has(id) && !props.preference) defs.push({id,input:props});
  }
  return defs;
}

export function validateConnections(doc, byId, report) {
  const defs=manifest(doc);
  if (defs.length>40 || JSON.stringify(defs).length>32000) throw Error("Use up to 40 connected blocks and 32 KB of definitions.");
  for (const d of defs) {
    for(const spec of [d.live,d.run,d.live?.run,d.live?.extra]) {
      for(const [key,binding] of Object.entries(spec?.params||{})) {
        if (binding?.control && byId.get(binding.control)?.type!=="control") report("Missing input control "+binding.control+".",d.id);
        if (binding?.control && spec.tool && byId.get(binding.control)?.props.preference)
          report("Website tools cannot receive a browser preference binding.",d.id);
        const input=binding?.control && byId.get(binding.control)?.props;
        if (input && spec.action==="preferences") {
          const values=CHOICES[key];
          const valid=typeof values[0]==="boolean"?input.kind==="toggle":
            input.kind==="select" && input.options.every(v=>values.includes(v));
          if (!valid) report("Use a compatible control for "+key+".",d.id);
        }
      }
    }
  }
}

export const CONNECTION_GUIDE = {
  tasks:"On task lists and tiles, formulas count the rows shown after filter, search and limit. Use the same table id for a warning and its list. Use a separate source view for totals independent of search.",
  first:"Check canvas_context.environment before building. Having browser tools does not give a canvas native access. Follow recommendedAction first. Keep existing work and never navigate the original away.",
  sources:FIELDS,
  preferenceValues:CHOICES,
  table:"Set table.props.live with source and optional view list | tiles | table | source (data only). Omit rows. Use title, detail, meta, badge and groupBy column names, search:true, limit, empty. Filters, computed columns, linked tables, COUNT(id), charts and {{expressions}} work as usual. Set props.when to a boolean formula to show a block in Present.",
  actions:"On live tables set live.run or live.extra to {action:'activate'|'pin'} for tabs, activate for tasks/tools or openFavorite for favorites. On buttons set props.run with action refresh, open (optional HTTPS url, otherwise search box), surface (surface: agent, favorites, settings, canvas, newTab, dashboard, sidebar), preferences or restore.",
  preferences:"A select or toggle control can bind props.preference to a preferences field. A button can set run:{action:'preferences',params:{darkMode:{control:'night'}}}. The user reviews the exact changes before any write.",
  website:"Set live.source='website', live.tool to an exact read-only tool name, columns to expected scalar fields and live.params to literal values or {control:'id'}. Results must be an object, array, or {rows:[...]}. A row run:{action:'invoke',tool:'name',params:{id:{field:'id'}}} requires user confirmation on that same site tab. Reconnect after navigation.",
  safety:"Use canvas_edit validate, then propose. Validation checks definitions only. Changing a definition needs a new review. Only the user can connect, enable actions or install in the built-in editor. Use canvas_inspect for definitions and connection status. Live rows, runtime inputs, grants and computed private values stay private. Shared pages open disconnected.",
  example:[{action:"add",type:"table",id:"work",props:{caption:"Open work",live:{source:"tabs",title:"title",detail:"domain",search:true,run:{action:"activate"}}}},
    {action:"add",type:"stat",id:"total",props:{label:"Tabs",value:"=COUNT(work)"}}],
};
