/*
 * fpvos_rec_test.c — recording by itself (fpvos_rec.h) and record.c over a pretended RecordManager, setting and clock.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <string.h>
#include <time.h>

static void *fake_dlsym(void *lib, const char *name);
static int fake_clock(clockid_t id, struct timespec *t);
#include "tg_fpvos_contract.h"
#undef TG_S2DSP_BOARD_N3
static int g_n3;                                /* the Goggles N3: its recorder gets the panel's rate */
#define TG_S2DSP_BOARD_N3 g_n3
#define dlsym fake_dlsym
#define clock_gettime fake_clock
#include "../preload/record.c"
#undef dlsym
#undef clock_gettime
#undef NDEBUG
#include <assert.h>
#include <stdio.h>

static int g_state = 1, g_starts, g_stops, g_fail, g_there = 1, g_value = 1, g_item, g_on, g_stock;
static int64_t g_now = 1000000;
static uint32_t g_fps = 50, g_sets;             /* the recorder's rate, and how often it was set */
static int g_known = 1, g_fps_start;            /* DJI has asked its recorder something; the rate as the recording began */

static void *m_get(void) { return &g_state; }
static int m_state(void *m) { (void)m; return g_state; }
static int g_dead;                              /* it says yes to a start, and does nothing */
static int m_start(void *m) { (void)m; g_starts++; g_fps_start = (int)g_fps; if (g_fail) return -1; if (!g_dead) g_state = RECORDING; return 0; }
static int m_stop(void *m) { (void)m; g_stops++; g_state = IDLE; return 0; }
static int m_setting(int item, int *v) { g_item = item; if (g_there) *v = g_value; return 0x100 | g_there; } /* a bool: only bit 0 counts */
static void m_key(void *self, _Bool l, unsigned char by) { (void)self; (void)l; (void)by; g_stock++; }
int stock_osd_in_session(void) { return g_on; }
static char g_heard[64];                        /* the tones: + begins, - ends, ! failed */
void beep_play(int tone) {
    const size_t n = strlen(g_heard);
    assert(tone >= FPVOS_TONE_REC_START && tone <= FPVOS_TONE_REC_FAIL && n + 1 < sizeof g_heard);
    g_heard[n] = "+-!"[tone - FPVOS_TONE_REC_START];
    g_heard[n + 1] = 0;
}
static int heard(const char *want) {
    const int ok = !strcmp(g_heard, want);
    if (!ok) printf("tones: %s, wanted %s\n", g_heard, want);
    g_heard[0] = 0;
    return ok;
}
static int g_source_is = 1, g_warned, g_running, g_times;       /* g_times: starts and stops told to rec_times.c */
static int m_source(int *type) { *type = g_source_is; return 0; }
void rec_times_start(const tg_host *host, int (*s)(void)) { (void)host; assert(s); }
void rec_times_began(int64_t t0) { assert(t0 == g_now * 1000000 && !g_running); g_running = 1; g_times++; }
void rec_times_stopped(void) { g_running = 0; g_times++; }
static void quiet(char level, const char *who, const char *fmt, ...) { (void)level; (void)who; g_warned += strstr(fmt, "not the panel") != NULL; }

void *clip_recorder_handle(void) { return g_known ? &g_fps : NULL; }
static int m_get_param(void *h, void *param) {
    rec_param_t *p = param;
    assert(h == &g_fps && p->mask == PARAM_FPS && p->id == RECORDER_ID);
    p->fps_num = g_fps << 16, p->fps_den = 1u << 16;
    return 0;
}
static int m_set_param(void *h, void *param) {
    const rec_param_t *p = param;
    assert(h == &g_fps && p->mask == PARAM_FPS && p->id == RECORDER_ID && p->fps_den == 1u << 16 && g_state == IDLE);
    g_fps = p->fps_num >> 16, g_sets++;
    return 0;
}

static void *fake_dlsym(void *lib, const char *n) {
    static const struct { const char *name; void (*fn)(void); } k[] = {
        { "_ZN13RecordManager11getInstanceEv", (void (*)(void))m_get }, { "_ZN13RecordManager11startRecordEv", (void (*)(void))m_start },
        { "_ZN13RecordManager10stopRecordEv", (void (*)(void))m_stop }, { "_ZN13RecordManager11getRecStateEv", (void (*)(void))m_state },
        { "user_settings_wrapper_get_item", (void (*)(void))m_setting },
        { "media_recorder_get_param", (void (*)(void))m_get_param }, { "media_recorder_set_param", (void (*)(void))m_set_param },
        { "media_service_get_stream_type", (void (*)(void))m_source },
        { "_ZN11GlassCoolie27handleRecordCaptureKeyEventEbh", (void (*)(void))m_key },
    };
    void *p = NULL;
    (void)lib;
    for (size_t i = 0; i < sizeof k / sizeof k[0]; i++) if (!strcmp(n, k[i].name)) memcpy(&p, &k[i].fn, sizeof p);
    return p;
}
static int fake_clock(clockid_t id, struct timespec *t) {
    (void)id;
    t->tv_sec = (time_t)(g_now / 1000);
    t->tv_nsec = (long)(g_now % 1000) * 1000000;
    return 0;
}

