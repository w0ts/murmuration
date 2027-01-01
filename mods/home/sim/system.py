#!/usr/bin/env python3
"""The rest of the goggles for the simulator, made up: what tinkerglass runs and writes, and the core with its services.

    system.py <root> <core socket>

It holds the locks of a running session, starts what Home asks core.menu for (a switch: its state file; a program: it has
the screen for 2 s), and speaks os/CHANNEL.md. What was asked for is in <root>/asked. SPDX-License-Identifier: AGPL-3.0-or-later
"""
import fcntl
import json
import os
import select
import socket
import sys
import time

ROOT, SOCKET = sys.argv[1], sys.argv[2]
RUN = ROOT + "/data/tinkerglass/run"
FILES = {
    "proc/uptime": "4980.12 9000.00\n",
    "proc/loadavg": "3.20 2.90 2.10 2/900 1234\n",
    "proc/meminfo": "MemTotal:        2000000 kB\nMemFree:          300000 kB\nMemAvailable:      82000 kB\nSwapTotal:        152572 kB\nSwapFree:              0 kB\n",
    "proc/mounts": "/dev/block/vold/public:179,1 /mnt/media_rw/sdcard0 exfat rw 0 0\n",
    "mnt/media_rw/sdcard0/.card": "",
    "sys/devices/platform/soc/f8100000.apb/f8046000.omc/start": "1\n",
    "sys/devices/platform/soc/f8100000.apb/f8046000.omc/temp0": "61200\n",
    "sys/devices/platform/soc/f8100000.apb/f8046000.omc/temp1": "64800\n",
    "data/tinkerglass/run/session": f"mode=boot tgd=1 ui={os.getpid()} started=1 healthy=1 dir=/vendor/tinkerglass/v version=0.5.0-home\n",
    "data/tinkerglass/run/health": f"pid={os.getpid()} loaded=11 expected=11 frames=900 t=60\n",
    "data/tinkerglass/state/last_boot": "2026-12-27T13:40:02.001Z healthy after 9 s\n",
    "data/tinkerglass/state/last_crash": "2026-12-27T13:38:40.462Z killed by signal 11; suspect=background; sig=11 pc=0x1\n",
    "data/tinkerglass/log/tinkerglass.log": (
        "2026-12-27T13:38:40.462Z E tgd[310] dji_glasses killed by signal 11; suspect=background\n"
        "2026-12-27T13:40:02.001Z I tgd[310] hub started (pid 322)\n"
        "2026-12-27T13:43:25.075Z W home[3448] popup: another app has one open\n"
        "2026-12-27T13:43:31.500Z I core.menu[3073] launch request: backpack.0 (1 arg)\n"
        "2026-12-27T13:44:02.310Z E backpack[3501] cannot reach the backpack over USB: no such device. It looks for a serial "
        "port with the maker's number 303a, and there is none; plug it in, or choose another way in its settings\n"),
    "data/tinkerglass/run/analog/service.log": "120 tuner ready\n340 weak signal on R5\n900 cannot lock to the sync\n",
}
# What the services say about themselves (os/plugins/pack/tests/kept.rs keeps it the same), and what is not in there: whether one is
# on, and what the user has set
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "services.json")) as f:
    INFO = json.load(f)
FEED = os.environ.get("HOME_SHARE") == "feed"      # with the program that makes the receiver's picture alone. Else nobody sees a word of it
if not FEED:
    INFO["share"]["settings"] = [s | {"only_with": [["view", "With password"]]} if s["key"] == "link" else s for s in INFO["share"]["settings"] if s["key"] != "feed"]
    INFO["airplaytv"]["settings"] = [s for s in INFO["airplaytv"]["settings"] if s["key"] != "picture"]
    # the web page has a small one of its own then
    INFO["airdrop"]["settings"].append({"key": "video", "label": "Video without login", "kind": "Switch", "default": "off", "help": "Receiver video only", "only_with": []})
TV = os.environ.get("HOME_TV")         # with "Screen mirroring to Mac or TV"; its value is the status text, "|" and the detail


