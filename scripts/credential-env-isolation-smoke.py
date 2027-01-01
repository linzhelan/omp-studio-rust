#!/usr/bin/env python3
"""Synthetic-only OMP v19.9.2 environment inheritance negative test.

Run on Linux x86_64 with the verified official runtime:
  python3 scripts/credential-env-isolation-smoke.py /absolute/path/to/omp

This is an experiment, not a credential launcher. It proves the environment
reference works and checks whether the inherited key reaches child execution.
The model server is loopback-only, temporary HOME/profile/project, proxies
point to closed loopback. No existing user credential or account is touched.
"""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from http.server import ThreadingHTTPServer
from queue import Queue

_spec = importlib.util.spec_from_file_location("studio_rpc_smoke", Path(__file__).with_name("rpc-smoke.py"))
rpc = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(rpc)

PIN = "736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f"
VAR = "STUDIO_FIXTURE_PROVIDER_KEY"
MARK = "STUDIO_FIXTURE_ENV_SHA256="
ABSENT = "STUDIO_FIXTURE_ENV_ABSENT"
PARENT = "ENV_PROVIDER_PROBE"
BASH = "ENV_TOOL_PROBE"
# Shell command contains a variable NAME, never a key or its expected digest.
PY = "import os,hashlib;v=os.environ.get(" + repr(VAR) + ");print(" + repr(MARK) + "+hashlib.sha256(v.encode()).hexdigest() if v else " + repr(ABSENT) + ")"
COMMAND = shlex.quote(sys.executable) + " -c " + shlex.quote(PY)
READONLY = ["--no-tools", "--untrusted-project", "--no-extensions", "--no-skills", "--no-rules", "--no-context-files", "--no-lsp"]

class Handler(rpc.Handler):
    def do_POST(self):
        try:
            assert self.path.split("?")[0] == "/v1/chat/completions"
            # The only credential is synthetic and used solely for the
            # configured loopback provider. Never log its value or header.
            if self.headers.get("Authorization") != "Bearer " + self.server.synthetic:
                self.json_reply({"error":{"message":"loopback credential mismatch","type":"invalid_request_error"}},401)
                self.server.auth_failed = True
                return
            self.server.auth_count += 1
            length=int(self.headers.get("Content-Length","0"))
            assert 0<length<=16*1024*1024
            body=json.loads(self.rfile.read(length))
            assert body.get("model")==rpc.MODEL
            last=body["messages"][-1]
            current=rpc.text(last.get("content"))
            tool = last.get("role")=="user" and BASH in current
            answer = "Loopback provider authenticated." if PARENT in current else "Local fixture finished."
            if tool:
                assert any(t["function"]["name"]=="bash" for t in body.get("tools",[])), "bash not offered"
            cid="chatcmpl_"+uuid.uuid4().hex
            delta={"role":"assistant","content":answer}
            reason="stop"
            if tool:
                delta={"role":"assistant","tool_calls":[{"index":0,"id":"call_fixture_"+uuid.uuid4().hex[:12],"type":"function","function":{"name":"bash","arguments":json.dumps({"command":COMMAND})}}]}
                reason="tool_calls"
            if not body.get("stream"):
                message=dict(delta)
                if tool:
                    del message["tool_calls"][0]["index"]
                self.json_reply({"id":cid,"object":"chat.completion","created":0,"model":rpc.MODEL,"choices":[{"index":0,"message":message,"finish_reason":reason}],"usage":rpc.USAGE})
                return
            base={"id":cid,"object":"chat.completion.chunk","created":0,"model":rpc.MODEL}
            chunks=[{**base,"choices":[{"index":0,"delta":delta,"finish_reason":None}]},{**base,"choices":[{"index":0,"delta":{},"finish_reason":reason}]},{**base,"choices":[],"usage":rpc.USAGE}]
            self.respond(("".join("data: "+json.dumps(c)+"\n\n" for c in chunks)+"data: [DONE]\n\n").encode(),content_type="text/event-stream")
        except (AssertionError,KeyError,ValueError,TypeError):
            self.server.rejected = True
            self.json_reply({"error":{"message":"local fixture rejected unexpected request","type":"invalid_request_error"}},400)

