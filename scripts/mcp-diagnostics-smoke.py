#!/usr/bin/env python3
"""Run real OMP isolated MCP-diagnostic Rust adapter test with synthetic services.
No model/tool call, unknown external program, user credentials or project data.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

SERVER = r'''import json, pathlib, sys, time
root=pathlib.Path(sys.argv[1]); mode=sys.argv[2]
with (root/(mode+".starts")).open("a") as f: f.write("start\n")
if mode=="broken":
    print("SYNTHETIC_MCP_SECRET_SHOULD_NEVER_BE_LOGGED",file=sys.stderr,flush=True)
    sys.exit(7)
if mode=="slow":
    time.sleep(45)
    sys.exit(0)
for line in sys.stdin:
    try:
        row=json.loads(line); method=row.get("method")
        if "id" not in row: continue
        if method=="server/discover":
            print(json.dumps({"jsonrpc":"2.0","id":row["id"],"error":{"code":-32601,"message":"fixture uses initialize"}}),flush=True)
            continue
        if method=="initialize":
            result={"protocolVersion":row["params"]["protocolVersion"],"capabilities":{"tools":{}},"serverInfo":{"name":"synthetic","version":"1"}}
        elif method=="tools/list":
            result={"tools":[{"name":mode+"_echo","description":"Synthetic fixture; never execute","inputSchema":{"type":"object","properties":{}}}]}
        elif method=="prompts/list": result={"prompts":[]}
        elif method=="resources/list": result={"resources":[]}
        elif method=="resources/templates/list": result={"resourceTemplates":[]}
        elif method=="ping": result={}
        else:
            (root/"unexpected").write_text(str(method))
            print(json.dumps({"jsonrpc":"2.0","id":row["id"],"error":{"code":-32601,"message":"fixture blocks execution"}}),flush=True)
            continue
        print(json.dumps({"jsonrpc":"2.0","id":row["id"],"result":result}),flush=True)
    except Exception as e:
        (root/"unexpected").write_text(type(e).__name__)
'''


def fixture(root):
    home, agent, project = root/"home", root/"agent", root/"project"
    for path in (home, agent, project/".omp", root/"tmp"):
        path.mkdir(parents=True)
    server=root/"fixture_server.py"
    server.write_text(SERVER,encoding="utf-8")
    (agent/"models.yml").write_text(
        "providers:\n  studio:\n    baseUrl: http://127.0.0.1:9/v1\n    api: openai-completions\n    auth: none\n    models:\n"
        "      - id: test\n        name: Local fixture\n        reasoning: false\n        input: [text]\n        contextWindow: 8000\n        maxTokens: 1024\n",
        encoding="utf-8",
    )
    (agent/"config.yml").write_text("mcp:\n  shared: false\ntools:\n  commands: false\n", encoding="utf-8")
    def service(mode):
        return {"type":"stdio","command":sys.executable,"args":[str(server),str(root),mode],"enabled":True}
    (agent/"mcp.json").write_text(json.dumps({"mcpServers":{"same":service("user")}}),encoding="utf-8")
    (project/".omp/mcp.json").write_text(json.dumps({"mcpServers":{
        "same":service("project"),"broken":service("broken"),"slow":service("slow"),"unused":service("unused"),
    }}),encoding="utf-8")
    env={"PATH":os.defpath,"HOME":str(home),"USERPROFILE":str(home),"PI_CODING_AGENT_DIR":str(agent),
         "OMP_AUTH_ENCRYPT":"0","LANG":"C.UTF-8","TMPDIR":str(root/"tmp"),
         "XDG_CONFIG_HOME":str(home/"config"),"XDG_CACHE_HOME":str(home/"cache"),"XDG_DATA_HOME":str(home/"data")}
    env.update({key:"http://127.0.0.1:9" for key in ("http_proxy","https_proxy","all_proxy","HTTP_PROXY","HTTPS_PROXY","ALL_PROXY")})
    env["no_proxy"]=env["NO_PROXY"]="127.0.0.1,localhost"
    if os.name=="nt":
        for key in ("SystemRoot","WINDIR","COMSPEC","TEMP","TMP","PATHEXT","PATH"):
            if key in os.environ: env[key]=os.environ[key]
    return env


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime",type=Path,required=True)
    parser.add_argument("--sha256",required=True)
    parser.add_argument("--studio-test-binary",type=Path,required=True)
    args=parser.parse_args()
    runtime=args.runtime.resolve(strict=True)
    binary=args.studio_test_binary.resolve(strict=True)
    with runtime.open("rb") as f:
        assert hashlib.file_digest(f,"sha256").hexdigest().lower()==args.sha256.lower(),"Runtime checksum mismatch"
    with tempfile.TemporaryDirectory(prefix="omp-mcp-diagnostics-smoke-") as directory:
        root=Path(directory)
        env=fixture(root)
        env["OMP_STUDIO_MCP_DIAG_RUNTIME"]=str(runtime)
        env["OMP_STUDIO_MCP_DIAG_FIXTURE"]=str(root)
        run=subprocess.run([str(binary),"actual_native_mcp_diagnostic_history_fixture","--ignored","--nocapture"],
                           cwd=root/"project",env=env,capture_output=True,text=True,timeout=160)
        # Only fixture stdout and synthetic error markers are local. Do not
        # print arbitrary command outputs as diagnostics.
        print(run.stdout)
        assert run.returncode==0, "native/adapter integration test failed"
        assert "SYNTHETIC_MCP_SECRET" not in run.stdout+run.stderr
        assert not (root/"unused.starts").exists()
        assert not (root/"unexpected").exists()
        for name in ("project","user","broken","slow"):
            assert (root/(name+".starts")).is_file(), f"missing actual {name} service invocation"
        print("PASS synthetic native fixture: both scopes, failed and cancelled targets, unrelated service never started, no tool invocation or raw failure text.")
if __name__=="__main__":
    main()
