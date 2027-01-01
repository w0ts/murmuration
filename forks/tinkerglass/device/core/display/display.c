/*
 * core.display — display services inside dji_glasses (based on natartos' overlay, see NOTICE).
 *
 *  - Atomic detour of duss_hal_display_push_frame: counts the GUI's frames
 *    (health check) and learns the GUI plane and display handle.
 *  - GUI lease: an app (e.g. the PC display) holds flock(LOCK_EX) on
 *    run/display/gui_hide, whose one line says "<pid> [alpha=N] [keys=C,C...]".
 *    While the lock is held the GUI plane gets global alpha N (default 0:
 *    hidden), so the app's own planes below show through; at 255 it keeps its
 *    per-pixel alpha instead (see worker()). Above 0 the UI's
 *    background layer (the home picture without a drone) is suppressed, so the
 *    UI's controls show over the app's picture. The app may rewrite the line
 *    any time; gui_hidden is the acknowledgement ("alpha=N" once applied). The
 *    lock disappears with the app (also when it crashes) and the stock
 *    blending comes back. Only the plane's owner may change its blending, so
 *    this must run in dji_glasses.
 *  - UI busy: run/display/ui_busy exists while the UI shows something that
 *    takes the buttons (its menu, a panel, a quick bar, a dialog), found by
 *    class (exported __vmt_ symbols), no offsets. Published while a lease is held.
 *  - EVIOCGRAB is refused for dji_glasses, so apps can grab the buttons where
 *    the policy lets them (sessions are permissive).
 *  - Key filter: while an app hides the GUI (alpha 0), the UI's own reads of
 *    the input devices lose the button presses (keyfilter.h), so the hidden
 *    UI can't navigate behind the app. While the GUI shows (alpha above 0) the
 *    UI loses only the lease's keys, and only while the UI is not busy, so
 *    its menus keep working. Needed for apps that don't EVIOCGRAB the
 *    buttons (under enforcing none may).
 *  - Screenshot on request: write a scale (1, 2 or 4; empty = 1) to
 *    run/display/screencap.req, the GUI's scanout buffer appears as
 *    run/display/screencap.bgra (BGRA, 1920x1080 / scale, box-filtered).
 *  - Clears a pointer DJI forgot to initialise, a crash at the UI's start (tutorial.h).
 *  - ui_post: runs a module's function on the UI thread. EwProcessSignals,
 *    which the UI's main loop (EwGuiRun in libew_gls) calls once per round
 *    through the PLT, is interposed; queued functions run after it.
 *  - Popups (tg_ui's popup mode, e.g. the settings): an app holds
 *    flock(LOCK_EX) on run/display/popup.lock and draws into the shared file
 *    run/display/popup (tg_popup.h: header + premultiplied BGRA). The UI itself
 *    shows it: a group with an image view, added to the UI's root group (the
 *    root is what the main loop passes to CoreRoot__DoesNeedUpdate) and raised
 *    to the top. Each new frame's changed part is copied from the file into the
 *    image's bitmap on the UI thread, and only that part is redrawn.
 *    The GUI stays visible around it; the buttons are kept from
 *    the UI as with the GUI-hide lease. The view goes when the lock does.
 *    An app that hangs loses both: life_poll, tg_life.h.
 *  - A receiver is asked for and no home screen lives (killed): it is started again, hidden (alone.h).
 *    A new popup slides in from the edge it lies at, else from the right one, and a bar slides out again
 *    (slide.h, limits.popup_slide_ms).
 *  - Console key: LEFT on DJI's home screen (the UI's focus on its OSD view, the
 *    gate DJI's own cursor keys use) is kept from the UI and starts our home
 *    screen's settings (mods/home), or without that mod the console
 *    (core.settings), through a launch request; with a popup, a lease that
 *    takes LEFT (a hidden GUI, or LEFT among the claimed keys) or anything else of
 *    the UI open, LEFT is the UI's as before. Over a DJI aircraft that may be in the air it opens nothing (air.h).
 *  - The left panel of our home screen over DJI's picture: Left of the goggles' own joystick (edge.h). Up, Down and Right stay DJI's.
 *  - Our home screen, when installed, also comes up by itself once after the start (atstart.h).
 *  - The overlay card: one mod's always-on picture (e.g. analog's reception HUD), in
 *    run/display/overlay (tg_popup.h) while it holds flock(LOCK_EX) on
 *    run/display/overlay.lock. A disabled group in the UI's root, as the status
 *    pills: never focused, takes no keys; gone while the GUI is hidden, the UI is
 *    busy or a popup shows. Only the changed part of a frame is copied and redrawn.
 *  - DJI's card with the lenses' values (lens.h) is raised above all of these while it shows; over a GUI
 *    that a lease hides, the UI draws only the card and its plane shows meanwhile. The lease, its
 *    acknowledgement and the key filter stay as they are.
 *  - DJI's camera view for a page over it (cameras.h): opened while an app holds flock(LOCK_EX) on run/display/cameras.want,
 *    closed when it lets go; run/display/cameras is there while the cameras are free for such a page (no DJI aircraft, no
 *    other picture). While the page's program holds run/display/over.lock it shows the popup's frames on layer 6: DJI's
 *    screen, which is small in that view, is then empty, with the popup and all below it.
 *  - DJI's double tap (doubletap.h): with the double_tap setting off, a tap
 *    no longer opens Real View; one that closes it still does.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <linux/major.h>
#include <sys/eventfd.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/sysmacros.h>
#include <time.h>
#include <unistd.h>

#include "quiet.h"
#include "tg_dji.h"
#include "tg_life.h"
#include "tg_popup.h"
#include "tg_request.h"
#include "tg_sym.h"
#include "tg.h"
#include "tgc.h"
#include "keyfilter.h"
#include "layers.h"
#include "slide.h"
#include "tutorial.h"
#include "otgset.h"
#include "bgsupp.h"
#include "badge.h"
#include "cameras.h"
#include "refused.h"
#include "doubletap.h"
#include "uisound.h"
#include "cull.h"
#include "lens.h"
#include "atstart.h"
#include "alone.h"
#include "air.h"
#include "edge.h"
#include "djinote_in.h"

TG_MOD("core.display");

/* Built twice (host/cli/src/build.ts). The base for modules on /data has the small one, which the rescue menu and the base alone need:
 * frames, popups, their keys, screenshots, leases. What Home and the receivers ask for is only in the whole one, which the module
 * `core` brings instead of it: their keys, the panels, the pills, the overlay, DJI's cameras, the double tap, the start of Home. */
#ifdef TG_BASE_SCREEN
enum { WHOLE = 0 };
#else
enum { WHOLE = 1 };
#endif

#define FRAME_SIZE ((long)TG_SCREEN_W * TG_SCREEN_H * 4)
#define MAX_FRAMEBUFFERS 4

static const tg_host *H;
static char g_hide[256], g_hidden[256], g_hide_why[256], g_req[256], g_cap[256], g_busy_path[256];

typedef int (*push_frame_fn)(void *, int, void *);
static push_frame_fn g_real_push_frame;
static volatile unsigned long g_frames;
static void *volatile g_gui_handle;
static volatile int g_gui_plane = -1;
static void *volatile g_gui_last;   /* frame descriptor the GUI pushed last (screenshots) */
static volatile int g_hidden_now;    /* a lease is applied (GUI at the lease's alpha) */
static volatile int g_alpha_now;     /* the applied lease's GUI alpha (0: hidden) */
static volatile int g_over_now;      /* the popup's frames are shown on a layer of their own: nothing of the UI is seen */
static volatile int g_popup_now;     /* an app's popup is shown (keys kept from the UI) */
static volatile int g_ui_busy;       /* the UI shows something that takes the buttons (UI thread) */
static volatile int g_ui_dialog;     /* DJI's dialog layer is shown (UI thread) */
static volatile int g_ui_home;       /* the UI's focus is on its OSD view: the home screen (UI thread) */
enum { HOME_BACK = 1, HOME_LEFT };
static volatile int g_edge_on;       /* the setting: the left panel over DJI's picture */
static volatile int g_edge_word;     /* the worker: EDGE_OURS, EDGE_DEAF, EDGE_CALM; it counts for EDGE_WORD_MS */
static volatile long g_edge_at;
static volatile int g_edge_want;     /* edge_side: Left was taken */
static volatile int g_edge_other;    /* DJI got another button while the panel was awaited */
static volatile int g_edge_notes;    /* how many notifications of DJI's have come */
static volatile int g_home_want;     /* HOME_*: that key there, with our home screen installed; the worker asks */
static volatile int g_has_home;      /* it is installed (mods/home) */
static volatile int g_console_want;  /* the console key was pressed on the home screen; the worker asks */
static volatile int g_console_key;   /* setting "console_key" */
#define MAX_CLAIM 6
static long g_gap_until;             /* a lease has just ended: until then the arrows and OK are nobody's (mono_ms) */
static unsigned g_claim[MAX_CLAIM];  /* the lease's keys, kept from a shown UI while it is not busy */
static volatile int g_nclaim;
static volatile int g_active;        /* tg_mod_init ran: this is the modded dji_glasses */

static int g_wake = -1;               /* eventfd: the worker looks now, not at its next 20 ms round */

static void worker_wake(void) {
    uint64_t one = 1;
    if (g_wake >= 0) (void)!write(g_wake, &one, sizeof one);
}

static long mono_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

/* ---- atomic entry detour (proven on hardware, see git history) ------------
 * push_frame is a small leaf whose first instruction is position independent.
 * Only that one aligned 4-byte word is replaced by `B <veneer>`, once; a
 * concurrent render thread can never see a torn instruction.
 *   veneer:    LDR X16,[PC,#8]; BR X16; .quad hook
 *   call-orig: <orig insn0>; LDR X16,[PC,#8]; BR X16; .quad target+4      */

static void flush_icache(void *addr, long size) {
#if defined(__aarch64__)
    __builtin___clear_cache((char *)addr, (char *)addr + size);
#else
    (void)addr; (void)size;
#endif
}

#define STUB_RANGE 0x7000000L   /* B reaches ±128 MB; keep a margin */

/* One page at `hint` (the kernel takes the hint when that range is free), or
 * NULL when it landed out of branch range of `near`. */
static void *try_stub(unsigned long hint, unsigned long near) {
    void *p = mmap((void *)(hint & ~0xFFFUL), 0x1000, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (p == MAP_FAILED) return NULL;
    long off = (long)((unsigned long)p - near);
    if (off > -STUB_RANGE && off < STUB_RANGE) return p;
    munmap(p, 0x1000);
    return NULL;
}

static void *map_stub_near(unsigned long near) {
    static const long deltas[] = { -0x200000L, 0x200000L, -0x2000000L, 0x2000000L, -0x6000000L, 0x6000000L };
    for (int i = 0; i < 6; i++) {
        void *p = try_stub(near + (unsigned long)deltas[i], near);
        if (p) return p;
    }
    /* the guesses were taken (address layout differs per start): use a free
     * gap between two mappings, the part of it nearest to `near` */
    FILE *f = fopen("/proc/self/maps", "re");
    if (!f) return NULL;
    unsigned long hints[16];
    int nh = 0;
    unsigned long prev = 0x10000;
    char line[512];
    while (nh < 16 && fgets(line, sizeof line, f)) {
        unsigned long start, end;
        if (sscanf(line, "%lx-%lx", &start, &end) != 2) continue;
        if (start >= prev + 0x3000) {        /* a free gap, one guard page each side */
            unsigned long lo = prev + 0x1000, hi = start - 0x2000;
            unsigned long hint = near < lo ? lo : near > hi ? hi : near;
            long off = (long)(hint - near);
            if (off > -STUB_RANGE && off < STUB_RANGE) hints[nh++] = hint;
        }
        if (end > prev) prev = end;
    }
    fclose(f);                             /* map only after reading: maps changes */
    for (int i = 0; i < nh; i++) {
        void *p = try_stub(hints[i], near);
        if (p) return p;
    }
    return NULL;
}

static push_frame_fn install_detour(void *target, void *hook) {
    unsigned int *t = target;
    unsigned int insn0 = t[0];
    void *stub = map_stub_near((unsigned long)target);
    if (!stub) { TG_LOG(H, TG_WARN, "detour: no stub page in range"); return NULL; }
    unsigned int *s = stub;
    int i = 0;
    push_frame_fn call_orig = (push_frame_fn)(void *)&s[i];
    s[i++] = insn0;
    s[i++] = 0x58000050;                       /* ldr x16,[pc,#8] */
    s[i++] = 0xD61F0200;                       /* br  x16         */
    *(unsigned long *)&s[i] = (unsigned long)target + 4; i += 2;
    unsigned int *veneer = &s[i];
    s[i++] = 0x58000050;
    s[i++] = 0xD61F0200;
    *(unsigned long *)&s[i] = (unsigned long)hook; i += 2;
    mprotect(stub, 0x1000, PROT_READ | PROT_EXEC);
    flush_icache(stub, i * 4);

    long off = (long)((unsigned long)veneer - (unsigned long)target);
    if (off <= -0x8000000L || off >= 0x8000000L) { TG_LOG(H, TG_WARN, "detour: veneer out of range"); munmap(stub, 0x1000); return NULL; }
    unsigned int b = 0x14000000u | ((unsigned int)(off >> 2) & 0x03FFFFFFu);
    unsigned long page = (unsigned long)target & ~0xFFFUL;
    if (mprotect((void *)page, 0x2000, PROT_READ | PROT_WRITE | PROT_EXEC) < 0) {
        TG_LOG(H, TG_WARN, "detour: mprotect failed: %s", strerror(errno));
        return NULL;
    }
    __atomic_store_n(t, b, __ATOMIC_RELEASE);
    flush_icache(target, 4);
    return call_orig;
}

/* Exported: LD_PRELOAD interposition catches calls that go through the PLT;
 * the detour catches the rest. */
/* How long a press takes until the GUI gives the display the page that follows from it, for the log. Only while an app says in TIMES which page
 * that is ("page=", then "pressed=", in microseconds of CLOCK_MONOTONIC). All of it is the UI thread's */
#define TIMES TG_PATH_RUN "/home/times"
static struct { uint32_t page; int64_t pressed, found, copied; } g_press;

static int64_t mono_us(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (int64_t)t.tv_sec * 1000000 + t.tv_nsec / 1000; }

static void press_copied(uint32_t page, int64_t found) {
    char text[256];
    unsigned said;
    long long pressed;
    if (tgc_read(TIMES, text, sizeof text) <= 0 || sscanf(text, "page=%u pressed=%lld", &said, &pressed) != 2) return;
    if (said != page || pressed <= 0 || pressed > found || found - pressed > 10000000) return;
    g_press = (__typeof__(g_press)){ page, pressed, found, mono_us() };
}

static void press_pushed(void) {
    const __typeof__(g_press) p = g_press;
    if (!p.page) return;
    g_press.page = 0;
    const int64_t now = mono_us();
    TG_LOG(H, TG_INFO, "press: page %u: %.1f ms until found, %.1f copied, %.1f until the GUI's picture was given to the display: %.1f in all", p.page,
           (double)(p.found - p.pressed) / 1e3, (double)(p.copied - p.found) / 1e3, (double)(now - p.copied) / 1e3, (double)(now - p.pressed) / 1e3);
}

__attribute__((visibility("default")))
int duss_hal_display_push_frame(void *handle, int plane, void *frame) {
    __atomic_fetch_add(&g_frames, 1, __ATOMIC_RELAXED);
    if (g_gui_plane < 0 && plane >= 0 && plane < 8) {
        g_gui_handle = handle;
        g_gui_plane = plane;
    }
    if (plane == g_gui_plane) __atomic_store_n(&g_gui_last, frame, __ATOMIC_RELAXED);
    if (!g_real_push_frame)   /* preloaded into a process where we were never initialised */
        g_real_push_frame = (push_frame_fn)tg_sym_next("duss_hal_display_push_frame", (const void *)duss_hal_display_push_frame);
    int r = g_real_push_frame ? g_real_push_frame(handle, plane, frame) : 0;
    if (plane == g_gui_plane) press_pushed();
    return r;
}

/* ---- EVIOCGRAB block ------------------------------------------------------ */

__attribute__((visibility("default")))
int ioctl(int fd, int request, ...) {
    va_list ap;
    va_start(ap, request);
    unsigned long arg = va_arg(ap, unsigned long);
    va_end(ap);
    /* only in the initialised dji_glasses: its children may inherit LD_PRELOAD */
    if ((unsigned int)request == (unsigned int)EVIOCGRAB && __atomic_load_n(&g_active, __ATOMIC_RELAXED)) return 0;
    return (int)syscall(__NR_ioctl, fd, request, arg);
}

/* ---- key filter (keyfilter.h) ---------------------------------------------
 * read() and __read_chk() of the whole process come through here (fortified
 * callers use the latter; libewplatform_unity.so imports both). Inactive (one
 * load) in processes where tg_mod_init never ran: dji_glasses' children may
 * inherit LD_PRELOAD. In dji_glasses only reads that return whole input_event
 * records from an evdev node are looked at. */
static kf_state g_kf;
static unsigned long g_kf_dropped;   /* button events kept from the UI, logged per app */
static const unsigned g_kf_codes[] = {
    TG_KEY_BACK_CODE, TG_KEY_OK_CODE, TG_KEY_UP_CODE, TG_KEY_DOWN_CODE, TG_KEY_LEFT_CODE, TG_KEY_RIGHT_CODE,
    TG_MOTION_BACK_CODE, TG_MOTION_UP_CODE, TG_MOTION_DOWN_CODE, TG_MOTION_LEFT_CODE, TG_MOTION_RIGHT_CODE,
    TG_MOTION_CLICK_CODE, TG_MOTION_CCW_CODE, TG_MOTION_CW_CODE,
};

/* Between a receiver's picture and the page that follows it nothing of ours is in front, 1.2 s at most (measured). What is pressed
 * then opened DJI's menu behind the page, which had the arrows of every picture after that. Back is not kept: it calls Home */
#define GAP_MS 1500
static const unsigned g_gap_codes[] = {
    TG_KEY_OK_CODE, TG_KEY_UP_CODE, TG_KEY_DOWN_CODE, TG_KEY_LEFT_CODE, TG_KEY_RIGHT_CODE,
    TG_MOTION_UP_CODE, TG_MOTION_DOWN_CODE, TG_MOTION_LEFT_CODE, TG_MOTION_RIGHT_CODE,
    TG_MOTION_CLICK_CODE, TG_MOTION_CCW_CODE, TG_MOTION_CW_CODE,
};

static int is_evdev(int fd) {
    struct stat st;
    return fstat(fd, &st) == 0 && S_ISCHR(st.st_mode) && major(st.st_rdev) == INPUT_MAJOR &&
           minor(st.st_rdev) >= 64;   /* event0.. ; mice/js have lower minors */
}

static int is_motion_touch(int fd) {
    char name[80] = "";
    return syscall(__NR_ioctl, fd, EVIOCGNAME(sizeof name - 1), name) >= 0 && !strcmp(name, TG_MOTION_TOUCH_DEV);
}

static int has_contact(const struct input_event *ev, size_t n) {
    for (size_t i = 0; i < n; i++)
        if (ev[i].type == EV_ABS && ev[i].code == ABS_MT_TRACKING_ID) return 1;
    return 0;
}

/* the goggles' own: a remote's or the Motion 3's keys never open a panel */
static int is_joystick(int fd) {
    char name[80] = "";
    return syscall(__NR_ioctl, fd, EVIOCGNAME(sizeof name - 1), name) >= 0 && !strcmp(name, EDGE_JOYSTICK);
}


/* worker: the gap begins before the UI gets the buttons */
static void lease_is(int held) {
    if (!held && __atomic_load_n(&g_has_home, __ATOMIC_RELAXED)) __atomic_store_n(&g_gap_until, mono_ms() + GAP_MS, __ATOMIC_RELAXED);
    __atomic_store_n(&g_hidden_now, held, __ATOMIC_RELEASE);
}

static int edge_now(void) {
    if (!WHOLE) return 0;
    const int word = __atomic_load_n(&g_edge_word, __ATOMIC_ACQUIRE);
    return word ? edge_heard(word, __atomic_load_n(&g_edge_at, __ATOMIC_RELAXED), mono_ms()) : 0;
}

static ssize_t ui_read(int fd, void *buf, size_t count) {
    for (;;) {
        ssize_t r = (ssize_t)syscall(__NR_read, fd, buf, count);
        if (r <= 0 || !__atomic_load_n(&g_active, __ATOMIC_RELAXED) ||
            (size_t)r % sizeof(struct input_event) || !is_evdev(fd))
            return r;
        size_t in = (size_t)r / sizeof(struct input_event);
        const int ncodes = (int)(sizeof g_kf_codes / sizeof g_kf_codes[0]);
        /* all buttons behind a popup or a hidden GUI; a shown GUI loses only the lease's keys,
         * and none while it is busy (its menu needs them) */
        const unsigned *drop = g_kf_codes;
        int ndrop = 0;
        if (__atomic_load_n(&g_popup_now, __ATOMIC_RELAXED) ||
            (__atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED) && !__atomic_load_n(&g_alpha_now, __ATOMIC_RELAXED)))
            ndrop = ncodes;
        else if (__atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED) && !__atomic_load_n(&g_ui_busy, __ATOMIC_RELAXED)) {
            drop = g_claim;
            ndrop = __atomic_load_n(&g_nclaim, __ATOMIC_ACQUIRE);
        } else if (!__atomic_load_n(&g_hidden_now, __ATOMIC_ACQUIRE) && mono_ms() < __atomic_load_n(&g_gap_until, __ATOMIC_RELAXED)) {
            drop = g_gap_codes;
            ndrop = (int)(sizeof g_gap_codes / sizeof g_gap_codes[0]);
        }
        const int edge = edge_now();
        if (edge & EDGE_CALM) { drop = g_kf_codes; ndrop = ncodes; }
        /* the console key (LEFT), only where the UI itself would ignore it (see ui_tick) and it is nobody's
         * else: not behind a popup or a hidden GUI, not among a shown GUI's claimed keys (analog's
         * lease shows the GUI and claims only UP) */
        int console = WHOLE && __atomic_load_n(&g_console_key, __ATOMIC_RELAXED) && __atomic_load_n(&g_ui_home, __ATOMIC_RELAXED);
        const int at_home = WHOLE && __atomic_load_n(&g_has_home, __ATOMIC_RELAXED) && __atomic_load_n(&g_ui_home, __ATOMIC_RELAXED);
        unsigned triggers[8];
        int ntriggers = 0;
        if (console && !kf_watched(TG_KEY_LEFT_CODE, drop, ndrop)) {
            triggers[ntriggers++] = TG_KEY_LEFT_CODE;
            triggers[ntriggers++] = TG_MOTION_LEFT_CODE;
        }
        int back = 0;
        if (at_home && !kf_watched(TG_KEY_BACK_CODE, drop, ndrop)) {     /* the same for Back and the home screen */
            triggers[ntriggers++] = TG_KEY_BACK_CODE;
            triggers[ntriggers++] = TG_MOTION_BACK_CODE;
            back = kf_pressed((const struct input_event *)buf, in, &triggers[ntriggers - 2], 2);
        }
        int side = EDGE_NONE;
        if (edge && !ndrop) {
            static const unsigned left[] = { TG_KEY_LEFT_CODE };
            static const unsigned other[] = { TG_KEY_OK_CODE, TG_KEY_BACK_CODE, TG_KEY_UP_CODE, TG_KEY_DOWN_CODE, TG_KEY_RIGHT_CODE };
            if (kf_pressed((const struct input_event *)buf, in, left, 1) && is_joystick(fd)) {
                side = EDGE_LEFT;
                triggers[ntriggers++] = TG_KEY_LEFT_CODE;
            }
            if ((edge & EDGE_DEAF) && kf_pressed((const struct input_event *)buf, in, other, sizeof other / sizeof other[0])) __atomic_store_n(&g_edge_other, 1, __ATOMIC_RELEASE);
        }
        int fired = 0;
        size_t n = kf_filter(&g_kf, (struct input_event *)buf, in, drop, ndrop, g_kf_codes, ncodes, triggers,
                             ntriggers, &fired);
        if (has_contact((struct input_event *)buf, n) && is_motion_touch(fd))
            n = kf_touch(&g_kf, (struct input_event *)buf, n, ndrop == ncodes);
        if (fired && side) {
            if (edge & EDGE_OURS) __atomic_store_n(&g_edge_want, side, __ATOMIC_RELEASE);
            if (back) __atomic_store_n(&g_home_want, HOME_BACK, __ATOMIC_RELEASE);
            worker_wake();
        } else if (fired) {
            if (at_home) __atomic_store_n(&g_home_want, back ? HOME_BACK : HOME_LEFT, __ATOMIC_RELEASE);
            else __atomic_store_n(&g_console_want, 1, __ATOMIC_RELEASE);
            worker_wake();
        }
        if (n < in) __atomic_fetch_add(&g_kf_dropped, in - n, __ATOMIC_RELAXED);
        if (n) return (ssize_t)(n * sizeof(struct input_event));
        /* only filtered keys: a non-blocking reader is told "nothing yet", a
         * blocking one waits for the next events */
        int fl = fcntl(fd, F_GETFL);
        if (fl < 0 || (fl & O_NONBLOCK)) { errno = EAGAIN; return -1; }
    }
}

