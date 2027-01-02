"""Synthetic local control-flow tests only. Never contact GitHub or upload bytes."""
import importlib.util
import contextlib
import io
from pathlib import Path
import tempfile

P = Path(__file__).resolve().parent / "promote.py"
spec = importlib.util.spec_from_file_location("promote", P)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
expected_sums = m.verify_plan()
synthetic = {name: {"bytes": 1, "sha256": sha} for name, sha in sorted(expected_sums.items())}
m.verify_candidate = lambda output, expected: (Path(output), synthetic)


class FakeGitHub:
    def __init__(self, fail=None, conflict=False):
        self.release = None
        self.tag_ref = {"ref": "refs/tags/" + m.TAG, "object": {"type": "commit", "sha": m.SOURCE}} if conflict else None
        self.assets = []
        self.events = []
        self.fail = fail
        self.public = False
        self.streams = set()

    def tag(self):
        return self.tag_ref

    def release_by_tag(self):
        return self.release if self.public else None

    def all_releases_with_tag(self):
        return [self.release] if self.release else []

    def latest(self):
        return None

    def verify_required_run(self, run_id, source, job_id):
        assert (run_id, source, job_id) in {
            (m.HOST_RUN, m.HOST_SOURCE, m.HOST_JOB), (m.AUDIT_RUN, m.AUDIT_SOURCE, m.AUDIT_JOB)}

    def api(self, path, method="GET", body=None, allow404=False, status=200):
        if path == f"{m.P}/git/commits/{m.SOURCE}":
            assert method == "GET"
            return {"sha": m.SOURCE, "tree": {"sha": m.TREE}}
        if path == f"{m.P}/releases" and method == "POST":
            assert self.release is None and self.tag_ref is None
            assert body["draft"] is True and body["prerelease"] is True and body["make_latest"] == "false"
            self.release = dict(body, id=42, assets=[], html_url="https://example.invalid/test-release")
            self.events.append("draft")
            return dict(self.release)
        if path == f"{m.P}/releases/42" and method == "GET":
            return dict(self.release) if self.release else None
        if path == f"{m.P}/releases/42" and method == "PATCH":
            assert self.release["draft"] is True and self.streams == set(synthetic)
            assert body == {"draft": False, "prerelease": True, "make_latest": "false"}
            self.events.append("publish")
            self.release.update(body)
            self.public = True
            self.tag_ref = {"ref": "refs/tags/" + m.TAG, "object": {"type": "commit", "sha": m.SOURCE}}
            return dict(self.release)
        if path == f"{m.P}/releases/42" and method == "DELETE":
            assert self.release and self.release["tag_name"] == m.TAG
            self.events.append("delete-own-release")
            self.release = None
            self.public = False
            return None
        if path == f"{m.P}/git/refs/tags/{m.TAG}" and method == "DELETE":
            assert m.exact_tag(self.tag_ref)
            self.events.append("delete-own-tag")
            self.tag_ref = None
            return None
        raise AssertionError((path, method))

    def upload(self, release_id, path, fp):
        assert self.release["draft"] is True and not self.public
        if self.fail == "upload" and len(self.assets) == 2:
            raise RuntimeError("synthetic upload failure")
        a = {"id": len(self.assets)+100, "name": path.name, "size": fp["bytes"],
             "digest": "sha256:" + fp["sha256"], "state": "uploaded",
             "browser_download_url": "https://example.invalid/" + path.name}
        self.assets.append(a)
        self.events.append("upload")
        return a["id"]

    def exact_asset_metadata(self, release_id, expected, ids):
        assert set(ids) == set(expected) == set(synthetic)
        assert {a["name"] for a in self.assets} == set(expected)
        return list(self.assets)

    def verify_asset_stream(self, asset, fp):
        assert self.release["draft"] is True and not self.public
        if self.fail == "stream" and len(self.streams) == 2:
            raise RuntimeError("synthetic asset stream mismatch")
        self.streams.add(asset["name"])
        self.events.append("stream")


with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stdout(io.StringIO()):
    g = FakeGitHub()
    m.publish(g, Path(folder), "999")
    assert g.public and g.tag_ref["object"]["sha"] == m.SOURCE
    assert g.events.count("upload") == g.events.count("stream") == len(synthetic)
    assert g.events.index("publish") > max(i for i, event in enumerate(g.events) if event == "stream")
    for kind in ("upload", "stream"):
        g = FakeGitHub(fail=kind)
        try:
            m.publish(g, Path(folder), "999")
            raise AssertionError("Synthetic failure was incorrectly published")
        except RuntimeError as error:
            assert kind in str(error)
        assert not g.public and g.release is None and "publish" not in g.events
        assert "delete-own-release" in g.events
    g = FakeGitHub(conflict=True)
    try:
        m.publish(g, Path(folder), "999")
        raise AssertionError("Conflicting tag was incorrectly accepted")
    except RuntimeError as error:
        assert "Conflicting" in str(error)
    assert not g.events and g.tag_ref is not None
print("Synthetic promotion control flow PASS: draft first, verify every stream before publish, rollback owned draft on upload/stream failure, refuse existing tag without any writes. No network.")
