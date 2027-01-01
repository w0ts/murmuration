"""The goggles' side of the player (rust/player/edge) with made-up libraries.   player_goggles_test.py <player> <folder of player_test.py>
SPDX-License-Identifier: AGPL-3.0-or-later"""
import fcntl
import os
import subprocess
import sys
import threading
import time

player, folder = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
lease, answer = folder + "/tg/display/gui_hide", folder + "/tg/display/gui_hidden"
os.makedirs(folder + "/tg/display", exist_ok=True)
bad, going, seen = 0, True, []


def held():
    try:
        with open(lease) as f:
            fcntl.flock(f, fcntl.LOCK_SH | fcntl.LOCK_NB)
        return False
    except FileNotFoundError:
        return False
    except BlockingIOError:
        return True


def core_display():
    while going:
        if held():
            try:
                line = open(lease).read()
            except FileNotFoundError:       # given back in this moment
                continue
            if line and (not seen or seen[-1] != line):
                seen.append(line)
            open(answer, "w").close()
        elif os.path.exists(answer):
            os.remove(answer)
        time.sleep(0.02)


def check(what, good, more=""):
    global bad
    bad += not good
    print("ok" if good else "BAD", what, "" if good else more)


def run(name="plain.mov", wishes=(), seconds=2.0, start=("0",), **env):
    env = {**os.environ, "HOME_ROOT": folder, "HOME_BOOT": folder + "/boot", "PLAYER_MEMINFO": folder + "/meminfo", "TG_RUN_ROOT": folder + "/tg", "FAKE_LOG": folder + "/fake",
           "DYLD_LIBRARY_PATH": folder + "/libs", "LD_LIBRARY_PATH": folder + "/libs", **env}
    if os.path.exists(folder + "/fake"):
        os.remove(folder + "/fake")
    err = open(folder + "/err", "w+")
    p = subprocess.Popen([player, f"{folder}/{name}", *start], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err, env=env, text=True)
    for after, text in wishes:
        time.sleep(after)
        p.stdin.write(text)
        p.stdin.flush()
    time.sleep(seconds)
    try:
        out, _ = p.communicate("", timeout=5)
    except subprocess.TimeoutExpired:
        p.kill()
        out = "HANGS"
    err.seek(0)
    shown = [int(x) for x in open(folder + "/fake")] if os.path.exists(folder + "/fake") else []
    return p.returncode, out, err.read(), shown


t = threading.Thread(target=core_display, daemon=True)
t.start()
for n in ("6", "12"):
    open(folder + "/meminfo", "w").write(f"MemAvailable: {80 if n == '6' else 90} MB\n".replace(" MB", "000 kB"))
    code, out, err, shown = run(seconds=8, PLAYER_PICTURES=n)
    check(f"{n} pictures: all shown, in order", code == 0 and shown == sorted(shown) and len(shown) >= 110 and shown[0] == 1 and "end" in out, (code, len(shown), err))
code, out, err, shown = run(PLAYER_ENLARGE="0")
check("not enlarged: in the middle", code == 0 and len(shown) > 40, (code, len(shown), err))
code, out, err, shown = run(FAKE_2D="20")
check("the 2D engine fails after 20: it goes on, small, in the middle", code == 0 and len(shown) > 40 and shown == sorted(shown) and err.count("stays small") == 1, (code, len(shown), err))
code, out, err, shown = run(FAKE_REFUSES="/dev/dji_c2d")
check("no 2D engine: small, in the middle", code == 0 and len(shown) > 40, (code, len(shown), err))
code, out, err, shown = run(seconds=3, FAKE_2D="-20")
check("the 2D engine does not come back: the player ends, the screen is free", code == -14 and not held(), (code, len(shown), err))
if os.path.exists(folder + "/full264.mov"):
    for name, size in (("wide264.mov", "1920x1080"), ("narrow264.mov", "1440x1080"), ("pal265.mov", "1440x1080"), ("full264.mov", "")):
        code, out, err, shown = run(name, seconds=2)
        check(f"{name}: shown as {size or 'it is'}", code == 0 and len(shown) > 10 and ("fake: 2D " + size in err if size else "2D" not in err), (code, len(shown), err))
    for name in ("full264.mov", "said1088-full264.mov", "ctu265.mov", "uncut264.mov", "uncut265.mov"):
        code, out, err, shown = run(name, seconds=2, FAKE_LINES="1088")
        check(f"{name}: room for all 1088 lines", code == 0 and len(shown) > 10 and "broken" not in err, (code, out, err))
