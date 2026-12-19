import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { chromium, expect } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
const run=JSON.parse((await readFile(new URL("output/living.json",import.meta.url),"utf8")).replace(/^\uFEFF/,""));
const client=new Client({name:"living-canvas-integration",version:"1"});
const transport=new StdioClientTransport({command:run.exe,args:["--mcp-stdio-bridge","127.0.0.1:"+run.port]});
async function invoke(name,args={}) {
  const result=await client.callTool({name,arguments:args});
  if (result.isError) throw Error(JSON.stringify(result.content).slice(0,500));
  const raw=result.structuredContent??result.content[0]?.text;
  if (typeof raw!=="string") return raw;
  try {return JSON.parse(raw);} catch {return raw;}
}

const origin="https://canvas.ternlet.invalid/";
const host=await chromium.connectOverCDP("http://127.0.0.1:"+run.uiPort,{timeout:10000});
const pages=()=>host.contexts().flatMap(c=>c.pages());
const shot=(p,name)=>p.screenshot({path:join(run.directory,name+".png"),animations:"disabled",timeout:6000});
async function smoke() {
  const info=await invoke("browser_get_page_info",{waitForReady:true,waitForTool:"canvas_context",timeoutMs:10000});
  const p=pages().find(p=>p.url().startsWith(origin));
  if(!p) throw Error("Missing built-in view: "+JSON.stringify(info).slice(0,500));
  await shot(p,"home");
  await expect(p.locator("#home")).toBeVisible();
  expect((await invoke("canvas_context")).mode).toBe("home");
  expect((await invoke("ternlet_describe")).canvas.surfaces).toContain("sidebar");
  const prefs=await invoke("ternlet_describe",{topic:"settings",preview:{themePreset:"sage"}});
  expect(prefs.preview.themePreset).toBe("sage");
  expect(prefs.current.themePreset).toBe("nordic");
  expect((await invoke("ternlet_describe",{topic:"workspace",limit:1})).nextOffset).toBe(1);
  await expect(invoke("browser_inspect_dom")).rejects.toThrow(/CDP/);
  console.log("Bundled editor, MCP discovery, read-only preference preview and CDP denial passed");
}
try {
  await client.connect(transport);
  const phase=process.argv[2]||"smoke";
  if(phase==="smoke") await smoke();
  else throw Error("Unknown journey "+phase);
} finally {
  await client.close();
  await host.close();
}
