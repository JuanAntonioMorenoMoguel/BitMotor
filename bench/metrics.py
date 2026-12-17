#!/usr/bin/env python3
"""Size and coupling of the code: lines per module, links between modules and external dependencies.

    python3 bench/metrics.py cpp    [--out results/metrics-cpp.json]
    python3 bench/metrics.py rust   [--out results/metrics-rust.json]

Lines count non-empty lines that are not only a comment. A link between modules is a module whose code
uses another one (C++: #include "BitMotor/<Other>/..."; Rust: use of the other crate).
"""
import argparse
import json
import os
import re

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def code_lines(path):
    n = 0
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            s = line.strip()
            if s and not s.startswith("//"):
                n += 1
    return n


def walk(folder, exts):
    for base, _, files in os.walk(folder):
        for name in files:
            if os.path.splitext(name)[1] in exts:
                yield os.path.join(base, name)


def cpp():
    modules, links = {}, {}
    for top in ("src", "include/BitMotor"):
        root = os.path.join(ROOT, top)
        for path in walk(root, {".h", ".cpp"}):
            rel = os.path.relpath(path, root).split(os.sep)
            if len(rel) < 2 or rel[0] == "Shaders" or path.endswith("Compiled.h"):
                continue
            module = rel[0]
            modules[module] = modules.get(module, 0) + code_lines(path)
            with open(path, encoding="utf-8", errors="replace") as f:
                for other in re.findall(r'#include "(?:BitMotor/)?(\w+)/', f.read()):
                    if other != module and other in ("Audio", "Colors", "Core", "Math", "Platform", "Render", "Text", "UI"):
                        links.setdefault(module, set()).add(other)
    with open(os.path.join(ROOT, "vcpkg.json"), encoding="utf-8") as f:
        deps = [d if isinstance(d, str) else d["name"] for d in json.load(f)["dependencies"]]
    deps += ["stb_vorbis (stb)", "glslc (Vulkan SDK)"]
    tests = sum(code_lines(p) for p in walk(os.path.join(ROOT, "tests"), {".h", ".cpp"}))
    return modules, links, deps, tests


def rust():
    modules, links = {}, {}
    crates = os.path.join(ROOT, "rust", "crates")
    if not os.path.isdir(crates):
        crates = os.path.join(ROOT, "crates")
    names = sorted(os.listdir(crates))
    for name in names:
        src = os.path.join(crates, name, "src")
        # Test files inside src (tests.rs) count as tests, not as the module's code.
        modules[name] = sum(code_lines(p) for p in walk(src, {".rs"}) if os.path.basename(p) != "tests.rs")
        with open(os.path.join(crates, name, "Cargo.toml"), encoding="utf-8") as f:
            text = f.read()
        for other in names:
            if other != name and re.search(rf"^bitmotor-{other}\s*=", text, re.M):
                links.setdefault(name, set()).add(other)
    # Direct dependencies of the crates, from their Cargo.toml (as vcpkg.json lists the C++ ones).
    import tomllib
    deps = set()
    for name in names:
        with open(os.path.join(crates, name, "Cargo.toml"), "rb") as f:
            deps |= {d for d in tomllib.load(f).get("dependencies", {}) if not d.startswith("bitmotor")}
    deps = sorted(deps)
    tests = sum(code_lines(p) for p in walk(crates, {".rs"})
                if os.sep + "tests" + os.sep in p or os.path.basename(p) == "tests.rs")
    return modules, links, deps, tests


def main():
    p = argparse.ArgumentParser()
    p.add_argument("language", choices=["cpp", "rust"])
    p.add_argument("--out", default="")
    args = p.parse_args()
    modules, links, deps, tests = cpp() if args.language == "cpp" else rust()
    print(f"| Módulo | Líneas | Usa |\n|---|---:|---|")
    for m in sorted(modules):
        print(f"| {m} | {modules[m]} | {', '.join(sorted(links.get(m, []))) or '-'} |")
    total_links = sum(len(v) for v in links.values())
    print(f"\nTotal: {sum(modules.values())} líneas, {total_links} enlaces entre módulos, "
          f"{len(deps)} dependencias externas, {tests} líneas de tests")
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump({"language": args.language, "lines": modules,
                       "links": {k: sorted(v) for k, v in links.items()}, "external": deps,
                       "test_lines": tests}, f, indent=2)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
