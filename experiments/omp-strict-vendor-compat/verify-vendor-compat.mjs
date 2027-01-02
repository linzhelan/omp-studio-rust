// Actual bundled dedicated-v2 vendor-compatible proof on disposable hosted
// CI only. Never contacts a vendor or uses the user's key or vault.
import * as fs from "node:fs";
import * as path from "node:path";
import { randomBytes, randomUUID, createHash } from "node:crypto";
import { createFixture, VENDORS, PROMPTS, REPLIES, SOURCE_TEXT, APPROVED_TEXT, DENIED_TEXT } from "./compat-fixture.mjs";

const check = (condition, label) => { if (!condition) throw new Error(label); };
const env = process.env;
const MAX_LINE = 16 * 1024 * 1024;
const MAX_DIAG = 1024 * 1024;
const MAX_FRAMES = 4096;
const MAX_SCAN = 1024 * 1024 * 1024;
const inside = (parent, child) => { const rel = path.relative(parent, child); return rel !== "" && !path.isAbsolute(rel) && rel !== ".." && !rel.startsWith(".." + path.sep); };
const shaOk = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const canonicalMaster = value => typeof value === "string" && Buffer.from(value, "base64").length === 32 && Buffer.from(value, "base64").toString("base64") === value;
check(typeof Bun !== "undefined", "Full fixture requires pinned Bun, not Node");
check(Bun.version === "1.5.0", "Unexpected Bun fixture version");
check(env.GITHUB_ACTIONS === "true" && env.RUNNER_ENVIRONMENT === "github-hosted" && env.STUDIO_DISPOSABLE_HOSTED_PROBE === "1", "Hosted disposable runner required");
check((process.platform === "win32" && env.RUNNER_OS === "Windows") || (process.platform === "linux" && env.RUNNER_OS === "Linux"), "Unsupported hosted platform");
const temp = fs.realpathSync(env.RUNNER_TEMP);
if (process.platform === "linux") {
  check(env.STUDIO_PRIVATE_DBUS_VAULT === "1" && env.DBUS_SESSION_BUS_ADDRESS?.startsWith("unix:") && !!env.XDG_RUNTIME_DIR, "Private Secret Service session required");
  check(inside(temp, fs.realpathSync(env.XDG_RUNTIME_DIR)), "Private runtime directory required");
}
check(process.argv.length === 5, "Usage: bun verify-vendor-compat.mjs EXECUTABLE BUILD_EVIDENCE_JSON EXPECTED_REVIEWED_PATCH_SHA256");
const exe = fs.realpathSync(process.argv[2]);
const evidencePath = fs.realpathSync(process.argv[3]);
const expectedPatch = process.argv[4];
check(shaOk(expectedPatch) && inside(temp, exe) && inside(temp, evidencePath), "Only reviewed runner-local artifact permitted");
check(fs.statSync(exe).isFile() && fs.statSync(evidencePath).isFile() && fs.statSync(evidencePath).size <= 64 * 1024, "Invalid artifact or evidence file");
const evidence = JSON.parse(fs.readFileSync(evidencePath, "utf8"));
check(evidence.upstreamSha === "7b1cdd452dae9650787ed1a42058ea1ee646d643" && evidence.patchSha256 === expectedPatch && evidence.bunVersion === "1.5.0" && Number.isInteger(evidence.patchMarkers) && evidence.patchMarkers >= 18, "Unexpected reviewed artifact build evidence");
check(shaOk(evidence.exeSha256) && Number.isSafeInteger(evidence.exeBytes) && evidence.exeBytes > 1024 * 1024, "Invalid build fingerprint");
const digest = createHash("sha256");
for await (const chunk of Bun.file(exe).stream()) digest.update(chunk);
check(digest.digest("hex") === evidence.exeSha256 && fs.statSync(exe).size === evidence.exeBytes, "Artifact fingerprint mismatch");
const stock = { service: "sh.omp.agent", name: "credential-key" };
const entry = id => ({ service: "sh.omp.studio.strict", name: "profile-v2:" + id });
const root = fs.mkdtempSync(path.join(temp, "omp-strict-vendor-compat-"));
const allSecrets = [], ownedSlots = [];

