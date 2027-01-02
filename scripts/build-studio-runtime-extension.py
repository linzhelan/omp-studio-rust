#!/usr/bin/env python3
"""Build the separately selected Studio Runtime extension on a disposable x64 host.
Never installs this executable, overwrites an existing Runtime, reads user profiles,
or publishes anything. Pins source, patch, native package and Bun version.
"""
from __future__ import annotations
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import urllib.request
import urllib.parse

SOURCE = "7b1cdd452dae9650787ed1a42058ea1ee646d643"
TAG = "v19.9.2"
PATCH_SHA = "b042e360109aa2b18e000340ba8a0b1ef9f839fb7e501b3f4124bf65986f1fce"
NATIVE = {
    "linux": ("linux-x64", "RyAW0cOBVI+Z9gGrx7/1arGTKGq48P0d/r0RT3xnXeU6a/UwaDtW9rDeIdH/4JA58xAz+ZhHl8zVKt2wW7Fzmw=="),
    "win32": ("win32-x64", "c+6r0BWhlQzrrpbYLWVVprZahMP6B2sYlqjylE0BCCgRRYeCsuEPTDl/GqbJlOBjJ6sJbCKm1g+B706i7MVAXg=="),
}
ROOT = Path(__file__).resolve().parents[1]

def digest(path, algorithm="sha256"):
    with path.open("rb") as f:
        return hashlib.file_digest(f, algorithm).hexdigest()

