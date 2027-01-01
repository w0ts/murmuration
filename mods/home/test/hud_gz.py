"""The fonts' reader against Python's gzip, also with broken files.   python3 hud_gz.py <hud_gz> <folder of the fonts>

SPDX-License-Identifier: AGPL-3.0-or-later
"""
import glob
import gzip
import os
import random
import subprocess
import sys
import tempfile
import zlib

random.seed(1)
good = {os.path.basename(f): open(f, "rb").read() for f in glob.glob(f"{sys.argv[2]}/hud_*.tgf")}
texts = [b"", b"a", b"abc" * 9000, random.randbytes(70000), bytes(random.choice(b"ab c") for _ in range(50000))]
for i, text in enumerate(texts):
    for level in (0, 1, 6, 9):
        good[f"t{i}-{level}"] = gzip.compress(text, level)
    fixed = zlib.compressobj(9, zlib.DEFLATED, 31, 9, zlib.Z_FIXED)
    good[f"t{i}-fixed"] = fixed.compress(text) + fixed.flush()
broken = {}
for i in range(3000):
    raw = bytearray(good[random.choice([n for n in good if n.startswith("hud_") or n.startswith("t2")])])
    if i % 3 == 0:
        raw = raw[:random.randrange(len(raw))]
    else:
        for _ in range(random.randrange(1, 4)):
            raw[random.randrange(len(raw))] = random.randrange(256)
    broken[f"b{i}"] = bytes(raw)


def unpacked(raw: bytes) -> bytes | None:
    try:
        return gzip.decompress(raw)
    except (OSError, EOFError, zlib.error):
        return None


with tempfile.TemporaryDirectory() as folder:
    for name, raw in {**good, **broken}.items():
        with open(f"{folder}/{name}", "wb") as f:
            f.write(raw)
    names = [f"{folder}/{n}" for n in [*good, *broken]]
    for at in range(0, len(names), 500):
        subprocess.run([sys.argv[1], *names[at:at + 500]], check=True)
    out = {n: open(f"{folder}/{n}.out", "rb").read() if os.path.exists(f"{folder}/{n}.out") else None for n in [*good, *broken]}
wrong = [n for n, raw in good.items() if len(raw) > 18 and out[n] != unpacked(raw)]
false = [n for n, raw in broken.items() if out[n] is not None and out[n] != unpacked(raw) and unpacked(raw) is not None]
taken = sum(out[n] is not None and unpacked(raw) is None for n, raw in broken.items())
print(f"gz: {len(good)} good files, wrong: {wrong}; {len(broken)} broken ones, another text: {false}, taken though Python refuses: {taken}")
sys.exit(bool(wrong or false))
