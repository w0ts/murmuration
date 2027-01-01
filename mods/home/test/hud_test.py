"""home_hud as Home and core.display see it.   python3 hud_test.py <home_hud> <folder of the fonts> [folder for pictures]

SPDX-License-Identifier: AGPL-3.0-or-later
"""
import fcntl
import os
import signal
import struct
import subprocess
import sys
import tempfile
import time
import unittest

PROGRAM, FONTS = sys.argv[1], sys.argv[2]
PICTURES = sys.argv[3] if len(sys.argv) > 3 else None
W, H = 1920, 240
# as hud_say.rs says them (its tests have the same lines)
ARENA = "style=arena\ntheme=0\nbar=240\na00=REC\t02:20\na01=\tSD 1h20m  14:32\na02=\tGOGGLES 72%  58C\ng0=72\t0\na10=\tR1  -62 dB\na11=\t5658 MHz  NTSC\na12=\tANT 1 3\ng1=75\t0\n"
CANOPY = "style=canopy\ntheme=1\nrec=140\nf00=72\t% GOGGLES\nb00=GOGGLES\t72\t0\nr01=58C  SD 1h20m  14:32\nf10=-62\tdB\nf11=R1\t\nb11=VIDEO\t75\t0\nr10=5658 MHz  NTSC\nr11=ANT 1 3\n"
LOST = "w=red\tSignal lost 12s\nw=amber\tSD card full\nw=red\tGoggles battery 4%\n"


# the longest of each line, as one that flies for long sees them
WIDEST = "style=arena\ntheme=0\nbar=240\na00=REC\t1:02:20\na01=\tSD 10h20m  14:32\na02=\tGOGGLES 100%  100C\ng0=100\t0\na10=\tCH 15  -100 dB\na11=\t5658 MHz  NTSC\na12=\tANT 1 2 3 4\ng1=100\t0\n"
BAR = 240


