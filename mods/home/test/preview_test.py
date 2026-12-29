"""The small pictures of recordings: preview_test.py <player> <the folder player_test.py has filled>. SPDX-License-Identifier: AGPL-3.0-or-later"""
import os
import signal
import struct
import subprocess
import sys
import time

player, folder = sys.argv[1:3]
bad = 0
OUT = folder + "/small.tgp"


def check(what, good, more=""):
    global bad
    bad += not good
    print("ok" if good else "BAD", what, "" if good else more)


def ffmpeg(*args):
    return subprocess.run(["ffmpeg", "-v", "error", "-y", *args], check=True, capture_output=True).stdout


def total(path):
    s = 0xcbf29ce484222325
    for b in open(path, "rb").read():
        s = (s ^ b) * 0x100000001b3 & 2**64 - 1
    return f"{s:x}"


LIB = folder + "/libs/libavcodec.so"
SUM = total(LIB)


def start(name, **env):
    if os.path.exists(OUT):
        os.remove(OUT)
    env = {**os.environ, "HOME_ROOT": folder, "HOME_BOOT": folder + "/boot", "PLAYER_MEMINFO": folder + "/meminfo", "DYLD_LIBRARY_PATH": folder + "/libs", "LD_LIBRARY_PATH": folder + "/libs", "PLAYER_AVCODEC": LIB, "PLAYER_AVCODEC_SUM": SUM, **env}
    return subprocess.Popen([player, "--picture", f"{folder}/{name}", OUT], stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env)


def make(name, **env):
    p = start(name, **env)
    err = p.communicate(timeout=40)[1].decode()
    return p.returncode, read(), err


def says(name):
    """What Home puts into its log"""
    return start(name).communicate(timeout=40)[0].decode()


def read():
    if not os.path.exists(OUT):
        return None
    b = open(OUT, "rb").read()
    w, h = struct.unpack("<HH", b[4:8])
    assert b[:4] == b"TGP1" and len(b) == 8 + w * h * 2, (b[:8], len(b))
    return w, h, struct.unpack(f"<{w * h}H", b[8:])


