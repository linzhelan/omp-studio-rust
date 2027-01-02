#!/usr/bin/env python3
"""One authorized, exact marker27 nonlatest prerelease. No rebuild or production change."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time
from urllib.parse import quote

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
REPO = "linzhelan/omp-studio-rust"
P = f"/repos/{REPO}"
TAG = "experimental-omp-v19.9.2-strict-phase17"
SOURCE = "36ccb299434ee461fa3a13d80471ec1be97802bd"
TREE = "de8a8396624dd7dfde4f2c8c9423525cde38f936"
HOST_RUN = 53273773766
HOST_SOURCE = "0e71e6c30cbd1160f06b2cb295af68e526958a01"
HOST_JOB = 164980306393
AUDIT_RUN = 53274042024
AUDIT_SOURCE = "2986d5583fc8b77eecf78346af750fd0806076b1"
AUDIT_JOB = 164981169833
CANDIDATE_SHA = "5af38cf86319d7f1f724d5f8d4e83cedafe99cc11e77a3cb42182a0594250add"
CANDIDATE_SIZE = 789544960
MANIFEST_SHA = "7ebf2606e30cad165ad77aeb4e98eab64bc5f85a88e72490874b5cbd4c1134b1"
SUMS_SHA = "5d41624fa2e5046f2af87075337a39485b934f3cbe9c44aec908d0cf36e547bb"
TITLE = "Experimental OMP v19.9.2 strict Phase17 (unsigned)"
CHUNK = 8 * 1024 * 1024
EXPECTED_NAMES = {
    "README-EXPERIMENTAL.txt", "SHA256SUMS", "linux-bundle-evidence.json", "omp-linux-x64",
    "omp-windows-x64.exe", "promotion-evidence.json", "strict-literal-rpc-v2.patch",
    "strict-runtime-source-recipe-and-notices.tar.gz", "windows-bundle-evidence.json",
}


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def read_fingerprint(reader, limit=None):
    size, sha = 0, hashlib.sha256()
    while data := reader.read(CHUNK):
        size += len(data)
        sha.update(data)
    return {"bytes": size, "sha256": sha.hexdigest()}


def fingerprint(path):
    check(path.is_file() and not path.is_symlink(), f"Not a plain asset: {path.name}")
    with path.open("rb") as reader:
        return read_fingerprint(reader)


def verify_plan():
    manifest_path = ROOT / "docs/PHASE17-PACKAGE-MANIFEST.json"
    sums_path = ROOT / "docs/PHASE17-PACKAGE-SHA256SUMS.txt"
    check(fingerprint(manifest_path)["sha256"] == MANIFEST_SHA and
          fingerprint(sums_path)["sha256"] == SUMS_SHA, "Audited manifest/checksum mismatch")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    check(manifest["sourceCommit"] == SOURCE and manifest["sourceTree"] == TREE
          and manifest["patchMarkers"] == 27 and manifest["sourceAttempt"] == 2
          and manifest["sourceRun"] == 53272813521
          and manifest["status"] == "verified_unsigned_candidate_not_published",
          "Unexpected audit manifest provenance")
    entries = {}
    for line in sums_path.read_text(encoding="utf-8").splitlines():
        sha, name = line.split("  ", 1)
        check(name not in entries and name in EXPECTED_NAMES and len(sha) == 64
              and all(c in "0123456789abcdef" for c in sha), "Invalid audit checksum entry")
        entries[name] = sha
    entries["SHA256SUMS"] = SUMS_SHA
    check(set(entries) == EXPECTED_NAMES and entries["promotion-evidence.json"] == MANIFEST_SHA,
          "Unexpected audited asset list")
    return entries


def verify_candidate(output, expected):
    candidate = output / "candidate"
    paths = list(candidate.iterdir())
    check({p.name for p in paths} == EXPECTED_NAMES and all(p.is_file() and not p.is_symlink() for p in paths),
          "Unexpected candidate asset files")
    check(fingerprint(output / "candidate.tar") == {"bytes": CANDIDATE_SIZE, "sha256": CANDIDATE_SHA},
          "Candidate archive differs from audited bytes")
    result = {}
    for path in sorted(paths):
        fp = fingerprint(path)
        check(fp["sha256"] == expected[path.name], f"Asset differs from audited bytes: {path.name}")
        result[path.name] = fp
    check(result["omp-windows-x64.exe"]["bytes"] == 394761216 and
          result["omp-linux-x64"]["bytes"] == 394299920 and
          result["strict-runtime-source-recipe-and-notices.tar.gz"]["bytes"] == 218666,
          "Candidate size mismatch")
    print("Exact audited candidate archive and all nine asset fingerprints confirmed.")
    return candidate, result


class GitHub:
    def __init__(self, token):
        self.token = token

    def headers(self, accept="application/vnd.github+json"):
        headers = {"Accept": accept, "X-GitHub-Api-Version": "2022-11-28", "User-Agent": "OMP-Studio-exact-promotion"}
        if self.token:
            headers["Authorization"] = "Bearer " + self.token
        return headers

    def curl_response(self, url, method, headers, data=None, upload=None, timeout=120, limit=4*1024*1024):
        # No redirect for API writes or metadata. Never print command args or
        # auth headers. curl's standard proxy/TLS handling is preserved.
        cmd = ["curl", "--silent", "--show-error", "--proto", "=https",
               "--max-redirs", "0", "--connect-timeout", "30", "--max-time", str(timeout),
               "--request", method, "--write-out", "\\n%{http_code}", url]
        if upload is None:
            cmd += ["--max-filesize", str(limit)]
        for key, value in headers.items():
            cmd += ["--header", key + ": " + value]
        if data is not None:
            cmd += ["--data-binary", "@-"]
        if upload is not None:
            cmd += ["--upload-file", str(upload)]
        result = subprocess.run(cmd, input=data, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        check(result.returncode == 0, f"GitHub {method} transport failed")
        raw, code = result.stdout.rsplit(b"\n", 1)
        check(len(raw) <= limit and code.isdigit(), "Unbounded or malformed API response")
        return int(code), raw

    def api(self, path, method="GET", body=None, allow404=False, status=200):
        # Direct, known GitHub metadata endpoint only. No automatic redirects.
        headers = self.headers()
        if body is not None:
            body = json.dumps(body).encode("utf-8")
            headers["Content-Type"] = "application/json"
        code, raw = self.curl_response("https://api.github.com" + path, method, headers, data=body)
        if allow404 and code == 404:
            return None
        check(code == status, f"GitHub {method} failed for {path}: HTTP {code}")
        return json.loads(raw) if raw else None

    def tag(self):
        return self.api(f"{P}/git/ref/tags/{quote(TAG, safe='')}", allow404=True)

    def release_by_tag(self):
        return self.api(f"{P}/releases/tags/{quote(TAG, safe='')}", allow404=True)

    def all_releases_with_tag(self):
        # Authenticated API can list drafts not visible from release-by-tag.
        result = []
        for page in range(1, 21):
            raw = self.api(f"{P}/releases?per_page=100&page={page}")
            check(isinstance(raw, list), "Unexpected release listing")
            result.extend(r for r in raw if r.get("tag_name") == TAG)
            if len(raw) < 100:
                return result
        raise RuntimeError("Too many releases to assert no conflicting draft")

    def latest(self):
        release = self.api(f"{P}/releases/latest", allow404=True)
        return None if release is None else {"id": release["id"], "tag_name": release["tag_name"]}

    def verify_required_run(self, run_id, source, job_id):
        run = self.api(f"{P}/actions/runs/{run_id}")
        check(run["head_sha"] == source and run["status"] == "completed" and run["conclusion"] == "success"
              and run["run_attempt"] == 1, f"Required independently reviewed run {run_id} not exact/successful")
        job = self.api(f"{P}/actions/jobs/{job_id}")
        check(job["run_id"] == run_id and job["status"] == "completed" and job["conclusion"] == "success",
              f"Required independently reviewed job {job_id} not successful")

    def upload(self, release_id, path, fp):
        # Direct known GitHub upload endpoint. Stream file; no redirects,
        # retries, clobber, or token forwarding to another host.
        headers = self.headers()
        headers.update({"Content-Type": "application/octet-stream", "Content-Length": str(fp["bytes"])})
        url = f"https://uploads.github.com{P}/releases/{release_id}/assets?name={quote(path.name, safe='')}"
        code, raw = self.curl_response(url, "POST", headers, upload=path, timeout=900, limit=1024*1024)
        check(code == 201, f"Upload failed: {path.name}, HTTP {code}")
        result = json.loads(raw)
        check(result["name"] == path.name and result["size"] == fp["bytes"] and
              result["state"] == "uploaded", f"Incomplete asset upload: {path.name}")
        print(f"Uploaded to private draft: {path.name}, {fp['bytes']} bytes.")
        return result["id"]

    def verify_asset_stream(self, asset, fp):
        # curl follows HTTPS asset redirects but does NOT forward Authorization
        # across hosts (never use --location-trusted). Signed URLs are not logged.
        command = ["curl", "--fail", "--silent", "--show-error", "--location", "--proto", "=https",
                   "--proto-redir", "=https", "--connect-timeout", "30", "--max-time", "900",
                   "--header", "Accept: application/octet-stream", "--header",
                   "Authorization: Bearer " + self.token,
                   "--header", "X-GitHub-Api-Version: 2022-11-28",
                   f"https://api.github.com{P}/releases/assets/{asset['id']}"]
        process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        try:
            stream = read_fingerprint(process.stdout, fp["bytes"])
            check(process.wait() == 0 and stream == fp,
                  f"Draft asset complete authenticated stream mismatch: {asset['name']}")
            print(f"Verified private draft asset stream: {asset['name']} {fp['bytes']} {fp['sha256']}")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()

    def all_assets(self, release_id):
        response = self.api(f"{P}/releases/{release_id}/assets?per_page=100")
        check(isinstance(response, list) and len(response) < 100, "Unexpected/unbounded assets")
        return response

    def exact_asset_metadata(self, release_id, expected, asset_ids):
        # Digests are server generated; wait bounded time for final metadata.
        for attempt in range(12):
            assets = self.all_assets(release_id)
            check(len(assets) == len(expected) and {a["name"] for a in assets} == set(expected),
                  "Unexpected private draft asset set")
            pending = False
            for a in assets:
                fp = expected[a["name"]]
                check(a["id"] == asset_ids[a["name"]] and a["size"] == fp["bytes"] and
                      a["state"] == "uploaded", "Asset metadata changed")
                digest = a.get("digest")
                if digest in (None, ""):
                    pending = True
                else:
                    check(digest == "sha256:" + fp["sha256"], f"Asset server digest differs: {a['name']}")
            if not pending:
                return assets
            time.sleep(5)
        raise RuntimeError("Asset server digest not finalized")


def exact_tag(tag):
    return tag is not None and tag.get("ref") == "refs/tags/" + TAG and \
        tag.get("object", {}).get("type") == "commit" and tag["object"]["sha"] == SOURCE


def preflight(gh):
    check(gh.tag() is None and gh.release_by_tag() is None and not gh.all_releases_with_tag(),
          "Conflicting tag/release/draft exists; stop without writes")
    tested = gh.api(f"{P}/git/commits/{SOURCE}")
    check(tested["sha"] == SOURCE and tested["tree"]["sha"] == TREE, "Exact source commit/tree not verified")
    gh.verify_required_run(HOST_RUN, HOST_SOURCE, HOST_JOB)
    gh.verify_required_run(AUDIT_RUN, AUDIT_SOURCE, AUDIT_JOB)
    latest = gh.latest()
    print(f"Preflight: no conflicting tag/release/draft, exact source/tree, hardened host and package audit verified. Latest baseline: {json.dumps(latest)}")
    return latest


def publish(gh, output, run_id):
    expected_checks = verify_plan()
    directory, expected = verify_candidate(output, expected_checks)
    latest = preflight(gh)
    unique = f"Promotion CI run {run_id}; exact source {SOURCE}."
    notes = (HERE / "release-notes.md").read_text(encoding="utf-8") + "\n\n" + unique + "\n"
    release_id = None
    created_tag = False
    success = False
    draft_attempted = False

    def owned(obj):
        return obj is not None and obj.get("tag_name") == TAG and \
            obj.get("target_commitish") == SOURCE and unique in (obj.get("body") or "")

    try:
        # Recheck immediately before any write. Never reuse a conflicting draft/tag.
        check(gh.tag() is None and gh.release_by_tag() is None and not gh.all_releases_with_tag(),
              "Conflicting tag/release/draft appeared; stop")
        draft_attempted = True
        draft = gh.api(f"{P}/releases", method="POST", status=201,
                       body={"tag_name": TAG, "target_commitish": SOURCE, "name": TITLE,
                             "body": notes, "draft": True, "prerelease": True, "make_latest": "false"})
        check(owned(draft), "Created draft provenance unexpected")
        release_id = draft["id"]
        check(draft["draft"] is True and draft["prerelease"] is True and not draft["assets"],
              "Created release not an empty private experimental draft")
        tag = gh.tag()
        check(tag is None or exact_tag(tag), "Unexpected tag created during draft")
        created_tag = tag is not None
        print(f"Private draft {release_id} created; no public release yet.")
        asset_ids = {}
        for name, fp in expected.items():
            asset_ids[name] = gh.upload(release_id, directory / name, fp)
        assets = gh.exact_asset_metadata(release_id, expected, asset_ids)
        for asset in sorted(assets, key=lambda a: a["name"]):
            gh.verify_asset_stream(asset, expected[asset["name"]])
        verified = gh.api(f"{P}/releases/{release_id}")
        check(owned(verified) and verified["draft"] is True and verified["prerelease"] is True,
              "Private draft changed before publication")
        gh.exact_asset_metadata(release_id, expected, asset_ids)
        tag = gh.tag()
        check(tag is None or exact_tag(tag), "Tag changed before publication")
        if tag is not None:
            created_tag = True
        check(gh.latest() == latest, "Latest selection changed during prepublication verification")
        # All assets and original executable streams verified. This is the only
        # authorized publication point, with explicit nonlatest prerelease.
        published = gh.api(f"{P}/releases/{release_id}", method="PATCH",
                           body={"draft": False, "prerelease": True, "make_latest": "false"})
        check(owned(published) and published["draft"] is False and published["prerelease"] is True,
              "Published release flags/provenance mismatch")
        # Allow only a bounded metadata visibility delay; never retry the publish write.
        for attempt in range(10):
            tag = gh.tag()
            if tag is not None:
                check(exact_tag(tag), "Published tag did not resolve to exact native source")
                created_tag = True
                break
            time.sleep(2)
        check(exact_tag(tag), "Published tag missing")
        for attempt in range(10):
            fetched = gh.release_by_tag()
            if fetched is not None:
                break
            time.sleep(2)
        check(owned(fetched) and fetched["id"] == release_id and fetched["draft"] is False and
              fetched["prerelease"] is True, "Public release verification failed")
        assets = gh.exact_asset_metadata(release_id, expected, asset_ids)
        check(gh.latest() == latest, "Latest release changed after experimental publication")
        success = True
        proof = {"releaseId": release_id, "tag": TAG, "tagSource": SOURCE,
                 "url": fetched["html_url"], "draft": False, "prerelease": True,
                 "latestBeforeAndAfter": latest, "auditedCandidateSha256": CANDIDATE_SHA,
                 "assets": [{"id": a["id"], "name": a["name"], "size": a["size"],
                             "digest": a["digest"], "url": a["browser_download_url"]}
                            for a in sorted(assets, key=lambda a: a["name"])]}
        print("EXACT NONLATEST EXPERIMENTAL RELEASE VERIFIED")
        print(json.dumps(proof, indent=2, sort_keys=True))
    finally:
        if not success and draft_attempted:
            # Never delete any pre-existing or other person's release/tag. If a
            # POST succeeded but the transport did not return the ID, identify
            # only our unique draft/release body marker in the authorized repo.
            try:
                if release_id is None:
                    matching = [r for r in gh.all_releases_with_tag() if owned(r)]
                    check(len(matching) <= 1, "Ambiguous own draft, refusing cleanup")
                    if matching:
                        release_id = matching[0]["id"]
                if release_id is not None:
                    current = gh.api(f"{P}/releases/{release_id}", allow404=True)
                    check(owned(current), "Draft/release ownership changed; refusing cleanup")
                    tag = gh.tag()
                    # Initial tag was absent and own release exists. Delete only
                    # a tag pointing to the exact authorized source, never another SHA.
                    if exact_tag(tag):
                        created_tag = True
                    gh.api(f"{P}/releases/{release_id}", method="DELETE", status=204)
                    print("Removed owned failed draft/release.")
                    if created_tag and exact_tag(gh.tag()):
                        check(not gh.all_releases_with_tag(), "Other release refers to tag, refusing tag cleanup")
                        gh.api(f"{P}/git/refs/tags/{quote(TAG,safe='')}", method="DELETE", status=204)
                        print("Removed only owned newly created exact tag.")
            except Exception:
                print("Cleanup not verified; stop and inspect the authorized experimental draft/tag. Do not retry blindly.")
                raise


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check-plan", action="store_true", help="Read-only static provenance/API preflight")
    parser.add_argument("--output", type=Path, help="Verified package verifier output")
    args = parser.parse_args()
    gh = GitHub(os.environ.get("GH_TOKEN"))
    if args.check_plan:
        verify_plan()
        preflight(gh)
        return
    check(gh.token and args.output is not None, "Explicit CI token and verified output required")
    check(os.environ.get("GITHUB_ACTIONS") == "true"
          and os.environ.get("GITHUB_REPOSITORY") == REPO
          and os.environ.get("GITHUB_REF") == "refs/heads/phase17-experimental-promotion",
          "Authorized isolated promotion workflow required")
    run_id = os.environ.get("GITHUB_RUN_ID", "")
    check(run_id.isdigit(), "Missing unique promotion run ID")
    publish(gh, args.output.resolve(), run_id)


if __name__ == "__main__":
    main()
