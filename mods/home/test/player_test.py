"""The player with real files: what it shows, and when, against ffmpeg's own decoding.   player_test.py <player> <empty folder>
SPDX-License-Identifier: AGPL-3.0-or-later"""
import os
import signal
import struct
import subprocess
import sys
import time

player, folder = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
os.makedirs(folder + "/run/radio", exist_ok=True)
bad = 0
RATE = 30
FILES = {   # name: length, encoder options
    "plain.mov": (4, "-c:v libx264 -preset ultrafast -bf 0 -g 30"),
    "bframes.mp4": (4, "-c:v libx264 -preset fast -bf 3 -g 40"),
    "opengop.mp4": (4, "-c:v libx264 -preset fast -bf 3 -g 40 -x264-params open-gop=1:scenecut=0"),
    "hevc.mov": (4, "-c:v libx265 -preset ultrafast -x265-params bframes=0:keyint=30:log-level=none -tag:v hvc1"),
    "hevcopen.mp4": (4, "-c:v libx265 -preset fast -x265-params bframes=3:keyint=40:open-gop=1:scenecut=0:log-level=none -tag:v hvc1"),
    "long.mov": (4, "-c:v libx264 -preset ultrafast -bf 0 -g 9999"),
    "deep.mp4": (1, "-c:v libx264 -preset ultrafast -pix_fmt yuv420p10le"),
}


def check(what, good, more=""):
    global bad
    bad += not good
    print("ok" if good else "BAD", what, "" if good else more)


def ffmpeg(*args):
    subprocess.run(["ffmpeg", "-v", "error", "-y", *args], check=True)


