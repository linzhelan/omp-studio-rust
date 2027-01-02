#!/usr/bin/env python3
"""Run 14 actual stock OMP Studio fixtures inside a disposable Linux network/PID namespace.

No normal profile, model key, external model, strict runtime, or real project is used.
The caller must bring up only lo; refuse all other network interfaces. The official
v19.9.2 bundle is provided separately, checked for exact size and SHA-256 here.
"""
import argparse
import hashlib
import os
from pathlib import Path
import platform
import re
import selectors
import signal
import socket
import subprocess
import sys
import tempfile

SIZE = 394013200
SHA = "736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f"
REPO = Path(__file__).resolve().parent.parent
SCRIPTS = REPO / "scripts"
SYSTEM_PATH = "/usr/bin:/bin"
PROXY = "http://127.0.0.1:9"
PROXY_KEYS = ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY",
              "http_proxy", "https_proxy", "all_proxy")


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def child_env(root, runtime):
    dirs = {name: root / name for name in ("home", "config", "cache", "data", "tmp", "studio", "project", "bin")}
    for path in dirs.values():
        path.mkdir()
    (dirs["bin"] / "omp").symlink_to(runtime)
    env = {
        "PATH": str(dirs["bin"]) + ":" + SYSTEM_PATH,
        "HOME": str(dirs["home"]), "USERPROFILE": str(dirs["home"]),
        "XDG_CONFIG_HOME": str(dirs["config"]), "XDG_CACHE_HOME": str(dirs["cache"]),
        "XDG_DATA_HOME": str(dirs["data"]), "XDG_STATE_HOME": str(dirs["data"] / "state"),
        "TMPDIR": str(dirs["tmp"]), "TMP": str(dirs["tmp"]), "TEMP": str(dirs["tmp"]),
        "OMP_STUDIO_HOME": str(dirs["studio"]), "PI_CODING_AGENT_DIR": str(root / "agent"),
        "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8", "OMP_AUTH_ENCRYPT": "0",
        "NO_PROXY": "localhost,127.0.0.1", "no_proxy": "localhost,127.0.0.1",
        "OMP_STUDIO_LOCAL_TEST_RUNTIME": str(runtime),
        "OMP_STUDIO_RUNTIME_TEST_BINARY": str(runtime),
        "OMP_STUDIO_RUNTIME_TEST_ROOT": str(root),
    }
    env.update({key: PROXY for key in PROXY_KEYS})
    return env, dirs["project"]


def kill_group(proc):
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    proc.wait()


def checked(label, args, env, cwd, markers=("1 passed; 0 failed",), timeout=240):
    print(f"=== {label} ===", flush=True)
    proc = subprocess.Popen([str(arg) for arg in args], cwd=cwd, env=env,
                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, start_new_session=True)
    try:
        out, _ = proc.communicate(timeout=timeout)
    except BaseException:
        kill_group(proc)
        raise
    output = out.decode("utf-8", errors="replace")
    print(output, end="", flush=True)
    require(proc.returncode == 0, f"{label}: exited {proc.returncode}")
    for marker in markers:
        require(marker in output, f"{label}: missing execution marker {marker!r}")
    require("0 passed; 0 failed" not in output, f"{label}: zero-test filter")
    print(f"PASS stock fixture: {label}", flush=True)
    return output


def exact_test(binary, name, env, cwd):
    result = subprocess.run([str(binary), "--list", "--ignored"], cwd=cwd, env=env,
                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, text=True, timeout=20, check=True)
    matches = [line.removesuffix(": test") for line in result.stdout.splitlines()
               if line.endswith(": test") and line.removesuffix(": test").split("::")[-1] == name]
    require(len(matches) == 1, f"{name}: expected exactly one ignored test, got {matches}")
    return [binary, "--ignored", "--exact", matches[0], "--nocapture", "--test-threads=1"]