def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--workspace", type=Path, required=True, help="new disposable directory")
    ap.add_argument("--source-repo", type=Path, help="optional already fetched pinned local source (cloned, never modified)")
    ap.add_argument("--native-archive", type=Path, help="optional already fetched native npm archive, still hash verified")
    ap.add_argument("--offline-cache", type=Path, help="optional previously fetched Bun cache, requires local source and archive")
    args = ap.parse_args()
    if args.offline_cache:
        require(args.source_repo and args.native_archive, "Offline build requires local source and native archive")
    require(sys.platform in NATIVE and platform.machine().lower() in {"x86_64", "amd64"}, "Linux/Windows x64 only")
    work = args.workspace.resolve()
    require(not work.exists(), "disposable workspace must not exist")
    patch = ROOT / "runtime-extension/patches/0001-studio-mcp-status.patch"
    require(digest(patch) == PATCH_SHA, "Runtime seam SHA256 mismatch")
    native_tag, native_integrity = NATIVE[sys.platform]
    bun = shutil.which("bun")
    git = shutil.which("git")
    require(bun and git, "Bun 1.5.0 and Git are required")
    work.mkdir(parents=True)
    home = work / "home"
    home.mkdir()
    # No inherited profile, provider credentials or CI tokens for dependency/build subprocesses.
    env = {k: os.environ[k] for k in ("PATH", "SystemRoot", "WINDIR", "COMSPEC", "PATHEXT") if k in os.environ}
    # A managed build host may need its ordinary non-authenticated HTTP proxy.
    # Never copy proxy userinfo or forward a user credential.
    for key in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"):
        if value := os.environ.get(key):
            parsed = urllib.parse.urlsplit(value)
            if parsed.scheme in {"http", "https"} and parsed.hostname and parsed.username is None and parsed.password is None:
                env[key] = value
    for key in ("NO_PROXY", "no_proxy"):
        if key in os.environ:
            env[key] = os.environ[key]
    env.update({"HOME": str(home), "USERPROFILE": str(home), "XDG_CONFIG_HOME": str(home/"config"),
                "XDG_CACHE_HOME": str(home/"cache"), "XDG_DATA_HOME": str(home/"data"),
                "BUN_INSTALL_CACHE_DIR": str(work/"bun-cache"), "GIT_TERMINAL_PROMPT": "0",
                "LANG": "C.UTF-8", "TMPDIR": str(work/"tmp"), "TMP": str(work/"tmp"), "TEMP": str(work/"tmp")})
    (work/"tmp").mkdir()
    def run(argv, cwd=work, capture=False):
        p = subprocess.run([str(a) for a in argv], cwd=cwd, env=env, check=True,
                           stdout=subprocess.PIPE if capture else None, text=True)
        return p.stdout.strip() if capture else None
    require(run([bun, "--version"], capture=True) == "1.5.0", "Bun version must be exactly 1.5.0")
    source = work/"upstream"
    if args.source_repo:
        local = args.source_repo.resolve(strict=True)
        require(run([git, "rev-parse", "HEAD"], local, True) == SOURCE, "Local source checkout is not the pin")
        run([git, "clone", "--config", "core.autocrlf=false", "--config", "core.longpaths=true", "--no-local", "--depth", "1", local, source])
    else:
        run([git, "clone", "--config", "core.autocrlf=false", "--config", "core.longpaths=true", "--depth", "1", "--branch", TAG, "https://github.com/can1357/oh-my-pi.git", source])
    require(run([git, "rev-parse", "HEAD"], source, True) == SOURCE, "Pinned upstream changed")
    run([git, "remote", "set-url", "--push", "origin", "DISABLED"], source)
    run([git, "apply", "--check", patch], source)
    run([git, "apply", patch], source)
    run([git, "diff", "--check"], source)
    install = [bun, "install", "--frozen-lockfile", "--ignore-scripts"]
    if args.offline_cache:
        install += ["--offline", f"--cache-dir={args.offline_cache.resolve(strict=True)}"]
    run(install, source)
    run([bun, "--cwd=packages/collab-web", "run", "gen:export-viewer"], source)
    run([bun, "--cwd=packages/coding-agent", "run", "check:types"], source)
    run([bun, "test", "packages/coding-agent/test/studio-mcp-status.test.ts", "packages/coding-agent/test/studio-mcp-disconnect.test.ts",
         "packages/coding-agent/test/studio-mcp-maintenance.test.ts", "packages/coding-agent/test/rpc-wire/generated.test.ts"], source)

    archive = work / "native.tgz"
    url = f"https://registry.npmjs.org/@oh-my-pi/pi-natives-{native_tag}/-/pi-natives-{native_tag}-19.9.2.tgz"
    if args.native_archive:
        known = args.native_archive.resolve(strict=True)
        require(known.is_file() and known.stat().st_size <= 500_000_000, "Native archive invalid")
        with known.open("rb") as inp, archive.open("xb") as out:
            shutil.copyfileobj(inp, out)
    else:
        proxies = {kind: env.get(kind+"_proxy", env.get(kind.upper()+"_PROXY")) for kind in ("http", "https")}
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({k:v for k,v in proxies.items() if v}))
        with opener.open(url, timeout=120) as response, archive.open("xb") as out:
            require(response.geturl().startswith("https://registry.npmjs.org/"), "Unexpected native package redirect")
            total = 0
            while chunk := response.read(1024*1024):
                total += len(chunk)
                require(total <= 500_000_000, "Native npm package too large")
                out.write(chunk)
    with archive.open("rb") as f:
        actual = base64.b64encode(hashlib.file_digest(f, "sha512").digest()).decode()
    require(actual == native_integrity, "Pinned native npm package integrity mismatch")
    addon = f"pi_natives.{native_tag}.node"
    out_path = source/"packages/natives/native"/addon
    with tarfile.open(archive) as tar:
        entries = [m for m in tar.getmembers() if m.name == f"package/{addon}"]
        require(len(entries) == 1 and entries[0].isfile() and entries[0].size < 500_000_000, "Native addon member mismatch")
        with tar.extractfile(entries[0]) as inp, out_path.open("xb") as out:
            shutil.copyfileobj(inp, out)
        notices = tar.getmember("package/THIRD-PARTY-NOTICES.txt")
        require(notices.isfile() and notices.size < 10_000_000, "Native notices member mismatch")
        with tar.extractfile(notices) as inp, (work/"NATIVE-THIRD-PARTY-NOTICES.txt").open("xb") as out:
            shutil.copyfileobj(inp, out)

    # Upstream's standalone build, without upstream publication/signing scripts.
    run([bun, "--cwd=packages/coding-agent", "run", "build"], source)
    exe_suffix = ".exe" if sys.platform == "win32" else ""
    dist = source/"packages/coding-agent/dist"
    candidates = [p for p in (dist/"omp", dist/"omp.exe") if p.is_file()]
    require(len(candidates) == 1, "Expected exactly one compiled executable")
    output = work/f"omp-studio-runtime-19.9.2-studio.2-{native_tag}{exe_suffix}"
    shutil.copy2(candidates[0], output)
    if sys.platform != "win32":
        output.chmod(0o755)
    require(output.stat().st_size > 20_000_000, "Unexpected compiled Runtime size")
    shutil.copyfile(source/"LICENSE", work/"UPSTREAM-LICENSE.txt")
    shutil.copyfile(source/"packages/coding-agent/THIRD-PARTY-NOTICES.txt", work/"CODING-AGENT-THIRD-PARTY-NOTICES.txt")
    receipt = {"schema": 1, "scope": "optional independent development runtime; not upstream-signed",
               "upstream": SOURCE, "patch_sha256": PATCH_SHA, "native_package_sha512": actual,
               "bun": "1.5.0", "target": native_tag, "file": output.name,
               "size": output.stat().st_size, "sha256": digest(output)}
    (work/"STUDIO-RUNTIME-MANIFEST.json").write_text(json.dumps(receipt, indent=2)+"\n", encoding="utf-8")
    print(json.dumps(receipt), flush=True)
    # Never install or change app's official Runtime selection.

if __name__ == "__main__":
    main()
