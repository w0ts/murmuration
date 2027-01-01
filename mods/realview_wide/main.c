/*
 * realview_wide — the mod's program: puts our part into DJI's media server and keeps it there, for the soft room behind Home.
 *
 * Two DJI processes: dji_media_server gets our library (the mod's preload .so) by injection (inject.c): display.c and soft.c. The
 * camera service is left alone. Up to 0.7.2 there was a setting "wide", which loaded code into it, too: the picture then covered 72 %
 * of the width, and the option is gone. A camera that still runs that code (another version was loaded without a restart of the
 * goggles) is started anew, and a crop left on the plane is taken off. A stored "wide" is not read by anybody.
 *
 * Nothing of this is done while an aircraft is linked or may be flying, a receiver runs or the camera
 * view is open (gate.h): it waits, and the log says for what. Nothing is written outside our run folder.
 *
 * Started by the preload (rvw.c) when the UI starts and when Home's wish changes, with the
 * wish and the time of the request as arguments; one instance at a time, the newest request
 * wins. With a soft room it stays and goes in again when DJI restarts the media server.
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

#include "armed.h"
#include "gate.h"
#include "inject.h"
#include "plane.h"
#include "tg_realview_wide_contract.h"

#define CAMERA TG_REALVIEW_WIDE_CAMERA_PROCESS
#define MEDIA TG_REALVIEW_WIDE_MEDIA_PROCESS
#define UI TG_REALVIEW_WIDE_UI_PROCESS
#define MEDIA_PROP TG_REALVIEW_WIDE_MEDIA_SERVICE_PROP
#define UI_PROP TG_REALVIEW_WIDE_UI_SERVICE_PROP
#define LIB_NAME "/realview_wide.so"
/* The main thread of BUILD_TESTED's media server sleeps in a loop, usleep(200000): there it holds no lock. usleep() returns to here. */
static const struct inject_rest MEDIA_REST = {"/system/bin/dji_media_server", 0xc1c0};
#define NO_REST_MAX 60                  /* so many looks in a row found it elsewhere: given up */
/* display.c's offsets belong to this build. */
#define BUILD_TESTED TG_REALVIEW_WIDE_BUILD_TESTED

static char g_root[256], g_boot[64], g_crop_on[300];
static char g_mark[300], g_no_mend[300], g_exe[256];
static atomic_bool g_crop_left;       /* a media server died and its crop may still be on the plane */
static char g_run[256], g_lib[300], g_log[300], g_disp_conf[300], g_view[300], g_armed[300];
static int g_swap;                    /* the drone's picture fills the PiP view */
static bool g_soft;                   /* the room behind Home may be softened */
static char g_room[300], g_wait[300];
static volatile sig_atomic_t g_term, g_handover, g_stop;   /* g_stop: either of them */
static pid_t g_media;                 /* the media server that carries our library */
static int g_conf_failures;           /* display.conf is not written yet: tries so far */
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

static int set_display(int swap) {
    char text[1400];
    snprintf(text, sizeof text, "crop = off\nswap = %d\nonly = %s\nmark = %s\nroom = %s\nlog = %s\n", swap, g_view, g_mark, g_soft ? g_room : "", g_log);
    if (write_file(g_disp_conf, text) == 0) return 0;
    logf_("cannot write %s: %s", g_disp_conf, strerror(errno));
    return -1;
}

static int svc_running(const char *prop) {
    char v[PROP_VALUE_MAX] = {0};
    __system_property_get(prop, v);
    return !strcmp(v, "running");
}

/* Any build's library: the UI carries the mod. */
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
            was = why;
        }
        if (ui_missing_ms() > UI_MISSING_MS) {
            logf_("the UI runs without the mod: not waiting any more");
            g_term = g_stop = 1;
            return;
        }
        sleep_ms(GATE_LOOK_MS);
    }
}

/* When process `pid` began, in ticks since the boot; -1 if it is gone. */
static long long began(pid_t pid) {
    char path[32], b[512] = "";
    snprintf(path, sizeof path, "/proc/%d/stat", (int)pid);
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    (void)!read(fd, b, sizeof b - 1);
    close(fd);
    char *p = strrchr(b, ')');
    for (int field = 2; p && field < 22; field++) p = strchr(p + 1, ' ');       /* starttime */
    return p ? atoll(p) : -1;
}

/* How long it has run, in ms; -1 if it is gone. */
static long age_ms(pid_t pid) {
    const long long ticks = began(pid);
    if (ticks < 0) return -1;
    struct timespec t;
    clock_gettime(CLOCK_BOOTTIME, &t);
    return t.tv_sec * 1000L + t.tv_nsec / 1000000L - ticks * 1000 / sysconf(_SC_CLK_TCK);
}

/* ---- the display crop -------------------------------------------------------------------- */

