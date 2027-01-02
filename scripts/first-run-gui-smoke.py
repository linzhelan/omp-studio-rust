#!/usr/bin/env python3
"""Actual native GPUI first-run GUI verification. Synthetic profile only.
Run with a prebuilt Studio debug exe and pinned, checksum-verified native OMP.
A disposable loopback-only model service counts unexpected model requests;
the test never approves a model test, login, tool mode or chat message.
Uses native X11 events and screenshots, not a simulated UI.
"""
import argparse
import csv
import ctypes as C
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import threading
import time

PIN = "736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f"


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.server.gets += 1
        self.send_error(404)

    def do_POST(self):
        self.server.posts += 1
        self.send_error(404)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--studio", type=Path, required=True)
    p.add_argument("--runtime", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    args = p.parse_args()
    binary = args.studio.resolve(strict=True)
    runtime = args.runtime.resolve(strict=True)
    with runtime.open("rb") as f:
        assert runtime.stat().st_size == 394013200
        assert hashlib.file_digest(f, "sha256").hexdigest() == PIN, "runtime checksum mismatch"
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="studio-first-run-") as tmp:
        root = Path(tmp)
        for name in ("home", "agent", "config", "cache", "data", "runtime",
                     "tmp", "studio", "project"):
            (root / name).mkdir(mode=0o700)
        (root / "project" / "README.md").write_text("# Isolated project\n")
        server = ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
        server.gets = server.posts = 0
        threading.Thread(target=server.serve_forever, daemon=True).start()
        models = root / "agent" / "models.yml"
        models.write_text(f"""
providers:
  my-fixture:
    baseUrl: http://127.0.0.1:{server.server_port}/v1
    api: openai-completions
    auth: none
    models:
      - id: manual-only
        contextWindow: 4096
        maxTokens: 512
""", encoding="utf-8")
        original = models.read_bytes()
        storefile = root / "studio" / "studio.json"
        storefile.write_text(json.dumps({
            "runtime": str(runtime),
            "restore_session_on_startup": False,
            "update_watch": {"enabled": False},
        }))
        # No inherited keys, agent profile, proxy, user config or project.
        env = {"PATH": os.defpath, "HOME": str(root / "home"),
               "USERPROFILE": str(root / "home"),
               "PI_CODING_AGENT_DIR": str(root / "agent"),
               "XDG_CONFIG_HOME": str(root / "config"),
               "XDG_CACHE_HOME": str(root / "cache"),
               "XDG_DATA_HOME": str(root / "data"),
               "XDG_RUNTIME_DIR": str(root / "runtime"),
               "TMPDIR": str(root / "tmp"), "LANG": "C.UTF-8",
               "OMP_STUDIO_HOME": str(root / "studio"),
               "DISPLAY": ":87", "LIBGL_ALWAYS_SOFTWARE": "1"}
        for which in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"):
            env[which] = "http://127.0.0.1:9"
        env.update(NO_PROXY="localhost,127.0.0.1", no_proxy="localhost,127.0.0.1")
        icd = next(Path("/usr/share/vulkan/icd.d").glob("lvp*.json"))
        env.update(VK_DRIVER_FILES=str(icd), VK_ICD_FILENAMES=str(icd))
        # Keep any native library path explicitly given by the synthetic host,
        # but do not import real user home or auth variables.
        for key in ("LD_LIBRARY_PATH", "XKB_CONFIG_ROOT"):
            if key in os.environ:
                env[key] = os.environ[key]
        xlog = (out / "xvfb.log").open("w")
        glog = (out / "gui.log").open("w")
        x = app = None

        def xdo(*parts):
            return subprocess.check_output(["xdotool", *map(str, parts)],
                                           env=env, timeout=10, text=True).strip()

        def state():
            return json.loads(storefile.read_text())

        def wait_state(predicate, what):
            until = time.monotonic() + 12
            while time.monotonic() < until:
                if predicate(state()):
                    return
                time.sleep(.2)
            raise AssertionError("Persistent state not observed: " + what)

        def tap(xpos, ypos):
            xdo("mousemove", round(xpos), round(ypos), "click", 1)
            time.sleep(.3)

        def screenshot(name):
            path = out / name
            subprocess.run(["import", "-window", "root", str(path)],
                           env=env, check=True, timeout=20)
            return path

        def norm(t):
            return re.sub(r"[^\w\u4e00-\u9fff]+", "", t).casefold()

        def ocr(path, region=None):
            # Upscale only for OCR accuracy; saved proof images remain the
            # unmodified native screenshots. Coordinates are scaled back.
            pixels = subprocess.check_output(
                ["convert", str(path), "-resize", "200%", "png:-"],
                env=env, timeout=12)
            cmd = ["tesseract", "stdin", "stdout", "-l", "chi_sim+eng",
                   "--psm", "11", "tsv"]
            result = subprocess.run(cmd, check=True, env=env, input=pixels,
                                    stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                    timeout=20)
            groups = {}
            for w in csv.DictReader(result.stdout.decode('utf-8').splitlines(), delimiter="\t"):
                if not w["text"].strip() or w["level"] != "5":
                    continue
                lx, ty, wi, he = (int(w[k]) / 2 for k in ("left", "top", "width", "height"))
                if region and not (region[0] <= lx + wi/2 <= region[2] and
                                   region[1] <= ty + he/2 <= region[3]):
                    continue
                key = (w["block_num"], w["par_num"], w["line_num"])
                groups.setdefault(key, []).append((lx, ty, wi, he, w["text"]))
            return [(norm("".join(word[4] for word in words)), words) for words in groups.values()]

        def visible(phrase, path, region=None):
            data = ocr(path, region)
            return norm(phrase) in norm("".join(line for line, _ in data))

        def wait_visible(phrase, name, region=None):
            until = time.monotonic() + 20
            while time.monotonic() < until:
                path = screenshot(name)
                if visible(phrase, path, region):
                    print("Visible:", phrase, flush=True)
                    return path
                time.sleep(.25)
            raise AssertionError("Visible text not found: " + phrase)

        def locate(phrase, region=None, exact=False):
            until = time.monotonic() + 12
            desired = norm(phrase)
            while time.monotonic() < until:
                path = screenshot("last-live.png")
                matches = []
                for line, words in ocr(path, region):
                    if (desired == line if exact else desired in line):
                        # Select the exact matched words, not an unrelated
                        # button elsewhere on a combined OCR line.
                        for i in range(len(words)):
                            for j in range(i + 1, len(words) + 1):
                                if norm("".join(x[4] for x in words[i:j])) == desired:
                                    selected = words[i:j]
                                    x1=min(x[0] for x in selected)
                                    x2=max(x[0]+x[2] for x in selected)
                                    y1=min(x[1] for x in selected)
                                    y2=max(x[1]+x[3] for x in selected)
                                    return (x1+x2)/2, (y1+y2)/2
                        x1=min(x[0] for x in words);x2=max(x[0]+x[2] for x in words)
                        y1=min(x[1] for x in words);y2=max(x[1]+x[3] for x in words)
                        matches.append((len(line), (x1+x2)/2, (y1+y2)/2))
                if matches:
                    _, px, py = min(matches)
                    return px, py
                time.sleep(.2)
            raise AssertionError("Action text not found: " + phrase)

        def click(phrase, region=None, exact=False):
            px, py = locate(phrase, region, exact)
            print(f"Click: {phrase} ({px:.0f}, {py:.0f})", flush=True)
            tap(px, py)

        def launch():
            a = subprocess.Popen([str(binary)], env=env, cwd=root / "project",
                                 stdout=glog, stderr=glog)
            until = time.monotonic() + 30
            while time.monotonic() < until:
                if a.poll() is not None:
                    raise RuntimeError(f"Studio prematurely exited: {a.returncode}")
                try:
                    wins = xdo("search", "--onlyvisible", "--name", "OMP Studio").splitlines()
                except subprocess.CalledProcessError:
                    wins = []
                if wins:
                    w = int(wins[-1])
                    xdo("windowmove", w, 0, 0)
                    xdo("windowsize", w, 1440, 1000)
                    xdo("windowfocus", w)
                    time.sleep(.6)
                    xdo("mousemove", 620, 380)
                    time.sleep(2)
                    return a, w
                time.sleep(.15)
            raise RuntimeError("Native window not found")

        def close(a, w):
            # Real WM_DELETE_WINDOW client message, no kill masquerading as a
            # normal close. GPUI's shutdown handler owns the process teardown.
            lib = C.CDLL("libX11.so.6")
            class Data(C.Union):
                _fields_ = [("b", C.c_char*20), ("s", C.c_short*10), ("l", C.c_long*5)]
            class Msg(C.Structure):
                _fields_ = [("type", C.c_int), ("serial", C.c_ulong),
                            ("send_event", C.c_int), ("display", C.c_void_p),
                            ("window", C.c_ulong), ("message_type", C.c_ulong),
                            ("format", C.c_int), ("data", Data)]
            class Event(C.Union):
                _fields_ = [("msg", Msg), ("padding", C.c_long*24)]
            lib.XOpenDisplay.argtypes = [C.c_char_p]
            lib.XOpenDisplay.restype = C.c_void_p
            lib.XInternAtom.argtypes = [C.c_void_p, C.c_char_p, C.c_int]
            lib.XInternAtom.restype = C.c_ulong
            lib.XSendEvent.argtypes = [C.c_void_p, C.c_ulong, C.c_int, C.c_long, C.POINTER(Event)]
            lib.XSendEvent.restype = C.c_int
            lib.XFlush.argtypes = [C.c_void_p]
            lib.XCloseDisplay.argtypes = [C.c_void_p]
            d = lib.XOpenDisplay(env["DISPLAY"].encode()); assert d
            ev = Event()
            ev.msg.type = 33; ev.msg.display = d; ev.msg.window = w
            ev.msg.message_type = lib.XInternAtom(d, b"WM_PROTOCOLS", 0)
            ev.msg.format = 32
            ev.msg.data.l[0] = lib.XInternAtom(d, b"WM_DELETE_WINDOW", 0)
            assert lib.XSendEvent(d, w, 0, 0, C.byref(ev))
            lib.XFlush(d); lib.XCloseDisplay(d)
            assert a.wait(timeout=15) == 0, "nonzero normal close"
            print("Native WM_DELETE_WINDOW exit 0", flush=True)

        def home():
            tap(78, 142)
            time.sleep(.5)

        MAIN = (450, 65, 1438, 990)
        RIGHT = (1000, 70, 1438, 990)
        try:
            x = subprocess.Popen(["Xvfb", env["DISPLAY"], "-screen", "0",
                                  "1440x1000x24", "-ac", "-nolisten", "tcp"],
                                 env=env, stdout=xlog, stderr=xlog)
            for _ in range(100):
                if x.poll() is not None:
                    raise RuntimeError("Xvfb exited")
                probe = subprocess.run(["xdpyinfo"], env=env, stdout=subprocess.DEVNULL,
                                       stderr=subprocess.DEVNULL)
                if probe.returncode == 0:
                    break
                time.sleep(.1)
            else:
                raise RuntimeError("Xvfb not ready")
            app, win = launch()
            fresh = wait_visible("三步准备", "01-fresh.png")
            assert visible("尚未选择", fresh)
            assert visible("19.9.2", fresh)
            assert state().get("sessions", []) == []
            assert server.gets == server.posts == 0

            # Two concrete guided entry points must open actual settings pages.
            click("运行引擎设置", RIGHT)
            wait_visible("oh-my-pi Runtime", "02-runtime.png", MAIN)
            home()
            wait_visible("三步准备", "03-return-home.png")
            click("配置与测试", RIGHT)
            page = wait_visible("manual-only", "04-models.png", MAIN)
            assert visible("本地配置模型", page, MAIN)
            assert server.gets == server.posts == 0
            click("设为默认", RIGHT)
            wait_state(lambda s:s.get("model")=="my-fixture/manual-only", "model declared")
            home()
            selected=wait_visible("manual-only", "05-selected.png")
            assert visible("三步准备", selected), "first-run card disappeared after selection"
            assert server.gets == server.posts == 0, "model selection caused a request"

            # Persistent dismissal and restart, no store file editing.
            # Fixed header position taken from the actual hosted 1440x1000 screenshot.\n            # There is no modal or model request at this location.\n            tap(1367,313)
            wait_state(lambda s:s.get("onboarding_dismissed") is True, "dismissed")
            hidden=screenshot("06-dismissed.png")
            assert not visible("三步准备", hidden)
            close(app,win); app,win=launch()
            hidden=screenshot("07-restart-dismissed.png")
            assert state().get("onboarding_dismissed") is True
            assert not visible("三步准备", hidden)

            # General settings is the actual durable restore action. New
            # process starts on General; target switch at its labelled row.
            tap(60,968)
            general=wait_visible("首页新手提示", "08-general.png", MAIN)
            _, label_y = locate("首页新手提示", MAIN)
            tap(1370,label_y+8)
            wait_state(lambda s:s.get("onboarding_dismissed") is False, "re-enabled")
            home()
            wait_visible("三步准备", "09-restored.png")

            # Actual native project's manual-open fallback. It does not run
            # a tool or model; opening a project through the UI is observable.
            tap(76,893)
            wait_visible("本地项目", "10-project-entry.png", MAIN)
            bx,by=locate("打开", (1150,70,1438,335), exact=True)
            tap(775,by)
            xdo("key","ctrl+a")
            xdo("type","--clearmodifiers",str(root/"project"))
            tap(bx,by)
            wait_state(lambda s:str(root/"project") in s.get("projects",[]), "opened project")
            home()
            wait_visible("已选文件夹", "11-project-selected.png")
            tap(110,89)
            wait_state(lambda s:len(s.get("sessions",[]))==1, "first native session created")
            home()
            old=screenshot("12-prior-session.png")
            assert not visible("三步准备", old)
            assert state()["sessions"][0].get("messages",[])==[]
            assert server.gets == server.posts == 0
            assert models.read_bytes() == original
            close(app,win);app=None
            summary = {"runtime_sha256":PIN, "GUI":"actual native GPUI",
                       "request_gets":server.gets, "request_posts":server.posts,
                       "default":state()["model"],
                       "onboarding_dismissed":state()["onboarding_dismissed"],
                       "sessions":len(state()["sessions"]),
                       "models_file_unchanged":True,"normal_close":True}
            (out/"summary.json").write_text(json.dumps(summary,indent=2))
            print(json.dumps(summary),flush=True)
        except Exception:
            if x is not None and x.poll() is None:
                try:screenshot("failure.png")
                except Exception:pass
            raise
        finally:
            if app is not None and app.poll() is None:
                app.terminate()
                try:app.wait(timeout=8)
                except subprocess.TimeoutExpired:app.kill();app.wait()
            if x is not None and x.poll() is None:
                x.terminate();x.wait(timeout=8)
            xlog.close();glog.close();server.shutdown();server.server_close()


if __name__ == "__main__":
    main()
