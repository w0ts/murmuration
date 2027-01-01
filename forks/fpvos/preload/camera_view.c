/*
 * camera_view.c: DJI's camera view (a double tap on the goggles) and a session, DJI's UI's side; include/camera_view.h says why.
 *
 * While a session runs a tap is held until the receiver has given the plane (include/fpvos_screen.h), and dropped, with a word to the pilot, when it
 * cannot. Also dropped for a moment after the end. The lock is held for as long as the view is open, with a session or without: a receiver that
 * starts meanwhile waits, and the view is closed for it once. Back, which the receiver keeps from DJI's UI then, closes it, too.
 *
 * Other mods have hooks of their own on the same functions, one behind the other; each passes on what it does not drop.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <fcntl.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "camera_back.h"
#include "camera_guard.h"
#include "camera_view.h"
#include "fpvos_sym.h"

#define VLV_TOGGLE   "_ZN16VirtualLvManager32triggerVirtualToggleRequestByIMUEv"
#define VST_TOGGLE   "_ZN10VstManager29triggerNormalVstToggleRequestEv"
#define VST_PUSH     "_ZN10VstManager16pushVstStateToEWE20LIVEVIEW_VST_STATE_t19VST_SWITCH_RESULT_E"
#define VST_TYPE     "_ZN10VstManager15pushVstTypeToEWE19LIVEVIEW_VST_TYPE_t"
#define VST_INSTANCE "_ZN10VstManager11getInstanceEv"
#define VLV_INSTANCE "_ZN16VirtualLvManager11getInstanceEv"
#define VST_STATE    "_ZNK10VstManager11getVstStateEv"
#define VST_SET      "_ZN10VstManager16setVstStateAsyncEb"
#define VLV_SET      "_ZN16VirtualLvManager19doSetVirtualLvStateEb"
#define SET_NOT_NOW  (-1001)            /* DJI's own answer while the view is on its way */
#define TYPE_VIRTUAL_LV 1               /* LIVEVIEW_VST_TYPE_t: the cameras with the aircraft's video in a corner, the usual one */
#define SAY_MS 4000
#define RESTART_MS 8000                 /* a media server that aborts is back after 5 s; without the plane it would abort again */
#define SHUT_MS 4000                    /* a closing toggle on its way: DJI says "off" after 0.3 to 1 s. A second one would open it again */

static const tg_host *H;                /* atomic: set last */
static int (*g_runs)(void);
static char g_root[200], g_away[256], g_answer[256];
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static cv_t g_cv;                       /* these under g_mu */
static int g_lock = -1;                 /* g_away, held while a view wants the plane */
static int g_number;                    /* what is in it */
static int64_t g_close;                 /* the view is to be closed: asked for then, 0: it is not */
static int64_t g_quiet, g_refused;      /* no tap before; the last one that was dropped for us */
static int g_held;                      /* the held tap's kind, and its manager */
static void *g_held_self;
static int g_hollow;                    /* it opened over our picture, not by a tap that came here: it has no plane, and closing it aborts the
                                         * media server. 1: that receiver runs; 2: it has ended, a tap of the User's may close it, we never do */
static int64_t g_restart;               /* until then such a view has just been closed: the plane stays free */
static int64_t g_shut;                  /* until then, while the view is open: it is being closed */
static int g_type = -1;                 /* atomic: as VstManager last pushed it */
static void *(*g_instance)(void);
static int (*g_state)(void *);
static int g_ready;                     /* atomic: DJI has its VstManager, camera_view_ready() */

static int64_t mono_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static const tg_host *host_now(void) { return __atomic_load_n(&H, __ATOMIC_ACQUIRE); }

