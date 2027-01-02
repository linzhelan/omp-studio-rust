#!/usr/bin/env python3
"""Pinned OMP catalog + connection-test fixture. No real account/model request.

python scripts/model-catalog-smoke.py --runtime /path/to/omp \
    --sha256 <verified runtime SHA256> --studio-test-binary /path/to/test-binary

Only a synthetic localhost OpenAI-compatible model-list and chat endpoint
are started. All HTTP proxies point to a closed local port, and the process
environment/profile is disposable and contains no real credentials.
"""
import argparse
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading

class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass
    def send_payload(self, payload, content_type="application/json"):
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)
    def do_GET(self):
        path=self.path.split("?")[0]
        if not path.endswith("/models"):
            # Pinned OMP probes common local-server identity endpoints during
            # discovery. Fixture has only /v1/models and /chat/completions;
            # return known-safe 404s without any account/auth data.
            if path not in ("/", "/.well-known/serviceinfo", "/live", "/v1/cluster/auth", "/v1/system/info", "/version"):
                self.server.invalid += 1
            self.send_error(404)
            return
        self.server.gets += 1
        self.send_payload(json.dumps({"object":"list","data":[
            {"id":"discovered-only","object":"model","owned_by":"fixture",
             "context_length":8192,"context_window":8192,
             "max_output_tokens":1234,"max_completion_tokens":1234}
        ]}).encode())
    def do_POST(self):
        self.server.posts += 1
        try:
            assert self.path.split("?")[0].endswith("/chat/completions")
            n=int(self.headers["Content-Length"])
            assert 0<n<1024*1024
            request=json.loads(self.rfile.read(n))
            assert request["model"]=="discovered-only"
            assert not request.get("tools")
            assert "Reply with exactly OK" in str(request.get("messages"))
        except (ValueError,AssertionError,KeyError):
            self.server.invalid+=1
            self.send_error(400)
            return
        usage={"prompt_tokens":7,"completion_tokens":1,"total_tokens":8}
        base={"id":"fixture-completion","created":0,"model":"discovered-only"}
        if request.get("stream"):
            chunks=[
                {**base,"object":"chat.completion.chunk","choices":[{"index":0,"delta":{"role":"assistant","content":"OK"},"finish_reason":None}]},
                {**base,"object":"chat.completion.chunk","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]},
                {**base,"object":"chat.completion.chunk","choices":[],"usage":usage},
            ]
            self.send_payload(("".join("data: "+json.dumps(c)+"\n\n" for c in chunks)+"data: [DONE]\n\n").encode(),"text/event-stream")
        else:
            self.send_payload(json.dumps({**base,"object":"chat.completion","choices":[{"index":0,"message":{"role":"assistant","content":"OK"},"finish_reason":"stop"}],"usage":usage}).encode())

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--runtime",type=Path,required=True)
    p.add_argument("--sha256",required=True)
    p.add_argument("--studio-test-binary",type=Path,required=True)
    args=p.parse_args()
    runtime=args.runtime.resolve(strict=True)
    with runtime.open("rb") as f:
        assert hashlib.file_digest(f,"sha256").hexdigest().lower()==args.sha256.lower(),"runtime checksum mismatch"
    test=args.studio_test_binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="omp-model-catalog-fixture-") as d:
        root=Path(d); home=root/"home";agent=root/"agent"
        home.mkdir();agent.mkdir()
        server=ThreadingHTTPServer(("127.0.0.1",0),Fixture)
        server.gets=server.posts=server.invalid=0
        threading.Thread(target=server.serve_forever,daemon=True).start()
        (agent/"models.yml").write_text(
            f"""providers:
  my-fixture:
    baseUrl: http://127.0.0.1:{server.server_port}/v1
    api: openai-completions
    auth: none
    discovery:
      type: openai-models-list
    models:
      - id: manual-only
        contextWindow: 4096
        maxTokens: 512
""",encoding="utf-8")
        env={"PATH":os.defpath,"HOME":str(home),"USERPROFILE":str(home),
            "PI_CODING_AGENT_DIR":str(agent),"OMP_AUTH_ENCRYPT":"0",
            "XDG_CONFIG_HOME":str(home/"config"),"XDG_CACHE_HOME":str(home/"cache"),
            "XDG_DATA_HOME":str(home/"data"),"LANG":"C.UTF-8",
            "OMP_STUDIO_LOCAL_TEST_RUNTIME":str(runtime),
            "NO_PROXY":"localhost,127.0.0.1","no_proxy":"localhost,127.0.0.1"}
        for key in ("HTTP_PROXY","HTTPS_PROXY","ALL_PROXY","http_proxy","https_proxy","all_proxy"):
            env[key]="http://127.0.0.1:9"
        for key in ("SystemRoot","WINDIR","COMSPEC","TEMP","TMP"):
            if key in os.environ:
                env[key]=os.environ[key]
        try:
            result=subprocess.run([str(test),"--ignored","--exact",
              "settings::native::tests::official_omp_discovery_catalog_and_probe_loopback","--nocapture"],
                env=env,timeout=150)
            assert result.returncode==0,"actual OMP catalog/probe test failed"
            assert server.gets>=1 and server.posts==1 and server.invalid==0, (server.gets,server.posts,server.invalid)
            print(f"Actual localhost discovery GETs={server.gets}; exact selected model POSTs={server.posts}; invalid={server.invalid}")
        finally:
            server.shutdown();server.server_close()

if __name__=="__main__":
    main()
