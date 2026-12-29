/*
 * realview_wide — the mod's program: puts Real View into the chosen mode and keeps it there.
 *
 * Setting `pip`: which picture fills the PiP view, the cameras' (DJI's layout) or the drone's
 * (display.c swaps them). It works with either mode.
 *
 * Setting `mode`:
 *   stock  DJI's Real View: the centre 1420 x 799 of the stock sensor window, ~39 x 22 deg.
 *   wide   the sensor's 2x2-binned full-width readout; the ISP keeps its usual crop and
 *          the display shows the real part of it: 928 x 720, ~54 x 43 deg, full size.
 * Soft: the room behind Home can be softened (soft.c). With `stock`, too: then only the display half goes in, and no camera is
 * restarted.
 *
 * Any other stored mode (the earlier `off` and `full`) reads as stock.
 *
 * Two DJI processes are involved, and both get our library (the mod's preload .so) by
 * injection (inject.c): dji_camera3 (camera.c, the sensor mode and its tables, only
 * possible within the first second of a camera start, so the camera is restarted) and
 * dji_media_server (display.c, the display crop that hides the padding and centres the
 * picture, and the swap). Nothing is written outside our run folder; a camera restart or a power
 * cycle undoes everything.
 *
 * Nothing of this is done while an aircraft is linked or may be flying, a receiver runs or the camera
 * view is open (gate.h): it waits, and the status file says for what. The settings' row shows that.
 *
 * Started by the preload (rvw.c) when the UI starts and when the setting changes, with the
 * settings and the time of the request as arguments; one instance at a time, the newest request
 * wins. Unless everything is stock it stays and re-applies them when DJI restarts either
 * process. Back to stock: on the setting, on SIGTERM, when the UI runs without the mod, or when
 * the camera keeps failing.
 *
 * Injection needs ptrace, which the goggles' policy allows only because tinkerglass
 * sessions run SELinux permissive.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/eventfd.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <sys/system_properties.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "gate.h"
#include "inject.h"
#include "plane.h"
#include "tg_status.h"
#include "tg_realview_wide_contract.h"

#define CAMERA TG_REALVIEW_WIDE_CAMERA_PROCESS
#define MEDIA TG_REALVIEW_WIDE_MEDIA_PROCESS
#define UI TG_REALVIEW_WIDE_UI_PROCESS
#define CAMERA_PROP TG_REALVIEW_WIDE_CAMERA_SERVICE_PROP
#define MEDIA_PROP TG_REALVIEW_WIDE_MEDIA_SERVICE_PROP
#define UI_PROP TG_REALVIEW_WIDE_UI_SERVICE_PROP
#define LIB_NAME "/realview_wide.so"
/* camera.c's addresses and the sensor register values belong to this build. */
#define BUILD_TESTED TG_REALVIEW_WIDE_BUILD_TESTED

/* The sensor's 2x2-binned full-width readout (1296 x 814 of a 2592 x 1628 window), padded
 * into the stock 1920 x 814 frame; the register rewrites the stock mode table gets for it. */
#define SENSOR_WIDE                                                                                      \
    "geom = 1296x814-pad\nw = 1296\nh = 814\ntiming = 0\npreload = 1\nwait = 8000\nfll = 2080\n"        \
    "padzero = 1296\n"                                                                                  \
    "i2cset = 004c:0100:0000,000c:0022:0122,0012:00dc:000c,0018:0963:0a33,0024:025d:00be,"              \
    "0026:0264:00cc,002a:0262:00c7,002c:0592:072b,002e:1111:3311,0030:1111:3311,0032:1111:3311,"        \
    "0804:8400:0200,0a04:014a:016a,0008:0a04:0b00,0a12:0780:0510,0b0a:8252:8259,0f32:7067:7167,"        \
    "0914:c10a:c106,0916:071f:040e,0918:0408:0304,091a:0c0d:0708,091c:0f09:0e06,091e:0a00:0300,"        \
    "090c:0e62:09c0,090e:0133:0010\n"

static const struct mode {
    const char *name;
    const char *camera;      /* camera.c config, NULL = stock camera */
    const char *crop;        /* display crop, in a PiP frame (display.c scales it to others) */
    const char *of;          /* that frame's size */
} MODES[] = {
    {"stock", NULL, "off", ""},
    /* the ISP's own crop: the real image ends just before x = 944 of the 1280 x 720 output */
    {"wide", SENSOR_WIDE "res = 0\nports = 0\n", "0,0,928,720", "1280x720"},
};

static char g_root[256], g_boot[64], g_status[300], g_crop_on[300];
static char g_mark[300], g_no_mend[300], g_exe[256];
static bool g_crop_stuck;             /* it could not be taken off */
static atomic_bool g_crop_left;       /* a media server died and its crop may still be on the plane */
static char g_run[256], g_lib[300], g_log[300], g_cam_conf[300], g_disp_conf[300], g_view[300];
static const struct mode *g_mode;
static int g_swap;                    /* the drone's picture fills the PiP view */
static bool g_soft;                   /* the room behind Home may be softened */
static char g_room[300], g_wait[300];
static volatile sig_atomic_t g_term, g_handover, g_stop;   /* g_stop: either of them */
static pid_t g_cam, g_media;          /* the processes that carry our library */
static long g_cam_armed;              /* when g_cam got the mode (ms) */
static int g_crop_failures;           /* the mode's crop is not published yet: tries so far */
static int g_wake = -1;               /* eventfd: a watched service changed state, or a signal came */

