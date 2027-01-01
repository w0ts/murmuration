/*
 * see_through — DJI's camera view and analog (Goggles 3, fw 01.00.1600).
 *
 * A double tap on the goggles (UserInputManager::handleUserInput, event 0xa) toggles DJI's see-through view:
 * the goggles' cameras in the middle, the aircraft's video in a corner (vst type 1, "virtual liveview"), or
 * the cameras alone (type 0). With analog_view on the video plane DJI's pipeline gets no picture: the
 * corner stays grey, and switching it off fails (VirtualBackVST::stop, "rmlsync channel attr is not
 * enabled"). dji_media_server aborts, and every restart aborts again while the plane is ours (2026-12-09,
 * twice). So while analog the tap waits until the viewer has given the plane up, as with OpenOFDM
 * (view/camera_view.h); it takes it again once the view is closed. While DJI records nothing opens.
 *
 * The other way round, analog asked for while the view is on: DJI's pipeline has the GUI's planes, so
 * core.display cannot acknowledge analog_view's lease and the picture never starts (2026-12-09). So before
 * the service starts, the view is turned off with the tap's own toggle, and analog waits until VstManager
 * tells the UI that it is off. A view that stays on refuses analog. A tap that was let through shortly before is not
 * seen in that state yet: DJI says "on" only 0.9 s later (2026-12-28), and it works off taps one after the other. So
 * analog waits TAP_MS after the last one, and after each change that comes of them, before it believes the state. Not after one tap
 * alone that closed an open view, core.display's when Home makes way: the view is off then, and nothing else is on its way.
 *
 * A view that DJI opens by itself over analog's picture has no plane (cv_bare): no tap closes it while analog runs, and
 * analog does not close it either, but asks the User to.
 *
 * The state is what VstManager pushes to the UI: pushVstStateToEW's state, 0 = OFF (its log line prints the
 * number after "set vst state to OFF"). VstManager pushes OFF when dji_glasses starts, so this sees every
 * change. The type (pushVstTypeToEW, 1 = VIRTUAL_LV in the same logs) picks the toggle.
 *
 * What the pushes get as their first argument is not VstManager: they do not use it, and DJI's compiler leaves there whatever
 * was in the register (doUpdateVstParam calls pushVstTypeToEW so). Asked for its state, such an address said "open" for ever, and
 * the viewer waited for a view that was not there (2026-12-28). The manager comes from getInstance() only.
 *
 * All are exported by libapp_util.so and called through its PLT. The pushes' return types are unknown: the
 * observers pass x0 through as a long, right for void, int and bool alike.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "record.h"
#include "see_through.h"
#include "stock_ui.h"
#include "tg_request.h"
#include "tg_sym.h"
#include "view/camera_view.h"

#define VLV_TOGGLE "_ZN16VirtualLvManager32triggerVirtualToggleRequestByIMUEv"
#define VST_TOGGLE "_ZN10VstManager29triggerNormalVstToggleRequestEv"
#define VLV_INSTANCE "_ZN16VirtualLvManager11getInstanceEv"
#define VST_INSTANCE "_ZN10VstManager11getInstanceEv"
#define VST_STATE    "_ZNK10VstManager11getVstStateEv"
#define VST_SET      "_ZN10VstManager16setVstStateAsyncEb"
#define VLV_SET      "_ZN16VirtualLvManager19doSetVirtualLvStateEb"
#define SET_NOT_NOW  (-1001)            /* DJI's own answer while the view is on its way */
#define TYPE_VIRTUAL_LV 1               /* LIVEVIEW_VST_TYPE_t */

static const tg_host *H;

/* ---- the gate, over the observed state (host-tested) ---- */

#define OFF_WAIT_MS 8000                /* turning it on took 1.5 s (dmesg, 2026-12-09) */
#define SETTLE_MS 1500                  /* after OFF: the GUI's compositor takes its planes back */
#define HOLD_MS 5000                    /* after the go: until the service holds its lock */
#define GAP_MS 1000                     /* the entry worker asks every 250 ms while it waits */
#define TAP_MS 4000                     /* after a tap: 1.5 s was the longest seen until the view was on */

typedef struct { int asked; int64_t deadline, hold_until, last, waits_until; } gate_t;

/* on: the view is not off. off_at: when it last went off. tap_at: the last tap that DJI got, 0: none. *toggle: call the
 * view's toggle now */
