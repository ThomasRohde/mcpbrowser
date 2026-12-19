import { $, el, button, guard, hint, icon, modal, row, toast, confirmAction } from "./ui.js";
import { BLOCK_TYPES, toExport } from "./model.js";
import { parseData } from "./calc.js";
import { GALLERY } from "./gallery.js";
import { download, exportHtml, fileName } from "./export.js";
import { native, handoffAvailable } from "./runtime.js";
import { openLabel } from "./handoff.js";

export function gallery(ui, close = ()=>{}, examples = GALLERY) {
  return el("div", {class:"gallery"}, examples.map(g => {
    const cover = g.blocks.find(b => b.type === "image").props;
    const item = el("button",{ class:"example",type:"button","aria-label": "Open example " + g.title },
      el("img",{src:cover.src,alt:""}),el("span", {class:"category",text:g.category}),
      el("strong",{text:g.title}),el("span",{class:"description",text:g.description}));
    item.onclick = () => guard(async () => {
      await ui.s.create(null,g);
      close();
    });
    return item;
  }));
}

export function welcome(ui) {
  const box = $("#welcome");
  box.replaceChildren(
    el("div",{class:"welcome-intro"},
      el("h1",{text:"Start a canvas"}),
      el("p", {text:"Write, sketch or explore a dataset. An agent in a WebMCP browser can work alongside you."}),
      row(button("text","Start writing",()=>ui.insert("text",{props:{text:""}}).then(()=>ui.command("edit")),"Write","primary"),
          button("board","Sketch a layout","draw","Sketch"),button("table","Import data","data","Import data"),
          button("plus","Insert a block","insert","All blocks"))),
    el("div",{class:"gallery-title"},el("h2",{text:"Explore a working example"}),hint("Each opens as your own editable copy.")),
    gallery(ui));
}

export async function files(ui) {
  const list = await ui.s.list();
  const active = ui.s.doc;
  const items = el("div",{class:"file-list"});
  if (!list.length) items.append(hint("No canvases saved here yet."));
  const d = modal("Your canvases",
    row(button("plus","New canvas",async()=>{await ui.s.create(); d.close();},"New canvas","primary"),
        button("files","Import canvas JSON",()=>pickFile(ui,"canvas",d),"Import JSON"),
        button("gallery","Example gallery",()=>{d.close();ui.command("gallery");},"Examples"),
        !ui.s.atHome && button("home","Canvas home",()=>{d.close();location.hash="home";},"Home")),
    items,
    hint(native?"These are your built-in canvases. Documents created on the web stay in your separate web library.":
      handoffAvailable?"These are your web canvases. Open a document, then choose Connections → Open in Ternlet Canvas to make a built-in copy.":
      "Saved on this device in this browser. Export JSON to move a canvas or keep a backup."));
  if (native) d.append(button("expand","Open web library",e=>{
    if (e.isTrusted) window.open("https://thomasrohde.github.io/ternlet/canvas/#library","_blank","noopener");
  },"Open web library"));
  if (!ui.s.atHome) d.append(row(
    button("copy","Make a copy",async()=>{await ui.s.create(null,{...active,title:active.title+" copy"});d.close();},"Make a copy")));
  for (const item of list) {
    const b = button(item.id===active.id?"check":"files","Open " + item.title,async()=>{await ui.s.open(item.id);d.close();},item.title);
    b.append(el("small",{text:item.blocks + (item.blocks===1?" block":" blocks")}));
    const remove=button("trash","Delete "+item.title,async()=>{
      const note=native?" Installed copies and grants stay in Manage apps.":"";
      if (!await confirmAction("Permanently delete the saved canvas “"+item.title+"”, its history, snapshots and proposals?"+note+
        " To hide a template, choose Customize Home instead.","Delete canvas")) return;
      try {
        await ui.s.remove(item);
        ui.savedDrafts?.delete(item.id);
        d.close();
        toast("Deleted “"+item.title+"” from Your canvases.");
      } catch (error) {
        d.close();
        toast("Could not delete “"+item.title+"”. "+error.message);
      }
    },"","danger");
    items.append(el("div",{class:"file-entry"},b,remove));
  }
}

export function pickFile(ui, kind, dialog) {
  const input = el("input",{type:"file",accept:kind==="canvas"?".json":kind==="image"?"image/png,image/jpeg,image/webp,image/gif,image/svg+xml":".csv,.tsv,.json"});
  const rev = ui.s.revision;
  input.onchange = () => guard(async()=>{
    const file = input.files[0];
    if (!file) return;
    if (file.size > 16 * 1024 * 1024) throw Error("Choose a file under 16 MiB.");
    if (kind === "image") {
      const reader = new FileReader();
      reader.onload = () => guard(()=>{
        ui.s.check(rev);
        return ui.insert("image",{ props:{src:reader.result,alt:file.name} });
      });
      reader.readAsDataURL(file);
    } else {
      const text = await file.text();
      ui.s.check(rev);
      if (kind === "canvas") await ui.s.create(null,text);
      else {
        const data = parseData(text,file.name.split(".").at(-1).toLowerCase());
        await ui.insert("table",{props:{...data,caption:file.name}});
      }
    }
    dialog?.close();
  });
  input.click();
}