class Hud:
    def __init__(self, folder: str, program: str = PROGRAM, **env: str) -> None:
        os.makedirs(f"{folder}/display", exist_ok=True)
        self.card, self.lock = f"{folder}/display/overlay", f"{folder}/display/overlay.lock"
        self.p = subprocess.Popen([program, FONTS, folder, f"{folder}/times"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env={**os.environ, **env})
        os.set_blocking(self.p.stdout.fileno(), False)

    def say(self, text: str) -> None:
        self.p.stdin.write((text + "end\n").encode())
        self.p.stdin.flush()

    def answers(self) -> list[str]:
        return (self.p.stdout.read() or b"").decode().split()

    def until_up(self, text: str) -> None:
        for _ in range(60):
            self.say(text)
            time.sleep(0.05)
            if "up=1" in self.answers():
                return
        raise AssertionError("no card")

    def frame(self) -> tuple[tuple[int, ...], bytes]:
        raw = read(self.card)
        return struct.unpack_from("<IIiiiiiiii", raw), raw[40:]

    def held(self) -> bool:
        with open(self.lock) as f:
            try:
                fcntl.flock(f, fcntl.LOCK_SH | fcntl.LOCK_NB)
            except BlockingIOError:
                return True
        return False

    def end(self) -> int:
        self.p.stdin.close()
        code = self.p.wait(3)
        self.p.stdout.close()
        return code


def read(path: str) -> bytes:
    with open(path, "rb") as f:
        return f.read()


def keep(name: str, pixels: bytes) -> None:
    if PICTURES:
        with open(f"{PICTURES}/{name}.bgra", "wb") as f:
            f.write(pixels)


def lit(pixels: bytes, x0: int, x1: int) -> int:
    return sum(sum(1 for a in pixels[(y * W + x0) * 4 + 3:(y * W + x1) * 4:4] if a) for y in range(0, H, 3))


def bright(pixels: bytes, x0: int, x1: int) -> int:
    return sum(sum(1 for g in pixels[(y * W + x0) * 4 + 1:(y * W + x1) * 4:4] if g > 140) for y in range(H))


class Test(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.all: list[Hud] = []

    def tearDown(self) -> None:
        for h in self.all:
            if h.p.poll() is None:
                h.p.kill()
                h.p.wait()
            for pipe in (h.p.stdin, h.p.stdout):
                try:
                    pipe.close()
                except BrokenPipeError:
                    pass
        self.tmp.cleanup()

    def hud(self, program: str = PROGRAM, **env: str) -> Hud:
        self.all.append(Hud(self.tmp.name, program, **env))
        return self.all[-1]

    def test_the_card_as_core_display_reads_it(self) -> None:
        for name, text in (("arena", ARENA), ("canopy", CANOPY)):
            h = self.hud()
            h.until_up(text)
            time.sleep(1.4)
            h.say(text)
            head, pixels = h.frame()
            self.assertEqual((head[0], head[1] % 2, head[2:6]), (0x32504754, 0, (0, 840, W, H)))
            self.assertTrue(h.held())
            self.assertGreater(lit(pixels, 0, 240), 500)
            self.assertGreater(lit(pixels, 1680, W), 500)
            self.assertEqual(lit(pixels, 600, 1320), 0, "nothing in the middle without a warning")
            for i in range(0, len(pixels), 4 * 97):
                b, g, r, a = pixels[i:i + 4]
                self.assertTrue(max(b, g, r) <= a, "premultiplied")
            keep(name, pixels)
            self.assertEqual(h.end(), 0)
            self.assertFalse(os.path.exists(h.card))

    def test_warnings_with_every_style_and_gone_again(self) -> None:
        for name, text in (("arena", ARENA), ("canopy", CANOPY), ("nothing", "")):
            h = self.hud()
            h.until_up(text)
            h.say(text + LOST)
            time.sleep(0.2)
            _, pixels = h.frame()
            rows = [sum(1 for a in pixels[((y * 59 + 30) * W + 500) * 4 + 3:((y * 59 + 30) * W + 1420) * 4:4] if a) for y in range(3)]
            self.assertTrue(all(n > 200 for n in rows), (name, rows))
            keep(f"{name}-warnings", pixels)
            if text:  # letters are never black, also not in the first moment
                self.assertGreater(bright(pixels, 0, 480), 200, name)
                self.assertGreater(bright(pixels, 1440, W), 200, name)
            h.say(text)
            time.sleep(0.5)
            self.assertEqual(lit(h.frame()[1], 500, 1420), 0)
            h.end()

    def test_the_longest_warning_stays_between_the_panels(self) -> None:
        h = self.hud()
        h.until_up(ARENA)
        before = h.frame()[1]
        h.say(ARENA + "w=amber\t" + "W" * 47 + "\n")
        time.sleep(0.3)
        after = h.frame()[1]
        for y in range(0, H, 5):
            for a, b in ((0, 330), (1590, W)):
                self.assertEqual(before[(y * W + a) * 4:(y * W + b) * 4], after[(y * W + a) * 4:(y * W + b) * 4])

    def test_no_more_drawings_than_changes(self) -> None:
        h = self.hud()
        h.until_up(ARENA)
        time.sleep(0.4)
        seq = h.frame()[0][1]
        for _ in range(10):
            h.say(ARENA)
            time.sleep(0.05)
        self.assertEqual(h.frame()[0][1], seq, "the same again")
        for i in range(40):
            h.say(ARENA.replace("-62", str(-60 - i % 9)))
            time.sleep(0.05)
        self.assertLessEqual((h.frame()[0][1] - seq) // 2, 10, "at most four a second")

    def test_a_card_of_somebody_else_is_waited_for(self) -> None:
        h = self.hud()
        with open(h.lock, "w") as f:
            fcntl.flock(f, fcntl.LOCK_EX)
            with open(h.card, "w") as card:
                card.write("a receiver's")
            for _ in range(6):
                h.say(ARENA)
                time.sleep(0.05)
            self.assertNotIn("up=1", h.answers())
            self.assertEqual(read(h.card), b"a receiver's")
        h.until_up(ARENA)
        self.assertEqual(h.frame()[0][0], 0x32504754)

    def test_home_stands_still(self) -> None:
        h = self.hud()
        h.until_up(ARENA)
        self.assertEqual(h.p.wait(4), 0)
        self.assertFalse(os.path.exists(h.card))

    def test_home_stands_still_and_the_receiver_shows_its_own(self) -> None:
        h = self.hud()
        h.until_up(CANOPY)  # REC blinks: it would draw by itself
        with open(f"{h.card}.new", "w") as card:
            card.write("a receiver's")
        os.rename(f"{h.card}.new", h.card)
        self.assertEqual(h.p.wait(4), 0)
        self.assertEqual(read(h.card), b"a receiver's")

    def test_it_hangs_and_home_ends(self) -> None:
        os.makedirs(f"{self.tmp.name}/display")
        start = "import subprocess, sys; p = subprocess.Popen(sys.argv[1:], stdin=subprocess.PIPE); print(p.pid, flush=True); sys.stdin.read()"
        home = subprocess.Popen([sys.executable, "-c", start, PROGRAM, FONTS, self.tmp.name], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        pid = int(home.stdout.readline())
        time.sleep(0.3)
        os.kill(pid, signal.SIGSTOP)
        home.stdin.close()
        home.wait(3)
        home.stdout.close()
        time.sleep(0.2)
        try:
            state = read(f"/proc/{pid}/stat").rsplit(b")", 1)[1].split()[0]
        except (FileNotFoundError, ProcessLookupError):
            return
        if state != b"Z":
            os.kill(pid, signal.SIGKILL)
        self.assertEqual(state, b"Z", "its card would stay on the screen, with old figures")

    def test_killed_the_lock_is_free_at_once(self) -> None:
        h = self.hud()
        h.until_up(ARENA)
        h.p.send_signal(signal.SIGKILL)
        h.p.wait()
        self.assertFalse(h.held(), "core.display takes the card away then")
        self.hud().until_up(ARENA)

    def test_nonsense_does_no_harm(self) -> None:
        h = self.hud()
        for junk in ("=\n", "a\n", "a99=x\n" * 9, "f0=\n", "b17=a\tb\tc\n", "x" * 5000 + "\n", "w=\n" * 9, "g1=9999\t77\n", "rec=-5\n", "theme=99\n", "r09=" + "y" * 300 + "\n", "\xff\xfe=\x01\n"):
            h.say(junk)
            time.sleep(0.03)
        h.until_up(ARENA)
        self.assertEqual(h.end(), 0)

    def settled(self, h: Hud, text: str) -> bytes:
        h.say(text)
        time.sleep(0.6)
        return h.frame()[1]

    def test_arena_stays_in_the_black_bars(self) -> None:
        h = self.hud()
        h.until_up(WIDEST)
        narrow = self.settled(h, WIDEST)
        keep("widest", narrow)
        self.assertEqual(lit(narrow, BAR, W - BAR), 0, "nothing in the picture")
        self.assertEqual(bright(narrow, BAR - 6, BAR) + bright(narrow, W - BAR, W - BAR + 6), 0, "nothing was cut off")
        less = self.settled(h, WIDEST.replace("=100\t0", "=80\t0"))
        self.assertGreater(bright(narrow, 0, BAR), bright(less, 0, BAR) + 50, "100 % is more than 80 %")
        self.assertGreater(lit(self.settled(h, WIDEST.replace("bar=240\n", "")), BAR, 400), 500, "16:9: as the authors have it")
        self.assertGreater(lit(self.settled(h, WIDEST + LOST), 600, 1320), 500, "a warning is in the picture")
        self.assertEqual(lit(self.settled(h, WIDEST), BAR, W - BAR), 0, "and gone again")

    def test_warnings_at_the_top(self) -> None:
        h = self.hud(os.environ["HUD_TOP"])
        band, top = (0, 840, W, H), (410, 106, 1100, 177)
        for text, place in ((ARENA, band), (ARENA + LOST, top), (ARENA, band), (CANOPY + LOST, top), (LOST, top)):
            h.until_up(text)
            pixels = self.settled(h, text)
            self.assertEqual(h.frame()[0][2:6], place)
            self.assertEqual(len(pixels), place[2] * place[3] * 4)
            self.assertGreater(sum(1 for a in pixels[3::4] if a), 500)
        self.assertEqual(h.end(), 0)

    def test_no_fonts(self) -> None:
        p = subprocess.run([PROGRAM, "/nowhere", self.tmp.name], stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=5)
        self.assertEqual(p.returncode, 1)


if __name__ == "__main__":
    unittest.main(argv=sys.argv[:1], verbosity=1)