function boundedRead(stream, max, label) {
  return (async () => {
    let count = 0, parts = [];
    for await (const chunk of stream) {
      count += chunk.byteLength;
      check(count <= max, label + " exceeded bound");
      parts.push(Buffer.from(chunk));
    }
    return Buffer.concat(parts).toString("utf8");
  })();
}
function scanFixture(directory, keys) {
  const needles = [...new Set(keys.flatMap(key => [key, key.replaceAll("/", "\\/")]))].map(key => Buffer.from(key));
  const overlap = Math.max(0, ...needles.map(n => n.length - 1));
  let total = 0, visited = 0;
  const pending = [directory];
  while (pending.length) {
    const dir = pending.pop();
    check(fs.lstatSync(dir).isDirectory() && inside(directory, dir) || dir === directory, "Unverified fixture directory");
    for (const name of fs.readdirSync(dir)) {
      check(++visited <= 20_000, "Fixture tree exceeded entry limit");
      const full = path.join(dir, name), st = fs.lstatSync(full);
      // Do not recurse through symlinks/junctions or open external hardlinks.
      check(!st.isSymbolicLink(), "Unexpected linked fixture entry");
      if (st.isDirectory()) {
        check(inside(directory, fs.realpathSync(full)), "Unexpected linked fixture directory");
        pending.push(full);
        continue;
      }
      check(st.isFile() && st.nlink === 1 && inside(directory, fs.realpathSync(full)), "Unexpected special or hardlinked fixture file");
      total += st.size; check(total <= MAX_SCAN, "Fixture scan exceeded byte limit");
      const fd = fs.openSync(full, "r"); let carry = Buffer.alloc(0), n;
      const buf = Buffer.alloc(1024 * 1024);
      try {
        while ((n = fs.readSync(fd, buf, 0, buf.length, null)) > 0) {
          const data = Buffer.concat([carry, buf.subarray(0, n)]);
          check(!needles.some(key => data.includes(key)), "Synthetic credential appeared in fixture file");
          carry = data.subarray(Math.max(0, data.length - overlap));
        }
      } finally { fs.closeSync(fd); }
    }
  }
}

