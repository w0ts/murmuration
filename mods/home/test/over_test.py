"""over/over.c against a made-up display library and made-up files of the goggles.

    python3 test/over_test.py <tinkerglass's folder>
"""

import ctypes
import fcntl
import mmap
import os
import pathlib
import random
import re
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from collections.abc import Callable, Sequence

HERE = pathlib.Path(__file__).resolve().parent
TG = pathlib.Path(sys.argv.pop(1)).resolve() if len(sys.argv) > 1 else HERE.parents[2] / "forks/tinkerglass"
ROOT = pathlib.Path(tempfile.mkdtemp(prefix="over-"))
RUN = ROOT / "run/display"
W, H = 1920, 1080
MAGIC = 0x36534D52                                  # run/display/room_small, behind.h
LEAST = 1 << 20                                     # so long the file is here: behind.h takes no shorter one than its own bh_small
OF = 40 + 960 * 540 * 3 // 2                        # in it: `of`, `ours`, `ours_at`, `before`, `wants`, `step`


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


class Room:
    """What Home and the video service do while the room is behind one button at 100,40, or those of `places`. A page is of one colour in its corner, and lets
    all through elsewhere; the one who waits for it is woken up as the toolkit does it"""

    def __init__(self, popup: Popup, places: Sequence[tuple[int, ...]] = ((100, 40, 400, 60, 0),)) -> None:
        self.popup = popup
        self.places = places
        self.small = open(RUN / "room_small", "w+b")
        self.small.truncate(LEAST)
        self.seq = 0
        self.map = mmap.mmap(popup.file.fileno(), 4096)
        self.wake = ctypes.CDLL(str(ROOT / "libwake.so")).wake
        self.first = ctypes.addressof(ctypes.c_char.from_buffer(self.map))
        self.pushed: list[tuple[float, str, str]] = []      # when, the corner, the button

    def listen(self, p: subprocess.Popen[str]) -> threading.Thread:
        def all_() -> None:
            for line in p.stderr:
                if line.startswith("push "):
                    self.pushed.append((time.monotonic(), *line.split()[2:4]))

        t = threading.Thread(target=all_)
        t.start()
        return t

    def says(self) -> None:
        now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1_000_000
        (RUN / "buttons.new").write_text("".join("rect={},{},{},{},{}\n".format(*b) for b in self.places) + f"px=10\nat={now}\n")
        (RUN / "buttons.new").replace(RUN / "buttons")

    def picture(self, luma: int, shows: bool = True) -> None:
        """It is there with `show`"""
        self.says()
        self.seq += 2
        self.small.seek(0)
        self.small.write(struct.pack("<II", MAGIC, self.seq - 1))
        self.small.seek(40)
        self.small.write(bytes([luma]) * (960 * 540) + bytes([128]) * (960 * 270))
        self.small.flush()
        if shows:
            self.show()

    def show(self) -> None:
        now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1_000_000
        self.small.seek(0)
        self.small.write(struct.pack("<IIqiiii", MAGIC, self.seq, now, 0, 0, 4, 480))
        self.small.flush()

    def page(self, colour: int, wakes: bool = True) -> None:
        p = self.popup
        for seq in (p.seq + 1, p.seq + 2):
            p.file.seek(0)
            p.file.write(struct.pack("<II8i", 0x32504754, seq, 0, 0, W, H, 0, 0, 4, 1))
            if seq & 1:
                p.file.write(struct.pack("<I", colour) * 4)
            p.file.flush()
        p.seq += 2
        if wakes:
            self.wake(ctypes.c_void_p(self.first))

    def close(self) -> None:
        self.small.close()
        for name in ("room_small", "buttons"):
            (RUN / name).unlink()


