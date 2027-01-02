// Local, no Bun, vault or real OMP process. Test the same fixture's actual
// HTTP+SSE handler, positive/negative boundaries and exact tool/history shape.
import assert from "node:assert/strict";
import http from "node:http";
import { Readable } from "node:stream";
import { once } from "node:events";
import { createFixture, VENDORS, SOURCE_TEXT, APPROVED_TEXT, PROMPTS, REPLIES } from "./compat-fixture.mjs";

const key = "synthetic-unit-key-not-a-real-credential";
const secretFree = text => !text.includes(key);
const declarations = ["read", "write"].map(name => ({ type: "function", function: { name, parameters: { type: "object" }} }));
async function local(vendor, task) {
  let origin;
  const fixture = createFixture(vendor, key, secretFree, () => origin);
  const server = http.createServer(async (req, res) => {
    try {
      const init = { method: req.method, headers: req.headers };
      if (req.method !== "GET" && req.method !== "HEAD") {
        init.body = Readable.toWeb(req);
        init.duplex = "half";
      }
      const response = await fixture.fetch(new Request(origin + req.url, init));
      res.writeHead(response.status, Object.fromEntries(response.headers));
      if (response.body && req.method !== "HEAD") Readable.fromWeb(response.body).pipe(res);
      else res.end();
    } catch {
      res.writeHead(500); res.end("Synthetic selftest handler error");
    }
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  origin = "http://127.0.0.1:" + server.address().port;
  try { await task(fixture, origin); }
  finally { server.closeAllConnections(); await new Promise(resolve => server.close(resolve)); }
}
function parseSse(raw) {
  assert.ok(raw.endsWith("data: [DONE]\n\n"));
  return raw.split("\n\n").filter(line => line.startsWith("data: ") && line !== "data: [DONE]").map(line => JSON.parse(line.slice(6)));
}
function unpack(chunks) {
  const calls = chunks.flatMap(chunk => chunk.choices.flatMap(choice => choice.delta?.tool_calls ?? []));
  const text = chunks.flatMap(chunk => chunk.choices.map(choice => choice.delta?.content ?? "")).join("");
  return { text, call: calls.length ? { id: calls[0].id, name: calls[0].function.name, args: JSON.parse(calls.map(c => c.function.arguments).join("")) } : null,
    finish: chunks.flatMap(c => c.choices).find(c => c.finish_reason !== null)?.finish_reason,
    usage: chunks.at(-1).usage };
}
const bodyFor = (vendor, messages, tools) => ({ model: vendor.model, stream: true, messages, ...(tools ? { tools: declarations } : {}) });
const user = kind => ({ role: "user", content: PROMPTS[kind] });
for (const vendor of VENDORS) {
  await local(vendor, async (fixture, origin) => {
    const post = async (messages, tools) => {
      const res = await fetch(origin + vendor.path, { method: "POST", headers: { Authorization: "Bearer " + key, "Content-Type": "application/json" },
        body: JSON.stringify(bodyFor(vendor, messages, tools)) });
      assert.equal(res.status, 200);
      assert.match(res.headers.get("content-type"), /^text\/event-stream/);
      const raw = await res.text(); assert.ok(secretFree(raw));
      const chunks = parseSse(raw); assert.ok(chunks.every(c => c.model === vendor.model));
      const out = unpack(chunks); assert.equal(out.usage.total_tokens, 89); return out;
    };
    const text = await post([user("text")], false);
    assert.equal(text.text, REPLIES.text); assert.equal(text.finish, "stop");
    const history = [];
    for (const [kind, toolName, content] of [["read", "read", SOURCE_TEXT], ["write", "write", "Wrote written.txt"], ["deny", "write", "Tool denied"]]) {
      history.push(user(kind));
      const out = await post(history, true); assert.equal(out.call.name, toolName); assert.equal(out.finish, "tool_calls");
      assert.equal(out.call.args.path, kind === "read" ? "source.txt" : kind === "write" ? "written.txt" : "denied.txt");
      if (kind === "write") assert.equal(out.call.args.content, APPROVED_TEXT);
      history.push({ role: "assistant", tool_calls: [{ id: out.call.id, type: "function", function: { name: out.call.name, arguments: JSON.stringify(out.call.args) } }] });
      // Verify both valid denial outcomes. DeepSeek synthetic test chooses
      // no second request; other cases use a denied tool result round.
      if (kind === "deny" && vendor.name === "deepseek") { fixture.finishDeniedTurn(); continue; }
      history.push({ role: "tool", tool_call_id: out.call.id, content });
      const reply = await post(history, true); assert.equal(reply.text, REPLIES[kind + "-result"]);
      history.push({ role: "assistant", content: reply.text });
      if (kind === "deny") fixture.finishDeniedTurn();
    }
    history.push(user("restart"));
    assert.equal((await post(history, true)).text, REPLIES.restart);
    fixture.verify();
  });
  await local(vendor, async (fixture, origin) => {
    const request = (path, body, headers = { Authorization: "Bearer " + key, "Content-Type": "application/json" }, method = "POST") =>
      fetch(origin + path, { method, headers, ...(method === "GET" ? {} : { body: JSON.stringify(body) }) });
    const normal = bodyFor(vendor, [user("text")], false);
    for (const [path, body, headers, method] of [
      [vendor.basePath + "/models", undefined, undefined, "GET"],
      [vendor.path + "?alt=sse", normal],
      ["/other/chat/completions", normal],
      [vendor.path, { ...normal, model: "wrong-model" }],
      [vendor.path, { ...normal, stream: false }],
      [vendor.path, { ...normal, messages: [{ role: "user", content: key }] }],
      [vendor.path, normal, { Authorization: "Bearer wrong-key" }],
      [vendor.path, normal, { Authorization: "Bearer " + key, "x-api-key": key }],
      [vendor.path, { ...normal, tools: [{ type: "function", function: { name: "bash" } }] }],
      [vendor.path, { ...normal, models: ["unexpected"] }],
      [vendor.path, { ...normal, messages: [{ role: "user", content: "wrong-prompt" }] }],
      [vendor.path, { ...normal, messages: [{ role: "tool", tool_call_id: "wrong", content: "unexpected" }] }],
    ]) {
      const result = await request(path, body, headers, method); assert.equal(result.ok, false); assert.ok(secretFree(await result.text()));
    }
    assert.equal(fixture.stats.refused.length, 12);
    assert.equal(fixture.stats.discovery.length, 1);
    assert.equal(fixture.stats.accepted.length, 0);
  });
  console.log("PASS local synthetic HTTP/SSE fixture " + vendor.name + ": exact route, fragmented text/tool calls, read/write result history, deny and restart; 12 negative requests refused.");
}
console.log("PASS all three local fixtures (not OMP runtime, not real vendor tests).");
