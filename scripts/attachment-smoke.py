#!/usr/bin/env python3
"""OMP 19.9.2 attachment contract smoke, using only synthetic fixtures and loopback.

Usage: python3 scripts/attachment-smoke.py /verified/path/omp
Optional --prepared-payload is a *synthetic* JSON prompt from the attachment
compression unit harness (never use production/user data). The localhost model
checks actual image delivery and an oversized project text file @ reference.
RPC v2 chunks stdout only: input stays one JSONL frame.
"""
import argparse
import base64
import importlib.util
import json
import os
from pathlib import Path
import struct
import tempfile
import threading
import time
import uuid
import zlib
from http.server import ThreadingHTTPServer

spec=importlib.util.spec_from_file_location("rpc_smoke",Path(__file__).with_name("rpc-smoke.py"))
rpc=importlib.util.module_from_spec(spec)
spec.loader.exec_module(rpc)
IMAGE_PROBE="STUDIO_ATTACHMENT_IMAGE_PROBE"
TEXT_PROBE="STUDIO_ATTACHMENT_TEXT_PROBE"
FILE_MARKER="STUDIO_ATTACHMENT_FILE_CONTENT_MARKER_7A96"
FRAME=1024*1024

def png(width,height):
    """Deterministic generated noise; no source images or user data."""
    state=0x12345678
    raw=bytearray()
    for _ in range(height):
        raw.append(0)
        for _ in range(width):
            state^=(state<<13)&0xffffffff;state^=state>>17;state^=(state<<5)&0xffffffff
            raw.extend((state&255,(state>>8)&255,(state>>16)&255))
    def chunk(k,v):
        return struct.pack(">I",len(v))+k+v+struct.pack(">I",zlib.crc32(k+v)&0xffffffff)
    return b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",width,height,8,2,0,0,0))+chunk(b"IDAT",zlib.compress(raw))+chunk(b"IEND",b"")

class Handler(rpc.Handler):
    def do_POST(self):
        try:
            assert self.path.split("?")[0].endswith("/chat/completions")
            length=int(self.headers.get("Content-Length","0"))
            assert 0<length<=16*1024*1024
            request=json.loads(self.rfile.read(length))
            assert request.get("model")==rpc.MODEL
            users=[m.get("content") for m in request.get("messages",[]) if m.get("role")=="user"]
            full=rpc.text(users[-1]) if users else ""
            tool=None
            if IMAGE_PROBE in full:
                images=[p for content in users if isinstance(content,list) for p in content if isinstance(p,dict) and p.get("type")=="image_url"]
                assert len(images)==1, "expected one in-band image at loopback model"
                value=images[0]["image_url"]["url"]
                assert value.startswith("data:image/"),"image was not sent in-band"
                data=base64.b64decode(value.split(",",1)[1],validate=True)
                assert data.startswith(b"\x89PNG\r\n\x1a\n") or data.startswith(b"\xff\xd8") or data.startswith(b"RIFF"),"invalid received image bytes"
                self.server.proofs.append(("image",len(data)))
                reply="NATIVE_IMAGE_OK"
            elif any(TEXT_PROBE in rpc.text(v) for v in users):
                expanded=[rpc.text(v) for v in users if FILE_MARKER in rpc.text(v)]
                assert len(expanded)==1 and '<file path="./large.txt">' in expanded[0], "native @ expansion missing"
                assert len(expanded[0].encode())<FRAME, "unsafe unbounded fixture expansion"
                self.server.proofs.append(("reference",len(expanded[0].encode())))
                reply="NATIVE_REFERENCE_OK"
            else:
                raise AssertionError("unexpected synthetic prompt")
            cid="chatcmpl-"+uuid.uuid4().hex[:12]
            base={"id":cid,"object":"chat.completion.chunk","created":0,"model":rpc.MODEL}
            finish="tool_calls" if tool else "stop"
            message={"role":"assistant","content":reply}
            delta={"role":"assistant","content":reply}
            if tool:
                message={"role":"assistant","content":None,"tool_calls":[tool]}
                delta={"role":"assistant","tool_calls":[{"index":0,**tool}]}
            if not request.get("stream",False):
                self.json_reply({"id":cid,"object":"chat.completion","created":0,"model":rpc.MODEL,"choices":[{"index":0,"message":message,"finish_reason":finish}],"usage":rpc.USAGE})
                return
            chunks=[{**base,"choices":[{"index":0,"delta":delta,"finish_reason":None}]},
                    {**base,"choices":[{"index":0,"delta":{},"finish_reason":finish}]},
                    {**base,"choices":[],"usage":rpc.USAGE}]
            self.respond(("".join("data: "+json.dumps(c)+"\n\n" for c in chunks)+"data: [DONE]\n\n").encode(),content_type="text/event-stream")
        except (AssertionError,ValueError,KeyError,TypeError) as exc:
            self.json_reply({"error":{"message":str(exc),"type":"invalid_request_error"}},400)