def service(info, on=0, power_on="0"):
    return {"info": info, "on": on, "power_on": power_on, "values": {s["key"]: s["default"] for s in info["settings"]}}


SERVICES = {"network": service(INFO["network"]), "airdrop": service(INFO["airdrop"]), "screencast": service(INFO["screencast"], power_on="1"),
            "airplay": service(INFO["airplay"])}
if TV is not None:
    SERVICES["airplaytv"] = service(INFO["airplaytv"], on=int(TV != ""))
if os.environ.get("HOME_FOLDER"):         # with the network folder
    SERVICES["smbshare"] = service(INFO["smbshare"])
if os.environ.get("HOME_SHARE"):          # who may see the goggles' picture
    SERVICES["share"] = service(INFO["share"], on=1)
if os.environ.get("HOME_BACKPACK") or os.environ.get("HOME_RADIO"):
    SERVICES["backpack"] = service(INFO["backpack"], on=int(bool(os.environ.get("HOME_RADIO"))))
if os.environ.get("HOME_SERVICES"):       # these and no others
    SERVICES = {name: SERVICES.get(name) or service(INFO[name]) for name in os.environ["HOME_SERVICES"].split(",")}
for i in range(int(os.environ.get("HOME_MORE_SERVICES", "0"))):
    SERVICES[f"more{i}"] = service({"name": f"More {i}", "help": "One more", "settings": []})


