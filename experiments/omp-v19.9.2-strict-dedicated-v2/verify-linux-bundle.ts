/** Exact Linux ELF/native payload marker/unsigned build fingerprint. */
import { createHash } from "node:crypto";
const [exePath,nativePath]=process.argv.slice(2);
if(!exePath||!nativePath)throw new Error("Usage: bun verify-linux-bundle.ts EXE NATIVE");
const sha=(data:Uint8Array)=>createHash("sha256").update(data).digest("hex");
const exe=Buffer.from(await Bun.file(exePath).arrayBuffer()),native=Buffer.from(await Bun.file(nativePath).arrayBuffer());
if(sha(native)!=="2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b")throw new Error("Unexpected official native addon");
if(exe.toString("hex",0,4)!=="7f454c46"||exe[4]!==2||exe[5]!==1||exe.readUInt16LE(18)!==62)throw new Error("Not Linux ELF x86-64");
const frame=Buffer.from(await Bun.zstdCompress(native,{level:19}));
if(exe.indexOf(frame)<0)throw new Error("Exact native addon frame missing");
const markers=["Strict local API-key import from stdin or fresh database bootstrap","Existing OS-vault master key unavailable or changed","Encrypted API key imported; no credential migration was performed","Fresh empty encrypted-ready credential database initialized","A verified fresh, empty, non-redirected selected profile is required","sealed credential required","Strict Studio profile refused; no plaintext fallback, migration or recovery permitted.","Command unavailable in strict Studio no-tools RPC","Strict Studio refuses sending a stored credential as a message","No matching strict file approval",".omp-strict-stage-","studio_strict_status","ready_for_encrypted_import","approved_file_read_write","studioStrict","Strict Studio refused network request outside configured model endpoint","Strict dedicated OS vault creation refused; no fallback or automatic cleanup","dedicated_os_vault_verified"];
for(const m of markers)if(exe.indexOf(Buffer.from(m))<0)throw new Error("Missing expected strict patch marker: "+m);
console.log(JSON.stringify({architecture:"ELF x86-64",upstreamSha:"7b1cdd452dae9650787ed1a42058ea1ee646d643",patchSha256:"0ccb91931d196c87c2a94fdb58912a3d27847859a42adc1779101f1387e954bb",bunVersion:"1.5.0",lockSha256:"abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf",compilerTemplateSha256:"323303f7f3d43ff465f76d452a6a3a4a95c1493f76a4441b3f819f9a4e197f63",target:"linux-x64",workflowCommit:process.env.GITHUB_SHA??null,workflowRun:process.env.GITHUB_RUN_ID??null,exeBytes:exe.length,exeSha256:sha(exe),nativeSha256:sha(native),embeddedNativeFrameSha256:sha(frame),embeddedNativeFrameBytes:frame.length,patchMarkers:markers.length},null,2));