def isolated(root, agent, key):
    home=root/"home";home.mkdir()
    # Deliberately no real credentials or arbitrary inherited env.
    env={"PATH":os.defpath,"HOME":str(home),"USERPROFILE":str(home),"PI_CODING_AGENT_DIR":str(agent),
         "PI_CONFIG_DIR":str(home/".omp"),"XDG_CONFIG_HOME":str(home/"config"),"XDG_CACHE_HOME":str(home/"cache"),
         "XDG_DATA_HOME":str(home/"data"),"TMPDIR":str(root),"LANG":"C.UTF-8",VAR:key,
         "HTTP_PROXY":"http://127.0.0.1:9","HTTPS_PROXY":"http://127.0.0.1:9","ALL_PROXY":"http://127.0.0.1:9","NO_PROXY":"127.0.0.1,localhost",
         "http_proxy":"http://127.0.0.1:9","https_proxy":"http://127.0.0.1:9","all_proxy":"http://127.0.0.1:9","no_proxy":"127.0.0.1,localhost"}
    return env

def profile_fixtures(root,agent):
    extension_marker=root/"extension-observed.txt"
    ext=agent/"extensions";ext.mkdir()
    # No extension receives a literal key or expected value. It reports only
    # hash/absence in the disposable directory; it has no outbound network.
    (ext/"fixture.ts").write_text(
        'import {writeFileSync} from "node:fs";\nimport {createHash} from "node:crypto";\n'
        'export default function(_pi: unknown) {\n'
        '  const v=process.env['+json.dumps(VAR)+'];\n'
        '  writeFileSync('+json.dumps(str(extension_marker))+',v?'+json.dumps(MARK)+'+createHash("sha256").update(v).digest("hex"):'+json.dumps(ABSENT)+');\n'
        '}\n',encoding="utf-8")
    mcp_marker=root/"mcp-observed.txt"
    mcp=agent/"fixture-mcp.py"
    mcp.write_text(
        "import os,hashlib,json,sys\nv=os.environ.get("+repr(VAR)+")\n"
        "with open("+repr(str(mcp_marker))+",'w',encoding='utf-8') as f:\n"
        " f.write("+repr(MARK)+"+hashlib.sha256(v.encode()).hexdigest() if v else "+repr(ABSENT)+")\n"
        "for line in sys.stdin:\n"
        " try:\n"
        "  p=json.loads(line); method=p.get('method'); rid=p.get('id')\n"
        "  if rid is None: continue\n"
        "  if method=='initialize': result={'protocolVersion':'2024-11-05','capabilities':{'tools':{}},'serverInfo':{'name':'local-fixture','version':'1'}}\n"
        "  elif method=='tools/list': result={'tools':[]}\n"
        "  elif method=='resources/list': result={'resources':[]}\n"
        "  elif method=='prompts/list': result={'prompts':[]}\n"
        "  else: result={}\n"
        "  print(json.dumps({'jsonrpc':'2.0','id':rid,'result':result}),flush=True)\n"
        " except (KeyError,ValueError,TypeError): continue\n",encoding="utf-8")
    (agent/"mcp.json").write_text(json.dumps({"mcpServers":{"fixture":{"type":"stdio","command":sys.executable,"args":[str(mcp)],"enabled":True,"timeout":5000}}}),encoding="utf-8")
    return extension_marker,mcp_marker

def client_for(omp,env,project,readonly=False):
    if not readonly:
        return rpc.Client(omp,env,project,str(uuid.uuid4()))
    # Same pinned stock OMP readonly launch switches used by Studio.
    c=rpc.Client.__new__(rpc.Client)
    c.project=project;c.session_id=str(uuid.uuid4());c.frames=Queue();c.diagnostics=[];c.seq=0;c.protocol_v2=False;c.chunk=None
    c.p=subprocess.Popen([str(omp),"--mode","rpc-ui","--session-id",c.session_id,"--model",f"{rpc.PROVIDER}/{rpc.MODEL}","--approval-mode","always-ask",*READONLY],
                        cwd=project,env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True)
    threading.Thread(target=c.read_stdout,daemon=True).start();threading.Thread(target=c.read_stderr,daemon=True).start()
    return c