__attribute__((visibility("default")))
ssize_t read(int fd, void *buf, size_t count) { return ui_read(fd, buf, count); }

__attribute__((visibility("default")))
ssize_t __read_chk(int fd, void *buf, size_t count, size_t buf_size) {
    if (count > buf_size) abort();           /* what bionic's own check does */
    return ui_read(fd, buf, count);
}

/* ---- GUI-hide lease ------------------------------------------------------- */

typedef struct __attribute__((packed)) {
    unsigned char enable, glb_alpha_en, pre_blend, pad0;
    unsigned int glb_alpha_val;
    unsigned char alg, order, pad1[2];
    unsigned int pos;
    int hoffset, voffset;
} gui_blend_t;
typedef int (*blending_set_fn)(void *disp, signed char plane, void *cfg);

/* 1 while an app holds LOCK_EX on `path`; with `what`, a stale file is removed. The overlay's lock
 * is only looked at (NULL): its writer may have opened the file between the look and an unlink,
 * and would then hold a lock on a file no one sees */
static int lock_held(const char *path, const char *what) {
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    int held = flock(fd, LOCK_SH | LOCK_NB) != 0;   /* the owner holds LOCK_EX */
    if (!held) {
        if (what) unlink(path);                      /* stale: owner is gone */
        /* after the unlink: before it, a new owner could lock this very file and lose it */
        flock(fd, LOCK_UN);
        if (what) TG_LOG(H, TG_INFO, "%s: owner gone, request removed", what);
    }
    close(fd);
    return held;
}

/* The lease: -1 when no app holds it, else its GUI alpha (0..255); its keys go to g_claim.
 * A line is "<pid> [alpha=N] [keys=C,C...]"; anything else in it is ignored. */
static int lease_read(void) {
    if (!lock_held(g_hide, "gui_hide")) return -1;
    char b[160] = "";
    int fd = open(g_hide, O_RDONLY | O_CLOEXEC);
    if (fd >= 0) { ssize_t r = pread(fd, b, sizeof b - 1, 0); if (r > 0) b[r] = 0; close(fd); }
    int alpha = 0;
    const char *a = strstr(b, "alpha=");
    if (a) { alpha = atoi(a + 6); if (alpha < 0) alpha = 0; if (alpha > 255) alpha = 255; }
    unsigned claim[MAX_CLAIM];
    int n = 0;
    const char *k = strstr(b, "keys=");
    for (const char *p = k ? k + 5 : NULL; p && *p >= '0' && *p <= '9' && n < MAX_CLAIM;) {
        claim[n++] = (unsigned)strtoul(p, (char **)&p, 10);
        if (*p == ',') p++;
    }
    /* readers take the count first (acquire), so a shrink is published before the codes change */
    if (n != g_nclaim || memcmp(claim, g_claim, (size_t)n * sizeof claim[0])) {
        __atomic_store_n(&g_nclaim, 0, __ATOMIC_RELEASE);
        memcpy(g_claim, claim, sizeof claim);
        __atomic_store_n(&g_nclaim, n, __ATOMIC_RELEASE);
    }
    return alpha;
}

/* ---- popups: an app's frames shown by the UI itself ------------------------ */

static int api_ui_post(void (*fn)(void *), void *arg);

typedef struct { int x, y; } XPoint;
typedef struct { int x1, y1, x2, y2; } XRect;
#define EW_FMT_RGBA 0

static char g_pop[256], g_pop_lock[256], g_pop_off_file[256];
static void *volatile g_root;                /* the UI's root group (CoreRoot) */
static struct {
    void *(*create_bmp)(int fmt, XPoint size, XPoint delay, int frames);
    void *(*lock_bmp)(void *bmp, int frame, XRect area, int rd, int wr);
    void (*unlock_bmp)(void *lock);
    void *(*new_obj)(void *vmt, int dummy);
    void *vmt_res_bmp, *vmt_image, *vmt_group;
    void (*set_bounds)(void *view, XRect r);
    void (*set_bitmap)(void *image, void *bitmap);
    void (*add)(void *group, void *view, int order);
    void (*remove)(void *group, void *view);
    void (*invalidate)(void *group, XRect r);
    void (*set_enabled)(void *view, int on);
} E;
static int g_ew_ok = -1;
/* The mapped frame file of one popup. The worker creates it; popup_remove (UI thread, posted
 * after every apply that uses it) unmaps and frees it. */
typedef struct { tg_popup_hdr *map; size_t len; int fd; dev_t dev; ino_t ino; const uint32_t *screen; } popmap;
static popmap *g_pm;                         /* worker only */
static volatile int g_pop_pending;           /* an apply is queued */
static volatile uint32_t g_pop_have;         /* the frame the bitmap holds (0: none usable) */
/* UI thread only */
static void *g_pop_view, *g_pop_raw, *g_pop_group, *g_pop_parent;
static popmap *g_pop_pm;                     /* the popup the view shows */
static XRect g_pop_at;                       /* where the group is now (root coordinates) */
static long g_slide_at = -1, g_slide_t;      /* the slide-in: monotonic ms of its last round (-1: none), its time so far */
static slide_edge g_slide_edge;               /* where it comes from */
static volatile int g_out_now;               /* worker: the popup that goes is taken away, or an aircraft is armed: no slide */
static void *g_pop_spare;                    /* a bitmap a failed popup left, for the next of its size */
static XPoint g_pop_spare_sz;
static cull_map g_cull;              /* what the shown card hides (UI thread) */
static int g_pop_empty;              /* UI thread: the card is see-through and hides all that is below it: it is shown elsewhere */
/* While the card slides in, a still picture of the screen before it stands in for the UI's views on
 * its way: painting DJI's icons again for every step took 30 to 40 ms of the step's 70. */
static void *g_still_view, *g_still_root;    /* NULL: not shown */
static void *g_still_raw;                    /* its bitmap before it shows; a popup that never showed leaves it for the next */
static XPoint g_still_sz;
static XRect g_still_at;
static popmap *g_still_pm;                   /* the popup it was taken for */
static unsigned long g_still_frames;         /* g_frames when the slide ended */

/* McTutorial::Manager::init() */
__attribute__((visibility("default"))) void _ZN10McTutorial7Manager4initEv(void *self) {
    void (*real)(void *) = (void (*)(void *))tg_sym_next("_ZN10McTutorial7Manager4initEv", (const void *)_ZN10McTutorial7Manager4initEv);
    uint64_t was = tutorial_clear(self, tg_sym_next("_ZN10McTutorial7Manager15runStateMachineEv", (const void *)_ZN10McTutorial7Manager4initEv));
    if (was && H) TG_LOG(H, TG_INFO, "the tutorial's state pointer was 0x%llx before its init: cleared", (unsigned long long)was);
    if (real) real(self);
}

typedef int (*needs_update_fn)(void *root);
__attribute__((visibility("default"))) int CoreRoot__DoesNeedUpdate(void *root) {
    static needs_update_fn real;
    if (!real) real = (needs_update_fn)tg_sym_next("CoreRoot__DoesNeedUpdate", (const void *)CoreRoot__DoesNeedUpdate);
    __atomic_store_n(&g_root, root, __ATOMIC_RELAXED);
    return real ? real(root) : 0;
}

static int ew_load(void) {
    if (g_ew_ok >= 0) return g_ew_ok;
#define S(f, n) (*(void **)&E.f = tg_sym(n))
    g_ew_ok = S(create_bmp, "EwCreateBitmap") && S(lock_bmp, "EwLockBitmap") && S(unlock_bmp, "EwUnlockBitmap") &&
              S(new_obj, "EwNewObjectIndirect") && S(vmt_res_bmp, "__vmt_ResourcesBitmap") &&
              S(vmt_image, "__vmt_ViewsImage") && S(set_bounds, "CoreRectView__OnSetBounds") &&
              S(set_bitmap, "ViewsImage_OnSetBitmap") && S(add, "CoreGroup__Add") &&
              S(remove, "CoreGroup__Remove") && S(invalidate, "CoreGroup__InvalidateArea") &&
              S(vmt_group, "__vmt_CoreGroup");
    E.set_enabled = (void (*)(void *, int))tg_sym("CoreGroup_OnSetEnabled");
#undef S
    if (!g_ew_ok) TG_LOG(H, TG_WARN, "popup: UI symbols missing; popups unavailable");
    return g_ew_ok;
}

/* a ResourcesBitmap around a raw bitmap, as core.menu does for its icons */
static void res_wrap(unsigned char *res, void *raw) {
    unsigned char *rb = raw;
    *(void **)(res + 40) = raw;
    *(int *)(res + 48) = *(int *)(rb + 12);
    *(int *)(res + 52) = *(int *)(rb + 20);
    memcpy(res + 56, rb + 4, 8);
    res[65] = 1;
}

static void popup_ack(int on) {
    char p[300];
    snprintf(p, sizeof p, "%s.shown", g_pop);
    if (!on) { unlink(p); return; }
    int fd = open(p, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd >= 0) close(fd);
}

static void still_drop(void) {
    if (g_still_root) {
        E.remove(g_still_root, g_still_view);     /* the UI's garbage now, its bitmap too */
        E.invalidate(g_still_root, g_still_at);   /* what changed meanwhile */
    }
    g_still_view = g_still_root = NULL;
    g_still_pm = NULL;
}

/* UI thread: a bar that its app has closed, on its way out. It has no app any more and takes no keys; the next popup
 * ends it at once. */
static struct { void *group, *parent; XRect at, home; slide_edge edge; long began, round, t; } g_out;

static void out_end(void) {
    if (!g_out.group) return;
    E.remove(g_out.parent, g_out.group);
    E.invalidate(g_out.parent, g_out.at);
    g_out.group = NULL;
}

/* UI thread, before the popup's first frame: copy the screen where the card will pass. pm->screen is
 * the buffer shown last; only this thread draws the next ones, so it holds still meanwhile. Only the
 * bitmap is made here: the UI frees an object that is in no group at the end of its round. */
static void still_take(void *arg) {
    popmap *pm = arg;
    const tg_popup_hdr *hd = pm->map;
    XPoint sz = { TG_SCREEN_W - hd->x, hd->h }, dl = { 0, 0 };
    if (g_pop_view || g_still_root || g_out.group || ew_load() <= 0) return;     /* one on its way out would be in it */
    if (!g_still_raw || g_still_sz.x != sz.x || g_still_sz.y != sz.y) g_still_raw = E.create_bmp(EW_FMT_RGBA, sz, dl, 1);
    g_still_sz = sz;
    unsigned char *lk = g_still_raw ? E.lock_bmp(g_still_raw, 0, (XRect){ 0, 0, sz.x, sz.y }, 0, 1) : NULL;
    if (!lk) return;
    unsigned char *px = *(unsigned char **)lk;
    int pitch_x = *(int *)(lk + 8), pitch_y = *(int *)(lk + 12);
    int ok = px && pitch_x == 4 && pitch_y >= sz.x * 4;
    for (int y = 0; ok && y < sz.y; y++)
        memcpy(px + (size_t)y * pitch_y, pm->screen + (size_t)(hd->y + y) * TG_SCREEN_W + hd->x, (size_t)sz.x * 4);
    E.unlock_bmp(lk);
    if (ok) g_still_pm = pm;
}

/* UI thread, just before the popup's group is added: the picture below it */
static void still_show(void *root, const popmap *pm) {
    if (g_still_pm != pm) return;
    unsigned char *res = E.new_obj(E.vmt_res_bmp, 0);
    void *view = res ? E.new_obj(E.vmt_image, 0) : NULL;
    if (!view) return;
    res_wrap(res, g_still_raw);
    g_still_raw = NULL;
    g_still_at = (XRect){ pm->map->x, pm->map->y, TG_SCREEN_W, pm->map->y + pm->map->h };
    E.set_bounds(view, g_still_at);
    E.set_bitmap(view, res);
    E.add(root, view, 0);
    g_still_view = view;
    g_still_root = root;
}

/* Along one axis: what the card has left */
static XRect slide_gone(XRect was, XRect r) {
    if (r.x1 < was.x1) return (XRect){ r.x2 > was.x1 ? r.x2 : was.x1, was.y1, was.x2, was.y2 };
    if (r.x1 > was.x1) return (XRect){ was.x1, was.y1, r.x1 < was.x2 ? r.x1 : was.x2, was.y2 };
    if (r.y1 < was.y1) return (XRect){ was.x1, r.y2 > was.y1 ? r.y2 : was.y1, was.x2, was.y2 };
    return (XRect){ was.x1, was.y1, was.x2, r.y1 < was.y2 ? r.y1 : was.y2 };
}

