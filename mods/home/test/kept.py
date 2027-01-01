#!/usr/bin/env python3
"""Every setting that load-five kept, with every value of it, is still there: other words on the screen must not lose what a user has set.

kept-load-five.txt: part, key, type, value. A setting that really goes away leaves the list in the same change. The services have the
same test in os/plugins/pack/tests/kept.rs.
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
TREE = "tg" if (ROOT / "tg/device").exists() else "forks/tinkerglass"
PLACES = ["mods/*/mod.json", "forks/*/mod.json", f"{TREE}/device/core/*/mod.json"]


def stored():
    """(part, key) -> (type, values)"""
    parts = [json.loads(f.read_text()) for place in PLACES for f in sorted(ROOT.glob(place))]
    return {(p["id"], key): (s["type"], s.get("options", [])) for p in parts for key, s in p.get("config", {}).items()}


def lost(now):
    lines = (Path(__file__).parent / "kept-load-five.txt").read_text().splitlines()
    for part, key, kind, *value in (line.split("\t") for line in lines):
        is_kind, values = now.get((part, key), (None, []))
        if is_kind != kind or any(v not in values for v in value):
            yield f"{part}: {key} ({kind}) {' '.join(value)}"


def misnamed(now):
    """Home's own words stand beside the stored ones (field.rs): each of them must be a value of that key"""
    field = (ROOT / "rust/home/src/field.rs").read_text()
    # what a service stores, and what a receiver kept before a value had another name
    services = [f for name in ("lib.rs", "*/mod.rs") for f in sorted((ROOT / "os/plugins").glob(f"*/src/{name}"))]
    files = [*services, ROOT / "rust/home/src/parts/live.rs"]
    others = "".join(f.read_text() for f in files)
    table = field[field.index("fn word<") : field.index("impl Field")]
    for key, value in re.findall(r'\((_|"\w+"), "([^"]+)"\) =>', table):
        known = any(value in values for (_, k), (_, values) in now.items() if key in ("_", f'"{k}"'))
        if not known and f'"{value}"' not in others:
            yield f"field.rs: {key} {value}"


def main():
    now = stored()
    bad = [f"lost: {line}" for line in lost(now)] + [f"names nothing: {line}" for line in misnamed(now)]
    print("\n".join([*bad, f"kept: {len(now)} settings, {len(bad)} failed"]))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
