#!/usr/bin/env python3
"""Offline OMP v19.9.2 JSONL smoke test using only the Python standard library.

Use a verified official OMP executable. This creates a disposable agent profile
and project, and a localhost-only deterministic OpenAI-compatible server. No
production account credentials or model API are needed.

  python3 scripts/rpc-smoke.py /absolute/path/to/omp
  python3 scripts/rpc-smoke.py --serve-only /new/temporary/agent-directory

The second mode is for running the Rust app (or its ignored local_omp smoke)
against the same loopback model: set PI_CODING_AGENT_DIR to that isolated
directory, isolate HOME/XDG_* and choose studio/test. Stop the server manually.
The protocol/model fixture follows upstream v19.9.2:
packages/coding-agent/test/rpc-wire/fake-openai-server.ts and
sdk/rust/omp-rpc/tests/smoke.rs (MIT).
"""
import argparse
import base64
import json
import os
from pathlib import Path
from queue import Queue, Empty
import signal
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import uuid


MODEL = "test"
PROVIDER = "studio"
WRITE_CONTENT = "written by local deterministic model\n"
BLOCKED_COMMAND = "printf denied > denied.txt"
USAGE = {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}


def text(content):
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "".join(p.get("text", "") for p in content if isinstance(p, dict))
    return ""


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def respond(self, data, status=200, content_type="application/json"):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
        self.wfile.flush()

    def json_reply(self, data, status=200):
        self.respond(json.dumps(data).encode(), status)

    def do_GET(self):
        if self.path.split("?")[0].endswith("/models"):
            self.json_reply({"object": "list", "data": [
                {"id": MODEL, "object": "model", "owned_by": PROVIDER}
            ]})
        else:
            self.json_reply({"error": {"message": "unknown local endpoint"}}, 404)

    def do_POST(self):
        try:
            assert self.path.split("?")[0].endswith("/chat/completions")
            length = int(self.headers.get("Content-Length", "0"))
            assert 0 < length <= 16 * 1024 * 1024
            body = json.loads(self.rfile.read(length))
            assert body.get("model") == MODEL, "unexpected model"
            last = body["messages"][-1]
            reply_text, tool, args = "Studio connected.", None, None
            current = text(last.get("content"))
            if last.get("role") == "tool":
                reply_text = "tool said: " + current[:2000]
            elif last.get("role") == "user":
                if "PHASE6_EDITED_REQUEST" in current:
                    user_history = [text(item.get("content")) for item in body["messages"]
                                    if item.get("role") == "user"]
                    assert any("PHASE6_PREFIX" in item for item in user_history), "edit branch lost earlier context"
                    assert not any("PHASE6_EDIT_TARGET" in item or "PHASE6_LATER" in item for item in user_history), "edit branch retained old/later request"
                    assert sum("PHASE6_EDITED_REQUEST" in item for item in user_history) == 1, "edited request duplicated"
                    reply_text = "Edit prefix verified."
                elif "PHASE5_CHECK_PREFIX" in current:
                    history = json.dumps(body["messages"], ensure_ascii=False)
                    assert "PHASE5_EARLY_CONTEXT" in history, "fork lost selected prefix"
                    assert "PHASE5_LATER_CONTEXT" not in history, "fork retained newer messages"
                    reply_text = "Prefix preserved."
                elif "Staged Git patch (untrusted data):" in current:
                    assert "+change only staged content" in current, "missing real staged patch"
                    assert "diff --git a/fixture.txt b/fixture.txt" in current
                    assert not body.get("tools"), "commit draft request unexpectedly offered tools"
                    entire_request = json.dumps(body)
                    assert "UNSTAGED_DO_NOT_SEND_OMP_FIXTURE" not in entire_request
                    assert "UNTRACKED_DO_NOT_SEND_OMP_FIXTURE" not in entire_request
                    reply_text = "Studio connected."
                elif "SMOKE_READ" in current:
                    tool, args = "read", {"path": "fixture.txt"}
                elif "SMOKE_WRITE" in current:
                    tool, args = "write", {"path": "written.txt", "content": WRITE_CONTENT}
                elif "SMOKE_DENY" in current:
                    tool, args = "bash", {"command": BLOCKED_COMMAND}
            if tool:
                offered = {t.get("function", {}).get("name") for t in body.get("tools", [])}
                assert tool in offered, f"fixture tool {tool} was not offered"
            call_id = "call_" + uuid.uuid4().hex[:12]
            cid = "chatcmpl_" + uuid.uuid4().hex[:12]
            finish_reason = "tool_calls" if tool else "stop"
            msg = {"role": "assistant", "content": reply_text}
            if tool:
                msg = {"role": "assistant", "content": None, "tool_calls": [{
                    "id": call_id, "type": "function",
                    "function": {"name": tool, "arguments": json.dumps(args)}
                }]}
            if not body.get("stream", False):
                self.json_reply({"id": cid, "object": "chat.completion", "created": 0, "model": MODEL,
                                 "choices": [{"index": 0, "message": msg, "finish_reason": finish_reason}],
                                 "usage": USAGE})
                return
            base = {"id": cid, "object": "chat.completion.chunk", "created": 0, "model": MODEL}
            delta = {"role": "assistant", "content": reply_text}
            if tool:
                delta = {"role": "assistant", "tool_calls": [{
                    "index": 0, "id": call_id, "type": "function",
                    "function": {"name": tool, "arguments": json.dumps(args)}
                }]}
            chunks = [
                {**base, "choices": [{"index": 0, "delta": delta, "finish_reason": None}]},
                {**base, "choices": [{"index": 0, "delta": {}, "finish_reason": finish_reason}]},
                {**base, "choices": [], "usage": USAGE},
            ]
            payload = "".join("data: " + json.dumps(c) + "\n\n" for c in chunks) + "data: [DONE]\n\n"
            self.respond(payload.encode(), content_type="text/event-stream")
        except (AssertionError, KeyError, ValueError, TypeError) as exc:
            self.json_reply({"error": {"message": f"local fixture rejected request: {exc}", "type": "invalid_request_error"}}, 400)