static void rounds(int ms) { for (; ms > 0; ms -= 250) { g_now += 250; record_step(g_on); } }
static void told(int armed, int ms) { for (; ms > 0; ms -= 250) { record_armed(armed); rounds(250); } }
static void key(int by, int long_press) { _ZN11GlassCoolie27handleRecordCaptureKeyEventEbh(NULL, long_press != 0, (unsigned char)by); }
static int counts(int starts, int stops) { const int ok = g_starts == starts && g_stops == stops; g_starts = g_stops = 0; return ok; }

static void test_armed(void) {
    uint64_t since = 0, t = 5000000;
    assert(fpvos_armed(&since, 0, -1, t) == FPVOS_ARMED_UNTOLD);             /* the setting is not known yet */
    assert(fpvos_armed(&since, 0, 1, t) == FPVOS_ARMED_UNTOLD);
    assert(fpvos_armed(&since, 0, 1, t + 999999) == FPVOS_ARMED_UNTOLD);     /* that power may be from before it was set */
    assert(fpvos_armed(&since, 0, 1, t + 1000000) == FPVOS_ARMED_YES);
    assert(fpvos_armed(&since, 1, 1, t + 1250000) == FPVOS_ARMED_NO);
    assert(fpvos_armed(&since, -1, 1, t + 1500000) == FPVOS_ARMED_UNTOLD);
    assert(fpvos_armed(&since, 0, 0, t + 1750000) == FPVOS_ARMED_UNTOLD);    /* always at full power: that says nothing */
    assert(fpvos_armed(&since, 0, 1, t + 2000000) == FPVOS_ARMED_UNTOLD && since == t + 2000000);
}

