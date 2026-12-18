#!/usr/bin/env python3
"""Builds the broken-file corpus: valid seeds plus deterministic damaged copies of them, one folder per fuzz
target. The C++ and the Rust readers run over exactly these files.

    python3 bench/security/make_corpus.py            # writes bench/security/corpus/<target>/

Seeds: bench/security/findings (inputs fuzzing found that broke a reader, kept as they are),
bench/security/seeds (written by BitMotorSeeds from the engine's own writers) and example assets.
Damage: truncations, flipped bytes, removed and duplicated ranges, and for text formats huge or invalid
numbers, deep nesting, wrong types, NaN, invalid UTF-8 and an empty file.
"""
import io
import json
import math
import os
import random
import shutil
import struct
import wave

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SEEDS = os.path.join(HERE, "seeds")
OUT = os.path.join(HERE, "corpus")
PER_SEED = 24


def read(path):
    with open(path, "rb") as f:
        return f.read()


def wav_bytes():
    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(22050)
        w.writeframes(b"".join(struct.pack("<h", int(8000 * math.sin(i * 0.05))) for i in range(4000)))
    return buf.getvalue()


def seeds():
    s = {t: [] for t in ("data", "song", "notes", "model", "sprite", "gltf", "obj", "audio", "image", "font", "text")}
    for target in s:
        folder = os.path.join(SEEDS, target)
        if os.path.isdir(folder):
            s[target] += [read(os.path.join(folder, n)) for n in sorted(os.listdir(folder))]
    ex = os.path.join(ROOT, "crates", "bitmotor", "examples")
    s["data"] += [read(os.path.join(ex, "lang", "en.json")), read(os.path.join(ex, "04_Sprites", "Assets", "atlas.json"))]
    s["song"] += [read(os.path.join(ex, "09_Audio", "Assets", "song.bitmusic"))]
    s["notes"] += [b"C4:0.5", b"off", b"C4+E4+G4 vol>0", b"F#3", b"61.5", b"Bb2:0.25 pan<1"]
    s["audio"] += [read(os.path.join(ex, "09_Audio", "Assets", "chirp.ogg")), wav_bytes()]
    s["image"] += [read(os.path.join(ex, "04_Sprites", "Assets", "atlas.png"))]
    s["font"] += [read(os.path.join(ex, "13_Extras", "Assets", "fonts", "PressStart2P.ttf"))]
    s["text"] += ["Hola [color=#ff0000]mundo[/color], ñandú 🎮".encode(), b"[b]a[/b] [wave]b[/wave] [shake]c"]
    return s


TEXT_TARGETS = {"data", "song", "model", "sprite", "obj", "text", "notes"}


def damage(seed, rnd, text):
    n = len(seed)
    kind = rnd.randrange(9 if text else 5)
    if n == 0:
        return b"\x00"
    if kind == 0:  # truncated
        return seed[: rnd.randrange(n)]
    if kind == 1:  # flipped bytes
        b = bytearray(seed)
        for _ in range(1 + rnd.randrange(8)):
            b[rnd.randrange(n)] ^= 1 << rnd.randrange(8)
        return bytes(b)
    if kind == 2:  # a range removed
        a = rnd.randrange(n)
        return seed[:a] + seed[a + rnd.randrange(1, 64):]
    if kind == 3:  # a range duplicated
        a = rnd.randrange(n)
        return seed[:a] + seed[a:a + 256] * 3 + seed[a:]
    if kind == 4:  # 32-bit sizes and counts made huge (binary headers)
        b = bytearray(seed)
        for _ in range(4):
            if n >= 4:
                i = rnd.randrange(n - 3)
                b[i:i + 4] = rnd.choice([b"\xff\xff\xff\x7f", b"\x00\x00\x00\x80", b"\xff\xff\xff\xff"])
        return bytes(b)
    s = seed.decode("utf-8", "replace")
    if kind == 5:  # numbers replaced by extreme ones
        out, i = [], 0
        for ch in s:
            if ch.isdigit() and rnd.random() < 0.15:
                out.append(rnd.choice(["1e309", "-1", "99999999999", "-2147483649", "0.000000001", "4294967296"]))
            else:
                out.append(ch)
        return "".join(out).encode()
    if kind == 6:  # deep nesting
        d = rnd.choice([100, 1000, 20000])
        return ("[" * d + "]" * d).encode() if rnd.random() < 0.5 else ('{"a":' * d + "1" + "}" * d).encode()
    if kind == 7:  # wrong types and NaN
        return s.replace("[", '"x",[', 3).replace(":", ": NaN,", 2).encode()
    return seed[: n // 2] + b"\xc3\x28\xff\xfe" + seed[n // 2:]  # invalid UTF-8


def main():
    if os.path.isdir(OUT):
        shutil.rmtree(OUT)
    total = 0
    for target, items in seeds().items():
        folder = os.path.join(OUT, target)
        os.makedirs(folder)
        rnd = random.Random(f"bitmotor-{target}")
        files = [b""] + items
        for seed in items:
            files += [damage(seed, rnd, target in TEXT_TARGETS) for _ in range(PER_SEED)]
        found = os.path.join(HERE, "findings", target)  # inputs that once broke a reader: always kept
        if os.path.isdir(found):
            files += [read(os.path.join(found, n)) for n in sorted(os.listdir(found))]
        for i, data in enumerate(files):
            with open(os.path.join(folder, f"{i:03d}"), "wb") as f:
                f.write(data)
        total += len(files)
        print(f"{target:7} {len(files):4} files")
    print(f"total {total}")


if __name__ == "__main__":
    main()
