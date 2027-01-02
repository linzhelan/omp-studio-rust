/** Actual unsigned marker27 candidate native exact edit GUI. Hosted disposable runner ONLY.
 * The verified unsigned CI binary is a test fixture, never an approved product
 * pin. No user account/vault, no production configuration or real model calls.
 * Actual native dedicated per-profile slot creation; never provision stock.
 * Observe and clean only the test-owned native value.
 */
import * as fs from "node:fs";
import * as path from "node:path";
import { createHash, randomUUID } from "node:crypto";
const check=(condition:unknown,label:string)=>{if(!condition)throw new Error(label);};
const env=process.env;
check(process.platform==="win32"&&env.RUNNER_OS==="Windows"&&env.GITHUB_ACTIONS==="true"&&
  env.RUNNER_ENVIRONMENT==="github-hosted"&&env.STUDIO_DISPOSABLE_HOSTED_PROBE==="1",
  "Explicit disposable hosted Windows runner required");
const [assetArg,evidenceArg,testArg,mode]=process.argv.slice(2);
check(mode==="v3-edit-ui"&&assetArg&&evidenceArg&&testArg,"Explicit marker27 exact edit fixture required");
const sessionFlow=true;
const temp=fs.realpathSync(env.RUNNER_TEMP!), workspace=fs.realpathSync(env.GITHUB_WORKSPACE!);
const exe=fs.realpathSync(assetArg!), evidencePath=fs.realpathSync(evidenceArg!), test=fs.realpathSync(testArg!);
const within=(root:string,file:string)=>{const relative=path.relative(root,file);return relative!==""&&!path.isAbsolute(relative)&&relative.split(path.sep)[0]!=="..";};
check(within(temp,exe)&&within(temp,evidencePath)&&within(workspace,test),"Only hosted runner candidate and tracked Studio build allowed");
const expected={
  sha:"043b83e2563972deb9106b0ab364f3c0f239de2589901e51ef8b7dcfef7220ae",
  size:394761216,
  commit:"36ccb299434ee461fa3a13d80471ec1be97802bd",
  workflow:"53272813521",upstream:"7b1cdd452dae9650787ed1a42058ea1ee646d643",
  patch:"bea03cb0b561e83565d4e26126f5d5a6e65b846f1e9c34511c81e34b4b8f5dde",patchMarkers:27
};
const evidence=JSON.parse(fs.readFileSync(evidencePath,"utf8"));
check(evidence.workflowCommit===expected.commit&&String(evidence.workflowRun)===expected.workflow&&
      evidence.upstreamSha===expected.upstream&&evidence.patchSha256===expected.patch&&
      evidence.exeSha256===expected.sha&&evidence.exeBytes===expected.size&&
      evidence.nativeSha256==="08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f"&&
      evidence.target==="win32-x64"&&evidence.patchMarkers===expected.patchMarkers&&evidence.bunVersion==="1.5.0",
      "Unexpected candidate build evidence");
