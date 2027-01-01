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
HOME = licences.ROOT / "rust"        # with a Cargo.lock of its own
TARGET = "aarch64-linux-android"
FEATURES = "tg-plugins/airplay,tg-plugins/airplaytv,tg-plugins/backpack,tg-plugins/firewall,tg-plugins/pcdisplay,tg-plugins/smbshare"
PARTS = ("home", "analog", "fpvos", "aircraft_list", "realview_wide", "backpack", "services", "tinkerglass", "tfourj_update_blocker")
TEXT = ("license", "licence", "copying", "copyright", "notice", "unlicense")


def run(command, env=None, folder=OS):
    return subprocess.run(command, cwd=folder, check=True, stdout=subprocess.PIPE, text=True, env=env).stdout


def said(*command, folder=OS):
    """By the Rust that os/package/build.sh builds with, not by another one on this computer."""
    rust = pathlib.Path(run(["rustup", "which", "rustc", "--toolchain", "stable"]).strip()).parent
    return run(command, {**os.environ, "PATH": f"{rust}{os.pathsep}{os.environ['PATH']}"}, folder)


def crates():
    """What is linked into the services' two programs and into Home's, without what only builds them."""
    found = {}
    for folder, programs in ((OS, ("-p", "tg-core", "-p", "tg-plugins", "--features", FEATURES)), (HOME, ("-p", "home-app", "-p", "home-player-edge"))):
        tree = said("cargo", "tree", "--offline", "--locked", "-e", "normal,no-proc-macro", "--target", TARGET, *programs, "--prefix", "none", "-f", "{p}", folder=folder)
        used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
        meta = json.loads(said("cargo", "metadata", "--offline", "--locked", "--format-version", "1", "--filter-platform", TARGET, folder=folder))
        found |= {(p["name"], p["version"]): p for p in meta["packages"] if p["source"] and (p["name"], "v" + p["version"]) in used}
    return [found[key] for key in sorted(found)]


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


def part_names(env):
    """Those of PARTS whose program is in the package: without what is left out (only_with and unless of the parts in os/package/parts.json)."""
    switched = [p for p in json.loads((OS / "package/parts.json").read_text(encoding="utf-8"))["parts"] if "only_with" in p or "unless" in p]
    left_out = {json.loads((licences.ROOT / p["dir"] / "mod.json").read_text(encoding="utf-8"))["id"] for p in switched
                if ("only_with" in p and env.get(p["only_with"]) != "1") or ("unless" in p and env.get(p["unless"]) == "0")}
    return [name for name in PARTS if name not in left_out]


def place(text, source):
    """Its path as from its source folder, so that what a NOTICE says of it stays true; one from above that: as from os/ or tinkerglass."""
    return text.relative_to(next(top for top in (source, OS, licences.TG) if text.is_relative_to(top)))


def part_texts(new):
    known = licences.sources()
    parts = {**known, "services": licences.SERVICES, "tinkerglass": licences.TG}
    for name in part_names(os.environ):
        for text in licences.texts_of(parts[name]):
            to = new / name / place(text, parts[name])
            to.parent.mkdir(parents=True, exist_ok=True)
            if to.exists():
                raise FileExistsError(f"two licence texts for {to}")
            to.write_bytes(text.read_bytes())


def plugin_sources(env):
    """The plugins' own texts, without those of a service that is left out (only_with of the services in os/package/parts.json)."""
    switches = json.loads((OS / "package/parts.json").read_text(encoding="utf-8"))["services"].get("only_with", [])
    left_out = {word.lower() for word in switches if env.get(word) != "1"}
    return sorted(p for p in OS.glob("plugins/*/*") if licences.is_text(p.name) and p.parent.name not in left_out)


def plugin_texts(new):
    for text in plugin_sources(os.environ):
        to = new / "services" / text.parent.name / text.name
        to.parent.mkdir(parents=True, exist_ok=True)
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
    if (licences.ROOT / "base/public.json").is_file():      # modules of this package say which source they are of
        (new / "source-sums.json").write_text(run([sys.executable, "-B", str(HERE.parent / "source_sums.py"), str(licences.ROOT)]), encoding="utf-8")
    print(f"{len(used)} crates; {sum(f.stat().st_size for f in new.rglob('*') if f.is_file()) // 1024} KB of texts")
    for name in lacking:
        print(f"MISSING the text of {name}")
    return int(bool(lacking))


if __name__ == "__main__":
    if len(sys.argv) != 2 or os.path.exists(sys.argv[1]):
        sys.exit(__doc__)
    sys.exit(main(pathlib.Path(sys.argv[1])))