def far(got, want):
    """The mean difference of a colour, 0 to 255"""
    w, h, px = got
    rgb = [c for p in px for c in ((p >> 11) * 255 // 31, (p >> 5 & 63) * 255 // 63, (p & 31) * 255 // 31)]
    return sum(abs(a - b) for a, b in zip(rgb, want)) / len(rgb)


def state(linked=0, free_mb=200):
    open(folder + "/boot", "w").write("abc\n")
    open(folder + "/run/radio/dji", "w").write(f"boot=abc\npid=1\nlinked={linked}\narmed=0\nlost=0\n")
    open(folder + "/meminfo", "w").write(f"MemAvailable: {free_mb * 1024} kB\n")


os.makedirs(folder + "/run/radio", exist_ok=True)
state()
for name, size, matrix, options in (("p264.mov", "1920x1080", "bt709", "-c:v libx264"), ("p265.mov", "1280x720", "bt709", "-c:v libx265 -x265-params log-level=none -tag:v hvc1"),
                                    ("p43.mov", "720x576", "bt601", "-c:v libx264"), ("pfull.mov", "1920x1080", "bt709:out_range=full", "-c:v libx264 -color_range pc")):
    ffmpeg("-f", "lavfi", "-i", f"testsrc2=s={size}:r=30:d=3", "-vf", f"scale=out_color_matrix={matrix}" + (",setsar=16/15" if "43" in name else ""), *options.split(), "-g", "30", "-pix_fmt", "yuvj420p" if "full" in name else "yuv420p", "-threads", "2", f"{folder}/{name}")
    code, got, err = make(name)
    if code or not got:
        check(name, False, (code, err))
        continue
    want = (246, 185) if "43" in name else (328, 184)
    still = ffmpeg("-f", "lavfi", "-i", f"testsrc2=s={size}:r=30:d=3", "-vf", f"select=eq(n\\,30),scale={want[0]}:{want[1]}:flags=area,format=rgb24", "-frames:v", "1", "-f", "rawvideo", "-")
    check(f"{name}: {want[0]} x {want[1]}, the picture at a third, right colours", got[:2] == want and far(got, still) < 9, (got[:2], far(got, still)))
ffmpeg("-f", "lavfi", "-i", "color=black:s=640x360:r=30:d=2", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=1", "-filter_complex", "[0][1]concat", "-c:v", "libx264", "-g", "15", "-pix_fmt", "yuv420p", f"{folder}/dark.mov")
code, got, err = make("dark.mov")
check("dark at a third: another one", code == 0 and got and len(set(got[2])) > 50, (code, err))
for name in ("long.mov", "opengop.mp4", "hevcopen.mp4", "hevc.mov", "inside265.mov", "ctu265.mov"):
    if os.path.exists(f"{folder}/{name}"):
        code, got, err = make(name)
        check(f"{name}: a picture", code == 0 and got and got[0] == 328, (code, err))
for name, kind, options in (("open265.mov", "1", "-c:v libx265 -tag:v hvc1 -x265-params log-level=none:open-gop=1:keyint=30:min-keyint=30:scenecut=0"), ("closed265.mov", "0", "-c:v libx265 -tag:v hvc1 -x265-params log-level=none:open-gop=0:keyint=30:min-keyint=30:scenecut=0")):
    ffmpeg("-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=3", *options.split(), "-pix_fmt", "yuv420p", "-threads", "2", f"{folder}/{name}")
    code, got, err = make(name)
    at = 30 if kind == "0" else 0
    still = ffmpeg("-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=3", "-vf", f"select=eq(n\\,{at}),scale=328:184:flags=area,format=rgb24", "-frames:v", "1", "-f", "rawvideo", "-")
    check(f"{name}: from the start where the later ones need others, else from a third", code == 0 and got and far(got, still) < 9, (code, err, got and far(got, still)))
for name in ("cut.mov", "deep.mp4"):
    if os.path.exists(f"{folder}/{name}"):
        code, got, err = make(name)
        check(f"{name}: none, and it is not asked for again", code == 1 and got == (0, 0, ()), (code, err))
code, got, err = make("nowhere.mov")
check("no such file, or the card was pulled: nothing is kept", code == 3 and got is None, (code, err))
code, got, err = make("p264.mov", OLD_CRASHES="1")
check("the library dies on it: it is not asked for again", code == -signal.SIGABRT and got == (0, 0, ()), (code, err))
p = start("p264.mov", OLD_SLOW="5")
time.sleep(1)
p.terminate()
check("told to end: at once, and it can be asked for again", p.wait(2) == 3 and read() is None and not os.path.exists(OUT + ".new"))
os.rename(folder + "/libs/libavutil.so", folder + "/libs/away")
code, got, err = make("p264.mov", DYLD_FALLBACK_LIBRARY_PATH="/nowhere")
os.rename(folder + "/libs/away", folder + "/libs/libavutil.so")
check("goggles without that library: says so, nothing is kept", code == 2 and got is None, (code, err))
code, got, err = make("p264.mov", PLAYER_AVCODEC=folder + "/libs/nowhere.so")
check("no libavcodec: says so", code == 2 and got is None and "no " in err and "nowhere.so" in err, (code, err))
wrong = folder + "/libs/wrong.so"
b = bytearray(open(LIB, "rb").read())
b[len(b) // 2] ^= 1
open(wrong, "wb").write(b)
for what, more in (("one byte is different", {"PLAYER_AVCODEC": wrong}), ("a whole one, but not the known one", {"PLAYER_AVCODEC_SUM": "0"})):
    code, got, err = make("p264.mov", OLD_LOADED=folder + "/loaded", **more)
    check(f"another libavcodec, {what}: not even loaded, says why, nothing is kept", code == 2 and got is None and "is not the one of firmware" in err and not os.path.exists(folder + "/loaded"), (code, err))
code, got, err = make("p264.mov", OLD_LOADED=folder + "/loaded")
check("the known one is loaded", code == 0 and os.path.exists(folder + "/loaded"), (code, err))
os.remove(folder + "/loaded")
state(linked=1)
code, got, err = make("p264.mov")
check("an aircraft is on: not now", code == 3 and got is None, (code, err))
state(free_mb=62)
code, got, err = make("p264.mov")
check("what a load from memory leaves is enough", code == 0 and got, (code, err))
state(free_mb=48)
code, got, err = make("p264.mov")
check("little memory: not now", code == 3 and got is None, (code, err))
check("it says why", says("p264.mov").startswith("Not enough memory: 48 MB are free"))
code, got, err = make("p43.mov")
check("a smaller one needs less", code == 0 and got, (code, err))
state(free_mb=43)
code, got, err = make("p43.mov")
check("very little memory: not even begun", code == 3 and got is None, (code, err))
state()
print(bad, "bad")
sys.exit(bad != 0)
