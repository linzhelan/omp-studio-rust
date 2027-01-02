#!/usr/bin/env python3
"""Verify and safely extract exact retained phase14 artifact bytes; no code execution."""
import hashlib, json, pathlib, sys, zipfile
EXPECTED = {
    "win": {
        "artifactId": 18440353844, "name": "experimental-strict-literal-rpc-v2-omp-windows-x64-no-release",
        "archiveBytes": 394702003, "archiveSha256": "303a3483d12d5b894f611498407bb6b4965459a4e160e7a5fdb1f699f3baa19d",
        "exeName": "omp-windows-x64.exe", "exeBytes": 394700800,
        "exeSha256": "8c37b4c3886e4028fd36d5273634584b4e98912448009428db0702554ea8174f",
        "manifest": "windows-bundle-evidence.json", "architecture": "PE32+ x86-64",
        "target": "win32-x64", "nativeSha256": "08514656ad0887a7f3726446534e8eedbe5fd3fe4db7b03a73a294176555636f",
        "embeddedNativeFrameSha256": "1f65e1ac28142304004f638e7a6b2681e1bea521427514653a1d82fe9fa1ed4f",
        "embeddedNativeFrameBytes": 58517784,
        "compilerTemplateSha256": "19c7f6a954e07af88d7bd7dbdbef6fc8f77a361a2dbd0d11d96f45cb45d0734e",
    },
    "linux": {
        "artifactId": 18439299031, "name": "experimental-strict-literal-rpc-v2-omp-linux-x64-no-release",
        "archiveBytes": 394243722, "archiveSha256": "e7b9e6fd88878b67267426606150058a4f85e3fc31877ed121f20d5ef3162a2c",
        "exeName": "omp-linux-x64", "exeBytes": 394242576,
        "exeSha256": "83c71740c6ae84a611267a08f54abfa5948abd7333dbd3544977f63bdb3a706d",
        "manifest": "linux-bundle-evidence.json", "architecture": "ELF x86-64",
        "target": "linux-x64", "nativeSha256": "2469106605dde988deb7b93e44cc992ca6d15d6850bceae9d112850a10dcbc5b",
        "embeddedNativeFrameSha256":"48c28e5b0203a2535f536d026fb87b1ee6fef9a7129b3c3a600093d753231b10",
        "embeddedNativeFrameBytes": 59496824,
        "compilerTemplateSha256": "323303f7f3d43ff465f76d452a6a3a4a95c1493f76a4441b3f819f9a4e197f63",
    },
}
COMMON = {
    "upstreamSha": "7b1cdd452dae9650787ed1a42058ea1ee646d643",
    "patchSha256": "12c5043d1702313c0e874cc4d0657fb156f0d5ee30e9e675c17a7a3c71295370",
    "lockSha256": "abb7caf6dd0dd51dd43833dba3525477be79224a9d4150e3ef99040ccfb99abf",
    "bunVersion": "1.5.0", "workflowCommit": "11a7a7ea65c56281d63f6ec72007992420fcb251",
    "workflowRun": "53236226078", "patchMarkers": 23,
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