static void logf_(const char *fmt, ...) {
    char line[600];
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    int n = snprintf(line, sizeof line, "[%ld.%03ld] ", (long)t.tv_sec, t.tv_nsec / 1000000L);
    va_list ap;
    va_start(ap, fmt);
    n += vsnprintf(line + n, sizeof line - (size_t)n - 1, fmt, ap);
    va_end(ap);
    if (n > (int)sizeof line - 2) n = (int)sizeof line - 2;
    line[n++] = '\n';
    int fd = open(g_log, O_WRONLY | O_APPEND | O_CREAT | O_CLOEXEC, 0666);
    if (fd < 0) return;
    (void)!write(fd, line, (size_t)n);
    close(fd);
}

static void sleep_ms(long ms) {
    struct timespec ts = {ms / 1000, (ms % 1000) * 1000000L};
    while (nanosleep(&ts, &ts) < 0 && errno == EINTR && !g_stop) {}
}

static long now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000L + t.tv_nsec / 1000000L;
}

static void wake(void) {
    int e = errno;
    uint64_t one = 1;
    (void)!write(g_wake, &one, sizeof one);
    errno = e;
}

static void on_term(int s) { (void)s; g_term = g_stop = 1; wake(); }
static void on_handover(int s) { (void)s; g_handover = g_stop = 1; wake(); }
static int stopping(void) { return g_stop; }

/* Written whole, then renamed: the readers never see half a file. Readable by the DJI
 * processes whatever their uid. */
static int write_file(const char *path, const char *text) {
    char tmp[320];
    snprintf(tmp, sizeof tmp, "%s.new", path);
    int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    size_t n = strlen(text);
    int ok = write(fd, text, n) == (ssize_t)n;
    fchmod(fd, 0644);
    close(fd);
    return ok && rename(tmp, path) == 0 ? 0 : -1;
}

/* Whether the media server has, or had when it died, a crop on a plane (display.c). */
static bool cropped(void) {
    char mark[8], of[64];
    return radio_read(g_mark, mark, sizeof mark - 1) > 0 && mark[0] == '1' &&
        radio_read(g_crop_on, of, sizeof of - 1) > 0 && !strcmp(of, g_boot);
}

/* The file for display.c, which runs as another user: kept, not replaced. "0" when it is of an earlier start of the goggles. */
static int ready_mark(void) {
    char of[64] = "";
    bool old = radio_read(g_crop_on, of, sizeof of - 1) <= 0 || strcmp(of, g_boot);
    int fd = open(g_mark, O_WRONLY | O_CREAT | O_CLOEXEC, 0666);
    if (fd < 0) return -1;
    bool ok = fchmod(fd, 0666) == 0 && (!old || pwrite(fd, "0", 1, 0) == 1);
    close(fd);
    return ok && (!old || write_file(g_crop_on, g_boot) == 0) ? 0 : -1;
}

static int set_display(const char *crop, int swap) {
    char text[1400];
    bool on = strcmp(crop, "off") != 0;
    snprintf(text, sizeof text, "crop = %s\nof = %s\nswap = %d\nonly = %s\nmark = %s\nroom = %s\nlog = %s\n", crop, g_mode->of, swap, g_view, g_mark,
             g_soft ? g_room : "", g_log);
    if (on && ready_mark() < 0) {
        logf_("cannot write %s: %s", g_mark, strerror(errno));
        return -1;
    }
    if (write_file(g_disp_conf, text) == 0) return 0;
    logf_("cannot write %s: %s", g_disp_conf, strerror(errno));
    return -1;
}

static int svc_running(const char *prop) {
    char v[PROP_VALUE_MAX] = {0};
    __system_property_get(prop, v);
    return !strcmp(v, "running");
}

static int prop_flag(const char *key) {
    char v[PROP_VALUE_MAX] = {0};
    if (__system_property_get(key, v) <= 0) return -1;
    return atoi(v) ? 1 : 0;
}

/* This build's library (a RAM try or an update is another path: it has to go in again). */
static int has_lib(pid_t pid) { return pid > 0 && inject_maps_has(pid, g_lib) == 1; }
/* Any build's: the UI carries the mod. */
static int has_any_lib(pid_t pid) { return pid > 0 && inject_maps_has(pid, LIB_NAME) == 1; }

/* The mod's library is in the UI while the mod is part of the running session. A UI process
 * that had it keeps it, so only a new one needs its maps read. */
static int ui_has_mod(void) {
    static pid_t ok;
    if (ok && inject_alive(ok, UI)) return 1;
    pid_t p = inject_find(UI);
    ok = p && has_any_lib(p) ? p : 0;
    return ok != 0;
}

/* Real View is open: rvw.c keeps the file while it is. A UI that is gone may have left it. */
static int view_open(void) { return access(g_view, F_OK) == 0 && ui_has_mod(); }

/* ---- when it may be done ----------------------------------------------------------------- */

/* What the settings' row says (tg_status.h). `stays`: also after this program has ended. */
static void say(const char *what, bool stays) {
    static char was[TG_STATUS_TEXT];
    char text[300] = "";
    if (!strcmp(was, what) && !stays) return;
    if (!g_mode->camera && !g_swap && !stays && !has_any_lib(inject_find(CAMERA))) return;   /* only for the soft room: that is no word about the cameras */
    if (!stays) tg_status_self(text, sizeof text);
    size_t n = strlen(text);
    snprintf(text + n, sizeof text - n, "tone=grey\nvalue=%s\ndetail=%s\n", g_mode->camera ? "Wide" : "Normal", what);
    if (tg_status_store(g_status, text) == 0) snprintf(was, sizeof was, "%s", what);
    else logf_("cannot write %s: %s", g_status, strerror(errno));
}

