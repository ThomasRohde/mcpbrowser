// Fault injection in the disposable test pages only. The controller checks,
// transport and storage are the production implementation throughout.
import {expect} from "@playwright/test";

const destination="https://canvas.ternlet.invalid/";
const marker=destination+"#open-from-web";
const label="Open in Ternlet Canvas";

async function injectFailures(p) {
  await p.evaluate(()=>{
    const channel=window.chrome.webview;
    const post=channel.postMessage.bind(channel);
    let used;
    window.replay=()=>new Promise(resolve=>{
      const requestId=crypto.randomUUID();
      const listen=event=>{
        if(event.data?.requestId!==requestId) return;
        channel.removeEventListener("message",listen);
        resolve(event.data.ok);
      };
      channel.addEventListener("message",listen);
      post({...used,requestId});
    });
    Object.defineProperty(channel,"postMessage",{value:msg=>{
      if(msg.op!=="canvas.handoff.send") return post(msg);
      const copy=structuredClone(msg);
      used=copy;
      const a=copy.args;
      const doc=JSON.parse(a.content);
      switch(window.fail) {
        case "version": a.version=999; break;
        case "format": a.content="{"; break;
        case "grants": a.permissions={actions:true}; break;
        case "foreign": a.doc="c_other"; break;
        case "live": doc.blocks.find(b=>b.props.live).props.rows=[["injected"]]; a.content=JSON.stringify(doc); break;
        case "invalid": doc.blocks.find(b=>b.props.live).props.live.run.action="unknown"; a.content=JSON.stringify(doc); break;
        case "extra": doc.blocks[0].unsupported=true; a.content=JSON.stringify(doc); break;
      }
      post(copy);
    }});
  });
}

async function stopBeforeReady(ctx,phase) {
  await ctx.addInitScript(({target,phase})=>{
    if (location.href!==target+"#receive" || localStorage.getItem("test-failure")) return;
    localStorage.setItem("test-failure","once");
    if (phase==="handoffStorage") {
      IDBFactory.prototype.open=()=>{throw new DOMException("Test storage denial","QuotaExceededError");};
    } else if (phase==="handoffLost") {
      // Allow the commit, withhold only the acknowledgement.
      const channel=window.chrome.webview;
      const post=channel.postMessage.bind(channel);
      Object.defineProperty(channel,"postMessage",{value:msg=>{
        if(msg.op==="canvas.handoff.accepted") { window.committed=true; return; }
        post(msg);
      }});
    } else {
      // No request from a stalled destination. Navigation must invalidate
      // its pending delivery before another controller can consume it.
      const channel=window.chrome.webview;
      const post=channel.postMessage.bind(channel);
      Object.defineProperty(channel,"postMessage",{value:msg=>{
        if(msg.op==="canvas.handoff.take") { window.waiting=true;return; }
        post(msg);
      }});
    }
  },{target:destination,phase});
}

