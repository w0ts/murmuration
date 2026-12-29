#!/usr/bin/env python3
"""Gathers the licence texts for one file with everything: python3 texts.py <new folder>

Each part's own texts, as tools/licences.py asks for them, and one text for the Rust crates in our programs with that of
Rust's standard library. Reads the project, cargo's folder and the Rust installation; writes only the new folder.

SPDX-License-Identifier: AGPL-3.0-or-later"""
import json
import os
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import licences  # noqa: E402  (its folder has to be known first)

OS = licences.ROOT / "os"
TARGET = "aarch64-linux-android"
FEATURES = "tg-plugins/airplay,tg-plugins/airplaytv,tg-plugins/firewall,tg-plugins/pcdisplay"
TEXT = ("license", "licence", "copying", "copyright", "notice", "unlicense")


def run(command, env=None):
    return subprocess.run(command, cwd=OS, check=True, stdout=subprocess.PIPE, text=True, env=env).stdout


def said(*command):
    """By the Rust that os/package/build.sh builds with, not by another one on this computer."""
    rust = pathlib.Path(run(["rustup", "which", "rustc", "--toolchain", "stable"]).strip()).parent
    return run(command, {**os.environ, "PATH": f"{rust}{os.pathsep}{os.environ['PATH']}"})


def crates():
    """What is linked into our two programs, without what only builds them."""
    tree = said("cargo", "tree", "--offline", "-e", "normal,no-proc-macro", "--target", TARGET, "-p", "tg-core", "-p", "tg-plugins",
                "--features", FEATURES, "--prefix", "none", "-f", "{p}")
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    meta = json.loads(said("cargo", "metadata", "--offline", "--format-version", "1", "--filter-platform", TARGET))
    found = [p for p in meta["packages"] if p["source"] and (p["name"], "v" + p["version"]) in used]
    return sorted(found, key=lambda p: (p["name"], p["version"]))


def section(title, folder, lacking):
    texts = sorted(p for p in folder.iterdir() if p.is_file() and p.name.lower().startswith(TEXT))
    if not texts:
        lacking.append(title)
    body = "\n\n".join(p.read_text(encoding="utf-8", errors="replace").strip() for p in texts)
    return f"{'=' * 79}\n{title}\n{'=' * 79}\n\n{body or 'No text comes with it.'}\n"


def standard_library(new):
    """Rust's own list of what is in its library, with the texts."""
    doc = pathlib.Path(said("rustc", "--print", "sysroot").strip()) / "share/doc/rust"
    found = [doc / "COPYRIGHT-library.html", *sorted((doc / "licenses").glob("*"))]
    if not all(f.is_file() for f in found) or len(found) < 2:
        return False
    for f in found:
        to = new / "rust-library" / f.name
        to.parent.mkdir(exist_ok=True)
        to.write_bytes(f.read_bytes())
    return True


def part_texts(new):
    known = licences.sources()
    parts = {**known, "services": licences.SERVICES, "tinkerglass": licences.TG}
    for name in ("home", "analog", "fpvos", "aircraft_list", "realview_wide", "services", "tinkerglass"):
        folder = new / name
        for i, text in enumerate(licences.texts_of(parts[name])):
            folder.mkdir(exist_ok=True)
            to = folder / text.name
            # two of one name: the folder it is from tells them apart
            to = to if not to.exists() else folder / f"{text.name}.{text.parent.name}-{i}"
            to.write_bytes(text.read_bytes())


def plugin_texts(new):
    for text in sorted(p for p in OS.glob("plugins/*/*") if licences.is_text(p.name)):
        to = new / "services" / text.parent.name / text.name
        to.parent.mkdir(exist_ok=True)
        to.write_bytes(text.read_bytes())


def main(new):
    new.mkdir(parents=True)
    part_texts(new)
    plugin_texts(new)
    lacking, used = [], crates()
    all_of_them = [section(f"{p['name']} {p['version']}: {p['license']}", pathlib.Path(p["manifest_path"]).parent, lacking) for p in used]
    if not standard_library(new):
        lacking.append("Rust's standard library")
    (new / "rust-crates.txt").write_text("\n".join(all_of_them), encoding="utf-8")
    print(f"{len(used)} crates; {sum(f.stat().st_size for f in new.rglob('*') if f.is_file()) // 1024} KB of texts")
    for name in lacking:
        print(f"MISSING the text of {name}")
    return int(bool(lacking))


if __name__ == "__main__":
    if len(sys.argv) != 2 or os.path.exists(sys.argv[1]):
        sys.exit(__doc__)
    sys.exit(main(pathlib.Path(sys.argv[1])))
