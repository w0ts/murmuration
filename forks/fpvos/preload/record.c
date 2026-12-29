/*
 * record.c — the goggles' recorder during a session (Goggles 3, fw 01.00.1600).
 *
 * DJI's media service encodes what the display shows and writes the usual DJI_nnnn.MOV; only the ways to it ask for an
 * aircraft: the shortcut bar's Record and the handler of the buttons. During a session both lead here. The recording ends
 * with the session. From OpenOFDM (record.c), which has the way to the recorder from the Analog mod.
 *
 * With a home screen that has a recorder for all receivers (recorder.h) that one does it: then every key goes on to it, and
 * nothing is started or stopped here. Which of the two it is, is settled when a session begins.
 *
 * DJI's setting to record from motors on to motors off counts here too, if the mod's own "Record while armed" is on as well:
 * fpvos_view says whether the aircraft is armed.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <stdint.h>
#include <time.h>

#include "fpvos_home.h"
#include "fpvos_rec.h"
#include "osd.h"
#include "recorder.h"

enum { BY_QUICK_BAR = 1, BY_MOTOR_UP = 5, BY_MOTOR_OFF = 6, BY_SESSION_END = 100, BY_LINK_LOST }; /* DJI's: TRIGGER_BY_*, 4 is the RC */
enum { SET_MOTOR_UP = 5 };              /* enum_us_type_kv_t: wm169_record_on_motor_up and the like, one for each kind of aircraft */
#define TRIES 20                        /* rounds, 5 s: one that is still being closed comes first */
enum { IDLE = 1, STARTING, RECORDING, STOPPING };       /* media_rec_record_status_e */

static const tg_host *H;
static struct { void *(*get)(void); int (*start)(void *), (*stop)(void *), (*state)(void *); } R;
static int (*g_setting)(int item, int *value); /* bit 0: there is one */
static volatile int g_ours;     /* started during the session */
static int g_armed = FPVOS_ARMED_LOST;  /* atomic, and */
static int64_t g_armed_ms;              /* when that came */

static recorder_use g_home;
static int own(void) { return stock_osd_in_session() && !recorder_homes(&g_home); }

/* The panel is at 100 Hz, or locked to the camera at 85 or more (fpvos_panel.h): never at a rate DJI's recorder has */
#define SLOWEST_US 11800
int record_home(int on)
{
    const recorder_picture p = { .me = FPVOS_HOME_ME, .on = on, .slowest_us = SLOWEST_US, .mine = g_ours };
    return recorder_is_homes(&g_home, H, &p);
}

static int state(void) { return R.get ? R.state(R.get()) : IDLE; }
static int runs(void) { const int s = state(); return s == STARTING || s == RECORDING; }
int record_runs(void) { const recorder_api *h = recorder_homes(&g_home); return h ? h->runs() : runs(); }

static int go(int want, int by)
{
    const int s = state();
    if (s == STOPPING) return -1;
    const int r = want ? R.start(R.get()) : R.stop(R.get());
    if (r == 0) g_ours = want;
    TG_LOG(H, r ? TG_WARN : TG_INFO, "recording: %s (by %d, was %d): %d", want ? "start" : "stop", by, s, r);
    return r;
}

static int record_press(int trigger, int long_press)
{
    if (!R.get || !own()) return 0;
    if (!long_press && trigger != BY_MOTOR_UP && trigger != BY_MOTOR_OFF) go(!runs(), trigger);
    return 1;
}

void record_toggle(void) { (void)record_press(BY_QUICK_BAR, 0); }

/* GlassCoolie::handleRecordCaptureKeyEvent(bool, unsigned char) */
__attribute__((visibility("default")))
void _ZN11GlassCoolie27handleRecordCaptureKeyEventEbh(void *self, _Bool long_press, unsigned char trigger)
{
    static void (*real)(void *, _Bool, unsigned char);
    if (!real) real = (void (*)(void *, _Bool, unsigned char))dlsym(RTLD_NEXT, "_ZN11GlassCoolie27handleRecordCaptureKeyEventEbh");
    if (!record_press(trigger, long_press) && real) real(self, long_press, trigger);
}

