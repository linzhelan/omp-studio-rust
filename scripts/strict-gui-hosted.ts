/** Actual Windows reviewed release install + strict masked GUI E2E. Hosted disposable runner ONLY.
 * The verified unsigned CI binary is a test fixture, never an approved product
 * pin. No user account/vault, no production configuration or real model calls.
 * Provision a synthetic master only in an initially empty official slot; clean
 * up only that exact owned value. Follows the Phase10 native proof harness.
 */
import * as fs from "node:fs";
import * as path from "node:path";
import { createHash, randomBytes, randomUUID } from "node:crypto";
const check=(condition:unknown,label:string)=>{if(!condition)throw new Error(label);};
const env=process.env;
check(process.platform==="win32"&&env.RUNNER_OS==="Windows"&&env.GITHUB_ACTIONS==="true"&&
  env.RUNNER_ENVIRONMENT==="github-hosted"&&env.STUDIO_DISPOSABLE_HOSTED_PROBE==="1",
  "Explicit disposable hosted Windows runner required");
const [assetArg,evidenceArg,testArg,pinArg,mode]=process.argv.slice(2);
check(mode===undefined||mode==='session-ui',"Unsupported exact hosted test mode");
const sessionFlow=mode==='session-ui';
check(assetArg&&evidenceArg&&testArg&&pinArg,"Missing verified artifact, committed test pin, or Studio executable");
const temp=fs.realpathSync(env.RUNNER_TEMP!), workspace=fs.realpathSync(env.GITHUB_WORKSPACE!);
const exe=fs.realpathSync(assetArg!), evidencePath=fs.realpathSync(evidenceArg!), test=fs.realpathSync(testArg!), pinPath=fs.realpathSync(pinArg!);
const within=(root:string,file:string)=>{const relative=path.relative(root,file);return relative!==""&&!path.isAbsolute(relative)&&relative.split(path.sep)[0]!=="..";};
check(within(temp,exe)&&within(temp,evidencePath)&&within(workspace,test)&&within(workspace,pinPath),"Only this runner's artifact, build and tracked test pin allowed");
// These values are a provenance-pinned, verified experimental artifact test
// input, not a production pin or signature decision. No moving/latest tag.
const expected=JSON.parse(fs.readFileSync(pinPath,"utf8"));
check(Object.keys(expected).length===12&&expected.upstream==="7b1cdd452dae9650787ed1a42058ea1ee646d643"&&
  /^[a-f0-9]{64}$/.test(expected.sha)&&/^[a-f0-9]{64}$/.test(expected.patch)&&
  /^[a-f0-9]{40}$/.test(expected.commit)&&/^[0-9]+$/.test(expected.workflow)&&
  /^[0-9]+$/.test(expected.positiveJob)&&/^[0-9]+$/.test(expected.linuxPositiveJob)&&
  /^[0-9]+$/.test(expected.artifactId)&&/^sha256:[a-f0-9]{64}$/.test(expected.artifactDigest)&&
  /^experimental-strict-[a-z0-9-]+-omp-windows-x64-no-release$/.test(expected.artifactName)&&
  /^phase[0-9]+-[a-z0-9-]+$/.test(expected.branch)&&
  Number.isSafeInteger(expected.size)&&expected.size>1024*1024,
  "Expected committed positively verified experimental artifact pin");
const evidence=JSON.parse(fs.readFileSync(evidencePath,"utf8"));
check(evidence.workflowCommit===expected.commit&&String(evidence.workflowRun)===expected.workflow&&
      evidence.upstreamSha===expected.upstream&&evidence.patchSha256===expected.patch&&
      evidence.exeSha256===expected.sha&&evidence.exeBytes===expected.size&&
      evidence.target==="win32-x64"&&evidence.patchMarkers===16&&evidence.bunVersion==="1.5.0",
      "Unexpected artifact build evidence");