def start_server(agent_dir):
    agent_dir.mkdir(parents=True, exist_ok=True)
    config = agent_dir / "models.yml"
    if config.exists():
        raise SystemExit("Use a fresh disposable directory; refusing to replace existing models.yml")
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    try:
        with config.open("x", encoding="utf-8") as f:
            f.write(
                "providers:\n"
                "  studio:\n"
                f"    baseUrl: http://127.0.0.1:{server.server_port}/v1\n"
                "    auth: none\n"
                "    api: openai-completions\n"
                "    models:\n"
                "      - id: test\n"
                "        name: Local deterministic test\n"
                "        reasoning: false\n"
            )
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        print(f"READY {server.server_port}", flush=True)
        return server
    except BaseException:
        server.server_close()
        raise


class Client:
    def __init__(self, omp, env, project, session_id):
        self.project = project
        self.session_id = session_id
        self.frames = Queue()
        self.diagnostics = []
        self.seq = 0
        self.protocol_v2 = False
        self.chunk = None
        self.p = subprocess.Popen(
            [str(omp), "--mode", "rpc-ui", "--session-id", session_id,
             "--model", f"{PROVIDER}/{MODEL}", "--approval-mode", "always-ask"],
            cwd=project, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, start_new_session=os.name != "nt",
        )
        threading.Thread(target=self.read_stdout, daemon=True).start()
        threading.Thread(target=self.read_stderr, daemon=True).start()

    def read_stdout(self):
        for line in self.p.stdout:
            try:
                if len(line) > 1024 * 1024:
                    raise ValueError("physical RPC frame too large")
                self.frames.put(json.loads(line))
            except Exception as exc:
                self.frames.put(exc)
                break
        self.frames.put(None)

    def read_stderr(self):
        for line in self.p.stderr:
            self.diagnostics.append(line.decode(errors="replace").strip()[:1000])
            del self.diagnostics[:-30]

    def send(self, obj):
        self.p.stdin.write((json.dumps(obj, ensure_ascii=False) + "\n").encode())
        self.p.stdin.flush()

    def new_id(self):
        self.seq += 1
        return f"smoke-{self.seq}"

    def recv(self, deadline):
        while True:
            try:
                got = self.frames.get(timeout=max(0.01, deadline-time.monotonic()))
            except Empty:
                raise AssertionError("RPC timeout: " + "\n".join(self.diagnostics))
            assert got is not None, "RPC closed: " + "\n".join(self.diagnostics)
            if isinstance(got, Exception):
                raise got
            assert isinstance(got, dict) and isinstance(got.get("type"), str)
            if got["type"] != "rpc_chunk":
                assert self.chunk is None, "interrupted RPC chunk"
                return got
            assert self.protocol_v2
            i, n, length = got["index"], got["count"], got["byteLength"]
            assert isinstance(i, int) and isinstance(n, int) and isinstance(length, int)
            assert 0 <= i < n <= 1024 and 0 < length <= 64 * 1024 * 1024
            if self.chunk is None:
                assert i == 0
                self.chunk = (got["chunkId"], n, length, [])
            key, count, size, segments = self.chunk
            assert (key, count, size, len(segments)) == (got["chunkId"], n, length, i)
            segments.append(base64.b64decode(got["data"], validate=True))
            assert sum(map(len, segments)) <= size
            if len(segments) == count:
                payload = b"".join(segments)
                self.chunk = None
                assert len(payload) == size
                result = json.loads(payload)
                assert result["type"] != "rpc_chunk"
                return result

    def unmanaged_dialog(self, frame):
        if frame.get("type") == "extension_ui_request" and frame.get("method") in (
            "confirm", "select", "input", "editor", "ask", "form"
        ):
            self.send({"type": "extension_ui_response", "id": frame["id"], "cancelled": True})
            raise AssertionError("Unexpected interactive request; cancelled without approval")

    def call(self, command, **params):
        rid = self.new_id()
        self.send({"type": command, "id": rid, **params})
        deadline = time.monotonic() + 90
        while time.monotonic() < deadline:
            f = self.recv(deadline)
            self.unmanaged_dialog(f)
            if f["type"] == "response" and f.get("id") == rid:
                assert f["command"] == command and f["success"], f
                return f.get("data")
        raise AssertionError(f"Timed out awaiting {command}")

    def connect(self):
        deadline = time.monotonic() + 90
        while time.monotonic() < deadline:
            frame = self.recv(deadline)
            self.unmanaged_dialog(frame)
            if frame["type"] == "ready":
                assert 2 in frame.get("supportedProtocolVersions", [])
                break
        else:
            raise AssertionError("no ready frame")
        result = self.call("negotiate_protocol", protocolVersion=2)
        assert result["protocolVersion"] == 2
        self.protocol_v2 = True
        s = self.call("get_state")
        assert s["sessionId"] == self.session_id
        assert s["model"]["provider"] == PROVIDER and s["model"]["id"] == MODEL, s.get("model")
        return s

    def run_prompt(self, message, expected_tool=None):
        """Only allow the known disposable write fixture; deny the known bash fixture.

        This is explicit test input, not automatic approval for arbitrary tool calls.
        All unknown interactive requests are cancelled.
        """
        rid = self.new_id()
        self.send({"id": rid, "type": "prompt", "message": message, "streamingBehavior": "followUp"})
        deadline = time.monotonic() + 90
        ack, result, settled = False, None, False
        events, texts, calls, approvals = [], [], {}, []
        while time.monotonic() < deadline:
            f = self.recv(deadline)
            k = f["type"]
            events.append(k)
            if k == "tool_execution_start":
                calls[f["toolCallId"]] = f
            elif k == "message_end" and f.get("message", {}).get("role") == "assistant":
                texts.append(text(f["message"].get("content")))
            elif k == "extension_ui_request" and f.get("method") == "select" and f.get("approval") is True:
                call = calls.get(f.get("toolCallId"), {})
                args = call.get("args") or {}
                allowed = (expected_tool == "write" and call.get("toolName") == "write"
                           and args.get("path") in ("written.txt", str(self.project / "written.txt"))
                           and args.get("content") == WRITE_CONTENT)
                blocked = (expected_tool == "bash" and call.get("toolName") == "bash"
                           and args.get("command") == BLOCKED_COMMAND)
                if not (allowed or blocked):
                    self.unmanaged_dialog(f)
                options = f["options"]
                if blocked:
                    assert "Deny" in options
                    answer = "Deny"
                elif "Approve Once" in options:
                    answer = "Approve Once"
                else:
                    assert "Approve" in options
                    answer = "Approve"
                self.send({"type": "extension_ui_response", "id": f["id"], "value": answer})
                approvals.append((call["toolName"], answer))
            else:
                self.unmanaged_dialog(f)
            if k == "response" and f.get("id") == rid:
                assert f["command"] == "prompt" and f["success"], f
                ack = True
            elif k == "prompt_result" and f.get("id") == rid:
                assert ack, "prompt result arrived before ack"
                assert f["status"] == "completed", f
                result = f
                settled = f.get("sessionSettled", False)
            elif k == "session_settled" and result:
                settled = True
            if ack and result and settled:
                break
        assert ack and result and settled, f"turn did not settle: {events}"
        assert "message_update" in events and "message_end" in events, events
        if expected_tool:
            assert any(c.get("toolName") == expected_tool for c in calls.values()), calls
            assert "tool_execution_end" in events
        if expected_tool == "bash":
            assert ("bash", "Deny") in approvals
        return "\n".join(texts), approvals

    def close(self):
        if self.p.stdin:
            self.p.stdin.close()
        try:
            code = self.p.wait(timeout=15)
        except subprocess.TimeoutExpired:
            if os.name == "nt":
                self.p.kill()
            else:
                try:
                    os.killpg(self.p.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            self.p.wait(timeout=5)
            raise AssertionError("OMP did not terminate on stdin EOF")
        assert code == 0, f"OMP exited {code}: " + "\n".join(self.diagnostics)


def smoke(omp):
    omp = Path(omp).resolve(strict=True)
    assert omp.is_file()
    with tempfile.TemporaryDirectory(prefix="omp-rpc-smoke-") as root:
        root = Path(root)
        home, agent, project = root / "home", root / "agent", root / "project"
        home.mkdir()
        project.mkdir()
        (project / "fixture.txt").write_text("isolated read fixture\n", encoding="utf-8")
        server = start_server(agent)
        env = {
            "PATH": os.defpath, "HOME": str(home), "USERPROFILE": str(home),
            "PI_CODING_AGENT_DIR": str(agent), "PI_EDIT_VARIANT": "sloppy",
            "XDG_CONFIG_HOME": str(home / "config"), "XDG_CACHE_HOME": str(home / "cache"),
            "XDG_DATA_HOME": str(home / "data"), "TMPDIR": str(root),
            "NO_PROXY": "127.0.0.1,localhost", "LANG": "C.UTF-8",
        }
        if os.name == "nt":
            for key in ("SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "TEMP", "TMP", "PATH"):
                if key in os.environ:
                    env[key] = os.environ[key]
        sid = str(uuid.uuid4())
        c = None
        try:
            c = Client(omp, env, project, sid)
            state = c.connect()
            assert state.get("isStreaming") is False
            c.call("get_available_commands")
            c.call("set_subagent_subscription", level="progress")
            models = c.call("get_available_models")
            assert any(m["provider"] == PROVIDER and m["id"] == MODEL for m in models["models"])
            reply, _ = c.run_prompt("hello")
            assert "Studio connected." in reply
            print("PASS ready / v2 / state / models / streaming / settled", flush=True)
            reply, _ = c.run_prompt("SMOKE_READ", "read")
            assert "isolated read fixture" in reply, reply
            print("PASS read tool", flush=True)
            c.run_prompt("SMOKE_WRITE", "write")
            assert (project / "written.txt").read_text(encoding="utf-8") == WRITE_CONTENT
            print("PASS write tool", flush=True)
            c.run_prompt("SMOKE_DENY", "bash")
            assert not (project / "denied.txt").exists(), "denied command unexpectedly executed"
            print("PASS explicit tool denial", flush=True)
            before = c.call("get_state")["messageCount"]
            assert before > 0
            c.close()
            c = Client(omp, env, project, sid)
            after = c.connect()["messageCount"]
            assert after >= before, (before, after)
            c.close()
            c = None
            print("PASS session resume without replay / graceful close", flush=True)
        finally:
            if c is not None and c.p.poll() is None:
                try:
                    c.close()
                except Exception as e:
                    print(f"cleanup: {e}", flush=True)
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("runtime", nargs="?")
    parser.add_argument("--serve-only", type=Path)
    args = parser.parse_args()
    if args.serve_only is not None:
        if args.runtime:
            parser.error("choose runtime or --serve-only")
        server = start_server(args.serve_only.resolve())
        try:
            threading.Event().wait()
        except KeyboardInterrupt:
            pass
        finally:
            server.shutdown()
            server.server_close()
    elif args.runtime:
        smoke(args.runtime)
    else:
        parser.error("provide a verified OMP executable or --serve-only")
