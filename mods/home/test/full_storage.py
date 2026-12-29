#!/usr/bin/env python3
"""The strip over the picture with a full storage: Home goes on, says that it shows nothing, and shows it again when there is room.
On a Mac, in the simulator, on a small disk of its own: RUST=<Home's program, named home> full_storage.py <empty folder>
SPDX-License-Identifier: AGPL-3.0-or-later"""
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
DIR = os.path.abspath(sys.argv[1])
ROOT, DISK = DIR + "/sim/root", DIR + "/disk"
RUN, RADIO = ROOT + "/data/tinkerglass/run", ROOT + "/run/radio"
FULL = DISK + "/full"


def store(path, text):
    with open(path + ".t", "w") as f:
        f.write(text)
    os.replace(path + ".t", path)


def signs(seconds):
    """What a receiver says meanwhile"""
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        now = int(time.clock_gettime(time.CLOCK_MONOTONIC) * 1000)
        store(RADIO + "/signs", f"source=analog\nchannel=R5\nants=12\nlink=3\ndb=-62\nat={now}\n")
        time.sleep(0.2)


def fill():
    with open(FULL, "ab", buffering=0) as f:
        for size in (65536, 4096, 512):
            try:
                while f.write(b"x" * size) == size:
                    pass
            except OSError:
                pass


def up():
    with open(RADIO + "/strip") as f:
        return f.read().startswith("up=1\n")


def alive(pid):
    return subprocess.run(["ps", "-p", str(pid)], capture_output=True).returncode == 0


def main():
    os.makedirs(RUN), os.makedirs(RADIO), os.makedirs(DISK)
    image = DIR + "/disk.dmg"
    subprocess.check_call(["hdiutil", "create", "-quiet", "-size", "8m", "-fs", "APFS", "-volname", "strip", image])
    subprocess.check_call(["hdiutil", "attach", "-quiet", "-nobrowse", "-mountpoint", DISK, image])
    try:
        os.mkdir(DISK + "/display")
        os.symlink(DISK + "/display", RUN + "/display")
        env = dict(os.environ, SIM_OUT=DIR + "/sim")
        sim = subprocess.Popen(["sh", HERE + "/../sim/run.sh", "drive", ",".join(["WAIT"] * 7)], env=env, stdout=open(DIR + "/log", "w"), stderr=subprocess.STDOUT)
        while not os.path.exists(ROOT + "/home.pid") or not open(ROOT + "/home.pid").read().strip():
            time.sleep(0.05)
        pid = int(open(ROOT + "/home.pid").read())
        time.sleep(2)       # its own page is open
        assert alive(pid), "Home did not start"
        fill()
        signs(4)
        assert alive(pid), "Home ended: the storage is full"
        assert not up(), "it says that the strip is shown"
        assert not os.path.exists(DISK + "/display/overlay.home"), "what was begun is left"
        os.remove(FULL)
        signs(8)
        assert alive(pid) and up() and os.path.exists(DISK + "/display/overlay"), "no strip although there is room again"
        fill()
        signs(3)
        assert alive(pid) and up(), "full again: what is shown needs no new room"
        sim.wait(60)
    finally:
        time.sleep(1)
        subprocess.call(["hdiutil", "detach", "-quiet", "-force", DISK])
    print("full storage: ok")


main()
