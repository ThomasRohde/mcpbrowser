// The front page is independent of the user's saved documents. Its miniature
// uses the real example and formula engine, but never edits the gallery source.
import { $, el, button, icon, modal } from "./ui.js";
import { fromExport } from "./model.js";
import { calculate } from "./calc.js";
import { gallery, pickFile } from "./library.js";
import { GALLERY } from "./gallery.js";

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
        el("p",{text:"Turn notes, sketches and data into interactive pages. Build by hand or ask an AI agent to make changes you can review."}),
        el("div",{class:"home-actions"},
          button("plus","New canvas","new","New canvas","primary"),
          button("import","Import canvas JSON",()=>pickFile(ui,"canvas"),"Import JSON"))),
      liveExample(ui,featured)),
    examples,
    el("footer",{class:"home-browser"},
      el("img",{src:"mark.svg",alt:"",width:48,height:48}),
      el("div",{},el("h2",{text:"Ternlet for Windows"}),
        el("p",{text:"Browse with your own AI agent and work together on the same page using WebMCP."})),
      el("a",{href:"https://github.com/ThomasRohde/ternlet/releases/latest",target:"_blank",rel:"noopener noreferrer"},
        "Windows downloads",icon("expand",16))));
}