def with_server(root, env, cwd, run):
    server = subprocess.Popen([sys.executable, str(SCRIPTS / "rpc-smoke.py"),
                               "--serve-only", env["PI_CODING_AGENT_DIR"]],
                              cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              start_new_session=True)
    try:
        with selectors.DefaultSelector() as sel:
            sel.register(server.stdout, selectors.EVENT_READ)
            require(bool(sel.select(timeout=20)), "loopback fixture did not start")
            line = server.stdout.readline().decode("utf-8", errors="replace").strip()
            require(re.fullmatch(r"READY [1-9][0-9]*", line) is not None,
                    f"unexpected fixture startup: {line}")
            print(line, flush=True)
        run()
        require(server.poll() is None, "loopback fixture exited unexpectedly")
    finally:
        kill_group(server)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--runtime", type=Path, required=True)
    p.add_argument("--studio-test-binary", type=Path, required=True)
    args = p.parse_args()
    require(sys.platform == "linux" and platform.machine() == "x86_64", "Linux x64 only")
    require(os.geteuid() != 0, "fixtures must run unprivileged")
    require(os.environ.get("STUDIO_DISPOSABLE_HOSTED_PROBE") == "1",
            "only for a disposable hosted runner; do not use a real user OS/profile")
    require({name for _, name in socket.if_nameindex()} == {"lo"},
            "refusing host networking; run in a fresh network namespace with only lo")
    runtime = args.runtime.resolve(strict=True)
    binary = args.studio_test_binary.resolve(strict=True)
    require(runtime.is_file() and runtime.stat().st_size == SIZE, "official runtime size mismatch")
    with runtime.open("rb") as f:
        actual = hashlib.file_digest(f, "sha256").hexdigest()
    require(actual == SHA and os.access(runtime, os.X_OK), "official runtime SHA-256/executable mismatch")
    require(binary.is_file() and os.access(binary, os.X_OK), "compiled Studio test binary required")
    print(f"Verified official OMP v19.9.2 Linux x64 ({SIZE} bytes, SHA-256 {SHA}); loopback only.", flush=True)

    # Keeping the fixture root on the verified runtime's filesystem is necessary
    # for the native install fixture's hard-link and no-inode-overwrite proof.
    with tempfile.TemporaryDirectory(prefix="stock-omp-fixtures-", dir=runtime.parent) as tmp:
        top = Path(tmp)
        completed = []

        def group(label, action):
            with tempfile.TemporaryDirectory(prefix=label + "-", dir=top) as directory:
                root = Path(directory)
                env, cwd = child_env(root, runtime)
                action(root, env, cwd)
            completed.append(label)

        for name in ("official_omp_entry_fork_loopback", "official_omp_native_fork_loopback",
                     "official_omp_edit_branch_loopback", "local_omp", "official_omp_commit_loopback"):
            def native(root, env, cwd, name=name):
                with_server(root, env, cwd, lambda: checked(
                    name, exact_test(binary, name, env, cwd), env, cwd))
            group(name, native)

        def script(label, filename, arguments, markers=("1 passed; 0 failed",), timeout=360):
            group(label, lambda root, env, cwd: checked(
                label, [sys.executable, SCRIPTS / filename, *arguments], env, cwd,
                markers=markers, timeout=timeout))

        script("mcp-session", "mcp-session-smoke.py",
               ["--runtime", runtime, "--sha256", SHA, "--studio-test-binary", binary])
        script("agent-hub", "agent-hub-smoke.py",
               [runtime, "--studio-test-binary", binary],
               markers=("1 passed; 0 failed", "PASS adapter actual task", "PASS Studio Agent::start/send/poll"))
        script("rpc-recovery", "rpc-recovery-smoke.py",
               [runtime, "--sha256", SHA, "--studio-test-binary", binary],
               markers=("1 passed; 0 failed", "exactly 2 explicit loopback model requests"))
        script("model-catalog", "model-catalog-smoke.py",
               ["--runtime", runtime, "--sha256", SHA, "--studio-test-binary", binary],
               markers=("1 passed; 0 failed", "exact selected model POSTs=1", "invalid=0"))

        # This script runs the actual native mutation adapter and requires a
        # completion file written by the Rust test body (not just exit status).
        # Its generated synthetic report is independently checked by the parser.
        report = top / "plugin-catalog-fixture.json"
        script("plugin-mutation", "plugin-catalog-smoke.py",
               [runtime, "--sha256", SHA, "--output", report, "--adapter-test-bin", binary],
               markers=("1 passed; 0 failed", "PASS actual scoped plugin mutation adapter: completed native test body marker"),
               timeout=420)
        require(report.is_file(), "synthetic plugin report was not created")

        def plugin_parser(root, env, cwd):
            env["OMP_STUDIO_TEST_PLUGIN_FIXTURE"] = str(report)
            name = "actual_native_fixture_output_is_parsed_selectively"
            checked("plugin-parser", exact_test(binary, name, env, cwd), env, cwd)
        group("plugin-parser", plugin_parser)

        def synthetic(root, env, cwd):
            name = "synthetic_crash_reconnect_never_replays_and_fences_missing_journal"
            checked("synthetic-crash-recovery", exact_test(binary, name, env, cwd), env, cwd)
        group("synthetic-crash-recovery", synthetic)
        script("mcp-diagnostics", "mcp-diagnostics-smoke.py",
               ["--runtime", runtime, "--sha256", SHA, "--studio-test-binary", binary],
               markers=("1 passed; 0 failed", "PASS synthetic native fixture"))

        def install(root, env, cwd):
            name = "official_native_fixture_install_and_diagnose"
            checked("stock-runtime-install", exact_test(binary, name, env, cwd), env, cwd,
                    markers=("1 passed; 0 failed", "official native fixture verified and isolated --version returned"))
        group("stock-runtime-install", install)

        require(len(completed) == 14, f"expected 14 fixtures, completed {len(completed)}")
        print("STOCK OMP 19.9.2: 14/14 exact fixtures verified", flush=True)


if __name__ == "__main__":
    main()
