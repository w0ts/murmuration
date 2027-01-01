/*
 * fpvos_camera_test.c — a double tap for DJI's camera view, over a pretended VstManager and a pretended receiver that answers by fpvos_screen.h. The
 * clock is the test's own.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <fcntl.h>
#include <linux/input.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_screen.h"
#include "fpvos_session.h"

static int64_t g_time = 5000000;
static int t_clock(struct timespec *t) { t->tv_sec = g_time / 1000, t->tv_nsec = g_time % 1000 * 1000000; return 0; }
#define clock_gettime(c, t) t_clock(t)

/* DJI's side */
static void *t_sym(const char *name);
#define TG_SYM_H
#define tg_sym(name) t_sym(name)
#define tg_sym_next(name, self) t_sym(name)
static char g_keys[] = "/tmp/fpvos_keys_XXXXXX";
#define CAMERA_BACK_DEV g_keys
#include "../preload/camera_view.c"
#undef clock_gettime

static int g_vst, g_vlv, g_open, g_set, g_aborts, g_opened, g_closed;
static int64_t g_until;
static int S_has(void);
static void toggle_vlv(void *self) { assert(self == &g_vlv); (void)_ZN16VirtualLvManager19doSetVirtualLvStateEb(self, !g_open); }
static void toggle_vst(void *self) { assert(self == &g_vst); (void)_ZN10VstManager16setVstStateAsyncEb(self, !g_open); }
static int set_vst(void *self, _Bool on) {
    assert(self == &g_vst);
    if (g_until) return -1001;
    g_set = on, g_until = g_time + 900;
    return 0;
}
static int set_vlv(void *self, _Bool on) { assert(self == &g_vlv); return _ZN10VstManager16setVstStateAsyncEb(&g_vst, on); }
static long push(void *self, int a, int b) { (void)self; (void)a; (void)b; return 7; }
static long type(void *self, int t) { (void)self; (void)t; return 8; }
static void *vst(void) { return &g_vst; }
static void *vlv(void) { return &g_vlv; }
static int state(void *self) { assert(self == &g_vst); return g_open; }
static void *t_sym(const char *name) {
    union { void *p; void (*v)(void *); int (*s)(void *, _Bool); long (*l)(void *, int, int); long (*t)(void *, int); void *(*i)(void); int (*g)(void *); } f = { 0 };
    if (!strcmp(name, VLV_TOGGLE)) f.v = toggle_vlv;
    else if (!strcmp(name, VST_TOGGLE)) f.v = toggle_vst;
    else if (!strcmp(name, VST_SET)) f.s = set_vst;
    else if (!strcmp(name, VLV_SET)) f.s = set_vlv;
    else if (!strcmp(name, VST_PUSH)) f.l = push;
    else if (!strcmp(name, VST_TYPE)) f.t = type;
    else if (!strcmp(name, VST_INSTANCE)) f.i = vst;
    else if (!strcmp(name, VLV_INSTANCE)) f.i = vlv;
    else if (!strcmp(name, VST_STATE)) f.g = state;
    return f.p;
}

/* The receiver, as fpvos_join_screen.h */
static struct { int runs, up, busy, slow, bad; fpvos_screen s; } R;
static char g_dir[] = "/tmp/fpvos_cam_XXXXXX";
static int S_has(void) { return R.up ? R.s.has : FPVOS_SCREEN_AWAY; } /* without a receiver the plane is DJI's */
static int runs(void) { return R.runs; }
static void receiver(void) {
    if (!R.up) return;
    const int away = fpvos_lock_held(g_away);
    const fpvos_screen_in in = { .away = away, .busy = R.busy };
    const int to = R.slow ? R.s.has : fpvos_screen_step(&R.s, &in);
    if (to != R.s.has) fpvos_screen_done(&R.s, to, !R.bad);
    const char *w = fpvos_screen_word(&R.s);
    if (!w) { (void)unlink(g_answer); return; }
    char n[16] = "";
    FILE *f = fopen(g_away, "r");
    assert(f);
    (void)fgets(n, sizeof n, f);
    fclose(f);
    f = fopen(g_answer, "w");
    assert(f && fprintf(f, "%s %d", w, atoi(n)) > 0 && fclose(f) == 0);
}
static void ms(int n) {
    for (int i = 0; i < n; i += 50) {
        g_time += 50;
        receiver();
        if (g_until && g_time >= g_until) {
            g_until = 0;
            if (g_set != g_open) {
                if (g_set) g_opened++;
                else g_closed++;
                if (S_has() != FPVOS_SCREEN_AWAY) g_aborts++; /* it has no plane */
                g_open = g_set;
            }
            assert(_ZN10VstManager16pushVstStateToEWE20LIVEVIEW_VST_STATE_t19VST_SWITCH_RESULT_E(&g_vst, g_open, 0) == 7);
        }
        if (g_time % 250 == 0) camera_view_step();
    }
}
static void a_tap(void) { _ZN16VirtualLvManager32triggerVirtualToggleRequestByIMUEv(&g_vlv); }
#define settled(open) do { \
    assert(g_open == (open) && !g_aborts); \
    assert(fpvos_lock_held(g_away) == (open)); \
    assert(!R.up || R.s.has == ((open) ? FPVOS_SCREEN_AWAY : FPVOS_SCREEN_OURS)); \
} while (0)
static void a_key(int code) {
    struct input_event e = { .type = EV_KEY, .code = (uint16_t)code, .value = 1 };
    const int fd = open(g_keys, O_WRONLY | O_APPEND);
    assert(fd >= 0 && write(fd, &e, sizeof e) == (ssize_t)sizeof e && close(fd) == 0);
}

