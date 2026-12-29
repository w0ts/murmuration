"""A recording backwards: what is shown against ffmpeg's pictures in reverse.   back_test.py <player> <empty folder>
SPDX-License-Identifier: AGPL-3.0-or-later"""
import os
import subprocess
import sys
import time
import zlib

player, folder = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
os.makedirs(folder + "/run/radio", exist_ok=True)
bad, RATE, SECONDS = 0, 30, 4
X264, X265 = "-c:v libx264 -preset ultrafast -bf 0", "-c:v libx265 -preset ultrafast -tag:v hvc1 -x265-params log-level=none:bframes=0"
FILES = {
    "g30.mov": f"{X264} -g 30", "g7.mov": f"{X264} -g 7 -keyint_min 7 -sc_threshold 0", "alone.mov": f"{X264} -g 1", "one.mov": f"{X264} -g 9999 -keyint_min 9999 -sc_threshold 0",
    "h265.mov": f"{X265}:keyint=30", "b.mp4": "-c:v libx264 -preset fast -bf 3 -g 40", "open.mp4": "-c:v libx264 -preset fast -bf 3 -g 40 -x264-params open-gop=1:scenecut=0",
}
wanted = {}


def check(what, good, more=""):
    global bad
    bad += not good
    print("ok" if good else "BAD", what, "" if good else more)


