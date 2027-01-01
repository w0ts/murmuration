/*
 * fpvos_record_test.c — who starts and ends the goggles' recorder during a session: record.c over a pretended RecordManager, alone and with another
 * program that does it (run/fpvos/front, recorder=1).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <stdint.h>
#include <string.h>
#include "fpvos_sym.h"
static void *fake_sym(const char *name);
static void *fake_next(const char *name, const void *self);
#define tg_sym fake_sym
#define tg_sym_next fake_next
#include "../preload/record.c"
#undef tg_sym
#undef NDEBUG
#include <assert.h>
#include <stdlib.h>

static int g_state = IDLE, g_starts, g_stops, g_theirs, g_tones, g_tapped, g_session = 1, g_by_motor = 1, g_manager;
static void *m_get(void) { return &g_manager; }
static int m_start(void *m) { assert(m == &g_manager); g_starts++; g_state = RECORDING; return 0; }
static int m_stop(void *m) { assert(m == &g_manager); g_stops++; g_state = IDLE; return 0; }
static int m_state(void *m) { assert(m == &g_manager); return g_state; }
static int m_setting(int item, int *v) { *v = item == SET_MOTOR_UP && g_by_motor; return 1; }
static void n_key(void *self, _Bool l, unsigned char by) { (void)self; (void)l; (void)by; g_theirs++; }
static int n_grey(void *self) { (void)self; return 1; }
static void n_active(void *self, unsigned char on) { (void)self; (void)on; }
static void n_tap(void *self, void *sender) { (void)self; (void)sender; g_tapped++; }

#define GIVE(want, f) do { __typeof__(&f) q = f; if (!strcmp(name, want)) memcpy(&p, &q, sizeof p); } while (0)
static void *fake_sym(const char *name) {
    void *p = NULL;
    GIVE("_ZN13RecordManager11getInstanceEv", m_get);
    GIVE("_ZN13RecordManager11startRecordEv", m_start);
    GIVE("_ZN13RecordManager10stopRecordEv", m_stop);
    GIVE("_ZN13RecordManager11getRecStateEv", m_state);
    GIVE("user_settings_wrapper_get_item", m_setting);
    return p;
}
static void *fake_next(const char *name, const void *self) { /* DJI's own, or another program's before it */
    void *p = NULL;
    (void)self;
    GIVE("_ZN11GlassCoolie27handleRecordCaptureKeyEventEbh", n_key);
    GIVE("DuQuickBarRecordCaptureItem_configFrameNumber", n_grey);
    GIVE("DuQuickBarRecordCaptureItem_OnSetActive", n_active);
    GIVE("DuQuickBarRecordCaptureItem_onTap", n_tap);
    return p;
}
int stock_osd_in_session(void) { return g_session; }
void beep_play(int tone) { (void)tone; g_tones++; }
void *clip_recorder_handle(void) { return NULL; }
void rec_times_start(const tg_host *host, int (*st)(void)) { (void)host; (void)st; }
void rec_times_began(int64_t t0) { (void)t0; }
void rec_times_stopped(void) { }
static void quiet(char level, const char *who, const char *fmt, ...) { (void)level; (void)who; (void)fmt; }
static char g_dir[] = "/tmp/fpvos_record_XXXXXX";
static int dir_of(int kind, const char *name, char *out, int cap) { (void)kind; (void)name; return snprintf(out, (size_t)cap, "%s", g_dir); }

static void key(void) { _ZN11GlassCoolie27handleRecordCaptureKeyEventEbh(NULL, 0, 4); }
static void rounds(int n) { while (n--) record_step(1); }
static void still(int starts, int stops) { assert(g_starts == starts && g_stops == stops); g_starts = g_stops = 0; }

int main(void) {
    assert(mkdtemp(g_dir));
    static tg_host host;
    host.log = quiet;
    host.path = dir_of;
    record_start(&host);
    assert(R.get);

    /* alone: the keys and arming lead here */
    rounds(2);
    key();
    assert(record_runs() && !g_theirs);
    rounds(1);
    assert(g_tones == 1); /* it runs */
    key();
    rounds(1);
    still(1, 1);
    assert(g_tones == 2 && !DuQuickBarRecordCaptureItem_configFrameNumber(NULL));
    record_armed(FPVOS_ARMED_YES);
    rounds(2);
    still(1, 0);
    key();
    record_armed(FPVOS_ARMED_NO);
    rounds(2);
    still(0, 1);

    /* another program does it: the keys pass on, and arming is its own to see */
    record_front(1);
    g_tones = 0;
    key();
    DuQuickBarRecordCaptureItem_onTap(NULL, NULL);
    assert(g_theirs == 1 && g_tapped == 1 && DuQuickBarRecordCaptureItem_configFrameNumber(NULL) == 1);
    record_armed(FPVOS_ARMED_YES);
    rounds(3);
    still(0, 0);
    g_state = RECORDING; /* it starts one, and ends it: no tones of ours */
    rounds(3);
    assert(record_runs() && access(g_path_now, F_OK) == 0); /* the HUD and the sign know */
    g_state = IDLE;
    rounds(3);
    touch(g_path_ask); /* its menu's, or a late one: not kept for later */
    rounds(1);
    still(0, 0);
    assert(!g_tones && access(g_path_ask, F_OK) != 0);

    /* it is gone while the aircraft is armed: ours again, and no recording begins out of nothing */
    record_front(0);
    rounds(3);
    still(0, 0);
    key();
    rounds(1);
    still(1, 0);
    assert(g_tones == 1 && record_runs());

    /* it comes while a recording of ours runs: that one stays ours to the end */
    record_front(1);
    rounds(2);
    assert(DuQuickBarRecordCaptureItem_configFrameNumber(NULL) == 0);
    key();
    still(0, 1);
    assert(!record_runs() && g_theirs == 1);
    rounds(1);
    assert(g_tones == 2); /* and is heard to end */
    key();
    assert(g_theirs == 2);
    still(0, 0);

    /* the session ends: what the other program records is not ours to end */
    g_state = RECORDING;
    g_session = 0;
    record_step(0);
    still(0, 0);
    g_state = IDLE;
    record_front(0);
    (void)unlink(g_path_now);
    assert(rmdir(g_dir) == 0);
    printf("fpvos_record_test: ok\n");
    return 0;
}