static pid_t g_disp_failed;
static int g_disp_tries, g_no_rest;
static bool g_died;                   /* a media server ended while our part went in */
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
    atomic_store(&g_crop_left, false);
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
        tries = 0;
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

static void media_has_it(pid_t p) {
    g_media = p;
    g_media_armed = now_ms();
}

/* This version is in the media server `p`, and works there. word: what is noted once it is; "" when that cannot be told */
static bool already_in(pid_t p, char *word, size_t len) {
    if (!p || !armed_word(word, len, g_boot, (int)p, began(p), g_lib)) {
        word[0] = 0;
        return false;
    }
    if (!armed_is(g_armed, word) || !has_any_lib(p)) return false;
    logf_("display: already in %s (%d)", MEDIA, (int)p);
    media_has_it(p);
    return true;
}

/* Our part goes into a process once (armed.h); display.conf, written before, reaches one that is there. Three tries per process.
 * Only its main thread is stopped, in the nap of its loop: DJI's encoder nearly always runs, and any stop of its thread breaks it. */
static int arm_display(void) {
    pid_t p = inject_find(MEDIA);
    if (!p) {
        logf_("display: no %s running", MEDIA);
        return -1;
    }
    char word[200];
    if (already_in(p, word, sizeof word)) return 0;
    if (p != g_disp_failed) g_disp_tries = g_no_rest = 0;
    if (g_disp_tries >= 3) return -1;
    char err[200];
    long r = -1;
    const long from = now_ms();
    int rc = inject_call(p, &MEDIA_REST, g_lib, "rvw_display_arm", g_disp_conf, 3000, &r, err, sizeof err);
    if (rc == -3 && (stopping() || ++g_no_rest < NO_REST_MAX)) {
        if (g_no_rest == 1) logf_("display: %s (%d): %s, trying again", MEDIA, (int)p, err);
        g_disp_failed = p;
        return -1;
    }
    if (rc < 0 || r != 0) {
        logf_("display: injecting into %s (%d) failed: %s (%ld)%s", MEDIA, (int)p, err[0] ? err : "arm", r,
              rc == -2 ? "; cut short in our call" : "");
        g_disp_failed = p;
        if (rc == -2) g_broken = p;
        if (rc == -1 && !inject_alive(p, MEDIA)) g_died = true;
        if (rc == -3) g_disp_tries = 2;                 /* a minute was enough */
        if (++g_disp_tries == 3) logf_("display: giving up on %s (%d): no part of ours", MEDIA, (int)p);
        return -1;
    }
    logf_("display: armed in %s (%d), %ld ms", MEDIA, (int)p, now_ms() - from);
    if (!word[0] || write_file(g_armed, word) < 0) logf_("display: cannot note that it is in");
    media_has_it(p);
    return 0;
}

/* A media server ended `lived` ms after it got the code, or while it did. True: the second one in two minutes, it is left alone. */
static bool dies_of_it(long lived) {
    static int deaths;
    static long first;
    if (lived >= 60000) return false;
    if (!deaths || now_ms() - first > 120000) {
        first = now_ms();
        deaths = 0;
    }
    return ++deaths >= 2;
}

/* ---- the camera -------------------------------------------------------------------------- */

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

/* One ctl.restart, not stop + start: init completes it even if we are killed right after
 * (tgd allows 3 s after SIGTERM). 0 once the crop is off and no camera carries our library.
 * Told to end with something in the way, a camera with the wide mode keeps it until the next start of
 * the program (rvw.c sees the state file) or of the goggles: only the crop is off. */
