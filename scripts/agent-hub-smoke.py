#!/usr/bin/env python3
"""Pinned OMP v19.9.2 Agent Hub smoke, local fake model only.

Run: python3 scripts/agent-hub-smoke.py /absolute/path/to/verified/omp
For the full Studio adapter path, build the test binary without running it:
  cargo test --locked --no-run
  python3 scripts/agent-hub-smoke.py /absolute/path/to/omp --studio-test-binary /absolute/path/to/omp_studio-TESTHASH
Use the executable printed by Cargo. The harness checks that the named ignored
Rust test really ran, with a new isolated profile and loopback-only fixture.
No user profile, project, credentials, network provider, or unchecked approvals.
The normal /tan command, task tool and JSONL APIs are the actual runtime paths.
"""
import argparse
import hashlib
import importlib.util
import json
import os
import subprocess
from pathlib import Path
import tempfile
import threading
import time
from http.server import ThreadingHTTPServer
import uuid

spec = importlib.util.spec_from_file_location("studio_rpc_smoke", Path(__file__).with_name("rpc-smoke.py"))
rpc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rpc)

LINUX_SHA = "736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f"
WINDOWS_SHA = "0fa3f975f36b6a82bdf4d5b5bb0dd9250e88934a2f599f7c180481d374735e04"
MODEL, PROVIDER = rpc.MODEL, rpc.PROVIDER
PARENT = "AGENT_SMOKE_PARENT"
CHILD = "AGENT_SMOKE_CHILD"
STEER = "AGENT_SMOKE_STEER"
CANCEL = "AGENT_SMOKE_CANCEL"
TASK = "AGENT_SMOKE_TASK"
TASK_CHILD = "AGENT_SMOKE_TASK_CHILD"

class FixtureHandler(rpc.Handler):
    """Only generates known text and a single tightly scoped native task call."""
    def do_POST(self):
        if self.path.startswith("/fixture/release/"):
            marker = self.path.removeprefix("/fixture/release/")
            if marker not in self.server.release or int(self.headers.get("Content-Length", "0")) != 0:
                self.json_reply({"error": "unknown fixture release"}, 400)
                return
            self.server.release[marker].set()
            self.json_reply({"released": marker})
            return
        try:
            assert self.path.split("?")[0] == "/v1/chat/completions", self.path
            length = int(self.headers.get("Content-Length", "0"))
            assert 0 < length <= 16 * 1024 * 1024
            body = json.loads(self.rfile.read(length))
            assert body.get("model") == MODEL
            last = body["messages"][-1]
            current = rpc.text(last.get("content"))
            system = "\n".join(rpc.text(m.get("content")) for m in body["messages"] if m.get("role") in ("system", "developer"))
            hold = None
            tool = None
            args = None
            if "Name the background agent" in system or "inside <title>" in system or "conversation title" in system.lower():
                reply = "<title>Fixture Agent</title>"
            elif last.get("role") == "tool":
                reply = "Native task parent completed."
            elif STEER in current:
                reply = "Steering received by the real child."
            elif TASK_CHILD in current:
                reply = "Native task child output."
                hold = TASK_CHILD
            elif CANCEL in current:
                reply = "Cancellation fixture must not finish before stop."
                hold = CANCEL
            elif CHILD in current:
                reply = "Native tangent child output."
                hold = CHILD
            elif TASK in current:
                offer = next(t["function"] for t in body.get("tools", []) if t["function"]["name"] == "task")
                props = offer["parameters"]["properties"]
                batch = "tasks" in props
                item_props = props["tasks"]["items"]["properties"] if batch else props
                item = {"agent": "task", "name": "FixtureTask", "solutionSpace": "Only return the given text; no tools or files."}
                item["steps" if "steps" in item_props else "task"] = [TASK_CHILD] if "steps" in item_props else TASK_CHILD
                item = {k: v for k, v in item.items() if k in item_props}
                args = {"context": "Isolated loopback fixture; no tools or file access needed.", "tasks": [item]} if batch else item
                args = {k: v for k, v in args.items() if k in props}
                self.server.task_args = args
                tool, reply = "task", None
            elif PARENT in current:
                reply = "Parent fixture connected."
            else:
                # Auxiliary tiny title generation can differ across platforms.
                # It receives only a known harmless name, never a tool call.
                reply = "<title>Local fixture</title>"
            with self.server.lock:
                self.server.requests.append((last.get("role"), hold or ("task" if tool else "text")))
            cid = "chatcmpl_" + uuid.uuid4().hex
            call_id = "call_" + uuid.uuid4().hex[:12]
            reason = "tool_calls" if tool else "stop"
            message = {"role": "assistant", "content": reply}
            if tool:
                message["tool_calls"] = [{"id": call_id, "type": "function", "function": {"name": tool, "arguments": json.dumps(args)}}]
            if not body.get("stream"):
                if hold:
                    self.server.started[hold].set()
                    self.server.release[hold].wait(20)
                self.json_reply({"id": cid, "object": "chat.completion", "created": 0, "model": MODEL,
                                 "choices": [{"index": 0, "message": message, "finish_reason": reason}], "usage": rpc.USAGE})
                return
            base = {"id": cid, "object": "chat.completion.chunk", "created": 0, "model": MODEL}
            if tool:
                delta = {"role": "assistant", "tool_calls": [{"index": 0, **message["tool_calls"][0]}]}
                rest = None
            else:
                midpoint = min(12, len(reply))
                delta = {"role": "assistant", "content": reply[:midpoint]}
                rest = reply[midpoint:]
            def frame(delta, reason=None):
                return ("data: " + json.dumps({**base, "choices": [{"index": 0, "delta": delta, "finish_reason": reason}]}) + "\n\n").encode()
            prefix = frame(delta)
            suffix = (frame({"content": rest}) if rest else b"") + frame({}, reason)
            suffix += ("data: " + json.dumps({**base, "choices": [], "usage": rpc.USAGE}) + "\n\ndata: [DONE]\n\n").encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(prefix) + len(suffix)))
            self.end_headers()
            self.wfile.write(prefix)
            self.wfile.flush()
            if hold:
                self.server.started[hold].set()
                self.server.release[hold].wait(20)
            self.wfile.write(suffix)
            self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError):
            # Actual cancellation closes the loopback HTTP connection.
            pass
        except (AssertionError, KeyError, ValueError, TypeError, StopIteration) as error:
            self.server.errors.append(str(error))
            self.json_reply({"error": {"message": "Local fixture rejected request", "type": "invalid_request_error"}}, 400)

