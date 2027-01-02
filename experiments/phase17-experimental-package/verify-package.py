#!/usr/bin/env python3
"""Assemble and independently verify only previously tested, pinned raw artifact bytes.

No execution, rebuild, release, upload or signing. The binary-containing output is
ephemeral; publish only the separate audit/ directory containing text and source.
"""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tarfile
import zipfile

HERE = Path(__file__).resolve().parent
EXPECTED = json.loads((HERE / "expected.json").read_text(encoding="utf-8"))
CHUNK = 8 * 1024 * 1024
EXP = Path("experiments/omp-v19.9.2-strict-literal-rpc-v2")
PATCH = EXP / "strict-literal-rpc-v2.patch"
WORKFLOW = Path(".github/workflows/experimental-strict-literal-rpc-v2.yml")


def check(ok, message):
    if not ok:
        raise RuntimeError(message)


def digest_reader(reader):
    digest = hashlib.sha256()
    count = 0
    while data := reader.read(CHUNK):
        digest.update(data)
        count += len(data)
    return count, digest.hexdigest()


def fingerprint(path):
    check(path.is_file() and not path.is_symlink(), f"Not a plain file: {path.name}")
    with path.open("rb") as reader:
        size, sha = digest_reader(reader)
    return {"bytes": size, "sha256": sha}


def verify_file(path, sha, size=None):
    info = fingerprint(path)
    check(info["sha256"] == sha and (size is None or info["bytes"] == size),
          f"Fingerprint mismatch: {path.name}")
    return info


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
                    encoding="utf-8", newline="\n")


def read_json(path):
    check(path.stat().st_size <= 1024 * 1024, f"Unbounded JSON: {path.name}")
    return json.loads(path.read_text(encoding="utf-8"))


def git(root, *args):
    return subprocess.check_output(["git", "-C", str(root), *args], text=True).strip()


def check_metadata(inputs):
    e = EXPECTED
    run = read_json(inputs / "run.json")
    check(run["id"] == e["sourceRun"] and run["head_sha"] == e["sourceCommit"]
          and run["status"] == "completed" and run["conclusion"] == "success"
          and run["run_attempt"] == e["sourceAttempt"],
          "Original run does not match successful exact source")
    jobs = read_json(inputs / "jobs.json")
    actual = {j["name"]: j for j in jobs["jobs"]}
    check(jobs["total_count"] == len(e["jobs"]) and len(jobs["jobs"]) == len(e["jobs"])
          and set(actual) == set(e["jobs"]), "Unexpected original jobs")
    for name, job_id in e["jobs"].items():
        j = actual[name]
        check(j["id"] == job_id and j["status"] == "completed" and j["conclusion"] == "success"
              and j["run_attempt"] == e["sourceAttempt"],
              f"Original job not successful: {name}")
    initial = read_json(inputs / "attempt1-jobs.json")
    initial_actual = {j["name"]: {"id": j["id"], "conclusion": j["conclusion"]} for j in initial["jobs"]}
    check(initial["total_count"] == len(e["firstAttemptJobs"])
          and initial_actual == e["firstAttemptJobs"]
          and all(j["run_attempt"] == 1 for j in initial["jobs"]), "Original first-attempt lineage mismatch")
    artifacts = read_json(inputs / "artifacts.json")
    actual = {a["id"]: a for a in artifacts["artifacts"]}
    check(artifacts["total_count"] == len(e["targets"])
          and len(artifacts["artifacts"]) == len(e["targets"]), "Unexpected original artifacts")
    for target in e["targets"].values():
        a = actual[target["artifactId"]]
        check(a["name"] == target["artifactName"] and a["expired"] is False
              and a["size_in_bytes"] == target["archiveBytes"]
              and a["digest"] == "sha256:" + target["archiveSha256"],
              "Original artifact metadata mismatch")
    print("Verified original attempt1 lineage and attempt2 job/artifact metadata: exact tested source, all five final jobs successful.")


def only_archive(directory):
    candidates = list(directory.rglob("*"))
    check(all(not p.is_symlink() for p in candidates), "Linked artifact input")
    files = [p for p in candidates if p.is_file()]
    check(len(files) == 1 and files[0].suffix.lower() == ".zip",
          f"Expected exactly one unextracted raw ZIP in {directory.name}")
    return files[0]