class Client(rpc.Client):
    def __init__(self,omp,env,project,session_id,readonly=False):
        if not readonly:
            super().__init__(omp,env,project,session_id)
            return
        self.project=project;self.session_id=session_id
        self.frames=rpc.Queue();self.diagnostics=[];self.seq=0
        self.protocol_v2=False;self.chunk=None
        self.p=rpc.subprocess.Popen([str(omp),"--mode","rpc-ui","--session-id",session_id,
             "--model",f"{rpc.PROVIDER}/{rpc.MODEL}","--approval-mode","always-ask","--no-tools"],
             cwd=project,env=env,stdin=rpc.subprocess.PIPE,stdout=rpc.subprocess.PIPE,
             stderr=rpc.subprocess.PIPE,start_new_session=os.name!="nt")
        threading.Thread(target=self.read_stdout,daemon=True).start()
        threading.Thread(target=self.read_stderr,daemon=True).start()
    def recv(self,deadline):
        f=super().recv(deadline)
        if f.get("type")=="ready":
            self.max_frame=f["maxFrameBytes"]
            self.max_logical=f["maxReassembledFrameBytes"]
            assert self.max_frame==FRAME and self.max_logical==64*1024*1024 and 2 in f["supportedProtocolVersions"],f
        return f
    def invoke(self,message,images=None,expected_read=False,diagnostic_large=False):
        rid=self.new_id()
        request={"id":rid,"type":"prompt","message":message,"streamingBehavior":"followUp"}
        if images: request["images"]=images
        physical=len((json.dumps(request,ensure_ascii=False)+"\n").encode())
        assert physical<=(self.max_logical if diagnostic_large else self.max_frame),(physical,self.max_frame)
        self.send(request)
        deadline=time.monotonic()+90
        ack=False;settled=False;result=False;texts=[];read_seen=False
        while time.monotonic()<deadline:
            f=self.recv(deadline)
            self.unmanaged_dialog(f)
            k=f["type"]
            if k=="tool_execution_start":
                assert expected_read and f["toolName"]=="read",f
                args=f["args"]
                assert args["path"]=="./large.txt" and args["offset"]==1 and args["limit"]==1,args
                read_seen=True
            if k=="response" and f.get("id")==rid:
                assert f["success"],f
                ack=True
            elif k=="message_end" and f.get("message",{}).get("role")=="assistant":
                texts.append(rpc.text(f["message"].get("content")))
            elif k=="prompt_result" and f.get("id")==rid:
                assert f["status"]=="completed",f
                result=True;settled=f.get("sessionSettled",False)
            elif k=="session_settled" and result:
                settled=True
            if ack and result and settled: break
        assert ack and result and settled and read_seen==expected_read
        return "\n".join(texts).strip(),physical

