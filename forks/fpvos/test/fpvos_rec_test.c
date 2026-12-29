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

static void *m_get(void) { return &g_state; }
static int m_state(void *m) { (void)m; return g_state; }
static int m_start(void *m) { (void)m; g_starts++; if (g_fail) return -1; g_state = RECORDING; return 0; }
static int m_stop(void *m) { (void)m; g_stops++; g_state = IDLE; return 0; }
static int m_setting(int item, int *v) { g_item = item; if (g_there) *v = g_value; return 0x100 | g_there; } /* a bool: only bit 0 counts */
static void m_key(void *self, _Bool l, unsigned char by) { (void)self; (void)l; (void)by; g_stock++; }
int stock_osd_in_session(void) { return g_on; }
static void quiet(char level, const char *who, const char *fmt, ...) { (void)level; (void)who; (void)fmt; }

static void *fake_dlsym(void *lib, const char *n) {
    static const struct { const char *name; void (*fn)(void); } k[] = {
        { "_ZN13RecordManager11getInstanceEv", (void (*)(void))m_get }, { "_ZN13RecordManager11startRecordEv", (void (*)(void))m_start },
        { "_ZN13RecordManager10stopRecordEv", (void (*)(void))m_stop }, { "_ZN13RecordManager11getRecStateEv", (void (*)(void))m_state },
        { "user_settings_wrapper_get_item", (void (*)(void))m_setting },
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

    /* ended by hand in flight: it stays ended; started by hand before: that one goes on, and ends with the flight */
    told(FPVOS_ARMED_YES, 1000);
    key(BY_QUICK_BAR, 0);
    told(FPVOS_ARMED_YES, 5000);
    told(FPVOS_ARMED_NO, 1000);
    assert(counts(1, 1));
    key(4, 0);                                  /* the RC's is a press like any other */
    told(FPVOS_ARMED_YES, 1000);
    told(FPVOS_ARMED_NO, 1000);
    assert(counts(1, 1));

    /* a short loss does nothing, a long one ends the file, and there is a new one after it */
    told(FPVOS_ARMED_YES, 1000);
    rounds(5000);
    told(FPVOS_ARMED_YES, 1000);
    assert(counts(1, 0));
    rounds(7000);
    assert(counts(0, 1));
    told(FPVOS_ARMED_UNTOLD, 1000);
    told(FPVOS_ARMED_YES, 1000);
    assert(counts(1, 0));
    told(FPVOS_ARMED_NO, 1000);
    assert(counts(0, 1));

    /* not known for a while: nothing changes. By hand without a flight: only the loss of the link ends it */
    key(BY_QUICK_BAR, 0);
    told(FPVOS_ARMED_UNTOLD, 1000);
    told(FPVOS_ARMED_NO, 1000);
    assert(counts(1, 0));
    rounds(7000);
    assert(counts(0, 1));

    /* DJI's setting is off, or there is none for this aircraft */
    for (int i = 0; i < 2; i++) {
        g_there = i;
        g_value = 0;
        told(FPVOS_ARMED_NO, 1000);
        told(FPVOS_ARMED_YES, 1000);
        key(BY_QUICK_BAR, 0);
        told(FPVOS_ARMED_NO, 1000);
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
    told(FPVOS_ARMED_YES, 1000);
    assert(counts(1, 0));
    told(FPVOS_ARMED_NO, 1000);
    assert(counts(0, 1));
    g_fail = 1;
    told(FPVOS_ARMED_YES, 60000);
    assert(g_starts == TRIES && g_state == IDLE);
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
    printf("fpvos_rec_test: ok\n");
    return 0;
}
