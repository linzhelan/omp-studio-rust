// Synthetic OpenAI-compatible wire. No network/client/credential library access.
// Each chosen model is deliberately fictitious, never a production SKU.
import { randomUUID } from "node:crypto";

export const VENDORS = Object.freeze([
  Object.freeze({ name: "deepseek", provider: "deepseek", model: "deepseek-fixture-chat", basePath: "", path: "/chat/completions" }),
  Object.freeze({ name: "openrouter", provider: "openrouter", model: "openai/fixture-chat:free", basePath: "/api/v1", path: "/api/v1/chat/completions" }),
  Object.freeze({ name: "gemini-compat", provider: "google", model: "gemini-fixture-chat", basePath: "/v1beta/openai", path: "/v1beta/openai/chat/completions" }),
]);
export const SOURCE_TEXT = "Vendor fixture source.\n";
export const APPROVED_TEXT = "Vendor fixture approved write.\n";
export const DENIED_TEXT = "Vendor fixture must not write.\n";
export const PROMPTS = Object.freeze({
  text: "COMPAT_TEXT",
  read: "COMPAT_READ",
  write: "COMPAT_WRITE",
  deny: "COMPAT_DENY",
  restart: "COMPAT_RESTART",
});
export const REPLIES = Object.freeze({
  text: "Vendor fixture readonly SSE.",
  "read-result": "Vendor fixture approved read.",
  "write-result": "Vendor fixture approved write.",
  "deny-result": "Vendor fixture observed denied write.",
  restart: "Vendor fixture restored history SSE.",
});
const toArgs = (kind) => kind === "read" ? { path: "source.txt" } :
  { path: kind === "write" ? "written.txt" : "denied.txt", content: kind === "write" ? APPROVED_TEXT : DENIED_TEXT };

function usage(vendor) {
  const common = { prompt_tokens: 80, completion_tokens: 9, total_tokens: 89 };
  if (vendor.name === "deepseek") return { ...common, prompt_cache_hit_tokens: 0, prompt_cache_miss_tokens: 80 };
  if (vendor.name === "openrouter") return { ...common, cost: 0 };
  return common;
}

// Real EventSource-style JSON chunks, including two separate partial
// deltas for every text/tool call, finish reason, usage-only frame and DONE.
export function wireSse(vendor, text, tool) {
  const base = { id: "chatcmpl-" + randomUUID(), object: "chat.completion.chunk", created: 0, model: vendor.model };
  const delta = (value, finish = null) => ({ ...base, choices: [{ index: 0, delta: value, finish_reason: finish }] });
  let chunks;
  if (tool) {
    const args = JSON.stringify(tool.args), cut = Math.max(1, Math.floor(args.length / 2));
    chunks = [
      delta({ role: "assistant", tool_calls: [{ index: 0, id: tool.id, type: "function", function: { name: tool.name, arguments: args.slice(0, cut) } }] }),
      delta({ tool_calls: [{ index: 0, function: { arguments: args.slice(cut) } }] }),
    ];
  } else {
    const cut = Math.max(1, Math.floor(text.length / 2));
    chunks = [delta({ role: "assistant", content: text.slice(0, cut) }), delta({ content: text.slice(cut) })];
  }
  chunks.push(delta({}, tool ? "tool_calls" : "stop"), { ...base, choices: [], usage: usage(vendor) });
  return [...chunks.map((chunk) => "data: " + JSON.stringify(chunk) + "\n\n"), "data: [DONE]\n\n"];
}

function streamResponse(frames) {
  let index = 0;
  const encoder = new TextEncoder();
  const body = new ReadableStream({
    async pull(controller) {
      if (index >= frames.length) return controller.close();
      // Keep the body streamed, not one complete JSON response. The actual
      // HTTP stack may coalesce a packet; decoder still sees proper SSE frames.
      await new Promise(resolve => setTimeout(resolve, 2));
      controller.enqueue(encoder.encode(frames[index++]));
      if (index === frames.length) controller.close();
    },
  });
  return new Response(body, { status: 200, headers: { "content-type": "text/event-stream", "cache-control": "no-cache", connection: "close" } });
}

function toolNames(body) {
  if (body.tools === undefined) return "";
  if (!Array.isArray(body.tools) || body.tools.some(t => t?.type !== "function" || typeof t?.function?.name !== "string")) return null;
  return body.tools.map(t => t.function.name).sort().join(",");
}

