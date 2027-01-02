#!/usr/bin/env python3
"""Run the real Rust Agent recovery test with a verified, isolated OMP binary.

Example (supply the published hash for your exact platform):
  python3 scripts/rpc-recovery-smoke.py /path/to/omp --sha256 HEX --studio-test-binary /path/to/test-binary

The native child uses a disposable local-only model and no credentials. The
runner rejects any unexpected extra inference requests (e.g. auto-replay).
"""
import argparse
import hashlib
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import threading


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("runtime", type=Path)
    ap.add_argument("--sha256", required=True, help="Verified published executable SHA-256")
    ap.add_argument("--studio-test-binary", type=Path, required=True)
    args = ap.parse_args()
    runtime = args.runtime.resolve(strict=True)
    test = args.studio_test_binary.resolve(strict=True)
    if not runtime.is_file() or not test.is_file():
        ap.error("provide regular runtime and test executable files")
    with runtime.open("rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    if digest != args.sha256.lower():
        ap.error("runtime SHA-256 does not match; refusing to execute")
    fixture = runpy.run_path(str(Path(__file__).with_name("rpc-smoke.py")))
    count = []
    lock = threading.Lock()
    handler = fixture["Handler"]
    original = handler.do_POST

    def observed(self):
        if self.path.split("?")[0].endswith("/chat/completions"):
            with lock:
                count.append("completion")
        return original(self)

    handler.do_POST = observed
    with tempfile.TemporaryDirectory(prefix="omp-recovery-") as tmp:
        root = Path(tmp).resolve()
        for name in ("project", "agent", "home", "config", "cache", "data", "tmp"):
            (root / name).mkdir()
        server = fixture["start_server"](root / "agent")
        env = {
            "PATH": os.defpath,
            "HOME": str(root / "home"),
            "USERPROFILE": str(root / "home"),
            "PI_CODING_AGENT_DIR": str(root / "agent"),
            "XDG_CONFIG_HOME": str(root / "config"),
            "XDG_CACHE_HOME": str(root / "cache"),
            "XDG_DATA_HOME": str(root / "data"),
            "TMPDIR": str(root / "tmp"),
            "TEMP": str(root / "tmp"),
            "TMP": str(root / "tmp"),
            "LANG": "C.UTF-8",
            "NO_PROXY": "localhost,127.0.0.1",
            "no_proxy": "localhost,127.0.0.1",
            "OMP_RECOVERY_TEST_RUNTIME": str(runtime),
            "OMP_RECOVERY_TEST_PROJECT": str(root / "project"),
            "OMP_RECOVERY_FIXTURE_PORT": str(server.server_port),
        }
        # Retain only OS/dynamic-loader paths, not ambient provider tokens.
        for key in ("SystemRoot", "SYSTEMROOT", "WINDIR", "LD_LIBRARY_PATH"):
            if key in os.environ:
                env[key] = os.environ[key]
        for key in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy",
                    "https_proxy", "all_proxy"):
            env[key] = "http://127.0.0.1:9"
        try:
            result = subprocess.run(
                [str(test), "--ignored", "--exact",
                 "rpc::recovery::official_local_journal_binding_and_crash_recovery",
                 "--nocapture"], cwd=root / "project", env=env,
                capture_output=True, text=True, timeout=180
            )
            print(result.stdout, end="")
            print(result.stderr, end="")
            if result.returncode or "1 passed; 0 failed" not in result.stdout:
                raise SystemExit("Actual Rust recovery test failed or did not run")
            with lock:
                if len(count) != 2:
                    raise SystemExit(f"Expected precisely two explicit local model requests, got {len(count)}")
            print("Native recovery: exactly 2 explicit loopback model requests; no replay or missing-journal transmission.")
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    main()