def extract_target(inputs, candidate, target):
    path = only_archive(inputs)
    verify_file(path, target["archiveSha256"], target["archiveBytes"])
    names = {target["executable"], target["evidence"]}
    with zipfile.ZipFile(path) as zf:
        entries = zf.infolist()
        check(len(entries) == 2 and {x.filename for x in entries} == names,
              "Unexpected/duplicate ZIP entries, no extraction")
        for info in entries:
            check(not info.is_dir() and not stat.S_ISLNK(info.external_attr >> 16)
                  and not (info.flag_bits & 1), "Nonregular or encrypted ZIP entry")
            limit = target["exeBytes"] if info.filename == target["executable"] else 65536
            check(0 < info.file_size <= limit, "Unbounded ZIP entry")
            with zf.open(info) as reader, (candidate / info.filename).open("xb") as writer:
                # The raw ZIP already matched an exact known SHA. Still bound extraction.
                written = 0
                while data := reader.read(CHUNK):
                    written += len(data)
                    check(written <= limit, "ZIP entry larger than bound")
                    writer.write(data)
                check(written == info.file_size, "ZIP entry size mismatch")
    executable = candidate / target["executable"]
    verify_file(executable, target["exeSha256"], target["exeBytes"])
    with executable.open("rb") as reader:
        magic = reader.read(4)
    check(magic.startswith(b"MZ") if target["target"] == "win32-x64" else magic == b"\x7fELF",
          "Unexpected executable format")
    # Preserve Linux executable bit in assembled archived package, never run it.
    executable.chmod(0o755 if target["target"] == "linux-x64" else 0o644)
    e = EXPECTED
    expected = {key: e[key] for key in ("upstreamSha", "patchSha256", "bunVersion",
                                        "lockSha256", "patchMarkers")}
    expected.update({"workflowCommit": e["sourceCommit"], "workflowRun": str(e["sourceRun"])})
    for key in ("architecture", "target", "exeBytes", "exeSha256", "nativeSha256",
                "embeddedNativeFrameSha256", "embeddedNativeFrameBytes", "compilerTemplateSha256",
                "sections", "payload"):
        if key in target:
            expected[key] = target[key]
    evidence_path = candidate / target["evidence"]
    check(read_json(evidence_path) == expected, f"Original manifest mismatch: {target['evidence']}")
    print(f"Verified intact actual {target['target']} raw archive and executable: "
          f"{target['archiveBytes']} / {target['exeBytes']} bytes, exact SHA-256 and marker27.")
    return {"artifactId": target["artifactId"], "artifactName": target["artifactName"],
            "archive": {"bytes": target["archiveBytes"], "sha256": target["archiveSha256"]},
            "executable": target["executable"], "executableFingerprint": fingerprint(executable),
            "evidence": target["evidence"], "evidenceFingerprint": fingerprint(evidence_path),
            "verifiedBuildEvidence": expected}


def regular_files(root):
    paths = sorted(root.rglob("*"), key=lambda p: p.relative_to(root).as_posix())
    check(all(not p.is_symlink() for p in paths), "Linked package path")
    check(all(p.is_dir() or p.is_file() for p in paths), "Unsupported package entry")
    return [p for p in paths if p.is_file()]


def fixed_tar(root, target, prefix, compressed=False):
    files = regular_files(root)
    with target.open("xb") as out:
        wrapper = gzip.GzipFile(filename="", mode="wb", fileobj=out, mtime=0, compresslevel=9) if compressed else out
        try:
            with tarfile.open(fileobj=wrapper, mode="w", format=tarfile.PAX_FORMAT) as archive:
                for path in files:
                    relative = path.relative_to(root).as_posix()
                    member = tarfile.TarInfo(prefix + "/" + relative)
                    member.size = path.stat().st_size
                    member.mtime = member.uid = member.gid = 0
                    member.uname = member.gname = ""
                    member.mode = 0o755 if path.name == "omp-linux-x64" else 0o644
                    with path.open("rb") as reader:
                        archive.addfile(member, reader)
        finally:
            if compressed:
                wrapper.close()
    # Prove the complete generated archive, not just the source files.
    with tarfile.open(target, "r:gz" if compressed else "r:") as archive:
        seen = set()
        for member in archive:
            check(member.isfile() and member.name.startswith(prefix + "/")
                  and member.mtime == member.uid == member.gid == 0,
                  "Unexpected generated tar metadata")
            relative = member.name[len(prefix)+1:]
            check(relative not in seen and relative in {p.relative_to(root).as_posix() for p in files},
                  "Unexpected/duplicate generated tar path")
            path = root / relative
            check(member.mode == (0o755 if path.name == "omp-linux-x64" else 0o644),
                  "Wrong generated tar mode")
            with archive.extractfile(member) as reader:
                size, sha = digest_reader(reader)
            check({"bytes": size, "sha256": sha} == fingerprint(path), "Generated tar bytes differ")
            seen.add(relative)
        check(len(seen) == len(files), "Incomplete generated tar")


