/*
 * camera_view.c: DJI's camera view (a double tap on the goggles) and a receiver, DJI's UI's side; after OpenOFDM's see_through.c,
 * which has the DJI side of it in detail.
 *
 * The view needs the video plane the picture is on, and closing it without that plane aborts dji_media_server (camera_first.h). So
 * while the receiver runs a tap is held until the receiver has given the plane (camera_view.h; service/fpvos_join.c), and dropped,
 * with a word to the User, when it cannot. Also dropped for a moment after the end. A receiver that starts while the view is
 * open, or on its way, asks for it to be closed and waits.
 *
 * Every receiver, and Analog, has hooks of its own on the same functions, one behind the other; each passes on what it does not drop.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "camera_guard.h"
#include "camera_view.h"
#include "tg_sym.h"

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
#define ASK_MS 4500                     /* for the picture to make room: the panel alone may take 3 s to have DJI's timing again (video_out.c) */
#define RESTART_MS 8000                 /* a media server that aborts is back after 5 s; without the plane it would abort again */
#define SHUT_MS 4000                    /* a closing toggle on its way: DJI says "off" after 0.3 to 1 s. A second one would open it again */

static const tg_host *H;                /* atomic: set last */
static int (*g_runs)(void);
static char g_want[256], g_ack[256], g_close[256];
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static cv_t g_cv;                       /* these under g_mu */
static int g_written = -1;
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

static void tell(void) {
    const int want = g_hollow == 1 ? 0 : g_hollow || mono_ms() < g_restart ? g_cv.id : cv_want(&g_cv);
    if (want != g_written && cv_write(g_want, want) == 0) g_written = want;
}

static void (*next_toggle(int vlv))(void *) {
    return (void (*)(void *))tg_sym_next(vlv ? VLV_TOGGLE : VST_TOGGLE, NULL);
}

/* Under g_mu, after each step */
static void hollow(int was) {
    /* (an answer that is still there: the picture is away, our UI's side began anew behind an open view) */
    if (was == CV_IDLE && g_cv.st == CV_OPEN) g_hollow = g_runs() && cv_read(g_ack) <= 0;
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
        tell();                         /* before the look at the lock: camera_first.h */
        const int lock = g_runs(), runs = lock || now < g_quiet || now < g_restart;
        int held = 0, bare = 0, runs_on = 0;
        if (runs && was == CV_IDLE) {
            g_cv.st = CV_IDLE;
            held = lock && now >= g_restart;
            if (held) {
                (void)cv_tap(&g_cv, 1, now);
                g_cv.until = now + ASK_MS;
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

/* A receiver that starts waits for it: closed as by a tap of the view's type */
static void close_step(const tg_host *h, int open) {
    struct stat st;
    if (stat(g_close, &st) != 0) return;
    const int64_t age = ((int64_t)time(NULL) - (int64_t)st.st_mtime) * 1000;
    pthread_mutex_lock(&g_mu);
    const int64_t now = mono_ms();
    const int what = g_cv.st == CV_OPEN && now < g_shut ? CV_CLOSE_LATER : cv_close(&g_cv, open, age < 0 ? 0 : age);
    const int bare = g_hollow;
    if (what == CV_CLOSE_NOW && !bare) g_shut = now + SHUT_MS;
    pthread_mutex_unlock(&g_mu);
    if (what == CV_CLOSE_LATER) return;
    (void)unlink(g_close);
    if (what == CV_CLOSE_DONE) return;
    if (bare) { TG_LOG(h, TG_WARN, "DJI's camera view opened without its plane: only a double tap closes it"); return; }
    const int type = __atomic_load_n(&g_type, __ATOMIC_RELAXED), vlv = type < 0 || type == TYPE_VIRTUAL_LV;
    void *(*instance)(void) = (void *(*)(void))tg_sym(vlv ? VLV_INSTANCE : VST_INSTANCE);
    void *self = instance ? instance() : NULL;
    void (*next)(void *) = next_toggle(vlv);
    if (!self || !next) { TG_LOG(h, TG_WARN, "DJI's camera view is open, and there is no way to close it"); return; }
    TG_LOG(h, TG_INFO, "DJI's camera view is open: closing it for the picture");
    next(self);
}

void camera_view_step(int on) {
    const tg_host *h = host_now();
    if (!h) return;
    const int open = is_open();
    pthread_mutex_lock(&g_mu);
    const int64_t now = mono_ms();
    on = g_runs();                      /* as of now: a tap may have come since the guard looked */
    if (on) g_quiet = now + CV_SETTLE_MS;
    const int gone = !on && g_cv.st == CV_ASKED;
    if (gone) g_cv.st = CV_IDLE;        /* it ended with a tap in hand: as a tap after its end, the plane goes back first */
    const int was = g_cv.st, act = cv_step(&g_cv, cv_read(g_ack), on, open, now), vlv = g_held;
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
    snprintf(g_want, sizeof g_want, "%.200s/%s", run, CAMVIEW_FILE);
    snprintf(g_ack, sizeof g_ack, "%.200s/%s", run, CAMVIEW_ACK);
    snprintf(g_close, sizeof g_close, "%.200s/%s", run, CAMVIEW_CLOSE);
    (void)unlink(g_close);              /* of before this start */
    *(void **)&g_instance = tg_sym(VST_INSTANCE);
    *(void **)&g_state = tg_sym(VST_STATE);
    g_runs = runs;
    pthread_mutex_lock(&g_mu);
    g_cv.id = (int)(mono_ms() / 1000 % 900000) + 1;      /* not a number of before this start: the answer to that may still be there */
    tell();
    pthread_mutex_unlock(&g_mu);
    __atomic_store_n(&H, host, __ATOMIC_RELEASE);
}