/* The view has the plane, or wants it: g_away is locked, with the view's number in it. A look at it (LOCK_SH, every 50 ms) can make ours miss */
static void tell(void) {
    const int want = g_hollow != 1 && (g_hollow || mono_ms() < g_restart || cv_want(&g_cv));
    if (!want && g_lock >= 0) {
        close(g_lock);
        g_lock = -1;
    }
    if (!want) return;
    if (g_lock < 0) {
        const int fd = open(g_away, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
        if (fd < 0) return;             /* again with the next round */
        int r = -1;
        for (int i = 0; i < 20 && (r = flock(fd, LOCK_EX | LOCK_NB)) != 0; i++) usleep(500);
        if (r != 0) {
            close(fd);
            return;
        }
        g_lock = fd;
        g_number = 0;
    }
    char text[16];
    const int n = snprintf(text, sizeof text, "%9d\n", g_cv.id);
    if (g_number != g_cv.id && pwrite(g_lock, text, (size_t)n, 0) == n) g_number = g_cv.id;
}

/* The receiver's answer: the number of the view that has the plane, negative: it does not get it, 0: none yet */
static int answer(void) {
    char text[24], word[8];
    int number = 0;
    const int fd = open(g_answer, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const ssize_t n = read(fd, text, sizeof text - 1u);
    close(fd);
    text[n > 0 ? n : 0] = 0;
    if (sscanf(text, "%7s %d", word, &number) != 2) return 0;
    return !strcmp(word, "away") ? number : !strcmp(word, "kept") ? -number : 0;
}

static void (*next_toggle(int vlv))(void *) {
    return (void (*)(void *))tg_sym_next(vlv ? VLV_TOGGLE : VST_TOGGLE, NULL);
}

/* Under g_mu, after each step */
static void hollow(int was) {
    /* (an answer that is still there: the picture is away, our UI's side began anew behind an open view) */
    if (was == CV_IDLE && g_cv.st == CV_OPEN) g_hollow = g_runs() && answer() <= 0;
    else if (g_hollow && g_cv.st != CV_OPEN) {
        g_hollow = 0;
        g_restart = mono_ms() + RESTART_MS;
    } else if (g_hollow == 1 && !g_runs()) g_hollow = 2;
}

static void tap(int vlv, void *self) {
    if (self) camera_view_ready();
    const tg_host *h = host_now();
    int drop = 0;
    if (h) {
        pthread_mutex_lock(&g_mu);
        const int64_t now = mono_ms();
        const int was = g_cv.st;
        drop = cv_tap(&g_cv, 0, now) != CV_PASS || (was == CV_OPEN && now < g_shut);
        tell();                         /* before the look at the session's lock: a receiver that starts looks the other way round */
        const int lock = g_runs(), runs = lock || now < g_quiet || now < g_restart;
        int held = 0, bare = 0, runs_on = 0;
        if (runs && was == CV_IDLE) {
            g_cv.st = CV_IDLE;
            held = lock && now >= g_restart;
            if (held) {
                (void)cv_tap(&g_cv, 1, now);
                g_held = vlv;
                g_held_self = self;
            } else g_refused = now;
            tell();
            drop = 1;
        } else if (g_hollow == 1 || (g_hollow && now < g_quiet && !lock)) {
            g_refused = now;
            drop = bare = 1;
            runs_on = g_hollow == 1;
        }
        if (!drop && was == CV_OPEN) g_shut = now + SHUT_MS;
        pthread_mutex_unlock(&g_mu);
        if (held) TG_LOG(h, TG_INFO, "a tap for DJI's camera view: our picture makes room first");
        else if (drop) TG_LOG(h, TG_INFO, "a tap for DJI's camera view ignored: %s", was == CV_IDLE || (bare && !runs_on) ? "the plane is on its way back" : bare ? "it has no plane to close with" : "it is on its way");
    }
    if (drop) return;
    void (*next)(void *) = next_toggle(vlv);
    if (next) next(self);
}

/* VirtualLvManager::triggerVirtualToggleRequestByIMU() */
__attribute__((visibility("default"))) void _ZN16VirtualLvManager32triggerVirtualToggleRequestByIMUEv(void *self);
void _ZN16VirtualLvManager32triggerVirtualToggleRequestByIMUEv(void *self) { tap(1, self); }

/* VstManager::triggerNormalVstToggleRequest() */
__attribute__((visibility("default"))) void _ZN10VstManager29triggerNormalVstToggleRequestEv(void *self);
void _ZN10VstManager29triggerNormalVstToggleRequestEv(void *self) { tap(0, self); }

/* DJI's own code sets the view on or off: every way to it, a tap's too, leads through VstManager::setVstStateAsync(bool) (read in
 * libapp_util.so of 01.00.1600). 0: not now. On without a tap that came here: it would open without the plane. Off: such a view, it
 * would abort the media server, and somebody may be flying with the picture. */
static int may_set(int on) {
    const tg_host *h = host_now();
    if (!h) return 1;
    pthread_mutex_lock(&g_mu);
    const int64_t now = mono_ms();
    const int runs = g_runs();
    int may = !on ? !(runs && g_hollow == 1) : g_cv.st == CV_OPENING || g_cv.st == CV_OPEN;
    if (on && !may && g_cv.st == CV_IDLE && !runs && now >= g_quiet && now >= g_restart) {
        (void)cv_tap(&g_cv, 0, now);    /* as a tap: a receiver that starts now keeps off */
        tell();
        may = 1;
    }
    pthread_mutex_unlock(&g_mu);
    if (!may) TG_LOG(h, TG_WARN, "DJI's own code wants its camera view %s: not while our picture has its plane", on ? "open" : "closed");
    return may;
}

/* VirtualLvManager::doSetVirtualLvState(bool): for the taps too, and before it stops a recording of DJI's for the view */
__attribute__((visibility("default"))) int _ZN16VirtualLvManager19doSetVirtualLvStateEb(void *self, _Bool on);
int _ZN16VirtualLvManager19doSetVirtualLvStateEb(void *self, _Bool on) {
    int (*real)(void *, _Bool) = (int (*)(void *, _Bool))tg_sym_next(VLV_SET, NULL);
    return real && may_set(on) ? real(self, on) : SET_NOT_NOW;
}

/* VstManager::setVstStateAsync(bool): the one way to the media server, for the call above and for DJI's UI */
__attribute__((visibility("default"))) int _ZN10VstManager16setVstStateAsyncEb(void *self, _Bool on);
int _ZN10VstManager16setVstStateAsyncEb(void *self, _Bool on) {
    int (*real)(void *, _Bool) = (int (*)(void *, _Bool))tg_sym_next(VST_SET, NULL);
    return real && may_set(on) ? real(self, on) : SET_NOT_NOW;
}

/* VstManager::pushVstStateToEW(LIVEVIEW_VST_STATE_t, VST_SWITCH_RESULT_E), 0: off. What it returns is not known: x0 passes as a long */
__attribute__((visibility("default"))) long _ZN10VstManager16pushVstStateToEWE20LIVEVIEW_VST_STATE_t19VST_SWITCH_RESULT_E(void *self, int state, int result);
long _ZN10VstManager16pushVstStateToEWE20LIVEVIEW_VST_STATE_t19VST_SWITCH_RESULT_E(void *self, int state, int result) {
    if (self) camera_view_ready();
    long (*real)(void *, int, int) = (long (*)(void *, int, int))tg_sym_next(VST_PUSH, NULL);
    if (host_now()) {
        pthread_mutex_lock(&g_mu);
        const int was = g_cv.st;
        cv_state(&g_cv, state != 0, mono_ms());
        if (g_cv.st != CV_OPEN) g_shut = 0;
        hollow(was);
        tell();
        pthread_mutex_unlock(&g_mu);
    }
    return real ? real(self, state, result) : 0;
}

/* VstManager::pushVstTypeToEW(LIVEVIEW_VST_TYPE_t) */
__attribute__((visibility("default"))) long _ZN10VstManager15pushVstTypeToEWE19LIVEVIEW_VST_TYPE_t(void *self, int type);
long _ZN10VstManager15pushVstTypeToEWE19LIVEVIEW_VST_TYPE_t(void *self, int type) {
    if (self) camera_view_ready();
    long (*real)(void *, int) = (long (*)(void *, int))tg_sym_next(VST_TYPE, NULL);
    __atomic_store_n(&g_type, type, __ATOMIC_RELAXED);
    return real ? real(self, type) : 0;
}

/* DJI's own code has begun: before that its getInstance() is not ours to call. We are started from a constructor, before main() and maybe
 * before libapp_util.so has set up what is its own; a manager made then could be a broken one */
void camera_view_ready(void) { __atomic_store_n(&g_ready, 1, __ATOMIC_RELEASE); }

/* -1: not known */
static int is_open(void) {
    void *v = __atomic_load_n(&g_ready, __ATOMIC_ACQUIRE) && g_instance && g_state ? g_instance() : NULL;
    return v ? g_state(v) & 1 : -1;
}

/* Closed as by a tap of the view's type */
static void close_step(const tg_host *h, int open) {
    pthread_mutex_lock(&g_mu);
    const int64_t now = mono_ms();
    const int what = !g_close ? CV_CLOSE_DONE : g_cv.st == CV_OPEN && now < g_shut ? CV_CLOSE_LATER : cv_close(&g_cv, open, now - g_close);
    const int bare = g_hollow;
    if (what != CV_CLOSE_LATER) g_close = 0;
    if (what == CV_CLOSE_NOW && !bare) g_shut = now + SHUT_MS;
    pthread_mutex_unlock(&g_mu);
    if (what != CV_CLOSE_NOW) return;
    if (bare) { TG_LOG(h, TG_WARN, "DJI's camera view opened without its plane: only a double tap closes it"); return; }
    const int type = __atomic_load_n(&g_type, __ATOMIC_RELAXED), vlv = type < 0 || type == TYPE_VIRTUAL_LV;
    void *(*instance)(void) = (void *(*)(void))tg_sym(vlv ? VLV_INSTANCE : VST_INSTANCE);
    void *self = instance ? instance() : NULL;
    void (*next)(void *) = next_toggle(vlv);
    if (!self || !next) { TG_LOG(h, TG_WARN, "DJI's camera view is open, and there is no way to close it"); return; }
    TG_LOG(h, TG_INFO, "DJI's camera view is open: closing it for the picture");
    next(self);
}

void camera_view_step(void) {
    static int back = -1, was_on;
    const tg_host *h = host_now();
    if (!h) return;
    const int open = is_open();
    pthread_mutex_lock(&g_mu);
    const int64_t now = mono_ms();
    const int on = g_runs();            /* as of now: a tap may have come since the guard looked */
    const int ack = answer(), away = on && g_cv.st == CV_OPEN && ack == g_cv.id;
    if (on && !was_on && (g_cv.st == CV_OPENING || g_cv.st == CV_OPEN)) g_close = now; /* it is in the way */
    was_on = on;
    if (camera_back(&back, away, g_root)) g_close = now;
    if (on) g_quiet = now + CV_SETTLE_MS;
    const int gone = !on && g_cv.st == CV_ASKED;
    if (gone) g_cv.st = CV_IDLE;        /* it ended with a tap in hand: as a tap after its end, the plane goes back first */
    const int was = g_cv.st, act = cv_step(&g_cv, ack, on, open, now), vlv = g_held;
    void *self = g_held_self;
    hollow(was);
    if (act == CV_GIVE_UP) g_refused = now;
    tell();
    pthread_mutex_unlock(&g_mu);
    if (gone) TG_LOG(h, TG_INFO, "a tap for DJI's camera view ignored: the plane is on its way back");
    if (act == CV_GIVE_UP) TG_LOG(h, TG_WARN, "a tap for DJI's camera view ignored: our picture cannot make room now");
    if (act == CV_TOGGLE) {
        void (*next)(void *) = next_toggle(vlv);
        TG_LOG(h, TG_INFO, "our picture made room: DJI's camera view opens");
        if (next) next(self);
    }
    close_step(h, open);
}

int camera_view_refused(void) {
    pthread_mutex_lock(&g_mu);
    const int said = g_refused && mono_ms() - g_refused < SAY_MS;
    pthread_mutex_unlock(&g_mu);
    return said;
}

void camera_view_start(const tg_host *host, const char *run, int (*runs)(void)) {
    if (host_now()) return;
    (void)mkdir(run, 0771);
    const char *root = getenv("TG_RUN_ROOT");
    snprintf(g_root, sizeof g_root, "%s", root && *root ? root : TG_PATH_RUN);
    snprintf(g_away, sizeof g_away, "%.200s/" TG_FPVOS_AWAY_FILE, run);
    snprintf(g_answer, sizeof g_answer, "%.200s/" TG_FPVOS_SCREEN_FILE, run);
    *(void **)&g_instance = tg_sym(VST_INSTANCE);
    *(void **)&g_state = tg_sym(VST_STATE);
    g_runs = runs;
    pthread_mutex_lock(&g_mu);
    g_cv.id = (int)(mono_ms() / 1000 % 900000) + 1; /* not a number of before this start: the answer to that may still be there */
    pthread_mutex_unlock(&g_mu);
    __atomic_store_n(&H, host, __ATOMIC_RELEASE);
}