def put(name, text):
    path = os.path.join(ROOT, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    if not os.path.exists(path):        # a test may have its own
        with open(path, "w") as f:
            f.write(text)


def hold(name):
    path = os.path.join(RUN, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    f = open(path, "w")
    fcntl.flock(f, fcntl.LOCK_EX)
    return f


def asked(text):
    with open(ROOT + "/asked", "a") as f:
        f.write(text + "\n")


def setting(about, value):
    """One of a service's settings, as os/CHANNEL.md has it"""
    kind, more = about["kind"], []
    if isinstance(kind, dict):
        (kind, of), = kind.items()
        if kind == "Choice":
            more = [f"choice\t{c}" for c in of]
        elif kind == "Number":
            more = [f"range\t{of['min']}\t{of['max']}\t{of['step']}"]
        elif of["secret"]:
            kind, value = "Secret", "set" if value else ""
    help_ = [f"help\t{about['help']}"] if about["help"] else []
    return [f"setting\t{about['key']}\t{kind.lower()}\t{about['label']}", *help_, f"value\t{value}", *more,
            *(f"only_with\t{key}\t{of}" for key, of in about["only_with"])]


def status(key, s, phase):
    """tone, word, detail"""
    if key == "airdrop" and phase == "on" and os.path.exists(ROOT + "/no-card"):
        return "warning\tNo SD card\tStarts when a card is inserted"
    if key == "network" and s["on"]:
        return "good\tHotspot\ttinkerglass, 1 device"
    if key == "airplay" and phase == "on" and s["values"]["code"] == "on":
        return "warning\tCode 4711\tEnter this code on the Mac"
    if key == "airplaytv":
        word, _, detail = ("Connected|" if s["values"]["code"] else TV).partition("|")
        return f"warning\t{word}\t{detail}"
    if key == "share":
        return f"quiet\t{s['values']['view']}\t{'Locked beside Analog' if FEED else ''}"
    return "quiet\t\t"


ROWS = {"backpack": ["note\tRadio module bay", "value\tNo signal"],
        "airplaytv": ["row\ttv:1\tStudio Mac", "value\tConnecting", "row\tforget\tForget paired devices", "value\t1"],
        "share": ["row\tlink\tVLC, OBS link", "value\thttp://goggles-4a1f.local/live/madeupwordxy.mp4", "row\tnew\tNew link", "help\tOld link ends"],
        "airdrop": ["note\tOpen the address in a browser. User name, password: General, Device. Not encrypted."]}


if FEED:
    ROWS["share"] += ["row\tlink-feed\tVLC, OBS link: Drone view", "value\thttp://goggles-4a1f.local/live/madeupwordzz.mp4", "row\tnew-feed\tNew link: Drone view", "help\tOld link ends"]


def state():
    out = ["state"]
    for key, s in SERVICES.items():
        there = SERVICES["network"]["on"] or key in ("network", "airplaytv", "backpack")
        phase = "off" if not s["on"] else "on" if there else "waiting"
        out += [f"service\t{key}\t{s['info']['name']}", f"help\t{s['info']['help']}", f"phase\t{phase}", f"status\t{status(key, s, phase)}",
                "follows" if s["info"].get("follows") else f"power_on\t{s['power_on']}"]
        for about in s["info"]["settings"]:
            out += setting(about, s["values"][about["key"]])
        out += ROWS.get(key, [])
    return "\n".join(out + ["end"]) + "\n"


def answer(line):
    number, what, name, *rest = line.split("\t")
    asked("core " + "\t".join([what, name] + rest))
    s = SERVICES[name]
    if what in ("on", "off"):
        s["on"] = what == "on"
    elif what == "power_on":
        s["power_on"] = rest[0]
    elif what == "set":
        if rest[0] == "channel" and rest[1] == "8":
            return f"no\t{number}\tChannel 8 not available\n"
        s["values"][rest[0]] = rest[1]
    return f"ok\t{number}\n" + state()


def launch(entry, screens):
    asked("menu " + entry)
    if entry == "backpack.0":
        path = RUN + "/backpack/backpack.state"
        if os.path.exists(path):
            os.unlink(path)
        else:
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as f:
                f.write(f"{os.getpid()}\n")
    elif entry in ("bfconfig.0", "pcdisplay.0"):
        screens.append((time.time() + 2, hold("display/popup.lock")))


def main():
    for name, text in FILES.items():
        put(name, text)
    locks = [hold(n) for n in ("session.lock", "hub/hub.lock", "link/link.lock")]
    os.makedirs(RUN + "/menu", exist_ok=True)
    if not os.path.lexists(ROOT + "/run/menu"):       # on the goggles they are one folder. Home asks there for fpvOS
        os.symlink(os.path.abspath(RUN + "/menu"), ROOT + "/run/menu")
    tgd = ROOT + "/vendor/tinkerglass/current/bin/tgd"
    os.makedirs(os.path.dirname(tgd), exist_ok=True)
    with open(tgd, "w") as f:           # as long as <root>/no-rescue is there it refuses
        f.write(f'#!/bin/sh\n[ ! -e "{ROOT}/no-rescue" ] || {{ echo "there is no rescue menu"; exit 1; }}\necho "tgd $1" >>"{ROOT}/asked"\n')
    os.chmod(tgd, 0o755)
    if os.path.exists(SOCKET):
        os.unlink(SOCKET)
    server = socket.socket(socket.AF_UNIX)
    server.bind(SOCKET)
    server.listen()
    clients, screens, busy, total = {}, [], 1000, 10000
    while locks:
        busy, total = busy + 9, total + 40
        with open(ROOT + "/proc/stat", "w") as f:
            f.write(f"cpu {busy} 0 0 {total - busy} 0 0 0 0\n")
        for c in select.select([server, *clients], [], [], 0.05)[0]:
            if c is server:
                new = server.accept()[0]
                clients[new] = b""
                new.sendall(("tg-core\t1\n" + state()).encode())
                continue
            got = c.recv(4096)
            if not got:
                del clients[c]
                c.close()
                continue
            *lines, clients[c] = (clients[c] + got).split(b"\n")
            for line in lines:
                c.sendall(answer(line.decode()).encode())
        for name in os.listdir(RUN + "/menu"):
            if name.startswith("launch-"):
                with open(f"{RUN}/menu/{name}") as f:
                    entry = f.read().strip()
                os.unlink(f"{RUN}/menu/{name}")
                launch(entry, screens)
        for s in [s for s in screens if time.time() > s[0]]:
            screens.remove(s)
            s[1].close()


main()