static void slide_to(void *parent, void *group, XRect *at, slide_pos p) {
    const XRect was = *at, r = { p.x, p.y, p.x + was.x2 - was.x1, p.y + was.y2 - was.y1 };
    if (r.x1 == was.x1 && r.y1 == was.y1) return;
    E.set_bounds(group, r);
    *at = r;
    const XRect gone = slide_gone(was, r);
    if (gone.x1 < gone.x2 && gone.y1 < gone.y2) E.invalidate(parent, gone);
    E.invalidate(group, (XRect){ 0, 0, r.x2 - r.x1, r.y2 - r.y1 });
}

static slide_pos slide_pos_of(XRect home, slide_edge e, long t) {
    return slide_in(e, home.x1, home.y1, home.x2 - home.x1, home.y2 - home.y1, TG_SCREEN_W, TG_SCREEN_H, t, TG_LIMIT_POPUP_SLIDE_MS);
}

static int out_step(void) {
    if (!g_out.group) return 0;
    const long now = mono_ms();
    g_out.t = slide_time(g_out.t, now - g_out.round);
    g_out.round = now;
    if (g_out.t >= TG_LIMIT_POPUP_SLIDE_MS || now - g_out.began >= 2 * TG_LIMIT_POPUP_SLIDE_MS) { out_end(); return 1; }     /* a slow UI: not much longer over a picture */
    slide_to(g_out.parent, g_out.group, &g_out.at, slide_pos_of(g_out.home, g_out.edge, TG_LIMIT_POPUP_SLIDE_MS - g_out.t));
    return 1;
}

/* Only over an app's picture, which goes on below it: over DJI's own screen each step would draw its icons again.
 * Not when it is taken away (a hung app, an armed aircraft). 1: it is on its way */
static int out_begin(const popmap *pm) {
    const tg_popup_hdr *hd = pm->map;
    if (__atomic_load_n(&g_out_now, __ATOMIC_RELAXED) || g_slide_at >= 0 || !__atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED) || !__atomic_load_n(&g_alpha_now, __ATOMIC_RELAXED) ||
        !slide_at_edge(hd->x, hd->w, hd->h, TG_SCREEN_W, TG_SCREEN_H)) return 0;
    out_end();
    g_out.group = g_pop_group;
    g_out.parent = g_pop_parent;
    g_out.at = g_out.home = g_pop_at;
    g_out.edge = slide_from(hd->x, hd->y, hd->w, hd->h, TG_SCREEN_W, TG_SCREEN_H);
    g_out.began = g_out.round = mono_ms();
    g_out.t = 0;
    return 1;
}

static void popup_remove(void *arg) {
    popmap *pm = arg;
    if (pm == g_still_pm) still_drop();
    if (pm == g_pop_pm) {
        popup_ack(0);
        if (g_pop_group && g_pop_parent && !out_begin(pm)) {
            E.remove(g_pop_parent, g_pop_group);
            E.invalidate(g_pop_parent, g_pop_at);
        }
        g_slide_at = -1;
        /* the group, the view, its ResourcesBitmap and the bitmap are the UI's garbage now */
        g_pop_group = g_pop_view = g_pop_raw = NULL;
        g_pop_pm = NULL;
        cull_reset(&g_cull, 0, 0);
        g_pop_empty = 0;
        __atomic_store_n(&g_pop_have, 0, __ATOMIC_RELAXED);
    }
    munmap(pm->map, pm->len);
    close(pm->fd);                      /* never emptied: others may have it mapped, too (home_over), and would end with SIGBUS */
    free(pm);
}

/* Copy `a` of the frame straight from the frame file into the bitmap (BGRA in memory on both
 * sides). The lock's pixel pointer is the area's first pixel. With `cull`, note what it hides, strip
 * by strip while the pixels are in the cache. */
static int popup_copy(void *raw, const tg_popup_hdr *hd, tg_popup_rect a, cull_map *cull) {
    XRect area = { a.x0, a.y0, a.x1, a.y1 };
    unsigned char *lk = E.lock_bmp(raw, 0, area, 0, 1);
    if (!lk) return -1;
    unsigned char *px = *(unsigned char **)lk;
    int pitch_x = *(int *)(lk + 8), pitch_y = *(int *)(lk + 12);
    size_t row = (size_t)(a.x1 - a.x0) * 4;
    int ok = px && pitch_x == 4 && pitch_y >= (int)row;
    const uint32_t *src = tg_popup_pixels((tg_popup_hdr *)hd);
    for (int y = a.y0; ok && y < a.y1;) {
        int from = y, to = (y / CULL_TILE + 1) * CULL_TILE;
        for (; y < a.y1 && y < to; y++)
            memcpy(px + (size_t)(y - a.y0) * pitch_y, src + (size_t)y * hd->w + a.x0, row);
        if (cull) cull_scan(cull, src, a.x0, from, a.x1, y);
    }
    E.unlock_bmp(lk);
    return ok ? 0 : -1;
}

static void popup_on_top(void);

/* The card is shown elsewhere. cull.h then takes it for opaque: nothing below it is drawn, and it is copied, not blended */
static int popup_empty(void *raw, const tg_popup_hdr *hd) {
    unsigned char *lk = E.lock_bmp(raw, 0, (XRect){ 0, 0, hd->w, hd->h }, 0, 1);
    if (!lk) return -1;
    unsigned char *px = *(unsigned char **)lk;
    const int pitch_x = *(int *)(lk + 8), pitch_y = *(int *)(lk + 12);
    const int ok = px && pitch_x == 4 && pitch_y >= hd->w * 4;
    for (int y = 0; ok && y < hd->h; y++) memset(px + (size_t)y * pitch_y, 0, (size_t)hd->w * 4);
    E.unlock_bmp(lk);
    if (ok) cull_all(&g_cull, hd->w, hd->h);
    return ok ? 0 : -1;
}

/* UI thread: show the popup's newest frame, copying only what changed since the one the
 * bitmap holds */
static void popup_apply(void *arg) {
    popmap *pm = arg;
    const tg_popup_hdr *hd = pm->map;
    void *root = __atomic_load_n(&g_root, __ATOMIC_RELAXED);
    uint32_t seq = tg_popup_begin(hd);
    const int64_t found = mono_us();
    if (!root || ew_load() <= 0 || !seq) goto out;
    if (g_pop_view && g_pop_pm != pm) goto out;   /* not reached: the old popup's remove runs first */
    tg_popup_rect a = { 0, 0, hd->w, hd->h };
    if (!g_pop_view) {
        out_end();
        XPoint sz = { hd->w, hd->h }, dl = { 0, 0 };
        void *raw = g_pop_spare && g_pop_spare_sz.x == sz.x && g_pop_spare_sz.y == sz.y ? g_pop_spare
                                                                                         : E.create_bmp(EW_FMT_RGBA, sz, dl, 1);
        if (raw == g_pop_spare) g_pop_spare = NULL;
        unsigned char *res = raw ? E.new_obj(E.vmt_res_bmp, 0) : NULL;
        void *view = res ? E.new_obj(E.vmt_image, 0) : NULL;
        void *group = view ? E.new_obj(E.vmt_group, 0) : NULL;
        /* a failure is not retried for this frame (no log line every 20 ms); no ack, so the app
         * goes full screen */
        cull_reset(&g_cull, hd->w, hd->h);
        const char *why = !group ? "no bitmap, view or group" : popup_copy(raw, hd, a, &g_cull) < 0 ? "bitmap not writable" : NULL;
        if (why) {
            TG_LOG(H, TG_WARN, "popup: %s", why);
            if (raw) { g_pop_spare = raw; g_pop_spare_sz = sz; }   /* no call to free one: the next reuses it */
            goto failed;
        }
        res_wrap(res, raw);
        /* off the screen first; slide_step brings it to its place */
        g_slide_edge = slide_from(hd->x, hd->y, hd->w, hd->h, TG_SCREEN_W, TG_SCREEN_H);
        const slide_pos off = slide_pos_of((XRect){ hd->x, hd->y, hd->x + hd->w, hd->y + hd->h }, g_slide_edge, 0);
        XRect r = { off.x, off.y, off.x + hd->w, off.y + hd->h }, local = { 0, 0, hd->w, hd->h };
        E.set_bounds(group, r);
        g_pop_at = r;
        g_slide_at = mono_ms();
        g_slide_t = SLIDE_FRAME_MS;  /* the first paint shows some of the card already */
        E.set_bounds(view, local);
        E.set_bitmap(view, res);
        E.add(group, view, 0);
        /* as the overlay's: an enabled group takes the focus when no view has it (no aircraft type yet), and
         * on close hands it to GlobalDialogLayer, which swallows every button (2026-12-20). The popup's
         * keys come through our filter, not the UI's focus. */
        E.set_enabled(group, 0);
        still_show(root, pm);
        E.add(root, group, 0);
        g_pop_parent = root;
        g_pop_group = group; g_pop_view = view; g_pop_raw = raw; g_pop_pm = pm;
        TG_LOG(H, TG_INFO, "popup shown (%dx%d at %d,%d)", hd->w, hd->h, hd->x, hd->y);
        popup_ack(1);
    } else {
        const int empty = __atomic_load_n(&g_over_now, __ATOMIC_RELAXED), was = g_pop_empty;
        if (empty && was) { __atomic_store_n(&g_pop_have, seq, __ATOMIC_RELAXED); goto out; }      /* nothing of it is seen here */
        if (!empty && !was) a = tg_popup_area(hd, seq, __atomic_load_n(&g_pop_have, __ATOMIC_RELAXED));
        if (was) cull_reset(&g_cull, hd->w, hd->h);
        if ((empty ? popup_empty(g_pop_raw, hd) : popup_copy(g_pop_raw, hd, a, &g_cull)) < 0) goto out;
        g_pop_empty = empty;
        if (empty) {
            __atomic_store_n(&g_pop_have, seq, __ATOMIC_RELAXED);
            popup_on_top();
            E.invalidate(g_pop_parent, (XRect){ 0, 0, TG_SCREEN_W, TG_SCREEN_H });
            goto out;
        }
        if (was) E.invalidate(g_pop_parent, (XRect){ 0, 0, TG_SCREEN_W, TG_SCREEN_H });
    }
    /* torn (the app wrote meanwhile): the next frame is copied whole */
    int whole = tg_popup_end(hd, seq);
    if (!whole) cull_reset(&g_cull, hd->w, hd->h);   /* what was scanned may not be what was copied */
    __atomic_store_n(&g_pop_have, whole ? seq : 0, __ATOMIC_RELAXED);
    popup_on_top();
    XRect dirty = { a.x0, a.y0, a.x1, a.y1 };
    E.invalidate(g_pop_group, dirty);
    if (whole) press_copied(seq, found);
    goto out;
failed:
    __atomic_store_n(&g_pop_have, seq, __ATOMIC_RELAXED);
out:
    __atomic_store_n(&g_pop_pending, 0, __ATOMIC_SEQ_CST);
    /* the worker skipped a frame that came meanwhile; the same frame again would only spin */
    uint32_t newest = tg_popup_begin(hd);
    if (seq && newest && newest != seq) worker_wake();
}

/* UI thread, every round: move a sliding popup; 1 while it moves. Frames copied meanwhile are
 * invalidated in the group's own coordinates, so they stay right wherever the group is. */
static int slide_step(void) {
    /* the card's last step is on the screen: the UI's own views again */
    if (g_still_root && g_slide_at < 0 && __atomic_load_n(&g_frames, __ATOMIC_RELAXED) != g_still_frames) { still_drop(); return 1; }
    if (g_slide_at < 0 || !g_pop_group || !g_pop_pm) return 0;
    long now = mono_ms();
    const tg_popup_hdr *hd = g_pop_pm->map;
    g_slide_t = slide_time(g_slide_t, now - g_slide_at);
    g_slide_at = now;
    slide_to(g_pop_parent, g_pop_group, &g_pop_at, slide_pos_of((XRect){ hd->x, hd->y, hd->x + hd->w, hd->y + hd->h }, g_slide_edge, g_slide_t));
    if (g_pop_at.x1 == hd->x && g_pop_at.y1 == hd->y) {
        g_slide_at = -1;
        g_still_frames = __atomic_load_n(&g_frames, __ATOMIC_RELAXED);
    }
    return 1;
}

/* worker: the frames of a popup file that says they are in video memory. NULL: nobody has handed them over, as after a restart of
 * this UI. The app sees that its popup is not shown, and does it again or makes a file with the frames */
static tg_popup_hdr *popup_video(const tg_popup_hdr *file, const struct stat *st, size_t *len) {
    tg_popup_hdr *m = NULL;
    if (g_popvideo.dev == (uint64_t)st->st_dev && g_popvideo.ino == (uint64_t)st->st_ino) m = tg_popvideo_map(g_popvideo.fd, file, len);
    if (!m) popup_ack(0);
    return m;
}

/* worker: open the frame file of a new popup or overlay (NULL: none, or not a valid one yet) */
static popmap *popup_map(const char *path) {
    int fd = open(path, O_RDWR | O_CLOEXEC);
    struct stat st;
    if (fd < 0) return NULL;
    if (fstat(fd, &st) < 0 || (size_t)st.st_size < sizeof(tg_popup_hdr)) { close(fd); return NULL; }
    tg_popup_hdr *m = mmap(NULL, (size_t)st.st_size, PROT_READ, MAP_SHARED, fd, 0);
    if (m == MAP_FAILED) { close(fd); return NULL; }
    tg_popup_hdr h = *m;             /* magic and placement never change after the app opened it */
    if (!tg_popup_is(h.magic) || h.w <= 0 || h.h <= 0 || h.x < 0 || h.y < 0 ||
        h.x > TG_SCREEN_W - h.w || h.y > TG_SCREEN_H - h.h ||
        sizeof h + (size_t)h.w * h.h * 4 > (size_t)st.st_size) {
        munmap(m, (size_t)st.st_size);
        close(fd);
        return NULL;
    }
    size_t len = (size_t)st.st_size;
    if (h.magic == TG_POPUP_MAGIC_VIDEO) {
        munmap(m, len);
        if (!(m = popup_video(&h, &st, &len))) { close(fd); return NULL; }
    }
    popmap *pm = malloc(sizeof *pm);
    if (!pm) { munmap(m, len); close(fd); return NULL; }
    *pm = (popmap){ m, len, fd, st.st_dev, st.st_ino, NULL };
    return pm;
}

static const uint32_t *last_screen(void);

/* `path` still names the open file */
static int popup_names(const char *path, int fd) {
    struct stat is, named;
    return fstat(fd, &is) == 0 && lstat(path, &named) == 0 && is.st_dev == named.st_dev && is.st_ino == named.st_ino;
}

/* A crashed app leaves its frame in RAM. Only its name goes, never its length: the memory is free once the last one who has it
 * mapped lets go, and nobody loses its pages. A live app holds a lock on it, and popup.lock from before it makes the file: with that in
 * our hand no new one can have taken the name */
