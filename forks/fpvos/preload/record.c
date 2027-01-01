/*
 * record.c — the goggles' recorder during a session (Goggles 3, fw 01.00.1600; Goggles N3, fw 01.00.0900).
 *
 * DJI's media service encodes what the display shows and writes the usual DJI_nnnn.MOV; only the ways to it ask for an
 * aircraft: the shortcut bar's Record and the handler of the buttons. During a session both lead here. The recording ends
 * with the session. From OpenOFDM (record.c), which has the way to the recorder from the Analog mod.
 *
 * DJI's setting to record from motors on to motors off counts here too: fpvos_view says whether the aircraft is armed. When
 * it starts and stops: fpvos_rec_arm.h.
 * The frame times in its files are put right afterwards (rec_times.c); on the N3 the recorder gets the panel's rate instead.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <stdint.h>
#include <unistd.h>
#include <stdio.h>
#include <string.h>
#include <fcntl.h>
#include <time.h>

#include "fpvos_beep.h"
#include "fpvos_rec.h"
#include "fpvos_rec_arm.h"
#include "fpvos_sym.h"
#include "osd.h"
#include "rec_times.h"

enum { BY_QUICK_BAR = 1, BY_MOTOR_UP = 5, BY_MOTOR_OFF = 6, BY_SESSION_END = 100 }; /* DJI's: TRIGGER_BY_*, 4 is the RC */
enum { SET_MOTOR_UP = 5 };              /* enum_us_type_kv_t: wm169_record_on_motor_up and the like, one for each kind of aircraft */
#define START_MS 5000                   /* one that was started and does not run by then has failed */
enum { IDLE = 1, STARTING, RECORDING, STOPPING };       /* media_rec_record_status_e */

static const tg_host *H;
static struct { void *(*get)(void); int (*start)(void *), (*stop)(void *), (*state)(void *); } R;
static int (*g_setting)(int item, int *value); /* bit 0: there is one */
static int (*g_source)(int *type);             /* what the recorder takes: 0 the O4 video, 1 what the panel shows */
static volatile int g_ours;     /* started during the session */
static int g_armed = FPVOS_ARMED_LOST;  /* atomic */
static fpvos_rec_arm g_arm;             /* the guard thread's; a press only takes its claim away */
static int g_ending;                    /* atomic: we asked for its end */
static int64_t g_due_ms;                /* atomic: it has to run by then, 0: it does, or none was started */

/* What fpvos_view's menu says, and hears, by files in the run folder. Without the fpvOS UI none of them is there.
 * The camera stream recorder is in fpvos_view and records while the request made here is there. */
static char g_path_now[260], g_path_ask[260], g_path_from[260], g_path_arming[260], g_path_stream_file[260], g_path_hud[260], g_path_only[260];
static int g_stream, g_asked; /* the guard thread's: a recording of the stream is wanted; its file was made */

