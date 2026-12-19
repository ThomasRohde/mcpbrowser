import {test,expect} from "@playwright/test";
import {install,open,call,edit,read,block,text,click} from "./contract.mjs";

const tasks={action:"add",type:"table",id:"tasks",props:{
  caption:"Recent outcomes",live:{source:"tasks",badge:"status",search:true,run:{action:"activate"}},
  computed:[{name:"IsFailed",formula:"IF(status == 'Failed', 1, 0)"}],
}};
const warning={action:"add",type:"callout",id:"fail_warn",props:{
  title:"Some missions failed",text:"**{{SUM(tasks.IsFailed)}}** task(s) ended in failure",
  when:"=SUM(tasks.IsFailed)>0",
}};

test.beforeEach(async({page,context})=>{await install(context);await open(page);});

test("validation warns on plain fields and connected interpolation without changing Markdown",async({page})=>{
  const ops=[tasks,warning,text("summary","**{{COUNT(tasks)}}** tasks"),
    {action:"add",id:"kpi",type:"stat",props:{value:"**{{COUNT(tasks)}}**",label:"*Count*",delta:"`delta`"}},
    text("rich","**Heading** with `code`"),{action:"add",id:"total",type:"stat",props:{value:"=COUNT(tasks)"}}];
  const check=await edit(page,ops,"validate");
  expect(check).toMatchObject({valid:true,formulaErrorCount:0});
  expect(check.warnings.map(w=>w.id+"."+w.field).sort()).toEqual(["fail_warn.text","kpi.delta","kpi.label","kpi.value","summary.text"]);
  expect(check.rendered.fail_warn.connectedText).toContain("**0** task(s)");
  expect(check.rendered.rich.text).toBe("Heading with code");
  expect(check.rendered.total.text).toBe("—");
  expect((await call(page,"guide")).markdown).toContain("plain text");
  await edit(page,ops);
  await expect(block(page,"rich").locator("strong")).toHaveText("Heading");
  await expect(block(page,"kpi")).toContainText("**{{COUNT(tasks)}}**");
});

test("rendered dry run matches formatted and interpolated DOM, including observed dependents",async({page})=>{
  const ops=[{action:"add",id:"n",type:"stat",props:{value:"=3/4",format:"percent",label:"Done"}},
    text("summary","**{{n*100}}** done"),{action:"add",type:"callout",id:"note",props:{text:"*{{n}}*"}}];
  const revision=(await read(page)).revision;
  const check=await edit(page,ops,"validate");
  expect(check.rendered).toMatchObject({n:{text:"75%\nDone"},summary:{text:"75 done"},note:{text:"0.75"}});
  expect(check.warnings).toEqual([]);
  expect((await read(page)).revision).toBe(revision);
  await edit(page,ops);
  for(const id of ["n","summary","note"]) expect(await block(page,id).innerText()).toBe(check.rendered[id].text);
  const next=await call(page,"edit",{mode:"validate",revision:(await read(page)).revision,observe:["summary"],
    operations:[{action:"update",id:"n",props:{value:"=1/2"}}]});
  expect(next.rendered.summary.text).toBe("50 done");
  await expect(block(page,"summary")).toHaveText("75 done");
});

test("warnings and rendered previews are bounded with priority for observed ids",async({page})=>{
  const ops=Array.from({length:53},(_,i)=>({action:"add",type:"stat",id:"figure"+i,props:{value:"**"+i+"**"}}));
  const check=await call(page,"edit",{mode:"validate",operations:ops,observe:["figure52"],revision:(await read(page)).revision});
  expect(check).toMatchObject({valid:true,renderedTruncated:true,warningsTruncated:true,warningCount:53});
  expect(check.warnings).toHaveLength(50);
  expect(Object.keys(check.rendered)).toHaveLength(50);
  expect(check.rendered.figure52.text).toBe("**52**");
});

