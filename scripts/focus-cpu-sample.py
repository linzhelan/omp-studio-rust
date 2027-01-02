#!/usr/bin/env python3
"""Sample a specified Linux process's CPU/RSS without profiling its contents.

Only for an explicit, same-user PID. No ptrace, no environment/command-line
reads, no app instrumentation, no process changes. CPU is percent of one core.
"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import time


def read_stat(path):
    # The kernel's comm field may contain spaces or parentheses.
    text = path.read_text()
    close = text.rfind(")")
    name = text[text.find("(") + 1 : close]
    fields = text[close + 2 :].split()
    return name, int(fields[11]) + int(fields[12]), int(fields[19])


def snapshot(proc):
    process = read_stat(proc / "stat")
    threads = {}
    for task in (proc / "task").iterdir():
        try:
            threads[int(task.name)] = read_stat(task / "stat")
        except (FileNotFoundError, ProcessLookupError):
            # The thread may have exited while enumerating tasks.
            pass
    return process, threads


def sample(pid, seconds):
    if not 1 <= pid or not 0.25 <= seconds <= 300:
        raise ValueError("PID must be positive, duration 0.25–300 seconds.")
    proc = Path("/proc") / str(pid)
    if proc.stat().st_uid != os.getuid():
        raise PermissionError("Refusing to sample a process owned by another user.")
    start = time.monotonic()
    before, first = snapshot(proc)
    time.sleep(seconds)
    after, second = snapshot(proc)
    elapsed = time.monotonic() - start
    if before[2] != after[2]:
        raise RuntimeError("PID reused while sampling.")
    scale = 100 / os.sysconf("SC_CLK_TCK") / elapsed
    groups = Counter()
    for tid, (name, ticks, born) in second.items():
        previous = first.get(tid)
        if previous and previous[2] == born:
            groups[name] += max(0, ticks - previous[1])
    app_cpu = max(0, after[1] - before[1]) * scale
    thread_cpu = {name: round(ticks * scale, 3) for name, ticks in groups.most_common() if ticks}
    rss_line = next(line for line in (proc / "status").read_text().splitlines() if line.startswith("VmRSS:"))
    return {
        "seconds": round(elapsed, 3),
        "cpu_one_core_percent": round(app_cpu, 3),
        "rss_mib": round(int(rss_line.split()[1]) / 1024, 1),
        "surviving_thread_cpu_percent": thread_cpu,
        # A short-lived thread may not exist in both snapshots.
        "unattributed_cpu_percent": round(max(0, app_cpu - sum(thread_cpu.values())), 3),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int, help="Explicit same-user Linux process ID")
    parser.add_argument("--seconds", default=20.0, type=float)
    args = parser.parse_args()
    try:
        print(json.dumps(sample(args.pid, args.seconds), indent=2, ensure_ascii=False))
    except (OSError, ValueError, RuntimeError, StopIteration) as error:
        parser.exit(1, f"Sampling failed: {error}\n")


if __name__ == "__main__":
    main()
