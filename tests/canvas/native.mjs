// Use the browser's real stdio bridge, with no scripting inside WebView2.
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import assert from "node:assert/strict";
import { GALLERY } from "../../site/canvas/js/gallery.js";

const {exe,port,uiPort,directory} = JSON.parse((await readFile(new URL("output/native.json",import.meta.url),"utf8")).replace(/^\uFEFF/,""));
const transport = new StdioClientTransport({command:exe,args:["--mcp-stdio-bridge","127.0.0.1:"+port]});
const client = new Client({name:"canvas-integration",version:"1.0.0"});
async function invoke(name,args={}) {
  const result = await client.callTool({name,arguments:args});
  if (result.isError) throw Error(JSON.stringify(result.content).slice(0,500));
  const raw = result.structuredContent ?? result.content[0]?.text;
  if (typeof raw !== "string") return raw;
  try {return JSON.parse(raw);} catch {return raw;}
}

async function smoke() {
  const {tools} = await client.listTools();
  const names = tools.map(t=>t.name).filter(k=>k.startsWith("canvas_"));
  console.log("WebView2 page tools",names);
  for (const name of ["context","edit","scroll","select","withdraw"]) assert.ok(names.includes("canvas_"+name));
  const c = await invoke("canvas_context");
  assert.ok(c.ok && c.revision);
  assert.equal(c.mode,"home");
  assert.equal((await invoke("canvas_files")).open,null);
  const example = GALLERY.find(g=>g.id==="ferry");
  const operations = [{action:"title",value:"Test · ferry"},{action:"theme",value:example.theme},...example.blocks.map(b=>({...b,action:"add"}))];
  const edit = {revision:c.revision,operations,summary:"Construct the complete ferry model"};
  const dry = await invoke("canvas_edit",{...edit, mode:"validate"});
  assert.deepEqual(dry.errors,{});
  assert.deepEqual((await invoke("canvas_files")).canvases,[]);
  const built = await invoke("canvas_edit",{...edit,mode:"apply"});
  assert.equal(built.changed,true);
  const profit = async () => (await invoke("canvas_inspect",{ids:["profit"],include:["geometry","model"]})).items[0];
  const before = await profit();
  assert.equal(before.value,122110);
  assert.ok(before.bounds.w>0 && before.bounds.h>0);
  const changed = await invoke("canvas_edit",{revision:built.revision,mode:"apply",operations:[{action:"update",id:"fare",props:{value:11}}]});
  assert.equal(changed.changed,true);
  const after = await profit();
  assert.equal(after.value,214000);
  const stale = await invoke("canvas_edit",{revision:built.revision,mode:"apply",operations:[{action:"update",id:"fare",props:{value:12}}]});
  assert.equal(stale.code,"stale");
  const proposed = await invoke("canvas_edit",{revision:changed.revision,mode:"propose",operations:[{action:"update",id:"headline",props:{text:"Two shores, one timetable"}}]});
  assert.ok(proposed.proposal);
  const snapshot = await invoke("canvas_snapshot",{revision:changed.revision,action:"save",name:"One extra euro"});
  assert.ok(snapshot.id);
  const other = await invoke("canvas_create",{title:"Separate test document"});
  assert.ok(other.ok && other.id!==c.id);
  assert.equal((await invoke("canvas_open",{id:c.id})).id,c.id);
  const again = await invoke("canvas_context");
  assert.equal(again.pending[0].id,proposed.proposal);
  assert.equal((await profit()).value,after.value);
  const file = await invoke("canvas_export",{format:"json"});
  assert.equal(file.canvas.blocks.length,example.blocks.length);
  console.log({before,after,stale:stale.code,blocks:file.canvas.blocks.length,pending:again.pending,snapshot:snapshot.name});
}

// Rebuild each example from an empty page using only public operations.
async function examples() {
  for (const example of GALLERY) {
    const fresh = await invoke("canvas_create",{title:example.title});
    const operations = [{action:"theme",value:example.theme},...example.blocks.map(b=>({...b,action:"add"})),
      ...(example.threads || []).map(({text,quote,target})=>({action:"comment",text,quote,target}))];
    const plan = {revision:fresh.revision,operations,summary:"Rebuild "+example.title};
    const validate = await invoke("canvas_edit",{...plan,mode:"validate"});
    assert.deepEqual(validate.errors,{},validate.error);
    const saved = await invoke("canvas_edit",{...plan,mode:"apply"});
    assert.equal(saved.changed,true,saved.error);
    const {ok,...json} = await invoke("canvas_export",{format:"json"});
    assert.equal(ok,true);
    assert.equal(json.canvas.blocks.length,example.blocks.length);
    assert.equal(json.canvas.threads.length,example.threads?.length || 0);
    await writeFile(join(directory,example.id+".json"),JSON.stringify(json,null,2)+"\n");
    console.log(example.title,saved.seq,json.canvas.blocks.length,"blocks",json.canvas.threads.length,"notes");
  }
}

try {
  await client.connect(transport);
  const info = await invoke("browser_get_page_info",{waitForReady:true,waitForTool:"canvas_context",timeoutMs:10000});
  if (!JSON.stringify(info).includes("http://127.0.0.1:4178/canvas/")) throw Error("Wrong active tab: expected isolated local Canvas.");
  const [name,args] = process.argv.slice(2);
  if (name === "smoke") await smoke();
  else if (name === "examples") await examples();
  else if (["journey","continue","complete"].includes(name)) {
    const {journey,complete} = await import("./native-journey.mjs");
    if (name === "journey") await journey(invoke,uiPort,directory);
    else await complete(invoke,directory,name === "continue");
  }
  else if (name === "list") console.log(JSON.stringify((await client.listTools()).tools.filter(t=>t.name.startsWith("canvas_"))));
  else if (/^canvas_\w+$/.test(name)) {
    const input = args === "-" ? await new Promise(resolve => {
      let text = "";
      process.stdin.setEncoding("utf8").on("data",chunk=>text+=chunk).on("end",()=>resolve(text));
    }) : args;
    console.log(JSON.stringify(await invoke(name,JSON.parse(input||"{}"))));
  } else throw Error("Use smoke, examples, journey, continue, complete, list or a registered canvas tool and JSON arguments.");
} finally {
  await client.close();
}