def server_for(agent):
    agent.mkdir(parents=True, exist_ok=False)
    server = ThreadingHTTPServer(("127.0.0.1", 0), FixtureHandler)
    server.daemon_threads = True
    server.started = {key: threading.Event() for key in (CHILD, CANCEL, TASK_CHILD)}
    server.release = {key: threading.Event() for key in server.started}
    server.lock = threading.Lock()
    server.requests, server.errors, server.task_args = [], [], None
    (agent / "models.yml").write_text(
        "providers:\n  studio:\n    baseUrl: http://127.0.0.1:%d/v1\n"
        "    auth: none\n    api: openai-completions\n    models:\n"
        "      - id: test\n        name: Local Agent fixture\n        reasoning: false\n" % server.server_port,
        encoding="utf-8")
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server

class JournalClient(rpc.Client):
    def __init__(self, *args, server, **kwargs):
        self.journal = []
        self.server = server
        self.tool_starts = {}
        self.approvals = []
        super().__init__(*args, **kwargs)

    def recv(self, deadline):
        f = super().recv(deadline)
        self.journal.append(f)
        if f.get("type") == "tool_execution_start":
            self.tool_starts[f["toolCallId"]] = f
        return f

    def unmanaged_dialog(self, frame):
        # The user's test authorization covers only this one native task call,
        # with byte-for-byte matching fixture parameters. No other approvals.
        if frame.get("type") == "extension_ui_request" and frame.get("method") == "select" and frame.get("approval") is True:
            call = self.tool_starts.get(frame.get("toolCallId"), {})
            if call.get("toolName") == "task" and call.get("args") == self.server.task_args and self.server.task_args:
                options = frame["options"]
                answer = "Approve Once" if "Approve Once" in options else "Approve" if "Approve" in options else None
                if answer:
                    self.send({"type": "extension_ui_response", "id": frame["id"], "value": answer})
                    self.approvals.append((call["toolCallId"], answer))
                    return
        super().unmanaged_dialog(frame)

    def emit(self, command, **params):
        rid = self.new_id()
        self.send({"type": command, "id": rid, **params})
        return rid

    def until(self, predicate, start=0, seconds=45):
        deadline = time.monotonic() + seconds
        offset = start
        while time.monotonic() < deadline:
            for frame in self.journal[offset:]:
                if predicate(frame):
                    return frame
            offset = len(self.journal)
            frame = self.recv(deadline)
            self.unmanaged_dialog(frame)
        raise AssertionError("No matching native frame; recent types: " + repr([f["type"] for f in self.journal[-20:]]))

    def response(self, rid, cmd):
        f = self.until(lambda f: f["type"] == "response" and f.get("id") == rid)
        assert f.get("command") == cmd and f.get("success") is True, f
        return f.get("data")

    def lifecycle(self, start, status, id=None):
        return self.until(lambda f: f["type"] == "subagent_lifecycle" and f["payload"]["status"] == status
                          and (id is None or f["payload"]["id"] == id), start)["payload"]