def smoke(omp,prepared,original_image=None,probe_large=False):
    original=original_image.read_bytes() if original_image else png(800,800)
    assert len(original)>FRAME
    if prepared:
        prompt=json.loads(prepared.read_text(encoding="utf-8"))
        assert prompt["message"]==IMAGE_PROBE and len(prompt["images"])==1
        images=prompt["images"]
    else:
        small=png(480,480)
        images=[{"type":"image","mimeType":"image/png","data":base64.b64encode(small).decode()}]
    prepared_bytes=len(base64.b64decode(images[0]["data"],validate=True))
    assert 0<prepared_bytes<len(original)
    with tempfile.TemporaryDirectory(prefix="omp-attachment-smoke-") as directory:
        root=Path(directory);home=root/"home";agent=root/"agent";project=root/"project"
        home.mkdir();agent.mkdir();project.mkdir()
        file=project/"large.txt";file.write_text(FILE_MARKER+"\n"+"a "*550_000,encoding="utf-8")
        assert file.stat().st_size>FRAME
        server=ThreadingHTTPServer(("127.0.0.1",0),Handler);server.proofs=[]
        (agent/"models.yml").write_text("providers:\n  studio:\n"+f"    baseUrl: http://127.0.0.1:{server.server_port}/v1\n"+
            "    auth: none\n    api: openai-completions\n    models:\n      - id: test\n        name: Synthetic vision fixture\n        reasoning: false\n        input: [text, image]\n        contextWindow: 1048576\n        maxTokens: 4096\n      - id: text-only\n        name: Synthetic text fixture\n        reasoning: false\n        input: [text]\n",encoding="utf-8")
        threading.Thread(target=server.serve_forever,daemon=True).start()
        env={"PATH":os.defpath,"HOME":str(home),"USERPROFILE":str(home),"PI_CODING_AGENT_DIR":str(agent),
             "XDG_CONFIG_HOME":str(root/"config"),"XDG_CACHE_HOME":str(root/"cache"),"XDG_DATA_HOME":str(root/"data"),
             "TMPDIR":str(root),"NO_PROXY":"127.0.0.1,localhost","no_proxy":"127.0.0.1,localhost","LANG":"C.UTF-8"}
        env.update({k:"http://127.0.0.1:9" for k in ("HTTP_PROXY","HTTPS_PROXY","ALL_PROXY","http_proxy","https_proxy","all_proxy")})
        if os.name=="nt":
            for key in ("SystemRoot","WINDIR","COMSPEC","PATHEXT","TEMP","TMP","PATH"):
                if key in os.environ:env[key]=os.environ[key]
        c=None
        try:
            c=Client(omp,env,project,str(uuid.uuid4()))
            state=c.connect()
            assert "image" in state["model"]["input"],state["model"]
            catalog=c.call("get_available_models")["models"]
            assert "image" in next(m for m in catalog if m["id"]=="test" and m["provider"]=="studio")["input"]
            assert "image" not in next(m for m in catalog if m["id"]=="text-only" and m["provider"]=="studio")["input"]
            reply,wire=c.invoke(IMAGE_PROBE,images)
            assert reply=="NATIVE_IMAGE_OK",reply
            print(f"PASS original generated image {len(original)} bytes; explicit candidate {prepared_bytes} bytes; physical JSONL {wire}/{c.max_frame}; native model received image {server.proofs[-1][1]} bytes",flush=True)
            c.close();c=None
            if probe_large:
                # Diagnostic only: the server's hard stdin cap is logical
                # 64MiB; the app deliberately adheres to recommended 1MiB.
                c=Client(omp,env,project,str(uuid.uuid4()));c.connect()
                reply,wire=c.invoke(IMAGE_PROBE,[{"type":"image","mimeType":"image/png","data":base64.b64encode(original).decode()}],diagnostic_large=True)
                assert reply=="NATIVE_IMAGE_OK" and wire>FRAME
                print(f"DIAGNOSTIC official runtime accepted unchunked {wire} bytes despite recommended {FRAME}; not a Studio default",flush=True)
                c.close();c=None
            c=Client(omp,env,project,str(uuid.uuid4()));c.connect()
            reply,wire=c.invoke(TEXT_PROBE+' @"./large.txt"',expected_read=False)
            assert reply=="NATIVE_REFERENCE_OK",reply
            print(f"PASS actual large file {file.stat().st_size} bytes; @ reference physical JSONL {wire}/{c.max_frame}; native @ expansion delivered marker in {server.proofs[-1][1]} bytes without a tool call",flush=True)
            c.close();c=None
            c=Client(omp,env,project,str(uuid.uuid4()),readonly=True);c.connect()
            reply,wire=c.invoke(TEXT_PROBE+' @"./large.txt"')
            assert reply=="NATIVE_REFERENCE_OK",reply
            print(f"PASS native --no-tools @ expansion delivered marker in {server.proofs[-1][1]} bytes with no tool call",flush=True)
            c.close();c=None
        finally:
            try:
                if c is not None and c.p.poll() is None:c.close()
            finally:
                server.shutdown();server.server_close()

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__);p.add_argument("runtime",type=Path);p.add_argument("--prepared-payload",type=Path)
    p.add_argument("--original-image",type=Path,help="synthetic original used by the Rust preparation harness")
    p.add_argument("--probe-unrecommended-large",action="store_true",help="diagnostic synthetic >1MiB input; not application behavior")
    a=p.parse_args();smoke(a.runtime.resolve(strict=True),a.prepared_payload,a.original_image,a.probe_unrecommended_large)