static void popup_ram_reclaim(void) {
    static const char ram[] = TG_PATH_RAM_TMP "/" TG_FILE_POPUP_FRAME;
    static int told;
    const int fd = open(ram, O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    if (fd < 0) return;
    const int lock = flock(fd, LOCK_EX | LOCK_NB) == 0 ? open(g_pop_lock, O_RDWR | O_CREAT | O_CLOEXEC, 0644) : -1;
    if (lock >= 0 && flock(lock, LOCK_SH | LOCK_NB) == 0 && popup_names(g_pop_lock, lock)) {
        if (popup_names(ram, fd) && unlink(ram) < 0 && !told++) TG_LOG(H, TG_WARN, "popup: a frame file stays: %s", strerror(errno));
        unlink(g_pop_lock);             /* before it is let go, as in lock_held */
    }
    if (lock >= 0) close(lock);
    close(fd);
}

/* ---- a popup whose app hangs (tg_life.h) ----------------------------------- */

static int ask_menu(const char *line, const char *what);

#define HUNG_COUNT TG_PATH_RAM_TMP "/tinkerglass-hung"     /* RAM: since power-on, also over a restart of this UI */
#define HUNG_STARTS 3
#define HUNG_ENDS_MS 3000

/* A DJI aircraft is armed */
static int life_armed(void) {
    char p[TGC_PATH_MAX], text[512];
    if (access(tgc_join(p, sizeof p, TG_PATH_RUN, "radio/flying"), F_OK) == 0) return 1;
    return tgc_read(tgc_join(p, sizeof p, TG_PATH_RUN, "radio/dji"), text, sizeof text) > 0 && as_number(text, "pid", 0) == getpid() &&
           as_number(text, "armed", -1) == 1;
}

static air_t air_now(void);
static int life_flight(void);        /* a silent page goes after LIFE_QUIET_MS: air_flies */

static int hung_again(void) {
    char text[16] = "";
    if (tgc_read(HUNG_COUNT, text, sizeof text) < 0 && errno != ENOENT) return 0;
    const int n = atoi(text);
    if (n < 0 || n >= HUNG_STARTS) return 0;
    snprintf(text, sizeof text, "%d\n", n + 1);
    return tgc_write_str(HUNG_COUNT, text) >= 0;
}

static int g_home_card;              /* worker: the popup is the home screen's (the only one that asks to be ended), and is shown */
static quiet_t g_quiet;

static int g_pop_off;       /* worker: an app's card was taken off the screen, and the app still has it open */
static int g_home_due;      /* worker: a hung Home is being ended, life_poll starts the next one */
static long g_home_asked;   /* worker: when a Home was asked for last, 0: never */

/* By its record in RAM (mods/home/ui/life.c). Its lock is tried only once, right before a start: a Home that starts
 * while we hold it would take us for another one, and end */
static int home_lives(void) {
    tg_life l;
    const int fd = open(TG_PATH_RAM_TMP "/tinkerglass-home-life", O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    const int known = fd >= 0 && life_at(fd, 0, &l) == 0;
    if (fd >= 0) close(fd);
    return known && life_there(&l);
}

/* worker, every round */
static int g_at_start_over;  /* worker: whether Home comes up by itself after the start is decided */

static void alone_poll(void) {
    static alone_watch w;
    static int given_up;
    const long now = mono_ms();
    if (given_up || now - w.at < ALONE_LOOK_MS || !__atomic_load_n(&g_has_home, __ATOMIC_RELAXED)) return;
    char p[TGC_PATH_MAX], text[512], boot[64];
    if (tgc_read(tgc_join(p, sizeof p, TG_PATH_RUN, "radio/want"), text, sizeof text) < 0) text[0] = 0;
    if (tgc_read("/proc/sys/kernel/random/boot_id", boot, sizeof boot) < 0) boot[0] = 0;
    boot[strcspn(boot, "\n")] = 0;
    const int receiver = alone_wanted(text, boot);
    /* our panels come from Home. Not before the start is decided: a hidden one would come first, and never ask about the aircraft */
    const int needed = receiver || (g_at_start_over && __atomic_load_n(&g_edge_on, __ATOMIC_RELAXED) && air_now() != AIR_NONE);
    if (!alone_look(&w, now, needed && !g_home_due && (!g_home_asked || now - g_home_asked >= ALONE_COMES_MS) && !home_lives())) return;
    long tgd;
    if (tgc_read(tgc_join(p, sizeof p, TG_PATH_RUN, TG_FILE_SESSION), text, sizeof text) < 0) text[0] = 0;
    /* not in rescue, and not beside a Home without a record */
    if (as_whole(text, (int)getpid(), &tgd) != AS_YES || lock_held(tgc_join(p, sizeof p, TG_PATH_RUN, "home/lock"), NULL)) { alone_not_now(&w); return; }
    const int first = access(TG_PATH_RAM_TMP "/tinkerglass-home-life", F_OK) != 0;     /* since power-on: none has ended yet */
    TG_LOG(H, first ? TG_INFO : TG_WARN, "%s, and no home screen lives", receiver ? "a receiver is asked for" : "a DJI aircraft may be there");
    if (!first && !hung_again()) {
        given_up = 1;
        TG_LOG(H, TG_ERROR, "the home screen ended too often since power-on: not started again by itself");
        return;
    }
    ask_menu("home --hidden\n", "the home screen, hidden");
    alone_started(&w);
}

/* worker, every round. held: an app has the popup. 1: it hangs, and counts as closed. Its file is read, never
 * mapped, here: whatever happens to it, this goes on. */
static int life_poll(int held) {
    static int fd = -1, gone, judged;   /* judged: hung, and what follows from it is done */
    static off_t at;
    static dev_t dev;
    static ino_t ino;
    static life_watch w, first;         /* its whole count, and the half of the thread that draws */
    static tg_life ending;              /* told to end; Home starts again when it has */
    static long ending_at;
    static long asleep_ms;              /* over a receiver's picture: the page's program sleeps, for so long */
    static long blank_ms, blank_at;     /* it has the popup, and there is no picture: for so long */
    g_home_card = 0;
    if (ending.pid && (!life_there(&ending) || mono_ms() - ending_at > HUNG_ENDS_MS)) {
        if (life_there(&ending)) TG_LOG(H, TG_ERROR, "popup: %d does not end", (int)ending.pid);
        else if (!__atomic_load_n(&g_has_home, __ATOMIC_RELAXED)) TG_LOG(H, TG_WARN, "popup: ended; no home screen to start");
        else if (hung_again()) ask_menu("home --hidden\n", "the home screen, hidden");
        else TG_LOG(H, TG_ERROR, "popup: the home screen hung too often since power-on: not started again by itself");
        ending.pid = 0;
    }
    g_home_due = ending.pid != 0;
    struct stat st;
    if (fd >= 0 && (!held || stat(g_pop, &st) < 0 || st.st_dev != dev || st.st_ino != ino)) { close(fd); fd = -1; gone = judged = 0; }
    if (!held) { blank_ms = 0; return gone = judged = 0; }
    if (fd < 0) {
        /* one that hangs before its first picture would have every button for good */
        const long since = blank_ms ? mono_ms() - blank_at : 1;
        blank_at = mono_ms();
        blank_ms += since < 0 ? 0 : since > LIFE_ROUND_MS ? LIFE_ROUND_MS : since;
        const int late = blank_ms >= LIFE_SLOW_MS || (blank_ms >= LIFE_QUIET_MS && life_flight());
        if (late && !gone) TG_LOG(H, TG_WARN, "popup: open for %ld ms without a picture: the buttons go on to the UI", blank_ms);
        gone = late;
        tg_popup_hdr h;
        fd = open(g_pop, O_RDONLY | O_CLOEXEC);
        if (fd < 0) return gone;
        if (fstat(fd, &st) < 0 || pread(fd, &h, sizeof h, 0) != (ssize_t)sizeof h || !tg_popup_is(h.magic) ||
            h.w <= 0 || h.h <= 0 || h.w > TG_SCREEN_W || h.h > TG_SCREEN_H) { close(fd); fd = -1; return gone; }   /* not yet */
        gone = 0;
        blank_ms = 0;
        dev = st.st_dev; ino = st.st_ino;
        at = (off_t)tg_popup_life_at(h.w, h.h);
        w = first = (life_watch){ .at = mono_ms() };
    }
    tg_life l;
    if (life_at(fd, at, &l) < 0) return gone;           /* an older app's; or emptied since it was taken off: it stays off */
    const tg_life drawn = life_drawn(l);
    const long before = (long)first.at;
    life_round(&w, &l, mono_ms());
    life_round(&first, &drawn, mono_ms());
    /* a receiver of ours has the screen: its aircraft may be in the air, and nobody knows. A busy page stays, one that sleeps goes */
    int asleep = 0;
    if (first.quiet_ms < LIFE_LOOK_MS || !__atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED)) asleep_ms = 0;
    else {
        life_proc p;
        const int known = life_proc_read(l.pid, &p) == 0;
        asleep = life_asleep(&first, known ? &p : NULL, (long)first.at - before, &asleep_ms);
    }
    const int hung = life_ended(&w, &first);
    g_home_card = l.how == TG_LIFE_END && (!gone || !first.quiet_ms);
    if (!first.quiet_ms) {
        if (gone) TG_LOG(H, TG_INFO, "popup: its app goes on: shown again");
        return gone = judged = 0;
    }
    if (!gone && (hung || asleep || (first.quiet_ms >= LIFE_QUIET_MS && life_flight()))) {
        gone = 1;
        g_home_card = 0;
        TG_LOG(H, TG_WARN, "popup: its app (%d) gave no sign of life for %ld ms: taken off the screen", (int)l.pid, first.quiet_ms);
    }
    if (!hung || judged) return gone;
    judged = 1;                         /* once: refused, it only stays off the screen */
    if (l.how != TG_LIFE_END || l.pid == getpid() || !life_there(&l)) return 1;
    if (kill(l.pid, SIGKILL) < 0) { TG_LOG(H, TG_ERROR, "popup: %d cannot be ended: %s", (int)l.pid, strerror(errno)); return 1; }
    ending = l;
    ending_at = mono_ms();
    return 1;
}

/* ---- the left panel over DJI's picture (edge.h) ----------------------------- */

/* DJI's notifications. The same one again soon, a new number in its text for example, is not a new one */
static void edge_note(const void *note) {
    static int kind = -1, code = -1;    /* UI thread */
    static long at;
    if (!note) return;
    const int k = *(const int32_t *)((const char *)note + EDGE_NOTE_KIND), c = *(const int32_t *)((const char *)note + EDGE_NOTE_CODE);
    const long before = at;
    at = mono_ms();
    if (k == kind && c == code && at - before < EDGE_SAME_MS) return;
    kind = k;
    code = c;
    __atomic_add_fetch(&g_edge_notes, 1, __ATOMIC_RELEASE);
}

#ifndef TG_BASE_SCREEN
#define EDGE_WRAP(name) \
    __attribute__((visibility("default"))) void name(void *self, void *note) { \
        static void (*real)(void *, void *); \
        if (!real) *(void **)&real = tg_sym_next(#name, (const void *)name); \
        if (__atomic_load_n(&g_edge_on, __ATOMIC_RELAXED)) edge_note(note); \
        if (real) real(self, note); \
    }
EDGE_WRAP(DuNotificationViewCapsule_UpdateCaption)
EDGE_WRAP(DuNotificationViewToast_PopUpWithNotification)
#endif

/* What Home counts while it is hidden: how long it has been quiet; -1: there is none */
static long edge_quiet(void) {
    static int fd = -1;
    static life_watch w;
    tg_life l;
    if (fd < 0) fd = open(TG_PATH_RAM_TMP "/tinkerglass-home-life", O_RDONLY | O_NOFOLLOW | O_CLOEXEC);
    if (fd < 0) return -1;
    struct stat st;
    if (fstat(fd, &st) < 0 || !st.st_nlink || life_at(fd, 0, &l) < 0) { close(fd); fd = -1; return -1; }
    return life_there(&l) ? life_round(&w, &l, mono_ms()) : -1;
}

/* The card that an app has open. 0: none yet, not even a first picture */
static int edge_card(uint32_t *answers, int *fits) {
    tg_popup_hdr h;
    tg_life l;
    const int fd = open(g_pop, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const int there = pread(fd, &h, sizeof h, 0) == (ssize_t)sizeof h && tg_popup_is(h.magic) && h.seq && h.w > 0 && h.h > 0 && h.w <= TG_SCREEN_W && h.h <= TG_SCREEN_H;
    *answers = there && life_at(fd, (off_t)tg_popup_life_at(h.w, h.h), &l) == 0 ? l.spare : 0;
    *fits = there && edge_fits(h.x, h.y, h.w, h.h);
    close(fd);
    return there;
}

static void edge_ask(const edge_state *e) {
    char text[96], tmp[] = EDGE_WISH ".new";
    edge_text(e, text, sizeof text);
    if (tgc_write_str(tmp, text) < 0 || rename(tmp, EDGE_WISH) < 0) TG_LOG(H, TG_WARN, "panel: %s: %s", EDGE_WISH, strerror(errno));
}

/* The panel that was open sent the user to DJI's own menu */
static int edge_sent(long now) {
    char text[32];
    return tgc_read(EDGE_THEIRS, text, sizeof text) > 0 && edge_theirs(as_number(text, "until", 0), now);
}

/* The worker, every round. held: an app has a card open. hung: it had one, and life_poll took it off. 1: it is not shown */
static int edge_poll(int held, int hung) {
    if (!WHOLE) return 0;
    static edge_state e;
    static air_t air;
    static long looked;
    static int theirs;
    static uint32_t refused;
    const int on = __atomic_load_n(&g_edge_on, __ATOMIC_RELAXED);
    if (!on && e.phase == EDGE_REST) { __atomic_store_n(&g_edge_word, 0, __ATOMIC_RELEASE); return 0; }
    const long now = mono_ms();
    if (now - looked >= EDGE_AIR_MS) { air = air_now(); theirs = edge_sent(now); looked = now; }
    uint32_t answers = 0;
    int fits = 0;
    const int card = held && edge_card(&answers, &fits), dialog = __atomic_load_n(&g_ui_dialog, __ATOMIC_RELAXED);
    const edge_sees s = {
        .on = on, .view = __atomic_load_n(&g_ui_home, __ATOMIC_RELAXED) && air != AIR_NONE && !theirs, .dialog = dialog,
        .taken = __atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED) || (!dialog && __atomic_load_n(&g_ui_busy, __ATOMIC_RELAXED)) || (card && (!answers || answers != e.seq)),
        .notes = __atomic_load_n(&g_edge_notes, __ATOMIC_ACQUIRE), .quiet_ms = hung ? EDGE_HANGS_MS : edge_quiet(), .held = held, .card = card ? answers : 0,
    };
    edge_does does = edge_round(&e, &s, now);
    if (__atomic_exchange_n(&g_edge_other, 0, __ATOMIC_ACQUIRE) && edge_other(&e, &s) == EDGE_TAKE_BACK) does = EDGE_TAKE_BACK;
    const edge_side side = (edge_side)__atomic_exchange_n(&g_edge_want, EDGE_NONE, __ATOMIC_ACQUIRE);
    if (side && edge_press(&e, side, &s, now) == EDGE_ASK) does = EDGE_ASK;
    else if (side) TG_LOG(H, TG_INFO, "panel: a press is lost, something else came first");
    if (does != EDGE_NOTHING) edge_ask(&e);
    __atomic_store_n(&g_edge_at, now, __ATOMIC_RELAXED);
    __atomic_store_n(&g_edge_word, edge_word(&e, &s, now), __ATOMIC_RELEASE);
    /* a receiver of ours has the screen: its bars are not our business */
    const int armed = air == AIR_ARMED && !__atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED);
    if (!held || edge_shows(&e, on, armed, card, answers, fits)) { refused = 0; return 0; }
    if (!card) return 1;
    if (!refused) TG_LOG(H, TG_INFO, "popup: not shown over DJI's picture (answers %u, wanted %u%s)", answers, e.seq, fits ? "" : ", too big");
    refused = 1;
    return 1;
}

/* worker: the popup lock, and new frames (posted to the UI thread one at a time) */
static void popup_poll(void) {
    static int off_told;
    int held = lock_held(g_pop_lock, "popup");
    if (!held) tg_popvideo_drop(&g_popvideo);       /* it came after the lock was taken; the mapping goes with g_pm */
    tg_popvideo_tidy(&g_popvideo, g_pop);
    int taken = life_poll(held);
    g_pop_off = taken;
    /* before the UI gets the buttons, and until after it has lost them again: no press is acted on twice */
    if (taken && !off_told) {
        off_told = tgc_write_str(g_pop_off_file, "off\n") >= 0;
        if (!off_told) TG_LOG(H, TG_WARN, "%s: %s", g_pop_off_file, strerror(errno));
    }
    if (taken) held = 0;
    if (edge_poll(held, taken)) { held = 0; taken = 1; }      /* not to be seen over DJI's picture: gone at once, without a slide */
    quiet_round(&g_quiet, g_home_card, g_quiet.home && !g_home_card && life_armed(), mono_ms());
    struct stat st;
    /* a mapping of a file that is gone (closed, or replaced by the next app's) ends */
    if (g_pm && (!held || stat(g_pop, &st) < 0 || st.st_dev != g_pm->dev || st.st_ino != g_pm->ino)) {
        __atomic_store_n(&g_out_now, taken || life_armed(), __ATOMIC_RELAXED);
        if (api_ui_post(popup_remove, g_pm) < 0) return;   /* queue full: next round */
        g_pm = NULL;
    }
    if (held != g_popup_now) {
        __atomic_store_n(&g_popup_now, held, __ATOMIC_RELAXED);
        if (!held) {
            unsigned long kept = __atomic_exchange_n(&g_kf_dropped, 0, __ATOMIC_RELAXED);
            TG_LOG(H, TG_INFO, "popup closed (%lu button events kept from the UI)", kept);
        }
    }
    if (!g_pop_off && off_told) { unlink(g_pop_off_file); off_told = 0; }
    if (!held) { popup_ram_reclaim(); return; }
    if (!g_pm) {
        if (!(g_pm = popup_map(g_pop))) return;
        /* the app says when the file is there, and draws meanwhile */
        if (!__atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED) && (g_pm->screen = last_screen())) api_ui_post(still_take, g_pm);
    }
    uint32_t seq = tg_popup_begin(g_pm->map);
    const int over = __atomic_load_n(&g_over_now, __ATOMIC_RELAXED);
    static int was_over;
    if (over != was_over) __atomic_store_n(&g_pop_have, 0, __ATOMIC_RELAXED);        /* the same frame again, empty or whole */
    if (!seq || seq == __atomic_load_n(&g_pop_have, __ATOMIC_RELAXED) ||
        __atomic_load_n(&g_pop_pending, __ATOMIC_ACQUIRE)) return;
    __atomic_store_n(&g_pop_pending, 1, __ATOMIC_RELAXED);
    was_over = over;
    if (api_ui_post(popup_apply, g_pm) < 0) __atomic_store_n(&g_pop_pending, 0, __ATOMIC_RELAXED);
}

/* ---- the overlay card: a mod's always-on picture, no keys ------------------- */

static char g_ovl[256], g_ovl_lock[256];
static popmap *g_om;                         /* worker only */
static volatile int g_ovl_pending;           /* an apply is queued */
static volatile uint32_t g_ovl_have;         /* the frame the bitmap holds (0: none usable) */
/* UI thread only */
static void *g_ovl_group, *g_ovl_parent, *g_ovl_raw, *g_ovl_spare;
static XPoint g_ovl_spare_sz;
static XRect g_ovl_at;

/* where the pills go, it goes: under a hidden GUI, a busy UI or a popup it would cover what takes
 * the keys (analog's lease shows the GUI, so its picture keeps the card) */
static int overlay_blocked(void) {
    return (__atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED) && !__atomic_load_n(&g_alpha_now, __ATOMIC_RELAXED)) ||
           __atomic_load_n(&g_ui_busy, __ATOMIC_RELAXED) || __atomic_load_n(&g_popup_now, __ATOMIC_RELAXED);
}

static void overlay_remove(void *arg) {
    popmap *pm = arg;
    if (g_ovl_group && g_ovl_parent) {
        E.remove(g_ovl_parent, g_ovl_group);   /* the UI's garbage now */
        E.invalidate(g_ovl_parent, g_ovl_at);
    }
    g_ovl_group = g_ovl_parent = g_ovl_raw = NULL;
    __atomic_store_n(&g_ovl_have, 0, __ATOMIC_RELAXED);
    munmap(pm->map, pm->len);
    close(pm->fd);
    free(pm);
}

/* UI thread: show the overlay's newest frame, copying only what changed since the one the bitmap
 * holds. A disabled group, as the pills: never focused, no keys; an open popup restacks above. */
static void overlay_apply(void *arg) {
    popmap *pm = arg;
    const tg_popup_hdr *hd = pm->map;
    void *root = __atomic_load_n(&g_root, __ATOMIC_RELAXED);
    uint32_t seq = tg_popup_begin(hd);
    if (!root || ew_load() <= 0 || !E.set_enabled || !seq) goto out;
    /* the worker queued it while the screen was clear; a menu or popup may have come since */
    if (g_ovl_group && (g_ovl_parent != root || overlay_blocked())) {
        E.remove(g_ovl_parent, g_ovl_group);
        E.invalidate(g_ovl_parent, g_ovl_at);
        g_ovl_group = g_ovl_parent = g_ovl_raw = NULL;
        __atomic_store_n(&g_ovl_have, 0, __ATOMIC_RELAXED);
    }
    if (overlay_blocked()) goto out;
    tg_popup_rect a = { 0, 0, hd->w, hd->h };
    void *raw = g_ovl_raw;
    unsigned char *res = NULL;
    void *view = NULL, *group = NULL;
    XPoint sz = { hd->w, hd->h };
    if (!g_ovl_group) {
        XPoint dl = { 0, 0 };
        raw = g_ovl_spare && g_ovl_spare_sz.x == sz.x && g_ovl_spare_sz.y == sz.y ? g_ovl_spare
                                                                                 : E.create_bmp(EW_FMT_RGBA, sz, dl, 1);
        if (raw == g_ovl_spare) g_ovl_spare = NULL;
        res = raw ? E.new_obj(E.vmt_res_bmp, 0) : NULL;
        view = res ? E.new_obj(E.vmt_image, 0) : NULL;
        group = view ? E.new_obj(E.vmt_group, 0) : NULL;
        if (!group || popup_copy(raw, hd, a, NULL) < 0) {
            TG_LOG(H, TG_WARN, "overlay: %s", group ? "bitmap not writable" : "no bitmap, view or group");
            if (raw) { g_ovl_spare = raw; g_ovl_spare_sz = sz; }
            __atomic_store_n(&g_ovl_have, seq, __ATOMIC_RELAXED);   /* not again for this frame */
            goto out;
        }
    } else {
        a = tg_popup_area(hd, seq, __atomic_load_n(&g_ovl_have, __ATOMIC_RELAXED));
        if (popup_copy(raw, hd, a, NULL) < 0) goto out;
    }
    /* torn (the mod wrote meanwhile): the whole of its newest frame, a few times, before anything is drawn; a card
     * that stays torn is not drawn, and the next frame is copied whole */
    for (int again = 0; !tg_popup_end(hd, seq); again++) {
        a = (tg_popup_rect){ 0, 0, hd->w, hd->h };
        if (again == 3 || !(seq = tg_popup_begin(hd)) || popup_copy(raw, hd, a, NULL) < 0) {
            if (!g_ovl_group) { g_ovl_spare = raw; g_ovl_spare_sz = sz; }
            __atomic_store_n(&g_ovl_have, 0, __ATOMIC_RELAXED);
            goto out;
        }
    }
    if (!g_ovl_group) {
        XRect r = { hd->x, hd->y, hd->x + hd->w, hd->y + hd->h };
        res_wrap(res, raw);
        E.set_bounds(group, r);
        E.set_bounds(view, (XRect){ 0, 0, hd->w, hd->h });
        E.set_bitmap(view, res);
        E.add(group, view, 0);
        E.set_enabled(group, 0);
        E.add(root, group, 0);
        g_ovl_group = group; g_ovl_raw = raw; g_ovl_parent = root; g_ovl_at = r;
        TG_LOG(H, TG_INFO, "overlay shown (%dx%d at %d,%d)", hd->w, hd->h, hd->x, hd->y);
    }
    __atomic_store_n(&g_ovl_have, seq, __ATOMIC_RELAXED);
    E.invalidate(g_ovl_parent, (XRect){ hd->x + a.x0, hd->y + a.y0, hd->x + a.x1, hd->y + a.y1 });
out:
    __atomic_store_n(&g_ovl_pending, 0, __ATOMIC_RELEASE);
}

