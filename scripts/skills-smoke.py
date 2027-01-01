#!/usr/bin/env python3
"""Native OMP v19.9.2 Skills smoke: local data, loopback model, no tool execution.

Use only a verified official executable:
    python3 scripts/skills-smoke.py /absolute/path/to/omp

Optional --fixture is for a disposable GUI fixture which this script explicitly
marks via --init-gui-fixture. It refuses arbitrary user profiles.
The model server asserts that native /skill: invocation injects the actual
SKILL.md body into a user message; no remote service or tool calls.
"""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import uuid
from http.server import ThreadingHTTPServer

SPEC = importlib.util.spec_from_file_location("rpc_smoke", Path(__file__).with_name("rpc-smoke.py"))
rpc = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rpc)
NAMES = {"global": "studio-fixture-global", "project": "studio-fixture-project"}
MARKERS = {"global": "STUDIO_SKILL_GLOBAL_V2", "project": "STUDIO_SKILL_PROJECT_V1"}
SENTINEL = ".studio-synthetic-skills-smoke"
SENTINEL_TEXT = "Synthetic OMP Studio Skills fixture; no real credentials.\n"

def body(scope):
    return (f"---\nname: {NAMES[scope]}\n"
            f"description: Harmless {scope} Studio Skills acceptance fixture.\n"
            f"---\n# Studio {scope} fixture\n"
            f"When invoked, reply with {MARKERS[scope]} only.\n"
            "Never invoke tools or run commands.\n")