static void quiet(char level, const char *tag, const char *fmt, ...) { (void)level; (void)tag; (void)fmt; }

int main(void) {
    int fd = mkstemp(g_keys);
    assert(fd >= 0 && close(fd) == 0 && mkdtemp(g_dir) && setenv("TG_RUN_ROOT", g_dir, 1) == 0);
    tg_host host = { 0 };
    host.log = quiet;
    camera_view_start(&host, g_dir, runs);
    assert(_ZN10VstManager15pushVstTypeToEWE19LIVEVIEW_VST_TYPE_t(&g_vst, 1) == 8);
    ms(1000);
    settled(0);

    /* no session: as ever, but the lock says it */
    a_tap();
    assert(g_until);
    ms(2000);
    settled(1);
    a_tap();
    ms(1000);
    assert(!g_open && fpvos_lock_held(g_away)); /* DJI still lets the plane go */
    ms(2500);
    settled(0);

    /* a session starts behind an open view: that is closed once, and the receiver waits as long */
    a_tap();
    ms(2000);
    R.runs = 1;
    ms(1000);
    assert(fpvos_lock_held(g_away));
    ms(4000);
    settled(0);
    R.up = 1;
    ms(1000);

    /* over our picture: the plane first */
    R.slow = 1;
    a_tap();
    ms(1000);
    assert(!g_until && !g_open);
    a_tap(); /* impatient: one is enough */
    R.slow = 0;
    ms(2000);
    settled(1);
    ms(20000);
    settled(1);
    a_tap();
    a_tap(); /* the second would open it again */
    ms(4000);
    settled(0);

    /* Back closes it, no other button */
    a_tap();
    ms(3000);
    settled(1);
    a_key(TG_KEY_OK_CODE);
    ms(3000);
    settled(1);
    a_key(TG_KEY_BACK_CODE);
    ms(5000);
    settled(0);
    assert(truncate(g_keys, 0) == 0); /* the real one tells only what comes after it is opened */
    assert(g_opened == 4 && g_closed == 4 && !camera_view_refused());

    /* the receiver does not, or cannot; or says nothing: the tap is dropped, and the next one is a new asking */
    R.busy = 1;
    a_tap();
    ms(1000);
    assert(!g_until && camera_view_refused());
    ms(5000);
    settled(0);
    R.busy = 0;
    R.bad = 1;
    a_tap();
    ms(1000);
    assert(camera_view_refused());
    R.bad = 0;
    ms(5000);
    settled(0);
    R.slow = 1;
    a_tap();
    ms(4000);
    assert(!camera_view_refused());
    ms(1000);
    assert(camera_view_refused() && !fpvos_lock_held(g_away));
    R.slow = 0;
    ms(4000);
    settled(0);
    a_tap();
    ms(3000);
    settled(1);
    a_tap();
    ms(4000);
    settled(0);

    /* DJI's own code: not over our picture */
    assert(_ZN10VstManager16setVstStateAsyncEb(&g_vst, 1) == SET_NOT_NOW && !g_until);

    /* the session ends with the view open, and with a tap in hand */
    a_tap();
    ms(3000);
    settled(1);
    R.runs = R.up = 0;
    R.s = (fpvos_screen){ 0 };
    ms(3000);
    settled(1);
    a_tap();
    ms(4000);
    settled(0);
    R.runs = R.up = R.slow = 1;
    ms(1000);
    a_tap();
    ms(500);
    R.runs = R.up = R.slow = 0;
    ms(1000);
    assert(!g_open && !g_until && !fpvos_lock_held(g_away));
    ms(2000);
    assert(_ZN10VstManager16setVstStateAsyncEb(&g_vst, 1) == 0); /* and no session: as ever */
    ms(3000);
    settled(1);
    a_tap();
    ms(4000);
    settled(0);

    /* the home screen's side closes it for a session that begins, by a tap of its own: before our request, and just after it. One toggle each */
    for (int ours_first = 0; ours_first < 2; ours_first++) {
        a_tap();
        ms(3000);
        settled(1);
        const int closed = g_closed, opened = g_opened;
        if (!ours_first) a_tap();
        R.runs = R.up = 1;
        ms(100);
        if (ours_first) a_tap();
        ms(5000);
        assert(!g_open && !g_until && g_closed == closed + 1 && g_opened == opened && R.s.has == FPVOS_SCREEN_OURS);
        R.runs = R.up = 0;
        R.s = (fpvos_screen){ 0 };
        ms(3000);
    }

    /* it opens over our picture in a way nobody knows of: we never close it, for that aborts the media server */
    R.runs = R.up = 1;
    ms(1000);
    g_set = 1, g_until = g_time + 100;
    ms(2000);
    assert(g_open && R.s.has == FPVOS_SCREEN_OURS && g_aborts == 1);
    a_tap();
    ms(3000);
    assert(g_open && !g_until && !fpvos_lock_held(g_away) && camera_view_refused());

    (void)unlink(g_answer), (void)unlink(g_away), (void)unlink(g_keys);
    assert(rmdir(g_dir) == 0);
    printf("fpvos_camera_test: ok\n");
    return 0;
}