test("literal query matches punctuation, embedded quotes and whitespace inside authored values",async({page})=>{
  await edit(page,[text("copy","**bold** and two  spaces"),{action:"add",type:"stat",id:"calc",props:{value:'="**yes**"'}},
    {action:"add",type:"table",id:"source",props:{columns:["A"],rows:[["**"]]}},
    {action:"comment",target:"copy",text:"note only"}]);
  const find=async query=>(await call(page,"inspect",{query,literal:true})).items.map(i=>i.id);
  expect((await call(page,"inspect",{query:"**"})).total).toBe(3);
  expect(await find("**")).toEqual(["copy","calc","source"]);
  expect(await find('="**yes**"')).toEqual(["calc"]);
  expect(await find("two spaces")).toEqual([]);
  expect(await find("note only")).toEqual([]);
  expect(await find("text")).toEqual([]);
  expect(await find("YES")).toEqual([]);
  expect((await call(page,"inspect",{literal:true,query:""})).ok).toBe(false);
  expect((await call(page,"inspect",{query:"note only"})).total).toBe(1);
});

test("capture returns a nonblank PNG in edit and Present and can target one block",async({page})=>{
  await edit(page,[{...text("copy","**Capture** this"),style:{background:"#ce2345",color:"#ffffff",padding:"lg"}}]);
  expect((await read(page)).capabilities.canvas_capture).toBeTruthy();
  expect((await call(page,"guide")).navigation).toContain("canvas_capture");
  for(const args of [{id:"copy"},{}]) {
    const shot=await call(page,"capture",args);
    expect(shot,shot.error).toMatchObject({ok:true});
    const png=shot.content.find(b=>b.type==="image");
    expect(png.mimeType).toBe("image/png");
    expect(png.data.startsWith("iVBORw0KGgo")).toBe(true);
    const pixels=await page.evaluate(async data=>{
      const img=new Image();
      img.src="data:image/png;base64,"+data;
      await img.decode();
      const c=document.createElement("canvas");
      c.width=img.width;c.height=img.height;
      const ctx=c.getContext("2d");ctx.drawImage(img,0,0);
      const rgba=ctx.getImageData(0,0,c.width,c.height).data;
      let red=0;
      for(let i=0;i<rgba.length;i+=4) if(rgba[i]===206 && rgba[i+1]===35 && rgba[i+2]===69) red++;
      return {red,width:c.width,height:c.height};
    },png.data);
    expect(pixels.red).toBeGreaterThan(1000);
    const rect=await (args.id?block(page,args.id):page.locator("#stage")).boundingBox();
    expect(Math.abs(pixels.width-rect.width)).toBeLessThan(3);
    expect(Math.abs(pixels.height-rect.height)).toBeLessThan(3);
    if(args.id) await click(page,"Presentation (Ctrl+Enter)");
  }
  expect((await call(page,"capture",{id:"nope"})).ok).toBe(false);
});

test("task warning and list share the filter, search and limit, preserving raw row identity",async({page})=>{
  await page.evaluate(async ([table,alert])=>{
    const {Runtime}=await import("./js/runtime.js");
    const {liveOptions}=await import("./js/live-view.js");
    const {renderDoc}=await import("./js/render.js");
    const {fromExport}=await import("./js/model.js");
    document.querySelector("#sheet").hidden=false;
    document.querySelector("#welcome").hidden=true;
    const doc=fromExport({version:2,canvas:{title:"Example",blocks:[table,alert]}});
    const runtime=new Runtime(()=>renderDoc(document.querySelector("#page"),document.querySelector("#custom"),
      runtime.project(doc),liveOptions(runtime)));
    runtime.bind(doc);
    runtime.data={status:"connected",actions:true,tasks:["Running","Failed","Completed","Failed"].map((status,i)=>({
      id:String(i),title:["Current","First","Done","Last"][i],status,running:!i,
    }))};
    runtime.run=(e,id,what,{row})=>window.chosen=row.id;
    runtime.repaint();
  },[{...tasks,props:{...tasks.props,filter:"running == false",live:{...tasks.props.live,limit:2}}},warning]);
  const search=block(page,"tasks").getByRole("searchbox");
  await expect(block(page,"tasks").locator(".cv-item")).toHaveCount(2);
  await expect(block(page,"fail_warn")).toContainText("**1** task(s)");
  await search.pressSequentially("Done");
  await expect(search).toHaveValue("Done");
  await expect(block(page,"fail_warn")).toBeHidden();
  await search.fill("Last");
  await expect(block(page,"fail_warn")).toContainText("**1** task(s)");
  await block(page,"tasks").locator(".cv-item-body").click();
  expect(await page.evaluate(()=>window.chosen)).toBe("3");
  await search.fill("Failed");
  await expect(block(page,"fail_warn")).toContainText("**2** task(s)");
});