int main(void) {
    static const tg_host host = { .log = quiet, .mod_id = "fpvos" };
    test_armed();
    record_start(&host);

    /* a flight */
    g_on = 1;
    rounds(1000);
    told(FPVOS_ARMED_UNTOLD, 1000);
    told(FPVOS_ARMED_NO, 5000);
    assert(counts(0, 0));
    told(FPVOS_ARMED_YES, 60000);
    assert(counts(1, 0) && g_state == RECORDING && g_item == 5);
    told(FPVOS_ARMED_NO, 5000);
    assert(counts(0, 1) && g_state == IDLE);

    assert(heard("+-"));

    /* disarmed for less than 3 s: the same file goes on */
    told(FPVOS_ARMED_YES, 1000);
    told(FPVOS_ARMED_NO, 2000);
    told(FPVOS_ARMED_YES, 5000);
    assert(counts(1, 0));
    told(FPVOS_ARMED_NO, 4000);
    assert(counts(0, 1));

    /* ended by hand in flight: it stays ended; started by hand before: that one goes on after the flight too */
    told(FPVOS_ARMED_YES, 1000);
    key(BY_QUICK_BAR, 0);
    told(FPVOS_ARMED_YES, 5000);
    told(FPVOS_ARMED_NO, 4000);
    assert(counts(1, 1));
    key(4, 0);                                  /* the RC's is a press like any other */
    told(FPVOS_ARMED_YES, 1000);
    told(FPVOS_ARMED_NO, 60000);
    assert(counts(1, 0));
    key(4, 0);
    assert(counts(0, 1));

    /* the link is lost in flight, for however long: the file goes on, and ends with the flight */
    told(FPVOS_ARMED_YES, 1000);
    rounds(5000);
    told(FPVOS_ARMED_YES, 1000);
    assert(counts(1, 0));
    rounds(60000);
    told(FPVOS_ARMED_LOST, 1000);
    told(FPVOS_ARMED_UNTOLD, 1000);
    told(FPVOS_ARMED_YES, 1000);
    assert(counts(0, 0));
    told(FPVOS_ARMED_NO, 4000);
    assert(counts(0, 1));

    /* not known for a while: nothing changes. By hand without a flight: only by hand does it end */
    key(BY_QUICK_BAR, 0);
    told(FPVOS_ARMED_UNTOLD, 1000);
    told(FPVOS_ARMED_NO, 1000);
    assert(counts(1, 0));
    rounds(7000);
    assert(counts(0, 0));
    key(BY_QUICK_BAR, 0);
    assert(counts(0, 1));

    /* DJI's setting is off, or there is none for this aircraft */
    for (int i = 0; i < 2; i++) {
        g_there = i;
        g_value = 0;
        told(FPVOS_ARMED_NO, 1000);
        told(FPVOS_ARMED_YES, 1000);
        key(BY_QUICK_BAR, 0);
        told(FPVOS_ARMED_NO, 4000);
        assert(counts(1, 0));                   /* that was by hand */
        key(BY_QUICK_BAR, 0);
        assert(counts(0, 1));
    }
    g_value = 1;

    /* armed while the last one is still being closed: as soon as it is; no card: not for ever */
    g_state = STOPPING;
    told(FPVOS_ARMED_YES, 1000);
    assert(counts(0, 0));
    g_state = IDLE;
    told(FPVOS_ARMED_YES, 2000);
    assert(counts(1, 0));
    told(FPVOS_ARMED_NO, 4000);
    assert(counts(0, 1));
    g_fail = 1;
    told(FPVOS_ARMED_YES, 60000);
    assert(g_starts == FPVOS_REC_ARM_STARTS && g_state == IDLE);
    g_heard[0] = 0;
    told(FPVOS_ARMED_NO, 1000);
    told(FPVOS_ARMED_YES, 60000);
    assert(heard("!"));                         /* once, not for every try */
    g_fail = 0;
    (void)counts(0, 0);
    told(FPVOS_ARMED_NO, 1000);

    /* the session ends in flight: the file is closed, and what comes after it is DJI's own */
    told(FPVOS_ARMED_YES, 1000);
    g_on = 0;
    told(FPVOS_ARMED_YES, 5000);
    assert(counts(1, 1) && g_state == IDLE);
    key(BY_MOTOR_UP, 0);
    assert(g_stock == 1);
    g_on = 1;                                   /* and in a session DJI's own word on the motors is not taken */
    key(BY_MOTOR_UP, 0);
    key(BY_MOTOR_OFF, 0);
    key(BY_QUICK_BAR, 1);
    assert(g_stock == 1 && counts(0, 0));

    /* every start and stop was told, a start that failed was not; and that the recorder takes the O4 video, once a recording */
    assert(!g_running && g_times > 0 && !g_warned);
    g_times = 0;
    g_fail = 1;
    key(BY_QUICK_BAR, 0);
    assert(g_times == 0);
    g_fail = 0;
    g_source_is = 0;
    for (int i = 0; i < 2; i++) {
        key(BY_QUICK_BAR, 0);
        rounds(2000);
        key(BY_QUICK_BAR, 0);
        rounds(500);
    }
    assert(g_times == 4 && g_warned == 2 && !g_running);

    /* tones: by what the recorder does */
    g_heard[0] = 0;
    g_fail = 1;
    key(BY_QUICK_BAR, 0);
    rounds(10000);
    assert(heard("!"));                         /* refused: said at once, and once */
    g_fail = 0;
    g_dead = 1;
    key(BY_QUICK_BAR, 0);
    rounds(4000);
    assert(heard(""));
    rounds(10000);
    assert(heard("!"));                         /* it never ran */
    g_dead = 0;
    g_running = 0;                              /* rec_times.c copes with one that nobody stopped */
    key(BY_QUICK_BAR, 0);
    rounds(20000);
    assert(heard("+"));
    g_state = IDLE;                             /* the card is full */
    rounds(1000);
    assert(heard("!"));
    g_running = 0;
    key(BY_QUICK_BAR, 0);
    rounds(1000);
    g_on = 0;                                   /* the session's end stops it */
    rounds(1000);
    assert(heard("+-") && g_state == IDLE);
    g_state = RECORDING;                        /* DJI's own afterwards: not ours to tell */
    rounds(1000);
    g_on = 1;                                   /* even if a session begins now */
    rounds(1000);
    g_state = IDLE;
    rounds(1000);
    assert(heard(""));

    /* the N3: 60 pictures a second for a recording of ours, DJI's 50 again once it is over */
    assert(g_sets == 0 && g_fps == 50);         /* the Goggles 3's was left alone all along */
    g_n3 = 1, g_running = 0;
    key(BY_QUICK_BAR, 0);
    assert(g_fps_start == 60 && g_fps == 60);
    rounds(60000);
    assert(g_fps == 60 && g_sets == 1);
    key(BY_QUICK_BAR, 0);
    rounds(1000);
    key(BY_QUICK_BAR, 0);                       /* the next one soon after: no need to set it again */
    assert(g_fps_start == 60 && g_sets == 1);
    rounds(10000);
    key(BY_QUICK_BAR, 0);
    rounds(10000);
    assert(g_fps == 50 && g_sets == 2);
    key(BY_QUICK_BAR, 0);
    g_on = 0;                                   /* the session's end: at once */
    rounds(1000);
    assert(g_state == IDLE && g_fps == 50 && g_sets == 4);
    g_on = 1, g_fail = 1;                       /* would not start: given back too */
    key(BY_QUICK_BAR, 0);
    rounds(10000);
    assert(g_fps == 50 && g_sets == 6);
    g_fail = 0, g_fps = 48;                     /* a rate that is not known is left as it is, and so is one not to be asked for */
    key(BY_QUICK_BAR, 0);
    rounds(1000);
    key(BY_QUICK_BAR, 0);
    rounds(10000);
    g_fps = 50, g_known = 0;
    key(BY_QUICK_BAR, 0);
    rounds(1000);
    key(BY_QUICK_BAR, 0);
    rounds(10000);
    assert(g_fps == 50 && g_sets == 6 && g_state == IDLE);
    printf("fpvos_rec_test: ok\n");
    return 0;
}
