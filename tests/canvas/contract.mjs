import { expect } from "@playwright/test";

// A contract fixture for reproducible CI. It checks the public descriptors
// and real page state but is not evidence that a specific host supports them.
async function install(context) {
  await context.addInitScript(() => {
    const tools = new Map();
    Object.defineProperty(document,"modelContext",{value:{
      registerTool(t,{signal}) {
        tools.set(t.name,t);
        signal.addEventListener("abort",()=>tools.delete(t.name));
      },
    }});
    window.testTools = tools;
  });
}
const call = (page, name, args = {}) => page.evaluate(([key,params])=>window.testTools.get("canvas_"+key).execute(params),[name,args]);
const read = page => call(page,"context");
const edit = async (page,operations,mode = "apply",revision,summary) => call(page,"edit", {revision:revision || (await read(page)).revision,mode,operations,summary});
const block = (page,id) => page.locator('[data-id="'+id+'"]');
const click = (page,name) => page.getByRole("button",{name,exact:true}).click();
const text = (id,copy) => ({action:"add",type:"text",id,props:{text:copy}});
const change = (id,text) => ({action:"update",id,props:{text}});
async function open(page) {
  await page.goto("./");
  await click(page,"New canvas");
  await expect(page.locator("#save")).toHaveText("Saved locally");
}

export { install, call, read, edit, block, click, text, change, open };