static int back_to_stock(const char *why) {
    logf_("back to stock: %s", why);
    if (!stopping() && has_any_lib(inject_find(CAMERA))) settle_camera();
    if (g_handover) return 0;                           /* the new instance decides */
    int rc;
    for (int i = 0; (rc = set_display(0)) < 0 && i < 2; i++) sleep_ms(50);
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
    if (rc < 0) logf_("stock is not fully restored");
    else {
        char state[300];
        snprintf(state, sizeof state, "%s/%s", g_run, TG_REALVIEW_WIDE_STATE_FILE);
        unlink(state);                                  /* nothing left over (rvw.c) */
        if (!atomic_load(&g_crop_left) && !cropped()) unlink(g_crop_on);
    }
    return rc;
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
    const char *props[] = {media, UI_PROP};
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
    snprintf(g_crop_on, sizeof g_crop_on, "%s/%s", g_run, TG_REALVIEW_WIDE_CROP_FILE);
    snprintf(g_mark, sizeof g_mark, "%s/%s", g_run, TG_REALVIEW_WIDE_MARK_FILE);
    snprintf(g_no_mend, sizeof g_no_mend, "%s/%s", g_run, TG_REALVIEW_WIDE_NO_MEND_FILE);
    snprintf(g_log, sizeof g_log, "%s/%s", g_run, TG_REALVIEW_WIDE_LOG_FILE);
    snprintf(g_disp_conf, sizeof g_disp_conf, "%s/%s", g_run, TG_REALVIEW_WIDE_DISPLAY_CONF);
    snprintf(g_view, sizeof g_view, "%s/%s", g_run, TG_REALVIEW_WIDE_VIEW_FILE);
    snprintf(g_armed, sizeof g_armed, "%s/%s", g_run, ARMED_FILE);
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

    /* what is wanted, and since when (rvw.c) */
    g_swap = argc > 2 && !strcmp(argv[2], "drone");
    g_soft = argc > 3 && !strcmp(argv[3], "soft");

    int lock = take_lock(argc > 1 ? atoll(argv[1]) : 0);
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
    logf_("%s the PiP view%s (build %s)", g_swap ? "the drone fills" : "the cameras fill", g_soft ? ", the room soft" : "", build);

    /* A media server that cropped is gone, and no program was there to see it */
    if (cropped() && !has_any_lib(inject_find(MEDIA))) atomic_store(&g_crop_left, true);

    if (!g_swap && !g_soft) {
        while (atomic_load(&g_crop_left) && !stopping()) {
            wait_free();
            if (!stopping()) crop_off_later();
        }
        return back_to_stock("nothing is wanted") < 0;
    }
    if (strcmp(build, BUILD_TESTED)) {
        logf_("the patches are for %s: staying stock", BUILD_TESTED);
        back_to_stock("other firmware");
        return 1;
    }
    set_display(g_swap);
    char word[200];
    const bool there = already_in(inject_find(MEDIA), word, sizeof word);      /* then the file is enough: nothing to wait for */
    if (!there) wait_free();
    /* before the camera goes away (display.c, hook_channel), and not while a new one sends its first frames */
    while (!there && !stopping() && arm_display() < 0 && !stopping() && (g_disp_tries || g_no_rest) && !display_given_up(g_disp_failed) &&
           inject_alive(g_disp_failed, MEDIA)) wait_free();     /* gone: the loop below arms the next one */
    if (g_broken) {
        restart_broken_media();
        back_to_stock("the media server did not take the code");
        return 1;
    }
    back_to_stock("the camera");                        /* one that an earlier version made wide */
    g_conf_failures = set_display(g_swap) < 0;
    ask_to_close(false);

    if (start_watch() < 0) {
        logf_("cannot watch the services: %s", strerror(errno));
        back_to_stock("no watch");
        return 1;
    }

    /* Idle cost: none. Each pass runs when a watched service changes state, on a signal, or
     * while a retry or the UI's grace period is due. */
    long conf_due = 0, timeout = 0;                     /* the first pass looks at everything */
    while (!stopping()) {
        struct pollfd w = {g_wake, POLLIN, 0};
        if (poll(&w, 1, (int)timeout) > 0) {
            uint64_t v;
            (void)!read(g_wake, &v, sizeof v);
        }
        if (stopping()) break;
        timeout = -1;

        if (g_conf_failures && now_ms() >= conf_due) {
            conf_due = now_ms() + 1000;
            if (set_display(g_swap) == 0) g_conf_failures = 0;
            else if (++g_conf_failures >= 5) {
                back_to_stock("cannot write display.conf");
                break;
            }
        }
        if (g_conf_failures) due_in(&timeout, conf_due - now_ms());
        if (g_died || (g_media && !inject_alive(g_media, MEDIA))) {
            const long lived = g_died ? 0 : now_ms() - g_media_armed;
            g_died = false;
            g_media = 0;
            logf_("display: the media server ended %ld s after arming", lived / 1000);
            if (dies_of_it(lived)) {
                back_to_stock("the media server does not survive our part");
                break;
            }
        }
        if (atomic_load(&g_crop_left)) {
            if (in_the_way() == GATE_FREE) crop_off_later();
            due_in(&timeout, 1000);
        }
        /* The media server came back: it has lost our hooks. Until nothing is in the way it goes
         * without: arming holds its main thread for a moment, and it may be drawing a flight. */
        pid_t m = g_media && inject_alive(g_media, MEDIA) ? g_media : inject_find(MEDIA);
        if (m && m != g_media && !display_given_up(m)) {
            /* before the wait: Home may be about to open its room, which then stays open */
            ask_home(true);
            sleep_ms(1000);
            if (!stopping() && in_the_way() == GATE_FREE) arm_display();
            if (g_broken) {
                restart_broken_media();
                back_to_stock("the media server did not take the code");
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
    if (g_term) back_to_stock("stopped");
    else if (g_handover) logf_("handing over to the new instance");
    close(lock);
    return 0;
}
