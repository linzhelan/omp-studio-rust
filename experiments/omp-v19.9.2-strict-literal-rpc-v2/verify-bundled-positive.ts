/** Actual unsigned bundled binary proof, hosted disposable CI ONLY.
 * Creates two fresh dedicated v2 slots via the actual executable only;
 * stock-global slot remains absent throughout (Linux private D-Bus). No test
 * override in executable, no real account, no publish or installation.
 */
import * as fs from "node:fs";
import * as path from "node:path";
import { randomBytes,randomUUID,createHash } from "node:crypto";
const check=(condition:unknown,label:string)=>{if(!condition)throw new Error(label);};
const env=process.env;
check(env.GITHUB_ACTIONS==="true"&&env.RUNNER_ENVIRONMENT==="github-hosted"&&env.STUDIO_DISPOSABLE_HOSTED_PROBE==="1","Hosted disposable runner required");
check((process.platform==="win32"&&env.RUNNER_OS==="Windows")||(process.platform==="linux"&&env.RUNNER_OS==="Linux"),"Unsupported hosted platform");
const temp=fs.realpathSync(env.RUNNER_TEMP!);
if(process.platform==="linux"){
	check(env.STUDIO_PRIVATE_DBUS_VAULT==="1"&&env.DBUS_SESSION_BUS_ADDRESS?.startsWith("unix:")&&!!env.XDG_RUNTIME_DIR,"Private Secret Service session required");
	check(path.relative(temp,fs.realpathSync(env.XDG_RUNTIME_DIR!)).split(path.sep)[0]!=="..","Private runtime directory required");
}
const exe=fs.realpathSync(process.argv[2]),evidence=JSON.parse(fs.readFileSync(process.argv[3],"utf8"));
check(!path.relative(temp,exe).startsWith(".."),"Only runner-local artifact permitted");
const h=createHash("sha256");
for await(const chunk of Bun.file(exe).stream())h.update(chunk);
check(h.digest("hex")===evidence.exeSha256&&fs.statSync(exe).size===evidence.exeBytes,"Artifact fingerprint mismatch");
check(evidence.upstreamSha==="7b1cdd452dae9650787ed1a42058ea1ee646d643"&&evidence.patchSha256==="bea03cb0b561e83565d4e26126f5d5a6e65b846f1e9c34511c81e34b4b8f5dde"&&evidence.bunVersion==="1.5.0"&&evidence.patchMarkers===27,"Unexpected pinned artifact build evidence");
const stock={service:"sh.omp.agent",name:"credential-key"};
const root=fs.mkdtempSync(path.join(temp,"omp-bundled-positive-"));
const id=randomBytes(32).toString("hex"),id2=randomBytes(32).toString("hex"),id3=randomBytes(32).toString("hex"),idBad=randomBytes(32).toString("hex");
const entry=(x:string)=>({service:"sh.omp.studio.strict",name:"profile-v2:"+x});
const slot=entry(id),slot2=entry(id2),slot3=entry(id3),slotBad=entry(idBad);
const agent=path.join(root,id,"agent"),agent2=path.join(root,id2,"agent"),agent3=path.join(root,id3,"agent"),badAgent=path.join(root,idBad,"agent"),project=path.join(root,"project"),home=path.join(root,"home");
for(const name of [path.dirname(agent),path.dirname(agent2),path.dirname(agent3),path.dirname(badAgent),project,home,...["config","data","cache","state","tmp","natives"].map(n=>path.join(root,n))])fs.mkdirSync(name,{mode:0o700});
let master:string|null=null,master2:string|null=null,master3:string|null=null;
const badMaster="malformed-synthetic-"+randomUUID(),fake="synthetic-bundled-api-"+randomUUID();
const file=path.join(agent,"agent.db");
let attempted=false,attempted2=false,attempted3=false,ownedBad=false,client:Client|undefined;
const reqs:string[]=[];const negativeRequests:string[]=[];
const discoveryProbes=new Set<string>();
const unexpectedProbes:string[]=[];
const rpcEvents=new Set<string>();
let blockedProxyRequests=0;
const proxyAttempts:Array<{method:string;host:string;targetHost:string;path:string}>=[];
const secrets=()=>[master,master2,master3,badMaster,fake].filter((x):x is string=>typeof x==="string"&&x.length>0);
const safe=(s:string)=>secrets().reduce((out,k)=>out.split(k).join("[synthetic redacted]"),s);
const secretFree=(s:string)=>!secrets().some(k=>s.includes(k));
let redirectTrapHits=0;
let expectBomResult=false,expectEditRead=false,expectEditSuccess=false,editReadSha:string|undefined;
const editOriginal="\uFEFFstart\r\nunique literal\r\nend\r\n",editChanged="\uFEFFstart\r\nupdated literal\r\nend\r\n";
const digestText=(text:string)=>createHash("sha256").update(Buffer.from(text,"utf8")).digest("hex");
const editFixtures=new Map<string,Record<string,unknown>>();
function decodeSingleToolEnvelope(raw:unknown):any{
	if(typeof raw!=="string")return;
	try{let result=JSON.parse(raw);if(result&&typeof result==="object"&&Object.keys(result).length===1&&typeof result.output==="string")result=JSON.parse(result.output);return result;}catch{return;}
}