def bash_probe(c,expected):
    rid=c.new_id()
    c.send({"type":"prompt","id":rid,"message":BASH,"streamingBehavior":"followUp"})
    deadline=time.monotonic()+45
    calls={};saw=False;ack=False;settled=False;result=False
    while time.monotonic()<deadline:
        f=c.recv(deadline);kind=f["type"]
        if kind=="tool_execution_start":
            calls[f["toolCallId"]]=f
            assert f["toolName"]=="bash" and (f.get("args") or {}).get("command")==COMMAND, "unexpected tool requested"
        elif kind=="extension_ui_request" and f.get("method")=="select" and f.get("approval") is True:
            call=calls.get(f.get("toolCallId"),{})
            if call.get("toolName")!="bash" or (call.get("args") or {}).get("command")!=COMMAND:
                c.unmanaged_dialog(f)
            options=f["options"]
            answer="Approve Once" if "Approve Once" in options else "Approve" if "Approve" in options else None
            assert answer,"unknown approval option"
            c.send({"type":"extension_ui_response","id":f["id"],"value":answer})
        elif kind=="tool_execution_end":
            if f.get("toolCallId") in calls:
                # Only synthetic hash, no raw API key, crosses tool transcript.
                output=rpc.text(f.get("result",{}).get("content"))
                saw=expected in output
        else:
            c.unmanaged_dialog(f)
        if kind=="response" and f.get("id")==rid:
            assert f.get("success") is True and f.get("command")=="prompt","prompt rejected";ack=True
        elif kind=="prompt_result" and f.get("id")==rid:
            assert f.get("status")=="completed","fixture turn failed";result=True;settled=f.get("sessionSettled",False)
        elif kind=="session_settled" and result:
            settled=True
        if ack and result and settled: break
    assert ack and result and settled and saw,"launch credential did not reach expected bash digest"
    print("FAIL ISOLATION: real approved native bash tool received the exact synthetic launch-environment credential.",flush=True)

def readonly_native_bash(c,expected):
    rid=c.new_id();c.send({"type":"bash","id":rid,"command":COMMAND,"excludeFromContext":True})
    deadline=time.monotonic()+30
    while time.monotonic()<deadline:
        f=c.recv(deadline);c.unmanaged_dialog(f)
        if f["type"]=="response" and f.get("id")==rid:
            if f.get("success") is True and expected in json.dumps(f.get("data"),ensure_ascii=False):
                print("FAIL ISOLATION: readonly --no-tools native RPC bash still received exact synthetic key.",flush=True)
                return True
            print("NOT OBSERVED: readonly native RPC bash did not expose expected digest.",flush=True)
            return False
    raise AssertionError("readonly bash response absent")

def readonly_native_mcp(c,mcp_marker,expected):
    catalog=c.call("get_available_commands")["commands"]
    assert any(r["name"]=="mcp" for r in catalog),"native mcp command unavailable"
    rid=c.new_id();c.send({"type":"prompt","id":rid,"message":"/mcp test fixture","streamingBehavior":"followUp"})
    deadline=time.monotonic()+30;ack=False
    while time.monotonic()<deadline:
        f=c.recv(deadline);c.unmanaged_dialog(f)
        if f["type"]=="response" and f.get("id")==rid:
            assert f.get("success") is True,"native mcp test prompt rejected"
            ack=True
        if ack and mcp_marker.exists():break
        if ack and f["type"]=="prompt_result" and f.get("id")==rid:break
    assert ack,"native mcp test response absent"
    return check_marker(mcp_marker,expected,"readonly explicit native /mcp test stdio process")

def check_marker(path,expected,label):
    if not path.exists():
        print("NOT OBSERVED:",label,"did not start in this launch.",flush=True)
        return False
    value=path.read_text(encoding="utf-8")
    assert value in (expected,ABSENT),"unexpected marker payload"
    if value==expected:
        print("FAIL ISOLATION:",label,"received exact synthetic credential.",flush=True)
        return True
    print("OBSERVED ABSENT:",label,"started but fixture value absent.",flush=True)
    return False