/* GATE_FREE, or what is in the way now. Asked again right before each thing that is done. */
static int in_the_way(void) {
    static gate_view view;
    bool settled = gate_view_settled(&view, view_open(), now_ms());
    int why = gate_look(g_root, g_boot, (int)inject_find(UI));
    return why == GATE_FREE && !settled ? GATE_VIEW : why;
}

/* The same when there is no time to wait: the program is told to end. */
static int in_the_way_at_once(void) {
    return view_open() ? GATE_VIEW : gate_look(g_root, g_boot, (int)inject_find(UI));
}

/* How long the UI has been running without the mod, or not at all; 0: it has it. */
static long ui_missing_ms(void) {
    static long since;
    if (ui_has_mod()) return since = 0;
    if (!since) since = now_ms();
    return now_ms() - since + 1;
}
#define UI_MISSING_MS 15000
#define SETTLED_MS 8000                 /* settle_camera() */

/* Home, whose room is this very view, closes it while this is locked (its rust/app/src/room.rs). Only while nothing else is in
 * the way, and never for long: Home does not wait for ever, either. */
static void ask_to_close(bool on) {
    static int fd = -1;
    if (on && fd < 0) {
        fd = open(g_wait, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
        if (fd >= 0 && flock(fd, LOCK_EX | LOCK_NB)) {
            close(fd);
            fd = -1;
        }
    } else if (!on && fd >= 0) {
        close(fd);
        fd = -1;
    }
}

/* `lacks`: DJI's video service runs without our part. What it waits for, once each */
static void ask_home(bool lacks) {
    static int was = -1;
    const int why = lacks ? in_the_way() : -1;
    ask_to_close(gate_asks_home(lacks, why));
    if (why != was && why > GATE_FREE) logf_("display: DJI's video service has started anew, without our part: %s", gate_says(why));
    was = why;
}

static void wait_free(void) {
    int why, was = GATE_FREE;
    while (!stopping() && (why = in_the_way()) != GATE_FREE) {
        ask_to_close(why == GATE_VIEW);
        /* the view's own time after it closed is not worth a word */
        if (why != was && (why != GATE_VIEW || view_open())) {
            logf_("waiting: %s", gate_says(why));
            say(gate_says(why), false);
            was = why;
        }
        if (ui_missing_ms() > UI_MISSING_MS) {
            logf_("the UI runs without the mod: not waiting any more");
            g_term = g_stop = 1;
            return;
        }
        sleep_ms(GATE_LOOK_MS);
    }
    if (!stopping()) say(gate_says(GATE_FREE), false);
}

/* How long process `pid` has run, in ms; -1 if it is gone. */
static long age_ms(pid_t pid) {
    char path[32], b[512] = "";
    snprintf(path, sizeof path, "/proc/%d/stat", (int)pid);
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    (void)!read(fd, b, sizeof b - 1);
    close(fd);
    char *p = strrchr(b, ')');
    for (int field = 2; p && field < 22; field++) p = strchr(p + 1, ' ');       /* starttime */
    if (!p) return -1;
    struct timespec t;
    clock_gettime(CLOCK_BOOTTIME, &t);
    return t.tv_sec * 1000L + t.tv_nsec / 1000000L - atoll(p) * 1000 / sysconf(_SC_CLK_TCK);
}

/* ---- the display crop -------------------------------------------------------------------- */

static pid_t g_disp_failed;
static int g_disp_tries;
static pid_t g_broken;                /* a media server that inject_call() left in an unknown state */
static long g_media_armed;            /* when g_media got the library (ms) */

/* Asked in the child right before it takes a plane. */
static int may_now(void) {
    pid_t p = inject_find(MEDIA);
    return !p || age_ms(p) <= 200;
}
static int may_later(void) { return in_the_way_at_once() == GATE_FREE; }

/* `realview_wide --crop-off now|later`: plane.c in a process of its own. If a call hangs, or the plane cannot be given
 * back, the end of the process frees it. */
static int crop_off_child(const char *when) {
    char why[160];
    alarm(1);                                           /* also when nobody is left to end us */
    int rc = plane_crop_off(strcmp(when, "later") ? may_now : may_later, why, sizeof why);
    if (why[0]) logf_("display: taking the crop off: %s", why);
    return rc != 0;
}

#define CROP_OFF_MS 500
static int run_crop_off(const char *when) {
    if (access(g_no_mend, F_OK) == 0) {
        logf_("display: a measurement: the crop is left alone");
        return -1;
    }
    char *argv[] = {g_exe, "--crop-off", (char *)when, NULL};
    pid_t pid = fork();
    if (pid == 0) {
        execv(g_exe, argv);
        _exit(127);
    }
    if (pid < 0) return -1;
    bool killed = false;
    for (long end = now_ms() + CROP_OFF_MS;;) {
        int st = 0;
        pid_t r = waitpid(pid, &st, WNOHANG);
        if (r == pid) return !killed && WIFEXITED(st) && WEXITSTATUS(st) == 0 ? 0 : -1;
        if (r < 0 && errno != EINTR) return -1;
        if (now_ms() >= end) {
            if (killed) {
                logf_("display: %d does not end", (int)pid);
                return -1;
            }
            logf_("display: taking the crop off hangs: ended");
            kill(pid, SIGKILL);
            killed = true;
            end = now_ms() + CROP_OFF_MS;
        }
        struct timespec t = {0, 5000000L};
        nanosleep(&t, NULL);
    }
}

static void crop_is_off(void) {
    int fd = open(g_mark, O_WRONLY | O_CLOEXEC);
    if (fd >= 0) {
        (void)!pwrite(fd, "0", 1, 0);
        close(fd);
    }
    g_crop_stuck = false;
    atomic_store(&g_crop_left, false);
}

/* What the row says after this program: nothing, unless the picture may stay cut. */
#define CUT "Image may be cropped. Power the goggles off and on"
static void last_word(void) {
    if (g_crop_stuck) say(CUT, true);
    else unlink(g_status);
}

/* A crop that a dead media server left on the plane. Now, while nobody has the plane: the new one takes some
 * time to come to it. Not once the new one runs for a moment: a plane that it finds taken it does not get. */
static void crop_off_at_once(void) {
    for (int i = 0; i < 10 && may_now(); i++) {
        if (run_crop_off("now") == 0) {
            crop_is_off();
            logf_("display: the media server ended, the plane has no crop now");
            return;
        }
        struct timespec t = {0, 20000000L};
        nanosleep(&t, NULL);
    }
    logf_("display: the media server ended, crop may remain");
}

/* The same later. Only with nothing in the way: then nobody needs the plane. */
static void crop_off_later(void) {
    static int tries;
    if (run_crop_off("later") == 0) {
        logf_("display: the plane has no crop now");
        crop_is_off();
        tries = 0;
    } else if (++tries >= 5) {
        logf_("display: the crop cannot be taken off the plane");
        g_crop_stuck = true;
        tries = 0;
        say(CUT, false);
        atomic_store(&g_crop_left, false);
    }
}

/* Its threads may be broken: DJI's service is started anew, when nobody needs it. */
static void restart_broken_media(void) {
    if (!g_broken) return;
    wait_free();
    if (inject_alive(g_broken, MEDIA) && (!stopping() || in_the_way_at_once() == GATE_FREE)) {
        logf_("display: restarting %s (%d)", MEDIA, (int)g_broken);
        __system_property_set("ctl.restart", MEDIA);
        if (!stopping()) sleep_ms(SETTLED_MS);          /* it connects to the camera: settle_camera() */
    }
    g_broken = 0;
}

static int display_given_up(pid_t p) { return g_broken || (p == g_disp_failed && g_disp_tries >= 3); }

/* Called even when our library is mapped there already: only rvw_display_arm()'s answer says
 * the hook is armed (a second call just re-reads the file). Three tries per process: every
 * try stops all of its threads. */
static int arm_display(void) {
    pid_t p = inject_find(MEDIA);
    if (!p) {
        logf_("display: no %s running", MEDIA);
        return -1;
    }
    if (p != g_disp_failed) g_disp_tries = 0;
    if (g_disp_tries >= 3) return -1;
    char err[200];
    long r = -1;
    int rc = inject_call(p, g_lib, "rvw_display_arm", g_disp_conf, 3000, &r, err, sizeof err);
    if (rc < 0 || r != 0) {
        logf_("display: injecting into %s (%d) failed: %s (%ld)%s", MEDIA, (int)p, err[0] ? err : "arm", r,
              rc == -2 ? "; registers not restored" : "");
        g_disp_failed = p;
        if (rc == -2) g_broken = p;
        if (++g_disp_tries == 3) logf_("display: giving up on %s (%d): no crop", MEDIA, (int)p);
        return -1;
    }
    logf_("display: armed in %s (%d)", MEDIA, (int)p);
    g_media = p;
    g_media_armed = now_ms();
    return 0;
}

/* ---- the camera -------------------------------------------------------------------------- */

/* Inject into a camera that started at `seen` (ms): camera.c has to be in before the sensor
 * probe (~1 s), and the remote dlopen aborts the camera while it is inside a dlopen of its
 * own; ~600 ms after the start is the quiet window (measured). */
static int arm_camera(pid_t pid, long seen) {
    long wait = seen + 600 - now_ms();
    if (wait > 0) sleep_ms(wait);
    pid_t again = inject_find(CAMERA);
    if (again != pid) {
        logf_("camera: pid changed %d -> %d before the injection", (int)pid, (int)again);
        return -1;
    }
    char err[200];
    long r = -1;
    int rc = inject_call(pid, g_lib, "camfov_arm", g_cam_conf, 2000, &r, err, sizeof err);
    if (rc < 0 || r != 0) {
        logf_("camera: injecting into %d failed: %s (%ld)%s", (int)pid, err[0] ? err : "arm", r,
              rc == -2 ? "; registers not restored" : "");
        return -1;
    }
    /* A patch that does not fit makes the camera abort within a few seconds. */
    for (int i = 0; i < 40 && !stopping(); i++) {
        sleep_ms(100);
        if (inject_find(CAMERA) != pid) {
            logf_("camera: %d died after the injection", (int)pid);
            return -1;
        }
    }
    logf_("camera: %s mode in %d", g_mode->name, (int)pid);
    g_cam = pid;
    g_cam_armed = now_ms();
    return 0;
}

/* A new camera process: the one init starts after `old` is gone. */
static pid_t wait_camera(pid_t old, long ms, long *seen) {
    long end = now_ms() + ms;
    while (now_ms() < end && !stopping()) {
        pid_t p = inject_find(CAMERA);
        if (p && p != old) {
            *seen = now_ms();
            return p;
        }
        sleep_ms(5);
    }
    return 0;
}

/* Wait until the camera can be restarted. The media server crashes when it goes away under an open
 * Real View; the rest is gate.h's. The media server connects to a camera 3 to 6 s after
 * its start, and exits if the camera goes away in the middle of that: a new one settles first.
 * Something can come in the way meanwhile. */
static void settle_camera(void) {
    wait_free();
    long left;
    pid_t p = inject_find(CAMERA);
    if (!stopping() && p && (left = SETTLED_MS - age_ms(p)) > 0 && left <= SETTLED_MS) sleep_ms(left);
    wait_free();
}

/* Stopping (tgd kills us 3 s after SIGTERM): no waiting, and ctl.restart, which init completes
 * for a camera that is still exiting, where a ctl.start would be ignored. */
static void restart_camera(void) {
    __system_property_set("ctl.stop", CAMERA);
    for (int i = 0; i < 40 && !stopping() && inject_find(CAMERA); i++) sleep_ms(50);
    if (!stopping()) sleep_ms(1000);
    if (prop_flag("dji.camera_service") != 0) __system_property_set(stopping() ? "ctl.restart" : "ctl.start", CAMERA);
}

/* Restart the camera with our library in it; a few tries, the window is narrow. */
static int apply_camera(void) {
    for (int attempt = 1; attempt <= 4 && !stopping(); attempt++) {
        if (prop_flag("dji.camera_service") == 0) {
            logf_("camera: switched off by the firmware (dji.camera_service = 0), waiting");
            return -1;
        }
        settle_camera();
        if (stopping()) break;
        pid_t old = inject_find(CAMERA);
        restart_camera();
        long seen = 0;
        pid_t p = wait_camera(old, 8000, &seen);
        if (!p) {
            logf_("camera: did not come back after the restart");
            continue;
        }
        if (arm_camera(p, seen) == 0) return 0;
        logf_("camera: attempt %d missed the window", attempt);
    }
    return -1;
}

/* One ctl.restart, not stop + start: init completes it even if we are killed right after
 * (tgd allows 3 s after SIGTERM). 0 once the crop is off and no camera carries our library.
 * Told to end with something in the way, the camera keeps the wide mode until the next start of
 * the program (rvw.c sees the state file) or of the goggles: only the crop is off. */
static int back_to_stock(const char *why) {
    logf_("back to stock: %s", why);
    if (!stopping() && has_any_lib(inject_find(CAMERA))) settle_camera();
    if (g_handover) return 0;                           /* the new instance decides */
    int rc;
    for (int i = 0; (rc = set_display("off", 0)) < 0 && i < 2; i++) sleep_ms(50);
    pid_t cam = inject_find(CAMERA);
    int way = stopping() && has_any_lib(cam) ? in_the_way_at_once() : GATE_FREE;
    if (way != GATE_FREE) {
        logf_("the camera is not restarted now (%s)", gate_says(way));
        return -1;
    }
    if (has_any_lib(cam)) {
        __system_property_set("ctl.restart", CAMERA);
        int i;
        for (i = 0; i < 40 && inject_find(CAMERA) == cam; i++) sleep_ms(50);
        if (i == 40) {
            logf_("camera: %d still runs our library after the restart request", (int)cam);
            rc = -1;
        }
    }
    g_cam = 0;
    if (rc < 0) logf_("stock is not fully restored");
    else {
        char state[300];
        snprintf(state, sizeof state, "%s/%s", g_run, TG_REALVIEW_WIDE_STATE_FILE);
        unlink(state);                                  /* nothing left over (rvw.c) */
        if (!atomic_load(&g_crop_left) && !cropped()) unlink(g_crop_on);
    }
    return rc;
}

/* DJI restarted the camera (its power scripts do): the new one is stock. 1: look again at once
 * (a camera that missed the mode), -1: gave up, back to stock. */
static int check_camera(void) {
    static int failures, crashes;
    static long fail_t0, crash_t0;
    long seen = now_ms();
    pid_t p = g_cam && inject_alive(g_cam, CAMERA) ? g_cam : inject_find(CAMERA);
    /* init says "running" right after its fork, before the exec gives the process its name */
    if (!p && svc_running(CAMERA_PROP)) p = wait_camera(0, 1000, &seen);
    if (p == g_cam) return 0;
    set_display("off", g_swap);
    /* A camera that dies soon after getting the mode is the mode's fault: twice in two
     * minutes and it stays stock (every crash also costs a core dump in /blackbox). */
    if (g_cam && now_ms() - g_cam_armed < 60000) {
        if (!crash_t0 || now_ms() - crash_t0 > 120000) {
            crash_t0 = now_ms();
            crashes = 0;
        }
        logf_("camera: %d ended %ld s after getting the mode", (int)g_cam, (now_ms() - g_cam_armed) / 1000);
        if (++crashes >= 2) {
            back_to_stock("the camera does not survive this mode");
            return -1;
        }
    }
    g_cam = 0;
    g_crop_failures = 0;
    if (!p) return 0;                                   /* off for now: wait for it */
    /* the camera's first second is the only time for it: later it has to be started again */
    bool fresh = age_ms(p) < 500 && in_the_way_at_once() == GATE_FREE;
    logf_("camera: restarted by the firmware (%d)%s", (int)p, fresh ? "" : ", the mode comes later");
    if ((fresh && arm_camera(p, seen) == 0) || apply_camera() == 0) {
        say("", false);
        g_crop_failures = set_display(g_mode->crop, g_swap) < 0;
        return 0;
    }
    if (!fail_t0 || now_ms() - fail_t0 > 120000) {
        fail_t0 = now_ms();
        failures = 0;
    }
    if (++failures >= 3) {
        back_to_stock("the camera keeps failing");
        return -1;
    }
    return 1;
}

/* ---- noticing changes -------------------------------------------------------------------- */

/* One thread per init state property (init.svc.<service>), asleep in a futex on the property's
 * serial until init changes it: a service starts, stops or restarts. No wakeups while nothing
 * happens. A property not set since boot is waited for on the global serial, which every
 * property change wakes, until it appears. */
static void *watch_prop(void *name) {
    const prop_info *pi;
    uint32_t s = 0;
    while (!(pi = __system_property_find(name))) __system_property_wait(NULL, s, &s, NULL);
    s = 0;                                              /* 0 fetches the current serial and wakes once */
    for (;;)
        if (__system_property_wait(pi, s, &s, NULL)) wake();
    return NULL;
}

/* The media server's: its end is seen here at once, whatever the main thread waits for. */
static void *watch_media(void *name) {
    const prop_info *pi;
    uint32_t s = 0;
    while (!(pi = __system_property_find(name))) __system_property_wait(NULL, s, &s, NULL);
    s = 0;
    for (pid_t known = 0;;) {
        if (!__system_property_wait(pi, s, &s, NULL)) continue;
        if (known && !inject_alive(known, MEDIA)) {
            known = 0;
            if (cropped()) {
                atomic_store(&g_crop_left, true);
                crop_off_at_once();
            }
        }
        /* init says "running" before the process has its name */
        for (int i = 0; !known && i < 100 && svc_running(name); i++) {
            if ((known = inject_find(MEDIA))) break;
            struct timespec t = {0, 20000000L};
            nanosleep(&t, NULL);
        }
        wake();
    }
    return NULL;
}

/* The signals stay with the main thread, whose sleeps they cut short. */
static int start_watch(void) {
    static const char media[] = MEDIA_PROP;
    const char *props[] = {CAMERA_PROP, media, UI_PROP};
    g_wake = eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK);
    if (g_wake < 0) return -1;
    sigset_t ours, old;
    sigemptyset(&ours);
    sigaddset(&ours, SIGTERM);
    sigaddset(&ours, SIGINT);
    sigaddset(&ours, SIGUSR1);
    pthread_sigmask(SIG_BLOCK, &ours, &old);
    int rc = 0;
    for (unsigned i = 0; i < sizeof props / sizeof props[0]; i++) {
        pthread_t t;
        if (pthread_create(&t, NULL, props[i] == media ? watch_media : watch_prop, (void *)props[i]) == 0) pthread_detach(t);
        else rc = -1;
    }
    pthread_sigmask(SIG_SETMASK, &old, NULL);
    return rc;
}