static int gate_step(gate_t *g, int on, int64_t off_at, int64_t tap_at, int64_t now, int *toggle)
{
    *toggle = 0;
    if (now - g->last > GAP_MS) g->asked = 0;          /* a new request */
    g->last = now;
    if (!g->asked && tap_at && now - tap_at < TAP_MS) {     /* the view is on its way, on or off: a toggle now would undo it */
        g->waits_until = now + GAP_MS;
        return SEE_THROUGH_WAIT;
    }
    if (!on) {
        if (now - off_at < SETTLE_MS) return SEE_THROUGH_WAIT;
        g->asked = 0;
        g->hold_until = now + HOLD_MS;
        return SEE_THROUGH_GO;
    }
    if (!g->asked) {
        g->asked = 1;
        g->deadline = now + OFF_WAIT_MS;
        *toggle = 1;
        return SEE_THROUGH_WAIT;
    }
    if (now < g->deadline) return SEE_THROUGH_WAIT;
    g->asked = 0;
    return SEE_THROUGH_REFUSE;
}

/* a tap now would undo the gate's work */
static int gate_busy(const gate_t *g, int64_t now)
{
    return (g->asked && now < g->deadline) || now < g->hold_until || now < g->waits_until;
}

/* ---- what DJI's code tells ---- */

