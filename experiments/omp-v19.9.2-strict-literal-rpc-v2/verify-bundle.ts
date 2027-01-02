/** Check actual PE payload and exact official addon frame, not just filename. */
import { createHash } from "node:crypto";
const [exePath, nativePath] = process.argv.slice(2);
if (!exePath || !nativePath) throw new Error("Usage: bun verify-bundle.ts EXE NATIVE_NODE");
const sha256 = (bytes: Uint8Array) => createHash("sha256").update(bytes).digest("hex");
const exe = Buffer.from(await Bun.file(exePath).arrayBuffer());
const native = Buffer.from(await Bun.file(nativePath).arrayBuffer());
if (sha256(native) !== "08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f") throw new Error("unexpected native addon");
if (exe.length < 1024 || exe[0] !== 0x4d || exe[1] !== 0x5a) throw new Error("not an MZ executable");
const pe = exe.readUInt32LE(0x3c);
if (exe.readUInt32LE(pe) !== 0x4550 || exe.readUInt16LE(pe + 4) !== 0x8664) throw new Error("not Windows x86-64 PE");
const sections = exe.readUInt16LE(pe + 6);
const optional = pe + 24;
if (exe.readUInt16LE(optional) !== 0x20b) throw new Error("not PE32+");
const table = optional + exe.readUInt16LE(pe + 20);
const last = table + (sections - 1) * 40;
const name = exe.subarray(last, last + 8).toString("ascii").replace(/\0+$/, "");
const raw = exe.readUInt32LE(last + 20);
const rawSize = exe.readUInt32LE(last + 16);
if (name !== ".bun" || raw + rawSize !== exe.length) throw new Error("missing final standalone Bun payload");
const frame = Buffer.from(await Bun.zstdCompress(native, { level: 19 }));
const position = exe.indexOf(frame, raw);
if (position < raw || position + frame.length > raw + rawSize) throw new Error("exact compressed native bytes not embedded");
for (const marker of [
  "Strict local API-key import from stdin or fresh database bootstrap",
  "Existing OS-vault master key unavailable or changed",
  "Encrypted API key imported; no credential migration was performed",
  "Fresh empty encrypted-ready credential database initialized",
  "A verified fresh, empty, non-redirected selected profile is required",
  "sealed credential required",
  "Strict Studio profile refused; no plaintext fallback, migration or recovery permitted.",
  "Command unavailable in strict Studio no-tools RPC",
  "Strict Studio refuses sending a stored credential as a message",
  "No matching strict file approval",
  ".omp-strict-stage-",
  "studio_strict_status",
  "ready_for_encrypted_import",
  "approved_file_read_write",
  "studioStrict",
  "Strict Studio refused network request outside configured model endpoint",
  "Strict dedicated OS vault creation refused; no fallback or automatic cleanup",
  "dedicated_os_vault_verified",
  "Strict Studio response stream refused",
  "Configured model endpoint returned HTTP ",
  "Strict Studio supports RPC only; print refused",
  "Configured model returned no assistant output; strict automatic retry disabled.",
  "Encrypted import refused: the API key appears in public model route fields.",
  "Strict project path refused.",
  "studio-strict-utf8-read-v1",
  "studio-strict-literal-edit-v1",
  "Strict literal edit requires Approve Once.",
]) {
  if (exe.indexOf(Buffer.from(marker), raw) < raw) throw new Error("patched strict-import code marker missing");
}
console.log(JSON.stringify({ architecture: "PE32+ x86-64", upstreamSha:"7b1cdd452dae9650787ed1a42058ea1ee646d643", patchSha256:"bea03cb0b561e83565d4e26126f5d5a6e65b846f1e9c34511c81e34b4b8f5dde", bunVersion:"1.5.0", lockSha256:"abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf", compilerTemplateSha256:"19c7f6a954e07af88d7bd7dbdbef6fc8f77a361a2dbd0d11d96f45cb45d0734e", target:"win32-x64", workflowCommit:process.env.GITHUB_SHA??null, workflowRun:process.env.GITHUB_RUN_ID??null, sections, payload: ".bun", exeBytes: exe.length, exeSha256: sha256(exe), nativeSha256: sha256(native), embeddedNativeFrameSha256: sha256(frame), embeddedNativeFrameBytes: frame.length, patchMarkers: 27 }, null, 2));
