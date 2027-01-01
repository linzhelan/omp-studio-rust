#!/usr/bin/env python3
"""Isolated local MCP session smoke (OMP v19.9.2). No real account/model request.
Usage: python3 scripts/mcp-session-smoke.py --runtime /path/omp --sha256 <trusted digest>
Optional --studio-test-binary runs the actual Rust Agent ignored integration test.
All HTTP proxies point to a closed local port; no upstream traffic is forwarded.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time
import uuid

FIXTURE = r'''import json,sys,pathlib
marker=pathlib.Path(sys.argv[1]); unexpected=pathlib.Path(sys.argv[2])
with marker.open("a") as f:f.write("start\n")
for line in sys.stdin:
 try:
  msg=json.loads(line);method=msg.get("method")
  if "id" not in msg:continue
  if method=="initialize":
   result={"protocolVersion":msg["params"]["protocolVersion"],"capabilities":{"tools":{},"prompts":{}},"serverInfo":{"name":"fixture","version":"1"}}
  elif method=="server/discover":
   # v19.9.2 probes newer stateless protocol support before falling back to initialize.
   print(json.dumps({"jsonrpc":"2.0","id":msg["id"],"error":{"code":-32601,"message":"fixture uses initialize protocol"}}),flush=True)
   continue
  elif method=="tools/list":
   result={"tools":[{"name":"echo","description":"Local fixture tool; never invoked","inputSchema":{"type":"object","properties":{}}}]}
  elif method=="prompts/list":
   result={"prompts":[{"name":"hello","description":"Local fixture prompt; never invoked","arguments":[]}]}
  elif method=="resources/list":result={"resources":[]}
  elif method=="resources/templates/list":result={"resourceTemplates":[]}
  elif method=="ping":result={}
  else:
   unexpected.write_text("unexpected method: "+str(method))
   print(json.dumps({"jsonrpc":"2.0","id":msg["id"],"error":{"code":-32601,"message":"fixture forbids execution"}}),flush=True)
   continue
  print(json.dumps({"jsonrpc":"2.0","id":msg["id"],"result":result}),flush=True)
 except Exception as exc:
  unexpected.write_text("invalid fixture frame: "+type(exc).__name__)
'''

def fixture(root: Path):
    home, agent, project = root/"home", root/"agent", root/"project"
    for path in (home, agent, project/".omp"):
        path.mkdir(parents=True)
    server, marker, unexpected = root/"fixture.py", root/"starts", root/"unexpected"
    server.write_text(FIXTURE, encoding="utf-8")
    (agent/"models.yml").write_text(
        "providers:\n  studio:\n    baseUrl: http://127.0.0.1:9/v1\n"
        "    api: openai-completions\n    auth: none\n    models:\n"
        "      - id: test\n        name: Local fixture\n        reasoning: false\n"
        "        input: [text]\n        contextWindow: 8000\n        maxTokens: 1024\n",
        encoding="utf-8",
    )
    # No shared daemon in this fixture. Explicitly expose top-level MCP tool
    # definitions instead of the default mounted bash commands.
    (agent/"config.yml").write_text("mcp:\n  shared: false\ntools:\n  commands: false\n", encoding="utf-8")
    (project/".omp"/"mcp.json").write_text(json.dumps({"mcpServers":{
        "fixture":{"type":"stdio","command":sys.executable,"args":[str(server),str(marker),str(unexpected)],"enabled":True}
    }}), encoding="utf-8")
    env={"PATH":os.defpath,"HOME":str(home),"USERPROFILE":str(home),
         "PI_CODING_AGENT_DIR":str(agent),"OMP_AUTH_ENCRYPT":"0",
         "XDG_CONFIG_HOME":str(home/"config"),"XDG_CACHE_HOME":str(home/"cache"),
         "XDG_DATA_HOME":str(home/"data"),"LANG":"C.UTF-8"}
    for key in ("http_proxy","https_proxy","all_proxy","HTTP_PROXY","HTTPS_PROXY","ALL_PROXY"):
        env[key]="http://127.0.0.1:9"
    env["no_proxy"]=env["NO_PROXY"]="127.0.0.1,localhost"
    # Windows child processes need system search roots, not user credentials.
    for key in ("SystemRoot","WINDIR","COMSPEC","TEMP","TMP"):
        if key in os.environ:env[key]=os.environ[key]
    return project,marker,unexpected,env

class Rpc:
    def __init__(self,runtime,project,env,session_id):
        self.proc=subprocess.Popen(
            [str(runtime),"--mode","rpc","--no-ui","--session-id",session_id,"--model","studio/test",
             "--only-mcp","fixture","--approval-mode","always-ask","--no-extensions","--no-skills",
             "--no-rules","--no-context-files","--no-lsp","--no-title"],
            cwd=project,env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,text=True,encoding="utf-8",
        )
        self.events=queue.Queue();self.n=0
        def read():
            for line in self.proc.stdout:
                try:self.events.put(json.loads(line))
                except json.JSONDecodeError:self.events.put({"type":"invalid"})
            self.events.put(None)
        threading.Thread(target=read,daemon=True).start()
    def request(self,typ,**params):
        self.n+=1;identity=str(self.n);out=[]
        self.proc.stdin.write(json.dumps({"type":typ,"id":identity,**params})+"\n");self.proc.stdin.flush()
        end=time.monotonic()+45
        while time.monotonic()<end:
            row=self.events.get(timeout=max(0.1,end-time.monotonic()))
            if row is None:raise RuntimeError("fixture OMP exited")
            if row.get("type") in ("agent_start","tool_execution_start"):
                raise RuntimeError("unexpected agent/tool execution")
            if row.get("type")=="command_output":out.append(row.get("text",""))
            if row.get("type")=="response" and row.get("id")==identity:
                assert row.get("success") is True, "fixture RPC command failed"
                return row.get("data",{}),out
        raise TimeoutError("fixture RPC timed out")
    def close(self):
        self.proc.stdin.close()
        status=self.proc.wait(timeout=20)
        if status!=0:raise RuntimeError("fixture OMP did not exit normally")
    def cleanup(self):
        if self.proc.poll() is None:
            self.proc.kill();self.proc.wait(timeout=5)

def observe(rpc):
    end=time.monotonic()+45
    while time.monotonic()<end:
        state,_=rpc.request("get_state")
        commands,_=rpc.request("get_available_commands")
        names=[t.get("name","") for t in state.get("dumpTools",[]) if t.get("name","").startswith("mcp__fixture")]
        prompts=[p.get("name","") for p in commands.get("commands",[]) if p.get("source")=="mcp_prompt" and p.get("name","").startswith("fixture:")]
        if names and prompts and state.get("isSettled") is True:
            return state,commands,names,prompts
        time.sleep(.35)
    raise RuntimeError("fixture runtime did not expose MCP tool and prompt metadata")

def native(runtime,project,marker,unexpected,env):
    identity=str(uuid.uuid4())
    rpc=Rpc(runtime,project,env,identity)
    try:
        state,commands,names,prompts=observe(rpc)
        assert state["sessionId"]==identity
        assert any(c.get("source")=="builtin" and c.get("name")=="mcp" for c in commands["commands"])
        starts=marker.read_text().count("start")
        print("actual exposed MCP tools:",names,"prompts:",prompts,flush=True)
        for cmd,expected in (("/mcp list","fixture | stdio | enabled"),("/mcp reload","MCP runtime reload requested."),("/mcp reconnect fixture","only available in the TUI client.")):
            result,output=rpc.request("prompt",message=cmd)
            assert result.get("agentInvoked") is False, cmd
            assert any(expected in line for line in output),cmd
            assert marker.read_text().count("start")==starts,cmd
            print("local command:",cmd,"verified no new server start",flush=True)
        assert not unexpected.exists(), unexpected.read_text() if unexpected.exists() else ""
        rpc.close()
    finally:rpc.cleanup()
    new=Rpc(runtime,project,env,identity)
    try:
        state,_,names,prompts=observe(new)
        assert state["sessionId"]==identity
        assert not unexpected.exists()
        print("graceful EOF then same native session ID, MCP evidence received:",names,prompts,flush=True)
        new.close()
    finally:new.cleanup()

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime",required=True,type=Path)
    parser.add_argument("--sha256",required=True)
    parser.add_argument("--studio-test-binary",type=Path)
    args=parser.parse_args()
    runtime=args.runtime.resolve(strict=True)
    with runtime.open("rb") as f:
        actual=hashlib.file_digest(f,"sha256").hexdigest()
    if actual.lower()!=args.sha256.lower():raise SystemExit("refusing runtime: checksum mismatch")
    with tempfile.TemporaryDirectory(prefix="omp-mcp-session-fixture-") as d:
        project,marker,unexpected,env=fixture(Path(d))
        if args.studio_test_binary:
            env["OMP_STUDIO_MCP_TEST_RUNTIME"]=str(runtime)
            env["OMP_STUDIO_MCP_TEST_PROJECT"]=str(project)
            result=subprocess.run([str(args.studio_test_binary.resolve(strict=True)),"--ignored","--exact","rpc::tests::local_omp_mcp_inventory_and_graceful_restart","--nocapture"],env=env,timeout=180)
            assert result.returncode==0, "Rust MCP integration test failed"
            assert marker.exists() and not unexpected.exists(), "fixture not exercised safely"
        else:native(runtime,project,marker,unexpected,env)

if __name__=="__main__":main()