def isolated_env(root, agent):
    home = root / "home"
    home.mkdir()
    env = {"PATH": os.defpath, "HOME": str(home), "USERPROFILE": str(home),
           "PI_CODING_AGENT_DIR": str(agent), "XDG_CONFIG_HOME": str(home / "config"),
           "XDG_CACHE_HOME": str(home / "cache"), "XDG_DATA_HOME": str(home / "data"),
           "TMPDIR": str(root), "LANG": "C.UTF-8",
           "HTTP_PROXY": "http://127.0.0.1:9", "HTTPS_PROXY": "http://127.0.0.1:9",
           "ALL_PROXY": "http://127.0.0.1:9", "NO_PROXY": "127.0.0.1,localhost",
           "http_proxy": "http://127.0.0.1:9", "https_proxy": "http://127.0.0.1:9",
           "all_proxy": "http://127.0.0.1:9", "no_proxy": "127.0.0.1,localhost"}
    if os.name == "nt":
        for key in ("SystemRoot", "WINDIR", "COMSPEC", "PATHEXT"):
            if key in os.environ: env[key] = os.environ[key]
        env["TEMP"] = env["TMP"] = str(root)
    return env

def active(c, id):
    roster = c.call("get_subagents")["subagents"]
    row = next((r for r in roster if r["id"] == id), None)
    assert row is not None and row["status"] in ("running", "pending"), roster
    assert row.get("sessionFile")
    return row

def observe(c, server, marker, start, id):
    # Native raw child stream must actually reach the observer, not an invented status.
    c.until(lambda f: f["type"] == "subagent_event" and f["payload"]["id"] == id
            and f["payload"]["event"]["type"] == "message_update"
            and f["payload"]["event"].get("assistantMessageEvent", {}).get("type") == "text_delta", start)
    assert server.started[marker].is_set(), marker
    progress = c.until(lambda f: f["type"] == "subagent_progress" and f["payload"]["progress"]["id"] == id, start)["payload"]
    assert progress["progress"]["status"] in ("running", "pending", "completed", "failed", "aborted")
    return progress

def verified_runtime(omp):
    omp = Path(omp).resolve(strict=True)
    expected = WINDOWS_SHA if os.name == "nt" else LINUX_SHA
    hasher = hashlib.sha256()
    with omp.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            hasher.update(chunk)
    digest = hasher.hexdigest()
    assert digest == expected, "Only the pinned official v19.9.2 x64 binary is accepted"
    return omp

