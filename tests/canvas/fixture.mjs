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
// The provider exercises both turns without inspecting a user's browser,
// seeing a remote credential or choosing the destination tab itself.
let offered;
function transferReply(data,turn,continuation) {
  const results=turn.filter(m=>m.role==="tool");
  const n=results.length;
  const say=content=>({role:"assistant",content});
  const stop=()=>say("The local transfer check stopped at step "+n+". Check the environment in the current tab.");
  const call=(name,args={})=>data.tools.some(t=>t.function.name===name)?
    {role:"assistant",content:null,tool_calls:[{id:"transfer-"+n,type:"function",
      function:{name,arguments:JSON.stringify(args)}}]}:stop();
  const expected=continuation?"built_in":"published";
  const correct=e=>e?.editor===expected && e.host==="ternlet" &&
    e.nativeConnections===continuation && e.handoffAvailable===!continuation;
  let last;
  if(n) try {last=JSON.parse(results.at(-1).content);} catch {return stop();}
  if(n===0) return call("browser_get_page_info",{waitForTool:"canvas_context",waitForReady:true});
  if(n===1 && correct(last.canvas)) return call("ternlet_describe",{topic:"canvas"});
  if(n===2 && correct(last.environment)) return call("canvas_guide",{topic:"connections"});
  if(n===3 && correct(last.environment)) return call("canvas_context");
  if(!continuation) {
    if(n===4 && correct(last.environment) && last.environment.recommendedAction==="open_in_ternlet_canvas") {
      offered={id:last.id,revision:last.revision};
      return call("canvas_request_handoff",{revision:last.revision});
    }
    if(n===5 && last.status==="awaiting_user")
      return say("This is the web editor. Choose Open in Ternlet Canvas to keep your work and review live access. Then choose Continue with agent in the new tab.");
  } else {
    if(n===4 && (!correct(last.environment) || !offered || last.id===offered.id ||
      last.revision===offered.revision || last.environment.permission!=="granted" || !last.revision)) return stop();
    if(n===4 || n===5 && last.valid===true) return call("canvas_edit",{
      mode:n===4?"validate":"propose",revision:last.revision,summary:"Label the connected workspace",
      operations:[{action:"update",id:"heading",props:{eyebrow:"Copenhagen   /   Live workspace"}}],
    });
    if(n===6 && last.proposal) return say("I proposed a new heading in the built-in copy. Review it here. Your web original is unchanged.");
  }
  return stop();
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
      const current=turn[0]?.content??"";
      const continuation=current.includes("Continue our Canvas work in this built-in tab");
      if ((continuation || current.includes("Build me a dashboard with tabs, favorites, agent activity and tools")) &&
          data.tools?.some(t=>t.function.name==="canvas_context"))
        return reply(200,"application/json",JSON.stringify({choices:[{message:transferReply(data,turn,continuation)}]}));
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