/* worker: the overlay's lock and new frames. Hidden, the card and its mapping go; shown again,
 * the file is mapped anew and copied whole. */
static void overlay_poll(void) {
    struct stat st;
    int show = lock_held(g_ovl_lock, NULL) && !overlay_blocked();
    if (g_om && (!show || stat(g_ovl, &st) < 0 || st.st_dev != g_om->dev || st.st_ino != g_om->ino)) {
        if (api_ui_post(overlay_remove, g_om) < 0) return;   /* queue full: next round */
        g_om = NULL;
    }
    if (!show) return;
    if (!g_om && !(g_om = popup_map(g_ovl))) return;
    uint32_t seq = tg_popup_begin(g_om->map);
    if (!seq || seq == __atomic_load_n(&g_ovl_have, __ATOMIC_RELAXED) ||
        __atomic_load_n(&g_ovl_pending, __ATOMIC_ACQUIRE)) return;
    __atomic_store_n(&g_ovl_pending, 1, __ATOMIC_RELAXED);
    if (api_ui_post(overlay_apply, g_om) < 0) __atomic_store_n(&g_ovl_pending, 0, __ATOMIC_RELAXED);
}

typedef struct {
    char path[300];
    badge_decl decl;
    struct stat file;
    tg_status status;
} badge_source;

static badge_source g_bsrc[BADGE_SOURCES_MAX];
static int g_nbsrc;
static badge_show g_badge_mode;
/* Ownership passes to the UI until it releases pending; drawn is what actually reached the screen. */
static badge_state g_badge_drawn;
static struct { badge_state state; uint32_t px[TG_STATUS_BADGE_W * TG_STATUS_BADGE_H]; } g_badge_job;
static int g_badge_pending;
static void *g_badge_group, *g_badge_parent, *g_badge_raw;
static void *g_badge_spare;   /* a bitmap a failed construction left: the retry reuses it, not a new one */

static void badge_load(void) {
    static char text[65536];
    char p[300];
    if (!tgc_modules_list(p, sizeof p, TG_FILE_SETTINGS)) snprintf(p, sizeof p, "%s/%s", tgc_current_dir(), TG_FILE_SETTINGS);
    if (tg_status_read(p, text, sizeof text) < 0) return;
    badge_decl decl[BADGE_SOURCES_MAX];
    g_nbsrc = badge_declarations(text, decl);
    for (int i = 0; i < g_nbsrc; i++) {
        const char *id = decl[i].id;
        g_bsrc[i].decl = decl[i];
        snprintf(g_bsrc[i].path, sizeof g_bsrc[i].path, "%s/%s/%s", TG_PATH_RUN,
                 strncmp(id, "core.", 5) ? id : id + 5, decl[i].file);
    }
    TG_LOG(H, TG_INFO, "status badge: pills from %d mod%s", g_nbsrc, g_nbsrc == 1 ? "" : "s");
}

/* ---- DJI's double tap (doubletap.h) ------------------------------------- */

typedef long (*member_fn)(void *self);
static member_fn g_real_vst_toggle, g_real_vlv_toggle;
static void *(*g_vst_instance)(void);
static int (*g_vst_state)(void *);
static volatile int g_tap_allowed = 1;   /* setting double_tap */

/* DJI's own toggles decide open or close by this state, the virtual liveview's too. */
static int realview_open(void) {
    void *v = g_vst_instance && g_vst_state ? g_vst_instance() : NULL;
    return v && (g_vst_state(v) & 1);
}

static volatile int g_cam_want;         /* a page wants DJI's cameras behind it (cameras.h) */
static volatile int g_cam_shown;        /* and is told that it can be over them */
static int g_cam_aside;                 /* atomic: it was tapped away */
static long g_cam_tap;                  /* atomic: when DJI last got a tap; 0: never */

static int tap_passes(void) {
    int aside = __atomic_load_n(&g_cam_aside, __ATOMIC_RELAXED);
    if (cam_tap(__atomic_load_n(&g_cam_want, __ATOMIC_RELAXED), realview_open(), __atomic_load_n(&g_cam_shown, __ATOMIC_RELAXED), &aside)) {
        __atomic_store_n(&g_cam_aside, aside, __ATOMIC_RELAXED);
        TG_LOG(H, TG_INFO, "double tap: the page over the cameras %s", aside ? "makes way" : "comes back");
        return 0;
    }
    if (dt_passes(__atomic_load_n(&g_tap_allowed, __ATOMIC_RELAXED), realview_open())) {
        __atomic_store_n(&g_cam_tap, mono_ms(), __ATOMIC_RELAXED);
        return 1;
    }
    TG_LOG(H, TG_INFO, "double tap ignored (Real View is closed)");
    return 0;
}

static long tap_vst(void *self) { return tap_passes() ? g_real_vst_toggle(self) : 0; }
static long tap_vlv(void *self) { return tap_passes() ? g_real_vlv_toggle(self) : 0; }

static void tap_hook(void) {
    g_vst_instance = (void *(*)(void))tg_sym(DT_SYM_VST_INSTANCE);
    g_vst_state = (int (*)(void *))tg_sym(DT_SYM_VST_STATE);
    dt_slot slots[] = {
        { DT_SYM_VST_TOGGLE, (void *)tap_vst, (void **)&g_real_vst_toggle },
        { DT_SYM_VLV_TOGGLE, (void *)tap_vlv, (void **)&g_real_vlv_toggle },
    };
    dt_patch p = { DT_APP_UTIL, slots, 2, 0 };
    if (!g_vst_instance || !g_vst_state) TG_LOG(H, TG_WARN, "double tap: VstManager not found; setting has no effect");
    else dl_iterate_phdr(dt_patch_cb, &p);
    if (p.patched != 2) TG_LOG(H, TG_WARN, "double tap: %d of 2 hooks in %s", p.patched, DT_APP_UTIL);
}

__attribute__((visibility("default"))) void tg_mod_changed(int what) {
    if (!WHOLE || !(what & TG_CHANGED_CONFIG)) return;      /* the small one has no settings */
    char value[16];
    int allowed = H->cfg_get(NULL, "double_tap", value, sizeof value) < 0 ||
                  (strcmp(value, "0") && strcmp(value, "false") && strcmp(value, "off"));
    if (allowed != g_tap_allowed)   /* one writer: init, then the loader's change thread */
        TG_LOG(H, TG_INFO, "double tap %s Real View", allowed ? "opens" : "no longer opens");
    __atomic_store_n(&g_tap_allowed, allowed, __ATOMIC_RELAXED);
    int key = H->cfg_get(NULL, "console_key", value, sizeof value) > 0 && value[0] == '1';
    __atomic_store_n(&g_console_key, key, __ATOMIC_RELAXED);
    const int panels = H->cfg_get(NULL, "dji_panels", value, sizeof value) > 0 && !strcmp(value, "1");
    __atomic_store_n(&g_edge_on, panels, __ATOMIC_RELAXED);
    char at[TGC_PATH_MAX], home[TGC_PATH_MAX];
    tgc_path(home, sizeof home, tgc_installed(at, sizeof at, "mods/home/bin/home"));
    __atomic_store_n(&g_has_home, access(home, X_OK) == 0, __ATOMIC_RELAXED);
    if (!g_nbsrc) return;
    badge_show mode = badge_show_of(H->cfg_get(NULL, "status_icons", value, sizeof value) >= 0 ? value : NULL);
    __atomic_store_n(&g_badge_mode, mode, __ATOMIC_RELAXED);
}

static const tg_status *badge_status(badge_source *s) {
    if (tg_status_load(s->path, &s->file, &s->status) < 0 || !tg_status_writer_alive(&s->status)) return NULL;
    return &s->status;
}

static int badge_blocked(void) {
    return __atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED) || __atomic_load_n(&g_ui_busy, __ATOMIC_RELAXED) ||
           __atomic_load_n(&g_popup_now, __ATOMIC_RELAXED);
}

static int badge_copy(void *raw) {
    XRect area = { 0, 0, TG_STATUS_BADGE_W, TG_STATUS_BADGE_H };
    unsigned char *lk = E.lock_bmp(raw, 0, area, 0, 1);
    if (!lk) return -1;
    unsigned char *px = *(unsigned char **)lk;
    int pitch_x = *(int *)(lk + 8), pitch_y = *(int *)(lk + 12);
    int ok = px && pitch_x == 4 && pitch_y >= TG_STATUS_BADGE_W * 4;
    for (int y = 0; ok && y < TG_STATUS_BADGE_H; y++)
        memcpy(px + (size_t)y * pitch_y, g_badge_job.px + (size_t)y * TG_STATUS_BADGE_W, TG_STATUS_BADGE_W * 4);
    E.unlock_bmp(lk);
    return ok ? 0 : -1;
}

static void *badge_card(void *root) {
    XPoint sz = { TG_STATUS_BADGE_W, TG_STATUS_BADGE_H }, dl = { 0, 0 };
    XRect area = { 0, 0, TG_STATUS_BADGE_W, TG_STATUS_BADGE_H };
    void *raw = g_badge_spare ? g_badge_spare : E.create_bmp(EW_FMT_RGBA, sz, dl, 1);
    g_badge_spare = NULL;
    unsigned char *res = raw ? E.new_obj(E.vmt_res_bmp, 0) : NULL;
    void *view = res ? E.new_obj(E.vmt_image, 0) : NULL;
    void *group = view ? E.new_obj(E.vmt_group, 0) : NULL;
    if (!group || badge_copy(raw) < 0) { g_badge_spare = raw; return NULL; }
    res_wrap(res, raw);
    XRect r = { TG_STATUS_BADGE_X, TG_STATUS_BADGE_Y, TG_STATUS_BADGE_X + TG_STATUS_BADGE_W,
                TG_STATUS_BADGE_Y + TG_STATUS_BADGE_H };
    E.set_bounds(group, r);
    E.set_bounds(view, area);
    E.set_bitmap(view, res);
    E.add(group, view, 0);
    E.set_enabled(group, 0);
    E.add(root, group, 0);
    g_badge_raw = raw;
    return group;
}

static void badge_apply(void *arg) {
    (void)arg;
    const XRect br = { TG_STATUS_BADGE_X, TG_STATUS_BADGE_Y,
                       TG_STATUS_BADGE_X + TG_STATUS_BADGE_W, TG_STATUS_BADGE_Y + TG_STATUS_BADGE_H };
    void *root = __atomic_load_n(&g_root, __ATOMIC_RELAXED);
    int show = g_badge_job.state.n && !badge_blocked() && __atomic_load_n(&g_badge_mode, __ATOMIC_RELAXED) != BADGE_SHOW_OFF;
    if (g_badge_group && (!show || g_badge_parent != root)) {
        E.remove(g_badge_parent, g_badge_group);
        E.invalidate(g_badge_parent, br);
        g_badge_group = g_badge_raw = g_badge_parent = NULL;
        g_badge_drawn.n = 0;
    }
    int ok = !show;
    if (show && g_badge_group) {
        ok = badge_copy(g_badge_raw) == 0;
        if (ok) E.invalidate(g_badge_parent, br);
    } else if (show && root && ew_load() > 0 && E.set_enabled) {
        g_badge_group = badge_card(root);
        ok = g_badge_group != NULL;
        if (ok) {
            g_badge_parent = root;
            E.invalidate(g_badge_parent, br);
        }
    }
    if (show && ok) g_badge_drawn = g_badge_job.state;
    __atomic_store_n(&g_badge_pending, 0, __ATOMIC_RELEASE);
}

static void badge_sync(int sample) {
    if (!g_nbsrc || __atomic_load_n(&g_badge_pending, __ATOMIC_ACQUIRE)) return;
    badge_show mode = __atomic_load_n(&g_badge_mode, __ATOMIC_RELAXED);
    int hidden = mode == BADGE_SHOW_OFF || badge_blocked();
    if (hidden ? !g_badge_drawn.n : !sample) return;
    badge_state next = {0};
    if (!hidden) {
        if (!__atomic_load_n(&g_root, __ATOMIC_RELAXED)) return;
        badge_state s = {0};
        for (int i = 0; i < g_nbsrc; i++)
            badge_add(&s, g_bsrc[i].decl.glyph, g_bsrc[i].decl.n, badge_status(&g_bsrc[i]), mode);
        next = badge_visible(&s, mode, TG_STATUS_BADGE_W, 0);
    }
    if (badge_same(&next, &g_badge_drawn) && (!next.n || g_badge_parent == __atomic_load_n(&g_root, __ATOMIC_RELAXED))) return;
    g_badge_job.state = next;
    if (next.n) badge_render(g_badge_job.px, TG_STATUS_BADGE_W, TG_STATUS_BADGE_H, BADGE_SHOW_ALL, &next);
    __atomic_store_n(&g_badge_pending, 1, __ATOMIC_RELEASE);
    if (api_ui_post(badge_apply, NULL) < 0) __atomic_store_n(&g_badge_pending, 0, __ATOMIC_RELEASE);
}

/* ---- the UI's state: busy, and its background (UI thread) ------------------
 * The root's layers are found by class: each Embedded Wizard object starts with its class's
 * method table, and those are exported as __vmt_<Class>. Observed on the goggles (home screen,
 * no drone): the OSD layer is hidden while the menu (OK, Right) or the camera panel (Up) shows;
 * the quick bar (Down) appears as a Du* child of the drawer container; DJI's dialogs are on the
 * global dialog layer. Any of these means the UI is busy: it needs its buttons.
 * Home: DJI's own cursor-key handler (DuFPVApplication_onCursorKey, the root's) acts only while
 * the root's Focus is its DuOSDView child; with the menu, a drawer, the quick bar or a dialog
 * open the focus is elsewhere. The console key uses the same gate. */
static struct {
    int (*count_views)(void *);
    void *(*view_at)(void *, int);
    unsigned char (*get_visible)(void *);
    int (*get_opacity)(void *);
    void (*set_opacity)(void *, int);
    void *vmt_osd, *vmt_dialogs, *vmt_drawer, *vmt_bg, *vmt_gripper, *vmt_osdview, *vmt_lens, *vmt_lens_panel, *vmt_lens_gauge;
} U;
static int g_u_ok = -1;
static int readable(const void *p, unsigned long len);
static void *g_ul_root, *g_ul_osd, *g_ul_dialogs, *g_ul_drawer, *g_ul_bg, *g_ul_osdview, *g_ul_lens;
static void *g_ul_gauges[2];         /* the lens card's two halves: DJI shows and hides these, not the layer */
/* CoreGroup's Focus field: DJI's onCursorKey reads the root's focus at this offset */
#define EW_GROUP_FOCUS 0x98
static volatile int g_bg_want;       /* worker: suppress the background (lease with alpha > 0) */

static int ui_load(void) {
    if (g_u_ok >= 0) return g_u_ok;
#define S(f, n) (*(void **)&U.f = tg_sym(n))
    g_u_ok = S(count_views, "CoreGroup_CountViews") && S(view_at, "CoreGroup_GetViewAtIndex") &&
             S(get_visible, "CoreGroup_OnGetVisible") &&
             S(vmt_osd, "__vmt_DuOSDOALayer") && S(vmt_dialogs, "__vmt_DuGlobalDialogsGlobalDialogLayer") &&
             S(vmt_drawer, "__vmt_DuDrawerContainer") && S(vmt_bg, "__vmt_DuBackgroundBackgroundLayer") &&
             S(vmt_gripper, "__vmt_DuThemedControlsDrawerGripper");
    S(vmt_osdview, "__vmt_DuOSDView");
    S(vmt_lens, "__vmt_DuDiopterResidentLayer");
    S(vmt_lens_panel, "__vmt_DuDiopterDiopterPanel");
    S(vmt_lens_gauge, "__vmt_DuDiopterDiopterGauge");
    /* optional: without them the background simply stays */
    if (g_u_ok && !(S(get_opacity, "CoreGroup_OnGetOpacity") && S(set_opacity, "CoreGroup_OnSetOpacity")))
        TG_LOG(H, TG_WARN, "UI layers: no opacity setter; no background suppression");
#undef S
    if (!g_u_ok) TG_LOG(H, TG_WARN, "UI layers: symbols missing; no UI-busy state, no background suppression");
    return g_u_ok;
}

static void *vmt_of(void *obj) { return obj ? *(void **)obj : NULL; }

static void *child_of(void *group, const void *vmt, int nth) {
    for (int i = 0, n = group && vmt ? U.count_views(group) : 0; i < n; i++) {
        void *v = U.view_at(group, i);
        if (vmt_of(v) == vmt && !nth--) return v;
    }
    return NULL;
}

static void ui_find_layers(void *root) {
    g_ul_root = root;
    g_ul_osd = g_ul_dialogs = g_ul_drawer = g_ul_bg = g_ul_osdview = g_ul_lens = NULL;
    int n = U.count_views(root);
    for (int i = 0; i < n; i++) {
        void *v = U.view_at(root, i), *vmt = vmt_of(v);
        if (vmt == U.vmt_osd) g_ul_osd = v;
        else if (vmt == U.vmt_dialogs) g_ul_dialogs = v;
        else if (vmt == U.vmt_drawer) g_ul_drawer = v;
        else if (vmt == U.vmt_bg) g_ul_bg = v;
        else if (vmt && vmt == U.vmt_osdview) g_ul_osdview = v;
        else if (vmt && vmt == U.vmt_lens) g_ul_lens = v;
    }
    void *panel = child_of(g_ul_lens, U.vmt_lens_panel, 0);
    for (int i = 0; i < 2; i++) g_ul_gauges[i] = child_of(panel, U.vmt_lens_gauge, i);
    TG_LOG(H, TG_INFO, "UI layers: osd %s, dialogs %s, drawer %s, background %s, osd view %s, lens card %s", g_ul_osd ? "found" : "missing",
           g_ul_dialogs ? "found" : "missing", g_ul_drawer ? "found" : "missing", g_ul_bg ? "found" : "missing",
           g_ul_osdview ? "found" : "missing", g_ul_gauges[0] && g_ul_gauges[1] ? "found" : "missing");
}