async function testVendor(vendor) {
  const id = randomBytes(32).toString("hex"), slot = entry(id);
  const dir = path.join(root, vendor.name), profile = path.join(dir, id), agent = path.join(profile, "agent");
  const project = path.join(dir, "project"), home = path.join(dir, "home");
  fs.mkdirSync(dir, { mode: 0o700 });
  for (const d of [profile, project, home, ...["config", "data", "cache", "state", "tmp", "natives"].map(n => path.join(dir, n))]) fs.mkdirSync(d, { mode: 0o700 });
  // Deliberately do not make the agent directory; actual bootstrap owns it.
  const fake = "synthetic-strict-vendor-key-" + randomUUID();
  allSecrets.push(fake);
  let master = null, attempted = false, client, server, proxy;
  const secrets = () => [master, fake].filter(k => typeof k === "string" && k.length);
  const secretFree = s => !secrets().some(key => s.includes(key));
  const safe = s => secrets().reduce((out, key) => out.split(key).join("[synthetic redacted]"), s);
  const rpcEvents = new Set();
  let proxyAttempts = 0;
  const fixture = createFixture(vendor, fake, secretFree, () => server.url.origin);
  server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: fixture.fetch });
  proxy = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: () => {
    proxyAttempts++;
    return new Response("Synthetic non-loopback proxy refused", { status: 403 });
  } });
  const selector = vendor.provider + "/" + vendor.model;
  const baseUrl = server.url.origin + vendor.basePath;
  const db = path.join(agent, "agent.db");

  function sterile(marked) {
    const e = {
      PATH: env.PATH, SystemRoot: env.SystemRoot, WINDIR: env.WINDIR, ComSpec: env.ComSpec, PATHEXT: env.PATHEXT,
      HOME: home, USERPROFILE: home, APPDATA: path.join(dir, "config"), LOCALAPPDATA: path.join(dir, "data"),
      XDG_CONFIG_HOME: path.join(dir, "config"), XDG_DATA_HOME: path.join(dir, "data"), XDG_CACHE_HOME: path.join(dir, "cache"), XDG_STATE_HOME: path.join(dir, "state"),
      XDG_RUNTIME_DIR: process.platform === "linux" ? env.XDG_RUNTIME_DIR : undefined,
      DBUS_SESSION_BUS_ADDRESS: process.platform === "linux" ? env.DBUS_SESSION_BUS_ADDRESS : undefined,
      GNOME_KEYRING_CONTROL: process.platform === "linux" ? env.GNOME_KEYRING_CONTROL : undefined,
      TMPDIR: path.join(dir, "tmp"), TMP: path.join(dir, "tmp"), TEMP: path.join(dir, "tmp"), PI_NATIVES_DIR: path.join(dir, "natives"),
      PI_CODING_AGENT_DIR: agent, OMP_STUDIO_STRICT_PROFILE_ID: marked ? id : undefined,
      PI_PROXY: proxy.url.origin, HTTP_PROXY: proxy.url.origin, HTTPS_PROXY: proxy.url.origin, ALL_PROXY: proxy.url.origin,
      http_proxy: proxy.url.origin, https_proxy: proxy.url.origin, all_proxy: proxy.url.origin,
      NO_PROXY: "127.0.0.1,localhost", no_proxy: "127.0.0.1,localhost",
    };
    check(Object.values(e).every(v => v === undefined || secretFree(v)), "Credential in child environment");
    // Bun spawn env must not inherit process variables masked by undefined.
    return Object.fromEntries(Object.entries(e).filter(([, v]) => v !== undefined));
  }
  async function run(args, marked, input = "", wantCode = 0) {
    check(args.every(secretFree), "Credential in child arguments");
    const p = Bun.spawn([exe, ...args], { cwd: project, env: sterile(marked), stdin: "pipe", stdout: "pipe", stderr: "pipe" });
    const timer = setTimeout(() => p.kill(), 30_000);
    try {
      if (input) p.stdin.write(input);
      p.stdin.end();
      const [code, out, err] = await Promise.all([p.exited, boundedRead(p.stdout, MAX_DIAG, "command stdout"), boundedRead(p.stderr, MAX_DIAG, "command stderr")]);
      check(secretFree(out) && secretFree(err), "Credential in command output");
      check(code === wantCode, "Unexpected native command status " + args.slice(0, 2).join(" ") + ": " + safe(err).slice(-400));
      if (args[1] === "studio-strict-status") check(err === "" && out.trimEnd().split(/\r?\n/).length === 1, "Status must be one JSON line without stderr");
      if (wantCode === 0 && args[1] === "bootstrap") check(out === "" && err.trim() === "Fresh dedicated encrypted-ready credential database and OS vault slot initialized; no stock vault key was changed.", "Unexpected bootstrap result");
      if (wantCode === 0 && args[1] === "import") check(out === "" && err.trim() === "Encrypted API key imported; no credential migration was performed.", "Unexpected import result");
      return out;
    } catch (error) {
      p.kill(); await p.exited;
      throw error;
    } finally { clearTimeout(timer); }
  }

  class Client {
    constructor(mode, sid) {
      this.mode = mode; this.sid = sid; this.frames = []; this.diag = ""; this.closed = false; this.parseError = false; this.leaked = false; this.seq = 0;
      const fileTools = mode === "approved_file_read_write";
      const args = ["--mode", fileTools ? "rpc-ui" : "rpc", ...(fileTools ? ["--tools", "read,write", "--approval-mode", "always-ask"] : ["--no-ui"]),
        "--session-id", sid, "--no-tools", "--untrusted-project", "--no-extensions", "--no-skills", "--no-rules", "--no-context-files", "--no-lsp", "--no-title", "--thinking", "off", "--model", selector];
      check(args.every(secretFree), "Credential in RPC arguments");
      const child = this.child = Bun.spawn([exe, ...args], { cwd: project, env: sterile(true), stdin: "pipe", stdout: "pipe", stderr: "pipe" });
      this.reader = (async () => {
        let pending = ""; const decoder = new TextDecoder();
        for await (const chunk of child.stdout) {
          pending += decoder.decode(chunk, { stream: true });
          if (pending.length > MAX_LINE) throw new Error("RPC line exceeded bound");
          for (;;) {
            const i = pending.indexOf("\n"); if (i < 0) break;
            const line = pending.slice(0, i).trim(); pending = pending.slice(i + 1);
            if (!line) continue;
            if (!secretFree(line)) { this.leaked = true; throw new Error("Credential in RPC frame"); }
            const f = JSON.parse(line);
            if (!secretFree(JSON.stringify(f))) { this.leaked = true; throw new Error("Credential in decoded RPC frame"); }
            if (typeof f.type !== "string") throw new Error("Invalid RPC frame");
            rpcEvents.add(f.type);
            if (f.type === "tool_execution_start" && (!fileTools || !["read", "write"].includes(f.toolName))) throw new Error("Unexpected tool");
            this.frames.push(f); check(this.frames.length <= MAX_FRAMES, "RPC frame queue exceeded bound");
          }
        }
        pending += decoder.decode();
        if (pending.trim()) throw new Error("Incomplete RPC frame");
      })().catch(() => { this.parseError = true; }).finally(() => { this.closed = true; });
      this.errReader = boundedRead(child.stderr, MAX_DIAG, "RPC stderr").then(v => {
        this.diag = v; if (!secretFree(v)) this.leaked = true;
      }).catch(() => { this.parseError = true; });
    }
    async wait(pred, label) {
      const end = Date.now() + 30_000;
      while (Date.now() < end) {
        check(!this.parseError && !this.leaked, "Invalid or unsafe bundled RPC output");
        const i = this.frames.findIndex(pred); if (i >= 0) return this.frames.splice(i, 1)[0];
        if (this.closed) throw new Error("RPC closed before " + label + ": " + safe(this.diag).slice(-400));
        await Bun.sleep(20);
      }
      throw new Error("RPC wait timeout " + label + ": " + safe(this.diag).slice(-400));
    }
    send(frame) {
      const line = JSON.stringify(frame);
      check(secretFree(line), "Credential in RPC command");
      this.child.stdin.write(line + "\n"); this.child.stdin.flush();
    }
    async call(type, params = {}, success = true) {
      const id = "vendor-" + (++this.seq);
      this.send({ type, id, ...params });
      const f = await this.wait(x => x.type === "response" && x.id === id, type);
      check(f.success === success, "Unexpected RPC result " + type);
      return f.data;
    }
    async connect() {
      const f = await this.wait(x => x.type === "ready", "ready"), a = f.studioStrict;
      check(a?.capabilityVersion === 2 && a.profileId === id && a.mode === this.mode &&
        a.provider === vendor.provider && a.modelId === vendor.model && a.sessionId === this.sid &&
        a.keyStorage === "dedicated_os_vault_verified" &&
        Array.isArray(a.activeTools) && a.activeTools.slice().sort().join(",") === (this.mode === "readonly_text" ? "" : "read,write"), "Wrong strict ready attestation");
      check((await this.call("negotiate_protocol", { protocolVersion: 2 })).protocolVersion === 2, "Protocol negotiation failed");
      const state = await this.call("get_state");
      check(state.sessionId === this.sid && state.model.provider === vendor.provider && state.model.id === vendor.model &&
        state.model.api === "openai-completions" && state.model.baseUrl.replace(/\/+$/, "") === baseUrl &&
        typeof state.sessionFile === "string", "Wrong native session/provider/model/API/base URL");
      const available = await this.call("get_available_models");
      check(available.models.length === 1 && available.models[0].provider === vendor.provider && available.models[0].id === vendor.model && available.models[0].api === "openai-completions", "Unexpected available model roster");
      return state;
    }
    async prompt(kind, expectedTool, args, approve = true) {
      // Discard settlement frames from already verified prior turns.
      this.frames = this.frames.filter(f => f.type !== "session_settled");
      const id = "vendor-" + (++this.seq);
      this.send({ type: "prompt", id, message: PROMPTS[kind] });
      check((await this.wait(x => x.type === "response" && x.id === id, "prompt ack")).success === true, "Prompt not admitted");
      if (expectedTool) {
        const dialog = await this.wait(x => x.type === "extension_ui_request" && x.method === "select" && x.approval === true, "actual file approval");
        const start = this.frames.find(x => x.type === "tool_execution_start" && x.toolCallId === dialog.toolCallId);
        check(start?.toolName === expectedTool && Object.keys(start.args ?? {}).length === Object.keys(args).length &&
          Object.entries(args).every(([k, v]) => start.args[k] === v), "Wrong exact approval call");
        const choice = dialog.options.includes("Approve Once") ? "Approve Once" : "Approve";
        check(JSON.stringify(dialog.options) === JSON.stringify([choice, "Deny"]), "Broad approval offered");
        this.send({ type: "extension_ui_response", id: dialog.id, value: approve ? choice : "Deny" });
      }
      const result = await this.wait(x => x.type === "prompt_result" && x.id === id, "prompt result");
      check(result.agentInvoked === true, "Model not invoked");
      if (approve) check(result.status === "completed" && !result.error, "Approved prompt did not complete");
      else check(["completed", "error", "aborted"].includes(result.status), "Denied prompt did not reach a documented terminal result");
      if (result.sessionSettled !== true) await this.wait(x => x.type === "session_settled", "actual session settlement");
      const settled = await this.call("get_state");
      check(settled.isSettled === true && settled.isStreaming === false, "Prompt yielded without actual session quiescence");
      return result;
    }
    async stop() {
      try { this.child.stdin.end(); } catch {}
      let timedOut = false;
      const timer = setTimeout(() => { timedOut = true; this.child.kill(); }, 10_000);
      try {
        await this.child.exited; await this.reader; await this.errReader;
        check(!timedOut && !this.leaked && !this.parseError && secretFree(this.diag), "RPC shutdown failed or output unsafe");
      } finally { clearTimeout(timer); }
    }
  }

  try {
    check(await Bun.secrets.get(stock) === null && await Bun.secrets.get(slot) === null, "Unexpected occupied synthetic slot; refusing writes");
    attempted = true; ownedSlots.push(slot);
    await run(["auth", "bootstrap", "--require-encryption", "--studio-strict-id", id, "--create-dedicated-vault"], false);
    master = await Bun.secrets.get(slot);
    check(canonicalMaster(master) && await Bun.secrets.get(slot) === master, "Dedicated generated slot not verified");
    allSecrets.push(master);
    const before = fs.readFileSync(db);
    const status = JSON.parse(await run(["auth", "studio-strict-status", "--require-encryption"], true));
    check(status.type === "studio_strict_status" && status.capabilityVersion === 2 && status.profileId === id &&
      status.status === "ready_for_encrypted_import" && status.keyStorage === "dedicated_os_vault_verified" && status.capabilities.strictImport === true &&
      fs.readFileSync(db).equals(before), "Invalid dedicated readiness or unexpected DB mutation");
    await run(["auth", "import", "--require-encryption", "-"], true, JSON.stringify({ version: 1, credentials: [{ provider: vendor.provider, credential: { type: "api_key", key: fake } }] }));
    // Same strict host-compatible minimal model route schema. No real DNS,
    // no auth/catalog discovery, no provider-specific transport override.
    await Bun.write(path.join(agent, "models.yml"), JSON.stringify({
      providers: { [vendor.provider]: { baseUrl, api: "openai-completions", auth: "apiKey", models: [{
        id: vendor.model, name: vendor.model, reasoning: false, input: ["text"], contextWindow: 131072, maxTokens: 1024,
      }] } },
    }));
    await Bun.write(path.join(agent, "config.yml"), JSON.stringify({
      modelRoles: { default: selector }, retry: { enabled: false }, compaction: { enabled: false }, marketplace: { autoUpdate: "off" },
    }));
    fs.writeFileSync(path.join(project, "source.txt"), SOURCE_TEXT);
    client = new Client("readonly_text", randomUUID());
    await client.connect();
    await client.prompt("text");
    check((await client.call("get_last_assistant_text")).text.includes(REPLIES.text), "Readonly SSE text not observed");
    await client.call("bash", { command: "echo denied > never-shell.txt" }, false);
    await client.stop(); client = undefined;

    const session = randomUUID();
    client = new Client("approved_file_read_write", session);
    const initial = await client.connect();
    await client.call("set_host_tools", { tools: [] }, false);
    await client.call("prompt", { message: "/mcp reauth" }, false);
    await client.call("bash", { command: "echo denied > never-shell.txt" }, false);
    await client.prompt("read", "read", { path: "source.txt" });
    check((await client.call("get_last_assistant_text")).text.includes(REPLIES["read-result"]), "Approved read result not observed");
    await client.prompt("write", "write", { path: "written.txt", content: APPROVED_TEXT });
    check(fs.readFileSync(path.join(project, "written.txt"), "utf8") === APPROVED_TEXT, "Approved file write did not persist");
    await client.prompt("deny", "write", { path: "denied.txt", content: DENIED_TEXT }, false);
    fixture.finishDeniedTurn();
    check(!fs.existsSync(path.join(project, "denied.txt")) && !fs.existsSync(path.join(project, "never-shell.txt")), "Denied file unexpectedly written");
    await client.stop(); client = undefined;
    // Do not read arbitrary runtime-supplied paths: only this fixture's own
    // canonical dedicated session directory and expected regular journal.
    const journal = fs.realpathSync(initial.sessionFile);
    check(inside(fs.realpathSync(path.join(agent, "sessions")), journal) && fs.lstatSync(journal).isFile() && fs.statSync(journal).size <= 8 * 1024 * 1024, "Unverified fixture journal path");
    const history = fs.readFileSync(journal, "utf8");
    check(secretFree(history) && history.includes(PROMPTS.read) && history.includes(PROMPTS.write) && history.includes(REPLIES["write-result"]), "Missing or unsafe native journal");

    client = new Client("approved_file_read_write", session);
    const resumed = await client.connect();
    check(resumed.sessionFile === initial.sessionFile && JSON.stringify(await client.call("get_messages")).includes(PROMPTS.write), "Native history not restored");
    await client.prompt("restart");
    check((await client.call("get_last_assistant_text")).text.includes(REPLIES.restart), "Restored history SSE reply not observed");
    await client.stop(); client = undefined;
    fixture.verify();
    check(proxyAttempts === 0, "Unexpected proxy attempt, no request forwarded");
    check(fs.readFileSync(path.join(project, "source.txt"), "utf8") === SOURCE_TEXT &&
      fs.readFileSync(path.join(project, "written.txt"), "utf8") === APPROVED_TEXT &&
      !fs.existsSync(path.join(project, "denied.txt")) && !fs.existsSync(path.join(project, "never-shell.txt")), "Unexpected final fixture filesystem");
    check(await Bun.secrets.get(stock) === null && await Bun.secrets.get(slot) === master, "Unexpected vault value change");
    scanFixture(root, allSecrets);
    console.log("PASS vendor-compatible " + vendor.name + " synthetic explicit endpoint: " + vendor.path +
      "; exact model/auth/SSE; approved read/write; deny; restart; zero directory/proxy attempts; requests=" + JSON.stringify(fixture.stats.accepted));
    console.log("Observed native event types (names only, " + vendor.name + "): " + JSON.stringify([...rpcEvents].sort()));
  } finally {
    try {
      if (client) await client.stop();
    } finally {
      server.stop(true); proxy.stop(true);
      if (attempted) {
        const current = await Bun.secrets.get(slot);
        if (current !== null) {
          check(master !== null && current === master, "Unexpected vault value; refusing to delete unknown value");
          await Bun.secrets.delete(slot);
          check(await Bun.secrets.get(slot) === null, "Owned synthetic slot cleanup failed");
        }
      }
      check(await Bun.secrets.get(stock) === null, "Stock vault unexpectedly changed");
    }
  }
}

try {
  check(await Bun.secrets.get(stock) === null, "Hosted stock slot must be absent");
  for (const vendor of VENDORS) await testVendor(vendor);
  for (const slot of ownedSlots) check(await Bun.secrets.get(slot) === null, "Owned test slot cleanup not verified");
  scanFixture(root, allSecrets);
  console.log("PASS: all 3 OpenAI-compatible vendor-route scenarios on exact bundled native executable; synthetic endpoints only, no real providers or keys.");
} finally {
  fs.rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}