async function digest(file:string){const h=createHash("sha256");for await(const chunk of Bun.file(file).stream())h.update(chunk);return h.digest("hex");}
check(fs.statSync(exe).size===expected.size&&await digest(exe)===expected.sha,"Artifact fingerprint mismatch");
const slot={service:"sh.omp.agent",name:"credential-key"};
const master=randomBytes(32).toString("base64");
const fake="synthetic-bundled-adapter-key-not-real";
const root=fs.mkdtempSync(path.join(temp,"omp-adapter-hosted-"));
const studio=path.join(root,"studio"),project=path.join(root,"project"),provision=path.join(root,"stock-provision"),home=path.join(root,"provision-home");
for(const name of [studio,project,provision,home,...["config","data","tmp","natives"].map(n=>path.join(root,n))])fs.mkdirSync(name,{mode:0o700});
// Rust Manager::install_verified must create the dedicated runtime copy itself.
fs.writeFileSync(path.join(project,"source.txt"),"Bundled fixture source.");
let attempted=false, revoked=false;
const requests:string[]=[];
const secretFree=(s:string)=>!s.includes(master)&&!s.includes(fake);
let blockedProxyRequests=0, modelDirectoryRequests=0;
const proxy=Bun.serve({hostname:"127.0.0.1",port:0,fetch:()=>{blockedProxyRequests++;return new Response("Non-loopback proxy refused",{status:403});}});
const server=Bun.serve({hostname:"127.0.0.1",port:0,async fetch(req){
  const route = new URL(req.url).pathname;
  if(route==="/fixture/revoke"&&req.method==="POST"){
    check(attempted&&!revoked&&await Bun.secrets.get(slot)===master,"Refusing to remove unowned slot");
    await Bun.secrets.delete(slot);
    check(await Bun.secrets.get(slot)===null,"Synthetic vault loss not verified");revoked=true;
    return new Response("revoked");
  }
  if(route.endsWith("/models")&&(req.method==="GET"||req.method==="HEAD")){
    modelDirectoryRequests++;
    return req.method==="HEAD"?new Response(null):Response.json({object:"list",data:[{id:"test",object:"model",owned_by:"studio"}]});
  }
  if(route!=="/v1/chat/completions"||req.method!=="POST"){return new Response("No such fixture route",{status:404});}
  const body=await req.json() as Record<string,any>;
  const last=(body.messages??[]).at(-1),bodyText=JSON.stringify(body);
  const tools=(body.tools??[]).map((t:any)=>t.function?.name).sort().join(",");
  if(revoked||body.model!=="test"||req.headers.get("authorization")!=="Bearer "+fake||
      !secretFree(bodyText)||!body.stream||tools!=="read,write"){
    requests.push("rejected");return Response.json({error:{message:"Bundled adapter fixture rejected request"}},{status:400});
  }
  let reply="Bundled adapter text.",kind:string|undefined,args:Record<string,string>|undefined;
  if(last?.role==="tool"){
    requests.push("result");
    reply=JSON.stringify(last.content).includes("Bundled fixture source.")?"Bundled adapter read.":"Bundled adapter tool result.";
  }else{
    const msg=JSON.stringify(last?.content??"");
    if(msg.includes("ADAPTER_READ")){requests.push("read");kind="read";args={path:"source.txt"};}
    else if(msg.includes("ADAPTER_DENY")){requests.push("deny");kind="write";args={path:"denied.txt",content:"Must not write denied."};}
    else if(msg.includes("ADAPTER_WRITE")){requests.push("write");kind="write";args={path:"written.txt",content:"Bundled adapter write.\n"};}
    else if(msg.includes("ADAPTER_LOSS")){requests.push("loss");kind="write";args={path:"lost.txt",content:"Never write after vault loss."};}
    else if(msg.includes("ADAPTER_TEXT")){requests.push("text");}
    else {requests.push("rejected");return new Response("Unexpected prompt",{status:400});}
  }
  const base={id:"chatcmpl-"+randomUUID(),object:"chat.completion.chunk",created:0,model:"test"};
  const delta=kind?{role:"assistant",tool_calls:[{index:0,id:"call_"+randomUUID(),type:"function",function:{name:kind,arguments:JSON.stringify(args)}}]}:{role:"assistant",content:reply};
  const chunks=[{...base,choices:[{index:0,delta,finish_reason:null}]},
    {...base,choices:[{index:0,delta:{},finish_reason:kind?"tool_calls":"stop"}]},
    {...base,choices:[],usage:{prompt_tokens:10,completion_tokens:5,total_tokens:15}}];
  const payload=chunks.map(x=>"data: "+JSON.stringify(x)+"\n\n").join("")+"data: [DONE]\n\n";
  return new Response(payload,{headers:{"content-type":"text/event-stream","content-length":String(Buffer.byteLength(payload)),"connection":"close"}});
}});
function sterile():Record<string,string|undefined>{
  const e={PATH:env.PATH,SystemRoot:env.SystemRoot,WINDIR:env.WINDIR,ComSpec:env.ComSpec,PATHEXT:env.PATHEXT,
    HOME:home,USERPROFILE:home,APPDATA:path.join(root,"config"),LOCALAPPDATA:path.join(root,"data"),
    XDG_CONFIG_HOME:path.join(root,"config"),XDG_DATA_HOME:path.join(root,"data"),
    TMPDIR:path.join(root,"tmp"),TMP:path.join(root,"tmp"),TEMP:path.join(root,"tmp"),
    PI_NATIVES_DIR:path.join(root,"natives"),PI_CODING_AGENT_DIR:provision,
    PI_PROXY:proxy.url.origin,HTTP_PROXY:proxy.url.origin,HTTPS_PROXY:proxy.url.origin,
    ALL_PROXY:proxy.url.origin,NO_PROXY:"127.0.0.1,localhost"};
  check(Object.values(e).every(v=>v===undefined||secretFree(v)),"Credential in child environment");
  return e;
}
async function provisionVault(){
  const child=Bun.spawn([exe,"auth","key","-"],{cwd:provision,env:sterile(),stdin:"pipe",stdout:"pipe",stderr:"pipe"});
  const timer=setTimeout(()=>child.kill(),30000);
  try {
    child.stdin.write(master+"\n");child.stdin.end();
    const [code,out,err]=await Promise.all([child.exited,new Response(child.stdout).text(),new Response(child.stderr).text()]);
    check(code===0&&out.length+err.length<65536&&secretFree(out)&&secretFree(err),"Synthetic master provisioning failed; output withheld");
  } finally{clearTimeout(timer);}
}
function scan(){
  let total=0;const needles=[Buffer.from(fake),Buffer.from(master)];
  for(const name of fs.readdirSync(root,{recursive:true}) as string[]){
    const full=path.join(root,name),st=fs.lstatSync(full);
    if(st.isSymbolicLink())throw new Error("Unexpected fixture symlink");
    if(!st.isFile())continue;
    total+=st.size;check(total<=1024*1024*1024,"Fixture scan bound exceeded");
    const fd=fs.openSync(full,"r");let carry=Buffer.alloc(0),n:number;const buf=Buffer.alloc(1024*1024);
    try{while((n=fs.readSync(fd,buf,0,buf.length,null))>0){const data=Buffer.concat([carry,buf.subarray(0,n)]);check(!needles.some(k=>data.includes(k)),"Synthetic credential persisted in fixture file");carry=data.subarray(Math.max(0,data.length-128));}}
    finally{fs.closeSync(fd);}
  }
}
try{
  // Never run on a user's normal OS. Refuse an occupied slot before writes.
  check(await Bun.secrets.get(slot)===null,"Hosted fixture slot not empty; no write attempted");
  attempted=true;
  await provisionVault();
  check(await Bun.secrets.get(slot)===master&&await Bun.secrets.get(slot)===master,"Provisioned synthetic vault master not verified");
  const childEnv={...sterile(),GITHUB_ACTIONS:"true",RUNNER_ENVIRONMENT:"github-hosted",RUNNER_OS:"Windows",
    STUDIO_DISPOSABLE_HOSTED_PROBE:"1",RUNNER_TEMP:temp,
    OMP_STRICT_FIXTURE_ROOT:root,OMP_STRICT_FIXTURE_RELEASE_FILE:exe,OMP_STRICT_FIXTURE_SHA:expected.sha,OMP_STRICT_FIXTURE_BYTES:String(expected.size),
    OMP_STRICT_FIXTURE_PORT:String(server.port),OMP_STRICT_FIXTURE_PROXY_PORT:String(proxy.port),
    // Do not let the test process inherit the provisioning profile either.
    PI_CODING_AGENT_DIR:undefined};
  check(Object.values(childEnv).every(v=>v===undefined||secretFree(v)),"Credential in test environment");
  const proof=path.join(workspace,"strict-gui-proof");
  const script=fs.realpathSync(path.join(workspace,"scripts","strict-gui-windows-click.ps1"));
  check(within(workspace,script),"GUI click script must be tracked workspace file");
  check(!fs.existsSync(proof),"Expected a fresh GUI proof output directory");
  const actualTest=sessionFlow?"settings::strict_install_ui::tests::native_windows_strict_install_import_session_fixture":"settings::strict_install_ui::tests::native_windows_strict_install_and_import_fixture";
  const child=Bun.spawn([test,"--ignored","--exact",actualTest,"--nocapture","--test-threads=1"],
    {cwd:project,env:childEnv,stdin:"ignore",stdout:"pipe",stderr:"pipe"});
  const automation=Bun.spawn(["pwsh.exe","-NoProfile","-NonInteractive","-Sta","-File",script,
    "-StudioPid",String(child.pid),"-FixtureRoot",root,"-ReleaseFile",exe,
    "-FixturePort",String(server.port),"-ProofDir",proof,...(sessionFlow?["-SessionFlow"]:[])],
    {cwd:workspace,env:childEnv,stdin:"ignore",stdout:"pipe",stderr:"pipe"});
  const timer=setTimeout(()=>{automation.kill();child.kill();},sessionFlow?960000:600000);
  const childOutput=Promise.all([child.exited,new Response(child.stdout).text(),new Response(child.stderr).text()]);
  try{
    const [automationCode,automationOut,automationErr]=await Promise.all([automation.exited,new Response(automation.stdout).text(),new Response(automation.stderr).text()]);
    check(automationOut.length+automationErr.length<1024*1024&&secretFree(automationOut)&&secretFree(automationErr),"GUI automation output unsafe; withheld");
    console.log(automationOut);if(automationErr)console.error(automationErr);
    if(automationCode!==0)child.kill();
    const [code,out,err]=await childOutput;
    check(out.length+err.length<1024*1024&&secretFree(out)&&secretFree(err),"Native GUI test output unsafe; withheld");
    console.log(out);if(err)console.error(err);
    check(automationCode===0&&automationOut.includes(sessionFlow?"ACTUAL WINDOWS GUI SESSION FLOW VERIFIED":"ACTUAL WINDOWS GUI CLICK FLOW VERIFIED")&&code===0&&out.includes("1 passed; 0 failed"),"Actual native Windows GUI test did not pass");
  }finally{clearTimeout(timer);if(automation.exitCode===null)automation.kill();if(child.exitCode===null)child.kill();}
  check(revoked&&!requests.includes("rejected"),"Synthetic vault loss/refusal missing");
  check(blockedProxyRequests===0&&modelDirectoryRequests===0,"Unexpected model directory/egress request");
  if(sessionFlow){
    for(const label of ["text","read","deny","write","loss"])check(requests.filter(x=>x===label).length===1,"Explicit synthetic session task missing or replayed");
    check(requests.filter(x=>x==="result").length>=2,"Expected file results missing");
    check(!fs.existsSync(path.join(project,"lost.txt"))&&!fs.existsSync(path.join(project,"denied.txt")),"Unapproved file changed");
    check(fs.readFileSync(path.join(project,"written.txt"),"utf8")==="Bundled adapter write.\n","Approved file data mismatch");
  }else check(requests.length===0,"Model request during strict setup");
  scan();
  fs.writeFileSync(path.join(proof,"summary.json"),JSON.stringify({
    releasedWindowsSha256:expected.sha,
    actualNativeGui:true,actualReviewedInstall:true,actualStrictImport:true,
    vaultLossRefused:true, noStockReplacement:true, modelRequests:requests.length,
    modelDirectoryRequests, blockedProxyRequests, syntheticCredentialScan:"no persisted fake/master",
    realUserCredentials:false, productionGate:false, restrictedSession:sessionFlow
  },null,2));
  console.log("BUNDLED STRICT GUI E2E VERIFIED: actual reviewed Windows PE, native install and masked import, synthetic OS vault only, refusal and no persisted credential.");
}finally{
  try{
    if(attempted){
      const current=await Bun.secrets.get(slot);
      if(current===master){await Bun.secrets.delete(slot);check(await Bun.secrets.get(slot)===null,"Owned synthetic slot cleanup failed");}
      else check(current===null,"Unexpected slot changed; refusing unowned cleanup");
    }
  }finally{
    server.stop(true);proxy.stop(true);fs.rmSync(root,{recursive:true,force:true});
  }
}