def make():
    for name, how in FILES.items():
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", f"testsrc2=s=640x360:r={RATE}:d={SECONDS}", *how.split(), "-pix_fmt", "yuv420p", "-threads", "2", f"{folder}/{name}"], check=True)
        raw = subprocess.run(["ffmpeg", "-v", "error", "-i", f"{folder}/{name}", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-"], check=True, capture_output=True).stdout
        size = 640 * 360 * 3 // 2
        wanted[name] = ["%08x" % zlib.adler32(raw[i : i + 640 * 360]) for i in range(0, len(raw), size)]
        assert len(set(wanted[name])) == RATE * SECONDS, name
    open(folder + "/boot", "w").write("abc\n")


def around(linked=0, free_mb=150):
    open(folder + "/run/radio/dji", "w").write(f"boot=abc\nlinked={linked}\narmed=0\nlost=0\n")
    open(folder + "/meminfo", "w").write(f"MemAvailable: {free_mb * 1024} kB\n")


class Run:
    def __init__(self, name, start, percent, **env):
        self.name = name
        self.err = open(folder + "/err", "w+")
        if os.path.exists(folder + "/shown"):
            os.remove(folder + "/shown")
        env = {**os.environ, "HOME_ROOT": folder, "HOME_BOOT": folder + "/boot", "PLAYER_MEMINFO": folder + "/meminfo", "PLAYER_SHOWN": folder + "/shown", **env}
        self.p = subprocess.Popen([player, f"{folder}/{name}", str(start), str(percent)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.err, env=env, text=True)

    def until(self, word, seconds=30):
        end = time.time() + seconds
        while time.time() < end:
            line = self.p.stdout.readline()
            if not line or word in line:
                return line.strip()
        return ""

    def tell(self, text, wait=0.0):
        self.p.stdin.write(text)
        self.p.stdin.flush()
        time.sleep(wait)

    def shown(self):
        """(ms, which picture; -1: none of them)"""
        want = {s: i for i, s in enumerate(wanted[self.name])}
        lines = [line.split() for line in open(folder + "/shown")] if os.path.exists(folder + "/shown") else []
        return [(int(t[0]), want.get(t[1], -1)) for t in lines if len(t) == 2]

    def close(self):
        self.p.stdin.close()
        code = self.p.wait(5)
        self.err.seek(0)
        return code, self.err.read()


def all_of_them():
    for name in FILES:
        n, r = len(wanted[name]), Run(name, 99000, -100)
        said = r.until("start")
        code, err = r.close()
        got = [i for _, i in r.shown()]
        if name == "open.mp4":      # its key pictures do not free the decoder of what was before: some are left out or damaged after each jump. No recorder here makes such ones
            check(f"{name}: goes on to the start, in reverse", said == "at 0 start" and got[-1] == 0 and len(got) > 0.7 * n and [i for i in got if i >= 0] == sorted({i for i in got if i >= 0}, reverse=True), (said, got, err))
            continue
        if name.endswith("mov"):
            check(f"{name}: every picture, in reverse", said == "at 0 start" and code == 0 and got == list(range(n - 1, -1, -1)), (said, code, len(got), got[:9], got[-9:], err))
        else:       # nobody tells the decoder that the end has come: it keeps the very last ones
            check(f"{name}: every picture but the last few, in reverse", said == "at 0 start" and got and got == list(range(got[0], -1, -1)) and got[0] >= n - 5, (said, got[:9], got[-9:], err))
        if got:
            took = r.shown()[-1][0] - r.shown()[0][0]
            check(f"{name}: at its speed", abs(took - (len(got) - 1) * 1000 / RATE) < 600, (took, err))


def speeds():
    for percent, seconds in ((-25, 2.0), (-50, 1.5), (-200, 1.2)):
        r = Run("g30.mov", 99000, percent)
        r.until("go")
        time.sleep(seconds)
        got = r.shown()
        r.close()
        ms, pictures = got[-1][0] - got[0][0], got[0][1] - got[-1][1]
        check(f"{percent} %: the speed", got[0][1] == RATE * SECONDS - 1 and abs(pictures * 1000 / RATE / ms + percent / 100) < 0.1 * -percent / 100 + 0.03, (pictures, ms))
    r = Run("g30.mov", 0, 200)
    r.until("end")
    got = r.shown()
    r.close()
    check("200 %: the speed", abs(got[-1][0] - got[0][0] - SECONDS * 500) < 200, got[-1][0] - got[0][0])


def slow():
    """This decoder does about 100 pictures a second: too few to show every one of a long group"""
    for name in ("g30.mov", "one.mov"):
        r = Run(name, 99000, -100, PLAYER_SLOW="8000")
        r.until("start", 60)
        got = [i for _, i in r.shown()]
        _, err = r.close()
        steps = [a - b for a, b in zip(got, got[1:])]
        check(f"{name}, a slow decoder: fewer pictures, all right, in reverse, to the very first one", -1 not in got and min(steps) > 0 and max(steps) > 1 and got[-1] == 0, (got, err))
        gaps = sorted(b[0] - a[0] for a, b in zip(r.shown()[3:], r.shown()[4:]))
        check(f"{name}, a slow decoder: evenly", gaps[-2] < 2.2 * gaps[len(gaps) // 2], gaps)
        print("  ", len(got), "shown,", err.strip().splitlines()[-1])


def few_pictures():
    for free, keeps in ((150, 6), (80, 1)):
        around(free_mb=free)
        r = Run("g30.mov", 99000, -25)
        r.until("go")
        time.sleep(2)
        got = [i for _, i in r.shown()]
        _, err = r.close()
        steps = [a - b for a, b in zip(got, got[1:])]
        check(f"{free} MB free: right, in reverse", len(got) > 5 and min(steps) > 0 and -1 not in got, (got, err))
        check(f"{free} MB free: {keeps + 6 if keeps > 1 else 6} pictures", f", {keeps + 6 if keeps > 1 else 6} pictures" in err, err)
    around()


def the_joystick():
    r = Run("g30.mov", 99000, -100)
    r.until("go")
    time.sleep(1)
    r.tell("pause\n", 0.4)
    still = r.shown()
    time.sleep(0.6)
    check("still: nothing moves", r.shown() == still)
    r.tell("speed -50\ngo\n", 0.8)
    got = [i for _, i in r.shown()][len(still) :]
    check("on backwards from there", got == list(range(still[-1][1] - 1, still[-1][1] - 1 - len(got), -1)) and 8 <= len(got) <= 16, (still[-1], got))
    was = len(r.shown())
    r.tell("speed 50\n", 0.8)
    turn, got = r.shown()[was - 1][1], [i for _, i in r.shown()][was:]
    check("forwards from there", len(got) > 6 and abs(got[0] - turn) <= 2 and got == list(range(got[0], got[0] + len(got))), (turn, got))
    r.tell("speed -100\n", 0.6)
    was = r.shown()[-1][1]
    r.tell("pause\nseek 2000\n", 0.5)
    check("a jump while it stands still", r.shown()[-1][1] == 60 and r.p.poll() is None, (was, r.shown()[-1]))
    r.tell("go\n", 0.5)
    got = [i for _, i in r.shown()]
    check("and on backwards", got[-1] < 58 and got[got.index(60, len(got) - 20) :] == list(range(60, got[-1] - 1, -1)), got[-20:])
    r.until("start")
    r.tell("speed 100\ngo\n", 0.6)
    got = [i for _, i in r.shown()]
    check("from the start forwards", 8 < got[-1] < 25 and got[-3:] == [got[-1] - 2, got[-1] - 1, got[-1]], got[-20:])
    r.until("end")
    r.tell("speed -200\n", 0.4)
    check("from the end backwards", 80 < r.shown()[-1][1] < 115, r.shown()[-5:])
    r.tell("".join(f"speed {s}\n" for s in (25, -25, 50, -50, 100, -100, 0, 9999, -9999)) + "speed\nspeed x\n", 0.5)
    code, err = r.close()
    check("many wishes at once, and nonsense", code == 0, err)
    r = Run("g30.mov", 0, -25)
    check("backwards from the very start: at the start", r.until("start") == "at 0 start" and [i for _, i in r.shown()] == [0], r.shown())
    r.close()


def no_pictures():
    """30 pictures in a group, 4 groups: without an end it would look through all of them, in a long recording for minutes"""
    for after, name, word in (("0", "g7.mov", "gives no picture"), ("20", "g7.mov", "does not go on")):
        r, began = Run(name, 99000, -100, PLAYER_MUTE=after), time.time()
        said = r.until("why")
        took = time.time() - began
        code, err = r.close()
        check(f"no picture comes out after {after}: it ends, and says why", word in said and code == 1 and took < 3, (said, code, took, err))
    r = Run("one.mov", 99000, -100, PLAYER_MUTE="0")
    check("no picture, and only one round: it ends", "gives no picture" in r.until("why"), "")
    r.close()


def aircraft():
    r = Run("g30.mov", 99000, -25)
    r.until("go")
    around(linked=1)
    check("an aircraft comes: it ends", "aircraft" in r.until("why", 3))
    r.close()
    around()


make()
around()
for test in (all_of_them, speeds, slow, few_pictures, no_pictures, the_joystick, aircraft):
    test()
print(bad, "bad")
sys.exit(bad != 0)
