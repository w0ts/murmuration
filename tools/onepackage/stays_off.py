#!/usr/bin/env python3
"""stays_off.py <package.zip> : what may be in a load but not on. Home's front camera is on as delivered since 2026-12-31. Red when one of these settings of Home is missing, or on, or when
the usual build of a receiver has a scanner in it (TG_SCAN_*): each says something that is only in the program when it is on. DJI's tile, our strip
and our left panel over DJI's picture may be on, but only in a Home that has nothing over that picture before the tile "DJI" is pressed:
its program must say so (OURS_AT_POWER_ON, rust/app/src/djis_own.rs). Red too when one of
the switches for the bench (files under /data/tinkerglass) is named in a mod's settings, or a file of the package would set it. That
the programs take a missing one as off is for their own tests.
SPDX-License-Identifier: AGPL-3.0-or-later"""
import json
import sys
import zipfile

OFF = {"radio_call": False, "find_drones": False}
SCANNERS = {
    "Analog's TG_SCAN_DIRECT": ("analog/bin/analog_view", b"scan: a radio chip may not be back"),
    "Analog's TG_SCAN_BESIDE": ("analog/bin/analog_view", b"scan beside the picture"),
}
# Off since 2026-12-31: the usual program does not even know how to hand over to the one with the scanners, whatever is stored
BESIDE = ("analog/bin/analog_view", b"service: background scan as delivered")
HOME = "files/mods/home/bin/home"
BEFORE_THE_TILE = {b"nothing over DJI's picture before its tile": True, b"ours over DJI's picture from power-on": False}
# start_fast, start_settle, start_keys, start_held: home.conf; receiver_guard: a file of that name in config; early_start, scan_direct, scan_beside: Analog's analog.conf; snr_bars, engine_scan: HDZero's dev.conf; quick_change: a file of that name in run/radio
BENCH = ("start_fast", "start_settle", "start_keys", "start_held", "receiver_guard", "early_start", "snr_bars", "scan_beside", "scan_direct", "engine_scan", "quick_change")

with zipfile.ZipFile(sys.argv[1]) as z:
    home = json.loads(z.read("files/mods/home/release.json"))["mod"]["manifest"]
    scans = [k for k, (program, said) in SCANNERS.items() if said in z.read(f"files/mods/{program}")]
    program = z.read(HOME)
    beside = ["Analog's scan beside the picture: on"] if BESIDE[1] in z.read(f"files/mods/{BESIDE[0]}") else []
    early = [f"DJI's picture before the tile: {said.decode()!r} is {'missing' if there else 'in Home'}" for said, there in BEFORE_THE_TILE.items() if (said in program) != there]
    named = [f"{b}: {n}" for n in z.namelist() for b in BENCH
             if b in n or n.endswith((".conf", ".json")) and b.encode() in z.read(n)]
config = home["config"]
wrong = [f"{k}: {config[k]['default'] if k in config else 'missing'}" for k, off in OFF.items() if k not in config or config[k]["default"] is not off and config[k]["default"] != off]
wrong += [f"{k}: on" for k in scans] + early + named + beside
print("\n".join(wrong) or f"off as delivered: {', '.join([*OFF, *SCANNERS, *BENCH])}; over DJI's picture: nothing before the tile")
sys.exit(bool(wrong))
