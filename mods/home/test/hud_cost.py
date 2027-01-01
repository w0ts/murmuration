"""What home_hud costs on this computer (not the goggles).   python3 hud_cost.py <home_hud> <folder of the fonts>

SPDX-License-Identifier: AGPL-3.0-or-later
"""
import os
import subprocess
import sys
import tempfile
import time

CARD_KB = (1920 * 240 * 4 + 40) // 1024


def rollup(pid: int) -> dict[str, int]:
    lines = open(f"/proc/{pid}/smaps_rollup").read().splitlines()[1:]
    return {line.split(":")[0]: int(line.split()[1]) for line in lines}


def run(style: str, env: dict[str, str]) -> None:
    with tempfile.TemporaryDirectory(dir="/dev/shm") as folder:
        os.mkdir(f"{folder}/display")
        p = subprocess.Popen([sys.argv[1], sys.argv[2], folder, f"{folder}/times"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, env={**os.environ, **env})
        most = 0
        for i in range(260):
            p.stdin.write(f"style={style}\nf00=72\t%\nf10={-60 - i // 5 % 9}\tdB\nb11=VIDEO\t75\t0\na00=\t14:32\na10=\tR1 {-60 - i // 5 % 9} dB\ng1=75\t0\nend\n".encode())
            p.stdin.flush()
            time.sleep(0.05)
            most = max(most, rollup(p.pid)["Pss"])
        now = rollup(p.pid)
        told = dict(line.split("=") for line in open(f"{folder}/times").read().split())
        p.stdin.close()
        p.wait()
        print(f"{style:6} {'ground given' if env else 'ground kept':14} PSS between {now['Pss']} KB, most seen {most} KB, peak of all pages {told['peak_kb']} KB (card file {CARD_KB} KB in each); "
              f"a drawing {told['mean_us']} us, longest {told['most_us']} us, {told['drawings']} drawings in {told['seconds']} s, CPU {told['cpu_ms']} ms")


for look in ("arena", "canopy"):
    for how in ({}, {"HUD_GIVE_GROUND": "1"}):
        run(look, how)