def make():
    for name, (seconds, options) in FILES.items():
        pixels = [] if "pix_fmt" in options else ["-pix_fmt", "yuv420p"]
        ffmpeg("-f", "lavfi", "-i", f"testsrc2=s=640x360:r={RATE}:d={seconds}", "-f", "lavfi", "-i", f"sine=d={seconds}", *options.split(), *pixels,
               "-c:a", "aac", "-threads", "2", f"{folder}/{name}")
    whole = open(f"{folder}/plain.mov", "rb").read()
    open(f"{folder}/cut.mov", "wb").write(whole[: len(whole) // 2])
    ffmpeg("-i", f"{folder}/plain.mov", "-c", "copy", "-movflags", "+faststart", f"{folder}/front.mov")
    front = open(f"{folder}/front.mov", "rb").read()
    open(f"{folder}/halfthere.mov", "wb").write(front[: len(front) * 6 // 10] + bytes(16))
    sizes(whole)
    ffmpeg("-i", f"{folder}/plain.mov", "-c", "copy", "-movflags", "+frag_keyframe+empty_moov", f"{folder}/fragments.mp4")


def sizes(whole):
    """An index that says another size than the video (some write the size before the edges are cut off), and a video that becomes larger on its way"""
    at = whole.index(b"avc1", whole.rindex(b"moov")) + 28
    assert struct.unpack(">HH", whole[at : at + 4]) == (640, 360)
    for name, w, h in (("small.mov", 320, 180), ("line.mov", 640, 358), ("coded.mov", 640, 368)):
        open(f"{folder}/{name}", "wb").write(whole[:at] + struct.pack(">HH", w, h) + whole[at + 4 :])
    for kind, tag, options in (("h264", "avc1", "-c:v libx264 -preset ultrafast -bf 0"), ("hevc", "hev1", "-c:v libx265 -preset ultrafast -x265-params bframes=0:log-level=none")):
        for i, size in enumerate(("640x360", "1280x720")):
            ffmpeg("-f", "lavfi", "-i", f"testsrc2=s={size}:r={RATE}:d=1", *options.split(), "-pix_fmt", "yuv420p", "-threads", "2", "-f", kind, f"{folder}/{i}.{kind}")
        open(f"{folder}/both.{kind}", "wb").write(b"".join(open(f"{folder}/{i}.{kind}", "rb").read() for i in (0, 1)))
        ffmpeg("-r", str(RATE), "-f", kind, "-i", f"{folder}/both.{kind}", "-c", "copy", "-tag:v", tag, f"{folder}/grows.{kind}.mov")

    # as cameras make them: 1080 lines stored as 1088; 4:3 stored wide, with another size in tkhd; and what differs in the index
    for name, (size, options) in GOOD.items():
        ffmpeg("-f", "lavfi", "-i", f"testsrc2=s={size}:r={RATE}:d=1", *options.split(), "-pix_fmt", "yuv420p", "-threads", "2", f"{folder}/{name}")
    for name in [n for n in GOOD if n.startswith("full")]:
        b = open(f"{folder}/{name}", "rb").read()
        at = b.index(b"\x07\x80\x04\x38", b.rindex(b"stsd"))
        open(f"{folder}/said1088-{name}", "wb").write(b[: at + 2] + struct.pack(">H", 1088) + b[at + 4 :])
        at = b.rindex(b"tkhd") + 4 + 76
        assert struct.unpack(">II", b[at : at + 8]) == (1920 << 16, 1080 << 16)
        open(f"{folder}/tkhd-{name}", "wb").write(b[:at] + struct.pack(">II", 1280 << 16, 720 << 16) + b[at + 8 :])

    b = bytearray(open(f"{folder}/inside265.mov", "rb").read())
    b[b.rindex(b"hvcC") + 4 + 22] = 0                   # no sets in the index: only in the pictures
    open(f"{folder}/inside265.mov", "wb").write(b)


X264, X265 = "-c:v libx264 -preset ultrafast -bf 0", "-c:v libx265 -preset ultrafast -x265-params bframes=0:log-level=none"
GOOD = {
    "full264.mov": ("1920x1080", X264), "full265.mov": ("1920x1080", X265 + " -tag:v hvc1"), "ctu265.mov": ("1920x1080", X265 + ":min-cu-size=32 -tag:v hvc1"),
    "wide264.mov": ("1440x1080", X264 + " -vf setsar=4/3"), "wide265.mov": ("1440x1080", X265 + " -vf setsar=4/3 -tag:v hvc1"),
    "narrow264.mov": ("960x720", X264 + " -vf setsar=1/1"), "pal264.mov": ("720x576", X264 + " -vf setsar=16/15"), "pal265.mov": ("720x576", X265 + " -vf setsar=16/15 -tag:v hvc1"),
    "uncut264.mov": ("1920x1088", X264), "uncut265.mov": ("1920x1088", X265 + " -tag:v hvc1"), "inside265.mov": ("1920x1080", X265 + ":repeat-headers=1 -tag:v hev1"),
}


def good_ones():
    """None of these may be refused, whatever their index says"""
    shown = {"full": "1920 x 1080", "said": "1920 x 1080", "tkhd": "1920 x 1080", "ctu2": "1920 x 1080", "insi": "1920 x 1080", "uncu": "1920 x 1080", "wide": "1440 x 1080", "narr": "960 x 720", "pal2": "720 x 576", "smal": "640 x 360", "line": "640 x 360", "code": "640 x 360"}
    for name in [*GOOD, *(k + n for n in GOOD if n.startswith("full") for k in ("said1088-", "tkhd-")), "small.mov", "line.mov", "coded.mov"]:
        r = Run(name)
        end = r.until("end")
        r.close()
        r.err.seek(0)
        said = r.err.read()
        check(f"{name}: played, {shown[name[:4]]}", end and shown[name[:4]] in said and len(r.shown()) > 10, (r.said[-2:], said))


def pictures(name):
    """The checksum of each picture's brightness, as ffmpeg has it"""
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", f"{folder}/{name}", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-"], check=True, capture_output=True).stdout
    size = 640 * 360 * 3 // 2
    import zlib
    return ["%08x" % zlib.adler32(raw[i : i + 640 * 360]) for i in range(0, len(raw), size)]


class Run:
    def __init__(self, name, start=0, **env):
        self.shown_path = f"{folder}/shown"
        if os.path.exists(self.shown_path):
            os.remove(self.shown_path)
        env = {**os.environ, "HOME_ROOT": folder, "HOME_BOOT": folder + "/boot", "PLAYER_MEMINFO": folder + "/meminfo", "PLAYER_SHOWN": self.shown_path, **env}
        self.err = open(f"{folder}/err", "w+")
        self.p = subprocess.Popen([player, f"{folder}/{name}", str(start)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.err, env=env, text=True)
        self.said = []

    def until(self, word, seconds=15):
        end = time.time() + seconds
        while time.time() < end:
            line = self.p.stdout.readline()
            if not line:
                return None
            self.said.append(line.strip())
            if word in line:
                return line.strip()
        return None

    def tell(self, text):
        self.p.stdin.write(text)
        self.p.stdin.flush()

    def close(self):
        self.p.stdin.close()
        began = time.time()
        code = self.p.wait(5)
        self.p.stdout.close()
        return code, time.time() - began

    def shown(self):
        lines = [line.split() for line in open(self.shown_path)] if os.path.exists(self.shown_path) else []
        return [(int(t[0]), t[1]) for t in lines if len(t) == 2]


def state(linked=0, lost=0, free_mb=80):
    open(folder + "/boot", "w").write("abc\n")
    open(folder + "/run/radio/dji", "w").write(f"boot=abc\npid=1\nlinked={linked}\narmed=0\nlost={lost}\naloft={lost}\naircraft=Avata 2\n")
    open(folder + "/meminfo", "w").write(f"MemTotal: 1000000 kB\nMemAvailable: {free_mb * 1024} kB\n")


def plays_all():
    for name in ("plain.mov", "bframes.mp4", "opengop.mp4", "hevc.mov", "hevcopen.mp4", "front.mov"):
        want = pictures(name)
        r = Run(name, PLAYER_CLOCK="1")          # its own time: a busy Mac changes nothing
        end = r.until("end")
        r.close()
        got = [s for _, s in r.shown()]
        # the decoder keeps the last few of a reordered recording: nobody tells it that the end has come.
        held = 0 if name in ("plain.mov", "hevc.mov", "front.mov") else 4
        places = [want.index(s) if s in want else -1 for s in got]
        check(f"{name}: right pictures in the right order", end and -1 not in places and places == list(range(len(places))) and len(places) >= len(want) - held,
              f"{end} {len(got)} of {len(want)} {places[:5]} {places[-5:]}")
        took = r.shown()[-1][0] - r.shown()[0][0]
        check(f"{name}: at the right speed", abs(took - places[-1] * 1000 / RATE) < 150, took)


def jumps():
    for name in ("plain.mov", "bframes.mp4", "opengop.mp4", "hevc.mov", "hevcopen.mp4", "long.mov"):
        want = pictures(name)
        r = Run(name)
        r.until("go")
        r.tell("pause\n")
        r.until("pause")
        for ms in (3000, 1500, 0, 2700):
            r.tell(f"seek {ms}\n")
            time.sleep(0.6)
            i, got = -(-ms * RATE // 1000), r.shown()[-1][1]
            check(f"{name}: jump to {ms}", got == want[i], f"{got} is {want.index(got) if got in want else 'none of them'}, not {i}")
        r.close()
    r = Run("plain.mov")
    r.until("go")
    r.tell("pause\nseek 99000\n")
    time.sleep(1)
    check("a jump behind the end shows the last picture", r.shown()[-1][1] == pictures("plain.mov")[-1])
    r.tell("seek 0\ngo\n")
    time.sleep(1)
    check("and from there it plays again", r.shown()[-1][1] in pictures("plain.mov")[15:40])
    r.tell("".join(f"seek {ms}\n" for ms in range(0, 3000, 100)))
    time.sleep(0.5)
    check("of many wishes only the last counts", len(r.err.read() if r.err.seek(0) == 0 else "") and open(folder + "/err").read().count("jump to") <= 4)
    r.close()


def start_later():
    r = Run("plain.mov", 2000)
    r.until("go")
    check("starts at 2 s", r.shown()[0][1] == pictures("plain.mov")[60])
    r.close()


def slow_decoder():
    r = Run("plain.mov", PLAYER_SLOW="60000")
    time.sleep(3)
    check("a decoder that is too slow: slower, not stuck", len(r.shown()) > 20, len(r.shown()))
    r.close()


def pauses():
    r = Run("plain.mov")
    r.until("go")
    r.tell("pause\n")
    r.until("pause")
    n = len(r.shown())
    time.sleep(3.5)
    check("pause: nothing moves, and it is no error", len(r.shown()) == n and r.p.poll() is None)
    r.tell("go\n")
    time.sleep(0.5)
    check("and goes on", n + 8 < len(r.shown()) < n + 22, (n, len(r.shown())))
    r.close()


def refuses():
    for name, words in (("cut.mov", "cut off"), ("deep.mp4", "format"), ("fragments.mp4", "cut off"), ("none.mov", "cut off")):
        r = Run(name)
        said = r.until("why")
        check(f"{name}: refused", said and words in said.lower() and r.close()[0] == 1 and not r.shown(), said)
    state(free_mb=50)
    r = Run("plain.mov")
    said = r.until("why")
    check("too little memory: refused", said and "memory" in said.lower(), said)
    r.close()
    state(linked=1)
    r = Run("plain.mov")
    said = r.until("why")
    check("an aircraft is on: refused", said and "drone" in said, said)
    r.close()
    state()
    good_ones()
    for kind in ("h264", "hevc"):
        r = Run(f"grows.{kind}.mov")
        r.until("end")
        check(f"{kind} becomes larger on its way: it ends there", 20 <= len(r.shown()) <= RATE and r.close()[0] == 0, (len(r.shown()), r.said[-2:]))
    r = Run("halfthere.mov")
    said = r.until("end")
    check("breaks off: plays what is there", said and len(r.shown()) > 30, (said, len(r.shown())))
    r.close()


def aircraft_comes():
    for what in ({"linked": 1}, {"lost": 1}):
        state()
        r = Run("plain.mov")
        r.until("go")
        state(**what)
        said = r.until("why", 3)
        check(f"an aircraft comes {what}: it ends", said and "drone" in said and "closed" in open(r.shown_path).read(), said)
        r.close()
    state(lost=2)
    r = Run("plain.mov")
    check("one lost before, Home has asked: plays", r.until("go"))
    state(lost=0)
    check("its time is over: it goes on", not r.until("why", 2))
    state(lost=3)
    said = r.until("why", 3)
    check("another one is lost: it ends", said and "drone" in said, said)
    r.close()
    state()


def ends():
    r = Run("plain.mov")
    r.until("go")
    code, took = r.close()
    check("ends with its pipe", code == 0 and took < 0.5 and "closed" in open(r.shown_path).read(), (code, took))
    home = subprocess.Popen(["sh", "-c", f'(sleep 60) | "{player}" "{folder}/plain.mov" 0 >/dev/null 2>&1 & echo $!; wait'], stdout=subprocess.PIPE, text=True, start_new_session=True,
                            env={**os.environ, "HOME_ROOT": folder, "HOME_BOOT": folder + "/boot", "PLAYER_MEMINFO": folder + "/meminfo", "PLAYER_SHOWN": folder + "/shown"})
    pid = int(home.stdout.readline())
    time.sleep(1)
    os.killpg(home.pid, signal.SIGTERM)
    time.sleep(1)
    try:
        os.kill(pid, 0)
        alive = True
    except ProcessLookupError:
        alive = False
    check("ends on SIGTERM", not alive)
    home.stdout.close()
    home.wait()


def broken_files():
    """Bytes of the index changed: it may play or refuse, never crash or hang"""
    whole = open(f"{folder}/bframes.mp4", "rb").read()
    index = whole.rindex(b"moov")
    crashes = []
    for i in range(120):
        b = bytearray(whole)
        at = index + 8 + (i * 7919) % (len(b) - index - 12)
        b[at : at + 4] = struct.pack(">I", (0, 1, 0x7FFFFFFF, 0xFFFFFFFF)[i % 4])
        open(f"{folder}/fuzz.mp4", "wb").write(b)
        r = Run("fuzz.mp4")
        time.sleep(0.05)
        code, took = r.close()
        if code not in (0, 1) or took > 3:
            crashes.append((i, code, took, open(folder + "/err").read()[-300:]))
    check("120 broken indexes: no crash", not crashes, crashes[:2])


state()
make()
for test in (plays_all, jumps, start_later, slow_decoder, pauses, refuses, aircraft_comes, ends, broken_files):
    test()
print(bad, "bad")
sys.exit(bad != 0)