export async function faults(phase,{p,open,source,invoke,workspace,pages,shot,click,context}) {
  const tabs=()=>pages().filter(t=>t.url().startsWith(destination));
  const arrival=async(before=[])=>{
    const find=()=>tabs().find(t=>!before.includes(t));
    await expect.poll(()=>!!find(),{timeout:10000}).toBe(true);
    return find();
  };
  const error=p.getByRole("dialog",{name:"Your web canvas is safe"});
  const original=await context();
  const intact=async()=>{
    expect((await workspace()).find(t=>t.active).id).toBe(source);
    expect(await context()).toMatchObject({id:original.id,revision:original.revision,openNotes:1});
  };
  if(phase==="handoffRejected") {
    await injectFailures(p);
    for(const mode of ["version","format","grants","foreign","live","invalid","extra"]) {
      await p.evaluate(mode=>window.fail=mode,mode);
      await open.click();
      await expect(error).toBeVisible({timeout:11000});
      if(!["invalid","extra"].includes(mode)) expect(tabs()).toHaveLength(0);
      expect(await p.evaluate(()=>window.replay())).toBe(false);
      await intact();
      if(mode==="version") await shot(p,"rejected");
      await error.getByRole("button",{name:"Close",exact:true}).click();
      console.log("Rejected",mode,"and replay. Source remains active.");
    }
    await p.evaluate(()=>window.fail=null);
  } else if(phase==="handoffSpoof") {
    await p.evaluate(url=>{
      window.gestures=0;
      window.chrome.webview.addEventListener("message",e=>{
        if(e.data?.requestId==="canvas.gesture" && e.data.ok) window.gestures++;
      });
      const frame=document.createElement("iframe");
      frame.id="nested";
      frame.srcdoc='<a target="_blank" rel="noopener" href="'+url+'">Request from child</a>';
      document.body.prepend(frame);
    },marker);
    await p.frameLocator("#nested").getByRole("link").click();
    await p.locator("#nested").evaluate(frame=>frame.remove());
    await p.waitForTimeout(350);
    expect(await p.evaluate(()=>window.gestures)).toBe(0);
    expect(tabs()).toHaveLength(0);
    const bad=await p.evaluate(async()=>{
      const runtime=await import("./js/runtime.js");
      try { await runtime.sendTransfer(crypto.randomUUID(),{start:true,agent:false});return false; }
      catch {return true;}
    });
    expect(bad).toBe(true);
    await intact();
    const wrong="https://thomasrohde.github.io/ternlet/canvas/other";
    await p.route(wrong,route=>route.fulfill({contentType:"text/html",body:'<button>Open</button>'}));
    await p.goto(wrong);
    await p.evaluate(({url,marker})=>{
      history.replaceState(null,"",url);
      window.gestures=0;
      window.chrome.webview.addEventListener("message",e=>{
        if(e.data?.requestId==="canvas.gesture" && e.data.ok) window.gestures++;
      });
      document.querySelector("button").onclick=()=>window.open(marker,"_blank","noopener");
    },{url:wrong.slice(0,-5),marker});
    await p.getByRole("button").click();
    await p.waitForTimeout(350);
    expect(await p.evaluate(()=>window.gestures)).toBe(0);
    expect(tabs()).toHaveLength(0);
    console.log("Nested frame, fabricated challenge and same-origin replaceState impersonation were rejected.");
    return;
  } else {
    await stopBeforeReady(p.context(),phase);
    await open.click();
    if(phase!=="handoffStorage") {
      const q=await arrival();
      await q.waitForFunction(()=>window.waiting||window.committed,null,{timeout:7000,polling:50});
      await expect(p.locator(".transfer-progress")).toBeVisible();
      expect((await workspace()).length).toBe(3);
      await intact();
      if(phase==="handoffSource") {
        await p.reload();
        await expect(open).toBeVisible({timeout:12000});
        await intact();
        await expect(p.locator("#connectionNotice")).not.toContainText("web original");
      } else if (phase==="handoffLost" || phase==="handoffInterrupted") {
        await q.reload().catch(()=>{});
      }
    }
    if(phase!=="handoffSource") {
      await expect(error).toBeVisible({timeout:35000});
      await intact();
      await shot(p,"recovery");
    }
  }
  const before=tabs();
  await expect.poll(async()=>(await workspace()).length,{timeout:5000}).toBe(3);
  await expect.poll(()=>tabs().length,{timeout:5000}).toBe(0);
  if (await error.isVisible()) await error.getByRole("button",{name:label}).click();
  else await open.click();
  const resumed=await arrival(before);
  await expect(resumed.getByRole("dialog")).toContainText(phase==="handoffLost"?"Reopened your built-in copy":"Choose what it can use",{timeout:12000});
  expect((await context()).id).not.toBe(original.id);
  expect((await invoke("canvas_files")).canvases).toHaveLength(1);
  await click(resumed,"Not now");
  console.log(phase,"recovered with one saved document and no permission grant.");
}