/* A drawer is open when its container holds a Du* view besides the grippers (the Mx* gesture
 * recognizers and Views* decorations are always there). Decisions are cached per class. */
static int drawer_open(void *drawer) {
    static struct { void *vmt; int content; } seen[16];
    static int nseen;
    int n = U.count_views(drawer);
    for (int i = 0; i < n; i++) {
        void *vmt = vmt_of(U.view_at(drawer, i));
        if (vmt == U.vmt_gripper) continue;
        int k = 0;
        while (k < nseen && seen[k].vmt != vmt) k++;
        if (k == nseen) {
            Dl_info di;
            int content = dladdr(vmt, &di) && di.dli_sname && strncmp(di.dli_sname, "__vmt_Du", 8) == 0;
            if (nseen < 16) { seen[nseen].vmt = vmt; seen[nseen].content = content; nseen++; }
            if (content) return 1;
            continue;
        }
        if (seen[k].content) return 1;
    }
    return 0;
}

/* The background is suppressed through its opacity, never its visibility. DJI's UI reads the
 * layer's visibility back as state: hiding it moved the UI's key focus to the background layer
 * (observed: "FocusChanged ... DuBackground::BackgroundLayer" at every suppress and restore), and
 * after one session the UI drew an empty GUI and ignored BACK and OK until it was restarted.
 * Opacity only changes how the layer is drawn (bgsupp.h keeps the UI's own value). */
static bg_supp g_bgs;
static int bg_get_opacity(void *ctx) { return U.get_opacity(ctx); }
static void bg_set_opacity(void *ctx, int v) { U.set_opacity(ctx, v); }

/* every round of the UI's loop: the busy state, and the background's suppression */
static void ui_tick(void) {
    static unsigned round;
    if (++round % 3) return;
    void *root = __atomic_load_n(&g_root, __ATOMIC_RELAXED);
    if (!root || ui_load() <= 0) return;
    if (root != g_ul_root) ui_find_layers(root);
    int busy = (g_ul_osd && !U.get_visible(g_ul_osd)) || (g_ul_dialogs && U.get_visible(g_ul_dialogs)) ||
               (g_ul_drawer && drawer_open(g_ul_drawer));
    __atomic_store_n(&g_ui_dialog, g_ul_dialogs && U.get_visible(g_ul_dialogs), __ATOMIC_RELAXED);
    __atomic_store_n(&g_ui_busy, busy, __ATOMIC_RELAXED);
    int home = g_ul_osdview && *(void **)((char *)root + EW_GROUP_FOCUS) == g_ul_osdview;
    __atomic_store_n(&g_ui_home, home, __ATOMIC_RELAXED);
    if (!g_ul_bg || !U.get_opacity || !U.set_opacity) return;
    int was = g_bgs.suppressed;
    bgsupp_tick(&g_bgs, __atomic_load_n(&g_bg_want, __ATOMIC_RELAXED), g_ul_bg, bg_get_opacity, bg_set_opacity);
    if (was != g_bgs.suppressed)
        TG_LOG(H, TG_INFO, "background %s (opacity %d)", g_bgs.suppressed ? "suppressed" : "restored", g_bgs.saved);
}

/* ---- what the popup hides is not drawn (cull.h) ----------------------------- */

static const char *class_name(void *view) {
    Dl_info di;
    void *vmt = vmt_of(view);
    return vmt && dladdr(vmt, &di) && di.dli_sname ? di.dli_sname : "?";
}

static lens_place place_of(void *root, const void *view, const void *skip) {
    const lens_views v = { U.count_views, U.view_at };
    return ui_load() > 0 && root ? lens_find(&v, root, view, skip) : (lens_place){ -1, 0, 0, NULL };
}

static void restack_top(void *root, void *view) {
    static void (*top)(void *, void *);
    if (!top) top = (void (*)(void *, void *))tg_sym("CoreGroup__RestackTop");
    if (top) top(root, view);
}

/* Above everything of DJI's but the lens card (lens_tick raises that) */
static void popup_on_top(void) {
    static lens_memo memo;
    if (ui_load() <= 0) { restack_top(g_pop_parent, g_pop_group); return; }
    if (!lens_raise_popup(&memo, g_pop_group, place_of(g_pop_parent, g_pop_group, g_ul_lens))) return;
    restack_top(g_pop_parent, g_pop_group);
    lens_place p = place_of(g_pop_parent, g_pop_group, g_ul_lens);
    memo = (lens_memo){ g_pop_group, p.nearest, p.above };
    if (p.above) TG_LOG(H, TG_WARN, "popup: %d views stay above it, the nearest %s", p.above, class_name(p.nearest));
}

/* ---- DJI's lens card (lens.h) ------------------------------------------------ */

static volatile int g_lens;          /* LENS_*: UI thread and worker */
static int g_lens_drawn;             /* UI thread: drawn with only the card since that began */
static unsigned long g_lens_frames;  /* g_frames then */

static int gui_is_hidden(void) {
    return __atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED) && !__atomic_load_n(&g_alpha_now, __ATOMIC_RELAXED);
}

/* A mod's setting may keep the card away through the layer's opacity */
static int lens_card(void *root) {
    if (!root || root != g_ul_root || !g_ul_gauges[0] || !g_ul_gauges[1]) return 0;
    return (U.get_visible(g_ul_gauges[0]) || U.get_visible(g_ul_gauges[1])) && (!U.get_opacity || U.get_opacity(g_ul_lens) > 0);
}

static int g_lens_early = 1;         /* UI thread: DJI's first values are no turn of a knob, the card is not drawn */

/* UI thread, every round; 1: something has to be drawn */
static int lens_tick(void) {
    static int was_card;
    static long first = -1;
    void *root = __atomic_load_n(&g_root, __ATOMIC_RELAXED);
    int moved = 0;
    if (g_lens_early) {
        if (first < 0 && __atomic_load_n(&g_frames, __ATOMIC_RELAXED)) first = mono_ms();
        if (!lens_early(first, mono_ms())) {
            g_lens_early = 0;
            if (lens_card(root) && ew_load() > 0) {
                E.invalidate(root, (XRect){ 0, 0, TG_SCREEN_W, TG_SCREEN_H });
                moved = 1;
            }
        }
    }
    const int card = !g_lens_early && lens_card(root);
    if (card) {
        lens_place p = place_of(root, g_ul_lens, NULL);
        if (p.above) {
            restack_top(root, g_ul_lens);
            const int raised = place_of(root, g_ul_lens, NULL).above < p.above;
            moved |= raised;
            if (raised) TG_LOG(H, TG_INFO, "lens card raised above %d views, the nearest %s", p.above, class_name(p.nearest));
        }
    }
    int state = __atomic_load_n(&g_lens, __ATOMIC_ACQUIRE);
    const int pushed = g_lens_drawn && __atomic_load_n(&g_frames, __ATOMIC_RELAXED) != g_lens_frames;
    const int next = lens_ui(state, gui_is_hidden(), card, pushed);
    if (card != was_card) TG_LOG(H, TG_INFO, "lens card %s%s", card ? "shows" : "gone", gui_is_hidden() ? " (hidden GUI)" : "");
    was_card = card;
    if (next == state || !root || (lens_redraw(state, next) && ew_load() <= 0)) return moved;
    /* lost to the worker: the next round looks again */
    if (!__atomic_compare_exchange_n(&g_lens, &state, next, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) return 1;
    if (next == LENS_READY || next == LENS_LEAVE) worker_wake();
    if (!lens_redraw(state, next)) return moved;
    g_lens_drawn = 0;
    E.invalidate(root, (XRect){ 0, 0, TG_SCREEN_W, TG_SCREEN_H });
    return 1;
}

static void *g_lens_canvas;          /* the canvas of an update that draws only the lens card */
static int g_in_lens;

/* Draw's clip is on the canvas and already cut to the view. A view that draws into a buffer of its
 * own has another canvas, where the card's place means nothing. */
static void *g_cull_canvas;          /* the canvas of the update under way, NULL: draw everything */
static int g_cull_still;             /* the still picture is right below the card */
static void *g_cull_end;             /* the lens layer, if it lies above the card: nothing is hidden from there on */

static int cull_view(void *self, void *canvas, XRect clip, int opacity) {
    if (g_lens_canvas && canvas == g_lens_canvas) return self != g_ul_root && self != g_ul_lens && !g_in_lens;
    if (g_lens_early && self && self == g_ul_lens) return 1;
    if (!g_pop_group) return 0;
    if (self == g_pop_parent) {      /* each update starts here: the card hides only what is below it */
        const lens_place p = place_of(self, g_pop_group, g_ul_lens);
        g_cull_canvas = p.at >= 0 && !p.above && opacity == 255 ? canvas : NULL;
        g_cull_end = p.skipped ? g_ul_lens : NULL;
        g_cull_still = g_cull_canvas && g_still_root == self && p.at > 0 && U.view_at(self, p.at - 1) == g_still_view;
        return 0;
    }
    if (g_cull_end && self == g_cull_end) g_cull_canvas = NULL;
    if (!g_cull_canvas || canvas != g_cull_canvas || self == g_pop_group || self == g_pop_view || self == g_still_view) return 0;
    if (g_cull_still && clip.x1 >= g_still_at.x1 && clip.y1 >= g_still_at.y1 && clip.x2 <= g_still_at.x2 && clip.y2 <= g_still_at.y2)
        return 1;
    return cull_hides(&g_cull, g_pop_at.x1, g_pop_at.y1, clip.x1, clip.y1, clip.x2, clip.y2);
}

typedef void (*draw_fn)(void *, void *, XRect, XPoint, int, int);
#define CULLED(name) \
    __attribute__((visibility("default"))) void name(void *self, void *canvas, XRect clip, XPoint at, int opacity, int blend) { \
        static draw_fn real; \
        if (!real) real = (draw_fn)tg_sym_next(#name, (const void *)name); \
        if (real && !cull_view(self, canvas, clip, opacity)) real(self, canvas, clip, at, opacity, blend); \
    }

/* The root clears what it draws to transparent first, so without its other views only the lens card is left */
__attribute__((visibility("default"))) void CoreGroup_Draw(void *self, void *canvas, XRect clip, XPoint at, int opacity, int blend) {
    static draw_fn real;
    if (!real) real = (draw_fn)tg_sym_next("CoreGroup_Draw", (const void *)CoreGroup_Draw);
    if (!real) return;
    const int root = self && self == g_ul_root;
    if (root && lens_only(__atomic_load_n(&g_lens, __ATOMIC_RELAXED))) {
        g_lens_canvas = canvas;
        if (!g_lens_drawn) g_lens_frames = __atomic_load_n(&g_frames, __ATOMIC_RELAXED);
        g_lens_drawn = 1;
    }
    const int lens = g_lens_canvas && canvas == g_lens_canvas && self == g_ul_lens;
    if (lens) g_in_lens = 1;
    if (!cull_view(self, canvas, clip, opacity)) real(self, canvas, clip, at, opacity, blend);
    if (lens) g_in_lens = 0;
    if (root) g_lens_canvas = NULL;
}

static void draw_part(draw_fn real, void *self, void *canvas, XRect clip, XPoint at, int blend, XRect part) {
    if (part.x1 < clip.x1) part.x1 = clip.x1;
    if (part.y1 < clip.y1) part.y1 = clip.y1;
    if (part.x2 > clip.x2) part.x2 = clip.x2;
    if (part.y2 > clip.y2) part.y2 = clip.y2;
    if (part.x1 < part.x2 && part.y1 < part.y2) real(self, canvas, part, at, 255, blend);
}

/* The card and the still picture, which hides everything below it: copied where nothing shows through, the still
 * picture only where the card does not cover it. */
__attribute__((visibility("default"))) void ViewsImage_Draw(void *self, void *canvas, XRect clip, XPoint at, int opacity, int blend) {
    static draw_fn real;
    if (!real) real = (draw_fn)tg_sym_next("ViewsImage_Draw", (const void *)ViewsImage_Draw);
    if (!real || cull_view(self, canvas, clip, opacity)) return;
    int card = self == g_pop_view, still = self == g_still_view, y0 = 0, y1 = 0;
    if ((!card && !still) || opacity != 255 || !g_cull_canvas || canvas != g_cull_canvas) {
        real(self, canvas, clip, at, opacity, still ? 0 : blend);
        return;
    }
    const XRect c = g_pop_at;
    if (cull_band(&g_cull, &y0, &y1)) { y0 += c.y1; y1 += c.y1; }
    else y0 = y1 = c.y2;
    draw_part(real, self, canvas, clip, at, card ? blend : 0, (XRect){ clip.x1, clip.y1, clip.x2, y0 });
    if (card) draw_part(real, self, canvas, clip, at, 0, (XRect){ clip.x1, y0, clip.x2, y1 });
    else {
        draw_part(real, self, canvas, clip, at, 0, (XRect){ clip.x1, y0, c.x1, y1 });
        draw_part(real, self, canvas, clip, at, 0, (XRect){ c.x2, y0, clip.x2, y1 });
    }
    draw_part(real, self, canvas, clip, at, card ? blend : 0, (XRect){ clip.x1, y1, clip.x2, clip.y2 });
}

CULLED(ViewsFrame_Draw)
CULLED(ViewsText_Draw)

/* ---- screenshot ----------------------------------------------------------- */

/* 1 if [p, p+len) lies inside one readable mapping of this process. */
static int readable(const void *p, unsigned long len) {
    unsigned long a = (unsigned long)p;
    if (a < 4096) return 0;
    FILE *f = fopen("/proc/self/maps", "re");
    if (!f) return 0;
    char line[512];
    int ok = 0;
    while (!ok && fgets(line, sizeof line, f)) {
        unsigned long start, end;
        char perms[8];
        if (sscanf(line, "%lx-%lx %7s", &start, &end, perms) == 3 && perms[0] == 'r' && a >= start && a + len <= end) ok = 1;
    }
    fclose(f);
    return ok;
}

/* Index of the framebuffer whose address appears in the first `words`
 * pointer-sized fields at p, or -1. */
static int match_fb(const void *p, int words, void *fbs[], int n, int *at) {
    if (!p || !readable(p, (unsigned long)words * sizeof(void *))) return -1;
    const unsigned long *w = p;
    for (int k = 0; k < words; k++)
        for (int i = 0; i < n; i++) {
            unsigned long s = (unsigned long)fbs[i];
            if (w[k] >= s && w[k] < s + (unsigned long)FRAME_SIZE) { *at = k * (int)sizeof(void *); return i; }
        }
    return -1;
}

static int g_logged_pick;

/* The framebuffer the GUI pushed last: its descriptor (or the memory object at
 * +0x20, as in the decoder's descriptors) holds the mapped address. Falls back
 * to the first non-empty buffer, which may be one frame old. */
static int last_buffer(const void *desc, void *fbs[], int n, int *at, const char **how) {
    int idx = match_fb(desc, 0x330 / (int)sizeof(void *), fbs, n, at);
    *how = "descriptor";
    if (idx < 0 && desc && readable((const char *)desc + 0x20, sizeof(void *))) {
        idx = match_fb(*(void *const *)((const char *)desc + 0x20), 32, fbs, n, at);
        *how = "memory object";
    }
    return idx;
}

static int pick_buffer(void *fbs[], int n) {
    const void *desc = __atomic_load_n(&g_gui_last, __ATOMIC_RELAXED);
    int at = -1;
    const char *how;
    int idx = last_buffer(desc, fbs, n, &at, &how);
    if (idx >= 0) {
        if (!g_logged_pick++) TG_LOG(H, TG_INFO, "screencap: last pushed buffer found via the %s (+0x%x)", how, at);
        return idx;
    }
    if (!g_logged_pick++) {
        const unsigned long *d = desc && readable(desc, 64) ? desc : NULL;
        TG_LOG(H, TG_WARN, "screencap: pushed buffer unknown (desc %p: %lx %lx %lx %lx %lx %lx %lx %lx; fbs %p %p)",
               desc, d ? d[0] : 0, d ? d[1] : 0, d ? d[2] : 0, d ? d[3] : 0, d ? d[4] : 0, d ? d[5] : 0,
               d ? d[6] : 0, d ? d[7] : 0, fbs[0], n > 1 ? fbs[1] : NULL);
    }
    for (int i = 0; i < n; i++) {          /* fallback: the first non-empty buffer */
        const unsigned long *p = fbs[i];
        int blank = 1;
        for (int k = 0; k < 64 && blank; k++) blank = !p[k];
        if (!blank) return i;
    }
    return 0;
}

static int find_framebuffers(void *fbs[MAX_FRAMEBUFFERS]) {
    FILE *f = fopen("/proc/self/maps", "re");
    if (!f) return 0;
    char line[512];
    int n = 0;
    while (n < MAX_FRAMEBUFFERS && fgets(line, sizeof line, f)) {
        if (!strstr(line, "dmabuf")) continue;
        unsigned long start, end;
        if (sscanf(line, "%lx-%lx", &start, &end) == 2 && (long)(end - start) == FRAME_SIZE) fbs[n++] = (void *)start;
    }
    fclose(f);
    return n;
}

/* worker: the pixels the GUI shows, or NULL when that is not certain */
static const uint32_t *last_screen(void) {
    const void *desc = __atomic_load_n(&g_gui_last, __ATOMIC_RELAXED);
    void *fbs[MAX_FRAMEBUFFERS];
    const char *how;
    int at, n = desc ? find_framebuffers(fbs) : 0, idx = n ? last_buffer(desc, fbs, n, &at, &how) : -1;
    return idx >= 0 ? fbs[idx] : NULL;
}

/* Scale from the request file: 1, 2 or 4 (anything else: 1). */
static int read_scale(void) {
    char buf[16] = "";
    int fd = open(g_req, O_RDONLY | O_CLOEXEC);
    if (fd >= 0) { ssize_t r = read(fd, buf, sizeof buf - 1); if (r > 0) buf[r] = 0; close(fd); }
    int s = atoi(buf);
    static const int ok[] = TG_LIMIT_SCREENCAP_SCALES;
    for (int i = 0; i < TG_LIMIT_SCREENCAP_SCALES_COUNT; i++) if (s == ok[i]) return s;
    return 1;
}

static int write_all(int fd, const void *p, long len) {
    long done = 0;
    while (done < len) {
        ssize_t w = write(fd, (const char *)p + done, (size_t)(len - done));
        if (w <= 0) return -1;
        done += w;
    }
    return 0;
}

/* Box-filter `scale` source rows into one output row. The scanout buffer may
 * be uncached: copy the rows with memcpy (burst reads) before averaging. */
static void downscale_row(const unsigned char *src, unsigned char *rows, unsigned char *out, int scale) {
    const int W = TG_SCREEN_W, ow = W / scale, n = scale * scale;
    memcpy(rows, src, (size_t)W * 4 * (size_t)scale);
    for (int x = 0; x < ow; x++)
        for (int c = 0; c < 4; c++) {
            unsigned sum = 0;
            for (int dy = 0; dy < scale; dy++)
                for (int dx = 0; dx < scale; dx++) sum += rows[((size_t)dy * W + (size_t)(x * scale + dx)) * 4 + (size_t)c];
            out[(size_t)x * 4 + (size_t)c] = (unsigned char)(sum / (unsigned)n);
        }
}

/* A capture that can't be honest gets a reason in screencap.bgra.err instead. */
static void screencap_refuse(const char *why) {
    char err[310];
    snprintf(err, sizeof err, "%s.err", g_cap);
    int fd = open(err, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd >= 0) { (void)!write(fd, why, strlen(why)); close(fd); }
    TG_LOG(H, TG_WARN, "screencap: %s", why);
}

static void screencap(int scale) {
    /* no GUI frame since this UI started: any buffer would be a stale picture (an
     * old screen while the display is dark) */
    if (!__atomic_load_n(&g_gui_last, __ATOMIC_RELAXED)) {
        screencap_refuse("the UI has not drawn a frame since it started (screens off, or another app holds the display)");
        return;
    }
    void *fbs[MAX_FRAMEBUFFERS];
    int n = find_framebuffers(fbs);
    if (!n) { screencap_refuse("no framebuffer"); return; }
    int idx = pick_buffer(fbs, n);
    char tmp[300];
    snprintf(tmp, sizeof tmp, "%s.tmp", g_cap);
    int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) { TG_LOG(H, TG_WARN, "screencap: %s", strerror(errno)); return; }
    int rc = 0;
    if (scale == 1) {
        rc = write_all(fd, fbs[idx], FRAME_SIZE);
    } else {
        const int ow = TG_SCREEN_W / scale, oh = TG_SCREEN_H / scale;
        unsigned char *rows = malloc((size_t)TG_SCREEN_W * 4 * (size_t)scale);
        unsigned char *out = malloc((size_t)ow * 4);
        if (!rows || !out) rc = -1;
        for (int y = 0; !rc && y < oh; y++) {
            downscale_row((const unsigned char *)fbs[idx] + (size_t)y * scale * TG_SCREEN_W * 4, rows, out, scale);
            rc = write_all(fd, out, (long)ow * 4);
        }
        free(rows);
        free(out);
    }
    close(fd);
    /* no log line on success: the web remote asks about once a second */
    if (rc != 0 || rename(tmp, g_cap) != 0) {
        TG_LOG(H, TG_WARN, "screencap failed");
        unlink(tmp);
    }
}

/* The GUI layer's place now. Without the display's own word (N3's policy may refuse it) the one from power-on. */
#define PLACE_POLL_MS 200
static void planes_text(char *text, size_t size) {
    size_t got = 0;
    ssize_t r;
    int fd = open("/proc/display/plane", O_RDONLY | O_CLOEXEC);
    while (fd >= 0 && got < size - 1 && (r = read(fd, text + got, size - 1 - got)) > 0) got += (size_t)r;
    if (fd >= 0) close(fd);
    text[got] = 0;
}

static int gui_place(int plane) {
    char text[4096];
    planes_text(text, sizeof text);
    return gui_order(text, plane);
}

/* ---- worker thread: lease + requests, every 20 ms or when woken ------------ */

/* Until the next round: woken by the console key and a frame left over (g_wake), and by tg_ui's
 * datagrams (a button sound, a new popup frame). Files and locks still wait for the 20 ms. */
static void worker_wait(int sound_fd, int ms) {
    struct pollfd p[2] = { { g_wake, POLLIN, 0 }, { sound_fd, POLLIN, 0 } };
    if (poll(p, 2, ms) < 0 || ((p[0].revents | p[1].revents) & ~POLLIN)) {
        struct timespec ts = { ms / 1000, (ms % 1000) * 1000000L };
        nanosleep(&ts, NULL);
        return;
    }
    uint64_t n;
    if (p[0].revents) (void)!read(g_wake, &n, sizeof n);
}

/* A press on the goggles: core.menu starts it with TG_LAUNCHED_BY=menu, as a tap */
static int ask_menu(const char *line, const char *what) {
    char prefix[300], path[TG_REQUEST_PATH];
    snprintf(prefix, sizeof prefix, "%s/%s", TG_PATH_RUN, TG_FILE_LAUNCH);
    const int r = tg_request_put(prefix, "display", line, strlen(line), path, sizeof path);
    if (r < 0) TG_LOG(H, TG_WARN, "%s: no launch request: %s", what, strerror(errno));
    else if (!strncmp(line, "home", 4)) g_home_asked = mono_ms();
    if (r >= 0) TG_LOG(H, TG_INFO, "%s requested", what);
    return r;
}

#define AT_START_POLL_MS 100
#define AT_START_FILE "display/at_start"     /* the session that had its look: as_mark() */
#define DJI_LINK_FILE "radio/dji"            /* mods/home/preload/dji.c; without Home djinote.c */

static void run_file(const char *name, char *text, size_t n) {
    char p[TGC_PATH_MAX];
    tgc_join(p, sizeof p, TG_PATH_RUN, name);
    if (tgc_read(p, text, n) < 0) text[0] = 0;
}

/* Its writer is a thread of this process, which can hang alone: an old word may warn, never clear */
static void dji_file(char *text, size_t n) {
    run_file(DJI_LINK_FILE, text, n);
    (void)tg_dji_weigh(text, tg_dji_now_ms());
}

/* Without a receiver of ours: then the picture below is DJI's */
static air_t air_now(void) {
    char p[TGC_PATH_MAX], dji[512], answered[128], boot[64];
    dji_file(dji, sizeof dji);
    run_file("radio/answered", answered, sizeof answered);
    if (tgc_read("/proc/sys/kernel/random/boot_id", boot, sizeof boot) < 0) boot[0] = 0;
    boot[strcspn(boot, "\n")] = 0;
    return air_of(dji, answered, boot, (int)getpid(), access(tgc_join(p, sizeof p, TG_PATH_RUN, "radio/flying"), F_OK) == 0);
}

/* The same for what only covers it */
static air_over_t air_over_now(void) {
    char p[TGC_PATH_MAX], dji[512], answered[128], boot[64];
    run_file(DJI_LINK_FILE, dji, sizeof dji);
    const int64_t up = tg_dji_now_ms();
    const int fresh = tg_dji_weigh(dji, up);
    run_file("radio/answered", answered, sizeof answered);
    if (tgc_read("/proc/sys/kernel/random/boot_id", boot, sizeof boot) < 0) boot[0] = 0;
    boot[strcspn(boot, "\n")] = 0;
    return air_over(dji, answered, boot, (int)getpid(), access(tgc_join(p, sizeof p, TG_PATH_RUN, "radio/flying"), F_OK) == 0, fresh, up > AIR_SILENT_MS);
}

static int life_flight(void) {
    char dji[512], boot[64];
    dji_file(dji, sizeof dji);
    if (tgc_read("/proc/sys/kernel/random/boot_id", boot, sizeof boot) < 0) boot[0] = 0;
    boot[strcspn(boot, "\n")] = 0;
    return air_flies(air_now(), dji, boot);
}

/* ---- DJI's cameras behind a page (cameras.h) ----------------------------- */

#define CAMERAS_FILE "display/cameras"
#define CAMERAS_WANT "display/cameras.want"
#define CAMERAS_WHY  "display/cameras.why"     /* wanted, and not there: cam_why_not(). For the page */
#define CAMERAS_FULL "display/cameras.full"    /* the User's own view, over Home: cam_full(). For Home */
#define CAMERAS_BACK "display/cameras.back"    /* Home's: a button was pressed while the view has the screen alone. Taken away */
#define OVER_LOCK    "display/over.lock"
#define OVER_LOOK_MS 100
#define OVER_BACK_MS 5000               /* the view closes meanwhile, and DJI's screen changes hands */

static volatile int g_cam_open;         /* what the queued call expects */
static volatile int g_cam_queued;

/* UI thread, where a double tap comes too: the switch of the view's kind, on its manager. A receiver's see_through.c may refuse it */
static void cam_call(void *arg) {
    (void)arg;
    const int expected = __atomic_load_n(&g_cam_open, __ATOMIC_RELAXED);
    int (*type)(void *) = (int (*)(void *))tg_sym("_ZNK10VstManager10getVstTypeEv");
    void *vst = g_vst_instance ? g_vst_instance() : NULL;
    if (vst && type && realview_open() == expected) {
        const int lv = type(vst) == 1;      /* the cameras with a small picture, as UserInputManager::handleUserInput tells them apart */
        void *(*lv_instance)(void) = (void *(*)(void))tg_sym("_ZN16VirtualLvManager11getInstanceEv");
        void *self = !lv ? vst : lv_instance ? lv_instance() : NULL;
        member_fn call = (member_fn)tg_sym(lv ? DT_SYM_VLV_TOGGLE : DT_SYM_VST_TOGGLE);
        TG_LOG(H, TG_INFO, "cameras: %s for the page over them (kind %d)", expected ? "closing" : "opening", lv);
        if (self && call) call(self);
        else TG_LOG(H, TG_WARN, "cameras: no way to switch them");
    }
    __atomic_store_n(&g_cam_queued, 0, __ATOMIC_RELEASE);
}

/* DJI's own word on whether the goggles are worn; it opens the view only then */
static int worn(void) {
    static void *(*instance)(void);
    static int (*away)(const void *);
    static int looked;
    if (!looked) {
        looked = 1;
        *(void **)&instance = tg_sym("_ZN16ProximityManager11getInstanceEv");
        *(void **)&away = tg_sym("_ZNK16ProximityManager7getAwayEv");
        if (!instance || !away) TG_LOG(H, TG_WARN, "cameras: not known whether the goggles are worn");
    }
    const void *p = instance && away ? instance() : NULL;
    return !p || !(away(p) & 1);
}

/* In DJI's camera view its screen is a small picture, whose ground is black when nothing is drawn. So while a page is on a layer of its own
 * DJI's is clear as a whole. Once it was made so it is looked at until the display itself says that it is seen again, for ever if need be.
 * Worker, every round */
static void over_ui(void) {
    static long next, over_at;
    static int was, said, left = 1;         /* left: it may be clear because of us, at the start because of the run before this one */
    const int plane = g_gui_plane, over = g_over_now && __atomic_load_n(&g_cam_shown, __ATOMIC_RELAXED);
    void *h = g_gui_handle;
    const long now = mono_ms();
    if (over != was) { was = over; next = 0; over_at = now; }
    if (over) left = 1;                     /* the view's own program clears it, too (mods/realview_wide), and may die with it clear */
    if ((!over && !left) || now < next || plane < 0 || !h) return;
    /* the view's program sets it anew when it begins, and it changes hands when the view closes */
    next = now + (over || now - over_at < OVER_BACK_MS ? OVER_LOOK_MS : 1000);
    if (__atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED)) return;              /* an app's lease says how it is; looked at again after it */
    char text[4096];
    planes_text(text, sizeof text);
    const int order = layer_order(text, plane);
    if (order < 0) return;
    const int clear = layer_clear(text, plane), clash = !over && layer_order(text, plane == 6 ? 5 : 6) == order;     /* it changed hands meanwhile */
    if (clear == over && !clash) {
        if (!over && now - over_at >= OVER_BACK_MS) left = 0;
        return;
    }
    static blending_set_fn set;
    if (!set) set = (blending_set_fn)tg_sym("duss_hal_display_plane_blending_set");
    /* seen again in the open view: its own place there, below the page's, which may come back. Else as from power-on. DJI's manager is
     * asked only here: its screen was found clear, so it has long begun */
    const int place = over ? order : clear && !clash && realview_open() ? 1 : gui_order(text, plane);
    gui_blend_t b = { 1, (unsigned char)over, 0, 0, over ? 0u : 255u, 0, (unsigned char)place, { 0, 0 }, 0, 0, 0 };
    const int r = set ? set(h, (signed char)plane, &b) : -1;
    const int what = r ? 2 + over : over;                                       /* 0 and 1: done; not one line every 100 ms */
    if (what != said && r) TG_LOG(H, TG_WARN, "cameras: DJI's screen cannot be %s (%d)", over ? "cleared" : "shown again", r);
    else if (what != said) TG_LOG(H, TG_INFO, "cameras: DJI's screen is %s", over ? "clear" : "there again");
    said = what;
}

