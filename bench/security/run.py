#!/usr/bin/env python3
"""Runs the security checks of one language over the same corpus and writes a JSON summary.

    python3 bench/security/run.py cpp  BUILD/bin   [--seconds 60] [--out results/security-cpp.json]
    python3 bench/security/run.py rust FUZZ_BIN_DIR [--seconds 60] [--out results/security-rust.json]

1. Corpus: every file of corpus/<target> is fed once to its reader. A crash, a sanitizer report, a hang
   (over 10 s) or running out of memory (over 2 GB) counts as a failure; rejecting the file is fine.
2. Fuzzing: each target is fuzzed for --seconds starting from its corpus; it stops at its first failure
   (--seconds 0: corpus only).
Executables: C++ BitMotorFuzz_<target>, Rust fuzz_<target> (cargo fuzz build).
"""
import argparse
import json
import os
import subprocess
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
TARGETS = ["data", "song", "notes", "model", "sprite", "gltf", "obj", "audio", "image", "font", "text"]


def exe(bin_dir, language, target):
    name = f"BitMotorFuzz_{target}" if language == "cpp" else f"fuzz_{target}"
    return os.path.join(bin_dir, name)


def first_line(text, word):
    for line in text.splitlines():
        if word in line:
            return line.strip()[:200]
    return ""


def main():
    p = argparse.ArgumentParser()
    p.add_argument("language", choices=["cpp", "rust"])
    p.add_argument("bin_dir")
    p.add_argument("--seconds", type=int, default=60)
    p.add_argument("--out", default="")
    p.add_argument("--only", default="")
    args = p.parse_args()

    env = dict(os.environ, ASAN_OPTIONS="detect_leaks=1:allocator_may_return_null=1", UBSAN_OPTIONS="print_stacktrace=1")
    summary = {"language": args.language, "seconds": args.seconds, "targets": {}}
    artifacts = tempfile.mkdtemp(prefix="bitmotor-fuzz-")
    for target in TARGETS:
        if args.only and target != args.only:
            continue
        binary = exe(args.bin_dir, args.language, target)
        folder = os.path.join(HERE, "corpus", target)
        files = sorted(os.listdir(folder))
        failures = []
        for name in files:
            proc = subprocess.run([binary, "-timeout=10", "-rss_limit_mb=2048", os.path.join(folder, name)],
                                  capture_output=True, text=True, env=env, errors="replace")
            if proc.returncode != 0:
                out = proc.stdout + proc.stderr
                failures.append({"file": name, "error": first_line(out, "ERROR") or first_line(out, "panicked")
                                 or first_line(out, "runtime error") or f"exit {proc.returncode}"})
        if args.seconds <= 0:
            summary["targets"][target] = {"corpus_files": len(files), "corpus_failures": failures, "fuzz": None}
            print(f"{target:7} corpus {len(files) - len(failures):3}/{len(files)} ok")
            continue
        work = tempfile.mkdtemp(prefix=f"corpus-{target}-")
        proc = subprocess.run([binary, f"-max_total_time={args.seconds}", "-timeout=10", "-rss_limit_mb=2048",
                               f"-artifact_prefix={artifacts}/{target}-", "-print_final_stats=1", work, folder],
                              capture_output=True, text=True, env=env, errors="replace")
        out = proc.stdout + proc.stderr
        runs = first_line(out, "stat::number_of_executed_units").split(":")[-1].strip()
        fuzz = {"ok": proc.returncode == 0, "runs": int(runs) if runs.isdigit() else None,
                "error": "" if proc.returncode == 0 else (first_line(out, "ERROR") or first_line(out, "panicked")
                                                           or first_line(out, "runtime error") or f"exit {proc.returncode}")}
        summary["targets"][target] = {"corpus_files": len(files), "corpus_failures": failures, "fuzz": fuzz}
        print(f"{target:7} corpus {len(files) - len(failures):3}/{len(files)} ok   "
              f"fuzz {'ok' if fuzz['ok'] else 'FAIL'} ({fuzz['runs']} runs) {fuzz['error']}")
        for f in failures[:5]:
            print(f"        {f['file']}: {f['error']}")
    summary["artifacts"] = artifacts
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(summary, f, indent=2)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
