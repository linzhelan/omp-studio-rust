#!/usr/bin/env python3
"""Self-owned synthetic local RPC child; no real OMP, model, tools or network."""
import json
from pathlib import Path
import sys
if "--version" in sys.argv:
    print("19.9.2-local-dialog-fixture")
    raise SystemExit(0)
session = sys.argv[sys.argv.index("--session-id") + 1]
trace = Path.cwd() / "approval-fixture-trace.jsonl"
stage = -1
replaced = False

def emit(value):
    print(json.dumps(value, ensure_ascii=False), flush=True)

def record(value):
    with trace.open("a", encoding="utf-8") as f:
        f.write(json.dumps(value, ensure_ascii=False) + "\n")

def response(cmd, data):
    emit({"type": "response", "id": cmd["id"], "command": cmd["type"], "success": True, "data": data})

def request(method, id, **kwargs):
    emit({"type": "extension_ui_request", "method": method, "id": id, **kwargs})

def next_dialog():
    global stage
    stage += 1
    if stage == 0:
        request("input", "input", title="Synthetic text", placeholder="answer")
    elif stage == 1:
        request("editor", "editor", title="Synthetic editor", prefill="old\ntext")
    elif stage == 2:
        request("form", "form", html="""<form>
        <input type="hidden" name="receipt" value="fixture-only">
        <label>Count<input type="number" name="count" min="1" max="4" required></label>
        <label><input type="checkbox" name="features" value="a">A</label>
        <label><input type="checkbox" name="features" value="b">B</label>
        <label><input type="checkbox" name="features" value="c">C</label>
        </form>""")
    elif stage == 3:
        request("ask", "ask", questions=[
            {"id": "multi", "question": "Features", "multi": True,
             "options": [{"label": "A"}, {"label": "B"}], "recommended": 0},
            {"id": "other", "question": "Database",
             "options": [{"label": "SQLite"}, {"label": "Postgres"}]},
        ])
    elif stage == 4:
        request("confirm", "reuse", title="Old cancelled request", message="Never approve")
    elif stage == 5:
        request("input", "secret", title="Synthetic secret request", secret=True, placeholder="must not be captured")
    else:
        record({"complete": True})
        emit({"type": "extension_ui_request", "method": "notify", "id": "notice", "message": "Local dialog fixture complete"})

emit({"type": "ready", "protocolVersion": 1})
for line in sys.stdin:
    cmd = json.loads(line)
    kind = cmd.get("type")
    if kind == "get_state":
        response(cmd, {"sessionId": session, "sessionFile": None, "isSettled": True,
                       "isStreaming": False, "isCompacting": False, "hasPendingAsyncWork": False})
        if cmd["id"] == "fixture-reuse-trigger":
            assert stage == 4 and not replaced
            replaced = True
            request("cancel", "cancel-event", targetId="reuse")
            request("confirm", "reuse", title="Replacement request", message="Explicitly refuse")
    elif kind == "set_ask_dialog":
        assert cmd.get("enabled") is True and stage == -1
        record({"ask_opt_in": True})
        response(cmd, {"enabled": True})
        next_dialog()
    elif kind == "set_subagent_subscription":
        response(cmd, {"level": cmd["level"]})
    elif kind == "get_available_commands":
        response(cmd, {"commands": []})
    elif kind == "get_session_stats":
        response(cmd, {})
    elif kind == "get_subagents":
        response(cmd, {"agents": []})
    elif kind == "extension_ui_response":
        expected = [
            {"id": "input", "value": "local answer"},
            {"id": "editor", "value": "new\ntext"},
            {"id": "form", "data": {"receipt": "fixture-only", "count": 2, "features": ["a", "c"]}},
            {"id": "ask", "answers": [
                {"id": "multi", "selectedOptions": ["A", "B"]},
                {"id": "other", "selectedOptions": [], "customInput": "Custom DB"}
            ]},
            {"id": "reuse", "confirmed": False},
            {"id": "secret", "cancelled": True},
        ]
        assert stage < len(expected) and (stage != 4 or replaced)
        assert cmd == {"type": kind, **expected[stage]}, "Unexpected or stale approval"
        record(cmd)
        next_dialog()
    else:
        raise AssertionError("Unexpected command: " + str(kind))
