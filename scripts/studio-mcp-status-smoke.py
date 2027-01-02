#!/usr/bin/env python3
"""Verify optional Studio MCP status on an exact disposable Runtime.
Existing local synthetic MCP fixture only; no prompts, tool invocations, user
credentials or remote model requests. Proxy environment is closed; hosted
acceptance should additionally use a loopback-only namespace/firewall.
"""
from __future__ import annotations
import argparse
from contextlib import contextmanager
import hashlib
import json
import importlib.util
from pathlib import Path
import tempfile
import subprocess
import sys
import time
import uuid

def cleanup_fixture(directory, *, windows=sys.platform == "win32", timeout=30.0):
    # Windows may still hold the embedded native addon briefly while the
    # isolated daemon exits. Wait for normal release; never ignore a lock,
    # terminate unrelated processes, or erase data outside this temp root.
    deadline = time.monotonic() + timeout
    while True:
        try:
            directory.cleanup()
            return
        except PermissionError:
            remaining = deadline - time.monotonic()
            if not windows or remaining <= 0:
                raise
            time.sleep(min(0.25, remaining))

@contextmanager
def fixture_directory(prefix):
    directory = tempfile.TemporaryDirectory(prefix=prefix)
    try:
        yield Path(directory.name)
    finally:
        cleanup_fixture(directory)
        assert not Path(directory.name).exists(), "Fixture directory was not removed"


def isolated_fixture(module, root):
    project, marker, unexpected, env = module.fixture(root)
    # The upstream daemon is profile-independent by default. The fixture
    # owns its endpoint and allows normal short idle shutdown instead.
    env["OMP_DAEMON_DIR"] = str(root / "daemon")
    env["OMP_DAEMON_IDLE_GRACE_MS"] = "1000"
    return project, marker, unexpected, env


def unavailable_fixture(module, root):
    project, marker, unexpected, env = isolated_fixture(module, root)
    fail_gate = root / "initially-unavailable"
    fail_gate.touch()
    server = root / "fixture.py"
    server.write_text(
        "import pathlib,sys\nif pathlib.Path(" + repr(str(fail_gate)) + ").exists(): sys.exit(17)\n" +
        server.read_text(encoding="utf-8"), encoding="utf-8"
    )
    return project, marker, unexpected, env, fail_gate

