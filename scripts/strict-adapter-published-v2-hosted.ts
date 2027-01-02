/** Actual reviewed published Windows v2 dedicated-vault adapter E2E. Hosted disposable runner ONLY.
 * The exact reviewed unsigned published release is install-only, real user
 * run/key gate remains false. No user account/vault, no production configuration or real model calls.
 * Native creates unique dedicated synthetic slot; never provision stock master.
 * Wrapper observes only owned disposable fixture slot, for proof and cleanup.
 */
import * as fs from "node:fs";
import * as path from "node:path";
import { createHash, randomUUID } from "node:crypto";
const check=(condition:unknown,label:string)=>{if(!condition)throw new Error(label);};
const env=process.env;
check(process.platform==="win32"&&env.RUNNER_OS==="Windows"&&env.GITHUB_ACTIONS==="true"&&
  env.RUNNER_ENVIRONMENT==="github-hosted"&&env.STUDIO_DISPOSABLE_HOSTED_PROBE==="1",
  "Explicit disposable hosted Windows runner required");
const [assetArg,evidenceArg,testArg,pinArg]=process.argv.slice(2);
check(assetArg&&evidenceArg&&testArg&&pinArg,"Missing verified artifact, committed test pin, or Studio executable");
const temp=fs.realpathSync(env.RUNNER_TEMP!), workspace=fs.realpathSync(env.GITHUB_WORKSPACE!);
const exe=fs.realpathSync(assetArg!), evidencePath=fs.realpathSync(evidenceArg!), test=fs.realpathSync(testArg!), pinPath=fs.realpathSync(pinArg!);
const within=(root:string,file:string)=>{const relative=path.relative(root,file);return relative!==""&&!path.isAbsolute(relative)&&relative.split(path.sep)[0]!=="..";};
check(within(temp,exe)&&within(temp,evidencePath)&&within(workspace,test)&&within(workspace,pinPath),"Only this runner's artifact, build and tracked test pin allowed");
// These values are a provenance-pinned, verified experimental artifact test
// input, not a production pin or signature decision. No moving/latest tag.
const expected=JSON.parse(fs.readFileSync(pinPath,"utf8"));
check(Object.keys(expected).length===15&&/^[a-f0-9]{40}$/.test(expected.sourceTree)&&expected.capabilityVersion===2&&expected.patchMarkers===23&&expected.upstream==="7b1cdd452dae9650787ed1a42058ea1ee646d643"&&
  /^[a-f0-9]{64}$/.test(expected.sha)&&/^[a-f0-9]{64}$/.test(expected.patch)&&
  /^[a-f0-9]{40}$/.test(expected.commit)&&/^[0-9]+$/.test(expected.workflow)&&
  /^[0-9]+$/.test(expected.positiveJob)&&/^[0-9]+$/.test(expected.linuxPositiveJob)&&
  /^[0-9]+$/.test(expected.artifactId)&&/^sha256:[a-f0-9]{64}$/.test(expected.artifactDigest)&&
  /^experimental-strict-[a-z0-9-]+-omp-windows-x64-no-release$/.test(expected.artifactName)&&
  expected.branch==="phase14-strict-literal-rpc-v2"&&
  Number.isSafeInteger(expected.size)&&expected.size>1024*1024,
  "Expected committed positively verified experimental artifact pin");
const evidence=JSON.parse(fs.readFileSync(evidencePath,"utf8"));
check(evidence.workflowCommit===expected.commit&&String(evidence.workflowRun)===expected.workflow&&
      evidence.upstreamSha===expected.upstream&&evidence.patchSha256===expected.patch&&
      evidence.exeSha256===expected.sha&&evidence.exeBytes===expected.size&&
      evidence.target==="win32-x64"&&evidence.patchMarkers===expected.patchMarkers&&evidence.bunVersion==="1.5.0",
      "Unexpected artifact build evidence");
