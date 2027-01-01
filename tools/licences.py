#!/usr/bin/env python3
"""Which package lacks its licence texts? Reads only.

    python3 tools/licences.py <package.zip or folder with them> ...  [--beside <folder>]
    python3 tools/licences.py --source       the source folders instead: LICENSE, NOTICE, and the toolya line

A package has to bring the texts that lie with its source, word for word, under any name: in the zip, in the folder
"licences" next to it, or in the one given with --beside. One copy there counts for every package.
A package of Rust programs also needs the texts of the crates in it, as a file with "crates" in its name.
Ends with 1 when something is missing, with 2 when it could not check.

SPDX-License-Identifier: AGPL-3.0-or-later"""
import argparse
import hashlib
import json
import pathlib
import sys
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
TG = ROOT / "forks/tinkerglass"
SERVICES = ROOT / "os/package"
TOOLYA = "toolya — https://toolya.dev"
NAMES = ("license", "licence", "notice", "third-party", "copying", "ofl")
FOLDERS = {"licenses", "licences"}      # what lies in one is a text, whatever its name
CODE = (".py", ".ts", ".mjs", ".c", ".h")
SKIP = {"node_modules", "target", "out", "worktrees", "test", "tests", "docs", "tools", "gen", ".git"}
LINKED = {ROOT / "mods/home": ("os/sys", "os/plugins/panel")}   # libraries of ours with a NOTICE of their own
RUST = ("bin/tinkerglass_core", "bin/tinkerglass_plugins")


def is_text(path):
    *folders, name = str(path).lower().split("/")
    return (name.startswith(NAMES) or bool(FOLDERS & set(folders))) and not name.endswith(CODE)


def digest(data):
    return hashlib.sha256(data.replace(b"\r\n", b"\n").strip()).hexdigest()


def texts_of(source):
    """The licence texts that belong to a source folder, also those that lie above it."""
    own = [p for p in sorted(source.rglob("*")) if p.is_file() and is_text(p.relative_to(source)) and not SKIP & set(p.relative_to(source).parts[:-1])]
    if source == SERVICES:
        return own + [ROOT / "os/LICENSE"] + [p for p in sorted(ROOT.glob("os/*/NOTICE")) if p.parent != source]
    own += [p for p in (ROOT / folder / "NOTICE" for folder in LINKED.get(source, ())) if p.is_file()]
    return own + [TG / "LICENSE", TG / "NOTICE"] if source.is_relative_to(TG) and source != TG else own


def sources():
    """Where each add-on's source is, by its id. Later ones win: our forks are what we build."""
    patterns = ("forks/tinkerglass/mods/*/mod.json", "mods/*/mod.json", "forks/*/mod.json")
    return {json.loads(p.read_text())["id"]: p.parent for pattern in patterns for p in sorted(ROOT.glob(pattern))}


def beside(folders):
    return [(p.name, p.read_bytes()) for d in folders if d.is_dir() for p in sorted(d.rglob("*")) if p.is_file()]


def contents(package):
    """The names in a package, and its licence texts."""
    with zipfile.ZipFile(package) as z:
        names = [n for n in z.namelist() if not n.endswith("/")]
        last = {n: n.rsplit("/", 1)[-1] for n in names}
        return names, [(last[n], z.read(n)) for n in names if is_text(n) or last[n].lower().endswith(".txt")]


def owners(names, known):
    """What is in a package: its name, and its source folder or None."""
    ids = sorted({n.split("/")[2] for n in names if n.startswith("files/mods/")})
    ours = any(n.endswith(RUST) for n in names)     # our services use the id of Screen share
    found = {i: SERVICES if ours and i == "screencast" else known.get(i) for i in ids}
    core = any(n.startswith(("files/core/", "files/bin/")) for n in names)
    return {**found, "tinkerglass's core": TG} if core else found


def missing_in(package, known, extra):
    """(what it is, what it lacks)"""
    names, inside = contents(package)
    parts = owners(names, known)
    if not parts:
        raise ValueError(f"{package}: no add-on and no core in it")
    there = inside + extra
    have = {digest(data) for _, data in there}
    lacks = [f"the source of {i} was not found" for i, source in parts.items() if source is None]
    for source in filter(None, parts.values()):
        texts = texts_of(source)
        lacks += [str(p.relative_to(ROOT)) for p in texts if digest(p.read_bytes()) not in have]
        lacks += [f"{source.relative_to(ROOT)} has no {kind} itself" for kind in ("LICENSE", "NOTICE") if not any(p.name == kind for p in texts)]
    if not any(TOOLYA.encode() in data for name, data in there if "notice" in name.lower()):
        lacks.append(f'the line "{TOOLYA}"')
    if any(n.endswith(RUST) for n in names) and not any("crates" in name.lower() for name, _ in there):
        lacks.append("the licence texts of the Rust crates and of Rust's standard library")
    return ", ".join(parts), list(dict.fromkeys(lacks))


def packages(paths):
    """The zips that were named, and those directly in the folders that were."""
    for p in paths:
        if not p.exists():
            raise FileNotFoundError(f"{p}: not there")
        yield from sorted(p.glob("*.zip")) if p.is_dir() else [p]


def report(name, lacks):
    print(f"{'MISSING' if lacks else 'ok     '} {name}")
    for what in lacks:
        print(f"          {what}")
    return bool(lacks)


def check_source():
    crates = [p.parent for pattern in ("os/*/Cargo.toml", "os/plugins/*/Cargo.toml") for p in ROOT.glob(pattern)]
    bad = False
    for source in sorted({*(s for s in sources().values() if not s.is_relative_to(TG)), *crates, SERVICES}):
        name, notice = source.relative_to(ROOT), source / "NOTICE"
        licence = ROOT / "os/LICENSE" if name.parts[0] == "os" else source / "LICENSE"
        bad |= report(name, [p.name for p in (licence, notice) if not p.is_file()])
        if notice.is_file() and TOOLYA not in notice.read_text():
            print("          no toolya line: right only if nothing of tinkerglass is in it")
    return bad


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("package", nargs="*", type=pathlib.Path)
    ask.add_argument("--beside", type=pathlib.Path)
    ask.add_argument("--source", action="store_true")
    a = ask.parse_args()
    if bool(a.package) == a.source:
        ask.error("name packages, or --source")
    if a.beside and not a.beside.is_dir():
        ask.error(f"{a.beside}: no such folder")
    if a.source:
        return int(check_source())
    known, results = sources(), []
    for p in packages(a.package):
        what, lacks = missing_in(p, known, beside([p.parent / "licences", *filter(None, [a.beside])]))
        results.append(report(f"{p.name} ({what})", lacks))
    if not results:
        raise ValueError("no package found")
    return int(any(results))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, zipfile.BadZipFile) as e:
        print(f"could not check: {e}", file=sys.stderr)
        sys.exit(2)
