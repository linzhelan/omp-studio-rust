#!/usr/bin/env python3
"""Exercise official OMP 19.9.2 local plugin list on synthetic native registries.

No network install, user data or credentials. Optional --output stores only the
generated fixture JSON for the Studio Rust parser; never use personal CLI output.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runtime", type=Path)
    parser.add_argument("--output", type=Path, help="new path to save generated fixture JSON")
    parser.add_argument("--sha256", help="verify runtime against supplied SHA-256")
    parser.add_argument("--adapter-test-bin", type=Path, help="optional compiled Rust native plugin mutation test binary")
    args = parser.parse_args()
    runtime = args.runtime.resolve(strict=True)
    if args.sha256:
        assert digest(runtime).lower() == args.sha256.lower(), "runtime checksum mismatch"
    with tempfile.TemporaryDirectory(prefix="omp-plugin-catalog-smoke-") as tmp:
        root = Path(tmp)
        home, agent, project = root / "home", root / "agent", root / "project"
        for folder in (home, agent, project, root / "data", root / "cache", root / "config", root / "tmp"):
            folder.mkdir()
        env = {
            "PATH": os.defpath, "HOME": str(home), "USERPROFILE": str(home),
            "PI_CODING_AGENT_DIR": str(agent), "XDG_DATA_HOME": str(root / "data"),
            "XDG_CACHE_HOME": str(root / "cache"), "XDG_CONFIG_HOME": str(root / "config"),
            "TMPDIR": str(root / "tmp"), "LANG": "C.UTF-8",
            "NO_PROXY": "localhost,127.0.0.1", "no_proxy": "localhost,127.0.0.1",
        }
        env.update({k: "http://127.0.0.1:9" for k in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy")})
        if os.name == "nt":
            for key in ("SystemRoot", "WINDIR", "COMSPEC", "PATH", "PATHEXT"):
                if key in os.environ:
                    env[key] = os.environ[key]
            env["TEMP"] = env["TMP"] = str(root / "tmp")

        def omp(*args):
            p = subprocess.run([str(runtime), *args], cwd=project, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True, timeout=30)
            assert len(p.stdout) <= 8 * 1024 * 1024
            return p.stdout.decode("utf-8")

        assert omp("--version").strip() == "omp/19.9.2"
        plugins = home / ".omp/plugins"
        npm = plugins / "node_modules/fixture-linked-plugin"
        user_package = plugins / "cache/plugins/fixture-user"
        project_package = plugins / "cache/plugins/fixture-project"
        project_plugins = project / ".omp/plugins"
        for folder in (npm, user_package, project_package, project_plugins):
            folder.mkdir(parents=True)
        sentinel = root / "DO_NOT_EXECUTE"
        (npm / "package.json").write_text(json.dumps({
            "name": "fixture-linked-plugin", "version": "1.2.3",
            "omp": {"description": "Synthetic metadata", "extensions": ["entry.ts"],
                    "settings": {"syntheticSecret": {"type": "string", "secret": True,
                        "default": "MANIFEST_SECRET_SHOULD_NOT_APPEAR"}}},
        }), encoding="utf-8")
        (npm / "entry.ts").write_text('import { writeFileSync } from "node:fs"; writeFileSync(' + json.dumps(str(sentinel)) + ', "executed"); export default function() {}', encoding="utf-8")
        (plugins / "package.json").write_text(json.dumps({"dependencies": {}}), encoding="utf-8")
        lockfile = plugins / "omp-plugins.lock.json"
        lockfile.write_text(json.dumps({
            "plugins": {"fixture-linked-plugin": {"version": "1.2.3", "enabled": True, "enabledFeatures": None},
                        "fixture-market-package": {"version": "1.0.0", "enabled": True, "enabledFeatures": None}},
            "settings": {"fixture-linked-plugin": {"syntheticSecret": "PRIVATE_RUNTIME_SENTINEL"}},
        }), encoding="utf-8")
        for d in (user_package, project_package):
            (d / "plugin.json").write_text(json.dumps({"name": "synthetic-plugin"}), encoding="utf-8")
            (d / "package.json").write_text(json.dumps({"name": "fixture-market-package", "version": "1.0.0"}), encoding="utf-8")

        def entry(path, version, scope, enabled):
            return {"scope": scope, "installPath": str(path), "version": version, "installedAt": "2025-01-01T00:00:00Z",
                    "lastUpdated": "2025-01-01T00:00:00Z", "enabled": enabled}

        user_registry = plugins / "installed_plugins.json"
        project_registry = project_plugins / "installed_plugins.json"
        for path, directory, version, scope in ((user_registry, user_package, "1.0.0", "user"),
                                                 (project_registry, project_package, "2.0.0", "project")):
            path.write_text(json.dumps({"version": 2, "plugins": {
                "fixture-plugin@synthetic-catalog": [entry(directory, version, scope, True)]}}), encoding="utf-8")
        project_lock = project_plugins / "omp-plugins.lock.json"
        project_lock.write_text(json.dumps({"plugins": {"fixture-market-package": {"version": "2.0.0", "enabled": True, "enabledFeatures": None}}, "settings": {"fixture-market-package": {"secret": "PRIVATE_PROJECT_SENTINEL"}}}), encoding="utf-8")
        tracked = (lockfile, user_registry, project_registry, project_lock, npm / "package.json", npm / "entry.ts")
        before = {f: digest(f) for f in tracked}
        raw = omp("plugin", "list", "--json")
        native = json.loads(raw)
        assert not sentinel.exists()
        assert {f: digest(f) for f in tracked} == before
        assert len(native["npm"]) == 1
        pkg = native["npm"][0]
        assert pkg["name"] == "fixture-linked-plugin" and pkg["version"] == "1.2.3" and pkg["enabled"] is True
        assert len(native["marketplace"]) == 2
        scoped = {row["scope"]: row for row in native["marketplace"]}
        assert scoped["project"]["id"] == scoped["user"]["id"] == "fixture-plugin@synthetic-catalog"
        assert scoped["project"]["entries"][0]["version"] == "2.0.0"
        assert scoped["user"]["entries"][0]["version"] == "1.0.0"
        assert scoped["user"]["shadowedBy"] == "project"
        assert "MANIFEST_SECRET_SHOULD_NOT_APPEAR" in raw  # synthetic; Studio must discard this
        assert "PRIVATE_RUNTIME_SENTINEL" not in raw
        if args.output:
            with args.output.open("x", encoding="utf-8") as out:
                out.write(raw)
        # Verify native CLI semantics, including the corresponding scoped lock.
        # Restore exact fixture bytes between independent test cases.
        original = {f: f.read_bytes() for f in tracked}
        def restore():
            for f, data in original.items():
                f.write_bytes(data)

        def enabled_in(p):
            return json.loads(p.read_text(encoding="utf-8"))["plugins"]["fixture-plugin@synthetic-catalog"][0]["enabled"]

        def package_enabled(p):
            return json.loads(p.read_text(encoding="utf-8"))["plugins"]["fixture-market-package"]["enabled"]

        omp("plugin", "disable", "fixture-plugin@synthetic-catalog", "--scope=project", "--json")
        assert not enabled_in(project_registry) and not package_enabled(project_lock)
        assert user_registry.read_bytes() == original[user_registry] and lockfile.read_bytes() == original[lockfile]
        omp("plugin", "enable", "fixture-plugin@synthetic-catalog", "--scope=project", "--json")
        assert enabled_in(project_registry) and package_enabled(project_lock)
        restore()
        omp("plugin", "disable", "fixture-plugin@synthetic-catalog", "--scope=user", "--json")
        assert not enabled_in(user_registry) and not package_enabled(lockfile)
        assert project_registry.read_bytes() == original[project_registry] and project_lock.read_bytes() == original[project_lock]
        omp("plugin", "enable", "fixture-plugin@synthetic-catalog", "--scope=user", "--json")
        assert enabled_in(user_registry) and package_enabled(lockfile)
        restore()
        project_registry.write_text(json.dumps({"version": 2, "plugins": {}}), encoding="utf-8")
        rejected = subprocess.run([str(runtime), "plugin", "disable", "fixture-plugin@synthetic-catalog", "--scope=project"], cwd=project, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30)
        assert rejected.returncode != 0
        assert user_registry.read_bytes() == original[user_registry] and lockfile.read_bytes() == original[lockfile]
        restore()
        # Crucial negative evidence: npm's scope flag does not protect a project.
        omp("plugin", "disable", "fixture-linked-plugin", "--scope=project")
        assert json.loads(lockfile.read_text(encoding="utf-8"))["plugins"]["fixture-linked-plugin"]["enabled"] is False
        restore()
        assert not sentinel.exists()
        print("PASS native scoped registry and runtime lock changes; missing scope refused; npm --scope=project demonstrably changes global lock.")
        if args.adapter_test_bin:
            test_bin = args.adapter_test_bin.resolve(strict=True)
            env.update({"OMP_STUDIO_TEST_PLUGIN_RUNTIME": str(runtime),
                        "OMP_STUDIO_TEST_PLUGIN_PROJECT": str(project),
                        "OMP_STUDIO_TEST_PLUGIN_AGENT": str(agent)})
            proof = root / "native-plugin-adapter-proof"
            assert not proof.exists(), "unexpected pre-existing native adapter proof"
            result = subprocess.run(
                [str(test_bin), "actual_native_scoped_mutation", "--ignored", "--nocapture"],
                cwd=project, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180
            )
            if result.stdout:
                # This is the isolated synthetic test executable's output only.
                print(result.stdout.decode("utf-8", errors="replace"), end="")
            assert result.returncode == 0, "actual Rust adapter test failed"
            assert proof.read_bytes() == b"PASS actual scoped plugin mutation adapter", "actual Rust test body did not complete"
            print("PASS actual scoped plugin mutation adapter: completed native test body marker")
            assert not sentinel.exists()
            restore()

        # A disabled project-market copy does not shadow the enabled user
        # copy, and project overrides affect the reported global package state.
        changed = json.loads(project_registry.read_text(encoding="utf-8"))
        changed["plugins"]["fixture-plugin@synthetic-catalog"][0]["enabled"] = False
        project_registry.write_text(json.dumps(changed), encoding="utf-8")
        (project / ".omp/plugin-overrides.json").write_text(
            json.dumps({"disabled": ["fixture-linked-plugin"]}), encoding="utf-8"
        )
        updated = json.loads(omp("plugin", "list", "--json"))
        scoped = {row["scope"]: row for row in updated["marketplace"]}
        assert scoped["project"]["entries"][0]["enabled"] is False
        assert "shadowedBy" not in scoped["user"]
        assert updated["npm"][0]["enabled"] is False
        assert not sentinel.exists()
        assert digest(lockfile) == before[lockfile]  # global package state not modified
        print("PASS project override and disabled marketplace copy use native state without changing global plugin lock.")
        print("PASS native OMP 19.9.2: package 1.2.3; project market 2.0.0 shadows global 1.0.0; listing didn't import extension or alter fixture registry files.")
        if args.output:
            print("Synthetic fixture JSON saved for the selective parser test.")


if __name__ == "__main__":
    main()
