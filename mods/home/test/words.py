#!/usr/bin/env python3
"""Every text of the package that a user can see, and no childish words in them.

    words.py            the test: names each text with a word that a camera's menu would not have
    words.py --list     all of them, a line each: place, "log" when nobody but a log or a program reads it, text
"""
import glob
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
FORBIDDEN = re.compile(r"\b(here|its?|itself|nobody|somebody|anybody|what is|goes on|heat|hot|aircraft)\b", re.I)
# "Select Aircraft" is the name of DJI's own page
NAMES = re.compile(r"Select Aircraft|Aircraft list filter|IT\b")
RUST = ["rust/*/src/**/*.rs", "os/**/src/**/*.rs"]
TREE = "tg" if (ROOT / "tg/device").exists() else "forks/tinkerglass"
C = ["mods/realview_wide/*.[ch]", f"{TREE}/device/core/rescue/*.c", f"{TREE}/device/core/display/*.[ch]"]
PAGES = ["os/plugins/airdrop/src/*.html", "os/plugins/airdrop/src/*.js"]
MODS = ["mods/*/mod.json", "forks/*/mod.json", f"{TREE}/device/core/*/mod.json"]
NO_TEXTS = re.compile(r"/(target|tests?|testpack|bench|sim|measure|package|walk_test|receive_test|sys|wire|ui)/|_tests?\.rs$|/tests?\.rs$|testing\.rs$")
# these talk to the kernel, to DJI's programs, to a browser or to a developer's shell
FOR_PROGRAMS = re.compile(
    r"mods/realview_wide/soft\.c|os/core/src/(guard/.*|main|log|channel)\.rs:(?!2[23]\d)|os/plugin/src/run\.rs|os/plugins/panel/|os/plugins/airdrop/src/(answer|http|date|serve)\.rs"
    r"|os/plugins/firewall/src/(chain|gate|filter|queue|xfrm|tool)\.rs|os/plugins/network/src/(run|system|command|ear|control|lease|join)\.rs"
    r"|os/plugins/airplay/src/(line|pairing|rtsp|server|srp|tool|trace|info)\.rs|os/plugins/airplay/src/tv/(client|find)\.rs"
    r"|os/plugins/(nearby|air|pack)/|os/plugins/smbshare/src/(conn|rpc|server)|rust/radio/src/orders\.rs|rust/app/src/(here|djis_own|walk_test)\.rs"
)
# but these of them are said on the screen, too
SAID = re.compile(r"^[A-Z{].*[a-z]{3}")
SCREEN_OF_A_PROGRAM = re.compile(r"os/plugins/(network/src/(run|system|join|lease)|airdrop/src/serve)\.rs")
LOG_CALL = re.compile(r"const OLD_\w+: &str = $|\b(?:log|logf_|g_log|TG_LOG|ask_menu|screencap_refuse|note_log|warn|error|info|debug|trace|e?print|e?println|expect|panic|unreachable|write|writeln|assert\w*|tgc_log|lg|syslog)!?\s*\((?:[^;\"]|\"(?:\\.|[^\"\\])*\")*$")


def literals(text, rust):
    """Each "text" with its line and what stands before it"""
    if rust:
        text = re.split(r"#\[cfg\(test\)\]\s*(?:pub(?:\(crate\))? )?mod \w+ \{", text)[0]
    token = re.compile(r"//[^\n]*|/\*.*?\*/|'(?:\\.|[^\\'\n])'|b?r(#*)\".*?\"\1|b?\"((?:\\.|[^\"\\])*)\"", re.S)
    for m in token.finditer(text):
        if m.group(2) is not None and not text[m.start()] == "b":
            said = re.sub(r"\\\n\s*", "", m.group(2))
            yield text.count("\n", 0, m.start()) + 1, said, text[max(0, m.start() - 300):m.start()]


def pieces(said):
    """A page's text without its tags"""
    if not re.search(r"</?\w+[^<>]*>", said):
        return [said]
    return [re.sub(r"\\n", " ", piece).strip() for piece in re.split(r"<[^<>]*>", said)]


def is_text(s):
    words = re.search(r"[A-Za-z]{2}", s) and (" " in s.strip() or re.match(r"[A-Z][a-z]+", s))
    return words and not re.search(r"\\n|\\t|\\0|^/|[a-z_]+=[{%]|::|</|\?\d|^HTTP|^RTSP|charset|^[A-Z_ ]+$", s)


def files(patterns):
    for pattern in patterns:
        for name in sorted(glob.glob(str(ROOT / pattern), recursive=True)):
            place = str(Path(name).relative_to(ROOT))
            if not NO_TEXTS.search("/" + place):
                yield place, Path(name).read_text(encoding="utf-8")


def found():
    """place, text, is it for a log"""
    for place, text in files(RUST + C):
        rust = place.endswith(".rs")
        for line, said, before in ((n, piece, b) for n, all_of_it, b in literals(text, rust) for piece in pieces(all_of_it)):
            if not is_text(said):
                continue
            where = f"{place}:{line}"
            program = FOR_PROGRAMS.search(where) and not (SCREEN_OF_A_PROGRAM.search(place) and SAID.match(said))
            yield where, said, bool(program or LOG_CALL.search(before))
    for place, text in files(PAGES):
        cut = re.sub(r"(?s)<style>.*?</style>", "", text)
        for said in re.findall(r">([^<>{}]*[A-Za-z]{3}[^<>{}]*)<" if place.endswith("html") else r'"([A-Z][^"]+ [^"]+)"', cut):
            yield place, said.strip(), False
    for place, text in files(MODS):
        for key, s in json.loads(text).get("config", {}).items():
            for said in [s.get("label"), s.get("help"), *s.get("options", [])]:
                if said:
                    yield f"{place}:{key}", said, False


def main():
    every = {}
    for where, said, log in found():
        every.setdefault((said, log), where)
    if "--list" in sys.argv:
        for (said, log), where in every.items():
            print(where, "log" if log else "", said, sep="\t")
        return 0
    bad = [(where, said) for (said, log), where in every.items() if not log and FORBIDDEN.search(NAMES.sub("", said))]
    for where, said in bad:
        print(f"{where}: {said}")
    print(f"words: {len(every)} texts, {len(bad)} failed")
    return 1 if bad or len(every) < 1000 else 0


if __name__ == "__main__":
    sys.exit(main())
