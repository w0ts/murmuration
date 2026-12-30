"""over/over.c against a made-up display library and made-up files of the goggles.

    python3 test/over_test.py <tinkerglass's folder>
"""

import fcntl
import os
import pathlib
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time
import unittest

HERE = pathlib.Path(__file__).resolve().parent
TG = pathlib.Path(sys.argv.pop(1)).resolve() if len(sys.argv) > 1 else HERE.parents[2] / "forks/tinkerglass"
ROOT = pathlib.Path(tempfile.mkdtemp(prefix="over-"))
RUN = ROOT / "run/display"
W, H = 1920, 1080


def layers(cameras: str, six: str = "disabled", screen: str = "enabled", alpha: str = "0") -> None:
    """taken: a program has it, and it shows nothing yet"""

    def one(n: int, on: str, alpha: str = "pixel") -> str:
        user, shows = ("enabled", "disabled") if on == "taken" else (on, on)
        return f"\tplane {n} - x:\n\t\tstatus   : user {user}, actually {shows}, src: offline\n\t\tblending : pos: 0-0, order: 1, alpha: {alpha}, alg: 0\n"

    here = one(4, cameras) + one(5, screen, alpha) + one(6, six)
    (ROOT / "new").write_text("VOP 0 - a:\n" + here + "VOP 1 - b:\n" + one(4, "enabled") + one(6, "enabled"))
    (ROOT / "new").replace(ROOT / "plane")


class Popup:
    """What Home's toolkit writes: a card at 100,50 of one colour"""

    def __init__(self, colour: int, whole: bool = False) -> None:
        self.x, self.y, self.w, self.h, self.seq = (0, 0, W, H, 0) if whole else (100, 50, 200, 100, 0)
        self.file = open(RUN / "popup", "w+b")
        self.lock = open(RUN / "popup.lock", "w")
        fcntl.flock(self.lock, fcntl.LOCK_EX)
        self.draw(colour)

    def head(self, seq: int) -> None:
        self.file.seek(0)
        self.file.write(struct.pack("<II8i", 0x32504754, seq, self.x, self.y, self.w, self.h, 0, 0, self.w, self.h))
        self.file.flush()

    def draw(self, colour: int, whole: bool = True) -> None:
        self.head(self.seq + 1)
        self.file.write(struct.pack("<I", colour) * (self.w * self.h))
        self.file.flush()
        if whole:
            self.seq += 2
            self.head(self.seq)

    def close(self) -> None:
        self.lock.close()
        self.file.close()


class InVideo(Popup):
    """Its frames lie in memory without a name (tg_popvideo.h), and the file says so"""

    def __init__(self, colour: int) -> None:
        self.memory = os.memfd_create("video")
        os.truncate(self.memory, 48 + W * H * 4)
        super().__init__(colour, whole=True)
        with open(RUN / "popup", "r+b") as f:
            f.write(struct.pack("<II8i", 0x56504754, 2, 0, 0, W, H, 0, 0, 0, 0))

    def head(self, seq: int) -> None:
        self.file.close()
        self.file = open(os.dup(self.memory), "r+b")
        super().head(seq)

    def close(self) -> None:
        super().close()
        os.close(self.memory)


