// An isolated website and deterministic Direct API provider. The provider
// responds only to the fixture model. Never log prompts or accept credentials.
import { createServer } from "node:http";
import { readFile,writeFile } from "node:fs/promises";
import { join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
const directory=process.argv[2];
const books=await readFile(new URL("bookshop.html",import.meta.url));

// A scripted model response for the dedicated local profile. Tools and their
// results still go through Ternlet's actual agent loop, registrations and UI.
function canvasReply(data,turn) {
  const results=turn.filter(m=>m.role==="tool");
  const index=results.length;
  const say=content=>({role:"assistant",content});
  const call=(name,args)=>{
    if (!data.tools?.some(t=>t.function.name===name)) return say("The local demo needs "+name+" in the current tab.");
    return {role:"assistant",content:null,tool_calls:[{id:"studio-"+index,type:"function",
      function:{name,arguments:JSON.stringify(args)}}]};
  };
  const last=results.at(-1)?.content??"";
  if (index===0) return call("ternlet_describe",{topic:"canvas"});
  if (index===1 && last.includes("my-ternlet")) return call("canvas_guide",{topic:"connections"});
  if (index===2 && last.includes("favorites")) return call("canvas_create",{example:"my-ternlet"});
  if (index===3) return call("canvas_inspect",{ids:["heading","work"],include:["props"]});
  if (index===4 || index===5) {
    let response;
    try {response=JSON.parse(last);} catch {}
    if (response?.revision && (index===4 || response.valid===true)) {
      return call("canvas_edit",{
        mode:index===4?"validate":"propose",revision:response.revision,summary:"Personalize a Copenhagen studio start page",
        operations:[
          {action:"update",id:"heading",props:{eyebrow:"Studio   /   Copenhagen"}},
          {action:"update",id:"work",props:{caption:"Open at the studio",live:{
            source:"tabs",title:"title",detail:"domain",limit:6,search:true,empty:"Open a project tab to continue here.",
            run:{action:"activate"},extra:{action:"pin"}}}},
        ],
      });
    }
  }
  if (index===6 && last.includes("proposal"))
    return say("I proposed a Copenhagen start page with searchable tabs and pinning. Preview and accept it, then choose Review access. Use Install to make it your New tab.");
  return say("Local demo paused after step "+index+". Check the last tool result.");
}
const server=createServer(async(req,res)=>{
  const reply=(status,mime,data="")=>{res.writeHead(status,{"Content-Type":mime,"Cache-Control":"no-store"});res.end(data);};
  if(req.headers.authorization || req.headers.host!=="127.0.0.1:"+server.address().port) return reply(403,"text/plain");
  if(req.method==="GET" && req.url.startsWith("/books")) return reply(200,"text/html;charset=utf-8",books);
  if(req.method==="GET" && req.url==="/visit") return reply(200,"text/html",'<title>Visit Harbor Books</title><h1>Visit the shop</h1><a href="/books">Back to the catalog</a>');
  if(req.method==="POST" && req.url==="/v1/chat/completions") {
    let source="";
    try {
      for await (const chunk of req) {
        source+=chunk;
        if(source.length>2e6) return reply(413,"text/plain");
      }
      const data=JSON.parse(source);
      if (data.model!=="fixture") return reply(403,"text/plain");
      const turn=data.messages.slice(data.messages.findLastIndex(m=>m.role==="user"));
      if (turn[0]?.content?.includes("my-ternlet") && data.tools?.some(t=>t.function.name==="canvas_context"))
        return reply(200,"application/json",JSON.stringify({choices:[{message:canvasReply(data,turn)}]}));
      const calls=turn.filter(m=>m.role==="tool").length;
      const message={role:"assistant",content:null};
      if (!calls) {
        message.tool_calls=[{id:"lookup",type:"function",function:{name:"browser_get_page_info",arguments:"{}"}}];
      } else {
        await wait(14000);
        message.content="I checked the active tab and its available tools. You can continue in Canvas.";
      }
      return reply(200,"application/json",JSON.stringify({choices:[{message}]}));
    } catch {return reply(400,"text/plain");}
  }
  return reply(404,"text/plain");
});
// Reuse a preview profile's port so its loopback bookmarks and permissions
// survive restart. A unique ready file distinguishes each server instance.
const port=Number(process.argv[3]??0);
const ready=process.argv[4]??"fixture.port";
if (!/^[\w-]+\.port$/.test(ready) || (port!==0 && (!Number.isInteger(port) || port<1024 || port>65535))) {
  throw Error("Invalid preview endpoint");
}
server.listen(port,"127.0.0.1",async()=>writeFile(join(directory,ready),String(server.address().port)));