/* *t: the poll timeout so far (-1: none); due in `ms` at the latest. */
static void due_in(long *t, long ms) {
    if (ms < 0) ms = 0;
    if (*t < 0 || ms < *t) *t = ms;
}

/* ---- the setting and the single instance ------------------------------------------------- */

/* The newest request wins: its instance asks the running one to hand over (SIGUSR1: leave
 * everything as it is), then takes the lock. The lock file says "<pid> <stamp> <boot id>" of the
 * newest request that got it (an older file only "<pid>"); a request older than that one is
 * stale (-2) and touches nothing. Stamp 0 (started by hand) is never stale. The stamps are
 * CLOCK_BOOTTIME (rvw.c), so they only compare within one boot; the file is on /data. */
static int take_lock(long long stamp) {
    char path[300], boot[40] = "";
    int bfd = open(TG_REALVIEW_WIDE_BOOT_ID_FILE, O_RDONLY | O_CLOEXEC);
    if (bfd >= 0) {
        (void)!read(bfd, boot, sizeof boot - 1);
        close(bfd);
        boot[strcspn(boot, "\n")] = 0;
    }
    snprintf(path, sizeof path, "%s/%s", g_run, TG_REALVIEW_WIDE_LOCK_FILE);
    int fd = open(path, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0) return -1;
    pid_t signalled = 0;
    long long newest = 0;
    for (int i = 0, locked = 0;; i++) {
        char b[96] = {0}, rec_boot[40] = "";
        int pid = 0;
        long long rec = 0;
        (void)!pread(fd, b, sizeof b - 1, 0);
        if (sscanf(b, "%d %lld %39s", &pid, &rec, rec_boot) < 3 || !boot[0] || strcmp(rec_boot, boot)) rec = 0;
        newest = rec;
        if (stamp && stamp < rec) {
            close(fd);
            return -2;
        }
        if (locked) break;
        if (flock(fd, LOCK_EX | LOCK_NB) == 0) {
            locked = 1;                                 /* read the record again, under the lock */
            continue;
        }
        if (i == 100) {
            close(fd);
            return -1;
        }
        if (pid > 1 && pid != signalled) kill(signalled = pid, SIGUSR1);
        sleep_ms(100);
    }
    char b[96];
    int n = snprintf(b, sizeof b, "%d %lld %s\n", (int)getpid(), stamp > newest ? stamp : newest, boot[0] ? boot : "-");
    if (ftruncate(fd, 0) == 0) (void)!pwrite(fd, b, (size_t)n, 0);
    return fd;
}