class Over(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        RUN.mkdir(parents=True)
        cc = ["cc", "-std=gnu11", "-D_GNU_SOURCE", "-Wall", "-Wextra", "-Werror", "-O1"]
        subprocess.run([*cc, "-shared", "-fPIC", "-o", ROOT / "libduml_hal.so", HERE / "over_hal.c"], check=True)
        names = [f'-DPLANES="{ROOT}/plane"', f'-DHEAP="{ROOT}/heap"', f'-DRUN="{ROOT}/run"']
        folders = [f"-I{TG}/device/{f}" for f in ("lib/ui", "sdk")]
        subprocess.run([*cc, *names, *folders, "-o", ROOT / "over", HERE.parent / "over/over.c", "-lm", "-lpthread", "-ldl"], check=True)

    @classmethod
    def tearDownClass(cls) -> None:
        shutil.rmtree(ROOT)

    def setUp(self) -> None:
        layers("enabled", "disabled")
        (ROOT / "heap").write_text(" free size: 200000000\n")
        (RUN / "cameras").write_text("open\n")
        self.popup = Popup(0x80102030)
        self.running: list[subprocess.Popen[str]] = []

    def tearDown(self) -> None:
        for p in self.running:
            p.kill()
            p.communicate()
        self.popup.close()

    def start(self, fake: str = "", video: int = -1) -> subprocess.Popen[str]:
        env = {"FAKE": fake, "DYLD_LIBRARY_PATH": str(ROOT), "LD_LIBRARY_PATH": str(ROOT)}
        given = [] if video < 0 else [video]
        env |= {"TG_POPUP_VIDEO": str(fd) for fd in given}
        p = subprocess.Popen([ROOT / "over"], cwd=ROOT, text=True, stderr=subprocess.PIPE, env=env, pass_fds=given)
        self.running.append(p)
        return p

    def said(self, p: subprocess.Popen[str], what: str) -> str:
        for line in p.stderr:
            if what in line:
                return line.strip()
        self.fail(f"it ended without: {what}")

    def ends(self, p: subprocess.Popen[str], why: str, within: float = 0.3) -> None:
        at = time.monotonic()
        self.assertEqual(self.said(p, "give "), "give 6")
        self.assertIn(why, self.said(p, "given back (0)"))
        self.assertLess(time.monotonic() - at, within)
        self.assertEqual(p.wait(5), 0)
        self.assertFalse(self.locked())

    @staticmethod
    def locked() -> bool:
        with open(RUN / "over.lock") as f:
            try:
                fcntl.flock(f, fcntl.LOCK_SH | fcntl.LOCK_NB)
            except BlockingIOError:
                return True
        return False

    def test_shows_each_frame_in_its_place(self) -> None:
        p = self.start()
        self.assertEqual([p.stderr.readline().strip() for _ in range(3)], ["take 6 6", "order 2", "push 6 00000000 80102030 00000000"])
        self.said(p, "shown after")
        self.assertTrue(self.locked())
        for colour in (0xFF000001, 0xFF000002, 0xFF000003):
            self.popup.draw(colour)
            self.assertEqual(self.said(p, "push"), f"push 6 00000000 {colour:08x} 00000000")
        self.popup.draw(0xFF000004, whole=False)       # half drawn: not shown
        time.sleep(0.2)
        self.popup.draw(0xFF000005)
        self.assertEqual(self.said(p, "push"), "push 6 00000000 ff000005 00000000")
        p.send_signal(signal.SIGTERM)
        self.ends(p, "asked to end")

    @unittest.skipUnless(hasattr(os, "memfd_create"), "Linux only")
    def test_shows_frames_that_lie_in_video_memory(self) -> None:
        self.popup.close()
        self.popup = InVideo(0xFF000001)
        fd = self.popup.memory
        p = self.start()                                # nobody has given it to this one
        self.assertIn("Home shows nothing", p.communicate(timeout=10)[1])
        p = self.start(video=fd)
        self.said(p, "shown after")
        self.popup.draw(0x80000002)
        self.assertEqual(self.said(p, "push 6 8"), "push 6 80000002 80000002 80000002")
        os.pwrite(fd, bytes(4), 0)                      # Home has put them into a file
        self.ends(p, "somewhere else")
        os.ftruncate(fd, 4096)                          # not all of it: never mapped
        self.assertIn("Home shows nothing", self.start(video=fd).communicate(timeout=10)[1])

    def test_leaves_when_the_cameras_go(self) -> None:
        p = self.start()
        self.said(p, "shown after")
        layers("disabled", "disabled")
        self.ends(p, "the cameras are off", 0.15)

    def test_leaves_when_they_are_not_for_us(self) -> None:
        p = self.start()
        self.said(p, "shown after")
        (RUN / "cameras").unlink()
        self.ends(p, "not for us")

    def test_leaves_when_home_closes(self) -> None:
        p = self.start()
        self.said(p, "shown after")
        fcntl.flock(self.popup.lock, fcntl.LOCK_UN)
        self.ends(p, "Home is closed")

    def test_leaves_when_home_has_ended(self) -> None:
        r, w = os.pipe()
        env = {"DYLD_LIBRARY_PATH": str(ROOT), "LD_LIBRARY_PATH": str(ROOT), "PATH": os.environ["PATH"]}
        code = "import subprocess,sys,time; subprocess.Popen([sys.argv[1]], stderr=int(sys.argv[2])); time.sleep(1)"
        parent = subprocess.Popen([sys.executable, "-c", code, ROOT / "over", str(w)], pass_fds=[w], env=env, close_fds=True)
        # macOS clears DYLD_* only for its own programs
        os.close(w)
        self.assertEqual(parent.wait(10), 0)
        with os.fdopen(r) as said:
            text = said.read()
        self.assertIn("shown after", text)
        self.assertIn("Home has ended", text)

    def page(self, colour: int) -> None:
        """All of the screen, as Home draws it"""
        self.popup.close()
        self.popup = Popup(colour, whole=True)

    def test_djis_small_screen_is_not_seen_while_the_view_opens(self) -> None:
        self.page(0xFF000001)
        (RUN / "cameras").unlink()
        layers("disabled")
        p = self.start()
        time.sleep(0.2)
        layers("disabled", screen="disabled")          # DJI's own screen goes
        (RUN / "cameras").write_text("open\n")
        time.sleep(0.1)
        layers("taken", screen="disabled")
        time.sleep(0.1)
        at = time.monotonic()
        layers("taken", screen="taken", alpha="pixel")  # it has its place in the view, and shows nothing yet
        self.assertEqual([p.stderr.readline().strip() for _ in range(3)], ["take 6 6", "order 2", "push 6 ff000001 ff000001 ff000001"])
        self.assertLess(time.monotonic() - at, 0.1)
        self.popup.draw(0xFF000002)                     # a page that moves goes on
        self.assertEqual(self.said(p, "push"), "push 6 ff000002 ff000002 ff000002")
        self.assertFalse(self.locked())
        layers("enabled", alpha="pixel")
        self.said(p, "shown after")
        self.assertTrue(self.locked())
        self.popup.draw(0x80000003)                     # see-through: not before DJI's screen is clear
        time.sleep(0.1)
        at = time.monotonic()
        layers("enabled", alpha="0")
        self.assertEqual(self.said(p, "push"), "push 6 80000003 80000003 80000003")
        self.assertLess(time.monotonic() - at, 0.1)

    def test_nor_while_it_closes(self) -> None:
        self.page(0x80000001)
        p = self.start()
        self.said(p, "shown after")
        p.send_signal(signal.SIGUSR1)
        time.sleep(0.06)
        self.assertTrue(self.locked())                  # the view stays until the page is opaque
        self.popup.draw(0xFF000002)
        self.assertEqual(self.said(p, "push 6 ff"), "push 6 ff000002 ff000002 ff000002")
        time.sleep(0.12)
        self.assertFalse(self.locked())
        (RUN / "cameras").unlink()
        layers("disabled", alpha="pixel")               # the cameras first
        self.popup.draw(0xFF000003)
        self.assertEqual(self.said(p, "push"), "push 6 ff000003 ff000003 ff000003")
        layers("disabled", screen="disabled")
        self.ends(p, "asked to leave", 0.1)

    def test_it_does_not_cover_for_ever(self) -> None:
        self.page(0x80000001)
        for spoil, why, most in ((lambda: None, "the view stays", 1.6), (lambda: fcntl.flock(self.popup.lock, fcntl.LOCK_UN), "Home is closed", 0.2)):
            with self.subTest(why):
                p = self.start()
                self.said(p, "shown after")
                p.send_signal(signal.SIGUSR1)
                spoil()
                self.ends(p, why, most)
        p = self.start()
        p.communicate(timeout=5)                        # Home is closed

    def test_it_waits_for_the_view(self) -> None:
        def no_cameras() -> None:
            layers("disabled")

        def not_for_us() -> None:
            (RUN / "cameras").unlink()

        for spoil in (no_cameras, not_for_us):
            for stop in (signal.SIGTERM, signal.SIGUSR1):
                with self.subTest(spoil.__name__):
                    self.tearDown()
                    self.setUp()
                    spoil()
                    p = self.start()
                    time.sleep(0.4)
                    self.assertIsNone(p.poll())
                    p.send_signal(stop)
                    said = p.communicate(timeout=1)[1]
                    self.assertNotIn("take", said)
                    self.assertEqual(p.returncode, 0)

    def test_takes_nothing_when_it_may_not(self) -> None:
        def in_use() -> None:
            layers("enabled", "enabled")

        def no_memory() -> None:
            (ROOT / "heap").write_text(" free size: 80000000\n")

        def no_popup() -> None:
            fcntl.flock(self.popup.lock, fcntl.LOCK_UN)

        def nonsense() -> None:
            self.popup.w = 1900
            self.popup.head(2)

        for spoil in (in_use, no_memory, nonsense, no_popup):
            with self.subTest(spoil.__name__):
                self.tearDown()
                self.setUp()
                spoil()
                p = self.start()
                self.assertNotIn("take", p.communicate(timeout=10)[1])
                self.assertEqual(p.returncode, 1)

    def test_refused_and_hung(self) -> None:
        p = self.start("refuse")
        self.assertIn("refused", p.communicate(timeout=10)[1])
        p = self.start("push")
        self.assertIn("given back (0): layer 6 does not take the picture", p.communicate(timeout=10)[1])
        p = self.start("hang")
        self.assertEqual(p.wait(10), -signal.SIGALRM)

    def test_says_why_the_buttons_stay_sharp(self) -> None:
        p = self.start()
        self.said(p, "shown after")
        for _ in range(40):
            now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1_000_000
            (RUN / "buttons.new").write_text(f"rect=100,100,400,200,24\nlevel=3\nat={now}\n")
            (RUN / "buttons.new").replace(RUN / "buttons")
            time.sleep(0.1)
        (RUN / "buttons").unlink()
        self.assertIn("1 buttons stay sharp: DJI's video service gives no soft picture", self.said(p, "stay sharp"))

    def test_the_room_is_soft_behind_buttons(self) -> None:
        (ROOT / "behind.c").write_text(BEHIND)
        folder = f"-I{HERE.parent}/over"
        subprocess.run(["cc", "-std=gnu11", "-Wall", "-Wextra", "-Werror", "-O1", "-fsanitize=address,undefined", folder, "-o", ROOT / "behind", ROOT / "behind.c", "-lm"], check=True)
        subprocess.run([ROOT / "behind", ROOT], check=True)


BEHIND = r"""
#include <assert.h>
#include <stdlib.h>
#include "behind.h"
static bh_t b;
static uint32_t px[BH_W * BH_H];
static uint32_t at(int x, int y) { return px[y * BH_W + x]; }
static void file(const char *name, const void *what, size_t n) { FILE *f = fopen(name, "r+b"); if (!f) f = fopen(name, "wb"); assert(f && fwrite(what, 1, n, f) == n && !fclose(f)); }
int main(int argc, char **argv) {
    assert(argc == 2 && !chdir(argv[1]));
    bh_rect r[BH_RECTS];
    assert(bh_parse("rect=90,196,416,284,24\nrect=1026,38,76,76,99\nlevel=2\nat=1000\n", 2000, r) == 2 && r[0].w == 416 && r[1].r == 38);
    assert(!bh_parse("rect=90,196,416,284,24\nlevel=2\n", 2000, r));                                  /* not whole */
    assert(!bh_parse("rect=90,196,416,284,24\nlevel=2\nat=1000\n", 1000 + BH_WORD_MS + 1, r));       /* old */
    assert(!bh_parse("rect=90,196,416,284,24\nlevel=0\nat=1000\n", 1000, r));
    assert(!bh_parse("rect=1900,196,416,284,24\nrect=1,1,-4,4,0\nlevel=1\nat=1000\n", 1000, r));    /* off the screen */
    static bh_small s = { .magic = BH_MAGIC, .seq = 2, .at = 1000 };
    memset(s.luma, 16, sizeof s.luma);
    for (int y = 0; y < BH_SH; y++) memset(s.luma[y] + BH_SW / 2, 235, BH_SW / 2);
    memset(s.uv, 128, sizeof s.uv);
    assert(!bh_look(&b, "buttons", "small", 1000));
    const char say[] = "rect=100,100,1700,200,40\nlevel=2\nat=1000\n";
    file("buttons", say, sizeof say - 1);
    assert(!bh_look(&b, "buttons", "small", 1000) && !b.n && b.wanted == 1 && b.why);                  /* no picture yet */
    file("small", &s, sizeof s);
    assert(bh_look(&b, "buttons", "small", 1000) && b.n == 1 && !b.why && !bh_look(&b, "buttons", "small", 1010));
    for (int i = 0; i < BH_W * BH_H; i++) px[i] = 0x80102030;
    px[200 * BH_W + 400] = 0xff445566;
    for (int y = 0; y < BH_H; y++) bh_lay(&b, px + (size_t)y * BH_W, y);
    assert(at(99, 200) == 0x80102030 && at(1800, 200) == 0x80102030 && at(400, 99) == 0x80102030 && at(100, 100) == 0x80102030);
    assert(at(400, 200) == 0xff445566);
    assert(at(300, 200) >> 24 >= 0xfe && (at(300, 200) & 0xffffff) == 0x102030);                       /* over black */
    assert((at(1700, 200) >> 16 & 255) >= 0x8d && (at(1700, 200) >> 16 & 255) <= 0x90);                /* over white */
    assert((at(960, 200) >> 16 & 255) > 0x30 && (at(960, 200) >> 16 & 255) < 0x70);                    /* between them */
    for (int x = 101; x < 1799; x++) for (int c = 0; c < 24; c += 8) if (x != 400 && x != 401) assert(abs((int)(at(x, 200) >> c & 255) - (int)(at(x - 1, 200) >> c & 255)) < 8);
    /* a little soft: half of it is the room itself, whose light the display adds */
    const char less[] = "rect=100,100,1700,200,40\nlevel=2\nmix=50\nat=1000\n";
    file("buttons", less, sizeof less - 1);
    assert(bh_look(&b, "buttons", "small", 1015) && b.much == 128 && !bh_look(&b, "buttons", "small", 1016));
    px[200 * BH_W + 300] = px[200 * BH_W + 1700] = 0x80102030;
    bh_lay(&b, px + 200 * BH_W, 200);
    assert(at(300, 200) >> 24 >= 0xbd && at(300, 200) >> 24 <= 0xc0 && (at(1700, 200) >> 16 & 255) >= 0x4c && (at(1700, 200) >> 16 & 255) <= 0x51);
    assert(bh_share("level=1\nmix=0\n") == 256 && bh_share("level=1\nmix=x\n") == 256 && bh_share("level=1\n") == 256 && bh_share("level=1\nmix=1\n") == 2);
    assert(!remove("buttons"));
    file("buttons", say, sizeof say - 1);
    assert(bh_look(&b, "buttons", "small", 1018) && b.much == 256);
    s.seq = 3;                                                                                         /* being written: the last one stays */
    file("small", &s, sizeof s);
    assert(!bh_look(&b, "buttons", "small", 1020) && b.n == 1);
    s.seq = 4;
    s.x = 300;
    file("small", &s, sizeof s);
    assert(bh_look(&b, "buttons", "small", 1030) && b.x == 300);
    assert(bh_look(&b, "buttons", "small", 1000 + BH_PICTURE_MS + 1) && !b.n && b.why);                         /* the room is not given any more */
    return 0;
}
"""


if __name__ == "__main__":
    unittest.main()