export function createFixture(vendor, key, secretFree, expectedOrigin) {
  // State is local to a single synthetic profile and endpoint.
  const stats = { accepted: [], refused: [], discovery: [], toolCalls: 0, denialWithoutResult: false };
  let pending = null;
  const reject = (reason, status = 400) => { stats.refused.push(reason); return Response.json({ error: { message: "Synthetic vendor fixture refused request" } }, { status }); };
  async function fetch(req) {
    const url = new URL(req.url);
    if (req.method === "GET" || req.method === "HEAD") {
      stats.discovery.push("unexpected-directory-or-get");
      return reject("get-or-head-not-approved", 404);
    }
    if (req.method !== "POST" || url.origin !== expectedOrigin() || url.pathname !== vendor.path || url.search || url.hash) {
      return reject("wrong-method-or-target", 404);
    }
    if (req.headers.get("authorization") !== "Bearer " + key || req.headers.has("x-goog-api-key") || req.headers.has("x-api-key")) {
      return reject("wrong-auth-header", 401);
    }
    // Cap even chunked bodies. Only this synthetic local service reads them.
    const reader = req.body?.getReader();
    if (!reader) return reject("missing-body");
    let size = 0, pieces = [];
    try {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        size += value.byteLength;
        if (size > 1024 * 1024) { await reader.cancel(); return reject("body-bound"); }
        pieces.push(Buffer.from(value));
      }
    } catch { return reject("body-read-failed"); }
    const raw = Buffer.concat(pieces).toString("utf8");
    if (!secretFree(raw)) return reject("body-secret");
    let body;
    try { body = JSON.parse(raw); } catch { return reject("malformed-json"); }
    if (!secretFree(JSON.stringify(body ?? null))) return reject("decoded-body-secret");
    if (!body || typeof body !== "object" || body.model !== vendor.model || body.stream !== true || !Array.isArray(body.messages) || !body.messages.length) return reject("wrong-model-stream-or-messages");
    if (body.models !== undefined || body.fallbacks !== undefined || body.plugins !== undefined || body.provider?.allow_fallbacks === true) return reject("unapproved-fallback-or-server-plugin");
    const tools = toolNames(body);
    if (tools !== "" && tools !== "read,write") return reject("unexpected-tools");
    const messages = body.messages, last = messages.at(-1);
    let reply, tool;
    if (last?.role === "tool") {
      if (!pending || last.tool_call_id !== pending.id || tools !== "read,write") return reject("unrelated-tool-result");
      const content = JSON.stringify(last.content ?? "");
      if (pending.kind === "read" && !content.includes(SOURCE_TEXT.trim())) return reject("approved-read-result-missing");
      if (pending.kind === "write" && !/Wrote|written\.txt/i.test(content)) return reject("approved-write-result-missing");
      if (pending.kind === "deny" && /Successfully wrote|Wrote \d+ bytes/i.test(content)) return reject("denied-tool-reported-success");
      const result = pending.kind + "-result";
      stats.accepted.push(result); reply = REPLIES[result]; pending = null;
    } else if (last?.role === "user") {
      if (pending) return reject("unresolved-prior-tool-call");
      const content = JSON.stringify(last.content ?? "");
      const matches = Object.entries(PROMPTS).filter(([, value]) => content.includes(value));
      if (matches.length !== 1) return reject("unapproved-prompt");
      const [kind] = matches[0];
      if (kind === "text") {
        if (tools !== "") return reject("readonly-advertised-tools");
        reply = REPLIES.text;
      } else {
        if (tools !== "read,write") return reject("wrong-approved-file-tool-set");
        if (kind === "restart") {
          // The restarted session must actually put the prior approved
          // interaction back on the wire, not merely claim it restored.
          const prior = JSON.stringify(messages.slice(0, -1));
          if (!prior.includes(PROMPTS.read) || !prior.includes(PROMPTS.write) || !prior.includes(SOURCE_TEXT.trim()) || !prior.includes("written.txt")) return reject("restart-context-missing");
          reply = REPLIES.restart;
        } else {
          const name = kind === "read" ? "read" : "write", id = "call_" + randomUUID().replaceAll("-", "");
          pending = { kind, id };
          tool = { id, name, args: toArgs(kind) };
          stats.toolCalls++;
        }
      }
      stats.accepted.push(kind);
    } else {
      return reject("unexpected-last-message-role");
    }
    return streamResponse(wireSse(vendor, reply, tool));
  }
  return {
    fetch, stats,
    // The user explicitly denied this actual RPC dialog. Some provider/agent
    // versions terminate the turn without a second model POST; accept that
    // bounded behavior, but never silently forget a different pending action.
    finishDeniedTurn() {
      if (pending?.kind === "deny") { pending = null; stats.denialWithoutResult = true; }
      else if (pending) throw new Error("Unexpected pending fixture tool");
    },
    verify() {
      const expected = ["text", "read", "read-result", "write", "write-result", "deny", ...(stats.denialWithoutResult ? [] : ["deny-result"]), "restart"];
      if (pending || stats.refused.length || stats.discovery.length || stats.toolCalls !== 3 ||
          JSON.stringify(stats.accepted) !== JSON.stringify(expected)) {
        throw new Error("Fixture request sequence, tool count or directory/egress check failed: " + JSON.stringify(stats));
      }
    },
  };
}