check("asks for the screen, DJI's UI visible, the buttons kept from it, and says that it is the player", seen and "alpha=255 player keys=" in seen[0], seen)
check("the screen is free again", not held() and not os.path.exists(lease))
code, out, err, shown = run(wishes=[(0.5, "pause\n"), (0.3, "seek 3000\n"), (0.3, "seek 1000\ngo\n"), (0.3, "seek 0\n"), (0.2, "seek 2000\n")])
check("jumps: no picture is lost", code == 0 and err.count("jump to") >= 3 and len(shown) > 40, (code, shown[-5:], err))
open(folder + "/meminfo", "w").write("MemAvailable: 150000 kB\n")
for more in ({}, {"PLAYER_ENLARGE": "0"}, {"PLAYER_PICTURES": "6"}, {"FAKE_REFS": "3"}):
    code, out, err, shown = run(seconds=6, start=("99000", "-100"), **more)
    check(f"backwards, {more or 'as it is'}: to the start", code == 0 and " start" in out and len(shown) >= (10 if "PLAYER_PICTURES" in more else 25) and "broken" not in err, (code, out[-60:], len(shown), err))
    print("  ", len(shown), "shown,", err.strip().splitlines()[-1])
for more, has in (({"FAKE_ROOM": "17"}, 9), ({"FAKE_ROOM": "14"}, 6), ({"FAKE_ROOM": "10", "PLAYER_ENLARGE": "0"}, 6), ({"FAKE_MOST": "6"}, 6), ({"FAKE_MOST": "6", "PLAYER_ENLARGE": "0"}, 6)):
    code, out, err, shown = run(seconds=4, start=("99000", "-100"), **more)
    check(f"backwards, {more}: with {has} pictures instead of 12", code == 0 and len(shown) >= 10 and f"player: only {has} pictures" in err and "broken" not in err, (code, out[-60:], len(shown), err))
code, out, err, shown = run(seconds=0.5, start=("99000", "-100"), FAKE_ROOM="9", PLAYER_ENLARGE="0")
check("not even room for 6: says so", code == 1 and "Not enough memory" in out and "broken" not in err, (code, out, err))
code, out, err, shown = run(start=("99000", "-50"), wishes=[(0.5, "speed 100\n"), (0.3, "speed -200\n"), (0.3, "pause\n"), (0.2, "speed 25\ngo\n"), (0.2, "speed -25\nseek 1000\n")])
check("turns: no picture is lost", code == 0 and len(shown) > 25 and "broken" not in err, (code, out[-60:], err))
code, out, err, shown = run(seconds=4.5, FAKE_REFS="6", PLAYER_ENLARGE="0")
check("a decoder that keeps too many pictures: says so", code == 1 and "does not go on" in out + err or "no picture" in out + err, (code, out, err))
# The pictures come out of the video memory: they do not count as ordinary memory
def room(ordinary, video):
    with open(folder + "/meminfo.new", "w") as f:       # at once: the player may be reading it
        f.write(f"MemAvailable: {ordinary * 1024} kB\n")
    os.replace(folder + "/meminfo.new", folder + "/meminfo")
    open(folder + "/heap", "w").write(f"  total orphaned                0\n      used size:        182128640\n      free size:        {video << 20}\n")


def timed(**how):
    began = time.time()
    return (*run(**how), time.time() - began)