def copy_regular(src, dst):
    check(src.is_file() and not src.is_symlink(), f"Not a plain source file: {src.name}")
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)


def source_recipe(args, output, candidate):
    e = EXPECTED
    tested, upstream = args.tested_source.resolve(), args.upstream_source.resolve()
    check(git(tested, "rev-parse", "HEAD") == e["sourceCommit"]
          and git(tested, "rev-parse", "HEAD^{tree}") == e["sourceTree"]
          and not git(tested, "status", "--porcelain"), "Wrong or dirty tested source checkout")
    check(git(upstream, "rev-parse", "HEAD") == e["upstreamSha"]
          and not git(upstream, "status", "--porcelain"), "Wrong or dirty upstream checkout")
    verify_file(tested / PATCH, e["patchSha256"])
    verify_file(upstream / "bun.lock", e["lockSha256"])
    # Check the source recipe applies; never build or execute patched upstream.
    subprocess.run(["git", "-C", str(upstream), "apply", "--check", str(tested / PATCH)],
                   check=True)
    recipe = output / "notice-tree"
    recipe.mkdir()
    for name, sha in e["notices"].items():
        src = args.bun_license if name.startswith("bun/") else upstream / name.removeprefix("omp/")
        verify_file(src, sha)
        copy_regular(src, recipe / name)
    # Preserve the patch contributors' MIT notice alongside exact upstream licenses.
    copy_regular(tested / "LICENSE", recipe / "studio-patch" / "LICENSE")
    copy_regular(tested / "LICENSE-OMP", recipe / "studio-patch" / "LICENSE-OMP")
    verify_file(recipe / "studio-patch" / "LICENSE-OMP", e["notices"]["omp/LICENSE"])
    copy_regular(upstream / "bun.lock", recipe / "recipe" / "bun.lock")
    copy_regular(tested / WORKFLOW, recipe / "recipe" / "tested-workflow.yml")
    recipe_paths = ["README.md", "PHASE15-PATH-POLICY.md", "PHASE16-LITERAL-EDIT.md", "PHASE17-EXPLICIT-ONCE.md",
                    "build-linux.sh", "build-windows.sh", PATCH.name,
                    "verify-bundle.ts", "verify-bundled-positive.ts", "verify-linux-bundle.ts",
                    "verify-linux-negative.sh", "verify-windows-binary.ps1",
                    "windows-strict-runtime-probe.test.ts"]
    for name in recipe_paths:
        copy_regular(tested / EXP / name, recipe / "recipe" / name)
    for name in ("README.md", "expected.json", "verify-package.py"):
        copy_regular(HERE / name, recipe / "package-recipe" / name)
    (recipe / "SOURCE-AND-NOTICES.txt").write_text(
        "Unofficial experimental OMP strict runtime, unsigned, no production pin or release.\n"
        "Exact upstream OMP source (MIT): https://github.com/can1357/oh-my-pi/tree/"
        + e["upstreamSha"] + "\nExact tested patch/source recipe: https://github.com/"
        + e["repository"] + "/tree/" + e["sourceCommit"] + "\n"
        "Bun 1.5.0 baseline source: https://github.com/oven-sh/bun/tree/" + e["bunSourceSha"] + "\n"
        "Bundled Bun LICENSE.md includes LGPL JavaScriptCore/WebKit relinking/source guidance;\n"
        "retain it and review distribution obligations, including https://github.com/oven-sh/WebKit\n"
        "and pinned source scripts/build/deps/webkit.ts. Preserve upstream CLI/native notices and\n"
        "Studio patch contributor MIT license. This engineering provenance package does not\n"
        "itself establish comprehensive legal compliance.\n", encoding="utf-8", newline="\n")
    package = candidate / "strict-runtime-source-recipe-and-notices.tar.gz"
    fixed_tar(recipe, package, "notice", compressed=True)
    print("Verified source tree, exact patch applies, frozen lock, all pinned OMP/Bun notices; deterministic source/notice tar.")
    return fingerprint(package)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--tested-source", type=Path, required=True)
    parser.add_argument("--upstream-source", type=Path, required=True)
    parser.add_argument("--bun-license", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(exist_ok=False)
    candidate, audit = output / "candidate", output / "audit"
    candidate.mkdir()
    audit.mkdir()
    check_metadata(args.input)
    targets = {name: extract_target(args.input / name, candidate, target)
               for name, target in EXPECTED["targets"].items()}
    recipe = source_recipe(args, output, candidate)
    copy_regular(args.tested_source / PATCH, candidate / PATCH.name)
    manifest = {
        "schema": 1, "status": "verified_unsigned_candidate_not_published",
        "sourceCommit": EXPECTED["sourceCommit"], "sourceTree": EXPECTED["sourceTree"],
        "sourceRun": EXPECTED["sourceRun"], "sourceAttempt": EXPECTED["sourceAttempt"],
        "requiredSuccessfulJobs": EXPECTED["jobs"], "firstAttemptJobs": EXPECTED["firstAttemptJobs"],
        "upstreamSha": EXPECTED["upstreamSha"], "bunSourceSha": EXPECTED["bunSourceSha"],
        "bunVersion": EXPECTED["bunVersion"], "lockSha256": EXPECTED["lockSha256"],
        "patchSha256": EXPECTED["patchSha256"], "patchMarkers": EXPECTED["patchMarkers"],
        "targets": targets, "sourceRecipeAndNotices": recipe, "pinnedNoticeSha256": EXPECTED["notices"],
        "policy": "Original previously tested bytes only; no rebuild, code signing, public release, production pin or install.",
    }
    write_json(candidate / "promotion-evidence.json", manifest)
    (candidate / "README-EXPERIMENTAL.txt").write_text(
        "Unofficial unsigned OMP 19.9.2 strict Phase17 marker27 candidate; not a public release.\n"
        "Read promotion-evidence.json and SHA256SUMS; source recipe/notices are included.\n"
        "Existing v2 status/readonly/read-write unchanged; v3 exact-literal-edit uses explicit Approve Once only.\n"
        "No shell/MCP/extension, broad tools or production pin; app-level restrictions, not OS sandbox.\n"
        "No real user key, paid provider or production installation tested here.\n",
        encoding="utf-8", newline="\n")
    checks = "".join(f"{fingerprint(path)['sha256']}  {path.name}\n" for path in regular_files(candidate))
    (candidate / "SHA256SUMS").write_text(checks, encoding="utf-8", newline="\n")
    archive = output / "candidate.tar"
    fixed_tar(candidate, archive, "phase17-strict-runtime-candidate")
    candidate_fp = fingerprint(archive)
    for path in regular_files(candidate):
        if path.name in {"omp-windows-x64.exe", "omp-linux-x64"}:
            continue
        copy_regular(path, audit / path.name)
    write_json(audit / "candidate-tar-fingerprint.json", {
        "archive": "candidate.tar", **candidate_fp,
        "retainedBinary": False, "sourceRun": EXPECTED["sourceRun"],
        "sourceCommit": EXPECTED["sourceCommit"], "deterministic": True,
        "meaning": "Verified generated archive; binary-containing output must not be uploaded.",
    })
    # Audit allowlist; no archive containing executables enters audit.
    allowed = {"promotion-evidence.json", "SHA256SUMS", PATCH.name,
               "strict-runtime-source-recipe-and-notices.tar.gz", "README-EXPERIMENTAL.txt",
               "windows-bundle-evidence.json", "linux-bundle-evidence.json", "candidate-tar-fingerprint.json"}
    check({p.name for p in regular_files(audit)} == allowed, "Unexpected audit output")
    print("Verified deterministic complete candidate archive: " + json.dumps(candidate_fp, sort_keys=True))
    print("Audit output contains only text, patch and source/notices. No binary upload; delete temporary candidate.")


if __name__ == "__main__":
    main()