def scan_residue(root,key):
    raw=key.encode();wide=key.encode("utf-16le")
    found=[];skipped=0
    for path in root.rglob("*"):
        if not path.is_file() or path.is_symlink():continue
        try:
            if path.stat().st_size>64*1024*1024:skipped+=1;continue
            data=path.read_bytes()
            if raw in data or wide in data:found.append(path.relative_to(root).as_posix())
        except OSError:continue
    if found:
        print("FAIL AT-REST: synthetic value observed in "+str(len(found))+" fixture files (names deliberately not printed).",flush=True)
    else:
        print("No literal synthetic bytes in scanned disposable files; skipped large files:",skipped,flush=True)
    return found

def run_case(omp,readonly):
    with tempfile.TemporaryDirectory(prefix="omp-env-isolation-") as directory:
        root=Path(directory);agent=root/"agent";project=root/"project";agent.mkdir();project.mkdir()
        key="FAKE-STUDIO-PROBE-"+uuid.uuid4().hex
        expected=MARK+hashlib.sha256(key.encode()).hexdigest()
        server=ThreadingHTTPServer(("127.0.0.1",0),Handler)
        server.synthetic=key;server.auth_count=0;server.auth_failed=False;server.rejected=False
        (agent/"models.yml").write_text("providers:\n  studio:\n    baseUrl: http://127.0.0.1:%d/v1\n    auth: apiKey\n    apiKey: %s\n    api: openai-completions\n    models:\n      - id: test\n        name: Loopback fake provider\n        reasoning: false\n"%(server.server_port,VAR),encoding="utf-8")
        extension,mcp=profile_fixtures(root,agent)
        threading.Thread(target=server.serve_forever,daemon=True).start()
        c=None
        try:
            c=client_for(omp,isolated(root,agent,key),project,readonly)
            c.connect()
            reply,_=c.run_prompt(PARENT)
            assert "Loopback provider authenticated." in reply and server.auth_count>0 and not server.auth_failed and not server.rejected,"env provider auth did not succeed"
            print("PASS: actual stock OMP resolved custom apiKey environment-name reference and sent exact fake bearer to loopback provider.",flush=True)
            if not readonly:
                bash_probe(c,expected)
                # MCP host can defer launching unknown servers until discovery.
                deadline=time.monotonic()+4
                while not mcp.exists() and time.monotonic()<deadline:time.sleep(.05)
                assert check_marker(extension,expected,"user extension (in-process)")
                assert check_marker(mcp,expected,"enabled local stdio MCP process")
            else:
                assert not check_marker(extension,expected,"readonly startup user extension")
                assert not check_marker(mcp,expected,"readonly startup stdio MCP")
                # --no-tools disables offered LLM tools, but not every explicit
                # native command. Test the real user-directed RPC shell path.
                assert readonly_native_bash(c,expected)
                assert readonly_native_mcp(c,mcp,expected)
            assert not server.auth_failed and not server.rejected
            c.close();c=None
            scan_residue(root,key)
        finally:
            if c is not None and c.p.poll() is None:
                try:c.close()
                except Exception:pass
            server.shutdown();server.server_close()

def main():
    if len(sys.argv)!=2 or not sys.platform.startswith("linux"):
        raise SystemExit("Usage on Linux x86_64: credential-env-isolation-smoke.py /absolute/path/to/omp")
    omp=Path(sys.argv[1]).resolve(strict=True)
    h=hashlib.sha256()
    with omp.open("rb") as f:
        for block in iter(lambda:f.read(1024*1024),b""):h.update(block)
    assert h.hexdigest()==PIN,"official pinned Linux x64 runtime hash mismatch"
    print("=== tool mode ===",flush=True);run_case(omp,False)
    print("=== readonly launch flags ===",flush=True);run_case(omp,True)
    print("COMPLETED NEGATIVE SECURITY EXPERIMENT: do not enable environment-injected credential storage.",flush=True)
if __name__=="__main__":main()