int main(int argc, char **argv) {
    const char *run = getenv("TG_RUN_DIR");
    if (!run || !*run) {
        fprintf(stderr, "realview_wide: start it through tinkerglass (TG_RUN_DIR)\n");
        return 2;
    }
    snprintf(g_run, sizeof g_run, "%s", run);
    /* <root>/run/<mod> -> <root> */
    snprintf(g_root, sizeof g_root, "%s", run);
    for (int i = 0; i < 2; i++) {
        char *s = strrchr(g_root, '/');
        if (!s) return 2;
        *s = 0;
    }
    radio_boot_id(TG_REALVIEW_WIDE_BOOT_ID_FILE, g_boot, sizeof g_boot);
    snprintf(g_status, sizeof g_status, "%s/status", g_run);
    snprintf(g_crop_on, sizeof g_crop_on, "%s/%s", g_run, TG_REALVIEW_WIDE_CROP_FILE);
    snprintf(g_mark, sizeof g_mark, "%s/%s", g_run, TG_REALVIEW_WIDE_MARK_FILE);
    snprintf(g_no_mend, sizeof g_no_mend, "%s/%s", g_run, TG_REALVIEW_WIDE_NO_MEND_FILE);
    snprintf(g_log, sizeof g_log, "%s/%s", g_run, TG_REALVIEW_WIDE_LOG_FILE);
    snprintf(g_cam_conf, sizeof g_cam_conf, "%s/%s", g_run, TG_REALVIEW_WIDE_CAMERA_CONF);
    snprintf(g_disp_conf, sizeof g_disp_conf, "%s/%s", g_run, TG_REALVIEW_WIDE_DISPLAY_CONF);
    snprintf(g_view, sizeof g_view, "%s/%s", g_run, TG_REALVIEW_WIDE_VIEW_FILE);
    snprintf(g_room, sizeof g_room, "%s/run/display/room", g_root);
    snprintf(g_wait, sizeof g_wait, "%s/run/display/cameras.wait", g_root);

    /* <files>/bin/realview_wide -> <files>/realview_wide.so */
    char exe[256];
    ssize_t n = readlink("/proc/self/exe", exe, sizeof exe - 1);
    if (n <= 0) return 2;
    exe[n] = 0;
    snprintf(g_exe, sizeof g_exe, "%s", exe);
    if (argc == 3 && !strcmp(argv[1], "--crop-off")) return crop_off_child(argv[2]);
    for (int i = 0; i < 2; i++) {
        char *s = strrchr(exe, '/');
        if (!s) return 2;
        *s = 0;
    }
    snprintf(g_lib, sizeof g_lib, "%s%s", exe, LIB_NAME);

    /* the settings as the loader read them, and when (rvw.c): one reader for both */
    g_mode = &MODES[0];
    for (unsigned i = 0; argc > 1 && i < sizeof MODES / sizeof MODES[0]; i++)
        if (!strcmp(argv[1], MODES[i].name)) g_mode = &MODES[i];

    g_swap = argc > 3 && !strcmp(argv[3], "drone");
    g_soft = argc > 4 && !strcmp(argv[4], "soft");

    int lock = take_lock(argc > 2 ? atoll(argv[2]) : 0);
    if (lock == -2) {
        logf_("stale request, ignoring");
        return 0;
    }
    if (lock < 0) {
        logf_("another instance holds the lock: giving up");
        return 1;
    }
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = on_term;
    sigaction(SIGTERM, &sa, NULL);
    sigaction(SIGINT, &sa, NULL);
    sa.sa_handler = on_handover;
    sigaction(SIGUSR1, &sa, NULL);
    signal(SIGPIPE, SIG_IGN);
    inject_set_cancel(&g_stop);

    char build[PROP_VALUE_MAX] = {0};
    __system_property_get("ro.dji.build.version", build);
    logf_("mode %s, %s fills the PiP view%s (build %s)", g_mode->name, g_swap ? "the drone" : "the cameras", g_soft ? ", the room soft" : "", build);

    /* A media server that cropped is gone, and no program was there to see it */
    if (cropped() && !has_any_lib(inject_find(MEDIA))) atomic_store(&g_crop_left, true);

    if (!g_mode->camera && !g_swap && !g_soft) {
        while (atomic_load(&g_crop_left) && !stopping()) {
            wait_free();
            if (!stopping()) crop_off_later();
        }
        int rc = back_to_stock("the setting");
        if (!g_handover) last_word();
        return rc < 0;
    }
    if (strcmp(build, BUILD_TESTED)) {
        logf_("the patches are for %s: staying stock", BUILD_TESTED);
        back_to_stock("other firmware");
        if (!stopping()) say("Not used: unknown goggles firmware", true);
        return 1;
    }
    if (g_mode->camera) {
        char conf[1200];                                 /* camera.c logs here too */
        snprintf(conf, sizeof conf, "%slog = %s\n", g_mode->camera, g_log);
        if (write_file(g_cam_conf, conf) < 0) {
            logf_("cannot write %s: %s", g_cam_conf, strerror(errno));
            return 1;
        }
    }

    /* A camera that already runs this mode (a handover from the previous instance) stays, with
     * the time it got the mode: "<pid> <mode> <armed ms, CLOCK_MONOTONIC>". */
    char state[300], cur[96] = "", cur_mode[16] = "";
    snprintf(state, sizeof state, "%s/%s", g_run, TG_REALVIEW_WIDE_STATE_FILE);
    int sfd = open(state, O_RDONLY | O_CLOEXEC);
    if (sfd >= 0) {
        (void)!read(sfd, cur, sizeof cur - 1);
        close(sfd);
    }
    int cur_pid = 0;
    long cur_armed = 0;
    pid_t cam = inject_find(CAMERA);
    bool runs = g_mode->camera && cam && has_lib(cam) &&
        sscanf(cur, "%d %15s %ld", &cur_pid, cur_mode, &cur_armed) == 3 && cur_pid == (int)cam &&
        !strcmp(cur_mode, g_mode->name);
    if (!runs) {
        set_display("off", g_swap);
        wait_free();
    }
    /* before the camera goes away (display.c, hook_channel), and not while a new one sends its
     * first frames: stopping the media server's threads then has crashed it */
    while (!runs && !stopping() && arm_display() < 0 && !stopping() && g_disp_tries && !display_given_up(g_disp_failed) &&
           inject_alive(g_disp_failed, MEDIA)) wait_free();     /* gone: the loop below arms the next one */
    if (g_broken) {
        restart_broken_media();
        back_to_stock("the media server did not take the code");
        if (!stopping()) say("Not used: DJI video service not compatible", true);
        else if (!g_handover) last_word();
        return 1;
    }
    if (!g_mode->camera) {
        back_to_stock("the camera");
    } else if (runs) {
        g_cam = cam;
        g_cam_armed = cur_armed;
        logf_("camera: %d already runs %s", (int)cam, g_mode->name);
    } else if (apply_camera() < 0) {
        bool failed = !stopping();
        back_to_stock("the camera did not take the mode");
        if (failed && !stopping()) say("Not used: camera start failed. DJI view active", true);
        else if (!g_handover) last_word();
        return failed;
    }
    g_crop_failures = set_display(g_mode->crop, g_swap) < 0;
    say("", false);
    ask_to_close(false);

    if (start_watch() < 0) {
        logf_("cannot watch the services: %s", strerror(errno));
        back_to_stock("no watch");
        if (!stopping()) say("Not used: camera status not available. DJI view active", true);
        return 1;
    }

    /* Idle cost: none. Each pass runs when a watched service changes state, on a signal, or
     * while a retry or the UI's grace period is due. */
    long crop_due = 0, timeout = 0;                     /* the first pass looks at everything */
    bool gave_up = false;
    int media_deaths = 0;
    long media_death_t0 = 0;
    pid_t written = -1;
    while (!stopping()) {
        if (g_cam != written) {                         /* for the next instance (handover) */
            char want_state[96];
            snprintf(want_state, sizeof want_state, "%d %s %ld\n", (int)g_cam, g_mode->name, g_cam_armed);
            write_file(state, g_cam ? want_state : "");
            written = g_cam;
        }
        struct pollfd w = {g_wake, POLLIN, 0};
        if (poll(&w, 1, (int)timeout) > 0) {
            uint64_t v;
            (void)!read(g_wake, &v, sizeof v);
        }
        if (stopping()) break;
        timeout = -1;

        int cam = g_mode->camera ? check_camera() : 0;
        if (cam < 0) {
            gave_up = true;
            break;
        }
        if (stopping()) break;
        if (cam > 0) due_in(&timeout, 0);
        /* Without the crop the picture has a flickering band: a mode that cannot show it goes. */
        if (g_crop_failures && now_ms() >= crop_due) {
            crop_due = now_ms() + 1000;
            if (set_display(g_mode->crop, g_swap) == 0) g_crop_failures = 0;
            else if (++g_crop_failures >= 5) {
                back_to_stock("cannot publish the crop");
                gave_up = true;
                break;
            }
        }
        if (g_crop_failures) due_in(&timeout, crop_due - now_ms());
        /* One that dies soon after it got the code: twice in two minutes and it is left alone. */
        if (g_media && !inject_alive(g_media, MEDIA)) {
            long lived = now_ms() - g_media_armed;
            g_media = 0;
            logf_("display: the media server ended %ld s after arming", lived / 1000);
            if (lived < 60000) {
                if (!media_deaths || now_ms() - media_death_t0 > 120000) {
                    media_death_t0 = now_ms();
                    media_deaths = 0;
                }
                if (++media_deaths >= 2) {
                    back_to_stock("the media server does not survive this mode");
                    gave_up = true;
                    break;
                }
            }
        }
        if (atomic_load(&g_crop_left)) {
            if (in_the_way() == GATE_FREE) crop_off_later();
            due_in(&timeout, 1000);
        }
        /* The media server came back: it has lost the crop hook. Until nothing is in the way it goes
         * without: arming stops all its threads for a moment, and it may be drawing a flight. */
        pid_t m = g_media && inject_alive(g_media, MEDIA) ? g_media : inject_find(MEDIA);
        if (m && m != g_media && !display_given_up(m)) {
            /* before the wait: Home may be about to open its room, which then stays open */
            ask_home(true);
            sleep_ms(1000);
            if (!stopping() && in_the_way() == GATE_FREE) arm_display();
            if (g_broken) {
                restart_broken_media();
                back_to_stock("the media server did not take the code");
                gave_up = true;
                break;
            }
        }
        /* not armed yet, or init's "running" before the exec: try again in a second */
        const bool lacks = m ? m != g_media && !display_given_up(m) : svc_running(MEDIA_PROP);
        ask_home(lacks);
        if (lacks) due_in(&timeout, 1000);
        /* Session over (tg stop), or the mod removed: nothing must outlive it. */
        long missing = ui_missing_ms();
        if (missing > UI_MISSING_MS) {
            g_term = g_stop = 1;                        /* nobody to wait for: as when it is stopped */
            break;
        }
        if (missing) due_in(&timeout, UI_MISSING_MS + 2 - missing);
    }
    if (gave_up && !stopping()) say("Not used: camera error. DJI view active", true);
    else if (!g_handover) last_word();
    if (g_term) back_to_stock("stopped");
    else if (g_handover) logf_("handing over to the new instance");
    close(lock);
    return 0;
}
