// Rasterize an isolated rendering, never the WebView or the live DOM.
// Even the layout of a connected page can disclose private information.
import { el, renderDoc } from "./render.js";
import { packagedStyles } from "./export.js";

async function rasterize(root,x,y,w,h,layoutWidth,layoutHeight,background) {
  const scale=Math.min(1,2048/w,2048/h,Math.sqrt(2400000/(w*h)));
  const width=Math.ceil(w*scale),height=Math.ceil(h*scale);
  const surface=el("canvas",{width,height});
  const ctx=surface.getContext("2d");
  ctx.fillStyle=background;
  ctx.fillRect(0,0,width,height);
  const xml=new XMLSerializer().serializeToString(root);
  // A self-contained data image keeps the drawing surface origin-clean.
  const svg=`<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="${x} ${y} ${w} ${h}" preserveAspectRatio="none">
    <foreignObject width="${layoutWidth}" height="${layoutHeight}">${xml}</foreignObject></svg>`;
  const image=new Image();
  image.src="data:image/svg+xml;charset=utf-8,"+encodeURIComponent(svg);
  await image.decode();
  ctx.drawImage(image,0,0);
  const data=surface.toDataURL("image/png").split(",")[1];
  if (!data || data.length>4000000) throw Error("Capture too large. Request a smaller block by id.");
  return {width,height,data};
}

export async function capture(ui,id,signal) {
  const {s,stage,mode}=ui;
  const {doc,revision}=s;
  if (!doc.blocks.length) throw Error("Open a non-empty canvas first.");
  if (id!==undefined && !doc.blocks.some(b=>b.id===id)) throw Error("Unknown element. Read canvas_inspect for ids.");
  if (ui.preview) throw Error("Finish reviewing the preview before capturing saved content.");
  const connected=ui.runtime.active;
  const present=mode==="present";
  const zoom=present?1:ui.zoom;
  const area=stage.getBoundingClientRect();
  const paper=ui.page.getBoundingClientRect();
  const style=getComputedStyle(stage);
  const width=connected?Math.min(doc.theme.maxWidth, (area.width-parseFloat(style.paddingLeft)-parseFloat(style.paddingRight))/zoom):paper.width/zoom;
  if (width<=0 || !area.height) throw Error("Bring the Canvas tab into view first.");
  const {css}=await packagedStyles();
  signal?.throwIfAborted();
  const host=el("div",{inert:true,style:"position:fixed;left:0;top:0;visibility:hidden;pointer-events:none"});
  const page=el("article",{id:"page"});
  const custom=el("style");
  const rules=el("style");
  const root=el("div",{style:"width:"+width+"px"},rules,custom,page);
  host.attachShadow({mode:"closed"}).append(root);
  // Match page padding at the original viewport size, including a narrow crop.
  const scaledCss=css.replace(/(\d+)vw/g,(_,n)=>innerWidth*n/100+"px");
  rules.textContent=scaledCss.replace(/@font-face\s*\{[^}]*\}/g,"");
  document.body.append(host);
  try {
    const {nodes}=renderDoc(page,custom,doc,{editable:mode==="edit",previewConnections:true,plainInterpolation:connected});
    page.style.minHeight=(present?innerHeight:Math.min(innerHeight*.65,680))+"px";
    if (present) {
      Object.assign(page.style,{display:"grid",alignContent:"center",gridTemplateColumns:"minmax(0,1fr)"});
      if (!document.querySelector("#present[data-gutter]")) page.style.paddingTop="max(var(--edge),52px)";
      const frames=doc.blocks.filter(b=>!b.parent && b.props.frame);
      if (frames.length) for(const n of page.firstElementChild.children) n.hidden=n.dataset.id!==frames[ui.frame]?.id;
    }
    await Promise.all([...page.querySelectorAll("img")].map(img=>img.decode().catch(()=>{})));
    await document.fonts.ready;
    // Allow charts and diagrams to lay out at the measured paper width.
    await new Promise(resolve=>{
      requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()));
      setTimeout(resolve,300);
    });
    signal?.throwIfAborted();
    for (const n of page.querySelectorAll("input")) {
      n.setAttribute("value",n.value);
      n.toggleAttribute("checked",n.checked);
    }
    for (const n of page.querySelectorAll("option")) n.toggleAttribute("selected",n.selected);
    const origin=page.getBoundingClientRect();
    const target=id?nodes.get(id).getBoundingClientRect():area;
    if (!target.width || !target.height) throw Error("Block hidden in this view. Try the editor or another frame.");
    const x=id?target.left-origin.left:connected?(width-area.width/zoom)/2:(area.left-paper.left)/zoom;
    const y=id?target.top-origin.top:connected?0:(area.top-paper.top)/zoom;
    // Embed fonts only in the serialized image. The editor already has them.
    const copy=root.cloneNode(true);
    copy.querySelector("style").textContent=scaledCss;
    const {data,width:w,height:h}=await rasterize(copy,x,y,target.width/(id?1:zoom),target.height/(id?1:zoom),
      root.offsetWidth,root.offsetHeight,
      getComputedStyle(page).backgroundColor);
    const metadata={revision,mode,id,width:w,height:h,disconnected:connected};
    return {content:[{type:"text",text:JSON.stringify(metadata)},{type:"image",mimeType:"image/png",data}]};
  } finally {host.remove();}
}