static int64_t mono_ms(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static int g_state, g_type = -1;        /* as last pushed; -1: not yet */
static int64_t g_off_at;
static int64_t g_tap_at;                /* the last tap that was let through */
static int64_t g_shuts;                 /* the same, when the view was open and no other tap on its way: it only closes. 0: not so */
static void *g_vlv;                     /* its manager, from a tap */
static int g_ready;                     /* DJI's own code has begun: before that its getInstance() is not ours to call */
static gate_t g_gate;                   /* entry worker */

/* ---- the view while analog has the screen (view/camera_view.h) ---- */

#define SHUT_MS 4000                    /* a closing toggle on its way: DJI says "off" after 0.3 to 1 s. A second one would open it again */
#define SLICE_MS 25

static struct {
    pthread_mutex_t mu;                 /* for all of these but the paths, which are set once */
    cv_t cv;
    cv_bare_t bare;                     /* the view opened over our picture: it has no plane */
    int written;                        /* what CAMVIEW_FILE says */
    int vlv; void *self;                /* the held tap's kind, and its manager */
    int64_t shut;                       /* until then, while the view is open: it is being closed */
    char want[256], ack[256], close[256];
} g_cam = { .mu = PTHREAD_MUTEX_INITIALIZER, .written = -1 };

/* Under the mutex */
static void cam_tell(void)
{
    const int want = cv_bare_want(&g_cam.bare, &g_cam.cv, mono_ms());
    if (want != g_cam.written && cv_write(g_cam.want, want) == 0) g_cam.written = want;
}

static void cam_pushed(int on, int64_t now)
{
    if (!g_cam.want[0]) return;
    const int analog = stock_ui_analog();
    pthread_mutex_lock(&g_cam.mu);
    const int was = g_cam.cv.st;
    cv_state(&g_cam.cv, on, now);
    cv_bare(&g_cam.bare, &g_cam.cv, was, analog, cv_read(g_cam.ack), now);
    if (g_cam.cv.st != CV_OPEN) g_cam.shut = 0;
    cam_tell();
    pthread_mutex_unlock(&g_cam.mu);
}

int see_through_open(void)
{
    pthread_mutex_lock(&g_cam.mu);
    const int open = cv_want(&g_cam.cv) > 0;
    pthread_mutex_unlock(&g_cam.mu);
    return open;
}

/* decides: pushVstStateToEW; the other two only go to the log, their numbers are not known */
static void pushed_state(int state, int result, const char *what, int decides)
{
    __atomic_store_n(&g_ready, 1, __ATOMIC_RELEASE);
    if (H) TG_LOG(H, TG_INFO, "DJI's camera view: %s state %d, result %d (type %d)", what, state, result,
                  __atomic_load_n(&g_type, __ATOMIC_RELAXED));
    if (!decides) return;
    const int was = __atomic_exchange_n(&g_state, state, __ATOMIC_RELAXED);
    const int64_t now = mono_ms();
    const int64_t tap_at = __atomic_load_n(&g_tap_at, __ATOMIC_RELAXED);
    const int shut = !state && was && tap_at && __atomic_exchange_n(&g_shuts, 0, __ATOMIC_RELAXED) == tap_at;
    if (shut) __atomic_store_n(&g_tap_at, 0, __ATOMIC_RELAXED);
    else if (!state != !was && tap_at && now - tap_at < TAP_MS) __atomic_store_n(&g_tap_at, now, __ATOMIC_RELAXED);   /* another may still wait in DJI's hands */
    if (!state && was) __atomic_store_n(&g_off_at, now, __ATOMIC_RELAXED);
    cam_pushed(state != 0, now);
}

/* VstManager::pushVstStateToEW(LIVEVIEW_VST_STATE_t, VST_SWITCH_RESULT_E) */
__attribute__((visibility("default")))
long _ZN10VstManager16pushVstStateToEWE20LIVEVIEW_VST_STATE_t19VST_SWITCH_RESULT_E(void *self, int state, int result)
{
    static long (*real)(void *, int, int);
    if (!real) real = (long (*)(void *, int, int))tg_sym_next("_ZN10VstManager16pushVstStateToEWE20LIVEVIEW_VST_STATE_t19VST_SWITCH_RESULT_E", NULL);
    pushed_state(state, result, "vst", 1);
    return real ? real(self, state, result) : 0;
}

/* VstManager::pushVirtualLvStateToEW(LIVEVIEW_VST_STATE_t, VST_SWITCH_RESULT_E) */
__attribute__((visibility("default")))
long _ZN10VstManager22pushVirtualLvStateToEWE20LIVEVIEW_VST_STATE_t19VST_SWITCH_RESULT_E(void *self, int state, int result)
{
    static long (*real)(void *, int, int);
    if (!real) real = (long (*)(void *, int, int))tg_sym_next("_ZN10VstManager22pushVirtualLvStateToEWE20LIVEVIEW_VST_STATE_t19VST_SWITCH_RESULT_E", NULL);
    pushed_state(state, result, "virtual lv", 0);
    return real ? real(self, state, result) : 0;
}

/* VstManager::pushNormalVstStateToEW(LIVEVIEW_VST_STATE_t, VST_SWITCH_RESULT_E) */
__attribute__((visibility("default")))
long _ZN10VstManager22pushNormalVstStateToEWE20LIVEVIEW_VST_STATE_t19VST_SWITCH_RESULT_E(void *self, int state, int result)
{
    static long (*real)(void *, int, int);
    if (!real) real = (long (*)(void *, int, int))tg_sym_next("_ZN10VstManager22pushNormalVstStateToEWE20LIVEVIEW_VST_STATE_t19VST_SWITCH_RESULT_E", NULL);
    pushed_state(state, result, "normal vst", 0);
    return real ? real(self, state, result) : 0;
}

/* VstManager::pushVstTypeToEW(LIVEVIEW_VST_TYPE_t) */
__attribute__((visibility("default")))
long _ZN10VstManager15pushVstTypeToEWE19LIVEVIEW_VST_TYPE_t(void *self, int type)
{
    static long (*real)(void *, int);
    if (!real) real = (long (*)(void *, int))tg_sym_next("_ZN10VstManager15pushVstTypeToEWE19LIVEVIEW_VST_TYPE_t", NULL);
    __atomic_store_n(&g_ready, 1, __ATOMIC_RELEASE);
    __atomic_store_n(&g_type, type, __ATOMIC_RELAXED);
    return real ? real(self, type) : 0;
}

/* ---- the tap ---- */

static int vst_open(void);

static int dropped(const char *what)
{
    if (!H) return 0;
    const int analog = stock_ui_analog();
    const int64_t now = mono_ms(), before = __atomic_load_n(&g_tap_at, __ATOMIC_RELAXED);
    if (!analog && !gate_busy(&g_gate, now)) {
        const int alone = !before || now - before >= TAP_MS;
        __atomic_store_n(&g_shuts, alone && vst_open() ? now : 0, __ATOMIC_RELAXED);
        __atomic_store_n(&g_tap_at, now, __ATOMIC_RELAXED);
        return 0;
    }
    TG_LOG(H, TG_INFO, "a tap for DJI's %s ignored: %s", what, analog ? "analog has the video plane" : "analog is starting");
    return 1;
}

/* 1: the tap may not reach a view that has no plane, or it comes while DJI's media service starts again after one */
static int bare_drops(int analog)
{
    pthread_mutex_lock(&g_cam.mu);
    const int64_t now = mono_ms();
    int no = cv_bare_drops(&g_cam.bare, &g_cam.cv, now);
    if (!analog && g_cam.bare.is == CV_BARE_LEFT) {     /* the User closes it, once */
        no = now < g_cam.shut;
        if (!no) g_cam.shut = now + SHUT_MS;
    }
    pthread_mutex_unlock(&g_cam.mu);
    return no;
}

/* 1: DJI does not get this tap, or not yet */
static int held(int vlv, void *self, const char *what)
{
    if (!H || !g_cam.want[0]) return dropped(what);
    const int analog = stock_ui_analog();
    if (bare_drops(analog)) {
        TG_LOG(H, TG_INFO, "a tap for DJI's %s ignored: %s", what, analog ? "it opened over our picture and has no plane to close with"
                                                                      : "it is closing, or DJI's media service starts again");
        return 1;
    }
    if (!analog) return dropped(what);
    const int records = record_runs();          /* what it records is the panel */
    pthread_mutex_lock(&g_cam.mu);
    const int64_t now = mono_ms();
    const int was = g_cam.cv.st, shuts = was == CV_OPEN && now < g_cam.shut, no = was == CV_IDLE && records;
    const int act = shuts || no ? CV_DROP : cv_tap(&g_cam.cv, 1, now);
    if (act == CV_PASS) { g_cam.shut = now + SHUT_MS; __atomic_store_n(&g_tap_at, now, __ATOMIC_RELAXED); }     /* the gate waits for what comes of it */
    if (act == CV_HOLD) { g_cam.vlv = vlv; g_cam.self = self; }
    cam_tell();
    pthread_mutex_unlock(&g_cam.mu);
    TG_LOG(H, TG_INFO, "a tap for DJI's %s%s", what, act == CV_HOLD ? ": our picture makes room first" : act == CV_PASS ? ": closing it" :
           no ? " ignored: the goggles are recording" : shuts || was == CV_CLOSING ? " ignored: it is still closing" : " ignored: it is still opening");
    return act != CV_PASS;
}

/* DJI's code is about to set the view on or off: may it? */
static int may_set(int on)
{
    if (!H || !g_cam.want[0]) return 1;
    const int analog = stock_ui_analog();
    const int64_t now = mono_ms(), tap_at = __atomic_load_n(&g_tap_at, __ATOMIC_RELAXED);
    pthread_mutex_lock(&g_cam.mu);
    int may = cv_may_set(&g_cam.bare, &g_cam.cv, analog, on, now);
    const int own = on && g_cam.cv.st == CV_IDLE && !(tap_at && now - tap_at < TAP_MS);
    pthread_mutex_unlock(&g_cam.mu);
    if (may && own && !analog) {
        if (gate_busy(&g_gate, now)) may = 0;                               /* analog is starting */
        else __atomic_store_n(&g_tap_at, now, __ATOMIC_RELAXED);            /* as a tap: the gate waits for what comes of it */
    }
    if (!may) TG_LOG(H, TG_WARN, "DJI's own code wants its camera view %s: not while our picture has its plane", on ? "open" : "closed");
    return may;
}

/* VirtualLvManager::doSetVirtualLvState(bool): for the taps too, and before it stops a recording of DJI's for the view */
__attribute__((visibility("default"))) int _ZN16VirtualLvManager19doSetVirtualLvStateEb(void *self, _Bool on);
int _ZN16VirtualLvManager19doSetVirtualLvStateEb(void *self, _Bool on)
{
    int (*real)(void *, _Bool) = (int (*)(void *, _Bool))tg_sym_next(VLV_SET, NULL);
    return real && may_set(on) ? real(self, on) : SET_NOT_NOW;
}

/* VstManager::setVstStateAsync(bool): the one way to the media server, for the call above and for DJI's UI */
__attribute__((visibility("default"))) int _ZN10VstManager16setVstStateAsyncEb(void *self, _Bool on);
int _ZN10VstManager16setVstStateAsyncEb(void *self, _Bool on)
{
    int (*real)(void *, _Bool) = (int (*)(void *, _Bool))tg_sym_next(VST_SET, NULL);
    return real && may_set(on) ? real(self, on) : SET_NOT_NOW;
}

static void (*g_toggle[2])(void *);    /* the real ones; host tests put theirs */

__attribute__((visibility("default"))) void _ZN16VirtualLvManager32triggerVirtualToggleRequestByIMUEv(void *self);
__attribute__((visibility("default"))) void _ZN10VstManager29triggerNormalVstToggleRequestEv(void *self);

static void (*real_toggle(int vlv))(void *)
{
    if (!g_toggle[vlv])
        g_toggle[vlv] = (void (*)(void *))tg_sym_next(
            vlv ? VLV_TOGGLE : VST_TOGGLE, NULL);
    return g_toggle[vlv];
}

/* VirtualLvManager::triggerVirtualToggleRequestByIMU() */
__attribute__((visibility("default")))
void _ZN16VirtualLvManager32triggerVirtualToggleRequestByIMUEv(void *self)
{
    if (self) __atomic_store_n(&g_vlv, self, __ATOMIC_RELAXED);
    if (held(1, self, "camera view with the video in a corner")) return;
    void (*real)(void *) = real_toggle(1);
    if (real) real(self);
}

/* VstManager::triggerNormalVstToggleRequest() */
__attribute__((visibility("default")))
void _ZN10VstManager29triggerNormalVstToggleRequestEv(void *self)
{
    if (held(0, self, "camera view")) return;
    void (*real)(void *) = real_toggle(0);
    if (real) real(self);
}

/* ---- the entry worker ---- */

/* As a tap would: the toggle of the view's type, on its manager */
static int turn_off(int state)
{
    /* not told yet, for one when DJI's UI began anew behind an open view: the usual one, as OpenOFDM and fpvOS have it */
    const int type = __atomic_load_n(&g_type, __ATOMIC_RELAXED), vlv = type < 0 || type == TYPE_VIRTUAL_LV;
    void *self = vlv ? __atomic_load_n(&g_vlv, __ATOMIC_RELAXED) : NULL;
    if (!self) {                /* turned on by other means than a tap */
        void *(*instance)(void) = (void *(*)(void))tg_sym(vlv ? VLV_INSTANCE : VST_INSTANCE);
        if (instance) self = instance();
    }
    void (*toggle)(void *) = real_toggle(vlv);
    if (!self || !toggle) {
        if (H) TG_LOG(H, TG_WARN, "DJI's camera view is on (state %d), but there is no way to turn it off (type %d, %s)", state, type,
                      self ? "no toggle" : "no manager");
        return 0;
    }
    if (H) TG_LOG(H, TG_INFO, "DJI's camera view is on (state %d, type %d): turning it off for analog", state, type);
    toggle(self);
    return 1;
}

/* VstManager's own word once DJI's code has begun, else the last push */
static int vst_open(void)
{
    static void *(*instance)(void);
    static int (*state)(void *);
    static int looked;
    if (!looked) { looked = 1; *(void **)&instance = tg_sym(VST_INSTANCE); *(void **)&state = tg_sym(VST_STATE); }
    void *vst = __atomic_load_n(&g_ready, __ATOMIC_ACQUIRE) && instance && state ? instance() : NULL;
    return vst ? state(vst) & 1 : __atomic_load_n(&g_state, __ATOMIC_RELAXED) != 0;
}

/* BACK over the view: the viewer asks for it to be closed */
static void close_step(int open)
{
    struct stat st;
    if (stat(g_cam.close, &st) != 0) return;
    const int64_t age = ((int64_t)time(NULL) - (int64_t)st.st_mtime) * 1000;
    pthread_mutex_lock(&g_cam.mu);
    const int64_t now = mono_ms();
    const int what = g_cam.cv.st == CV_OPEN && now < g_cam.shut ? CV_CLOSE_LATER : cv_close(&g_cam.cv, open, age < 0 ? 0 : age);
    const int bare = g_cam.bare.is;
    if (what == CV_CLOSE_NOW && !bare) g_cam.shut = now + SHUT_MS;
    pthread_mutex_unlock(&g_cam.mu);
    if (what == CV_CLOSE_LATER) return;
    unlink(g_cam.close);
    if (what != CV_CLOSE_NOW) return;
    if (bare) {
        TG_LOG(H, TG_WARN, "DJI's camera view opened without its plane: only a double tap closes it");
        return;
    }
    __atomic_store_n(&g_tap_at, now, __ATOMIC_RELAXED);
    turn_off(1);
}

void see_through_step(void)
{
    if (!H || !g_cam.want[0]) return;
    const int analog = stock_ui_analog(), open = vst_open(), ack = cv_read(g_cam.ack);
    pthread_mutex_lock(&g_cam.mu);
    const int gone = !analog && g_cam.cv.st == CV_ASKED;
    if (gone) g_cam.cv.st = CV_IDLE;    /* it ended with a tap in hand: the plane is on its way to DJI */
    const int was = g_cam.cv.st, act = cv_step(&g_cam.cv, ack, analog, open, mono_ms()), st = g_cam.cv.st, vlv = g_cam.vlv;
    void *self = g_cam.self;
    cv_bare(&g_cam.bare, &g_cam.cv, was, analog, ack, mono_ms());
    cam_tell();
    pthread_mutex_unlock(&g_cam.mu);
    if (gone || act == CV_GIVE_UP) TG_LOG(H, TG_INFO, "a tap for DJI's camera view ignored: our picture %s", gone ? "ended" : "cannot make room now");
    else if (act == CV_TOGGLE) {
        void (*real)(void *) = real_toggle(vlv);
        TG_LOG(H, TG_INFO, "our picture made room: DJI's camera view opens");
        __atomic_store_n(&g_tap_at, mono_ms(), __ATOMIC_RELAXED);
        if (real) real(self);
    } else if (st == CV_IDLE && was != st) {
        TG_LOG(H, was == CV_OPENING ? TG_WARN : TG_INFO, "DJI's camera view %s", was == CV_OPENING ? "did not open" : "is closed: the screen goes back");
    }
    close_step(open);
}

void see_through_wait(int ms) { see_through_wait_or(ms, -1, NULL); }

void see_through_wait_or(int ms, int watch, int (*come)(void))
{
    const int64_t end = mono_ms() + ms;
    for (int64_t left; (left = end - mono_ms()) > 0;) {
        tg_request_wait(watch, left < SLICE_MS ? (int)left : SLICE_MS);
        if (come && come()) return;
        pthread_mutex_lock(&g_cam.mu);
        const int waits = g_cam.cv.st == CV_ASKED || g_cam.cv.st == CV_CLOSING;
        pthread_mutex_unlock(&g_cam.mu);
        if (waits) see_through_step();
    }
}

void see_through_share(const char *dir)
{
    snprintf(g_cam.ack, sizeof g_cam.ack, "%.200s/%s", dir, CAMVIEW_ACK);
    snprintf(g_cam.close, sizeof g_cam.close, "%.200s/%s", dir, CAMVIEW_CLOSE);
    unlink(g_cam.close);                /* of before this start */
    pthread_mutex_lock(&g_cam.mu);
    snprintf(g_cam.want, sizeof g_cam.want, "%.200s/%s", dir, CAMVIEW_FILE);
    g_cam.cv.id = (int)(mono_ms() / 1000 % 900000) + 1;     /* not a number of before this start: the answer to that may still be there */
    cam_tell();                         /* DJI's UI starts with the view closed: a viewer that was away comes back */
    pthread_mutex_unlock(&g_cam.mu);
}

int see_through_clear(void)
{
    const int64_t now = mono_ms(), off_at = __atomic_load_n(&g_off_at, __ATOMIC_RELAXED);
    const int state = vst_open();       /* also a view of before DJI's UI began: nothing was pushed for that one */
    pthread_mutex_lock(&g_cam.mu);
    const int bare = g_cam.bare.is, restarts = now < g_cam.bare.restart;
    pthread_mutex_unlock(&g_cam.mu);
    if (bare) {                         /* closed by us, DJI's media service would fall over */
        if (H) TG_LOG(H, TG_WARN, "DJI's camera view opened without its plane: analog waits for the User to close it");
        return SEE_THROUGH_REFUSE;
    }
    if (restarts) return SEE_THROUGH_WAIT;
    int toggle, r = gate_step(&g_gate, state, off_at, __atomic_load_n(&g_tap_at, __ATOMIC_RELAXED), now, &toggle);
    if (toggle && !turn_off(state)) {
        g_gate.asked = 0;
        r = SEE_THROUGH_REFUSE;
    } else if (r == SEE_THROUGH_REFUSE && H) {
        TG_LOG(H, TG_WARN, "DJI's camera view is still on after %d s (state %d): analog refused", OFF_WAIT_MS / 1000, state);
    } else if (r == SEE_THROUGH_GO && now - off_at < SETTLE_MS + 1000 && H) {
        TG_LOG(H, TG_INFO, "DJI's camera view is off: analog starts");
    }
    return r;
}

void see_through_start(const tg_host *host) { H = host; }
