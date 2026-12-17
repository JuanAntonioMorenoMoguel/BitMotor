#!/usr/bin/env python3
"""Puts two benchmark result files side by side (bench/cpp and bench/rust write the same JSON).

    python3 bench/compare.py results/cpp.json results/rust.json

Ratio = new / old: below 1.00 the new one is faster.
"""
import json
import sys


def load(path):
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    return data.get("language", path), {r["name"]: r for r in data["results"]}


def main():
    if len(sys.argv) != 3:
        print(__doc__)
        return 2
    old_name, old = load(sys.argv[1])
    new_name, new = load(sys.argv[2])
    names = list(old) + [n for n in new if n not in old]
    print(f"| Escenario | {old_name} (ns/op) | {new_name} (ns/op) | {new_name}/{old_name} |")
    print("|---|---:|---:|---:|")
    for name in names:
        a, b = old.get(name), new.get(name)
        fa = f"{a['median_ns']:.1f}" if a else "-"
        fb = f"{b['median_ns']:.1f}" if b else "-"
        ratio = f"{b['median_ns'] / a['median_ns']:.2f}" if a and b and a["median_ns"] > 0 else "-"
        print(f"| {name} | {fa} | {fb} | {ratio} |")
    return 0


if __name__ == "__main__":
    sys.exit(main())