HEAP = {"PLAYER_HEAP": folder + "/heap"}
room(54, 190)
code, out, err, shown = run(**HEAP)
check("54 MB are free, and 190 of the video memory: plays", code == 0 and len(shown) > 40, (code, out, err))
room(20, 190)
code, out, err, shown = run(seconds=1, **HEAP)
check("20 MB: refused at once", code == 1 and "Not enough memory: 20 MB are free, 50 are needed" in out and not shown, (code, out, err))
room(45, 190)
code, out, err, shown, took = timed(seconds=3.5, **HEAP)
check("45 MB, and it stays so: refused after 3 s", code == 1 and "45 MB are free" in out and err.count("MB of memory free") > 5 and not shown, (code, out, err))
later = threading.Timer(1.2, room, (52, 190))
later.start()
code, out, err, shown = run(seconds=3.5, **HEAP)
later.join()
check("45 MB, then 52: plays", code == 0 and len(shown) > 40, (code, out, err))
room(45, 190)
code, out, err, shown, took = timed(seconds=0.5, **HEAP)
check("Home does not want it any more while it waits: it ends without a word", code == 0 and not out and not shown and took < 2 and not held(), (code, out, err, took))
code, out, err, shown = run(seconds=3.5, wishes=[(0.2, "pause\n")], **HEAP)
check("a wish while it waits does not end it", code == 1 and "45 MB" in out, (code, out, err))
room(150, 60)
code, out, err, shown = run(seconds=1, **HEAP)
check("the video memory is short: refused", code == 1 and "Not enough picture memory: 60 MB are free" in out and not shown, (code, out, err))
room(60, 120)
code, out, err, shown = run(seconds=4, start=("99000", "-100"), **HEAP)
check("backwards: as many pictures as the video memory has room for", code == 0 and "12 pictures" in err and len(shown) > 10, (code, out, err))
room(150, 190)
for what in ("initialize", "/dev/dji_display", "display_open", "plane", "/dev/ion0", "/dev/vdec0", "mem_alloc", "start"):
    code, out, err, shown = run(seconds=0.5, FAKE_REFUSES=what)
    check(f"{what} fails: says so and gives the screen back", code == 1 and "why " in out and "broken" not in err and not held(), (code, out, err))
code, out, err, shown = run(seconds=2.5, FAKE_HANGS="1", FAKE_REFUSES="start")
check("it ends by itself, and the driver does not let go: gone after 2 s all the same", code == -14 and not held(), (code, out, err))
with open(lease, "w") as other:
    fcntl.flock(other, fcntl.LOCK_EX)
    code, out, err, shown = run(seconds=1.5)
    check("another program has the screen: refused", code == 1 and "Another program" in out and not shown, (code, out))
going = False
t.join()
if os.path.exists(answer):
    os.remove(answer)
code, out, err, shown, took = timed(seconds=0.5)
check("Back while it waits for the screen: it ends at once", code == 1 and took < 0.9 and not os.path.exists(lease), (code, out, err, took))
code, out, err, shown, took = timed(seconds=0.5, wishes=[(0.2, "pause\n")])
check("the same after a wish", code == 1 and took < 1.1 and not os.path.exists(lease), (code, out, err, took))
code, out, err, shown = run(seconds=4)
check("no answer from the screen: refused", code == 1 and "does not answer" in out and not os.path.exists(lease), (code, out))
why = folder + "/tg/display/gui_hide.why"
with open(why, "w") as f:
    f.write("cameras\n")
code, out, err, shown = run(seconds=4)
check("the front camera stays open: it is named", code == 1 and "why Front camera on" in out, (code, out))
os.remove(why)


def closes_later():
    while not held():
        time.sleep(0.01)
    time.sleep(2)               # the longest that the camera view takes to close
    open(answer, "w").close()


late = threading.Thread(target=closes_later, daemon=True)
late.start()
code, out, err, shown = run(seconds=5)
check("the front camera closes in 2 s: it plays", len(shown) > 40, (code, out, err))
late.join()
os.remove(answer)
print(bad, "bad")
sys.exit(bad != 0)