/* Record in the shortcut bar: grey and dead without an aircraft */
__attribute__((visibility("default"))) int DuQuickBarRecordCaptureItem_configFrameNumber(void *self)
{
    static int (*real)(void *);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "DuQuickBarRecordCaptureItem_configFrameNumber");
    return own() || !real ? 0 : real(self);    /* 0: white */
}

__attribute__((visibility("default"))) void DuQuickBarRecordCaptureItem_OnSetActive(void *self, unsigned char active)
{
    static void (*real)(void *, unsigned char);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "DuQuickBarRecordCaptureItem_OnSetActive");
    if (real) real(self, own() ? (unsigned char)runs() : active);
}

__attribute__((visibility("default"))) void DuQuickBarRecordCaptureItem_onTap(void *self, void *sender)
{
    static void (*real)(void *, void *);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "DuQuickBarRecordCaptureItem_onTap");
    if (record_press(BY_QUICK_BAR, 0)) DuQuickBarRecordCaptureItem_OnSetActive(self, 0);
    else if (real) real(self, sender);
}

static int64_t mono_ms(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

void record_armed(int armed)
{
    __atomic_store_n(&g_armed_ms, mono_ms(), __ATOMIC_RELAXED);
    __atomic_store_n(&g_armed, armed, __ATOMIC_RELEASE);
}

static int by_itself(void)
{
    int v = 0;
    return g_setting && (g_setting(SET_MOTOR_UP, &v) & 1) && v == 1;
}

static void armed_step(int on)
{
    static int was = FPVOS_ARMED_LOST, want = -1, by, tries;
    int is = __atomic_load_n(&g_armed, __ATOMIC_ACQUIRE);
    if (!on || mono_ms() - __atomic_load_n(&g_armed_ms, __ATOMIC_RELAXED) > FPVOS_ARMED_QUIET_MS) is = FPVOS_ARMED_LOST;
    if (is != was) {
        const int set = is == FPVOS_ARMED_LOST || by_itself();
        const int what = on ? fpvos_rec_change(was, is, set) : -1;     /* the end of the session: below */
        TG_LOG(H, TG_INFO, "recording: armed %d, was %d, by itself %s", is, was, is == FPVOS_ARMED_LOST ? "-" : set ? "on" : "off");
        was = is;
        want = what;
        by = is == FPVOS_ARMED_YES ? BY_MOTOR_UP : is == FPVOS_ARMED_NO ? BY_MOTOR_OFF : BY_LINK_LOST;
        tries = 0;
    }
    if (want < 0) return;
    if (want == runs() || (!want && state() == STOPPING) || go(want, by) == 0 || ++tries >= TRIES) want = -1;
}

void record_step(int on)
{
    if (R.get && !recorder_homes(&g_home)) armed_step(on);     /* the home screen's recorder has a setting of its own */
    if (on || !R.get || !g_ours) return;
    if (!runs() || go(0, BY_SESSION_END) == 0) g_ours = 0;     /* else again next round */
}

void record_start(const tg_host *host)
{
    H = host;
    void *get = dlsym(RTLD_DEFAULT, "_ZN13RecordManager11getInstanceEv");
    *(void **)&R.start = dlsym(RTLD_DEFAULT, "_ZN13RecordManager11startRecordEv");
    *(void **)&R.stop = dlsym(RTLD_DEFAULT, "_ZN13RecordManager10stopRecordEv");
    *(void **)&R.state = dlsym(RTLD_DEFAULT, "_ZN13RecordManager11getRecStateEv");
    *(void **)&g_setting = dlsym(RTLD_DEFAULT, "user_settings_wrapper_get_item");
    if (!g_setting) TG_LOG(H, TG_WARN, "no recording by itself: this UI does not tell its setting");
    if (get && R.start && R.stop && R.state) *(void **)&R.get = get;
    else TG_LOG(H, TG_WARN, "no recording during a session: missing symbols");
}