async function digest(file:string){const h=createHash("sha256");for await(const chunk of Bun.file(file).stream())h.update(chunk);return h.digest("hex");}
check(fs.statSync(exe).size===expected.size&&await digest(exe)===expected.sha,"Candidate fingerprint mismatch");
const stockSlot={service:"sh.omp.agent",name:"credential-key"};
let slot:{service:string,name:string}|undefined;
let master:string|undefined;
const fake="synthetic-bundled-adapter-key-not-real";
const root=fs.mkdtempSync(path.join(temp,"omp-adapter-hosted-"));
const studio=path.join(root,"studio"),project=path.join(root,"project"),home=path.join(root,"fixture-home");
for(const name of [studio,project,home,...["config","data","tmp","natives"].map(n=>path.join(root,n))])fs.mkdirSync(name,{mode:0o700});
// Rust Manager::install_verified must create the dedicated runtime copy itself.
fs.writeFileSync(path.join(project,"source.txt"),"Bundled fixture source.");
const editBefore="\uFEFFphase16 old\r\nsecond\r\n",editAfter="\uFEFFphase16 new\r\nsecond\r\n";
const hashText=(value:string)=>createHash("sha256").update(value,"utf8").digest("hex");
fs.writeFileSync(path.join(project,"edit.txt"),editBefore,"utf8");
let attempted=false, revoked=false, registered=false, verified=false;
const requests:string[]=[];
const secretFree=(s:string)=>(!master||!s.includes(master))&&!s.includes(fake);
let blockedProxyRequests=0, modelDirectoryRequests=0;
const proxy=Bun.serve({hostname:"127.0.0.1",port:0,fetch:()=>{blockedProxyRequests++;return new Response("Non-loopback proxy refused",{status:403});}});
const server=Bun.serve({hostname:"127.0.0.1",port:0,async fetch(req){
  const route = new URL(req.url).pathname;
  if(route==="/fixture/expect-profile"&&req.method==="POST"){
    check(attempted&&!registered&&!slot&&!master,"Unexpected repeated profile registration");
    const id=await req.text();
    check(/^[a-f0-9]{64}$/.test(id),"Invalid public test profile identity");
    const proposed={service:"sh.omp.studio.strict",name:"profile-v2:"+id};
    check(await Bun.secrets.get(proposed)===null,"Dedicated test slot already exists");
    check(await Bun.secrets.get(stockSlot)===null,"Stock slot occupied; refusing fixture");
    slot=proposed;registered=true;
    return new Response("registered");
  }
  if(route==="/fixture/verify-master"&&req.method==="POST"){
    check(registered&&!verified&&!!slot&&!master,"Unexpected repeated master verification");
    const observed=await Bun.secrets.get(slot!);
    check(typeof observed==="string"&&observed.length===44&&Buffer.from(observed,"base64").length===32&&Buffer.from(observed,"base64").toString("base64")===observed&&await Bun.secrets.get(slot!)===observed,"Native dedicated master not live");
    master=observed!;
    check(await Bun.secrets.get(stockSlot)===null,"Native touched stock slot");
    verified=true;
    return new Response("verified");
  }
  if(route==="/fixture/revoke"&&req.method==="POST"){
    check(attempted&&verified&&!revoked&&!!slot&&!!master&&await Bun.secrets.get(slot!)===master,"Refusing to remove unowned slot");
    await Bun.secrets.delete(slot!);
    check(await Bun.secrets.get(slot!)===null,"Synthetic vault loss not verified");revoked=true;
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
      !secretFree(bodyText)||!body.stream||tools!=="read,strict_edit,write"){
    requests.push("rejected");return Response.json({error:{message:"Bundled adapter fixture rejected request"}},{status:400});
  }
  let reply="Bundled adapter text.",kind:string|undefined,args:Record<string,string>|undefined;
  if(last?.role==="tool"){
    requests.push("result");
    reply=JSON.stringify(last.content).includes("Bundled fixture source.")?"Bundled adapter read.":"Bundled adapter tool result.";
  }else{
    const msg=JSON.stringify(last?.content??"");
    if(msg.includes("ADAPTER_EDIT_READ")){requests.push("edit-read");kind="read";args={path:"edit.txt"};}
    else if(msg.includes("ADAPTER_EDIT_DENY")){requests.push("edit-deny");kind="strict_edit";args={path:"edit.txt",expected_sha256:hashText(editBefore),old_text:"phase16 old",new_text:"phase16 new"};}
    else if(msg.includes("ADAPTER_EDIT_STALE")){requests.push("edit-stale");kind="strict_edit";args={path:"edit.txt",expected_sha256:"0".repeat(64),old_text:"phase16 old",new_text:"phase16 new"};}
    else if(msg.includes("ADAPTER_EDIT_APPROVE")){requests.push("edit-approve");kind="strict_edit";args={path:"edit.txt",expected_sha256:hashText(editBefore),old_text:"phase16 old",new_text:"phase16 new"};}
    else if(msg.includes("ADAPTER_READ")){requests.push("read");kind="read";args={path:"source.txt"};}
    else if(msg.includes("ADAPTER_DENY")){requests.push("deny");kind="write";args={path:"denied.txt",content:"Must not write denied."};}
    else if(msg.includes("ADAPTER_WRITE")){requests.push("write");kind="write";args={path:"written.txt",content:"Bundled adapter write.\n"};}
    else if(msg.includes("ADAPTER_LOSS")){requests.push("loss");kind="write";args={path:"lost.txt",content:"Never write after vault loss."};}
    else if(msg.includes("ADAPTER_TEXT")){requests.push("text");}
    else if(msg.includes("ADAPTER_EMPTY")){
      requests.push("empty");
      const base={id:"chatcmpl-"+randomUUID(),object:"chat.completion.chunk",created:0,model:"test"};
      const chunks=[{...base,choices:[{index:0,delta:{role:"assistant"},finish_reason:null}]},
        {...base,choices:[{index:0,delta:{},finish_reason:"stop"}]},
        {...base,choices:[],usage:{prompt_tokens:10,completion_tokens:0,total_tokens:10}}];
      const payload=chunks.map(x=>"data: "+JSON.stringify(x)+"\n\n").join("")+"data: [DONE]\n\n";
      return new Response(payload,{headers:{"content-type":"text/event-stream","content-length":String(Buffer.byteLength(payload)),"connection":"close"}});
    }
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
    PI_NATIVES_DIR:path.join(root,"natives"),PI_CODING_AGENT_DIR:undefined,
    PI_PROXY:proxy.url.origin,HTTP_PROXY:proxy.url.origin,HTTPS_PROXY:proxy.url.origin,
    ALL_PROXY:proxy.url.origin,NO_PROXY:"127.0.0.1,localhost"};
  check(Object.values(e).every(v=>v===undefined||secretFree(v)),"Credential in child environment");
  return e;
}
function scan(){
  check(!!master,"Dedicated synthetic key not verified");
  let total=0;const needles=[Buffer.from(fake),Buffer.from(master!)];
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
  check(await Bun.secrets.get(stockSlot)===null,"Hosted stock slot not empty; no write attempted");
  attempted=true;
  const childEnv={...sterile(),GITHUB_ACTIONS:"true",RUNNER_ENVIRONMENT:"github-hosted",RUNNER_OS:"Windows",
    STUDIO_DISPOSABLE_HOSTED_PROBE:"1",RUNNER_TEMP:temp,
    OMP_STRICT_FIXTURE_ROOT:root,OMP_STRICT_FIXTURE_RELEASE_FILE:exe,OMP_STRICT_FIXTURE_SHA:expected.sha,OMP_STRICT_FIXTURE_BYTES:String(expected.size),
    OMP_STRICT_FIXTURE_PORT:String(server.port),OMP_STRICT_FIXTURE_PROXY_PORT:String(proxy.port),
    // Do not let the test process inherit the provisioning profile either.
    PI_CODING_AGENT_DIR:undefined};
  check(Object.values(childEnv).every(v=>v===undefined||secretFree(v)),"Credential in test environment");
  const proof=path.join(workspace,"strict-gui-proof");
  const script=fs.realpathSync(path.join(workspace,"scripts","strict-gui-v3-edit-windows-click.ps1"));
  check(within(workspace,script),"GUI click script must be tracked workspace file");
  check(!fs.existsSync(proof),"Expected a fresh GUI proof output directory");
  const actualTest="settings::strict_gui::tests::native_windows_v3_edit_fixture";
  const child=Bun.spawn([test,"--ignored","--exact",actualTest,"--nocapture","--test-threads=1"],
    {cwd:project,env:childEnv,stdin:"ignore",stdout:"pipe",stderr:"pipe"});
  const automation=Bun.spawn(["pwsh.exe","-NoProfile","-NonInteractive","-Sta","-File",script,
    "-StudioPid",String(child.pid),"-FixtureRoot",root,"-ReleaseFile",exe,
    "-FixturePort",String(server.port),"-ProofDir",proof,...(sessionFlow?["-SessionFlow","-DownloadFlow"]:[])],
    {cwd:workspace,env:childEnv,stdin:"ignore",stdout:"pipe",stderr:"pipe"});
  const timer=setTimeout(()=>{automation.kill();child.kill();},sessionFlow?1200000:600000);
  const childOutput=Promise.all([child.exited,new Response(child.stdout).text(),new Response(child.stderr).text()]);
  try{
    const [automationCode,automationOut,automationErr]=await Promise.all([automation.exited,new Response(automation.stdout).text(),new Response(automation.stderr).text()]);
    check(automationOut.length+automationErr.length<1024*1024&&secretFree(automationOut)&&secretFree(automationErr),"GUI automation output unsafe; withheld");
    console.log(automationOut);if(automationErr)console.error(automationErr);
    if(automationCode!==0)child.kill();
    const [code,out,err]=await childOutput;
    check(out.length+err.length<1024*1024&&secretFree(out)&&secretFree(err),"Native GUI test output unsafe; withheld");
    console.log(out);if(err)console.error(err);
    check(automationOut.includes("Native v3 download receipt hash verified before separate install"),"Direct download receipt/separate install assertion missing");
    check(automationCode===0&&automationOut.includes(sessionFlow?"ACTUAL WINDOWS GUI SESSION FLOW VERIFIED":"ACTUAL WINDOWS GUI CLICK FLOW VERIFIED")&&code===0&&out.includes("1 passed; 0 failed"),"Actual native Windows GUI test did not pass");
  }finally{clearTimeout(timer);if(automation.exitCode===null)automation.kill();if(child.exitCode===null)child.kill();}
  check(registered&&verified&&revoked&&!requests.includes("rejected")&&await Bun.secrets.get(stockSlot)===null,"Native dedicated vault creation/loss or stock-slot boundary failed");
  check(blockedProxyRequests===0&&modelDirectoryRequests===0,"Unexpected model directory/egress request");
  if(sessionFlow){
    for(const label of ["text","empty","read","deny","write","loss"])check(requests.filter(x=>x===label).length===1,"Explicit synthetic session task missing or replayed");
    check(requests.filter(x=>x==="result").length>=2,"Expected file results missing");
    check(requests.filter(x=>x==="edit-read").length===3&&["edit-deny","edit-stale","edit-approve"].every(x=>requests.filter(v=>v===x).length===1),"Exact edit request sequence missing or repeated");
    check(fs.readFileSync(path.join(project,"edit.txt")).equals(Buffer.from(editAfter,"utf8")),"Exact edited raw file bytes mismatch");
    check(!fs.existsSync(path.join(project,"lost.txt"))&&!fs.existsSync(path.join(project,"denied.txt")),"Unapproved file changed");
    check(fs.readFileSync(path.join(project,"written.txt"),"utf8")==="Bundled adapter write.\n","Approved file data mismatch");
  }else check(requests.length===0,"Model request during strict setup");
  check(fs.existsSync(path.join(studio,"strict-managed-v3","profiles"))&&!fs.existsSync(path.join(studio,"strict-managed-v2")),"v3 fixture profile scope mismatch or v2 mutation");
  scan();
  fs.writeFileSync(path.join(proof,"summary.json"),JSON.stringify({
    candidateWindowsSha256:expected.sha,
    actualNativeGui:true,actualCandidateArtifactVerified:true,actualFixtureOnlyInstall:true,actualNativeExplicitInstaller:true,actualVerifiedPublicDirectDownload:true,actualIndependentReceiptHash:true,actualNoManagedScopeBeforeSeparateInstall:true,actualModeSpecificChooserReuse:true,actualStrictImport:true,
    actualDedicatedVaultCreation:true, stockSlotInitiallyAndFinallyEmpty:true,
    vaultLossRefused:true, noStockReplacement:true, modelRequests:requests.length,
    modelDirectoryRequests, blockedProxyRequests, syntheticCredentialScan:"no persisted fake/master",
    realUserCredentials:false, productionGate:false, restrictedSession:sessionFlow, oneEmptyRequestNoRetry:true, actualExactEditReview:true,exactEditBeforeSha256:hashText(editBefore),exactEditAfterSha256:hashText(editAfter)
  },null,2));
  console.log("BUNDLED V3 EXACT EDIT GUI VERIFIED: exact unsigned marker27 PE fixture, dedicated per-profile vault, masked import, complete one-time before/after approval, deny/stale/success, vault refusal and no stock changes.");
}finally{
  try{
    if(attempted&&slot&&master){
      const current=await Bun.secrets.get(slot);
      if(current===master){await Bun.secrets.delete(slot);check(await Bun.secrets.get(slot)===null,"Owned synthetic slot cleanup failed");}
      else check(current===null,"Unexpected slot changed; refusing unowned cleanup");
    } // retain uncertain unknown slot until disposable runner destruction
    check(await Bun.secrets.get(stockSlot)===null,"Stock slot changed; never delete or repair it");
  }finally{
    server.stop(true);proxy.stop(true);fs.rmSync(root,{recursive:true,force:true});
  }
}