async function digest(file:string){const h=createHash("sha256");for await(const chunk of Bun.file(file).stream())h.update(chunk);return h.digest("hex");}
check(fs.statSync(exe).size===expected.size&&await digest(exe)===expected.sha,"Artifact fingerprint mismatch");
const stockSlot={service:"sh.omp.agent",name:"credential-key"};
let slot:{service:string,name:string}|undefined;
let master:string|undefined;
const fake="synthetic-bundled-adapter-key-not-real";
const root=fs.mkdtempSync(path.join(temp,"omp-adapter-hosted-"));
const studio=path.join(root,"studio"),project=path.join(root,"project"),home=path.join(root,"fixture-home");
for(const name of [studio,project,home,...["config","data","tmp","natives"].map(n=>path.join(root,n))])fs.mkdirSync(name,{mode:0o700});
// Rust Manager::install_verified must create the dedicated runtime copy itself.
fs.writeFileSync(path.join(project,"source.txt"),"Bundled fixture source.");
let attempted=false, revoked=false, registered=false, verified=false;
const requests:string[]=[];
const secretFree=(s:string)=>(!master||!s.includes(master))&&!s.includes(fake);
let blockedProxyRequests=0;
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
    PI_NATIVES_DIR:path.join(root,"natives"),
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
    OMP_STRICT_FIXTURE_ROOT:root,OMP_STRICT_FIXTURE_RELEASE_FILE:exe,OMP_STRICT_FIXTURE_COMMIT:expected.commit,OMP_STRICT_FIXTURE_SHA:expected.sha,OMP_STRICT_FIXTURE_BYTES:String(expected.size),
    OMP_STRICT_FIXTURE_PORT:String(server.port),OMP_STRICT_FIXTURE_PROXY_PORT:String(proxy.port),
    // No ambient stock profile; adapter must create the dedicated one.
    PI_CODING_AGENT_DIR:undefined};
  check(Object.values(childEnv).every(v=>v===undefined||secretFree(v)),"Credential in test environment");
  const child=Bun.spawn([test,"--ignored","--exact","rpc::strict_runtime::tests::actual_bundled_windows_dedicated_v2_published_install_and_vault_loss","--nocapture"],
    {cwd:project,env:childEnv,stdin:"ignore",stdout:"pipe",stderr:"pipe"});
  const timer=setTimeout(()=>child.kill(),420000);
  try{
    const [code,out,err]=await Promise.all([child.exited,new Response(child.stdout).text(),new Response(child.stderr).text()]);
    check(out.length+err.length<1024*1024&&secretFree(out)&&secretFree(err),"Adapter output unsafe; withheld");
    console.log(out);if(err)console.error(err);
    check(code===0&&out.includes("1 passed; 0 failed")&&out.includes("actual bundled strict adapter verified vault loss"),"Actual Rust bundled test did not pass");
  }finally{clearTimeout(timer);}
  check(registered&&verified&&revoked&&!requests.includes("rejected")&&await Bun.secrets.get(stockSlot)===null,"Vault-loss or stock-slot boundary failed");
  check(blockedProxyRequests===0,"Blocked external HTTP proxy attempt; test must remain failed");
  for(const label of ["text","empty","read","deny","write","loss"])check(requests.filter(x=>x===label).length===1,"Explicit synthetic task missing or replayed");
  check(requests.filter(x=>x==="result").length>=2,"Expected file results not delivered");
  check(!fs.existsSync(path.join(project,"lost.txt"))&&!fs.existsSync(path.join(project,"denied.txt")),"Unapproved fixture file changed");
  scan();
  console.log("DEDICATED V2 ADAPTER E2E VERIFIED: actual reviewed published Windows PE, native dedicated master bootstrap, zero stock provisioning, SSE, one empty POST without replay, file approvals and vault loss.");
}finally{
  try{
    if(attempted&&slot&&master){
      const current=await Bun.secrets.get(slot);
      if(current===master){await Bun.secrets.delete(slot);check(await Bun.secrets.get(slot)===null,"Owned synthetic slot cleanup failed");}
      else check(current===null,"Unexpected slot changed; refusing unowned cleanup");
    } // if bootstrap was uncertain, retain unknown slot until runner disposal
    check(await Bun.secrets.get(stockSlot)===null,"Stock slot changed; never delete or repair it");
  }finally{
    server.stop(true);proxy.stop(true);fs.rmSync(root,{recursive:true,force:true});
  }
}
