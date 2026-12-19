// Deterministic Direct API endpoint for the browser-chrome journey.
// Run only with a fresh disposable profile. The native browser owns the
// agent turn, tab authorization and real tools. No prompt or page is logged.
import { createServer } from "node:http";
import { once } from "node:events";
import { setTimeout as wait } from "node:timers/promises";
import { existsSync } from "node:fs";
import { join } from "node:path";
import assert from "node:assert/strict";

const directory = process.argv[2];
assert(directory && existsSync(directory), "Supply a fresh run directory");
const gate = join(directory, "release-turn");
assert(!existsSync(gate), "Already released. Use a fresh run directory.");
const server = createServer(async (req, res) => {
  const end = (status, data) => {
    res.writeHead(status, { "content-type": "application/json", "cache-control": "no-store" });
    res.end(JSON.stringify(data));
  };
  if (req.headers.authorization || req.headers.host !== "127.0.0.1:" + server.address().port)
    return end(403);
  if (req.method !== "POST" || req.url !== "/v1/chat/completions") return end(404);
  try {
    let source = "";
    for await (const chunk of req) {
      source += chunk;
      if (source.length > 2000000) return end(413);
    }
    const { model, messages, tools } = JSON.parse(source);
    if (model !== "harbour-fixture") return end(403);
    const turn = messages.slice(messages.findLastIndex(m => m.role === "user"));
    if (!turn[0]?.content?.includes("Check the harbour")) return end(400);
    const replies = turn.filter(m => m.role === "tool");
    const message = { role: "assistant", content: null };
    if (replies.length < 2) {
      const name = replies.length === 0 ? "browser_get_page_info" : "browser_list_tabs";
      if (!tools.some(t => t.function?.name === name)) return end(422);
      if (replies.length === 0) {
        console.log("Turn waiting. Reorder and switch tabs before creating release-turn.");
        const deadline = Date.now() + 100000;
        while (!existsSync(gate) && Date.now() < deadline) await wait(100);
        if (!existsSync(gate)) return end(408);
      }
      message.tool_calls = [{ id: "chrome-" + name, type: "function",
        function: { name, arguments: "{}" } }];
    } else {
      const page = JSON.stringify(replies[0].content);
      const tabs = JSON.stringify(replies[1].content);
      const report = {
        calls: replies.length,
        original: page.includes("Harbour walks") && page.includes("127.0.0.1"),
        attachment: tabs.includes("Nordhavn"),
        unrelated: tabs.includes("Vesterbro"),
      };
      console.log(JSON.stringify(report));
      message.content = report.original
        ? "The harbour page stayed attached while you browsed."
        : "The fixture could not verify the working page.";
    }
    end(200, { choices: [{ message }] });
  } catch { end(400); }
});
server.listen(0, "127.0.0.1");
await once(server, "listening");
console.log("http://127.0.0.1:" + server.address().port + "/v1");