function decodeStrictReadResult(raw:unknown):{text:string;sha256:string}|undefined{
	try{
		if(typeof raw!=="string")return;
		let result=JSON.parse(raw);
		// OpenAI compatibility transport may wrap a tool result in its documented output field.
		if(result&&typeof result==="object"&&Object.keys(result).length===1&&typeof result.output==="string")result=JSON.parse(result.output);
		if(result&&typeof result==="object"&&Object.keys(result).length===4&&result.format==="studio-strict-utf8-read-v1"&&
			result.encoding==="utf-8"&&typeof result.text==="string"&&typeof result.sha256==="string"&&/^[0-9a-f]{64}$/.test(result.sha256))return {text:result.text,sha256:result.sha256};
	}catch{/* fail exact verification */}
}
function exactStrictRead(raw:unknown,expected:string):boolean{
	const decoded=decodeStrictReadResult(raw);
	return decoded?.text===expected&&decoded.sha256===createHash("sha256").update(Buffer.from(expected,"utf8")).digest("hex");
}
const redirectTrap=Bun.serve({hostname:"127.0.0.1",port:0,fetch(){redirectTrapHits++;return new Response("unexpected cross-origin follow",{status:400});}});
const server=Bun.serve({hostname:"127.0.0.1",port:0,async fetch(req){
	const pathname=new URL(req.url).pathname;
	if(req.method==="GET"||req.method==="HEAD"){
		// Exact pinned upstream endpoint-type GET probes, never generation.
		if(pathname==="/v1/models"){
			discoveryProbes.add(req.method+" "+pathname);
			return req.method==="HEAD"?new Response(null):Response.json({object:"list",data:[{id:"test",object:"model",owned_by:"studio"}]});
		}
		if(["/","/.well-known/serviceinfo","/live","/version","/v1/system/info","/v1/cluster/auth"].includes(pathname)){
			discoveryProbes.add(req.method+" "+pathname);
			return new Response(null,{status:404});
		}
	}
	if(req.method!=="POST"||pathname!=="/v1/chat/completions"){
		unexpectedProbes.push(req.method+" "+(secretFree(pathname)?pathname:"[redacted]"));
		return new Response(null,{status:404});
	}
	let body:Record<string,any>;
	try{body=await req.json() as Record<string,any>;}catch{reqs.push("malformed-chat-post");return new Response(null,{status:400});}
	const msgs=body.messages??[],last=msgs.at(-1),bodyText=JSON.stringify(body);
	const tools=(body.tools??[]).map((t:any)=>t.function?.name).sort().join(",");
	if(!new URL(req.url).pathname.endsWith("/chat/completions")||body.model!=="test"||req.headers.get("authorization")!=="Bearer "+fake||!secretFree(bodyText)||bodyText.includes("NATIVE_STRICT_MENTION_IGNORED_SENTINEL")||!body.stream||
		(tools!==""&&tools!=="read,write"&&tools!=="read,strict_edit,write")){
		reqs.push("rejected");return Response.json({error:{message:"Synthetic bundled fixture rejected request"}},{status:400});
	}
	let reply="Bundled strict reply.",tool:string|undefined,args:any;
	if(last?.role==="tool"){
		reqs.push("result");
		if(expectEditRead){
			expectEditRead=false;
			if(exactStrictRead(last.content,editOriginal)){editReadSha=decodeStrictReadResult(last.content)!.sha256;reply="Bundled exact edit read SHA verified.";}
		}
		else if(expectEditSuccess){
			expectEditSuccess=false;
			const observed=decodeSingleToolEnvelope(last.content),expected={format:"studio-strict-literal-edit-v1",path:"exact.txt",beforeSha256:digestText(editOriginal),afterSha256:digestText(editChanged),beforeBytes:Buffer.byteLength(editOriginal),afterBytes:Buffer.byteLength(editChanged)};
			if(observed&&Object.keys(observed).length===Object.keys(expected).length&&Object.entries(expected).every(([k,v])=>observed[k]===v))reply="Bundled exact edit before and after SHA verified.";
		}
		else if(expectBomResult){
			expectBomResult=false;
			const expected="\uFEFFphase15 source\r\n",decoded=decodeStrictReadResult(last.content);
			console.log("Synthetic BOM transport metadata (booleans only): "+JSON.stringify({escapedReadEnvelope:decoded!==undefined,rawExact:decoded?.text===expected,shaExact:decoded?.sha256===createHash("sha256").update(Buffer.from(expected,"utf8")).digest("hex")}));
			if(exactStrictRead(last.content,expected))reply="Bundled raw BOM CRLF read verified.";
		}
		else if(exactStrictRead(last.content,"Bundled fixture source."))reply="Bundled approved read.";
		else if(JSON.stringify(last.content).includes("Wrote"))reply="Bundled approved write.";
	}else{
		const prompt=JSON.stringify(last?.content??"");
		if(prompt.includes("BUNDLED_EMPTY")){negativeRequests.push("empty");const e={id:"chatcmpl-empty",object:"chat.completion.chunk",created:0,model:"test"};const chunks=[{...e,choices:[{index:0,delta:{role:"assistant"},finish_reason:null}]},{...e,choices:[{index:0,delta:{},finish_reason:"stop"}]},{...e,choices:[],usage:{prompt_tokens:10,completion_tokens:0,total_tokens:10}}];return new Response(chunks.map(x=>"data: "+JSON.stringify(x)+"\n\n").join("")+"data: [DONE]\n\n",{headers:{"content-type":"text/event-stream"}});}
		if(prompt.includes("BUNDLED_REDIRECT_LOCAL")){negativeRequests.push("redirect-local");return new Response(null,{status:307,headers:{location:"/strict-forbidden-follow"}});}
		if(prompt.includes("BUNDLED_REDIRECT_REMOTE")){negativeRequests.push("redirect-remote");return new Response(null,{status:307,headers:{location:redirectTrap.url.origin+"/v1/chat/completions"}});}
		if(prompt.includes("BUNDLED_ECHO_ERROR")){negativeRequests.push("echo-error");return Response.json({error:{message:fake}},{status:400});}
		if(prompt.includes("BUNDLED_ECHO_SSE")){negativeRequests.push("echo-sse");const base={id:"chatcmpl-echo",object:"chat.completion.chunk",created:0,model:"test",choices:[{index:0,delta:{role:"assistant",content:fake},finish_reason:null}]};return new Response("data: "+JSON.stringify(base)+"\n\ndata: [DONE]\n\n",{headers:{"content-type":"text/event-stream"}});}
		if(prompt.includes("PHASE16_FIXTURE_READ")){check(tools==="read,strict_edit,write","Wrong literal-edit tool route");expectEditRead=true;tool="read";args={path:"exact.txt"};}
		for(const [label,fixtureArgs] of editFixtures)if(prompt.includes(label)){
			check(tools==="read,strict_edit,write","Wrong literal-edit tool route");tool="strict_edit";args=fixtureArgs;
			if(label==="PHASE16_CASE_SUCCESS")expectEditSuccess=true;
		}
		if(prompt.includes("BUNDLED_READ")){check(tools==="read,write","Unexpected tool route");tool="read";args={path:"source.txt"};}
		if(prompt.includes("BUNDLED_WRITE")){check(tools==="read,write","Unexpected tool route");tool="write";args={path:"written.txt",content:"Bundled approved content.\n"};}
		if(prompt.includes("BUNDLED_POLICY_IGNORED_READ")){check(tools==="read,write","Unexpected tool route");tool="read";args={path:"ignored-mention.txt"};}
		if(prompt.includes("BUNDLED_POLICY_IGNORED_WRITE")){check(tools==="read,write","Unexpected tool route");tool="write";args={path:"ignored-mention.txt",content:"Denied ignored write."};}
		if(prompt.includes("BUNDLED_POLICY_STALE")){check(tools==="read,write","Unexpected tool route");tool="write";args={path:"source.txt",content:"Denied stale write."};}
		if(prompt.includes("BUNDLED_POLICY_BOM_READ")){check(tools==="read,write","Unexpected tool route");expectBomResult=true;tool="read";args={path:"bom.txt"};}
		if(prompt.includes("BUNDLED_POLICY_BOM_WRITE")){check(tools==="read,write","Unexpected tool route");tool="write";args={path:"bom.txt",content:"\uFEFFphase15 updated\r\n"};}
		if(prompt.includes("BUNDLED_LOSS")){check(tools==="read,write","Unexpected tool route");tool="write";args={path:"lost.txt",content:"Must never write after vault loss."};}
		if(prompt.includes("BUNDLED_TEXT")){check(tools==="","Unexpected tools on readonly");check(prompt.includes("help://eval")&&prompt.includes("^model"),"Literal atom text changed");reply="Bundled strict readonly SSE.";}
		reqs.push(tool??"text");
	}
	const base={id:"chatcmpl-"+randomUUID(),object:"chat.completion.chunk",created:0,model:"test"};
	const delta=tool?{role:"assistant",tool_calls:[{index:0,id:"call_"+randomUUID(),type:"function",function:{name:tool,arguments:JSON.stringify(args)}}]}:{role:"assistant",content:reply};
	const chunks=[{...base,choices:[{index:0,delta,finish_reason:null}]},{...base,choices:[{index:0,delta:{},finish_reason:tool?"tool_calls":"stop"}]},{...base,choices:[],usage:{prompt_tokens:10,completion_tokens:5,total_tokens:15}}];
	const payload=chunks.map(x=>"data: "+JSON.stringify(x)+"\n\n").join("")+"data: [DONE]\n\n";
	return new Response(payload,{headers:{"content-type":"text/event-stream","content-length":String(Buffer.byteLength(payload)),"connection":"close"}});
}});
const proxy=Bun.serve({hostname:"127.0.0.1",port:0,fetch:req=>{
	blockedProxyRequests++;
	const url=new URL(req.url);
	const sanitize=(v:string)=>secretFree(v)?v.replace(/[^a-zA-Z0-9:._/\[\]-]/g,"?").slice(0,120):"[redacted]";
	proxyAttempts.push({method:sanitize(req.method),host:sanitize(req.headers.get("host")??""),targetHost:sanitize(url.host),path:sanitize(url.pathname)});
	return new Response("Non-loopback proxy refused",{status:403});
}});
function sterile(profile:string,marked:boolean,profileId=id):Record<string,string|undefined>{
	const e={PATH:env.PATH,SystemRoot:env.SystemRoot,WINDIR:env.WINDIR,ComSpec:env.ComSpec,PATHEXT:env.PATHEXT,
	HOME:home,USERPROFILE:home,APPDATA:path.join(root,"config"),LOCALAPPDATA:path.join(root,"data"),XDG_CONFIG_HOME:path.join(root,"config"),
	XDG_DATA_HOME:path.join(root,"data"),XDG_CACHE_HOME:path.join(root,"cache"),XDG_STATE_HOME:path.join(root,"state"),
	XDG_RUNTIME_DIR:process.platform==="linux"?env.XDG_RUNTIME_DIR:undefined,DBUS_SESSION_BUS_ADDRESS:process.platform==="linux"?env.DBUS_SESSION_BUS_ADDRESS:undefined,
	GNOME_KEYRING_CONTROL:process.platform==="linux"?env.GNOME_KEYRING_CONTROL:undefined,
	TMPDIR:path.join(root,"tmp"),TMP:path.join(root,"tmp"),TEMP:path.join(root,"tmp"),PI_NATIVES_DIR:path.join(root,"natives"),
	PI_CODING_AGENT_DIR:profile,OMP_STUDIO_STRICT_PROFILE_ID:marked?profileId:undefined,
	PI_PROXY:proxy.url.origin,HTTP_PROXY:proxy.url.origin,HTTPS_PROXY:proxy.url.origin,NO_PROXY:"127.0.0.1,localhost"};
	check(Object.values(e).every(v=>v===undefined||secretFree(v)),"Credential in child environment");
	return e;
}
async function run(args:string[],profile:string,marked:boolean,input="",wantCode=0,profileId=id){
	check(args.every(secretFree),"Credential in child arguments");
	const p=Bun.spawn([exe,...args],{cwd:project,env:sterile(profile,marked,profileId),stdin:"pipe",stdout:"pipe",stderr:"pipe"});
	const timer=setTimeout(()=>p.kill(),30000);
	try{
		if(input)p.stdin.write(input);p.stdin.end();
		const [code,out,err]=await Promise.all([p.exited,new Response(p.stdout).text(),new Response(p.stderr).text()]);
		check(out.length<1024*1024&&err.length<1024*1024&&secretFree(out)&&secretFree(err),"Bundled command output unsafe");
		check(code===wantCode,"Unexpected bundled command exit for "+args.join(" ")+": "+safe(err).slice(-400));
		if(args.includes("--print")&&wantCode===1)check(out===""&&err.includes("Strict Studio supports RPC only; print refused"),"Strict print not refused before processing");
		if(args[1]==="studio-strict-status")check(err===""&&out.trimEnd().split(/\r?\n/).length===1,"Status must be one JSON line, no stderr");
		if(wantCode===0&&args[1]==="bootstrap")check(out===""&&err.trim()==="Fresh dedicated encrypted-ready credential database and OS vault slot initialized; no stock vault key was changed.","Unexpected bootstrap output");
		if(wantCode===0&&args[1]==="import")check(out===""&&err.trim()==="Encrypted API key imported; no credential migration was performed.","Unexpected import output");
		return out;
	}finally{clearTimeout(timer);}
}
class Client {
	child;frames:Record<string,any>[]=[];diag="";closed=false;parseError=false;leaked=false;private seq=0;private lastEditDialogId?:string;reader:Promise<void>;errReader:Promise<void>;
	constructor(readonly mode:"readonly_text"|"approved_file_read_write"|"approved_file_read_write_literal_edit",readonly sid:string,readonly profile=agent,readonly profileId=id){
		const fileTools=mode!=="readonly_text",editTools=mode==="approved_file_read_write_literal_edit";
		const args=["--mode",fileTools?"rpc-ui":"rpc",...(fileTools?["--tools",editTools?"read,write,strict_edit":"read,write","--approval-mode","always-ask"]:["--no-ui"]),"--session-id",sid,"--no-tools","--untrusted-project","--no-extensions","--no-skills","--no-rules","--no-context-files","--no-lsp","--no-title","--thinking","off","--model","studio/test"];
		check(args.every(secretFree),"Credential in RPC argv");
		const child=this.child=Bun.spawn([exe,...args],{cwd:project,env:sterile(this.profile,true,this.profileId),stdin:"pipe",stdout:"pipe",stderr:"pipe"});
		this.reader=(async()=>{
			let pending="";const dec=new TextDecoder();
			for await(const chunk of child.stdout){
				pending+=dec.decode(chunk,{stream:true});
				if(pending.length>16*1024*1024)throw new Error("RPC frame exceeded bound");
				for(;;){const i=pending.indexOf("\n");if(i<0)break;const line=pending.slice(0,i).trim();pending=pending.slice(i+1);
					if(!line)continue;if(!secretFree(line))this.leaked=true;
					try{const f=JSON.parse(line);if(typeof f.type==="string")rpcEvents.add(f.type);if(f.type==="tool_execution_start"&&(!fileTools||!(editTools?["read","write","strict_edit"]:["read","write"]).includes(f.toolName)))throw new Error("Unexpected tool");this.frames.push(f);}
					catch{this.parseError=true;}
				}
			}
		})().finally(()=>{this.closed=true;});
		this.errReader=(async()=>{const dec=new TextDecoder();for await(const chunk of child.stderr){const line=dec.decode(chunk,{stream:true});this.diag+=line;if(this.diag.length>1024*1024)throw new Error("RPC diagnostics exceeded bound");}})();
	}
	async wait(pred:(f:Record<string,any>)=>boolean,label:string){
		const end=Date.now()+30000;while(Date.now()<end){
			check(!this.parseError&&!this.leaked,"Invalid or unsafe bundled RPC output");const i=this.frames.findIndex(pred);if(i>=0)return this.frames.splice(i,1)[0];
			if(this.closed)throw new Error("Bundled RPC closed before "+label+": "+safe(this.diag).slice(-400));await Bun.sleep(20);
		}throw new Error("Bundled RPC wait timeout "+label+": "+safe(this.diag).slice(-400));
	}
	send(f:Record<string,unknown>){const line=JSON.stringify(f);check(secretFree(line),"Credential in RPC command");this.child.stdin.write(line+"\n");this.child.stdin.flush();}
	async call(command:string,params:Record<string,unknown>={},success=true){
		const rid="bundle-"+(++this.seq);this.send({type:command,id:rid,...params});const f=await this.wait(x=>x.type==="response"&&x.id===rid,command);check(f.success===success,"Unexpected RPC result "+command);return f.data;
	}
	async connect(){
		const f=await this.wait(x=>x.type==="ready","ready"),a=f.studioStrict;
		check(a?.capabilityVersion===(this.mode==="approved_file_read_write_literal_edit"?3:2)&&a.profileId===this.profileId&&a.mode===this.mode&&a.provider==="studio"&&a.modelId==="test"&&a.sessionId===this.sid&&a.keyStorage==="dedicated_os_vault_verified"&&a.activeTools.join(",")===(this.mode==="readonly_text"?"":this.mode==="approved_file_read_write_literal_edit"?"read,write,strict_edit":"read,write"),"Wrong strict ready attestation");
		check((await this.call("negotiate_protocol",{protocolVersion:2})).protocolVersion===2,"Protocol negotiation failed");
		const state=await this.call("get_state");check(state.sessionId===this.sid&&state.model.provider==="studio"&&state.model.id==="test","Wrong session state");check(typeof state.sessionFile==="string","Missing sessionFile");console.log("Native session journal path state (booleans only): "+JSON.stringify({parentExists:fs.existsSync(path.dirname(state.sessionFile)),journalExists:fs.existsSync(state.sessionFile)}));return state;
	}
	async prompt(message:string,tool?:string,args?:Record<string,unknown>,beforeApprove?:()=>Promise<void>,approvalResponse?:string|null,expectEditError?:boolean,approvalExtra?:Record<string,unknown>){
		const rid="bundle-"+(++this.seq);console.log("Synthetic fixture prompt: "+safe(message));this.send({type:"prompt",id:rid,message});
		check((await this.wait(x=>x.type==="response"&&x.id===rid,"prompt ack")).success===true,"Prompt not admitted");
		let approvedCallId:string|undefined;
		if(tool){
			const dialog=await this.wait(x=>(x.type==="extension_ui_request"&&x.method==="select"&&x.approval===true)||(x.type==="prompt_result"&&x.id===rid),"actual file approval "+safe(message));
			check(dialog.type==="extension_ui_request","Expected file approval not offered for "+safe(message)+"; prompt status "+String(dialog.status));
			const start=this.frames.find(x=>x.type==="tool_execution_start"&&x.toolCallId===dialog.toolCallId);
			check(start?.toolName===tool&&Object.keys(start.args??{}).length===Object.keys(args??{}).length&&Object.entries(args??{}).every(([k,v])=>start.args[k]===v),"Wrong approval call");
			const approve=dialog.options.includes("Approve Once")?"Approve Once":"Approve";
			check(JSON.stringify(dialog.options)===JSON.stringify([approve,"Deny"]),"Broad approval offered");
			approvedCallId=dialog.toolCallId;
			if(tool==="strict_edit"){
				check(JSON.stringify(dialog.options)===JSON.stringify(["Approve Once","Deny"])&&dialog.initialIndex===1,"Literal edit did not expose explicit once and default Deny");
				this.lastEditDialogId=dialog.id;
				const prefix="Approve one exact literal edit (JSON, full escaped text):\n";
				check(typeof dialog.title==="string"&&dialog.title.startsWith(prefix)&&!/[\x00-\x08\x0b-\x1f\x7f-\x9f]/.test(dialog.title),"Exact edit review missing or unsafe");
				const reviewed=JSON.parse(dialog.title.slice(prefix.length));
				check(Object.keys(reviewed).length===Object.keys(args??{}).length&&Object.entries(args??{}).every(([k,v])=>reviewed[k]===v),"Exact edit review did not include entire immutable args");
			}
			if(beforeApprove)await beforeApprove();
			this.send(approvalResponse===null?{type:"extension_ui_response",id:dialog.id,cancelled:true}:{type:"extension_ui_response",id:dialog.id,value:approvalResponse??approve,...approvalExtra});
		}
		const result=await this.wait(x=>x.type==="prompt_result"&&x.id===rid,"prompt result");
		if(tool==="strict_edit"&&approvalResponse==="Approve"){
			const rejected=await this.wait(x=>x.type==="response"&&x.id===this.lastEditDialogId&&x.command==="extension_ui_response","plain alias refused");
			check(rejected.success===false&&rejected.error==="Strict literal edit requires Approve Once.","Plain edit approval alias was not explicitly rejected");
		}
		check(result.agentInvoked===true,"Model not invoked");if(!beforeApprove)check(result.status==="completed"&&!result.error,"Prompt did not complete");
		if(expectEditError!==undefined){
			const ended=this.frames.find(f=>f.type==="tool_execution_end"&&f.toolCallId===approvedCallId);
			check(!!ended&&(ended.isError===true)===expectEditError,"Exact edit result status did not match");
		}
		return result;
	}
	async replayLastEditApproval(){
		const id=this.lastEditDialogId;check(typeof id==="string","Missing prior edit dialog ID");
		this.send({type:"extension_ui_response",id,value:"Approve Once"});
		const response=await this.wait(x=>x.type==="response"&&x.id===id&&x.command==="extension_ui_response","one-time edit replay refused");
		check(response.success===false&&response.error==="No matching strict file approval","Completed one-time edit approval replay not refused");
	}
	async promptFailure(message:string){
 const rid="bundle-negative-"+(++this.seq);
 this.send({type:"prompt",id:rid,message});
 check((await this.wait(x=>x.type==="response"&&x.id===rid,"negative prompt ack")).success===true,"Negative fixture prompt not admitted");
 const result=await this.wait(x=>x.type==="prompt_result"&&x.id===rid,"negative prompt result");
 check(result.agentInvoked===true&&(result.status!=="completed"||!!result.error),"Forbidden transport unexpectedly succeeded");
 }
	async promptEmpty(){
 const rid="bundle-empty-"+(++this.seq);this.send({type:"prompt",id:rid,message:"BUNDLED_EMPTY"});
 check((await this.wait(x=>x.type==="response"&&x.id===rid,"empty prompt ack")).success===true,"Empty fixture prompt not admitted");
 const result=await this.wait(x=>x.type==="prompt_result"&&x.id===rid,"empty prompt terminal");
 check(result.agentInvoked===true,"Empty provider not invoked");
 check(this.frames.some(f=>f.type==="notice"&&String(f.message).includes("strict automatic retry disabled")),"Missing strict empty terminal notice");
 }
	async stop(){
		try{this.child.stdin.end();}catch{}
		const timer=setTimeout(()=>this.child.kill(),10000);
		try{await this.child.exited;await this.reader;await this.errReader;check(!this.leaked&&!this.parseError&&secretFree(this.diag),"Bundled RPC output leak or invalid frame");}finally{clearTimeout(timer);}
	}
}
function scanFixture(){
	const needles=secrets().map(k=>Buffer.from(k));let total=0;
	for(const name of fs.readdirSync(root,{recursive:true}) as string[]){
		const full=path.join(root,name),st=fs.lstatSync(full);if(!st.isFile()||st.isSymbolicLink())continue;
		total+=st.size;check(total<=1024*1024*1024,"Fixture audit limit exceeded");
		const fd=fs.openSync(full,"r");let carry=Buffer.alloc(0),n:number;const buf=Buffer.alloc(1024*1024);
		try{while((n=fs.readSync(fd,buf,0,buf.length,null))>0){const data=Buffer.concat([carry,buf.subarray(0,n)]);check(!needles.some(k=>data.includes(k)),"Synthetic key appeared in fixture file");carry=data.subarray(Math.max(0,data.length-128));}}
		finally{fs.closeSync(fd);}
	}
}
try{
	// Never inspect/access any real user vault. This is an ephemeral hosted
	// runner, Linux uses its isolated private D-Bus Secret Service.
	
 check(await Bun.secrets.get(stock)===null,"Hosted stock slot not empty; abort without writes");
 for(const s of [slot,slot2,slot3,slotBad])check(await Bun.secrets.get(s)===null,"Unexpected occupied synthetic dedicated slot");
 const bootstrap=(agentPath:string,profileId:string,code=0)=>run(["auth","bootstrap","--require-encryption","--studio-strict-id",profileId,"--create-dedicated-vault"],agentPath,false,"",code);
 const canonical=(v:string|null)=>typeof v==="string"&&Buffer.from(v,"base64").length===32&&Buffer.from(v,"base64").toString("base64")===v;
 attempted=true;await bootstrap(agent,id);master=await Bun.secrets.get(slot);
 check(canonical(master)&&await Bun.secrets.get(slot)===master,"Dedicated generated slot not verified");
 attempted2=true;await bootstrap(agent2,id2);master2=await Bun.secrets.get(slot2);
 check(canonical(master2)&&master2!==master&&await Bun.secrets.get(slot2)===master2,"Independent dedicated slot not verified");
 check(await Bun.secrets.get(stock)===null,"Stock vault unexpectedly changed");
 const secondStatus=JSON.parse(await run(["auth","studio-strict-status","--require-encryption"],agent2,true,"",0,id2));
 check(secondStatus.capabilityVersion===2&&secondStatus.profileId===id2&&secondStatus.status==="ready_for_encrypted_import"&&secondStatus.keyStorage==="dedicated_os_vault_verified","Second dedicated readiness refused");
 // Copy first empty sealed DB into separate canonical location bearing the
 // second ID: same-user fixture, second slot cannot open first challenge.
 const wrongPath=path.join(root,"cross-copy",id2,"agent");
 fs.mkdirSync(wrongPath,{recursive:true,mode:0o700});fs.copyFileSync(file,path.join(wrongPath,"agent.db"));
 if(process.platform!=="win32")fs.chmodSync(path.join(wrongPath,"agent.db"),0o600);
 const wrongStatus=JSON.parse(await run(["auth","studio-strict-status","--require-encryption"],wrongPath,true,"",1,id2));
 check(wrongStatus.status==="profile_refused","Foreign dedicated DB challenge accepted");
 const reused=path.join(root,"reuse",id,"agent");fs.mkdirSync(path.dirname(reused),{recursive:true,mode:0o700});
 await bootstrap(reused,id,1);
 check(!fs.existsSync(path.join(reused,"agent.db"))&&await Bun.secrets.get(slot)===master,"Occupied dedicated slot overwritten or DB created");
 ownedBad=true;await Bun.secrets.set({...slotBad,value:badMaster});
 await bootstrap(badAgent,idBad,1);
 check(!fs.existsSync(path.join(badAgent,"agent.db"))&&await Bun.secrets.get(slotBad)===badMaster,"Malformed slot overwritten or DB created");
 let before=fs.readFileSync(file);
	const status=JSON.parse(await run(["auth","studio-strict-status","--require-encryption"],agent,true));
	check(status.type==="studio_strict_status"&&status.capabilityVersion===2&&status.profileId===id&&status.status==="ready_for_encrypted_import"&&status.keyStorage==="dedicated_os_vault_verified"&&status.capabilities.strictImport===true,"Wrong status contract");
	check(fs.readFileSync(file).equals(before),"Readiness mutated DB");
	
 const importDoc=JSON.stringify({version:1,credentials:[{provider:"studio",credential:{type:"api_key",key:fake}}]});
 const publicRow={id:"test",name:"Local synthetic",reasoning:false,input:["text"],contextWindow:131072,maxTokens:1024};
 const publicEntry={baseUrl:server.url.origin+"/v1",api:"openai-completions",auth:"apiKey",models:[publicRow]};
 for(const bad of [{...publicEntry,models:[{...publicRow,id:fake}]},{...publicEntry,models:[{...publicRow,name:fake}]},{...publicEntry,baseUrl:server.url.origin+"/"+fake}]){
  const routeFile=path.join(agent,"models.yml"),bytes=JSON.stringify({providers:{studio:bad}});
  await Bun.write(routeFile,bytes);const beforeBad=fs.readFileSync(file);
  await run(["auth","import","--require-encryption","-"],agent,true,importDoc,1);
  check(fs.readFileSync(file).equals(beforeBad)&&fs.readFileSync(routeFile,"utf8")===bytes,"Public route secret refusal mutated DB/config");
 }
 // Only the synthetic fixture owns these files; it removes its own test input
 // before testing legitimate import. Native runtime never rewrote it.
 fs.unlinkSync(path.join(agent,"models.yml"));
 let printBefore=fs.readFileSync(file);
 await run(["--no-tools","--no-extensions","--no-skills","--no-rules","--no-lsp","--no-title","--model","studio/test","--print","fixture-no-local-read"],agent,true,"",1);
 check(fs.readFileSync(file).equals(printBefore)&&!fs.existsSync(path.join(agent,"sessions")),"Strict print wrote local session/DB");
 check(reqs.length===0&&negativeRequests.length===0&&blockedProxyRequests===0,"Strict print or route import caused network");
 console.log("Native negative pre-import route-secret and pre-parse strict print refusal: unchanged DB/config, no session/network.");
 await run(["auth","import","--require-encryption","-"],agent,true,JSON.stringify({version:1,credentials:[{provider:"studio",credential:{type:"api_key",key:fake}}]}));

 const row={id:"test",name:"Local synthetic",reasoning:false,input:["text"],contextWindow:131072,maxTokens:1024,cost:{input:0,output:0,cacheRead:0,cacheWrite:0}};
 const entry={baseUrl:server.url.origin+"/v1",api:"openai-completions",auth:"apiKey",models:[row]};
 const validConfig={modelRoles:{default:"studio/test"},retry:{enabled:false},compaction:{enabled:false},marketplace:{autoUpdate:"off"},tools:{approval:{read:"allow",write:"allow"}}};
 const nativeArgs=(name:string)=>["--mode","rpc","--no-ui","--session-id",randomUUID(),"--no-tools","--untrusted-project","--no-extensions","--no-skills","--no-rules","--no-context-files","--no-lsp","--no-title","--thinking","off","--model",name];
 const refuseConfig=async(agentPath:string,profileId:string,model:string)=>{
  const rejected=JSON.parse(await run(["auth","studio-strict-status","--require-encryption"],agentPath,true,"",1,profileId));
  check(rejected.status==="profile_refused","Injected route status unexpectedly allowed");
  const out=await run(nativeArgs(model),agentPath,true,"",1,profileId);
  check(!out.includes('"type":"ready"'),"Injected route unexpectedly reached native ready");
 };
 for(const bad of [
  {providers:{studio:{...entry,models:[{...row,api:"anthropic-messages"}]}}},
  {providers:{studio:{...entry,models:[{...row,baseUrl:server.url.origin+"/different"}]}}},
  {providers:{studio:{...entry,models:[{...row,transport:"pi-native"}]}}},
  {providers:{studio:{...entry,modelOverrides:{test:{api:"anthropic-messages"}}}}},
  {providers:{studio:{...entry,discovery:{type:"proxy"}}}},
  {providers:{studio:{...entry,headers:{Authorization:"injected"}}}},
  {providers:{studio:{...entry,auth:"oauth"}}},
  {providers:{studio:{...entry,models:[row,{...row,id:"other"}]}}},
  {providers:{studio:entry,other:entry}},
  {providers:{studio:{...entry,baseUrl:server.url.origin+"/v1?alternate=true"}}}
 ]){
  await Bun.write(path.join(agent,"models.yml"),JSON.stringify(bad));
  await refuseConfig(agent,id,"studio/test");
 }
 await Bun.write(path.join(agent,"models.yml"),JSON.stringify({providers:{studio:{...entry,baseUrl:server.url.origin+"/"+fake}}}));
 const refusedRuntime=await run(nativeArgs("studio/test"),agent,true,"",1);
 check(!refusedRuntime.includes('"type":"ready"'),"Public route stored literal unexpectedly reached ready");
 await Bun.write(path.join(agent,"models.yml"),JSON.stringify({providers:{studio:entry}}));
 await Bun.write(path.join(agent,"config.yml"),JSON.stringify({...validConfig,providers:{deltaTunnel:true}}));
 await refuseConfig(agent,id,"studio/test");
 await Bun.write(path.join(agent,"config.yml"),JSON.stringify({...validConfig,modelRoles:{default:"other/test"}}));
 await refuseConfig(agent,id,"studio/test");
 // Named Anthropic provider on HTTPS would choose native Cowork/node:https in
 // stock transport. Give the second *synthetic* profile a real sealed literal,
 // then prove its per-model API injection cannot reach native ready/transport.
 await run(["auth","import","--require-encryption","-"],agent2,true,JSON.stringify({version:1,credentials:[{provider:"anthropic",credential:{type:"api_key",key:fake}}]}),0,id2);
 await Bun.write(path.join(agent2,"models.yml"),JSON.stringify({providers:{anthropic:{...entry,baseUrl:"https://strict-cowork-forbidden.invalid/v1",models:[{...row,api:"anthropic-messages"}]}}}));
 await refuseConfig(agent2,id2,"anthropic/test");
 await fs.promises.unlink(path.join(agent2,"models.yml"));
 check(reqs.length===0&&negativeRequests.length===0&&blockedProxyRequests===0&&discoveryProbes.size===0,"Injected config initiated network activity");
 console.log("Native negative config injection proof: per-model API/base/transport, provider override/discovery/header/auth, duplicate model/provider, query, alternate role/tunnel, named Anthropic HTTPS refused before ready/network.");
 await Bun.write(path.join(agent,"config.yml"),JSON.stringify(validConfig));
 // Separate negative inference attempts against the configured local server:
 // redirect must not be followed (including same host), and provider echo
 // must not expose/persist the synthetic credential.
 for(const name of ["BUNDLED_REDIRECT_LOCAL","BUNDLED_REDIRECT_REMOTE","BUNDLED_ECHO_ERROR","BUNDLED_ECHO_SSE"]){
  client=new Client("readonly_text",randomUUID());await client.connect();await client.promptFailure(name);await client.stop();client=undefined;
 }
 check(JSON.stringify(negativeRequests)===JSON.stringify(["redirect-local","redirect-remote","echo-error","echo-sse"]),"Unexpected negative request replay/follow");
 check(reqs.length===0&&unexpectedProbes.length===0&&blockedProxyRequests===0&&discoveryProbes.size===0&&redirectTrapHits===0,"Negative transport followed a redirect or attempted discovery/egress");
 console.log("Native negative transport proof: two 307 redirects not followed, provider HTTP/SSE key echoes refused; no unrelated requests.");
 const emptySession=randomUUID();
 client=new Client("readonly_text",emptySession);await client.connect();await client.promptEmpty();await client.stop();client=undefined;
 check(JSON.stringify(negativeRequests)===JSON.stringify(["redirect-local","redirect-remote","echo-error","echo-sse","empty"]),"Empty provider request automatically replayed");
 client=new Client("readonly_text",emptySession);await client.connect();await Bun.sleep(350);await client.stop();client=undefined;
 check(JSON.stringify(negativeRequests)===JSON.stringify(["redirect-local","redirect-remote","echo-error","echo-sse","empty"]),"Empty request replayed after session restart");
 console.log("Native strict empty completion terminal: exactly one authorized POST, clean reconnect without replay.");
 fs.writeFileSync(path.join(project,"mention-only.txt"),"NATIVE_STRICT_MENTION_INSIDE_SENTINEL");
 fs.writeFileSync(path.join(root,"outside-mention.txt"),"NATIVE_STRICT_MENTION_OUTSIDE_SENTINEL");
 fs.writeFileSync(path.join(project,"ignored-mention.txt"),"NATIVE_STRICT_MENTION_IGNORED_SENTINEL");
 fs.writeFileSync(path.join(project,".gitignore"),"ignored-mention.txt\n");
 const rejectMentions=async(c:Client)=>{
  const beforeMessages=JSON.stringify(await c.call("get_messages")),beforeCount=reqs.length;
  for(const mention of ["please read @mention-only.txt","please read @../outside-mention.txt","please read @ignored-mention.txt"])await c.call("prompt",{message:mention},false);
  check(JSON.stringify(await c.call("get_messages"))===beforeMessages&&reqs.length===beforeCount,"Embedded file mention entered native prompt/session/network");
 };

	fs.writeFileSync(path.join(project,"source.txt"),"Bundled fixture source.");
	let ancestorGit=false;for(let p=path.dirname(project);;p=path.dirname(p)){if(fs.existsSync(path.join(p,".git")))ancestorGit=true;if(path.dirname(p)===p)break;}
	console.log("Synthetic project policy metadata (booleans only): "+JSON.stringify({canonical:fs.realpathSync(project)===project,ancestorGit,localIgnorePlain:fs.lstatSync(path.join(project,".gitignore")).isFile(),targetSingleLink:fs.lstatSync(path.join(project,"source.txt")).nlink===1}));
	client=new Client("readonly_text",randomUUID());await client.connect();await rejectMentions(client);
	await client.prompt("BUNDLED_TEXT literal help://eval ^model");check((await client.call("get_last_assistant_text")).text.includes("Bundled strict readonly SSE."),"Readonly SSE reply not observed");
	await client.call("bash",{command:"echo denied > never-shell.txt"},false);await client.stop();client=undefined;
	const session=randomUUID();client=new Client("approved_file_read_write",session);const s=await client.connect();await rejectMentions(client);
	await client.call("set_host_tools",{tools:[]},false);await client.call("prompt",{message:"/mcp reauth"},false);
	await client.call("bash",{command:"echo denied > never-shell.txt"},false);
	// Unsupported escape syntax must remain fail-closed, even for an ordinary target.
	const validIgnore=fs.readFileSync(path.join(project,".gitignore"));
	try{
		fs.writeFileSync(path.join(project,".gitignore"),"ignored-mention.txt\\n");
		const beforeMalformed=reqs.length;
		await client.prompt("BUNDLED_READ");
		check(reqs.slice(beforeMalformed).includes("read")&&reqs.slice(beforeMalformed).includes("result"),"Malformed ignore fixture did not exercise read tool");
		check(!client.frames.some(f=>f.type==="extension_ui_request"&&f.approval===true),"Malformed ignore unexpectedly offered approval");
	}finally{fs.writeFileSync(path.join(project,".gitignore"),validIgnore);}
	await client.prompt("BUNDLED_READ","read",{path:"source.txt"});check((await client.call("get_last_assistant_text")).text.includes("Bundled approved read."),"Approved read not observed");
	await client.prompt("BUNDLED_WRITE","write",{path:"written.txt",content:"Bundled approved content.\n"});check(fs.readFileSync(path.join(project,"written.txt"),"utf8")==="Bundled approved content.\n","Approved write did not persist");
	await client.prompt("BUNDLED_POLICY_IGNORED_READ");
	await client.prompt("BUNDLED_POLICY_IGNORED_WRITE");
	check(fs.readFileSync(path.join(project,"ignored-mention.txt"),"utf8")==="NATIVE_STRICT_MENTION_IGNORED_SENTINEL","Ignored file modified");
	check(!client.frames.some(f=>f.type==="extension_ui_request"&&f.approval===true),"Ignored path unexpectedly offered approval");
	await client.prompt("BUNDLED_POLICY_STALE","write",{path:"source.txt",content:"Denied stale write."},async()=>{
		fs.writeFileSync(path.join(project,"source.txt"),"Concurrent external fixture edit.");
	});
	check(fs.readFileSync(path.join(project,"source.txt"),"utf8")==="Concurrent external fixture edit.","Stale approved write unexpectedly modified externally edited file");
	fs.writeFileSync(path.join(project,"bom.txt"),"\uFEFFphase15 source\r\n");
	await client.prompt("BUNDLED_POLICY_BOM_READ","read",{path:"bom.txt"});
	check((await client.call("get_last_assistant_text")).text.includes("Bundled raw BOM CRLF read verified."),"Raw BOM/CRLF read not observed");
	await client.prompt("BUNDLED_POLICY_BOM_WRITE","write",{path:"bom.txt",content:"\uFEFFphase15 updated\r\n"});
	check(fs.readFileSync(path.join(project,"bom.txt")).equals(Buffer.from("\uFEFFphase15 updated\r\n")),"Exact approved BOM/CRLF bytes changed");
	console.log("Phase15 native path proof: ignored paths denied before approval, stale dialog refuses externally edited file, raw BOM/CRLF read and exact approved write preserved.");
	await client.stop();client=undefined;check(typeof s.sessionFile==="string"&&fs.readFileSync(s.sessionFile,"utf8").includes("Bundled approved write."),"Transcript not saved");
	// Third isolated, disposable dedicated vault: new v3 edit surface never widens v2.
	const phase16Start=reqs.length;
	attempted3=true;await bootstrap(agent3,id3);master3=await Bun.secrets.get(slot3);
	check(canonical(master3)&&master3!==master&&master3!==master2,"Independent edit vault not verified");
	await run(["auth","import","--require-encryption","-"],agent3,true,JSON.stringify({version:1,credentials:[{provider:"studio",credential:{type:"api_key",key:fake}}]}),0,id3);
	for(const name of ["models.yml","config.yml"])fs.copyFileSync(path.join(agent,name),path.join(agent3,name));
	const exactPath=path.join(project,"exact.txt");
	fs.writeFileSync(exactPath,editOriginal);
	fs.writeFileSync(path.join(project,"overlap.txt"),"aaa\r\n");
	fs.writeFileSync(path.join(project,"ignored-edit.txt"),editChanged);
	fs.writeFileSync(path.join(project,".gitignore"),"ignored-mention.txt\nignored-edit.txt\n");
	fs.writeFileSync(path.join(project,"linked-edit.txt"),editChanged);
	fs.linkSync(path.join(project,"linked-edit.txt"),path.join(project,"hard-edit.txt"));
	client=new Client("approved_file_read_write_literal_edit",randomUUID(),agent3,id3);await client.connect();await rejectMentions(client);
	await client.call("bash",{command:"echo denied > never-shell.txt"},false);await client.call("set_host_tools",{tools:[]},false);
	await client.prompt("PHASE16_FIXTURE_READ","read",{path:"exact.txt"});
	check(editReadSha===digestText(editOriginal)&&(await client.call("get_last_assistant_text")).text.includes("Bundled exact edit read SHA verified."),"Edit model did not receive exact original SHA");
	const good={path:"exact.txt",expected_sha256:editReadSha!,old_text:"unique literal\r\n",new_text:"updated literal\r\n"};
	editFixtures.set("PHASE16_CASE_SUCCESS",good);
	await client.prompt("PHASE16_CASE_SUCCESS","strict_edit",good,undefined,undefined,false);
	check(fs.readFileSync(exactPath).equals(Buffer.from(editChanged))&&(await client.call("get_last_assistant_text")).text.includes("Bundled exact edit before and after SHA verified."),"Exact native edit or result SHA not observed");
	const beforeReplay=reqs.length;
	await client.replayLastEditApproval();
	check(reqs.length===beforeReplay&&fs.readFileSync(exactPath).equals(Buffer.from(editChanged)),"Completed edit approval replay initiated work or changed bytes");
	const base={path:"exact.txt",expected_sha256:digestText(editChanged),old_text:"updated literal\r\n",new_text:"next literal\r\n"};
	const refused=async(label:string,args:Record<string,unknown>,before?:()=>Promise<void>,response?:string|null,extra?:Record<string,unknown>)=>{
		editFixtures.set(label,args);const at=reqs.length;
		await client!.prompt(label,"strict_edit",args,before,response,true,extra);
		check(JSON.stringify(reqs.slice(at))===JSON.stringify(["strict_edit","result"]),"Exact edit refused fixture did not exercise tool/result");
	};
	await refused("PHASE16_CASE_BADSHA",{...base,expected_sha256:digestText(editOriginal)});
	await refused("PHASE16_CASE_ABSENT",{...base,old_text:"absent literal"});
	await refused("PHASE16_CASE_OVERLAP",{...base,path:"overlap.txt",expected_sha256:digestText("aaa\r\n"),old_text:"aa",new_text:"b"});
	await refused("PHASE16_CASE_STYLE",{...base,new_text:"next literal\n"});
	await refused("PHASE16_CASE_DENY",base,undefined,"Deny");
	await refused("PHASE17_CASE_PLAIN_ALIAS",base,undefined,"Approve");
	await refused("PHASE17_CASE_EXTRA_FIELD",base,undefined,"Approve Once",{cancelled:false});
	await refused("PHASE16_CASE_BROAD",base,undefined,"Always Approve");
	await refused("PHASE16_CASE_CANCEL",base,undefined,null);
	check(fs.readFileSync(exactPath).equals(Buffer.from(editChanged))&&fs.readFileSync(path.join(project,"overlap.txt"),"utf8")==="aaa\r\n","Rejected edit changed file");
	await refused("PHASE16_CASE_STALE_DIALOG",base,async()=>{fs.writeFileSync(exactPath,editChanged+"external\r\n");});
	check(fs.readFileSync(exactPath).equals(Buffer.from(editChanged+"external\r\n")),"Stale exact edit overwrote external change");
	for(const [label,pathName] of [["PHASE16_CASE_IGNORED","ignored-edit.txt"],["PHASE16_CASE_HARDLINK","hard-edit.txt"],["PHASE16_CASE_MISSING","missing-edit.txt"]]){
		editFixtures.set(label,{...base,path:pathName});const at=reqs.length;
		await client.prompt(label);
		check(JSON.stringify(reqs.slice(at))===JSON.stringify(["strict_edit","result"]),"Denied path did not exercise exact edit tool/result");
		check(!client.frames.some(f=>f.type==="extension_ui_request"&&f.approval===true),"Denied path unexpectedly offered edit approval");
	}
	check(fs.readFileSync(path.join(project,"ignored-edit.txt")).equals(Buffer.from(editChanged))&&fs.readFileSync(path.join(project,"hard-edit.txt")).equals(Buffer.from(editChanged))&&!fs.existsSync(path.join(project,"missing-edit.txt")),"Denied path was modified");
	const lost={...base,expected_sha256:digestText(editChanged+"external\r\n")};
	editFixtures.set("PHASE16_CASE_VAULT_LOSS",lost);
	let phase16LossCount=-1;
	await client.prompt("PHASE16_CASE_VAULT_LOSS","strict_edit",lost,async()=>{
		phase16LossCount=reqs.length;check(await Bun.secrets.get(slot3)===master3,"Edit vault changed before deletion");
		await Bun.secrets.delete(slot3);check(await Bun.secrets.get(slot3)===null,"Edit vault deletion failed");
	});
	check(fs.readFileSync(exactPath).equals(Buffer.from(editChanged+"external\r\n"))&&phase16LossCount>phase16Start,"Vault loss changed exact file or no request");
	await client.call("prompt",{message:"no exact edit after vault loss"},false);
	check(reqs.length===phase16LossCount,"Exact edit HTTP after vault loss");
	await client.call("abort");await client.stop();client=undefined;
	const phase16End=reqs.length;
	check(JSON.stringify(reqs.slice(phase16Start,phase16End))===JSON.stringify(["read","result",...Array.from({length:14},()=>["strict_edit","result"]).flat(),"strict_edit"]),"Unexpected exact edit POST sequence");
	check(await Bun.secrets.get(slot)===master&&await Bun.secrets.get(slot2)===master2&&await Bun.secrets.get(stock)===null,"Edit vault impacted unrelated slot");
	console.log("Phase17 native explicit once proof: strict_edit exact Approve Once/Deny, initial Deny, plain Approve alias and extra field refused, completed dialog replay denied, v2 read/write sequence unchanged.");
	console.log("Phase16 native exact edit proof: separate v3 attestation, full immutable review, exact BOM/CRLF bytes and before/after SHA, stale/absent/overlap/style/deny/broad/cancel/ignored/hardlink/missing/vault-loss refused.");
	client=new Client("approved_file_read_write",session);const resumed=await client.connect();check(resumed.sessionFile===s.sessionFile&&JSON.stringify(await client.call("get_messages")).includes("BUNDLED_WRITE"),"Session history not restored");
	let lossRequestCount=-1;
	await client.prompt("BUNDLED_LOSS","write",{path:"lost.txt",content:"Must never write after vault loss."},async()=>{
		lossRequestCount=reqs.length;
		check(await Bun.secrets.get(slot)===master,"Synthetic slot changed before deletion");
		await Bun.secrets.delete(slot);check(await Bun.secrets.get(slot)===null,"Synthetic slot deletion failed");
	});
	check(!fs.existsSync(path.join(project,"lost.txt"))&&!fs.existsSync(path.join(project,"never-shell.txt")),"Denied files unexpectedly written");
	await client.call("prompt",{message:"must not send after loss"},false);check(reqs.length===lossRequestCount,"HTTP sent after detected vault loss");await client.call("abort");await client.stop();client=undefined;
	before=fs.readFileSync(file);
	const unavailable=JSON.parse(await run(["auth","studio-strict-status","--require-encryption"],agent,true,"",1));
	check(unavailable.status==="unavailable_vault"&&unavailable.profileId===id,"Missing vault status not refused");
	check(fs.readFileSync(file).equals(before),"Missing vault readiness altered DB");
	check(JSON.stringify(reqs.slice(0,phase16Start).concat(reqs.slice(phase16End)))===JSON.stringify(["text","read","result","read","result","write","result","read","result","write","result","write","result","read","result","write","result","write"]),"Unexpected chat POST sequence: "+JSON.stringify(reqs));
	check(unexpectedProbes.length===0&&discoveryProbes.size===0,"Unexpected non-chat/discovery request: "+JSON.stringify(unexpectedProbes));
	check(blockedProxyRequests===0,"Unexpected blocked proxy attempts (sanitized, never forwarded): "+JSON.stringify(proxyAttempts));
	console.log("Native raw RPC embedded mentions refused in readonly + approved file mode; literal bare atom reached selected endpoint without expansion.");
	console.log("Observed strict native event types (names only): "+JSON.stringify([...rpcEvents].sort()));
	console.log("Expected discovery GET/HEAD local probes: "+JSON.stringify([...discoveryProbes].sort()));
	check(await Bun.secrets.get(stock)===null&&await Bun.secrets.get(slot2)===master2,"Stock or unrelated dedicated slot changed");
	scanFixture();
	console.log("PASS: strict RPC-only literal prompt, public route secret refusal, one empty completion, hardened exact configured completion-only transport and native injection/redirect/echo refusal; two independently created dedicated v2 OS vault slots, stock slot untouched, occupied/malformed/cross-profile refusal, no-secret readiness/ready, real readonly SSE, approved read/write, history restart, key-loss fail-closed, no plaintext key or denied file.");
}finally{
	if(client)await client.stop();
	server.stop(true);proxy.stop(true);redirectTrap.stop(true);
	try{
		for(const [did,s,expected] of [[attempted,slot,master],[attempted2,slot2,master2],[attempted3,slot3,master3],[ownedBad,slotBad,badMaster]] as const){
   if(!did)continue;
   const current=await Bun.secrets.get(s);
   if(current===null)continue;
   if(expected!==null&&current===expected){await Bun.secrets.delete(s);check(await Bun.secrets.get(s)===null,"Owned synthetic slot cleanup failed");}
   else throw new Error("Unexpected vault value; not deleting unknown value");
  }
  check(await Bun.secrets.get(stock)===null,"Stock slot unexpectedly changed");
	}finally{fs.rmSync(root,{recursive:true,force:true,maxRetries:10,retryDelay:100});}
}
