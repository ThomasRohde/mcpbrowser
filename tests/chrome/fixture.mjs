// A real page served only on a fresh loopback port. No external dependencies.
// Drag the link, the selected text and the unsafe link across the HWND boundary.
import { createServer } from "node:http";
import { once } from "node:events";

const pages = new Map([
  ["/", "Harbour walks · København"],
  ["/north", "Nordhavn · Field guide"],
  ["/south", "Islands Brygge · Field guide"],
  ["/west", "Vesterbro · Field guide"],
  ["/slow", "A slow page"],
  ["/long", "Århus – 東京 · " + "The extraordinarily long story of a journey to the waterfront ".repeat(9)],
]);
const server = createServer(async (req, res) => {
  if (req.method !== "GET" || req.headers.host !== "127.0.0.1:" + server.address().port)
    return res.writeHead(403).end();
  const { pathname } = new URL(req.url, "http://127.0.0.1");
  if (pathname === "/redirect") {
    res.writeHead(302, { Location: "/north" }).end();
    return;
  }
  if (pathname === "/slow") await new Promise(resolve => setTimeout(resolve, 6000));
  if (pathname === "/icon.svg") {
    res.writeHead(200, { "content-type": "image/svg+xml" });
    res.end('<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" rx="8" fill="#087a73"/><path d="M5 22h22L15 5Z" fill="#fff"/></svg>');
    return;
  }
  if (pathname === "/download") {
    // Exceed the engine's initial buffering so the host sees an in-progress
    // download well before the last byte. The contents are plain ASCII.
    const half = 128 * 1024;
    res.writeHead(200, { "content-disposition": "attachment; filename=harbour.txt",
      "content-type": "text/plain", "content-length": 2 * half });
    res.write("H".repeat(half));
    setTimeout(() => res.end("i".repeat(half)), 15000);
    return;
  }
  if (!pages.has(pathname)) return res.writeHead(404).end();
  res.writeHead(200, { "content-type": "text/html;charset=utf-8", "cache-control": "no-store" });
  res.end(`<!doctype html><html lang="en"><meta charset="utf-8">
  <title>${pages.get(pathname)}</title><link rel="icon" href="/icon.svg">
  <style>
    body{margin:0;color:#153e42;background:#f6f7f2;font:17px/1.5 "Segoe UI",sans-serif}
    main{padding:42px 54px;width:min(640px,80vw)}
    small{color:#057164;font-weight:600;letter-spacing:1.6px}
    h1{font:42px/1.1 Georgia,serif;margin:14px 0 24px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
    a{color:#056461;text-underline-offset:4px} p{margin:22px 0}
    input,button{padding:9px 14px;background:white;border:1px solid #94ada6;color:inherit;border-radius:6px;font:inherit}
    button{cursor:pointer} input{width:260px} footer{font-size:14px;margin-top:27px}
  </style>
  <main><small>FIELD NOTES　 /　 COPENHAGEN</small>
  <h1>${pages.get(pathname)}</h1>
  <a id="link" href="/north">A walk through Nordhavn</a>　<a href="/south">Islands Brygge</a>　<a href="/west">Vesterbro</a>
  <p id="text">Copenhagen harbour ferry</p>
  <input id="note" placeholder="Notes for tomorrow" autocomplete="off">
  <button id="audio">Play tone</button> <button id="unsaved">Protect edits</button>
  <footer><a href="/redirect">Redirect</a>　<a href="/slow">Slow</a>　<a href="/long">Long title</a>　
  <a href="/download">Download</a>　<a id="reject" href="javascript:void(0)">Script link</a></footer>
  <p><small id="state"></small></p></main>
  <script>
    window.loadToken = crypto.randomUUID();
    state.textContent = loadToken;
    unsaved.onclick = () => {
      onbeforeunload = e => { e.preventDefault(); e.returnValue = ""; };
      unsaved.textContent = "Protected";
    };
    let ctx;
    audio.onclick = async () => {
      if(ctx) {await ctx.close(); ctx=null; audio.textContent="Play tone"; return;}
      ctx = new AudioContext();
      let osc=ctx.createOscillator(), gain=ctx.createGain();
      gain.gain.value=0.005;
      osc.connect(gain); gain.connect(ctx.destination);
      osc.start(); audio.textContent="Stop";
    };
  </script></html>`);
});
// The preview can reuse its own saved port across restarts. Tests always
// request a fresh port and refuse to talk to a different process.
const port = process.argv[2] === "--port" ? Number(process.argv[3]) : 0;
server.listen(port, "127.0.0.1");
await once(server, "listening");
console.log("http://127.0.0.1:" + server.address().port + "/");