class Over(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        RUN.mkdir(parents=True)
        cc = ["cc", "-std=gnu11", "-D_GNU_SOURCE", "-Wall", "-Wextra", "-Werror", "-O1"]
        subprocess.run([*cc, "-shared", "-fPIC", "-o", ROOT / "libduml_hal.so", HERE / "over_hal.c"], check=True)
        names = [f'-DPLANES="{ROOT}/plane"', f'-DHEAP="{ROOT}/heap"', f'-DRUN="{ROOT}/run"']
        folders = [f"-I{TG}/device/{f}" for f in ("lib/ui", "sdk")]
        subprocess.run([*cc, *names, *folders, "-o", ROOT / "over", HERE.parent / "over/over.c", "-lm", "-lpthread", "-ldl"], check=True)
        (ROOT / "wake.c").write_text('#include "tg_popup.h"\nvoid wake(const void *file);\nvoid wake(const void *file) { tg_popup_wake(file); }\n')
        subprocess.run([*cc, "-shared", "-fPIC", *folders, "-o", ROOT / "libwake.so", ROOT / "wake.c"], check=True)
        (ROOT / "behind.c").write_text(BEHIND)
        checked = ["-O2", "-g", "-fsanitize=address,undefined", "-fno-sanitize-recover=all", f"-I{HERE.parent}/over"]
        subprocess.run(["cc", "-std=gnu11", "-Wall", "-Wextra", "-Werror", *checked, "-o", ROOT / "behind", ROOT / "behind.c", "-lm"], check=True)
        # they take long, and need nothing of the others: beside them
        cls.behind: dict[str, subprocess.Popen[bytes]] = {}
        for part in ("rest", "dark", "steady"):
            (ROOT / part).mkdir()
            with open(ROOT / part / "said", "wb") as said:
                cls.behind[part] = subprocess.Popen([ROOT / "behind", ROOT / part, part], stdout=said, stderr=said)

    @classmethod
    def tearDownClass(cls) -> None:
        for p in cls.behind.values():
            p.kill()
            p.wait()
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

    def start(self, fake: str = "", video: int = -1, dump: str = "") -> subprocess.Popen[str]:
        env = {"FAKE": fake, "DYLD_LIBRARY_PATH": str(ROOT), "LD_LIBRARY_PATH": str(ROOT)}
        given = [] if video < 0 else [video]
        env |= {"TG_POPUP_VIDEO": str(fd) for fd in given}
        env |= {"DUMP": str(ROOT / dump)} if dump else {}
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

    def test_lets_a_page_go_that_home_takes_away(self) -> None:
        p = self.start()
        self.said(p, "shown after")
        maps = pathlib.Path(f"/proc/{p.pid}/maps")
        has = f"{RUN}/popup"
        self.assertTrue(not maps.exists() or has in maps.read_text())
        (RUN / "popup").unlink()
        self.popup.draw(0xFF000007)
        time.sleep(0.1)
        self.assertIsNone(p.poll())
        self.assertFalse(maps.exists() and has in maps.read_text())        # its memory is free with the last one who has it
        fcntl.flock(self.popup.lock, fcntl.LOCK_UN)
        self.assertNotIn("push", self.said(p, "give "))
        self.assertIn("Home is closed", self.said(p, "given back (0)"))
        self.assertEqual(p.wait(5), 0)

    def another_page(self) -> None:
        """Home goes on, and its page is another file (ui.c, popup_to_file)"""
        (RUN / "other").write_bytes((RUN / "popup").read_bytes())
        (RUN / "other").replace(RUN / "popup")

    def test_leaves_when_homes_page_is_another_one(self) -> None:
        p = self.start()
        self.said(p, "shown after")
        self.another_page()
        self.assertEqual(p.wait(1), 0)
        self.ends(p, "Home's page is another one")
        p = self.start()                                # Home starts it anew: with that page
        self.said(p, "shown after")

    def test_nor_does_it_wait_for_the_view_with_an_old_page(self) -> None:
        layers("disabled", screen="disabled")
        p = self.start()
        time.sleep(0.3)
        self.assertIsNone(p.poll())
        self.another_page()
        self.assertIn("not begun: Home's page is another one", p.communicate(timeout=2)[1])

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

    def test_nor_while_a_receiver_closes_it(self) -> None:
        """Raven took 0.9 s for it (2026-12-31), and may take longer than Home itself: the page stays, and goes with DJI's screen"""
        self.page(0xFF000001)
        p = self.start()
        self.said(p, "shown after")
        p.send_signal(signal.SIGUSR2)
        time.sleep(0.4)                                 # the page was opaque already: 0.3 s
        self.assertFalse(self.locked())
        time.sleep(3.2)                                 # longer than for Home: core.display may close it a second time, 2 s after the first
        self.assertIsNone(p.poll())
        self.popup.draw(0xFF000002)                     # the page of the start goes on
        self.assertEqual(self.said(p, "push 6 ff000002"), "push 6 ff000002 ff000002 ff000002")
        (RUN / "cameras").unlink()
        layers("disabled", alpha="pixel")
        time.sleep(0.1)
        self.assertIsNone(p.poll())
        layers("disabled", screen="disabled")
        said = self.said(p, "covered DJI's small picture")
        self.assertTrue(said.endswith(" ms, for a receiver"), said)
        self.assertGreater(int(said.split()[-5]), 1500)
        self.ends(p, "asked to leave", 0.1)

    def test_it_does_not_cover_for_ever(self) -> None:
        self.page(0x80000001)
        stays, closed = (lambda: None), (lambda: fcntl.flock(self.popup.lock, fcntl.LOCK_UN))
        for spoil, why, most, how in (
            (stays, "the view stays", 1.6, signal.SIGUSR1),
            (stays, "the view stays", 4.9, signal.SIGUSR2),
            (closed, "Home is closed", 0.2, signal.SIGUSR1),
        ):
            with self.subTest(why, how=how):
                p = self.start()
                self.said(p, "shown after")
                p.send_signal(how)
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
            for stop in (signal.SIGTERM, signal.SIGUSR1, signal.SIGUSR2):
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
            (RUN / "buttons.new").write_text(f"rect=100,100,400,200,24\npx=60\nat={now}\n")
            (RUN / "buttons.new").replace(RUN / "buttons")
            time.sleep(0.1)
        (RUN / "buttons").unlink()
        self.assertIn("1 buttons stay sharp: DJI's video service gives no soft picture", self.said(p, "stay sharp"))

    def test_only_the_buttons_are_drawn_again(self) -> None:
        """A new small picture under the same page: what the display gets is what a whole drawing would give, for much less work"""
        self.page(0x80102030)
        small = open(RUN / "room_small", "w+b")
        small.truncate(LEAST)
        def room(seq: int, luma: int) -> None:
            now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1_000_000
            small.seek(0)
            small.write(struct.pack("<IIqiiiiq", MAGIC, seq, now, 0, 0, 4, 480, 0) + bytes([luma]) * (960 * 540) + bytes([128]) * (960 * 270))
            small.flush()
            (RUN / "buttons.new").write_text(f"rect=100,40,400,60,0\npx=20\nat={now}\n")
            (RUN / "buttons.new").replace(RUN / "buttons")
        p = self.start()
        self.said(p, "shown after")
        for n in range(1, 11):
            room(2 * n, 16 + 20 * n)
            time.sleep(0.1)
        self.popup.draw(0x80405060)                     # another page: all of it
        room(22, 16)
        time.sleep(0.3)
        p.send_signal(signal.SIGTERM)
        said = p.communicate(timeout=5)[1]
        small.close()
        for name in ("room_small", "buttons"):
            (RUN / name).unlink()
        self.assertIn("soft behind 1 buttons", said)
        pushed = [line.split()[2:] for line in said.splitlines() if line.startswith("push")]
        self.assertGreaterEqual(len(pushed), 8)
        self.assertNotIn("brought out:", said.replace("processor", ""))
        self.assertGreaterEqual(said.count("a part"), 6)
        for outside in pushed:                          # nothing of an earlier page, and no hole
            self.assertIn(outside[0], ("80102030", "80405060"))
        self.assertEqual(pushed[-1][0], "80405060")
        whole, parts = (int(n) for n in said.split("pages drawn: ")[1].split(" of them only a part")[0].split(", "))
        self.assertGreaterEqual(parts, 6)
        self.assertLessEqual(whole - parts, 6)

    def test_what_is_remembered_of_a_page_is_right(self) -> None:
        """over_pages_test.c: hundreds of pages, each against one of which nothing is remembered; and four pixels in one go as one by one"""
        cc = ["cc", "-std=gnu11", "-D_GNU_SOURCE", "-Wall", "-Wextra", "-Werror", "-O2", "-g", "-fsanitize=address,undefined"]
        folders = [f"-I{TG}/device/{f}" for f in ("lib/ui", "sdk")]
        said = []
        for name, plain in (("pages", []), ("pages-plain", ["-DBH_PLAIN"])):
            files = ["-o", ROOT / name, HERE / "over_pages_test.c", "-lm", "-lpthread", "-ldl"]
            subprocess.run([*cc, "-fno-sanitize-recover=all", *plain, *folders, *files], check=True)
            p = subprocess.run([ROOT / name, RUN / "popup", "480"], capture_output=True, text=True, timeout=300)
            self.assertEqual((p.returncode, p.stderr), (0, ""), p.stdout)
            said.append(p.stdout)
        self.assertEqual(said[0], said[1])

    def test_a_part_that_changed_is_as_if_all_was_drawn(self) -> None:
        """Pages of which a part is new, buttons that come, go and move, another room behind them: what the display has in the end is what
        it gets from a program that begins with the last page"""
        dice = random.Random(5)
        self.page(0)
        px = bytearray(b"\0" * (W * H * 4))
        small = open(RUN / "room_small", "w+b")
        small.truncate(LEAST)
        at = {"seq": 0}

        def room(seed: int) -> None:
            of = random.Random(seed)
            rows = b"".join(bytes(of.choice((20, 90, 160, 230)) for _ in range(12)) * 40 + bytes(480) for _ in range(27))
            luma = b"".join(rows[960 * n : 960 * (n + 1)] * 10 for n in range(27)) + bytes(960 * 270)
            at["seq"] += 2
            now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1_000_000
            for seq in (at["seq"] - 1, at["seq"]):
                small.seek(0)
                small.write(struct.pack("<IIqiiii", MAGIC, seq, now, 0, 0, 4, 480))
                if seq & 1:
                    small.seek(40)
                    small.write(luma + bytes([110]) * (960 * 270))
                small.flush()

        def buttons(all_: list[tuple[int, ...]]) -> None:
            now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1_000_000
            (RUN / "buttons.new").write_text("".join("rect={},{},{},{},{}\n".format(*b) for b in all_) + f"px=10\nat={now}\n")
            (RUN / "buttons.new").replace(RUN / "buttons")

        def paint(x: int, y: int, w: int, h: int, colour: int) -> None:
            self.popup.head(self.popup.seq + 1)
            for row in range(y, y + h):
                part = slice((row * W + x) * 4, (row * W + x + w) * 4)
                px[part] = struct.pack("<I", colour) * w
                self.popup.file.seek(40 + part.start)
                self.popup.file.write(px[part])
            self.popup.seq += 2
            self.popup.file.seek(0)
            self.popup.file.write(struct.pack("<II8i", 0x32504754, self.popup.seq, 0, 0, W, H, x, y, x + w, y + h))
            self.popup.file.flush()

        places = [(90 + 460 * (n % 4), 40 + 260 * (n // 4), 416, 220, 24) for n in range(12)]
        now_there = places[:6]
        seed = 1
        room(seed)
        buttons(now_there)
        for turn in range(3):
            room(seed)
            buttons(now_there)
            p = self.start(dump="parts")
            self.said(p, "soft behind")
            for _ in range(25):
                what = dice.random()
                if what < 0.65:
                    x, y = dice.randrange(1700), dice.randrange(950)
                    paint(x, y, dice.randint(1, 200), dice.randint(1, 120), dice.choice((0x80102030, 0xFF405060, 0x00000000, 0x33111111)))
                elif what < 0.85:
                    now_there = dice.sample(places, dice.randint(1, 8))
                else:
                    seed += 1
                room(seed)
                buttons(now_there)
                time.sleep(dice.choice((0, 0.004, 0.03, 0.06)))
            for _ in range(14):                         # as it rests it is drawn once a second
                room(seed)
                buttons(now_there)
                time.sleep(0.1)
            p.send_signal(signal.SIGTERM)
            said = "".join(p.stderr)
            self.assertEqual(p.wait(5), 0)
            pages, parts = (int(n) for n in said.split("pages drawn: ")[1].split(" of them only a part")[0].split(", "))
            # how many there are depends on the computer, 9 of 19 to 21 of 25; over_pages_test.c counts them without a clock
            self.assertGreater(parts, pages / 3, said.splitlines()[-2:])
            self.assertRegex(said, r"processor: at the end 10 px behind \d+ buttons, \d+ of 100 of the screen, front camera; \d+ blurred")
            whole = self.start(dump="whole")
            self.said(whole, "soft behind")
            for _ in range(8):
                room(seed)
                buttons(now_there)
                time.sleep(0.05)
            is_, should = (ROOT / "parts").read_bytes(), (ROOT / "whole").read_bytes()
            wrong = [n // 4 for n in range(0, len(is_), 4) if is_[n : n + 4] != should[n : n + 4]] if is_ != should else []
            told = [(n % W, n // W, is_[4 * n : 4 * n + 4].hex(), should[4 * n : 4 * n + 4].hex()) for n in wrong[:: len(wrong) // 9 + 1]]
            self.assertEqual(told, [], f"turn {turn}, {len(wrong)} pixels, {now_there}")
            whole.kill()
            self.assertEqual(whole.wait(5), -signal.SIGKILL)
            (ROOT / "whole").unlink()
        small.close()
        for name in ("room_small", "buttons"):
            (RUN / name).unlink()

    def in_a_room(self) -> tuple[Room, subprocess.Popen[str], threading.Thread]:
        self.page(0)
        room = Room(self.popup)
        room.picture(60)
        p = self.start()
        self.said(p, "soft behind")
        return room, p, room.listen(p)

    @staticmethod
    def left(room: Room, p: subprocess.Popen[str], t: threading.Thread) -> None:
        p.send_signal(signal.SIGTERM)
        t.join(5)
        p.wait(5)
        room.close()

    @unittest.skipUnless(sys.platform == "linux", "nobody is woken up elsewhere")
    def test_a_page_wakes_it_up(self) -> None:
        """It would look by itself every 20 ms: half of the pages would wait for more than 10"""
        room, p, t = self.in_a_room()
        dice = random.Random(3)
        at = {}
        for n in range(41):
            colour = 0x80000001 + n
            time.sleep(0.03 + dice.random() * 0.02)
            room.says()
            time.sleep(dice.random() * 0.02)
            at[f"{colour:08x}"] = time.monotonic()
            room.page(colour)
        time.sleep(0.1)
        self.left(room, p, t)
        took = sorted(when - at[page] for when, page, _ in {q[1]: q for q in reversed(room.pushed)}.values() if page in at)
        self.assertGreater(len(took), 35)
        self.assertLess(took[len(took) // 2], 0.006, [round(1000 * n, 1) for n in took])

    @unittest.skipUnless(sys.platform == "linux", "nobody is woken up elsewhere")
    def test_a_press_finds_only_its_own_change(self) -> None:
        """The room rests, and a new ground is behind eight buttons. The picture that is not shown has it, too, before the next press: for that
        one button is laid"""
        places = [(90 + 460 * (n % 4), 40 + 260 * (n // 4), 416, 220, 24) for n in range(8)]
        self.page(0)
        (ROOT / "run/home").mkdir()
        room = Room(self.popup, places)
        room.picture(60)
        p = self.start()
        self.said(p, "soft behind")
        lines: list[str] = []
        t = threading.Thread(target=lambda: lines.extend(p.stderr))
        t.start()
        for n in range(12):
            room.picture(60 + 90 * (n % 2))             # it goes once, and rests
            for _ in range(24):                         # and its pictures go on coming
                time.sleep(0.03)
                room.picture(60 + 90 * (n % 2))
            now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1000
            (ROOT / "run/home/times").write_text(f"page={self.popup.seq + 2}\npressed={now}\nread={now}\ndraws={now}\ndrawn={now}\n")
            self.change(places[n % 8][0] + 30, places[n % 8][1] + 30, 0x80000001 + n)
            room.wake(ctypes.c_void_p(room.first))
            time.sleep(0.05)
        p.send_signal(signal.SIGTERM)
        t.join(5)
        p.wait(5)
        room.close()
        shutil.rmtree(ROOT / "run/home")
        laid = [int(found[1]) for line in lines if (found := re.search(r"press: .*; (\d+) buttons laid", line))]
        self.assertGreaterEqual(len(laid), 9, lines)
        self.assertGreaterEqual(laid.count(1), len(laid) - 2, laid)
        ahead = int(next(line for line in lines if " ahead" in line).split("; ")[1].split()[0])
        self.assertLess(ahead, 400, "a picture of a room that rests is no reason to lay the buttons again")

    def change(self, x: int, y: int, colour: int) -> None:
        """Eight pixels of the page"""
        p = self.popup
        for seq in (p.seq + 1, p.seq + 2):
            p.file.seek(0)
            p.file.write(struct.pack("<II8i", 0x32504754, seq, 0, 0, W, H, x, y, x + 8, y + 1))
            if seq & 1:
                p.file.seek(40 + (y * W + x) * 4)
                p.file.write(struct.pack("<I", colour) * 8)
            p.file.flush()
        p.seq += 2

    @unittest.skipUnless(sys.platform == "linux", "nobody is woken up elsewhere")
    def test_a_new_page_does_not_wait_for_the_blur(self) -> None:
        """It comes with another picture of the room: it lies on the ground of before at first, and then on the new one"""
        room, p, t = self.in_a_room()
        turns = []
        for n in range(20):
            for _ in range(3):
                room.picture(180 if n % 2 else 60)
                time.sleep(0.025)
            before = room.pushed[-1][2] if room.pushed else ""
            colour = 0x80000001 + n
            room.picture(60 if n % 2 else 180, shows=False)
            room.show()
            room.page(colour)
            time.sleep(0.08)
            grounds = [ground for _, page, ground in room.pushed if page == f"{colour:08x}"]
            turns.append((grounds[:1] == [before], bool(grounds) and grounds[-1] != before))
        self.left(room, p, t)
        self.assertGreaterEqual(sum(old for old, _ in turns[1:]), 13, turns)
        self.assertGreaterEqual(sum(new for _, new in turns[1:]), 17, turns)

    @unittest.skipUnless(sys.platform == "linux", "nobody is woken up elsewhere")
    def test_it_says_which_picture_of_the_room_is_on_the_panel(self) -> None:
        """For the video service, which holds it against the one that it shows (soft.c, "_age")"""
        room, p, t = self.in_a_room()
        told = []
        for n in range(1, 21):
            room.small.seek(OF)
            room.small.write(struct.pack("<q", 1000 + n))
            room.picture(180 if n % 2 else 60)
            time.sleep(0.06)
            room.small.seek(OF + 8)
            told.append(struct.unpack("<qqq", room.small.read(24)))
        now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1000
        self.left(room, p, t)
        # the made-up display gives a picture back when it has the next one: the one there is the newest, or the one before it
        late = [1000 + n - ours for n, (ours, _, _) in enumerate(told, 1)]
        self.assertLessEqual(max(late[2:]), 1, told)
        self.assertGreaterEqual(min(late), 0, told)
        for (ours, at, _), (after, later, before) in zip(told[2:], told[3:]):
            if after == ours + 1:
                self.assertEqual(before, ours)
                self.assertLess(at, later)
        self.assertLess(now - told[-1][1], 1_000_000)

    @unittest.skipUnless(sys.platform == "linux", "nobody is woken up elsewhere")
    def test_the_ground_is_laid_only_once(self) -> None:
        """The video service lays it into the cameras' picture while it says so. It is asked for that, unless run/display/room_beside is there"""
        room, p, t = self.in_a_room()

        def turn(steps: bool) -> tuple[str, int]:
            for n in range(12):
                now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1_000_000
                if steps:
                    room.small.seek(OF + 40)
                    room.small.write(struct.pack("<q", now))
                    room.small.flush()
                    room.says()
                else:
                    room.picture(180 if n % 2 else 60)
                time.sleep(0.03)
            room.small.seek(OF + 32)
            return room.pushed[-1][2], struct.unpack("<q", room.small.read(8))[0] - now

        laid, wants = turn(False)
        clear, _ = turn(True)
        many = len(room.pushed)
        turn(True)
        rests = len(room.pushed) - many
        again, _ = turn(False)
        (RUN / "room_beside").touch()
        kept, not_wanted = turn(True)
        (RUN / "room_beside").unlink()
        self.left(room, p, t)
        self.assertEqual((laid[:2], clear, again[:2]), ("ff", "00000000", "ff"))
        self.assertEqual(rests, 0, "the page is not drawn for a picture of the cameras")
        self.assertGreater(wants, 500)
        self.assertLess(not_wanted, 0)
        self.assertNotEqual(kept, "00000000")

    @unittest.skipUnless(sys.platform == "linux", "nobody is woken up elsewhere")
    def test_the_room_goes_on_while_pages_come_fast(self) -> None:
        room, p, t = self.in_a_room()
        began = time.monotonic()
        n = 0
        while time.monotonic() - began < 2:
            if n % 10 == 0:
                room.picture(40 + n // 10 % 20 * 10)
            room.page(0x80000001 + n)
            n += 1
            time.sleep(0.008)
        self.left(room, p, t)
        seen = [(when, ground) for when, _, ground in room.pushed if when > began]
        others = [b[0] for a, b in zip(seen, seen[1:]) if a[1] != b[1]]
        gaps = [b - a for a, b in zip([began, *others], [*others, began + 2])]
        self.assertLess(max(gaps), 0.4, f"{len(others)} other grounds, {n} pages")

    @unittest.skipUnless(sys.platform == "linux", "the size of a pipe can be set only there")
    def test_a_log_that_nobody_reads_does_not_stop_it(self) -> None:
        self.page(0x80102030)
        home = ROOT / "run/home"
        home.mkdir()
        self.addCleanup(shutil.rmtree, home)
        p = self.start()
        fcntl.fcntl(p.stderr, fcntl.F_SETPIPE_SZ, 4096)
        self.said(p, "shown after")

        def press(colour: int) -> None:
            now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1000
            (home / "times").write_text(f"page={self.popup.seq + 2}\npressed={now}\nread={now}\ndraws={now}\ndrawn={now}\n")
            self.popup.draw(colour)
            time.sleep(0.03)

        for n in range(60):                             # a press is told with more than 200 letters
            press(0x80000001 + n)
        time.sleep(0.1)
        waits = p.stderr.fileno()
        os.set_blocking(waits, False)
        self.assertGreater(len(os.read(waits, 65536)), 3000)
        os.set_blocking(waits, True)
        press(0xFF0000AA)
        self.assertEqual(self.said(p, "ff0000aa"), "push 6 ff0000aa ff0000aa ff0000aa")
        press(0xFF0000AB)
        self.assertRegex(self.said(p, "lines lost"), r"^over: \d+ lines lost$")
        p.send_signal(signal.SIGTERM)
        self.ends(p, "asked to end")

    def test_a_press_is_told_with_its_split(self) -> None:
        """Home's note of a press belongs to one page. Without a note, or with another page's, nothing is said"""
        self.page(0x80102030)
        home = ROOT / "run/home"
        home.mkdir()
        p = self.start()
        self.said(p, "shown after")
        time.sleep(0.1)

        def note(page: int, ago: int) -> None:
            now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1000
            at = [now - n * 1000 for n in (ago, ago - 5, ago - 7, 0)]
            (home / "times").write_text("page={}\npressed={}\nread={}\ndraws={}\ndrawn={}\n".format(page, *at))

        note(self.popup.seq + 2, 20)
        self.popup.draw(0x80405060)
        time.sleep(0.15)
        note(self.popup.seq + 40, 20)
        self.popup.draw(0x80405061)
        time.sleep(0.15)
        (home / "times").write_text("nonsense")
        self.popup.draw(0x80405062)
        time.sleep(0.15)
        (home / "times").unlink()
        home.rmdir()
        p.send_signal(signal.SIGTERM)
        lines = [line for line in p.communicate(timeout=5)[1].splitlines() if "press: " in line]
        self.assertEqual(len(lines), 1, lines)
        self.assertIn("5.0 ms until Home had it, 2.0 until it drew, 13.0 drawn, ", lines[0])
        self.assertIn(" (1 times), ", lines[0])
        self.assertIn("0 px behind 0 buttons, front camera", lines[0])
        parts = [float(n) for n in re.findall(r"(-?[0-9.]+) (?:ms until|until|drawn|blurred|mixed|else)", lines[0])]
        whole = float(re.search(r"seen: ([0-9.]+) in all", lines[0])[1])
        self.assertTrue(all(n >= 0 for n in parts), lines[0])
        self.assertAlmostEqual(sum(parts), whole, delta=0.6)

    def test_a_page_that_was_not_shown_is_brought_out_whole(self) -> None:
        """Drawn while the display may not have it yet, and then only its buttons again"""
        layers("enabled", alpha="pixel")                # DJI's screen would be seen through it
        self.page(0x80102030)
        small = open(RUN / "room_small", "w+b")
        small.truncate(LEAST)
        p = self.start()
        for n in range(1, 16):
            now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1_000_000
            small.seek(0)
            small.write(struct.pack("<IIqiiiiq", MAGIC, 2 * n, now, 0, 0, 4, 480, 0) + bytes([16 + 10 * n]) * (960 * 540) + bytes([128]) * (960 * 270))
            small.flush()
            (RUN / "buttons.new").write_text(f"rect=100,40,400,60,0\npx=20\nat={now}\n")
            (RUN / "buttons.new").replace(RUN / "buttons")
            time.sleep(0.08)
        p.send_signal(signal.SIGTERM)
        said = p.communicate(timeout=5)[1]
        small.close()
        for name in ("room_small", "buttons"):
            (RUN / name).unlink()
        self.assertNotIn("not all of it", said)
        self.assertIn("a part", said)
        self.assertIn("given back (0)", said)

    def pushes(self, seconds: float, each: float, luma: Callable[[int], int]) -> int:
        """How many pictures are shown while a small one comes every `each` seconds"""
        self.page(0x80102030)
        small = open(RUN / "room_small", "w+b")
        small.truncate(LEAST)

        def room(n: int) -> None:
            now = time.clock_gettime_ns(time.CLOCK_MONOTONIC) // 1_000_000
            for seq in (2 * n + 1, 2 * n + 2):          # odd while it is written
                small.seek(0)
                small.write(struct.pack("<IIqiiii", MAGIC, seq, now, 0, 0, 4, 480))
                if seq & 1:
                    small.seek(40)
                    small.write(bytes([luma(n)]) * (960 * 540) + bytes([128]) * (960 * 270))
                small.flush()
            (RUN / "buttons.new").write_text(f"rect=100,40,400,60,0\npx=15\nat={now}\n")
            (RUN / "buttons.new").replace(RUN / "buttons")

        room(0)
        p = self.start()
        self.said(p, "soft behind")
        end = time.monotonic() + seconds
        n = 0
        while time.monotonic() < end:
            n += 1
            room(n)
            time.sleep(each)
        p.send_signal(signal.SIGTERM)
        said = p.communicate(timeout=5)[1]
        small.close()
        for name in ("room_small", "buttons"):
            (RUN / name).unlink()
        self.assertIn("processor: ", said)
        return said.count("push 6")

    def test_nothing_is_drawn_while_nothing_moves(self) -> None:
        self.assertLessEqual(self.pushes(2.5, 0.08, lambda n: 100 + n % 2), 4)      # once a second all the same

    def test_it_follows_what_moves(self) -> None:
        self.assertGreaterEqual(self.pushes(2, 0.033, lambda n: 60 + n % 2 * 60), 36)

    def test_the_room_is_soft_behind_buttons(self) -> None:
        for part, p in self.behind.items():
            with self.subTest(part):
                self.assertEqual(p.wait(timeout=120), 0, (ROOT / part / "said").read_text())


BEHIND = r"""
#include <assert.h>
#include <stdlib.h>
#include "behind.h"
static bh_t b;
static uint32_t px[BH_W * BH_H], bare[BH_W * BH_H];
static uint32_t at(int x, int y) { return px[y * BH_W + x]; }
static int red(int x, int y) { return (int)(px[y * BH_W + x] >> 16 & 255); }
static void file(const char *name, const void *what, size_t n) { FILE *f = fopen(name, "r+b"); if (!f) f = fopen(name, "wb"); assert(f && fwrite(what, 1, n, f) == n && !fclose(f)); }
enum { SW = 480, SH = 270 };
static bh_small s = { .magic = BH_MAGIC, .at = 1000, .cell = 4, .cols = SW };
static uint32_t seq;
static void picture(void) { s.seq = seq += 2; file("small", &s, sizeof s); }
static void asks(const char *rects, int far) {
    char t[500];
    assert(!remove("buttons"));
    snprintf(t, sizeof t, "%spx=%d\nat=1000\n", rects, far);
    file("buttons", t, strlen(t));
    assert(bh_look(&b, "buttons", "small", 0, 1000, 0) && b.n && !b.why);
}
static void page(uint32_t with) { for (int i = 0; i < BH_W * BH_H; i++) px[i] = with; for (int y = 0; y < BH_H; y++) bh_lay(&b, px + (size_t)y * BH_W, y); }
static uint8_t between(double part) { return (uint8_t)(16.5 + 219 * (part < 0 ? 0 : part > 1 ? 1 : part)); }
/* Black, and white from pixel x on, in cells of that size */
static void edge(int cell, int x) {
    s.cell = cell;
    s.cols = BH_W / cell;
    for (int r = 0; r < BH_H / cell; r++) for (int c = 0; c < s.cols; c++) s.luma[r][c] = between(c + 1 - (double)x / cell);
    memset(s.uv, 128, sizeof s.uv);
    picture();
}
static double soft(double x, double edge, double sigma) { return 127.5 * (1 + erf((x - edge) / sigma / sqrt(2))); }
/* One of many numbers around 0, with a deviation of 1 */
static double noise(void) {
    static double some[1 << 16];
    static int have;
    for (; have < 1 << 16; have++) for (int i = 0; i < 12; i++) some[have] += rand() / (double)RAND_MAX - 0.5;
    return some[rand() & 0xffff];
}
/* The picture in `s` comes, and Home has said where its buttons are */
static void seen_at(int64_t now) {
    char where[120];
    s.at = now;
    picture();
    snprintf(where, sizeof where, "rect=90,194,416,284,24\nrect=974,710,858,320,24\npx=15\nat=%lld\n", (long long)now);
    assert(!remove("buttons"));
    file("buttons", where, strlen(where));
}
static uint8_t tile[SH / 8 + 1][64];
static void tiles(void) { for (int y = 0; y <= SH / 8; y++) for (int x = 0; x < 64; x++) tile[y][x] = (uint8_t)(94 + rand() % 13); }
static int dark(void) {
    /* a dark room: noise in every cell, and blobs of colour. It rests all the same, and a slow turn of the head is seen in it */
    static uint8_t room[SH][1200];
    memset(room, 60, sizeof room);
    for (int n = 0; n < 90; n++) {
        const unsigned x = (unsigned)rand() % 1100, y = (unsigned)rand() % 240, light = 30 + (unsigned)rand() % 120;
        for (unsigned r = y; r < y + 40 && r < SH; r++) memset(room[r] + x, (int)light, 20 + (size_t)rand() % 60);
    }
    /* at rest once a second is right: 4. 40 rooms were tried: 5 at most, and at the slowest turn in much noise 52 at least */
    const struct { double blob, cell; int step, least, most, px; } DARK[] = { { 0, 4, 0, 0, 8, 15 }, { 3, 8, 0, 0, 8, 15 }, { 6, 10, 0, 0, 8, 15 }, { 0, 1, 1, 70, 80, 15 }, { 3, 8, 1, 40, 80, 15 }, { 6, 10, 2, 40, 80, 15 }, { 6, 10, 25, 78, 80, 15 },
        { 0, 4, 0, 0, 8, 5 }, { 3, 8, 0, 0, 8, 5 }, { 0, 1, 1, 70, 80, 5 }, { 3, 8, 1, 40, 80, 5 } };
    for (size_t n = 0; n < sizeof DARK / sizeof *DARK; n++) {
        int64_t now = 100000 + 100000 * (int64_t)n;
        int drawn = 0;
        if (b.map) munmap(b.map, sizeof *b.map);
        memset(&b, 0, sizeof b);                            /* it knows nothing of the room before */
        for (int i = 0; i < 90; i++, now += 50) {
            static double blobs[3][SH / 4 + 1][SW / 4];
            for (int c = 0; c < 3; c++) for (int y = 0; y <= SH / 4; y++) for (int x = 0; x < SW / 4; x++) blobs[c][y][x] = DARK[n].blob * noise();
            const int at = i < 10 ? 0 : (i - 10) * DARK[n].step % 700;
            for (int y = 0; y < SH; y++) for (int x = 0; x < SW; x++) {
                s.luma[y][x] = (uint8_t)fmax(0, room[y][at + x] + DARK[n].cell * noise() + blobs[0][y / 4][x / 4] / 2);
                s.uv[y / 2][x] = (uint8_t)(128 + DARK[n].cell * noise() + blobs[1 + x % 2][y / 8][x / 8]);
            }
            s.at = now;
            picture();
            char where[120];
            snprintf(where, sizeof where, "rect=90,194,416,284,24\nrect=974,510,858,420,24\npx=%d\nat=%lld\n", DARK[n].px, (long long)now);
            assert(!remove("buttons"));
            file("buttons", where, strlen(where));
            drawn += bh_look(&b, "buttons", "small", 0, now, 0) && i >= 10;
        }
        if (getenv("SHOW")) printf("radius %d, blobs %.0f, cells %.0f, %d px a picture: %d of 80 drawn, noise %d %d %d\n", DARK[n].px, DARK[n].blob, DARK[n].cell, 4 * DARK[n].step, drawn, b.noise[1][0], b.noise[1][1], b.noise[1][2]);
        assert(drawn >= DARK[n].least && drawn <= DARK[n].most);
    }
    return 0;
}
static int steady(void) {
    /* steady, and never far off: only the lower part moves. After 10 s it is wanted as fast as before. Heavy noise is not, and is drawn */
    int64_t now = 2000000;
    tiles();
    memset(s.uv, 128, sizeof s.uv);
    for (int kind = 0; kind < 2; kind++) {
        int asked = 0;
        now += 100000;
        for (int i = 0; i <= 400; i++, now += 50) {
            static double blotch[SH / 4 + 1][SW / 4];
            for (int y = 0; y <= SH / 4; y++) for (int x = 0; x < SW / 4; x++) blotch[y][x] = 9 * noise();
            for (int y = 0; y < SH; y++) for (int x = 0; x < SW; x++)
                s.luma[y][x] = (uint8_t)(kind ? fmin(255, fmax(0, 120 + 32 * noise() + blotch[y / 4][x / 4])) : y < 190 ? 100 : tile[y / 8][(x / 8 + i) % 64] * 2 / 3 + 33);
            s.hurry = 0;
            seen_at(now);
            assert(bh_look(&b, "buttons", "small", 0, now, 0) || kind);
            const int asks = b.map->hurry > now;
            assert(!kind || i < 216 || !asks);
            asked += i > 8 && (!kind || i < 190) && asks;
        }
        assert(kind ? asked >= 150 : asked == 392);
    }
    return 0;
}
int main(int argc, char **argv) {
    assert(argc == 3 && !chdir(argv[1]));
    file("buttons", "", 0);
    if (!strcmp(argv[2], "dark")) return dark();
    if (!strcmp(argv[2], "steady")) return steady();
    assert(!strcmp(argv[2], "rest"));
    bh_rect r[BH_RECTS];
    int far;
    uint32_t from;
    assert(bh_parse("rect=90,196,416,284,24\nrect=1026,38,76,76,99\npx=20\nat=1000\n", 2000, r, &far, &from) == 2 && r[0].w == 416 && r[1].r == 38 && far == BH_MOST);
    assert(!bh_parse("rect=90,196,416,284,24\npx=20\n", 2000, r, &far, &from));                                  /* not whole */
    assert(!bh_parse("rect=90,196,416,284,24\npx=20\nat=1000\n", 1000 + BH_WORD_MS + 1, r, &far, &from));       /* old */
    assert(!bh_parse("rect=90,196,416,284,24\npx=0\nat=1000\n", 1000, r, &far, &from) && !bh_parse("rect=90,196,416,284,24\nlevel=3\nat=1000\n", 1000, r, &far, &from));
    assert(!bh_parse("rect=1920,196,416,284,24\nrect=-416,196,416,284,24\nrect=1,1,-4,4,0\nrect=0,1080,9,9,0\npx=20\nat=1000\n", 1000, r, &far, &from));    /* off the screen */
    assert(bh_parse("rect=1900,-10,416,284,24\npx=20\nat=1000\n", 1000, r, &far, &from) == 1 && r[0].x == 1900 && r[0].w == 416);     /* a part of it is there */
    assert(bh_parse("rect=90,196,416,284,24\npx=9999\nat=1000\n", 1000, r, &far, &from) == 1 && far == BH_MOST);
    assert(bh_parse("rect=90,196,416,284,24\npx=1\npage=14\nat=1060\n", 1000, r, &far, &from) == 1 && far == 1 && from == 14);      /* written while we looked at the clock */
    assert(!bh_parse("rect=90,196,416,284,24\npx=1\nat=1200\n", 1000, r, &far, &from));
    memset(s.luma, 16, sizeof s.luma);
    for (int y = 0; y < SH; y++) memset(s.luma[y] + SW / 2, 235, SW / 2);
    memset(s.uv, 128, sizeof s.uv);
    assert(!bh_look(&b, "buttons", "small", 0, 1000, 0));
    const char say[] = "rect=100,100,1700,200,40\npx=60\nat=1000\n";
    file("buttons", say, sizeof say - 1);
    assert(!bh_look(&b, "buttons", "small", 0, 1000, 0) && !b.n && b.wanted == 1 && b.why);                  /* no picture yet */
    picture();
    assert(bh_look(&b, "buttons", "small", 0, 1000, 0) && b.n == 1 && !b.why && !bh_look(&b, "buttons", "small", 0, 1010, 0));
    for (int i = 0; i < BH_W * BH_H; i++) px[i] = 0x80102030;
    px[200 * BH_W + 400] = 0xff445566;
    for (int y = 0; y < BH_H; y++) bh_lay(&b, px + (size_t)y * BH_W, y);
    assert(at(99, 200) == 0x80102030 && at(1800, 200) == 0x80102030 && at(400, 99) == 0x80102030 && at(100, 100) == 0x80102030);
    assert(at(400, 200) == 0xff445566);
    assert(at(300, 200) >> 24 >= 0xfe && (at(300, 200) & 0xffffff) == 0x102030);                       /* over black */
    assert(red(1700, 200) >= 0x8d && red(1700, 200) <= 0x90);                                          /* over white */
    /* the setting is the radius: an edge is as soft as it says, at each step, by the book, wherever it lies in a cell. And one step is as
     * large as the next, also where the small picture is another one. The width of the edge says how soft it is */
    double was = 0;
    for (int far = 1; far <= BH_MOST; far++) {
        double off = 0, wide = 0;
        for (int in = 0; in < 4; in++) {
            edge(far <= 4 ? 2 : 4, 960 + in);
            asks("rect=0,0,1920,1080,0\n", far);
            page(0);
            for (int x = 400; x < 1500; x++) {
                off = fmax(off, fabs(red(x, 540) - soft(x + 0.5, 960 + in, far)));
                wide += fabs((double)red(x, 540) - (x >= 960 + in ? 255 : 0)) / 255 / 0.7979 / 4;
            }
        }
        if (getenv("SHOW")) printf("%d px: %.2f wide, %.2f more, at most %.1f of 255 off\n", far, wide, wide - was, off);
        assert(off <= (far == 1 ? 20 : far < 10 ? 5 : 3.5) && fabs(wide - far) <= fmax(0.4, far * 0.03) && wide - was > 0.6 && wide - was < 1.4);
        was = wide;
    }
    /* the 2D unit makes no finer one: the small steps are not as true then, but soft, and none is less soft than the one before */
    was = 0;
    for (int far = 1; far <= 5; far++) {
        double wide = 0;
        for (int in = 0; in < 4; in++) {
            edge(4, 960 + in);
            asks("rect=0,0,1920,1080,0\n", far);
            page(0);
            for (int x = 400; x < 1500; x++) wide += fabs((double)red(x, 540) - (x >= 960 + in ? 255 : 0)) / 255 / 0.7979 / 4;
        }
        if (getenv("SHOW")) printf("large cells, %d px: %.2f wide\n", far, wide);
        assert(wide >= was - 0.01 && fabs(wide - far) < 1.4);
        was = wide;
    }
    s.cell = 4;
    s.cols = SW;
    /* a picture with much in it: all of a button is the blurred picture, and what the page lets through changes nothing about that */
    for (int y = 0; y < SH; y++) for (int x = 0; x < SW; x++) { s.luma[y][x] = (x / 6 + y / 8) & 1 ? 200 : 40; s.uv[y / 2][x] = (uint8_t)(x & 1 ? 90 + y / 4 : 60 + x / 4); }
    picture();
    int before = 1000;
    for (int far = 5; far <= BH_MOST; far += 2) {
        asks("rect=100,100,1700,200,40\nrect=500,600,300,300,150\n", far);
        page(0);                                                                                       /* all is let through */
        memcpy(bare, px, sizeof px);
        int least = 255, most = 0;
        for (int x = 200; x < 1700; x++) {
            least = red(x, 200) < least ? red(x, 200) : least;
            most = red(x, 200) > most ? red(x, 200) : most;
            assert(at(x, 200) >> 24 == 255 && at(x, 100) >> 24 == 255 && at(x, 299) >> 24 == 255);     /* nothing of the room itself */
        }
        assert(most - least < before);
        before = most - least + 3;
        for (uint32_t alpha = 0; alpha <= 255; alpha += 51) {
            const uint32_t own = alpha << 24 | alpha / 5 << 16 | alpha / 3 << 8;
            double lean = 0, worst = 0;
            int many = 0;
            page(own);
            for (int y = 90; y < 910; y++) for (int x = 90; x < 1810; x++) {
                const uint32_t is = at(x, y), below = bare[y * BH_W + x];
                if (alpha == 255) assert(is == own);
                else if (is != below || alpha) for (int c = 0; c < 24; c += 8) {
                    const double by = (is >> c & 255) - ((own >> c & 255) + (below >> c & 255) * (255 - alpha) / 255.0);
                    lean += by;
                    many++;
                    worst = fmax(worst, fabs(by));
                }
            }
            if (getenv("SHOW") && many) printf("%d px, page %u of 255: %.2f off at most, %+.3f as a whole\n", far, alpha, worst, lean / many);
            assert(worst < 2 && fabs(lean) <= 0.25 * many);
        }
    }
    /* a button that lies partly beyond the edges: what is there of it is as in a whole one, and only its own corners are round */
    asks("rect=0,0,1920,1080,0\n", 15);
    page(0);
    memcpy(bare, px, sizeof px);
    asks("rect=-100,-50,300,200,40\nrect=1800,1000,400,300,60\n", 15);
    page(0);
    for (int y = 0; y < BH_H; y++) for (int x = 0; x < BH_W; x++) {
        const int in = (x < 160 && y < 150) || (x < 200 && y < 110) || (x >= 1860 && y >= 1000) || (x >= 1800 && y >= 1060), out = (x >= 200 || y >= 150) && (x < 1800 || y < 1000);
        if (in) assert(at(x, y) == bare[y * BH_W + x]);
        if (out) assert(!at(x, y));
    }
    assert(!at(199, 149) && !at(1800, 1000));
    s.at = 1050;                                                                                       /* written while we looked at the clock */
    picture();
    assert(!bh_look(&b, "buttons", "small", 0, 1000, 0) && b.n == 2 && !b.why && b.seq == seq);           /* taken, and nothing in it is new */
    s.at = 1000;
    picture();
    /* no cell is to be seen: no bend in the way from one to the next, neither across nor down */
    memset(s.uv, 128, sizeof s.uv);
    for (int y = 0; y < SH; y++) for (int x = 0; x < SW; x++) s.luma[y][x] = x >= 120 && x < 360 && y >= 68 && y < 204 ? 235 : 16;
    picture();
    asks("rect=0,0,1920,1080,0\n", 10);
    page(0);
    int bend = 0;
    for (int y = 1; y < BH_H - 1; y++) for (int x = 1; x < BH_W - 1; x++) {
        const int side = abs(red(x + 1, y) + red(x - 1, y) - 2 * red(x, y)), up = abs(red(x, y + 1) + red(x, y - 1) - 2 * red(x, y));
        bend = side > bend ? side : up > bend ? up : bend;
    }
    if (getenv("SHOW")) printf("bend %d\n", bend);
    assert(bend <= 5);
    /* no bands: a sky from dark to a little less dark gets lighter by one step at a time */
    for (int y = 0; y < SH; y++) for (int x = 0; x < SW; x++) s.luma[y][x] = (uint8_t)(30 + x / 12);
    picture();
    for (int far = 5; far <= BH_MOST; far++) {
        asks("rect=0,0,1920,1080,0\n", far);
        page(0);
        for (int x = 1; x < BH_W; x++) assert(red(x, 540) >= red(x - 1, 540) && red(x, 540) - red(x - 1, 540) <= 2);
    }
    /* nothing is drawn for the noise of the camera, nor for what moves elsewhere; and what is off by a little is made good once a second */
    static bh_small still;
    memset(s.luma, 100, sizeof s.luma);
    picture();
    asks("rect=800,400,300,200,24\n", 15);
    still = s;
    int64_t t = 1000;
    for (int n = 0; n < 8; n++, t += 80) {
        for (int y = 0; y < SH; y++) for (int x = 0; x < SW; x++) s.luma[y][x] = (uint8_t)(94 + rand() % 13);
        memset(s.luma, 30 + 20 * n, 20 * sizeof *s.luma);
        s.at = t;
        picture();
        assert(!bh_look(&b, "buttons", "small", 0, t, 0) && b.n == 1 && b.seq == seq && b.moved_at <= 1000);
    }
    s.at = 1000 + BH_REST_MS;
    picture();
    assert(bh_look(&b, "buttons", "small", 0, 1000 + BH_REST_MS, 0) && !bh_hurries(&b, 1000 + BH_REST_MS));
    /* a small thing that comes behind it is seen, wherever it is, and the next pictures are asked for sooner */
    for (int n = 0; n < 40; n++) {
        const int x = 200 + rand() % 70, y = 100 + rand() % 45;
        s = still;
        picture();
        asks("rect=800,400,300,200,24\n", 14 + n % 2);
        for (int i = 0; i < 6; i++) memset(s.luma[y + i] + x, 180, 6);
        s.hurry = 0;
        picture();
        assert(bh_look(&b, "buttons", "small", 0, 1000, 0) && bh_hurries(&b, 1010) && !bh_hurries(&b, 1000 + BH_HURRY_MS) && b.map->hurry == 1000 + BH_HURRY_MS);
    }
    /* slow changes add up */
    s = still;
    picture();
    asks("rect=800,400,300,200,24\n", 20);
    int seen = 0;
    for (int n = 1; n <= 12; n++) { memset(s.luma, 100 + n, sizeof s.luma); picture(); seen += bh_look(&b, "buttons", "small", 0, 1000, 0); }
    assert(seen == 2);
    /* a small radius: a thin thing that goes a little aside, within 32 px, is seen at once */
    memset(s.luma, 60, sizeof s.luma);
    memset(s.uv, 128, sizeof s.uv);
    for (int i = 0; i < 6; i++) {
        for (int y = 128; y < 160; y++) { memset(s.luma[y] + 128, 60, 8); memset(s.luma[y] + 128 + i % 2 * 4, 160, 4); }
        s.at = 60000 + 50 * i;
        picture();
        char where[80];
        snprintf(where, sizeof where, "rect=400,400,300,300,0\nrect=1000,400,300,300,0\npx=4\nat=%lld\n", (long long)s.at);
        assert(!remove("buttons"));
        file("buttons", where, strlen(where));
        assert(bh_look(&b, "buttons", "small", 0, s.at, 0));
    }
    /* nearly all of it goes dark, and a lamp on: off by twice the whole range. And pictures of any values */
    for (int far = 5; far <= 15; far += 10) for (int i = 0; i < 60; i++) {
        s.at = 70000 + 10000 * far + 50 * i;
        memset(s.luma, i % 2 ? 0 : 255, sizeof s.luma);
        memset(s.uv, i % 2 ? 0 : 255, sizeof s.uv);
        for (int y = 40; y < 90; y++) { memset(s.luma[y] + 40, i % 2 ? 255 : 0, 80); memset(s.uv[y / 2] + 40, i % 2 ? 255 : 0, 80); }
        for (int n = 0; i >= 20 && n < 300; n++) {
            const unsigned x = (unsigned)rand() % (SW - 32), y = (unsigned)rand() % (SH - 32), is = (unsigned)rand() & 255;
            for (unsigned r = y; r < y + 32; r++) { memset(s.luma[r] + x, (int)is, 32); memset(s.uv[r / 2] + (x & ~1u), (int)(is ^ 255), 32); }
        }
        picture();
        char where[80];
        snprintf(where, sizeof where, "rect=90,194,416,284,24\npx=%d\nat=%lld\n", far, (long long)s.at);
        assert(!remove("buttons"));
        file("buttons", where, strlen(where));
        assert(bh_look(&b, "buttons", "small", 0, s.at, 0) || i >= 20);
    }
    static const int16_t beyond[] = { -32768, -4097, 32767, 32767, 4096 };
    assert(bh_middle(beyond, 5) == 4095 && bh_middle(beyond, 2) == -4096);
    /* ground of little contrast, 640 px further with each picture: as far off everywhere as noise, but it is none. Then in colour alone */
    tiles();
    int64_t now = 2000000;
    for (int color = 0; color < 2; color++) {
        int drawn = 0;
        now += 100000;
        memset(s.luma, 100, sizeof s.luma);
        memset(s.uv, 128, sizeof s.uv);
        for (int i = 0; i < 200; i++, now += 50) {
            for (int y = 0; y < SH; y++) for (int x = 0; x < SW; x++) {
                if (!color) s.luma[y][x] = (uint8_t)(tile[y / 8][(x / 8 + i * 20) % 64] + noise());
                else if (y < SH / 2) s.uv[y][x] = (uint8_t)(28 + tile[y / 8][(x / 16 * 2 + x % 2 + i * 20) % 64] + noise());
            }
            seen_at(now);
            drawn += bh_look(&b, "buttons", "small", 0, now, 0) && i >= 100;
        }
        if (getenv("SHOW")) printf("ground%s: %d of 100 drawn\n", color ? " of colour" : "", drawn);
        assert(drawn >= 95);
    }
    s.at = 1000;
    /* four in one go are as one by one, to the bit; and the page's one colour, done before they are pixels */
    static uint32_t in[3][BH_SW + 16], out[BH_W];
    static uint8_t yuv[3][67];
    for (int n = 0; n < 60000; n++) {
        const uint32_t alpha = (uint32_t)n & 255, own = alpha << 24 | (alpha / 3) << 16 | (alpha / 5) << 8 | alpha / 7;
        for (int c = 0; c < 3; c++) for (int i = 0; i < 67; i++) { in[c][i] = (uint32_t)rand() & 0xffffff; yuv[c][i] = (uint8_t)(rand() >> 8); }
        const int many = 1 + n % 60, step = 1 + n / 60 % 2, at = rand() % (1 << step), first = -(rand() % 9);
        bh_tint(out, in[1], own, many);
        for (int i = 0; i < many; i++) assert(out[i] == bh_under(own, in[1][i], 256));
        for (int i = 0; i < many; i++) {                 /* as a page: each pixel lets through what it will */
            const uint32_t a = (alpha + (uint32_t)i * 85) & 255, p = in[2][i];
            in[2][i] = a << 24 | ((p >> 16 & 255) * a / 255) << 16 | ((p >> 8 & 255) * a / 255) << 8 | (p & 255) * a / 255;
        }
        in[1][0] = 0xffffff;
        bh_mix(out, in[2], in[1], many);
        for (int i = 0; i < many; i++) assert(out[i] == bh_under(in[2][i], in[1][i], 256));
        for (int i = 0; i < many; i++) in[2][i] &= 0xffffff;
        bh_down(out, in[0], in[1], in[2], at, step, many);
        for (int i = 0; i < many; i++) assert(out[i] == bh_way(in[0][i], in[1][i], in[2][i], at, step));
        bh_rgbs(out, yuv[0], yuv[1], yuv[2], many);
        for (int i = 0; i < many; i++) assert(out[i] == bh_rgb(yuv[0][i], yuv[1][i], yuv[2][i]));
        const int least = first + (1 << step), from = (least < 0 ? 0 : least) + rand() % 20, to = from + many;
        for (int i = 0; i < 200; i++) out[i] = 7;
        bh_across(out, in[0], first, step, from, to);
        for (int x = 0; x < 200; x++) {
            if (x < from || x >= to) { assert(out[x] == 7); continue; }
            const uint32_t *c = in[0] + ((x - first) >> step);
            assert(out[x] == bh_way(c[-1], c[0], c[1], (x - first) & ((1 << step) - 1), step));
        }
    }
    /* what is remembered of a page is what a look at it says, also when there is no room for more */
    {
        static bh_page known;
        static uint32_t own[BH_W], once[BH_W], again[BH_W];
        picture();
        asks("rect=3,0,1900,1080,0\n", 6);
        for (int turn = 0; turn < 3; turn++) for (int y = 0; y < BH_H; y++) {
            srand((unsigned)y);
            for (int x = 0, n; x < BH_W; x += n) { n = 1 + rand() % 40; for (int i = 0; i < n && x + i < BH_W; i++) own[x + i] = (uint32_t)n << 24; }
            memcpy(once, own, sizeof own);
            memset(again, 0, sizeof again);
            bh_button(&b, 0, y, once, once, NULL);
            bh_button(&b, 0, y, own, again, &known);
            assert(!memcmp(once + 3, again + 3, 1900 * 4) && !again[2] && !again[1903] && known.used <= BH_POOL);
        }
    }
    static const uint32_t some[] = { 5, 5, 5, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7 };
    assert(bh_alike(some, 21) == 3 && bh_mixed(some, 21) == 3 && bh_alike(some + 3, 18) == 18 && bh_mixed(some, 12) == 12);
    memset(s.luma, 100, sizeof s.luma);
    picture();
    asks("rect=0,0,1920,1080,0\n", 14);
    /* the places are those of a page: until it is there the ones before stay, but not for ever */
    assert(!remove("buttons"));
    const char next[] = "rect=100,500,1700,200,40\npx=11\npage=8\nat=1000\n";
    file("buttons", next, sizeof next - 1);
    assert(!bh_look(&b, "buttons", "small", 6, 1000, 0) && b.n == 1 && b.rect[0].y == 0 && b.px == 14);
    assert(bh_look(&b, "buttons", "small", 8, 1020, 0) && b.rect[0].y == 500 && b.px == 11 && !bh_look(&b, "buttons", "small", 10, 1040, 0));
    asks("rect=0,0,1920,1080,0\n", 14);
    assert(!remove("buttons"));
    file("buttons", next, sizeof next - 1);
    assert(!bh_look(&b, "buttons", "small", 6, 1000, 0) && bh_look(&b, "buttons", "small", 6, 1000 + BH_PAGE_MS, 0) && b.rect[0].y == 500);
    assert(!remove("buttons"));
    file("buttons", say, sizeof say - 1);
    assert(bh_look(&b, "buttons", "small", 0, 1018, 0));
    s.seq = seq + 1;                                                                                   /* being written: the last one stays */
    file("small", &s, sizeof s);
    assert(!bh_look(&b, "buttons", "small", 0, 1020, 0) && b.n == 1);
    s.x = 300;
    picture();
    assert(bh_look(&b, "buttons", "small", 0, 1030, 0) && b.x == 300);
    assert(bh_look(&b, "buttons", "small", 0, 1000 + BH_PICTURE_MS + 1, 0) && !b.n && b.why);                         /* the room is not given any more */
    return 0;
}
"""


if __name__ == "__main__":
    unittest.main()