/* Said once when it changes: else nobody can tell a camera that waits from one that is broken */
static void cam_why(const char *why) {
    static char said[16] = "?";
    if (!strcmp(why ? why : "", said)) return;
    char p[TGC_PATH_MAX];
    tgc_join(p, sizeof p, TG_PATH_RUN, CAMERAS_WHY);
    char text[20];
    snprintf(text, sizeof text, "%s\n", why ? why : "");
    if (!why) unlink(p);
    else if (tgc_write_str(p, text) < 0) TG_LOG(H, TG_WARN, "%s: %s", p, strerror(errno));
    if (why) TG_LOG(H, TG_INFO, "cameras: wanted, and not there for the page: %s", why);
    snprintf(said, sizeof said, "%s", why ? why : "");
}

/* The call of a double tap, when the view is still as it is now */
static void cam_switch(int open) {
    __atomic_store_n(&g_cam_open, open, __ATOMIC_RELAXED);
    __atomic_store_n(&g_cam_queued, 1, __ATOMIC_RELAXED);
    if (api_ui_post(cam_call, NULL) < 0) __atomic_store_n(&g_cam_queued, 0, __ATOMIC_RELAXED);
}

static void cam_full_say(int is) {
    static int said = -1;
    if (is == said) return;
    char p[TGC_PATH_MAX];
    tgc_join(p, sizeof p, TG_PATH_RUN, CAMERAS_FULL);
    if (is == CAM_FULL_NOT) unlink(p);
    else if (tgc_write_str(p, is == CAM_FULL_IS ? "open\n" : "opens\n") < 0) TG_LOG(H, TG_WARN, "%s: %s", p, strerror(errno));
    said = is;
}

/* Home got a button while it was not to be seen: it comes back. An old word counts for nothing */
static int cam_back(int alone) {
    char p[TGC_PATH_MAX];
    return unlink(tgc_join(p, sizeof p, TG_PATH_RUN, CAMERAS_BACK)) == 0 && alone;
}

static void cameras_poll(void) {
    static cam_t c;
    static cam_full_t full;
    static int told, may;
    static long looked = -EDGE_AIR_MS;
    char p[TGC_PATH_MAX], left[32];
    const int over = lock_held(tgc_join(p, sizeof p, TG_PATH_RUN, OVER_LOCK), NULL);
    if (over != g_over_now) {
        TG_LOG(H, TG_INFO, over ? "the popup is on a layer of its own" : "the popup is back in the UI");
        __atomic_store_n(&g_over_now, over, __ATOMIC_RELAXED);
    }
    const int want = lock_held(tgc_join(p, sizeof p, TG_PATH_RUN, CAMERAS_WANT), NULL);
    __atomic_store_n(&g_cam_want, want, __ATOMIC_RELAXED);
    if (__atomic_load_n(&g_cam_queued, __ATOMIC_ACQUIRE)) return;
    const long tap = __atomic_load_n(&g_cam_tap, __ATOMIC_RELAXED);
    const int rests = cam_rests(&c, want, over) && !full.is && tap == full.tap;
    if (!rests && mono_ms() - looked >= EDGE_AIR_MS) {
        looked = mono_ms();
        may = air_over_now() == AIR_LETS;
    }
    const int open = !rests && realview_open(), free_now = may && !__atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED);
    /* a hung page's own layer goes with its card: without this file its program leaves it (mods/home/over) */
    if (!want || !open || !free_now) __atomic_store_n(&g_cam_aside, 0, __ATOMIC_RELAXED);
    const int alone = cam_full(&full, free_now && !want && !g_pop_off && g_home_card && __atomic_load_n(&g_popup_now, __ATOMIC_RELAXED), tap, open, mono_ms());
    cam_full_say(alone);
    if (!rests && cam_back(alone == CAM_FULL_IS || __atomic_load_n(&g_cam_aside, __ATOMIC_RELAXED))) {
        TG_LOG(H, TG_INFO, "a button in the camera view: the home screen comes back");
        __atomic_store_n(&g_cam_aside, 0, __ATOMIC_RELAXED);
        if (alone == CAM_FULL_IS) {
            if (cam_full_shut(&full, mono_ms())) cam_switch(open);
            return;
        }
    }
    const int wears = want && worn(), off = cam_is_off(&c, mono_ms());
    const int aside = g_pop_off || __atomic_load_n(&g_cam_aside, __ATOMIC_RELAXED);
    cam_why(cam_why_not(want, aside, may, may && !free_now, (!open || off) && !wears));     /* before the file goes: Home looks why */
    const int tell = open && free_now && !off && !aside;
    if (tell != told) {
        told = tell;
        __atomic_store_n(&g_cam_shown, told, __ATOMIC_RELAXED);
        tgc_join(p, sizeof p, TG_PATH_RUN, CAMERAS_FILE);
        if (!told) unlink(p);
        else if (tgc_write_str(p, "open\n") < 0) TG_LOG(H, TG_WARN, "%s: %s", p, strerror(errno));
    }
    if (rests) return;
    left[0] = 0;
    if (!want && (c.ours || c.closing)) run_file(CAMERAS_WANT, left, sizeof left);
    if (!cam_step(&c, want, open, free_now, wears, over, cam_left_to(left), mono_ms())) return;
    cam_switch(open);
}

/* Always, but with dji_at_start=1, which no page has: `tg config` sets it. at_start, which had a row in Settings, is not read any more:
 * nobody could switch it back there */
static int at_start_wanted(void) {
    char v[16];
    return H->cfg_get("home", "dji_at_start", v, sizeof v) < 0 || strcmp(v, "1") != 0;
}

static int start_fast(void) {
    char v[16];
    return H->cfg_get("home", "start_fast", v, sizeof v) >= 0 && !strcmp(v, "1");
}

/* Which session this is, as_mark(); boot: this power-on */
static void session_mark(char *out, size_t n, char *boot, size_t room, long tgd) {
    char p[TGC_PATH_MAX];
    if (tgc_read("/proc/sys/kernel/random/boot_id", boot, room) < 0) boot[0] = 0;
    boot[strcspn(boot, "\n")] = 0;
    struct stat modules;
    const int noted = stat(tgc_join(p, sizeof p, TG_PATH_RUN, TGC_FILE_MODULES), &modules) == 0;
    as_mark(out, n, boot, tgd, noted ? (long long)modules.st_mtim.tv_sec : 0, noted ? (long)modules.st_mtim.tv_nsec : 0);
}

