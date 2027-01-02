"""For try.sh: looks at a mod.json, and writes its settings in the form in which tinkerglass reads them on the goggles.

  python3 about.py <mod.json> <file for the settings>      prints: <id> <the switch: its first live bool> <source files...>

The full check is tinkerglass' own, when the package is built. This has what Home and its tests want besides.
SPDX-License-Identifier: AGPL-3.0-or-later
"""
import json
import re
import sys
from collections.abc import Iterator

LETTERS, WORDS = 62, 8      # the line at the foot of Settings (rust/home/src/help_test.rs)
NOT_IN_HELP = set("you your it its here this that these one itself nobody everyone anyone somebody goes makes lets please can is are".split())
MOST = 32                   # settings of a plugin


def faults(about: dict) -> Iterator[str]:
    fields = about.get("config", {})
    if not re.fullmatch(r"[a-z][a-z0-9_]{1,31}", about.get("id", "")):
        yield "id: 2 to 32 small letters, digits and _, a letter first"
    for key in ("name", "version", "summary", "license", "sdk"):
        if not about.get(key):
            yield f"{key} is missing"
    if "zv902" not in about.get("platforms", {}):
        yield "platforms does not name zv902, the DJI Goggles 3"
    if len(fields) > MOST:
        yield f"more than {MOST} settings"
    for key, field in fields.items():
        text = field.get("help", "")
        words = re.findall(r"[\w'-]+", text.lower())
        if len(text) > LETTERS or len(words) > WORDS:
            yield f"{key}: help has more than {LETTERS} letters or {WORDS} words"
        if NOT_IN_HELP & set(words) or "shown up" in " ".join(words) or text.endswith(".") or "!" in text:
            yield f"{key}: help is a sentence. A few technical words are enough"
        if text and text.lower() == field.get("label", "").lower():
            yield f"{key}: help says the label again"
        if field["type"] == "enum" and field.get("default") not in field.get("options", []):
            yield f"{key}: the default is not one of its options"


def lines(about: dict) -> Iterator[str]:
    """As settingsText in forks/tinkerglass/host/core/src/plan.ts"""
    me = about["id"]
    yield "tinkerglass-settings\t1"
    yield f"mod\t{me}\t{about['name']}"
    for key, field in about.get("config", {}).items():
        kind, usual, label = field["type"], field["default"], field["label"]
        if kind == "bool":
            yield f"bool\t{me}\t{key}\t{int(usual)}\t{label}"
        elif kind == "enum":
            yield f"enum\t{me}\t{key}\t{usual}\t{label}\t{'|'.join(field['options'])}"
        elif kind == "string":
            yield f"string\t{me}\t{key}\t{usual}\t{label}"
        else:
            yield f"int\t{me}\t{key}\t{usual}\t{label}\t{field.get('min', 0)}|{field.get('max', 100)}|{field.get('step', 1)}"


def main(file: str, to: str) -> int:
    with open(file, encoding="utf-8") as f:
        about = json.load(f)
    wrong = list(faults(about))
    switch = next((k for k, f in about.get("config", {}).items() if f["type"] == "bool" and f.get("live")), None)
    source = about.get("build", {}).get("preload", {}).get("src", [])
    if not switch:
        wrong.append('no switch: a bool with "live": true')
    if not source:
        wrong.append("no build.preload.src: this script tries only a plugin with a library")
    for fault in wrong:
        print(f"WRONG: mod.json: {fault}", file=sys.stderr)
    if wrong:
        return 1
    with open(to, "w", encoding="utf-8") as f:
        f.writelines(f"{line}\n" for line in lines(about))
    print(about["id"], switch, *source)
    return 0


sys.exit(main(*sys.argv[1:]))