export function exportMenu(ui) {
  const doc = ui.s.doc;
  const d = modal("Export “" + doc.title + "”", hint("Keep the editable document or give someone an interactive copy. Local history and pending proposals stay here."));
  function item(name,title,description,fn) {
    const b = button(name,title,async () => {
      b.disabled = true;
      try { await fn(); d.close(); } finally { b.disabled = false; }
    },title,"menu-item");
    b.append(hint(description));
    d.append(b);
  }
  item("present","Interactive HTML","Single offline file with live charts and controls. Excludes comments.",async()=>download(fileName(doc,"html"),await exportHtml(doc),"text/html"));
  item("files","Canvas JSON","Editable copy with embedded data, formulas and notes.",()=>download(fileName(doc,"json"),JSON.stringify(toExport(doc),null,2),"application/json"));
  const printNote=ui.runtime?.connected?"Prints the visible page, including live browser data. Check the preview before sharing.":
    "Print the current view using your browser. Tables show the current page.";
  item("text","Print or save PDF",printNote,()=>{d.close(); window.print();});
  const table = ui.model.tables[ui.focused];
  if (table) item("table","Visible data as CSV","All rows after filtering, with calculated columns.",()=>{
    const quote = value => {
      const text = String(value ?? "");
      const prefix = typeof value === "string" && /^[\s]*[=+@-]/.test(text) ? "'" : "";
      return '"' + prefix + text.replaceAll('"','""') + '"';
    };
    download(fileName(doc,"csv"),[table.columns,...table.rows].map(r=>r.map(quote).join(",")).join("\r\n"),"text/csv");
  });
}

const actions = [
  ["New canvas","new","files"],["Canvases and files","files","files"],["Import CSV, TSV or JSON","data","table"],["Insert image file","image-file","image"],
  ["Sketch a layout","draw","board","R"],["Open examples","gallery","gallery"],["Find a block","layers","layers"],
  ["Page design","theme","control"],["Toggle dark interface","dark","dark"],["Focus mode","focus","focus","F"],
  ["Present","present","present","Ctrl+Enter"],["Notes","note","note","C"],["Review history","history","history"],
  ["Save snapshot","snapshot","save","Ctrl+S"],["Export","export","export"],["WebMCP tools","agent","agent"],
  ["Keyboard shortcuts","help","help","?"],["Duplicate selection","duplicate","copy","Ctrl+D"],["Group selection","group","group","Ctrl+G"],
  ["Ungroup selection","ungroup","group","Ctrl+Shift+G"],["Properties","inspect","inspect","P"],
  ["Arrange selection","arrange","alignLeft"],
];

export function palette(ui, insert) {
  const input = el("input",{class:"field",placeholder:insert?"Find a block…":"Search commands and blocks…","aria-label":"Search commands",autocomplete:"off"});
  const matches = el("div",{class:"command-list"});
  const d = modal(insert ? "Insert a block" : "Commands",input,matches);
  d.classList.add("palette");
  const order = ["text","heading","control","stat","table","chart","group","diagram","timeline","image","callout","quote","list","button","code","divider","spacer","embed"];
  const entries = [
    ...order.map(k=>[k==="stat"?"Metric · KPI":k==="group"?"Section · group":k[0].toUpperCase()+k.slice(1),()=>ui.insert(k),k,"",BLOCK_TYPES[k].summary]),
    ["Spatial board",()=>ui.insert("group",{props:{layout:"board",title:"Storyboard"}}),"board"],
    ...actions.filter(a=>!insert || ["image-file","data","draw"].includes(a[1])),
    ...(!insert?[["Connections","connections","connect"]]:[]),
    ...(!insert && handoffAvailable?[[openLabel,"handoff","expand"]]:[]),
    ...(!insert && ui.toolsButtons.install?[["Install Canvas","install","install"],["Manage Canvas apps","manage","gallery"]]:[]),
  ];
  let index = 0;
  let visible = [];
  function focus(i) {
    index = i;
    visible.forEach((b,j)=>b.classList.toggle("current",j===i));
    visible[i]?.scrollIntoView({block:"nearest"});
  }
  input.oninput = () => {
    const term = input.value.toLowerCase().trim();
    visible = entries.filter(([label,,key])=>(label+" "+key).toLowerCase().includes(term)).map(([label,run,key,shortcut,detail])=>{
      const b = button(key,label,()=>{
        d.close();
        if (typeof run === "function") return run();
        return ui.command(run);
      },label);
      if (detail) b.title = detail;
      if (shortcut) b.append(el("kbd",{text:shortcut}));
      return b;
    });
    matches.replaceChildren(...visible);
    if (!visible.length) matches.append(hint("No matching command. Try “chart” or “table”."));
    focus(0);
  };
  input.onkeydown = e=>{
    if (e.key==="Enter") { e.preventDefault(); visible[index]?.click(); }
    else if (e.key==="ArrowDown" || e.key==="ArrowUp") {
      e.preventDefault();
      focus((index+(e.key==="ArrowDown"?1:-1)+visible.length)%visible.length);
    }
  };
  input.oninput();
  input.focus();
}

export function help() {
  const d = modal("Working in Canvas",hint("Click a block to select it. Double-click to edit text or a table cell. Use the dotted grip to move a selection and the lower corner to resize it."));
  const keys = [
    ["Insert a block","/"],["All commands","Ctrl K"],["Move selection","↑ ↓"],["Extend selection","Shift + click"],["Edit selection","Enter"],
    ["Finish editing","Ctrl Enter"],["Bold or italic","Ctrl B / I"],["Copy and paste blocks","Ctrl C / V"],["Move earlier or later","Alt ↑ / ↓"],
    ["Undo or redo","Ctrl Z / Y"],["Cancel or exit","Esc"], ...actions.filter(a=>a[3]).map(a=>[a[0],a[3]]),
  ];
  const list = el("div",{class:"hotkeys"});
  for (const [label,key] of keys) list.append(row(el("span",{text:label}),el("kbd",{text:key})));
  d.append(list,hint("Use ⌘ in place of Ctrl on Mac. On a board, select empty space to place a note or insert a block at that location."));
}