def smoke(omp, include_task):
    omp = verified_runtime(omp)
    with tempfile.TemporaryDirectory(prefix="omp-agent-hub-smoke-") as temp:
        root = Path(temp)
        project, agent = root / "project", root / "agent"
        project.mkdir()
        server = server_for(agent)
        c = None
        try:
            c = JournalClient(omp, isolated_env(root, agent), project, str(uuid.uuid4()), server=server)
            initial = c.connect()
            catalog = c.call("get_available_commands")["commands"]
            assert any(row["name"] == "tan" for row in catalog), "Native /tan unavailable"
            assert c.call("set_subagent_subscription", level="events") == {"level": "events"}
            assert c.call("get_subagents")["subagents"] == []
            reply, _ = c.run_prompt(PARENT)
            assert "Parent fixture connected." in reply, reply
            assert c.call("get_state")["sessionFile"]
            print("PASS pinned binary / real native command catalog / event subscription / parent session", flush=True)

            start = len(c.journal)
            rid = c.emit("prompt", message="/tan " + CHILD, streamingBehavior="followUp")
            began = c.lifecycle(start, "started")
            child = began["id"]
            c.response(rid, "prompt")
            observe(c, server, CHILD, start, child)
            row = active(c, child)
            before = c.call("get_subagent_messages", subagentId=child, fromByte=0)
            assert before["sessionFile"] == row["sessionFile"] and before["nextByte"] >= 0
            steering = c.emit("steer_subagent", subagentId=child, message=STEER)
            server.release[CHILD].set()
            c.response(steering, "steer_subagent")
            c.lifecycle(start, "completed", child)
            after = c.call("get_subagent_messages", subagentId=child, fromByte=before["nextByte"])
            assert after["nextByte"] >= after["fromByte"] and after["sessionFile"] == before["sessionFile"]
            entire = c.call("get_subagent_messages", subagentId=child, fromByte=0)
            serialized = json.dumps(entire["messages"], ensure_ascii=False)
            assert "Native tangent child output." in serialized, serialized[-1000:]
            assert STEER in serialized, "Steering acknowledgment did not reach the actual child transcript"
            assert not any(w["id"] == child for w in c.call("get_subagents")["subagents"])
            print("PASS native /tan lifecycle / active roster / raw message stream / progress / incremental transcript / steer admission and transcript", flush=True)

            start = len(c.journal)
            rid = c.emit("prompt", message="/tan " + CANCEL, streamingBehavior="followUp")
            began = c.lifecycle(start, "started")
            stopped = began["id"]
            c.response(rid, "prompt")
            observe(c, server, CANCEL, start, stopped)
            active(c, stopped)
            assert c.call("set_paused", paused=True) == {"paused": True}
            assert c.call("get_state")["paused"] is True
            assert c.call("set_paused", paused=False) == {"paused": False}
            assert c.call("cancel_subagent", subagentId=stopped) == {"cancelled": True}
            server.release[CANCEL].set()
            c.lifecycle(start, "aborted", stopped)
            assert c.call("cancel_subagent", subagentId=stopped) == {"cancelled": False}
            assert not any(w["id"] == stopped for w in c.call("get_subagents")["subagents"])
            print("PASS actual process-wide pause/resume / hard cancellation / idempotent false no-op", flush=True)

            if include_task:
                start = len(c.journal)
                rid = c.emit("prompt", message=TASK, streamingBehavior="followUp")
                began = c.lifecycle(start, "started")
                task_id = began["id"]
                assert began.get("parentToolCallId") in c.tool_starts, began
                assert c.tool_starts[began["parentToolCallId"]]["toolName"] == "task"
                observe(c, server, TASK_CHILD, start, task_id)
                row = active(c, task_id)
                assert row["parentToolCallId"] == began["parentToolCallId"]
                server.release[TASK_CHILD].set()
                c.lifecycle(start, "completed", task_id)
                c.response(rid, "prompt")
                result = c.until(lambda f: f["type"] == "prompt_result" and f.get("id") == rid)
                assert result["status"] == "completed", result
                print("PASS actual native task tool parentToolCallId / child progress and stream / completion", flush=True)

            assert not server.errors, server.errors
            c.close()
            c = None
        finally:
            for release in server.release.values():
                release.set()
            if c is not None and c.p.poll() is None:
                try: c.close()
                except Exception as exc: print("cleanup:", exc, flush=True)
            server.shutdown()
            server.server_close()

def run_studio_test(omp, binary):
    omp = verified_runtime(omp)
    binary = Path(binary).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="omp-studio-agent-smoke-") as temp:
        root = Path(temp)
        project, agent = root / "project", root / "agent"
        project.mkdir()
        server = server_for(agent)
        env = isolated_env(root, agent)
        env["OMP_AGENT_HUB_TEST_RUNTIME"] = str(omp)
        env["OMP_AGENT_HUB_TEST_PROJECT"] = str(project)
        env["OMP_AGENT_HUB_FIXTURE_PORT"] = str(server.server_port)
        try:
            result = subprocess.run([str(binary), "--ignored", "--exact", "rpc::agent_smoke::local_agent_hub",
                                     "--nocapture", "--test-threads=1"], env=env, cwd=project,
                                    timeout=180, capture_output=True, text=True)
            print(result.stdout, end="", flush=True)
            if result.stderr:
                print(result.stderr, end="", flush=True)
            assert result.returncode == 0 and "1 passed; 0 failed" in result.stdout and "PASS adapter actual task" in result.stdout, "Rust native test did not run successfully"
            assert not server.errors, server.errors
            print("PASS Studio Agent::start/send/poll native Agent Hub adapter", flush=True)
        finally:
            for release in server.release.values():
                release.set()
            server.shutdown()
            server.server_close()

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runtime", type=Path)
    parser.add_argument("--skip-task", action="store_true", help="only smoke native /tan controls")
    parser.add_argument("--studio-test-binary", type=Path, help="run the compiled Rust test executable against a fresh isolated fixture")
    args = parser.parse_args()
    if args.studio_test_binary:
        run_studio_test(args.runtime, args.studio_test_binary)
    else:
        smoke(args.runtime, not args.skip_task)
