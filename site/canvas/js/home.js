// The front page is independent of the user's saved documents. Its miniature
// uses the real example and formula engine, but never edits the gallery source.
import { $, el, button, icon, modal, row, hint } from "./ui.js";
import { fromExport } from "./model.js";
import { calculate } from "./calc.js";
import { gallery, pickFile } from "./library.js";
import { GALLERY } from "./gallery.js";
import { APPS } from "./examples/apps.js";
import { native, handoffAvailable } from "./runtime.js";
import { openButton } from "./handoff.js";

function introduction(ui) {
  const part = (title, text) => el("section", {}, el("h3",{text:title}),el("p",{text}));
  const d = modal("How Canvas works",
    part("Start with a page", "Write, sketch a layout or import a table. Link a slider to a formula and a chart to let readers try their own scenarios."),
    part("Work with an agent", ui.host
      ? "Ask your agent to try “Build a travel budget with a slider for the number of nights.” You can review proposed edits, leave notes and undo changes in History."
      : "Open Canvas in Ternlet or another WebMCP browser to let an agent work on your page. You can also use every editing tool yourself."),
    part("Present and share", "Use Present for a full-page view. Press Escape to return to the editor. Export interactive HTML to share a working page or JSON for an editable copy."),
    part("Find your work", "Canvas saves documents in this browser on this device. Choose Your canvases to open one. Keep an exported copy before clearing browser data."));
  d.classList.add("home-guide");
}

function liveExample(ui, example) {
  const doc = fromExport(example);
  const props = id => doc.blocks.find(b=>b.id === id).props;
  const {src,alt} = props("cover");
  const fare = props("fare");
  const {min,max,step,value} = fare;
  const slider = el("input",{id:"demo-fare",type:"range",min,max,step,value});
  const price = el("span", {class:"fare-price"});
  const riders = el("strong", {id:"demo-riders"});
  const profit = el("strong", {id:"demo-profit"});
  const number = new Intl.NumberFormat("en-US");
  const euros = new Intl.NumberFormat("en-US",{style:"currency",currency:"EUR",maximumFractionDigits:0});
  function update() {
    fare.value = slider.valueAsNumber;
    const { values } = calculate(doc);
    price.textContent = euros.format(fare.value);
    slider.setAttribute("aria-valuetext",price.textContent);
    riders.textContent = number.format(values.riders);
    profit.textContent = euros.format(values.profit);
    profit.classList.toggle("loss",values.profit < 0);
  }
  slider.oninput = update;
  update();
  const open = button(null, "Open full model", async()=>{
    await ui.s.create(null,doc);
    await ui.command("present");
  }, "Open full model");
  open.append(icon("expand",16));

  return el("section",{class:"home-demo","aria-label":"Interactive ferry example"},
    el("img",{class:"demo-cover",src,alt}),
    el("div",{class:"demo-body"},
      el("div",{class:"demo-head"},el("h2",{text:example.title}),open),
      el("div",{class:"demo-results"},
        el("div",{class:"demo-control"},
          el("label",{for:slider.id},fare.label,price),slider),
        el("output",{for:slider.id},
          el("span",{},"Passengers",riders),el("span",{},"Annual profit",profit)))));
}

export function home(ui) {
  const featured = GALLERY.find(g=>g.id === "ferry");
  const others = GALLERY.filter(g=>g!==featured);
  const examples = el("section",{class:"home-examples","aria-labelledby":"home-more"},
    el("div",{class:"home-section-title"},
      el("h2",{id:"home-more",text:"Explore more examples"}),
      el("p",{text:"Each opens as your own editable copy."})),
    gallery(ui,()=>ui.command("present"),others));
  $("#home").replaceChildren(
    el("header",{class:"home-bar"},
      el("div",{class:"home-brand"},el("img",{src:"mark.svg",alt:"",width:42,height:42}),el("strong",{text:"Ternlet"})," Canvas"),
      button("help","How it works",()=>introduction(ui),"How it works","home-about"),
      button("files","Your canvases","files","Your canvases","home-files")),
    el("div",{class:"home-hero"},
      el("div",{class:"home-copy"},
        el("h1",{},"A canvas for you ",el("span",{text:"and your agent."})),
        el("p",{text:"Sketch a page, explore a dataset or build a tool. Work by hand or review edits from your agent."}),
        el("div",{class:"home-actions"},
          button("plus","New canvas","new","New canvas","primary"),
          button("import","Import canvas JSON",()=>pickFile(ui,"canvas"),"Import JSON"))),
      liveExample(ui,featured)),
    ...[(native || handoffAvailable) && browserApps(ui),examples,!native && !handoffAvailable && browserApps(ui)].filter(Boolean),
    el("footer",{class:"home-browser"},
      el("img",{src:"mark.svg",alt:"",width:48,height:48}),
      el("div",{},el("h2",{text:"Ternlet for Windows"}),
        el("p",{text:"With Ternlet v1.17.0 or later, open a web canvas in the built-in editor and connect it to your browser data."})),
      ...(!native ? [el("a",{href:"../parallel-agents/"},"Parallel Agents")] : []),
      el("a",{href:"https://github.com/ThomasRohde/ternlet/releases/latest",target:"_blank",rel:"noopener noreferrer"},
        "Windows downloads",icon("expand",16))));
}

const tileKey=id=>"canvas-hide-template:"+id;
function browserApps(ui) {
  const tiles=el("div",{class:"app-collection"});
  function refresh() {
    const visible=APPS.filter(app=>localStorage.getItem(tileKey(app.id))!=="yes");
    tiles.replaceChildren(...visible.map(app=>{
      const card=button(null,app.title,()=>ui.s.create(null,app),"","app-example");
      card.append(el("span",{class:"app-symbol",style:"color:"+app.theme.accent+";background:"+app.theme.background},icon(app.icon,23)),
        el("span",{},el("strong",{text:app.title}),el("small",{text:app.description})));
      return card;
    }));
    tiles.hidden=!visible.length;
  }
  function customize() {
    const d=modal("Customize Home",hint("Choose which templates appear on this Home page. Hiding a template keeps your saved canvases and installed apps."));
    const choices=APPS.map(app=>{
      const input=el("input",{type:"checkbox",checked:localStorage.getItem(tileKey(app.id))!=="yes"});
      d.append(el("label",{class:"template-choice"},input,icon(app.icon),app.title));
      return {id:app.id,input};
    });
    d.append(row(button(null,"Cancel",()=>d.close(),"Cancel"),button("check","Save changes",()=>{
      for (const {id,input} of choices) {
        if (input.checked===input.defaultChecked) continue;
        if (input.checked) localStorage.removeItem(tileKey(id));
        else localStorage.setItem(tileKey(id),"yes");
      }
      refresh();
      d.close();
    },"Save changes","primary")));
  }
  refresh();
  return el("section",{class:"home-apps","aria-labelledby":"app-collection"},
    el("div",{class:"home-section-title"},
      el("div",{},el("h2",{id:"app-collection",text:"Make Ternlet yours"}),
        el("p",{text:"Each template opens as a new saved canvas."})),
      row(button("control","Customize Home",customize,"Customize Home"),
        native ? button("install","Manage apps","manage","Manage apps") :
          handoffAvailable && openButton(ui))),
    !native && !handoffAvailable && el("p",{class:"web-library-help",text:"Live connections require Ternlet’s built-in Canvas."}),
    handoffAvailable && el("p",{class:"web-library-help",text:"Preview these designs here or start in the built-in editor for live data. Find saved web documents in Your canvases."}),
    tiles);
}
