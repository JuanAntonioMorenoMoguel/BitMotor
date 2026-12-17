#!/usr/bin/env python3
"""Runs every example for a fixed number of frames and measures it end to end.

    python3 bench/examples.py BIN_DIR [--frames 600] [--out results/examples-cpp.json] [--shots DIR]

BIN_DIR holds the example executables (C++: build/bin with BitMotor_NN_Name; Rust: target/release with
NN_name or ex_NN). Each run uses --frames N (fixed 1/60 s steps, so the work is the same everywhere) and
optionally --screenshot, to compare the last frame pixel by pixel between versions.
Measures: wall time per frame, peak memory (Linux/macOS) and executable size.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import time


def run(cmd, cwd):
    """Runs cmd; returns (exit code, peak memory in KB or None, output)."""
    if hasattr(os, "wait4"):
        proc = subprocess.Popen(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        out = proc.stdout.read()
        _, status, usage = os.wait4(proc.pid, 0)
        proc.returncode = os.waitstatus_to_exitcode(status)
        return proc.returncode, usage.ru_maxrss, out
    proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)  # Windows: no peak memory
    return proc.returncode, None, proc.stdout + proc.stderr


def main():
    p = argparse.ArgumentParser()
    p.add_argument("bin_dir")
    p.add_argument("--frames", type=int, default=600)
    p.add_argument("--out", default="examples.json")
    p.add_argument("--shots", default="")
    p.add_argument("--language", default="")
    args = p.parse_args()

    exes = []
    for name in sorted(os.listdir(args.bin_dir)):
        path = os.path.join(args.bin_dir, name)
        m = re.match(r"^(?:BitMotor_)?(\d\d)_?([A-Za-z0-9_]*?)(\.exe)?$", name)
        if m and os.path.isfile(path) and os.access(path, os.X_OK):
            exes.append((m.group(1), path))

    results = []
    for number, exe in exes:
        cmd = [exe, "--frames", str(args.frames)]
        if args.shots:
            os.makedirs(args.shots, exist_ok=True)
            cmd += ["--screenshot", os.path.abspath(os.path.join(args.shots, f"{number}.png"))]
        start = time.perf_counter()
        code, peak, output = run(cmd, args.bin_dir)
        wall = time.perf_counter() - start
        r = {"example": number, "ok": code == 0, "wall_s": round(wall, 3),
             "ms_per_frame": round(wall * 1000 / args.frames, 3), "exe_bytes": os.path.getsize(exe),
             "peak_rss_kb": peak}
        results.append(r)
        print(f"{number}  {'ok ' if r['ok'] else 'ERR'}  {r['ms_per_frame']:8.3f} ms/frame  "
              f"{r['exe_bytes'] / 1e6:6.1f} MB exe  {(peak or 0) / 1024:7.1f} MB RAM")
        if not r["ok"]:
            print(output[-800:], file=sys.stderr)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump({"language": args.language, "frames": args.frames, "results": results}, f, indent=2)
    return 0


if __name__ == "__main__":
    sys.exit(main())