static void touch(const char *path)
{
    const int fd = open(path, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
    if (fd >= 0) close(fd);
}

static int state(void) { return g_stream ? RECORDING : R.get ? R.state(R.get()) : IDLE; }
static int g_in_hud, g_only;                     /* atomic: fpvos_view's files of those names are there */
int record_only(void) { return __atomic_load_n(&g_only, __ATOMIC_RELAXED); }
int record_in_hud(void) { return __atomic_load_n(&g_in_hud, __ATOMIC_RELAXED); }
int record_runs(void) { const int s = state(); return s == STARTING || s == RECORDING; }

static int g_front; /* atomic: another program starts and ends recordings */
void record_front(int takes) { __atomic_store_n(&g_front, takes, __ATOMIC_RELAXED); }
/* The keys, arming and the tones are ours: during a session, unless that other program has them. A recording of ours stays so to its end */
static int is_ours(void)
{
    if (!R.get || !stock_osd_in_session()) return 0;
    return !__atomic_load_n(&g_front, __ATOMIC_RELAXED) || (g_ours && (record_runs() || __atomic_load_n(&g_due_ms, __ATOMIC_ACQUIRE)));
}

static int64_t mono_ms(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* The N3's panel gives the recorder 60 pictures a second, and with no O4 aircraft DJI leaves it at 50: its files then play a
 * fifth too slow and unevenly. It is set to 60 for a recording of ours and back afterwards. media_rec_param as
 * libMediaRecorderClient sends it: the service takes the fields the mask names (from OpenOFDM, record.c). */
typedef struct { uint32_t mask, id; uint8_t pad0[0x28]; uint32_t fps_num, fps_den; uint8_t pad1[600 - 0x38]; } rec_param_t;
_Static_assert(sizeof(rec_param_t) == 600, "media_rec_param");
#define PARAM_FPS   (1u << 6)
#define RECORDER_ID 1u
#define BACK_ROUNDS 20 /* guard rounds idle before DJI's rate is given back */

static int (*g_param_get)(void *, rec_param_t *), (*g_param_set)(void *, rec_param_t *);
static int g_rate_ours, g_idle_rounds; /* atomic */

static int rate(int (*ask)(void *, rec_param_t *), uint32_t *num, uint32_t *den)
{
    void *handle = clip_recorder_handle();
    if (!handle || !ask) return -1;
    rec_param_t p;
    memset(&p, 0, sizeof p);
    p.mask = PARAM_FPS; p.id = RECORDER_ID; p.fps_num = *num; p.fps_den = *den;
    const int r = ask(handle, &p);
    if (!r) { *num = p.fps_num; *den = p.fps_den; }
    return r;
}

static void rate_set(uint32_t from, uint32_t to, int ours)
{
    uint32_t num = 0, den = 0;
    if (rate(g_param_get, &num, &den) || num != from << 16 || den != 1u << 16) {
        TG_LOG(H, TG_INFO, "recording: rate left as it is (%u/%u)", num, den);
        return;
    }
    num = to << 16;
    const int r = rate(g_param_set, &num, &den);
    if (!r) __atomic_store_n(&g_rate_ours, ours, __ATOMIC_RELEASE);
    TG_LOG(H, r ? TG_WARN : TG_INFO, "recording: rate %u, was %u: %d", to, from, r);
}

/* Every round, once the recorder is idle again */
static void rate_step(int on)
{
    if (!__atomic_load_n(&g_rate_ours, __ATOMIC_ACQUIRE)) return;
    if (R.state(R.get()) != IDLE) __atomic_store_n(&g_idle_rounds, 0, __ATOMIC_RELEASE);
    else if (__atomic_add_fetch(&g_idle_rounds, 1, __ATOMIC_ACQ_REL) >= BACK_ROUNDS || !on) {
        __atomic_store_n(&g_rate_ours, 0, __ATOMIC_RELEASE);
        rate_set(60u, 50u, 0);
    }
}

static int go(int want, int by)
{
    if (want ? access(g_path_from, F_OK) == 0 : g_stream) {
        __atomic_store_n(&g_ending, !want, __ATOMIC_RELEASE);
        g_stream = g_ours = want;
        TG_LOG(H, TG_INFO, "recording: camera stream %s (by %d)", want ? "start" : "stop", by);
        return 0;
    }
    const int s = state();
    if (s == STOPPING) return -1;
    if (TG_S2DSP_BOARD_N3 && want && s == IDLE) {
        __atomic_store_n(&g_idle_rounds, 0, __ATOMIC_RELEASE);
        rate_set(50u, 60u, 1);
    }
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    __atomic_store_n(&g_ending, !want, __ATOMIC_RELEASE);  /* before the stop: tone_step() may see its end at once */
    const int r = want ? R.start(R.get()) : R.stop(R.get());
    if (r) __atomic_store_n(&g_ending, 0, __ATOMIC_RELEASE);
    __atomic_store_n(&g_due_ms, r == 0 && want ? mono_ms() + START_MS : 0, __ATOMIC_RELEASE);
    if (r == 0) g_ours = want;
    if (r == 0 && want) rec_times_began((int64_t)t.tv_sec * 1000000000 + t.tv_nsec);
    else if (r == 0) rec_times_stopped();
    TG_LOG(H, r ? TG_WARN : TG_INFO, "recording: %s (by %d, was %d): %d", want ? "start" : "stop", by, s, r);
    return r;
}

static int record_press(int trigger, int long_press)
{
    if (!is_ours()) return 0;
    if (!long_press && trigger != BY_MOTOR_UP && trigger != BY_MOTOR_OFF) {
        fpvos_rec_arm_by_hand(&g_arm);
        if (go(!record_runs(), trigger) != 0) beep_play(FPVOS_TONE_REC_FAIL);
    }
    return 1;
}

/* GlassCoolie::handleRecordCaptureKeyEvent(bool, unsigned char) */
__attribute__((visibility("default")))
void _ZN11GlassCoolie27handleRecordCaptureKeyEventEbh(void *self, _Bool long_press, unsigned char trigger)
{
    static void (*real)(void *, _Bool, unsigned char);
    if (!real) real = (void (*)(void *, _Bool, unsigned char))tg_sym_next("_ZN11GlassCoolie27handleRecordCaptureKeyEventEbh", NULL);
    if (!record_press(trigger, long_press) && real) real(self, long_press, trigger);
}

/* Record in the shortcut bar: grey and dead without an aircraft */
__attribute__((visibility("default"))) int DuQuickBarRecordCaptureItem_configFrameNumber(void *self)
{
    static int (*real)(void *);
    if (!real) *(void **)&real = tg_sym_next("DuQuickBarRecordCaptureItem_configFrameNumber", NULL);
    return is_ours() || !real ? 0 : real(self);    /* 0: white */
}

__attribute__((visibility("default"))) void DuQuickBarRecordCaptureItem_OnSetActive(void *self, unsigned char active)
{
    static void (*real)(void *, unsigned char);
    if (!real) *(void **)&real = tg_sym_next("DuQuickBarRecordCaptureItem_OnSetActive", NULL);
    if (real) real(self, is_ours() ? (unsigned char)record_runs() : active);
}

__attribute__((visibility("default"))) void DuQuickBarRecordCaptureItem_onTap(void *self, void *sender)
{
    static void (*real)(void *, void *);
    if (!real) *(void **)&real = tg_sym_next("DuQuickBarRecordCaptureItem_onTap", NULL);
    if (record_press(BY_QUICK_BAR, 0)) DuQuickBarRecordCaptureItem_OnSetActive(self, 0);
    else if (real) real(self, sender);
}

void record_armed(int armed)
{
    __atomic_store_n(&g_armed, armed, __ATOMIC_RELEASE);
}

static int by_itself(void)
{
    int v = 0;
    return g_setting && (g_setting(SET_MOTOR_UP, &v) & 1) && v == 1;
}

/* A link that is lost, or that says nothing of it, changes nothing: a dropout in flight does not end the file */
static void armed_step(int on, int ours)
{
    static int was, set;
    if (!on) {
        __atomic_store_n(&g_armed, FPVOS_ARMED_LOST, __ATOMIC_RELEASE); /* the next session's is told anew */
        memset(&g_arm, 0, sizeof g_arm);
        was = set = 0;
        return;
    }
    const int said = __atomic_load_n(&g_armed, __ATOMIC_ACQUIRE);
    const int is = said == FPVOS_ARMED_YES ? 1 : said == FPVOS_ARMED_NO ? 0 : was;
    if (is != was) {
        if (is) set = by_itself(); /* DJI's setting, as it is at that moment */
        TG_LOG(H, TG_INFO, "recording: armed %d, by itself %s", is, set || access(g_path_arming, F_OK) == 0 ? "on" : "off");
        was = is;
    }
    if (!ours) { /* only looked at, so that nothing begins late */
        g_arm.armed = is;
        g_arm.ours = 0;
        return;
    }
    const int act = fpvos_rec_arm_step(&g_arm, is && (set || access(g_path_arming, F_OK) == 0), record_runs(), (uint32_t)mono_ms());
    if (act == FPVOS_REC_STOP) go(0, BY_MOTOR_OFF);
    else if (act == FPVOS_REC_START && go(1, BY_MOTOR_UP) != 0 && g_arm.starts >= FPVOS_REC_ARM_STARTS) beep_play(FPVOS_TONE_REC_FAIL);
}

/* By what the recorder does, not by what it was asked: the pilot hears that it runs, that it ended, and if that was not our doing */
static void tone_step(int on, int ours)
{
    static int was, told;
    const int s = state(), is = s == RECORDING;
    const int64_t due = __atomic_load_n(&g_due_ms, __ATOMIC_ACQUIRE);
    if (is && !was && on && ours) {
        told = 1;
        beep_play(FPVOS_TONE_REC_START);
    } else if (!is && told) {
        told = 0;
        beep_play(__atomic_load_n(&g_ending, __ATOMIC_ACQUIRE) ? FPVOS_TONE_REC_STOP : FPVOS_TONE_REC_FAIL);
    } else if (!is && ours && due && mono_ms() > due) {
        beep_play(FPVOS_TONE_REC_FAIL);
    }
    if (due && (is || mono_ms() > due)) __atomic_store_n(&g_due_ms, 0, __ATOMIC_RELEASE);
    was = is;
}

/* DJI's "Camera View Recording" decides it. Off, there is no O4 video to record during a session, and no file (seen with the
 * Analog mod) */
static void source_step(void)
{
    static int told;
    int type = -1;
    if (!g_ours) { told = 0; return; }
    if (told || !g_source) return;
    told = 1;
    if (g_source(&type) == 0 && type != 1) TG_LOG(H, TG_WARN, "recording: takes source %d, not the panel: is Camera View Recording on?", type);
}

/* fpvos_view removes the request when it cannot record */
static void stream_step(void)
{
    if (g_asked && access(g_path_stream_file, F_OK) != 0) { /* tone_step() says it failed */
        if (g_stream) fpvos_rec_arm_failed(&g_arm, (uint32_t)mono_ms());
        g_stream = g_asked = 0;
    }
    else if (g_stream && !g_asked) touch(g_path_stream_file), g_asked = 1;
    else if (!g_stream && g_asked) (void)unlink(g_path_stream_file), g_asked = 0;
}

void record_step(int on)
{
    static int said;
    if (unlink(g_path_ask) == 0 && on && is_ours()) { /* "Record" in the menu */
        fpvos_rec_arm_by_hand(&g_arm);
        go(!record_runs(), BY_QUICK_BAR);
    }
    stream_step();
    static int was_on;
    if (was_on && !on) (void)unlink(g_path_hud), (void)unlink(g_path_only); /* left by a program that ended badly */
    was_on = on;
    __atomic_store_n(&g_in_hud, access(g_path_hud, F_OK) == 0, __ATOMIC_RELAXED);
    __atomic_store_n(&g_only, access(g_path_only, F_OK) == 0, __ATOMIC_RELAXED);
    const int runs = on && record_runs(); /* for the HUD */
    if (runs != said) {
        said = runs;
        if (runs) touch(g_path_now);
        else (void)unlink(g_path_now);
    }
    source_step();
    if (R.get) {
        rate_step(on);
        const int ours = !on || is_ours();
        armed_step(on, ours);
        tone_step(on, ours);
    }
    if (on || !R.get || !g_ours) return;
    if (!record_runs() || go(0, BY_SESSION_END) == 0) g_ours = 0;     /* else again next round */
}

void record_start(const tg_host *host)
{
    H = host;
    char run[200];
    if (host->path && host->path(TG_PATH_KIND_RUN, NULL, run, sizeof run) > 0) {
        static const struct { char *to; const char *name; } files[] = {
            { g_path_now, TG_FPVOS_RECORDING_FILE }, { g_path_ask, TG_FPVOS_REC_REQUEST_FILE }, { g_path_from, TG_FPVOS_REC_SOURCE_FILE },
            { g_path_arming, TG_FPVOS_REC_ON_ARM_FILE }, { g_path_stream_file, TG_FPVOS_STREAM_REC_FILE }, { g_path_hud, TG_FPVOS_HUD_REC_FILE },
            { g_path_only, TG_FPVOS_REC_ONLY_FILE } };
        for (unsigned i = 0; i < sizeof files / sizeof *files; i++) {
            snprintf(files[i].to, sizeof g_path_now, "%s/%s", run, files[i].name);
            (void)unlink(files[i].to);
        }
    }
    *(void **)&g_param_get = tg_sym("media_recorder_get_param");
    *(void **)&g_param_set = tg_sym("media_recorder_set_param");
    void *get = tg_sym("_ZN13RecordManager11getInstanceEv");
    *(void **)&R.start = tg_sym("_ZN13RecordManager11startRecordEv");
    *(void **)&R.stop = tg_sym("_ZN13RecordManager10stopRecordEv");
    *(void **)&R.state = tg_sym("_ZN13RecordManager11getRecStateEv");
    *(void **)&g_setting = tg_sym("user_settings_wrapper_get_item");
    if (!g_setting) TG_LOG(H, TG_WARN, "no recording by itself: this UI does not tell its setting");
    *(void **)&g_source = tg_sym("media_service_get_stream_type");
    if (get && R.start && R.stop && R.state) *(void **)&R.get = get;
    else TG_LOG(H, TG_WARN, "no recording during a session: missing symbols");
    if (!TG_S2DSP_BOARD_N3) rec_times_start(H, state); /* its limits are for a panel at 100 Hz; the N3's has 60 */
}
