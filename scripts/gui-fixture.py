#!/usr/bin/env python3
"""Create a DISPOSABLE native-GUI fixture, without OMP/network/model credentials.

Example: python3 scripts/gui-fixture.py /tmp/omp-gui-fixture --messages 100003
Launch the app with OMP_STUDIO_HOME=<fixture>/profile. The Runtime path intentionally
does not exist: do not send a model request from this fixture. Test paging, search,
file tree, image preview and staged Git patch inspection without external services.
"""
import argparse
import base64
import json
import struct
import subprocess
import uuid
import zlib
from pathlib import Path


def png() -> bytes:
    """A self-generated three-color image, not fetched from anywhere."""
    width, height = 240, 120
    pixels = b"".join(
        b"\0" + bytes((37, 99, 235) if y < 40 else (255, 255, 255) if y < 80 else (22, 163, 74)) * width
        for y in range(height)
    )

    def chunk(kind: bytes, value: bytes) -> bytes:
        return (
            struct.pack(">I", len(value)) + kind + value
            + struct.pack(">I", zlib.crc32(kind + value) & 0xFFFFFFFF)
        )

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(pixels))
        + chunk(b"IEND", b"")
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--messages", type=int, default=123)
    args = parser.parse_args()
    if not 42 <= args.messages <= 200_000:
        parser.error("--messages must be between 42 and 200000")
    root = args.directory.resolve()
    # Refuse any existing path, including a symlink or a previous fixture.
    if args.directory.is_symlink() or root.exists():
        parser.error("choose a new directory; existing data will never be overwritten")
    root.mkdir(parents=True)
    profile, project = root / "profile", root / "project"
    profile.mkdir()
    (project / "src" / "nested").mkdir(parents=True)
    (project / "docs").mkdir()
    (project / "src" / "nested" / "sample.rs").write_text("fn fixture() {}\n", encoding="utf-8")
    (project / "docs" / "README.md").write_text("# GUI fixture\n", encoding="utf-8")
    subprocess.run(["git", "init", "-q", str(project)], check=True)
    subprocess.run(["git", "-C", str(project), "add", "src", "docs"], check=True)
    # No commit, push, or external call. A real staged patch is available.
    session = str(uuid.uuid4())
    when = "2027-01-02T00:00:00"
    messages = [
        {
            "role": "OMP" if index % 2 else "你",
            "text": f"Numbered historical message {index + 1:06d}",
            "time": when,
        }
        for index in range(args.messages - 2)
    ]
    messages[2]["text"] += " · UNIQUE_OLD_RESULT"
    messages[-1]["text"] += "\n" + "长消息示例🙂\n" * 2500
    messages.append({
        "role": "OMP",
        "text": "本地图像测试（合成图片）；外部图片链接不会自动加载。\n\n![not loaded](https://example.invalid/no-request.png)",
        "time": when,
        "images": [{"mime_type": "image/png", "data": base64.b64encode(png()).decode("ascii")}],
    })
    messages.append({"role": "你", "text": "Latest fixture message", "time": when})
    data = {
        "projects": [str(project)], "last_project": str(project), "last_session": session,
        "runtime": str(root / "intentionally-missing-omp"), "model": "studio/test",
        "sessions": [{
            "id": session, "project": str(project), "title": "原生工作台 · 历史验收",
            "created": when, "updated": when, "readonly": True, "model": "studio/test",
            "messages": messages,
        }],
        "layout": {"right_visible": True, "terminal_visible": False},
    }
    with (profile / "studio.json").open("x", encoding="utf-8") as output:
        json.dump(data, output, ensure_ascii=False)
    print(f"Created {len(messages)} synthetic messages; profile={profile}")
    print(f"Project: {project}")
    print("Run OMP Studio with OMP_STUDIO_HOME pointed to this profile; no model requests.")


if __name__ == "__main__":
    main()