/* The worker, every round. asked: the user opens it with a key */
static void at_start_tick(int asked) {
    static long looked;
    static as_clock clock = { -1, -1, -1 };
    if (g_at_start_over || (!asked && (!__atomic_load_n(&g_frames, __ATOMIC_RELAXED) || mono_ms() - looked < AT_START_POLL_MS))) return;
    if (!__atomic_load_n(&g_has_home, __ATOMIC_RELAXED)) { g_at_start_over = 1; return; }
    looked = mono_ms();
    char text[512], boot[64], session[128], mark[TGC_PATH_MAX];
    long tgd;
    run_file(TG_FILE_SESSION, text, sizeof text);
    const int whole = as_whole(text, (int)getpid(), &tgd);
    run_file(AT_START_FILE, text, sizeof text);
    session_mark(session, sizeof session, boot, sizeof boot, tgd);
    const int again = as_again(text, boot);
    if (whole == AS_YES && !strcmp(text, session)) { g_at_start_over = 1; return; }
    dji_file(text, sizeof text);
    const int taken = asked || __atomic_load_n(&g_popup_now, __ATOMIC_RELAXED) || __atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED);
    const int sure = as_heard(text, (int)getpid()) && start_fast();
    const int aircraft = again ? air_again(air_now(), text, (int)getpid()) : as_aircraft(text, (int)getpid());
    const as_step_t step = as_step(&clock, looked, whole, aircraft, sure, taken, again);
    if (step == AS_LOOK) return;
    g_at_start_over = 1;
    if (whole != AS_YES) {              /* no mark: the start after a rescue may be the same tgd's */
        TG_LOG(H, TG_INFO, "start: no home screen: %s", step == AS_RESCUE ? "rescue" : "the session is not known");
        return;
    }
    tgc_join(mark, sizeof mark, TG_PATH_RUN, AT_START_FILE);
    if (tgc_write_str(mark, session) < 0) {     /* it could come again after the user left it */
        TG_LOG(H, TG_WARN, "start: no home screen: %s: %s", mark, strerror(errno));
        return;
    }
    if (step == AS_AIRCRAFT) TG_LOG(H, TG_INFO, "start: no home screen: an aircraft %s", again ? "may be there" : "is armed or lost");
    else if (step == AS_OPEN && at_start_wanted()) ask_menu("home --start\n", "start: the home screen");
}

/* Nobody at the port for a while, no receiver and no aircraft: DJI switches the port off and on for the setting */
static int otg_free(otgset *s, long now, const char *boot) {
    char state[32], want[512];
    if (tgc_read("/sys/class/android_usb/android0/state", state, sizeof state) < 0) state[0] = 0;
    if (!otgset_apart(s, now, state, otgset_is_host(TG_PATH_USB_SYSFS))) return 0;
    run_file(TG_FILE_RADIO_WANT, want, sizeof want);
    return !alone_wanted(want, boot) && air_now() == AIR_NONE;
}

/* Goggles 3 only: the N3 reports the setting another way */
static void otg_setting(void) {
    static otgset s;
    static int whole = AS_UNKNOWN;
    static long looked = -OTGSET_RETRY_MS;
    static char session[128], boot[64];
    const long now = mono_ms();
    if (s.done || strcmp(TG_PLATFORM, "zv902") || !__atomic_load_n(&g_frames, __ATOMIC_RELAXED) || now - looked < OTGSET_RETRY_MS) return;
    looked = now;
    if (whole == AS_UNKNOWN) {
        char text[512];
        long tgd;
        run_file(TG_FILE_SESSION, text, sizeof text);
        whole = as_whole(text, (int)getpid(), &tgd);
        if (whole == AS_YES) {
            session_mark(session, sizeof session, boot, sizeof boot, tgd);
            run_file(OTGSET_FILE, text, sizeof text);
            if (!strcmp(text, session)) s.done = 1;       /* the screen before this one, in the same session */
        }
    }
    if (!otgset_wanted(&s, whole) || s.done || !otg_free(&s, now, boot)) return;
    int r = otgset_step(&s, now, (otgset_instance_fn)tg_sym(OTGSET_SYM_INSTANCE), (otgset_status_fn)tg_sym(OTGSET_SYM_STATUS));
    if (r > 0) {
        char p[TGC_PATH_MAX];
        TG_LOG(H, TG_INFO, "OTG setting: available (try %d)", s.tries);
        if (tgc_write_str(tgc_join(p, sizeof p, TG_PATH_RUN, OTGSET_FILE), session) < 0) TG_LOG(H, TG_WARN, "OTG setting: %s: %s", p, strerror(errno));
    } else if (r < 0) TG_LOG(H, TG_WARN, "OTG setting: the UI did not take its status");
}

static void *worker(void *arg) {
    (void)arg;
    int wait_ms = 20;
    blending_set_fn bset = NULL;
    refused_t refused = { 0, 0, 0, 0 };
    int busy_published = 0, place = 0;      /* place: the GUI layer's, as last set */
    int shown = -1;                         /* the alpha set last: the lease's, or 255 for the lens card (-1: stock) */
    long badge_at = mono_ms(), place_at = badge_at;
    char sound_path[256];
    snprintf(sound_path, sizeof sound_path, "%s/%s", TG_PATH_RUN, TG_FILE_UI_SOUND_SOCKET);
    int sound_fd = ui_sound_open(sound_path);
    if (sound_fd < 0) TG_LOG(H, TG_WARN, "button sound socket: %s", strerror(errno));
    ui_sound_player sound_play = NULL;
    int sound_warned = 0, sound_invalid_warned = 0;
    unlink(g_hidden);
    unlink(g_busy_path);
    unlink(g_pop_off_file);
    { char p[TGC_PATH_MAX]; unlink(tgc_join(p, sizeof p, TG_PATH_RUN, CAMERAS_FILE)); }
    for (;;) {
        worker_wait(sound_fd, wait_ms);
        if (sound_fd >= 0) {
            if (!sound_play) sound_play = (ui_sound_player)tg_sym("buzzer_play");
            if (!sound_play && !sound_warned) {
                TG_LOG(H, TG_WARN, "button sounds: buzzer_play unavailable");
                sound_warned = 1;
            }
            int sound_result = ui_sound_poll(sound_fd, sound_play);
            if (sound_result < 0) {
                TG_LOG(H, TG_WARN, "button sound socket: %s", strerror(errno));
                close(sound_fd);
                sound_fd = -1;
            } else if (sound_result && !sound_invalid_warned) {
                TG_LOG(H, TG_WARN, "button sound socket: invalid request");
                sound_invalid_warned = 1;
            }
        }
        if (WHOLE) otg_setting();
        if (WHOLE) { cameras_poll(); djinote_write(); }
        over_ui();                              /* the small one too: the run before may have left DJI's screen clear */
        popup_poll();
        if (WHOLE) overlay_poll();
        int sample = mono_ms() - badge_at >= TG_STATUS_BADGE_POLL_MS;
        if (sample) badge_at = mono_ms();
        if (WHOLE) badge_sync(sample);
        if (WHOLE && __atomic_exchange_n(&g_console_want, 0, __ATOMIC_ACQUIRE)) ask_menu("core.settings --console-key\n", "Left: the console");
        const int key = !WHOLE ? 0 : __atomic_exchange_n(&g_home_want, 0, __ATOMIC_ACQUIRE);
        if (key == HOME_BACK && g_quiet.on && quiet_drops(&g_quiet, life_armed(), mono_ms())) TG_LOG(H, TG_INFO, "Back: the home screen has just gone, in flight: not opened");
        /* with our panels Home's page would not be shown (edge_shows), and only be in their way */
        else if (EDGE_BACK_WAITS && key == HOME_BACK && __atomic_load_n(&g_edge_on, __ATOMIC_RELAXED) && !__atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED) && air_now() == AIR_ARMED) TG_LOG(H, TG_INFO, "Back: an armed DJI aircraft: no home screen over its picture");
        else if (key == HOME_BACK) ask_menu("home\n", "Back: the home screen");
        /* a whole page: never over the picture of a DJI aircraft that is there. Not known: Home asks. It looks again before it opens one */
        if (key == HOME_LEFT && !__atomic_load_n(&g_hidden_now, __ATOMIC_RELAXED) && air_over_now() == AIR_STAYS)
            TG_LOG(H, TG_INFO, "Left: a DJI aircraft is there: no settings over its picture");
        else if (key == HOME_LEFT) ask_menu("home --settings\n", "Left: the home screen's settings");
        if (WHOLE) { at_start_tick(key != 0); alone_poll(); }
        /* while an app hides the GUI it answers screenshots itself (tg_ui) */
        if (!(g_hidden_now && !g_alpha_now) && access(g_req, F_OK) == 0) { int sc = read_scale(); unlink(g_req); screencap(sc); }

        int alpha = lease_read();               /* -1: no lease */
        int held = alpha >= 0;
        /* ui_busy, for the lease's app: does a key it claims belong to the UI's menu now? */
        int busy = held && __atomic_load_n(&g_ui_busy, __ATOMIC_RELAXED);
        if (busy != busy_published) {
            if (busy) { int fd = open(g_busy_path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644); if (fd >= 0) close(fd); }
            else unlink(g_busy_path);
            busy_published = busy;
        }
        /* over an app's picture, look again: that app's layer (PC Display's) or dji_arhome's can come onto the
         * GUI's place after it was set */
        int plane = g_gui_plane;
        int moved = 0;
        int lens = __atomic_load_n(&g_lens, __ATOMIC_ACQUIRE);
        /* before the plane shows: the UI thread may take LENS_READY back until here */
        if (lens_plane(lens, alpha) != lens &&
            __atomic_compare_exchange_n(&g_lens, &lens, lens_plane(lens, alpha), 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            lens = lens_plane(lens, alpha);
        const int show = lens_alpha(lens, alpha);
        if (show > 0 && place && mono_ms() - place_at >= PLACE_POLL_MS) {
            place_at = mono_ms();
            moved = gui_place(plane) != place;
        }
        const int same = held == g_hidden_now && (!held || alpha == g_alpha_now);
        if (same && show == shown && !moved) {
            if (refused.code) { refused_ends(&refused); unlink(g_hide_why); }     /* the lease went before the screen came */
            if (lens_plane_set(lens, alpha) != lens)
                __atomic_compare_exchange_n(&g_lens, &lens, lens_plane_set(lens, alpha), 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE);
            continue;
        }
        void *h = g_gui_handle;
        if (plane < 0 || !h) continue;          /* GUI has not pushed a frame yet */
        if (!bset) bset = (blending_set_fn)tg_sym("duss_hal_display_plane_blending_set");
        if (!bset) { TG_LOG(H, TG_ERROR, "gui_hide: no blending_set"); wait_ms = 1000; continue; }
        if (refused_rests(&refused, realview_open(), mono_ms())) continue;
        int want = gui_place(plane);
        /* stock GUI blending: per-pixel alpha, its order from layers.h. A lease below 255 sets
         * a global alpha instead; at 255 the plane keeps per-pixel alpha, because with the global
         * alpha enabled the VOP draws the whole GUI plane at that alpha and ignores its
         * transparent pixels: at 255 it covered the app's video completely (seen 2026-12-08). */
        int glb = held && show < 255;
        gui_blend_t b = { 1, (unsigned char)glb, 0, 0, glb ? (unsigned)show : 255u, 0,
                          (unsigned char)want, { 0, 0 }, 0, 0, 0 };
        int r = bset(h, (signed char)plane, &b);
        if (r != 0) {                           /* tried again */
            const int view = realview_open();
            if (refused_is_new(&refused, r, mono_ms()))
                TG_LOG(H, TG_WARN, "gui_hide: blending_set failed (%d)%s", r, view ? ": waits for the camera view to close" : "");
            const int tells = refused_tells(&refused, held && view);
            if (tells > 0 && tgc_write_str(g_hide_why, "cameras\n") < 0) TG_LOG(H, TG_WARN, "%s: %s", g_hide_why, strerror(errno));
            else if (tells < 0) unlink(g_hide_why);
            continue;
        }
        if (refused.code) {
            TG_LOG(H, TG_INFO, "gui_hide: blending_set done after %ld ms", mono_ms() - refused.since);
            refused_ends(&refused);
            unlink(g_hide_why);
        }
        place = want;
        if (show != shown && same) TG_LOG(H, TG_INFO, "GUI plane %s", show ? "shows the lens card" : "hidden again");
        shown = show;
        if (same && !moved) continue;       /* the lens card came or went: the lease is as it was */
        if (moved) { TG_LOG(H, TG_INFO, "GUI plane at place %d: another layer has its own", place); continue; }
        __atomic_store_n(&g_alpha_now, held ? alpha : 0, __ATOMIC_RELAXED);
        lease_is(held);
        __atomic_store_n(&g_bg_want, held && alpha > 0, __ATOMIC_RELAXED);
        if (held) {
            char ack[32], tmp[300];
            int n = snprintf(ack, sizeof ack, "alpha=%d\n", alpha);
            snprintf(tmp, sizeof tmp, "%s.tmp", g_hidden);
            int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
            if (fd >= 0) { (void)!write(fd, ack, (size_t)n); close(fd); rename(tmp, g_hidden); }
            if (alpha) TG_LOG(H, TG_INFO, "GUI plane at alpha %d (%d claimed keys)", alpha, g_nclaim);
            else TG_LOG(H, TG_INFO, "GUI plane hidden");
        } else {
            unlink(g_hidden);
            unsigned long kept = __atomic_exchange_n(&g_kf_dropped, 0, __ATOMIC_RELAXED);
            TG_LOG(H, TG_INFO, "GUI plane restored (%lu button events kept from the UI)", kept);
        }
    }
    return NULL;
}

/* ---- service -------------------------------------------------------------- */

static unsigned long api_frames(void) { return __atomic_load_n(&g_frames, __ATOMIC_RELAXED); }
static int api_gui_plane(void) { return g_gui_plane; }
static int api_gui_hidden(void) { return g_hidden_now && !g_alpha_now; }
/* ---- ui_post: functions to run on the UI thread --------------------------- */

#define UI_QUEUE 16
static struct { void (*fn)(void *); void *arg; } g_uiq[UI_QUEUE];
static int g_uiq_n;
static pthread_mutex_t g_uiq_mu = PTHREAD_MUTEX_INITIALIZER;
static volatile int g_uiq_pending;

static int api_ui_post(void (*fn)(void *), void *arg) {
    if (!fn) return -1;
    pthread_mutex_lock(&g_uiq_mu);
    int ok = g_uiq_n < UI_QUEUE;
    if (ok) { g_uiq[g_uiq_n].fn = fn; g_uiq[g_uiq_n].arg = arg; g_uiq_n++; }
    pthread_mutex_unlock(&g_uiq_mu);
    if (ok) __atomic_store_n(&g_uiq_pending, 1, __ATOMIC_RELEASE);
    return ok ? 0 : -1;
}

/* the UI's main loop calls this every round; dji_glasses only (the symbol is
 * looked up in the next library, the EW runtime) */
typedef int (*process_signals_fn)(void);
__attribute__((visibility("default"))) int EwProcessSignals(void) {
    static process_signals_fn real;
    if (!real) real = (process_signals_fn)tg_sym_next("EwProcessSignals", (const void *)EwProcessSignals);
    int r = real ? real() : 0;
    if (__atomic_load_n(&g_uiq_pending, __ATOMIC_ACQUIRE)) {
        pthread_mutex_lock(&g_uiq_mu);
        int n = g_uiq_n;
        __typeof__(g_uiq) q;
        memcpy(q, g_uiq, sizeof q);
        g_uiq_n = 0;
        __atomic_store_n(&g_uiq_pending, 0, __ATOMIC_RELEASE);
        pthread_mutex_unlock(&g_uiq_mu);
        for (int i = 0; i < n; i++) q[i].fn(q[i].arg);
        if (n) r = 1;   /* something may have changed: let the loop update */
    }
    if (slide_step()) r = 1;
    if (out_step()) r = 1;
    if (lens_tick()) r = 1;
    ui_tick();
    if (WHOLE) djinote_look();
    return r;
}

static int api_overlay_shown(void) { return WHOLE && g_ovl_group && !overlay_blocked(); }     /* blocked: its removal may still be queued */

static const tg_display_api g_api = { api_frames, api_gui_plane, api_gui_hidden, api_ui_post, api_overlay_shown };

__attribute__((visibility("default")))
int tg_mod_init(const tg_host *host) {
    H = host;
    char run[256];
    if (H->path(TG_PATH_KIND_RUN, NULL, run, sizeof run) < 0) return -1;
    /* contract file names are relative to run/ and start with "display/" */
    snprintf(g_hide, sizeof g_hide, "%s/%s", run, strchr(TG_FILE_GUI_HIDE, '/') + 1);
    snprintf(g_hidden, sizeof g_hidden, "%s/%s", run, strchr(TG_FILE_GUI_HIDDEN, '/') + 1);
    snprintf(g_hide_why, sizeof g_hide_why, "%s/gui_hide.why", run);    /* read by the player (rust/player/edge/src/lease.rs) */
    unlink(g_hide_why);
    snprintf(g_busy_path, sizeof g_busy_path, "%s/%s", run, strchr(TG_FILE_UI_BUSY, '/') + 1);
    snprintf(g_req, sizeof g_req, "%s/%s", run, strchr(TG_FILE_SCREENCAP_REQ, '/') + 1);
    snprintf(g_cap, sizeof g_cap, "%s/%s", run, strchr(TG_FILE_SCREENCAP, '/') + 1);
    snprintf(g_pop, sizeof g_pop, "%s/%s", run, strchr(TG_FILE_POPUP, '/') + 1);
    snprintf(g_pop_lock, sizeof g_pop_lock, "%s/%s", run, strchr(TG_FILE_POPUP_LOCK, '/') + 1);
    snprintf(g_pop_off_file, sizeof g_pop_off_file, "%s/%s", run, strchr(TG_FILE_POPUP_OFF, '/') + 1);
    snprintf(g_ovl, sizeof g_ovl, "%s/%s", run, strchr(TG_FILE_OVERLAY, '/') + 1);
    snprintf(g_ovl_lock, sizeof g_ovl_lock, "%s/%s", run, strchr(TG_FILE_OVERLAY_LOCK, '/') + 1);
    if (WHOLE) {
        badge_load();
        tg_mod_changed(TG_CHANGED_CONFIG);
        tap_hook();
        djinote_init(host);
    }

    push_frame_fn real = (push_frame_fn)tg_sym_next("duss_hal_display_push_frame", (const void *)duss_hal_display_push_frame);
    if (!real) {
        TG_LOG(H, TG_WARN, "push_frame not found; frame count and GUI hide unavailable");
    } else {
        push_frame_fn tramp = install_detour((void *)real, (void *)duss_hal_display_push_frame);
        g_real_push_frame = tramp ? tramp : real;
        TG_LOG(H, TG_INFO, "push_frame %s", tramp ? "detoured" : "interposed via preload only");
    }
    H->service_register(TG_SERVICE_DISPLAY, TG_DISPLAY_VERSION, &g_api);
    __atomic_store_n(&g_active, 1, __ATOMIC_RELEASE);   /* key filter: this is dji_glasses */

    g_wake = eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK);
    if (g_wake < 0) TG_LOG(H, TG_WARN, "no eventfd: %s", strerror(errno));
    pthread_t t;
    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
    int r = pthread_create(&t, &a, worker, NULL);
    pthread_attr_destroy(&a);
    if (r != 0) { TG_LOG(H, TG_ERROR, "no worker thread"); return -1; }
    return 0;
}