def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--runtime", required=True, type=Path)
    cli.add_argument("--sha256", required=True)
    cli.add_argument("--stock", action="store_true", help="Verify unpatched Runtime does not report extension")
    cli.add_argument("--studio-test-binary", type=Path, help="also verify the real Rust Agent parser and restart")
    cli.add_argument("--exercise-disconnect", action="store_true", help="explicitly verify reviewed disconnect, only isolated fixture")
    cli.add_argument("--exercise-maintenance", action="store_true", help="verify explicit native restart of one synthetic stdio fixture")
    args = cli.parse_args()
    assert not (args.stock and (args.exercise_disconnect or args.exercise_maintenance))
    runtime = args.runtime.resolve(strict=True)
    if not runtime.is_file():
        raise RuntimeError("Runtime must be a file")
    with runtime.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != args.sha256.lower():
            raise RuntimeError("Runtime digest mismatch")
    source = Path(__file__).with_name("mcp-session-smoke.py")
    spec = importlib.util.spec_from_file_location("mcp_session_fixture", source)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    with fixture_directory("studio-mcp-status-") as tmp:
        project, marker, unexpected, env = isolated_fixture(module, tmp)
        sid = str(uuid.uuid4())
        rpc = module.Rpc(runtime, project, env, sid)
        def request_expect(kind, expected=True, **params):
            rpc.n += 1
            identity = str(rpc.n)
            rpc.proc.stdin.write(json.dumps({"type": kind, "id": identity, **params})+"\n")
            rpc.proc.stdin.flush()
            deadline = time.monotonic() + 30
            while time.monotonic() < deadline:
                frame = rpc.events.get(timeout=max(.1, deadline-time.monotonic()))
                if frame is None:
                    raise RuntimeError("Fixture Runtime exited")
                if frame.get("type") in ("agent_start", "tool_execution_start"):
                    raise RuntimeError("Unexpected agent/tool execution")
                if frame.get("type") == "response" and frame.get("id") == identity:
                    assert frame.get("success") is expected, kind
                    return frame.get("data", {})
            raise TimeoutError(kind)
        try:
            deadline = time.monotonic() + 45
            while time.monotonic() < deadline:
                state, _ = rpc.request("get_state")
                if args.stock:
                    # Wait for actual settled native MCP metadata before the
                    # graceful exit, rather than closing mid-initialization.
                    state, _, _, _ = module.observe(rpc)
                    assert "studioMcp" not in state, "Stock Runtime unexpectedly reports extension"
                    assert marker.exists(), "Stock fixture did not start"
                    print("STOCK_RUNTIME_EXTENSION_ABSENT")
                    break
                observation = state.get("studioMcp")
                assert isinstance(observation, dict) and observation["schema"] == 1
                assert set(observation) == {"schema", "available", "disconnectReview", "omitted", "servers"}
                assert observation["available"] is True
                assert observation["omitted"] == 0
                if any(r["name"] == "fixture" and r["status"] == "connected" and r["toolCount"] == 1
                       for r in observation["servers"]):
                    assert len(observation["servers"]) == 1
                    row = observation["servers"][0]
                    assert set(row) <= {"name", "origin", "status", "transport", "toolCount", "upstream", "maintenance"}
                    assert row["origin"] == "config" and row["transport"] == "stdio"
                    if "upstream" in row:
                        assert set(row["upstream"]) <= {"state", "links", "pid"}
                    print("ACTUAL_PATCHED_MCP_STATUS", row)
                    break
                time.sleep(0.1)
            else:
                raise RuntimeError("Fixture connection did not become visible")
            if not args.stock:
                before = marker.read_text()
                for _ in range(4):
                    rpc.request("get_state")
                assert marker.read_text() == before, "Read-only inspection started another server"
                if args.exercise_maintenance:
                    assert row.get("maintenance") == "restart"
                    request_expect("studio_mcp_maintenance_review", False, name="fixture", action="restart", sessionId="wrong")
                    request_expect("studio_mcp_maintenance_review", False, name="fixture", action="connect", sessionId=sid)
                    review = request_expect("studio_mcp_maintenance_review", name="fixture", action="restart", sessionId=sid)
                    assert marker.read_text() == before
                    request_expect("studio_mcp_maintenance", False, name="fixture", action="connect", sessionId=sid, reviewId=review["reviewId"])
                    request_expect("studio_mcp_maintenance", False, name="fixture", action="restart", sessionId=sid, reviewId=review["reviewId"])
                    assert marker.read_text() == before
                    review = request_expect("studio_mcp_maintenance_review", name="fixture", action="restart", sessionId=sid)
                    result = request_expect("studio_mcp_maintenance", name="fixture", action="restart", sessionId=sid, reviewId=review["reviewId"])
                    assert result["connected"] is True
                    request_expect("studio_mcp_maintenance", False, name="fixture", action="restart", sessionId=sid, reviewId=review["reviewId"])
                    restarted = request_expect("get_state")["studioMcp"]
                    assert any(row["name"] == "fixture" and row["status"] == "connected" for row in restarted["servers"])
                    assert marker.read_text().count("start") > before.count("start"), "Native fixture did not relaunch"
                    before = marker.read_text()
                    print("ACTUAL NATIVE ISOLATED MCP RESTART EXACT REVIEW VERIFIED")
                if args.exercise_disconnect:
                    assert rpc.request("get_state")[0]["studioMcp"]["disconnectReview"] is True
                    request_expect("studio_mcp_disconnect_review", False, name="fixture", sessionId="wrong")
                    review = request_expect("studio_mcp_disconnect_review", name="fixture", sessionId=sid)
                    request_expect("studio_mcp_disconnect", False, name="fixture", sessionId=sid, reviewId="wrong")
                    request_expect("studio_mcp_disconnect", False, name="fixture", sessionId=sid, reviewId=review["reviewId"])
                    review = request_expect("studio_mcp_disconnect_review", name="fixture", sessionId=sid)
                    result = request_expect("studio_mcp_disconnect", name="fixture", sessionId=sid, reviewId=review["reviewId"])
                    assert result["disconnected"] is True
                    request_expect("studio_mcp_disconnect", False, name="fixture", sessionId=sid, reviewId=review["reviewId"])
                    observation = request_expect("get_state")["studioMcp"]
                    assert all(row["name"] != "fixture" or row["status"] == "disconnected" for row in observation["servers"])
                    assert marker.read_text() == before
                    print("ACTUAL NATIVE ISOLATED MCP DISCONNECT EXACT REVIEW VERIFIED")
            assert not unexpected.exists(), "Unexpected fixture method was called"
            rpc.close()
            print("STUDIO_MCP_STATUS_READ_ONLY_VERIFIED")
        finally:
            rpc.cleanup()
    if args.exercise_maintenance:
        with fixture_directory("studio-mcp-connect-") as tmp:
            # Deliberately fail the local fixture until its own temporary gate is removed.
            project, marker, unexpected, env, fail_gate = unavailable_fixture(module, tmp)
            sid = str(uuid.uuid4())
            rpc = module.Rpc(runtime, project, env, sid)
            try:
                deadline = time.monotonic() + 45
                while time.monotonic() < deadline:
                    state = request_expect("get_state")
                    observation = state.get("studioMcp", {})
                    if observation.get("disconnectReview") is True and any(r["name"] == "fixture" and r.get("maintenance") == "connect" for r in observation.get("servers", [])):
                        break
                    time.sleep(.2)
                else:
                    raise RuntimeError("Native known disconnected fixture did not become eligible")
                assert not marker.exists(), "Initial failed fixture unexpectedly became available"
                fail_gate.unlink()
                review = request_expect("studio_mcp_maintenance_review", name="fixture", action="connect", sessionId=sid)
                assert not marker.exists(), "Review unexpectedly started fixture"
                result = request_expect("studio_mcp_maintenance", name="fixture", action="connect", sessionId=sid, reviewId=review["reviewId"])
                assert result["connected"] is True
                request_expect("studio_mcp_maintenance", False, name="fixture", action="connect", sessionId=sid, reviewId=review["reviewId"])
                observation = request_expect("get_state")["studioMcp"]
                assert any(r["name"] == "fixture" and r["status"] == "connected" and r["toolCount"] == 1 for r in observation["servers"])
                assert marker.exists() and not unexpected.exists()
                rpc.close()
                print("ACTUAL NATIVE KNOWN MCP CONNECT EXACT REVIEW VERIFIED")
            finally:
                rpc.cleanup()
    if args.studio_test_binary:
        with fixture_directory("studio-mcp-rust-") as tmp:
            project, marker, unexpected, env = isolated_fixture(module, tmp)
            env["OMP_STUDIO_MCP_TEST_RUNTIME"] = str(runtime)
            env["OMP_STUDIO_MCP_TEST_PROJECT"] = str(project)
            if not args.stock:
                env["OMP_STUDIO_MCP_EXPECT_EXTENSION"] = "1"
                if args.exercise_maintenance:
                    env["OMP_STUDIO_MCP_EXPECT_MAINTENANCE"] = "1"
                    env["OMP_STUDIO_MCP_TEST_MARKER"] = str(marker)
                if args.exercise_disconnect:
                    env["OMP_STUDIO_MCP_EXPECT_DISCONNECT"] = "1"
                    env["OMP_STUDIO_MCP_TEST_MARKER"] = str(marker)
            completed = subprocess.run([
                str(args.studio_test_binary.resolve(strict=True)), "--ignored", "--exact",
                "rpc::tests::local_omp_mcp_inventory_and_graceful_restart",
                "--nocapture", "--test-threads=1"
            ], env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180)
            print(completed.stdout)
            assert completed.returncode == 0 and "1 passed; 0 failed" in completed.stdout
            if not args.stock:
                assert "ACTUAL STUDIO NATIVE MCP MANAGER OBSERVATION VERIFIED" in completed.stdout
                if args.exercise_maintenance:
                    assert "ACTUAL STUDIO NATIVE MCP REVIEWED RESTART ADAPTER VERIFIED" in completed.stdout
                if args.exercise_disconnect:
                    assert "ACTUAL STUDIO NATIVE MCP REVIEWED DISCONNECT ADAPTER VERIFIED" in completed.stdout
            assert marker.exists() and not unexpected.exists()
    if args.studio_test_binary and args.exercise_maintenance:
        with fixture_directory("studio-mcp-connect-rust-") as tmp:
            project, marker, unexpected, env, gate = unavailable_fixture(module, tmp)
            env["OMP_STUDIO_MCP_TEST_RUNTIME"] = str(runtime)
            env["OMP_STUDIO_MCP_TEST_PROJECT"] = str(project)
            env["OMP_STUDIO_MCP_EXPECT_EXTENSION"] = "1"
            env["OMP_STUDIO_MCP_EXPECT_CONNECT"] = "1"
            completed = subprocess.run([
                str(args.studio_test_binary.resolve(strict=True)), "--ignored", "--exact",
                "rpc::tests::local_omp_mcp_inventory_and_graceful_restart", "--nocapture", "--test-threads=1"
            ], env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180)
            print(completed.stdout)
            assert completed.returncode == 0 and "1 passed; 0 failed" in completed.stdout
            assert "ACTUAL STUDIO NATIVE MCP REVIEWED CONNECT ADAPTER VERIFIED" in completed.stdout
            assert marker.exists() and not gate.exists() and not unexpected.exists()
    print("STUDIO_MCP_FIXTURE_TEMP_CLEANUP_VERIFIED", flush=True)

if __name__ == "__main__":
    main()
