#!/usr/bin/env python3
"""Verify and safely extract exact retained phase13 artifact bytes; no code execution."""
import hashlib, json, pathlib, sys, zipfile
EXPECTED = {
    "win": {
        "artifactId": 18438658995, "name": "experimental-strict-route-hardened-v2-omp-windows-x64-no-release",
        "archiveBytes": 394694835, "archiveSha256": "c50e6995fc1ef3afb5489603381f71af59a5828ce814e87d8fe8824e25122e08",
        "exeName": "omp-windows-x64.exe", "exeBytes": 394693632,
        "exeSha256": "112aab338288abe6371eaaad9f338966b8879eff7ebea7a09498b4e0abb7c092",
        "manifest": "windows-bundle-evidence.json", "architecture": "PE32+ x86-64",
        "target": "win32-x64", "nativeSha256": "08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f",
        "embeddedNativeFrameSha256": "1f65e1ac28142304004f638e7a6b2681e1bea521427514653a1d82fe9fa1ed4f",
        "embeddedNativeFrameBytes": 58517784,
        "compilerTemplateSha256": "19c7f6a954e07af88d7bd7dbdbef6fc8f77a361a2dbd0d11d96f45cb45d0734e",
    },
    "linux": {
        "artifactId": 18439536961, "name": "experimental-strict-route-hardened-v2-omp-linux-x64-no-release",
        "archiveBytes": 394235530, "archiveSha256": "52abc69a3d687cea5067a1094101e958ac8712bec5d683bd83a81be39976ee9e",
        "exeName": "omp-linux-x64", "exeBytes": 394234384,
        "exeSha256": "a32e984696a1eff1d79302beabcce79e9a39cdf1e59cfa333ab2d13861e53709",
        "manifest": "linux-bundle-evidence.json", "architecture": "ELF x86-64",
        "target": "linux-x64", "nativeSha256": "2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b",
        "embeddedNativeFrameSha256":"48c28e5b0203a2535f536d026fb87b1ee6fef9a7129b3c3a600093d753231b10",
        "embeddedNativeFrameBytes": 59496824,
        "compilerTemplateSha256": "323303f7f3d43ff465f76d452a6a3a4a95c1493f76a4441b3f819f9a4e197f63",
    },
}
COMMON = {
    "upstreamSha": "7b1cdd452dae9650787ed1a42058ea1ee646d643",
    "patchSha256": "5e03757afd7c7a93d55864b2c15922cc45eb7d68f9c8bd8a47b5a8bae4f45f47",
    "lockSha256": "abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf",
    "bunVersion": "1.5.0", "workflowCommit": "a34452b829c9434a3017e5ca05f020ebfcea7f3c",
    "workflowRun": "53234495662", "patchMarkers": 20,
}
def require(ok, message):
    if not ok:
        raise ValueError(message)

def sha_file(path):
    h=hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda:f.read(1024*1024),b""):
            h.update(chunk)
    return h.hexdigest()

def verify_extract(kind, archive, dest, spec=None, common=None):
    e=EXPECTED[kind] if spec is None else spec
    c=COMMON if common is None else common
    require(archive.is_file() and not archive.is_symlink(), "Missing regular archive")
    require(archive.stat().st_size == e["archiveBytes"], "Archive size differs")
    require(sha_file(archive) == e["archiveSha256"], "Archive digest differs")
    with zipfile.ZipFile(archive) as z:
        names=z.namelist()
        require(sorted(names) == sorted([e["exeName"],e["manifest"]]), "Unexpected ZIP entries")
        manifest=z.getinfo(e["manifest"])
        exe=z.getinfo(e["exeName"])
        require(0 < manifest.file_size < 65536 and exe.file_size == e["exeBytes"], "Unexpected member size")
        for info in (manifest,exe):
            require(not info.is_dir() and ((info.external_attr >> 16) & 0o170000) in (0, 0o100000), "Nonregular ZIP member")
        raw=z.read(manifest)
        record=json.loads(raw)
        for key, expected in c.items():
            require(record.get(key) == expected, "Manifest mismatch: "+key)
        for key in ("architecture","target","exeBytes","exeSha256","nativeSha256","embeddedNativeFrameSha256","embeddedNativeFrameBytes","compilerTemplateSha256"):
            require(record.get(key) == e[key], "Manifest mismatch: "+key)
        dest.mkdir(mode=0o700,parents=True,exist_ok=True)
        require(dest.is_dir() and not dest.is_symlink(), "Unsafe destination")
        output=dest/e["exeName"]
        with output.open("xb") as out,z.open(exe) as inp:
            hashed=hashlib.sha256();bytes_seen=0
            for chunk in iter(lambda: inp.read(1024*1024),b""):
                bytes_seen+=len(chunk)
                require(bytes_seen <= e["exeBytes"],"Decompressed limit exceeded")
                hashed.update(chunk);out.write(chunk)
            require(bytes_seen == e["exeBytes"] and hashed.hexdigest() == e["exeSha256"], "Executable mismatch")
        with (dest/e["manifest"]).open("xb") as out:
            out.write(raw)
        return record

if __name__=="__main__":
    assert len(sys.argv)==4 and sys.argv[1] in EXPECTED
    print(json.dumps(verify_extract(sys.argv[1],pathlib.Path(sys.argv[2]),pathlib.Path(sys.argv[3])),sort_keys=True))