class SkillHandler(rpc.Handler):
    def do_POST(self):
        try:
            assert self.path.split("?")[0].endswith("/chat/completions")
            size=int(self.headers.get("Content-Length", "0"))
            assert 0 < size <= 16 * 1024 * 1024
            request=json.loads(self.rfile.read(size))
            assert request.get("model") == rpc.MODEL
            users=[rpc.text(m.get("content")) for m in request.get("messages",[]) if m.get("role")=="user"]
            scope=next((s for s in NAMES if any(f"STUDIO_NATIVE_PROBE_{s.upper()}" in t for t in users)),None)
            assert scope is not None, "missing explicit synthetic invocation argument"
            # Only actual native-injected content can supply the body marker:
            # the submitted user prompt contains the scope name and unique
            # probe argument, not this marker or the SKILL.md text.
            assert any(MARKERS[scope] in t and "Never invoke tools or run commands." in t for t in users), \
                f"native skill body missing for {scope}"
            self.server.proofs.append(scope)
            print(f"MODEL_RECEIVED_NATIVE_SKILL_{scope.upper()}",flush=True)
            reply=f"NATIVE_SKILL_{scope.upper()}_OK"
            cid="chatcmpl-"+uuid.uuid4().hex[:12]
            base={"id":cid,"object":"chat.completion.chunk","created":0,"model":rpc.MODEL}
            if not request.get("stream",False):
                self.json_reply({"id":cid,"object":"chat.completion","created":0,"model":rpc.MODEL,
                  "choices":[{"index":0,"message":{"role":"assistant","content":reply},"finish_reason":"stop"}],"usage":rpc.USAGE})
                return
            chunks=[
                {**base,"choices":[{"index":0,"delta":{"role":"assistant","content":reply},"finish_reason":None}]},
                {**base,"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]},
                {**base,"choices":[],"usage":rpc.USAGE},
            ]
            self.respond(("".join("data: "+json.dumps(c)+"\n\n" for c in chunks)+"data: [DONE]\n\n").encode(),
                         content_type="text/event-stream")
        except (AssertionError,KeyError,ValueError,TypeError) as exc:
            self.json_reply({"error":{"message":f"synthetic skill fixture rejected request: {exc}","type":"invalid_request_error"}},400)

def environment(root,agent):
    home=root/"home"
    home.mkdir(exist_ok=True)
    for name in ["cache","config","data","runtime"]:
        (root/name).mkdir(exist_ok=True)
    (root/"runtime").chmod(0o700)
    env={"PATH":os.defpath,"HOME":str(home),"USERPROFILE":str(home),"PI_CODING_AGENT_DIR":str(agent),
         "PI_EDIT_VARIANT":"sloppy","XDG_CONFIG_HOME":str(root/"config"),"XDG_CACHE_HOME":str(root/"cache"),
         "XDG_DATA_HOME":str(root/"data"),"XDG_RUNTIME_DIR":str(root/"runtime"),"TMPDIR":str(root),
         "NO_PROXY":"127.0.0.1,localhost","no_proxy":"127.0.0.1,localhost","LANG":"C.UTF-8"}
    env.update({key:"http://127.0.0.1:9" for key in ("HTTP_PROXY","HTTPS_PROXY","ALL_PROXY","http_proxy","https_proxy","all_proxy")})
    if os.name=="nt":
        for key in ("SystemRoot","WINDIR","COMSPEC","PATHEXT","TEMP","TMP","PATH"):
            if key in os.environ: env[key]=os.environ[key]
    return env

def mark_gui_fixture(root):
    # Explicitly restrict reuse to the known disposable GUI-fixture shape.
    root=root.resolve(strict=True)
    profile=root/"ui/profile/studio.json"
    assert profile.is_file() and not profile.is_symlink()
    data=json.loads(profile.read_text(encoding="utf-8"))
    assert data["sessions"][0]["title"]=="原生工作台 · 历史验收"
    assert all((root/s).is_dir() and not (root/s).is_symlink() for s in ("agent","global-source","project-source","ui/project"))
    for scope in NAMES:
        source=root/f"{scope}-source"/"SKILL.md"
        assert NAMES[scope] in source.read_text(encoding="utf-8"), "not synthetic fixture"
    (root/SENTINEL).write_text(SENTINEL_TEXT,encoding="utf-8")

def server_for_fixture(root):
    root=root.resolve(strict=True)
    sentinel=root/SENTINEL
    assert sentinel.is_file() and not sentinel.is_symlink() and sentinel.read_text(encoding="utf-8")==SENTINEL_TEXT
    agent=root/"agent"
    assert agent.is_dir() and not agent.is_symlink()
    server=ThreadingHTTPServer(("127.0.0.1",0),SkillHandler)
    server.proofs=[]
    config=agent/"models.yml"
    # A previously run probe leaves an isolated loopback-only configuration.
    assert not config.is_symlink()
    if config.exists():
        assert config.is_file()
        old=config.read_text(encoding="utf-8")
        assert old.startswith("providers:\n  studio:\n    baseUrl: http://127.0.0.1:") and "auth: none" in old and "id: test" in old
    config.write_text("providers:\n  studio:\n"+f"    baseUrl: http://127.0.0.1:{server.server_port}/v1\n"+
                      "    auth: none\n    api: openai-completions\n    models:\n      - id: test\n        name: Local deterministic skills test\n        reasoning: false\n",
                      encoding="utf-8")
    thread=threading.Thread(target=server.serve_forever,daemon=True)
    thread.start()
    print(f"READY {server.server_port}",flush=True)
    return server

def probe(omp,root,expected,project):
    root=root.resolve(strict=True);project=project.resolve(strict=True)
    assert root in project.parents
    agent=root/"agent"
    server=server_for_fixture(root)
    env=environment(root,agent)
    version=subprocess.check_output([str(omp),"--version"],cwd=project,env=env,text=True,timeout=30).strip()
    assert "19.9.2" in version, version
    c=None
    try:
        c=rpc.Client(omp,env,project,str(uuid.uuid4()))
        c.connect()
        commands=c.call("get_available_commands")["commands"]
        discovered={r["name"].removeprefix("/") for r in commands}
        for scope,name in NAMES.items():
            assert (f"skill:{name}" in discovered)==(scope in expected),(scope,sorted(n for n in discovered if n.startswith("skill:")))
        print("PASS OMP "+version+" skill commands: "+", ".join(sorted(n for n in discovered if n.startswith("skill:studio-fixture-"))),flush=True)
        # Each native invocation gets a fresh session: the loopback proof
        # must be from that turn, not a previous skill body's history.
        c.close();c=None
        for scope in sorted(expected):
            c=rpc.Client(omp,env,project,str(uuid.uuid4()));c.connect()
            reply,approvals=c.run_prompt(f"/skill:{NAMES[scope]} STUDIO_NATIVE_PROBE_{scope.upper()}")
            assert reply==f"NATIVE_SKILL_{scope.upper()}_OK" and not approvals,(reply,approvals)
            c.close();c=None
            print(f"PASS native explicit {scope} invocation, body reached localhost model; no tool approvals",flush=True)
        assert sorted(server.proofs)==sorted(expected),server.proofs
    finally:
        try:
            if c is not None and c.p.poll() is None:
                c.close()
        finally:
            server.shutdown();server.server_close()

def serve_gui(root):
    server=server_for_fixture(root)
    try:
        threading.Event().wait()
    except KeyboardInterrupt:
        pass
    finally:
        server.shutdown();server.server_close()

def smoke(omp):
    with tempfile.TemporaryDirectory(prefix="omp-native-skills-") as name:
        root=Path(name)
        (root/SENTINEL).write_text(SENTINEL_TEXT,encoding="utf-8")
        agent=root/"agent";project=root/"project";agent.mkdir();project.mkdir()
        # Native name need not equal its folder: prove the project's alias.
        folders={"global":NAMES["global"],"project":"studio-folder-alias"}
        for scope,base in (("global",agent),("project",project/".omp")):
            disabled=base/".studio-disabled-skills"/folders[scope]
            disabled.mkdir(parents=True)
            (disabled/"SKILL.md").write_text(body(scope),encoding="utf-8")
        probe(omp,root,set(),project)
        for scope,base in (("global",agent),("project",project/".omp")):
            (base/"skills").mkdir()
            (base/".studio-disabled-skills"/folders[scope]).rename(base/"skills"/folders[scope])
        probe(omp,root,{"global","project"},project)
        (agent/"skills"/NAMES["global"]).rename(agent/".studio-disabled-skills"/NAMES["global"])
        probe(omp,root,{"project"},project)

if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runtime",type=Path)
    parser.add_argument("--init-gui-fixture",type=Path)
    parser.add_argument("--fixture",type=Path)
    parser.add_argument("--serve-gui",type=Path,help="run loopback model for a marked disposable GUI fixture")
    parser.add_argument("--expect",choices=["none","global","project","both"],default="both")
    args=parser.parse_args()
    omp=args.runtime.resolve(strict=True)
    if args.init_gui_fixture:
        mark_gui_fixture(args.init_gui_fixture)
    elif args.serve_gui:
        serve_gui(args.serve_gui)
    elif args.fixture:
        expected=({"global","project"} if args.expect=="both" else set() if args.expect=="none" else {args.expect})
        probe(omp,args.fixture,expected,args.fixture.resolve()/"ui/project")
    else:
        smoke(omp)
