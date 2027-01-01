// SPDX-License-Identifier: AGPL-3.0-or-later
/*
 * analog_view: analog video from the goggles' own radio on the panels.
 *
 *   radio thread    samples from USB into a ring                             radio.c
 *   cleaning thread the receiver's DC offset, a piece of a frame at a time   offset.c
 *   main thread     FM and video decoding, line by line                      fm_cvbs_demod.c
 *   scaler thread   each line into the panel-sized picture as it comes in,   picture.c
 *                   right into the one that is on the panel
 *   pacing thread   the panel's refresh, kept just behind those lines         pace.h
 *   writing thread  the status and other small files on flash                later.h
 *   display         VIDEO0 plane below the stock UI                          screen.c
 */
#include <fcntl.h>
#include <getopt.h>
#include <math.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdarg.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>
#include <unistd.h>
#include "alive.h"
#include "camera.h"
#include "../now_dir.h"
#include "antenna.h"
#include "fm_cvbs_demod.h"
#include "../gen/tg_analog_contract.h"
#include "settings.h"
#include "step.h"
#include "ready.h"
#include "load.h"
#include "offset.h"
#include "pair.h"
#include "mrc4.h"
#include "iqlp.h"
#include "follow.h"
#include "gain.h"
#include "gfsk.h"
#include "headband.h"
#include "hud.h"
#include "later.h"
#include "logstamp.h"
#include "pace.h"
#include "picture.h"
#include "grain.h"
#include "sharp.h"
#include "radio.h"
#include "frame_ring.h"
#include "scan.h"
#include "side.h"
#include "side_switch.h"
#include "beside_once.h"
#include "scan_order.h"
#if TG_SCAN_BESIDE
#include "../radio_obey.h"
#include "../spectrum.h"
#endif
#include "../radio_drone.h"
#include "../radio_obey.h"
#include "screen.h"
#include "service.h"
#include "trim.h"
#include "video.h"
#include "tg_contract.h"
#include "panel_blur.h"

#define RADIO_ME "analog"               /* our name in the home screen's files */


/* Ahead of the goggles' other programs, which keep all four cores busy: with normal priority half of a
 * field's time went by waiting for a core. Above DJI's real-time threads too (dji_sys receives the radio's
 * messages at 19, four times a second: each took the decoder's or the scaler's core), under the kernel's interrupt
 * threads (50). Below the radio's thread (RADIO_PRIO); together the threads need less than two cores. */
#define PRIO_PACER 37
#define PRIO_WORK  36                   /* cleaner, decoder, scaler: none takes another's core */
static void first_in_line(int prio) {
    const struct sched_param sp = { .sched_priority = prio };
    if (pthread_setschedparam(pthread_self(), SCHED_FIFO, &sp) != 0) setpriority(PRIO_PROCESS, 0, -10);
}

static volatile int g_exit;
static void on_signal(int s) { (void)s; g_exit = 1; }

/* ---- decoder → scaler: fields that are still growing ---- */
#define FIELDS 3
static struct {
    pthread_mutex_t mu; pthread_cond_t cv;
    field_t f[FIELDS];
    unsigned begun, taken;      /* fields started by the decoder / finished by the scaler */
    int lines[FIELDS];          /* decoded so far */
    double sent[FIELDS];        /* when the last of them was complete on the air, but for the radio's constant delay */
    int state[FIELDS];          /* GROWING, SHOW, or DROP */
    int clear[FIELDS];          /* SHOW: a clear picture */
    int quit;
} P = { .mu = PTHREAD_MUTEX_INITIALIZER, .cv = PTHREAD_COND_INITIALIZER };
enum { GROWING, SHOW, DROP };

static struct { unsigned shown, no_buffer, late; uint64_t lat_sum, lat_max, scale_us; } g_out;

/* ---- the panel's refresh (pace.h) ---- */
static struct {
    pthread_mutex_t mu;
    pace_t p;
    int on, quit;               /* on: the panel can follow */
    unsigned sets, n, tears; double sum, max;           /* of the rows: from the radio to the panel */
    /* for the flight log, [0] noisy fields, [1] clear ones: how many, those with rows written after the panel had passed
     * them, such groups of rows, and by how much at most (us) */
    struct { unsigned fields, late, groups; double most; } late[2];
} G = { .mu = PTHREAD_MUTEX_INITIALIZER };

#define STARTS 6
#define SYNCS  7
static void pace_now(void) {
    int h, v, ok = 0, tries = 0, fast = 0, quit = 0;
    double missed = 0, first = 0, t[SYNCS];
    pthread_mutex_lock(&G.mu);
    h = G.p.h1; v = G.p.v1;
    const int lock = G.p.lock;
    const int m = G.p.m1;
    const double at = G.p.at, T = h * (double)v / PACE_MODE[m].pixels / (1 + G.p.clock * 1e-6), warm = G.p.warm;
    double pixels = PACE_MODE[G.p.m].pixels;    /* as it runs before the first try */
    pthread_mutex_unlock(&G.mu);
    do {
        int h0, v0;
        screen_timing(&h0, &v0);
        const double after = fast ? SCREEN_START_FAST : h == h0 && v == v0 ? SCREEN_START : SCREEN_START_NEW, takes = h0 * (double)v0 / pixels + after;
        ok = screen_stop(h, v, m) == 0;
        pixels = PACE_MODE[m].pixels;
        if (TG_PANEL_FIXED && ok) {     /* one of DJI's modes: the clock makes it the camera's rate */
            trim_base(m ? TG_CLOCK_PAL_BASE_PPM : TG_CLOCK_BASE_PPM);
            trim_set(G.p.clock);
        }
        const double soon = (double)now_us() + 300 + takes, start = at + ceil((soon - at) / T) * T - takes;
        for (double d; (d = start - (double)now_us()) > 0;) if (d > 200) usleep((useconds_t)(d - 100));
        ok = screen_start() == 0 && ok;
        int n = 0;
        screen_vsync();                 /* the first one is not always one */
        for (int i = 0; ok && i < 2 * SYNCS && n < SYNCS; i++) if (screen_vsync() == 0) t[n++] = (double)now_us();
        ok = ok && n == SYNCS;
        if (ok) missed = pace_missed(at, T, t, n);
        if (!tries) first = missed;
        fast = pace_same(after + missed, SCREEN_START_FAST, T);         /* the next one is rather of the same kind */
        if (TG_PANEL_FIXED) {           /* on the way out no more tries: the service waits 0.9 s for the panel to be put back */
            pthread_mutex_lock(&G.mu); quit = G.quit; pthread_mutex_unlock(&G.mu);
        }
    } while (++tries < STARTS && ok && !quit && pace_again(missed, tries, lock));
    pthread_mutex_lock(&G.mu);
    pace_ran(&G.p, m, h, v, ok, missed);
    G.on = ok; G.sets += (unsigned)tries;
    if (!ok) G.p.trim = G.p.clock = 0;
    pthread_mutex_unlock(&G.mu);
    if (!ok) trim_own();                /* whole fields from now on: nothing moves the clock any more */
    fprintf(stderr, "panel: %dx%d, %.2f Hz, after %d tries, off by %.1f ms (at first %.1f), camera to slow down by %.1f ppm%s\n", h, v, 1e6 / T, tries, missed / 1e3, first / 1e3, warm * 1e6, ok ? "" : ", failed");
}

static int g_width = PIC_W, g_height = PIC_H;      /* the picture's, set before the HUD and the pacer start */
static int g_chase = 1;
static void show_black(void);

/* The panel's refresh begins anew: nothing of an earlier timing holds. lock: the panel's clock can be moved */
static void pace_anew(double skew, int lock) {
    int h, v;
    pace_init(&G.p, skew);
    G.p.lock = lock;
    pace_window(&G.p, ((TG_SCREEN_H - g_height) / 2) & ~1, g_height);
    if ((G.on = g_chase && screen_timing(&h, &v) == 0 && (!TG_PANEL_FIXED || G.p.lock))) { G.p.h = h; G.p.v = v; }
}

static int screen_to_dji(void) {
    pthread_mutex_lock(&G.mu);
    const int was = G.on;
    G.on = 0;                           /* whole fields: no row goes into a picture that is on the panel */
    pthread_mutex_unlock(&G.mu);
    const int r = screen_give();
    if (r == 0) trim_own();
    else if (r == -2) g_exit = 1;       /* the service starts the picture again */
    else { pthread_mutex_lock(&G.mu); G.on = was; pthread_mutex_unlock(&G.mu); }
    return r;
}

static int screen_from_dji(void) {
    if (screen_take() < 0) return -1;
    show_black();
    pthread_mutex_lock(&G.mu);
    const pace_t p = G.p;               /* what is the camera's and the goggles', and not the timing's */
    pace_anew(p.skew, p.lock);
    G.p.field = p.field; G.p.warm = p.warm; G.p.aim = p.aim; G.p.gap = p.gap;
    pthread_mutex_unlock(&G.mu);
    return 0;
}

/* DJI's camera view (camera.h). The pacer's work: nobody else touches the panel's timing. The radio, the decoder and the scaler go
 * on; what they draw is dropped. 1: the screen is away */
#define TAKE_MS    100
#define TAKE_TRIES 250                  /* 25 s, as at the start (screen.c); then the service starts the picture again */
static int camera_round(void) {
    static int tries;
    const int want = camera_wants(), is = camera_answer();
    if (want ? is == want || is == -want : !is) return is > 0;
    if (want) {
        const int r = is > 0 ? 0 : screen_to_dji();
        fprintf(stderr, "camera view: %s (%d)\n", r == 0 ? "the screen is DJI's, receiving goes on" : "the screen stays ours", want);
        camera_is(r == 0 ? want : -want);
        tries = 0;
        return r == 0;
    }
    if (is > 0 && screen_from_dji() < 0) {
        if (!tries) fprintf(stderr, "camera view: closed, waiting for the video plane\n");
        if (++tries == TAKE_TRIES) { fprintf(stderr, "camera view: the video plane does not come back\n"); g_exit = 1; }
        usleep(TAKE_MS * 1000);
        return 1;
    }
    if (is > 0) fprintf(stderr, "camera view: closed, the screen is ours again\n");
    camera_is(0);
    return 0;
}

static void *pacer(void *arg) {
    (void)arg;
    first_in_line(PRIO_PACER);
    double before = 0;
    for (;;) {
        pthread_mutex_lock(&G.mu);
        const int on = G.on, quit = G.quit, due = G.p.due;
        pthread_mutex_unlock(&G.mu);
        if (quit) return NULL;
        const int was = camera_answer(), away = camera_round();
        if (away || was != camera_answer()) { if (away) usleep(20000); continue; }     /* `on` and `due` are of before */
        if (on && due) pace_now();
        if (!on || screen_vsync() < 0) { usleep(20000); continue; }
        const double t = (double)now_us();
        if (t - before < 1000) usleep(1000);    /* no refresh is that short: should the wait ever not wait, the core stays free */
        before = t;
        pthread_mutex_lock(&G.mu);
        pace_vsync(&G.p, t);
        const double clock = pace_clock(&G.p);
        const int move = clock != G.p.clock;
        G.p.clock = clock;
        pthread_mutex_unlock(&G.mu);
        if (move) trim_set(clock);
    }
}

/* The skew belongs to the goggles, not to the camera: it is kept next to the status file */
static char g_clock[300];
static skew_t g_skew;                   /* the cleaner's */
static unsigned g_seconds;              /* measured */

static void clock_read(void) {
    double ppm;
    FILE *f = g_clock[0] ? fopen(g_clock, "r") : NULL;
    const int good = f && fscanf(f, "skew_ppm=%lf", &ppm) == 1 && fabs(ppm) * 1e-6 < PACE_SKEW_MAX;
    if (f) fclose(f);
    if (good) skew_init(&g_skew, ppm * 1e-6, SKEW_KNOWN); else skew_init(&g_skew, PACE_SKEW, SKEW_GUESS);
}

static void clock_frame(const radio_frame_t *r) {
    if (r->u.h.lost) skew_gap(&g_skew);
    if (!skew_frame(&g_skew, r->u.h.n * 1e6 / RADIO_RATE, (double)r->t_us)) return;
    pthread_mutex_lock(&G.mu);
    G.p.skew = skew_now(&g_skew);
    g_seconds++;
    pthread_mutex_unlock(&G.mu);
}

/* Once a second */
static void clock_keep(void) {
    static unsigned next = 15;          /* s: good to 0.3 ppm by then */
    static int off;
    char t[200];
    pthread_mutex_lock(&G.mu);
    const pace_t p = G.p;
    const unsigned s = g_seconds;
    pthread_mutex_unlock(&G.mu);
    if (p.off && !off) {
        snprintf(t, sizeof t, "panel: %.1f ms ahead, given up: whole fields from now on\n", p.ahead / 1e3);
        off = later(LATER_LOG, "", t);
    }
    if (s < next || !g_clock[0]) return;
    snprintf(t, sizeof t, "skew_ppm=%.2f\n", p.skew * 1e6);
    if (!later(LATER_CLOCK, g_clock, t)) return;
    next = s + 60;
    /* the radio's delay, ring to USB, the minute's mean and the stream's least: the one part of the way to the panel the
     * goggles cannot time */
    static radio_stats_t r0;
    radio_stats_t r;
    radio_stats(&r);
    const uint32_t n = r.lat_n - r0.lat_n;
    const double lat = n ? (r.lat_us - r0.lat_us) / n / 1e3 : 0;
    r0 = r;
    snprintf(t, sizeof t, "panel: skew %.2f ppm, field %.3f us, rows %.2f ms ahead, clock %+.1f ppm, radio %.2f ms (least %.2f)\n",
             p.skew * 1e6, p.field, p.ahead / 1e3, p.clock, lat, r.lat_least / 1e3);
    later(LATER_LOG, "", t);
}

/* The pacer learns from clear pictures only: what it finds in noise is no camera's timing. What is shown does not
 * depend on it: once the panel runs at the camera's rate, rows go into the picture on it, noise or not, so that the way
 * a field reaches the panel never changes with what is in it. Whole fields only before that and after it gave up. */
static int g_learn;

static const char *shape_name(int shape) {
    return shape == PIC_SHAPE_169 ? "16:9" : shape == PIC_SHAPE_2X ? "Native 2x" : shape == PIC_SHAPE_SMALL ? "Small" : "4:3";
}

static void show_black(void) {
    screen_buf_t *b = screen_get();
    if (!b) return;
    memset(b->y, 16, (size_t)b->stride * g_height);
    memset(b->uv, 128, (size_t)b->stride * g_height / 2);
    screen_push(b);
}

static void *scaler(void *arg) {
    (void)arg;
    static scaler_t s;
    static calm_t calm;
    static grain_t grain;
    first_in_line(PRIO_WORK);
    for (;;) {
        pthread_mutex_lock(&P.mu);
        while (P.taken == P.begun && !P.quit) pthread_cond_wait(&P.cv, &P.mu);
        const int quit = P.quit;
        const unsigned i = P.taken % FIELDS;
        pthread_mutex_unlock(&P.mu);
        if (quit) return NULL;

        field_t *f = &P.f[i];
        picture_begin(&s, f);
        const tone_t tone = tone_make(tone_unpack(hud_tone()));    /* one for the whole field */
        screen_buf_t *b = NULL;
        int lines = 0, rows = 0, state;
        unsigned late = 0;
        double most = 0;
        uint64_t busy = 0;
        pthread_mutex_lock(&G.mu);
        const int follow = G.on && !G.p.off;
        const int learn = follow && __atomic_load_n(&g_learn, __ATOMIC_RELAXED);
        const int chases = follow && G.p.set && (f->h == 288) == (pace_period(&G.p) > 18000);
        pace_begin(&G.p);
        if (!learn) G.p.n = 0;
        pthread_mutex_unlock(&G.mu);
        if (chases) b = screen_front();
        const int chase = b != NULL;    /* (none: the screen was given up just now) */
        const int panel = pb_begin(g_width, g_height);      /* one of the home screen lies over it (panel_blur.h) */
        do {
            pthread_mutex_lock(&P.mu);
            while (P.lines[i] == lines && P.state[i] == GROWING && !P.quit) pthread_cond_wait(&P.cv, &P.mu);
            const int have = P.lines[i];
            const double sent = P.sent[i];
            state = P.quit ? DROP : P.state[i];
            pthread_mutex_unlock(&P.mu);
            if (state == DROP) break;
            if (!b && !(b = screen_get())) { g_out.no_buffer++; state = DROP; }
            const uint64_t t0 = now_us();
            if (b) {
                /* a few lines at a time: their scaled copies are still in the cache when used */
                for (int l = lines; l < have || (state == SHOW && rows < g_height);) {
                    const int e = l + 8 < have ? l + 8 : have;
                    field_calm(&calm, f, l, e);
                    field_grain(&grain, f, l, e);
                    field_sharp(f, l, e);
                    field_tone(&s, &tone, f, l, e);
                    picture_across(&s, f, l, e);
                    l = e;
                    const int r = state == SHOW && l >= have ? g_height : picture_ready(&s, f, rows, l);
                    if (r > rows) {
                        picture_down(&s, f, b->y, b->uv, b->stride, rows, r);
                        if (panel) { pb_fresh(rows, r); pb_rows(b->y, b->uv, b->stride, rows, r); }
                        if (chase) screen_rows(b, rows, r);
                        if (follow) {
                            const double t = (double)now_us();
                            pthread_mutex_lock(&G.mu);
                            if (G.p.vsync > 0) {
                                const double w = pace_rows(&G.p, rows, t), all = t + w - (sent - (have - rows * f->h / g_height) * (f->h == 288 ? 64.0 : 63.5556));
                                if (chase) {
                                    if (w > pace_period(&G.p) - 2000) G.tears++;
                                    const double over = -(pace_off(&G.p, w) + G.p.aim);
                                    if (over > 0) { late++; if (over > most) most = over; }
                                    G.n++; G.sum += all; if (all > G.max) G.max = all;
                                }
                            }
                            pthread_mutex_unlock(&G.mu);
                        }
                        rows = r;
                    }
                }
            }
            lines = have;
            busy += now_us() - t0;
        } while (state == GROWING);

        if (learn && state == SHOW) {
            const int clear = P.clear[i] != 0;
            pthread_mutex_lock(&G.mu);
            if (chase) {
                G.late[clear].fields++; G.late[clear].late += late > 0; G.late[clear].groups += late;
                if (most > G.late[clear].most) G.late[clear].most = most;
            }
            if (clear) pace_end(&G.p);
            pthread_mutex_unlock(&G.mu);
        }
        if (chase) {
            if (state == SHOW) { g_out.shown++; g_out.scale_us += busy; }
        } else if (b && state == SHOW) {
            const int ok = screen_push(b) == 0;
            const uint64_t lat = now_us() - f->t_us;
            if (ok) { g_out.shown++; g_out.lat_sum += lat; if (lat > g_out.lat_max) g_out.lat_max = lat; }
            g_out.scale_us += busy;
        } else if (b) screen_put_back(b);
        if (panel) {
            if (state == SHOW) pb_field(f->y[0], f->c[0][0], f->c[1][0], f->h, g_width, g_height);
            pb_end(state == SHOW, (uint32_t)busy, late ? (uint32_t)most + 1u : 0u);
        } else if (state == SHOW) pb_plain(late ? (uint32_t)most + 1u : 0u);
        pthread_mutex_lock(&P.mu);
        /* a field we gave up on (no buffer) may still be growing: it is ours until it ends */
        while (P.state[i] == GROWING && !P.quit) pthread_cond_wait(&P.cv, &P.mu);
        P.taken++;
        pthread_mutex_unlock(&P.mu);
    }
}

/* ---- decoding ---- */
static fm_cvbs_demod_t D;
static struct {
    field_t *f; unsigned slot; int lines;       /* the field being decoded; NULL: nobody wants it */
    parity_t parity;
    uint32_t hsync0;                            /* the decoder's line sync count when it began */
    unsigned jumps, steps;                      /* noise(), of this field */
    unsigned fields, synced;
    uint64_t busy; double sent;                 /* sent: see P.sent */
} V;

/* Where the camera's fields begin, in the radio's samples: the decoder knows a line's begin to a fraction of one */
static struct { uint64_t samples; double at[2]; int have, done, pal; rate_t r; } K;

static void camera_rate(void) {
    if (K.done || D.cur_line < 30 || !D.hsync_locked) return;
    K.done = 1;
    const int pal = D.out_h == 288;
    const double line = RADIO_RATE / (pal ? 15625.0 : 15734.2657);
    if (pal != K.pal) {                 /* the camera was switched: nothing of the other standard fits */
        K.pal = pal; K.have = 0; K.r.n = 0;
        pthread_mutex_lock(&G.mu);
        pace_new(&G.p);
        G.p.set = 0;
        pthread_mutex_unlock(&G.mu);
    }
    const double at = (double)(K.samples - (uint64_t)D.ph_pend_n) - (D.vb_len - (double)D.line_start) - D.cur_line * line;
    if (K.have == 2) {
        const double d = at - K.at[0];
        if (fabs(d / ((pal ? 625 : 525) * line) - 1) < 0.005) rate_pair(&K.r, d);
    } else K.have++;
    K.at[0] = K.at[1]; K.at[1] = at;
    double field, warm;
    if (K.r.n % 8) return;
    if (!rate_now(&K.r, &field, &warm)) {
        if (!G.p.lock || !rate_soon(&K.r, &field)) return;
        warm = 0;
    }
    pthread_mutex_lock(&G.mu);
    G.p.field = field * 1e6 / RADIO_RATE;
    G.p.warm = warm;
    pthread_mutex_unlock(&G.mu);
}

static void field_begin(void) {
    K.done = 0;
    /* a new field phase (the decoder's flywheel locked onto one): the votes of the old one say nothing */
    static int v_locked;
    if (D.phase_changed || (D.v_locked && !v_locked)) memset(&V.parity, 0, sizeof V.parity);
    D.phase_changed = 0;
    v_locked = D.v_locked;
    const int lower = parity_next(&V.parity, D.vs_frac);
    V.hsync0 = D.hsync_count; V.lines = 0; V.f = NULL;
    pthread_mutex_lock(&P.mu);
    if (P.begun - P.taken < FIELDS) {
        V.slot = P.begun % FIELDS;
        V.f = &P.f[V.slot];
        V.f->h = D.out_h == 288 ? 288 : 240;
        V.f->lower = lower;
        P.lines[V.slot] = 0; P.state[V.slot] = GROWING;
        P.begun++;
        pthread_cond_broadcast(&P.cv);
    } else g_out.late++;
    pthread_mutex_unlock(&P.mu);
}

static void field_grow(int lines) {
    if (!V.f || lines <= V.lines) return;
    if (lines > V.f->h) lines = V.f->h;
    const size_t n = (size_t)(lines - V.lines);
    memcpy(V.f->y[V.lines], D.out_y[V.lines], n * FIELD_W);
    for (int p = 0; p < 2; p++) memcpy(V.f->c[p][V.lines], D.out_c[p][V.lines], n * FIELD_W / 2);
    memcpy(V.f->noise + V.lines, D.line_noise + V.lines, (size_t)(lines - V.lines));
    for (int l = V.lines; l < lines; l++) if (D.line_lost[l] && V.f->noise[l] < LOST_NOISE) V.f->noise[l] = LOST_NOISE;
    memcpy(V.f->tip + V.lines, D.tip_noise + V.lines, (size_t)(lines - V.lines));
    memcpy(V.f->colour + V.lines, D.line_colour + V.lines, n);
    memcpy(V.f->core + V.lines, D.line_core + V.lines, n);
    memcpy(V.f->click[V.lines], D.click[V.lines], n * (FIELD_W / 8));
    V.lines = lines;
    pthread_mutex_lock(&P.mu);
    P.lines[V.slot] = lines; P.sent[V.slot] = V.sent;
    pthread_cond_broadcast(&P.cv);
    pthread_mutex_unlock(&P.mu);
}

/* Fields with and without a clear picture in a row, for the offset's measurement: what it finds in noise is
 * nonsense, and written to the radio it would keep the picture from coming back. */
#define SURE_AFTER   8                  /* fields */
#define FORGET_AFTER 45
#define GONE_AFTER   180                /* 3 s: the picture that comes next is a new one (pace_new) */
static int g_good, g_bad;
static uint64_t g_kept;                 /* the decoder's lines at the last field's end, those on time at bit 32; atomic, for the HUD */
static unsigned g_fields, g_synced;     /* since the start */

static void noise(const uint8_t *ph, int n) {
    V.jumps += noise_steps(ph, n); V.steps += (unsigned)n;
}
static uint64_t g_jumps, g_steps;       /* since the start, as g_fields */
#if TG_SCAN_BESIDE
static uint64_t g_snow;                 /* both in one word, 32 bits of each, the jumps' at bit 32; atomic, for the scan beside the picture */
#endif
static unsigned g_lines;

/* Every field is shown, however bad: a pilot gets out from behind an obstacle with what is left in the snow. */
static void field_end(uint64_t t_us) {
    V.fields++;
    const unsigned lines = D.hsync_count - V.hsync0;
    const int clear = lines > 200 && V.jumps * 100ull < V.steps * (uint64_t)NOISE_CLEAR;
    g_jumps += V.jumps; g_steps += V.steps; g_lines += lines;
#if TG_SCAN_BESIDE
    __atomic_store_n(&g_snow, g_jumps << 32 | (g_steps & 0xffffffffu), __ATOMIC_RELAXED);
#endif
    V.jumps = V.steps = 0;
    V.synced += (unsigned)clear;
    if (!clear || !K.done) K.have = 0;
    if (g_bad == GONE_AFTER) {
        K.r.n = 0;
        pthread_mutex_lock(&G.mu);
        pace_new(&G.p);
        pthread_mutex_unlock(&G.mu);
    }
    __atomic_store_n(&g_bad, clear ? 0 : g_bad + 1, __ATOMIC_RELAXED);
    __atomic_store_n(&g_good, clear ? g_good + 1 : 0, __ATOMIC_RELAXED);
    __atomic_store_n(&g_fields, g_fields + 1, __ATOMIC_RELAXED);
    __atomic_store_n(&g_synced, g_synced + (unsigned)clear, __ATOMIC_RELAXED);
    __atomic_store_n(&g_kept, (uint64_t)D.hsync_on_time << 32 | D.line_ctr, __ATOMIC_RELAXED);
    __atomic_store_n(&g_learn, g_good >= 10 || (g_learn && g_bad < 30), __ATOMIC_RELAXED);
    if (V.f) {
        field_grow(V.f->h);
        V.f->t_us = t_us;
    }
    pthread_mutex_lock(&P.mu);
    if (V.f) { P.state[V.slot] = SHOW; P.clear[V.slot] = clear; }
    pthread_cond_broadcast(&P.cv);
    pthread_mutex_unlock(&P.mu);
    V.f = NULL;
}

/* ---- radio → decoder: a frame at a time ---- */
static FILE *g_file;                    /* a recording instead of the radio */
static unsigned g_pairs[2];             /* two-antenna frames with one antenna, with two */
static double g_antp[4];                /* all four combined: each antenna's power, summed over frames */
static float g_antnow[4];               /* the same, smoothed (70 ms), for the HUD; atomic */
#define BLOCKS 256u
#define PIECE 2048u                     /* samples: the scaler gets new lines this often, 2 at a time */
typedef struct {
    uint64_t t_us; double ideal; uint32_t lost, epoch, pos, run; int n, ant, gain, led;
    int hidden;                         /* follow_noise of the block before; written before `ready`, as all above */
    unsigned ready;                     /* samples of ph the decoder may take: written under C.mu */
    uint8_t ph[OFFSET_BLOCK];
} block_t;
static struct {
    pthread_mutex_t mu; pthread_cond_t cv;
    block_t b[BLOCKS];
    unsigned wr, rd;
    int end;                    /* 1: no more input, 2: it broke */
    uint64_t busy; double sum; unsigned count;          /* of the offset's part */
    unsigned ant[4], changes;                           /* blocks from each antenna; changes between them */
} C = { .mu = PTHREAD_MUTEX_INITIALIZER, .cv = PTHREAD_COND_INITIALIZER };

static int g_peak[4], g_ant;            /* by antenna; the one in use */
/* The last frame's for the HUD, in one atomic word: peak, gain + 128 at bit 16, the antennas in it at bit 24, the
 * headband's in place of A2 and A3 at bit 28. No lock: the
 * HUD's thread is last in line for a core, and while it held one the radio's frames would wait for it. */
static uint32_t g_heard;
static int g_peak_gain[4];              /* the gain each peak was taken at (the cleaner's g_gain then) */

/* No picture for a while: what was learnt of the offset may be noise */
static void offset_doubt(void) {
    if (!g_file && __atomic_load_n(&g_bad, __ATOMIC_RELAXED) >= FORGET_AFTER) for (int a = 0; a < 4; a++) offset_forget(a);
}

/* From the first block at a new gain on (radio_frame_t.gain_epoch) the offsets are learnt again. Only the cleaner uses it. */
static uint32_t g_epoch;

/* A block goes to the decoder a piece at a time, while the rest of it is cleaned: the lines at a frame's beginning have
 * waited longest for it on the air, and the rows that are latest at the panel are theirs (measured 2026-12-18: in four
 * fields of five). So nothing that can be done later stands before a piece: the offset is measured when the block is
 * with the decoder (it took as long as the rest of the cleaning, in one block of eight). */
static uint8_t g_raw[OFFSET_BLOCK];     /* the block being cleaned, before offset_map */
static struct { antenna_join_t join; int sure, change, measured; float d[2]; uint64_t busy; } g_blk;

static void block_begin(block_t *b, uint64_t t_us) {
    /* The radio's own small steps hardly move the offset (0.5 to 3.5 % over 40 dB, 2026-12-12), and learning it again at each
     * of them would leave it unsettled */
    static int at;
    if (b->epoch != g_epoch && (!b->led || abs(b->gain - at) >= 6)) { at = b->gain; offset_regain(); }
    g_epoch = b->epoch;
    b->t_us = t_us;
    __atomic_store_n(&b->ready, 0u, __ATOMIC_RELEASE);
    g_blk.sure = g_file || __atomic_load_n(&g_good, __ATOMIC_RELAXED) >= SURE_AFTER;
    g_blk.change = b->ant != g_blk.join.ant;
    g_blk.measured = 0;
    g_blk.busy = 0;
}

/* All of g_raw is there */
static void block_measure(const block_t *b) {
    const uint64_t t0 = now_us();
    offset_measure(g_raw, b->n, b->ant, g_blk.sure, g_blk.d);
    g_blk.measured = 1;
    g_blk.busy += now_us() - t0;
}

/* Samples [from, to) of g_raw are there: to the decoder */
static void block_part(block_t *b, int from, int to) {
    const uint64_t t0 = now_us();
    offset_map(g_raw + from, b->ph + from, to - from, b->ant);
    antenna_join(&g_blk.join, b->ph + from, to - from, b->ant, !b->lost);
    g_blk.busy += now_us() - t0;
    pthread_mutex_lock(&C.mu);
    __atomic_store_n(&b->ready, (unsigned)to, __ATOMIC_RELEASE);
    if (!from) C.wr++;
    pthread_cond_broadcast(&C.cv);
    pthread_mutex_unlock(&C.mu);
}

/* Where the next piece ends: the decoder's pieces, and none too short for antenna_join */
static int piece_end(int from, int n) { return n - from > (int)PIECE + 16 ? from + (int)PIECE : n; }

static void block_end(const block_t *b) {
    if (!g_blk.measured) block_measure(b);
    offset_doubt();
    const float a = sqrtf(g_blk.d[0] * g_blk.d[0] + g_blk.d[1] * g_blk.d[1]);
    pthread_mutex_lock(&C.mu);
    C.busy += g_blk.busy; C.sum += (double)(a * a); C.count++; C.ant[b->ant]++; C.changes += (unsigned)g_blk.change;
    while (C.wr - C.rd >= BLOCKS && !C.end) pthread_cond_wait(&C.cv, &C.mu);
    pthread_mutex_unlock(&C.mu);
}

/* The decoder: until the cleaner has handed on `upto` samples of the block. How long that took */
static uint64_t block_wait(block_t *b, unsigned upto) {
    if (__atomic_load_n(&b->ready, __ATOMIC_ACQUIRE) >= upto) return 0;
    const uint64_t t0 = now_us();
    pthread_mutex_lock(&C.mu);
    while (b->ready < upto) pthread_cond_wait(&C.cv, &C.mu);
    pthread_mutex_unlock(&C.mu);
    return now_us() - t0;
}

/* The four antennas' bias in quarters: -0.47 per part from the dump's >> 4, -0.72 at 20 MHz with the hook's averaging
 * of two records (both round down; measured on recordings 2026-12-10) */
static int g_mrc4_dc;
static int g_lowpass;                   /* settings' channel_filter, atomic: read by the cleaner */
static int g_follow;                    /* and weak_recovery */

static int g_gain, g_auto = 1;
static uint32_t g_flags;                /* the stream's, IQP_F_* */

/* the frames' peak (full scale 2047) less the gain it was taken at: not an RSSI */
static int signal_db(int peak, int gain) {
    return (int)lrint(20 * log10((peak < 1 ? 1 : peak) / 2047.0)) - gain - 30;
}

/* A frame's four antenna powers, for radio.log and the HUD; `frames` in about 70 ms */
static void four_heard(const float p[4], int frames) {
    pthread_mutex_lock(&C.mu);
    for (int a = 0; a < 4; a++) g_antp[a] += p[a];
    pthread_mutex_unlock(&C.mu);
    for (int a = 0; a < 4; a++) { float f = g_antnow[a] + (p[a] - g_antnow[a]) / (float)frames; __atomic_store(&g_antnow[a], &f, __ATOMIC_RELAXED); }
    __atomic_fetch_add(&g_pairs[1], 1u, __ATOMIC_RELAXED);
}

/* The radio's looks at the headband's antennas, for radio.log: how many, how many of them found the headband's in use, the
 * changes, and what they brought: the sum of the four receivers against the same with the fold-out antennas, in dB */
#define WEAK_DB (-75)
typedef struct { unsigned looks[HB_SIDES], on[HB_SIDES], changes, weak; double db, weak_db; } looks_t;
static looks_t g_looks;                 /* under C.mu */
/* The sum with the antenna in use over the sum with the other one, from hb_gain's 1 / 128 */
static double headband_db(int gain) { return gain > 0 ? 10 * log10(1 - gain / 128.0) : -10 * log10(1 + gain / 128.0); }
static void headband_heard(uint32_t run, const hb_report_t *r, int signal) {
    static uint8_t was[HB_SIDES]; static uint32_t was_run;
    if (run != was_run) { was_run = run; memset(was, 0, sizeof was); }
    const int s = r->side, changed = (r->on[0] != was[0]) + (r->on[1] != was[1]);
    const double db = r->looked && r->used ? headband_db(r->gain) : 0;
    was[0] = r->on[0]; was[1] = r->on[1];
    if (!r->looked && !changed) return;
    pthread_mutex_lock(&C.mu);
    g_looks.changes += (unsigned)changed;
    if (r->looked) {
        g_looks.looks[s]++; g_looks.on[s] += r->used; g_looks.db += db;
        if (signal < WEAK_DB) { g_looks.weak++; g_looks.weak_db += db; }
    }
    pthread_mutex_unlock(&C.mu);
}

/* Four antennas: from the combined I/Q in g_iq to phase bytes, by the settings. Only the cleaner uses them. */
static iqlp_t g_iq;
static follow_t g_carrier;
static int g_iq_lowpass, g_iq_follow;
static uint32_t g_iq_run;
static void iq_begin(block_t *b) {
    const int lowpass = __atomic_load_n(&g_lowpass, __ATOMIC_RELAXED);
    /* its measure of the noise needs a stream with noise from end to end: not the radio's 10 MHz filter */
    const int follow = __atomic_load_n(&g_follow, __ATOMIC_RELAXED) && (g_flags & IQP_F_BW(15)) == IQP_F_BW(5);
    const int anew = b->run != g_iq_run;        /* a stream begun again says nothing of samples lost */
    if (lowpass != g_iq_lowpass || follow != g_iq_follow || anew || b->lost) iqlp_reset(&g_iq);     /* no history across a gap */
    if (follow != g_iq_follow || anew) follow_reset(&g_carrier); else if (b->lost) follow_gap(&g_carrier);
    g_iq_lowpass = lowpass; g_iq_follow = follow; g_iq_run = b->run;
    b->hidden = follow ? follow_noise(&g_carrier) : 0;
}
static void iq_part(int from, int to, const uint8_t *lut) {
    if (g_iq_follow) follow_part(&g_carrier, &g_iq, from, to, g_iq_lowpass, lut, g_raw);
    else if (g_iq_lowpass) iqlp_phase_part(&g_iq, from, to, lut, g_raw);
    else iqlp_bare_part(&g_iq, from, to, lut, g_raw);
}
static void iq_end(int n) {
    if (g_iq_follow) follow_kept(&g_carrier, &g_iq, n);
    else if (g_iq_lowpass) iqlp_kept(&g_iq, n);
}

/* A frame is a block: waiting for more would only add delay */
static void clean(const radio_frame_t *r) {
    static uint8_t iq44[256];
    static uint32_t lost;
    lost += r->u.h.lost;
    if (!r->u.h.n) return;
    const uint8_t *src = r->body;
    block_t *b = &C.b[C.wr % BLOCKS];
    b->n = r->u.h.n; b->ant = (int)IQP_FMT_ANT(r->u.h.fmt); b->lost = lost; b->epoch = r->gain_epoch; b->ideal = skew_ideal(&g_skew);
    b->gain = r->gain; b->led = r->led; b->pos = r->pos; b->run = r->run;
    b->hidden = 0;
    lost = 0;
    block_begin(b, r->t_us);
    int done = 0;                       /* samples already handed on */
    if ((r->u.h.fmt & IQP_FMT_MASK) == IQP_FMT_IQ44) {
        if (!iq44[0]) iqp_build_iq44_lut(iq44);
        for (int i = 0; i < b->n; i++) g_raw[i] = iq44[src[i]];
    } else if ((r->u.h.fmt & IQP_FMT_MASK) == IQP_FMT_IQ8X4) {
        static mrc4_t m; static uint8_t lut[IQP_LUT_SIZE]; static int built;
        if (!built) { iqp_build_phase_lut(lut); built = 1; }
        m.dc = __atomic_load_n(&g_mrc4_dc, __ATOMIC_RELAXED);
        iq_begin(b);
        if ((g_iq_lowpass || g_iq_follow) && b->n <= IQLP_MAX) {
            mrc4_iq(&m, (const int8_t *)src, b->n, iqlp_i(&g_iq), iqlp_q(&g_iq));
            iq_part(0, b->n, lut);
            iq_end(b->n);
        } else mrc4_phase(&m, (const int8_t *)src, b->n, lut, g_raw);
        four_heard(m.p, 256);
    } else if ((r->u.h.fmt & IQP_FMT_MASK) == IQP_FMT_PH8X2) {
        static pair_t pair; static uint8_t lut[IQP_LUT_SIZE]; static int built;
        if (!built) { iqp_build_phase_lut(lut); built = 1; }
        pair_phase(&pair, src, b->n, b->ant, lut, g_raw);
        __atomic_fetch_add(&g_pairs[(src[2] & IQP_PH8X2_PAIR) ? 1 : 0], 1u, __ATOMIC_RELAXED);
    } else if ((r->u.h.fmt & IQP_FMT_MASK) == IQP_FMT_IQ8_MRC4) {
        static uint8_t lut[IQP_LUT_SIZE]; static int built;
        if (!built) { iqp_build_phase_lut(lut); built = 1; }
        iq_begin(b);
        uint32_t p[4];
        memcpy(p, src, sizeof p);
        if (b->n > IQLP_MAX) b->n = IQLP_MAX;       /* no frame is longer */
        iqlp_load8(&g_iq, (const int8_t *)src + IQP_IQ8_MRC4_PRELUDE, b->n, (int)(IQP_IQ8_MRC4_UP(p[0]) & 3u));
        /* While the offset is being learnt each block is corrected by what it says itself, as ever; without a picture
         * nothing is learnt, and no block waits for it */
        const int learn = g_blk.sure && !offset_known(b->ant);
        for (int to; done < b->n; done = to) {
            to = learn ? b->n : piece_end(done, b->n);
            iq_part(done, to, lut);
            if (learn) block_measure(b);
            block_part(b, done, to);
        }
        iq_end(b->n);
        float now[4];
        for (int a = 0; a < 4; a++) now[a] = (float)IQP_IQ8_MRC4_POWER(p[a]);
        four_heard(now, b->n > (int)IQP_SMALL_N ? 128 : 520);
        const hb_report_t hb = hb_report(p[1], p[2]);
        headband_heard(r->run, &hb, signal_db(r->u.h.peak, r->gain));
    } else memcpy(g_raw, src, (size_t)b->n);
    if (done < b->n) { block_measure(b); block_part(b, 0, b->n); }
    block_end(b);
}

/* A field has ended: the radio hears where line 0 of the new one was, for its looks at the headband's antennas.
 * `end`: the stream position after the last sample the decoder has */
#define LOST_AFTER 60                   /* fields without a picture: nothing to spoil */
static void fields_tell(const block_t *b, uint32_t end) {
    if (g_file) return;
    static int unknown;                 /* fields in a row */
    int32_t ago = 0;
    float period;
    uint32_t len16 = HB_NONE;
    if (fm_cvbs_field(&D, &ago, &period)) { len16 = (uint32_t)lrintf(period / 16.0f); unknown = 0; }
    else if (!D.flywheel) len16 = HB_HOME;
    else if (g_bad >= LOST_AFTER) { len16 = HB_FREE; unknown = 0; }
    else if (++unknown >= LOST_AFTER) len16 = HB_HOME;     /* a picture, but the flywheel does not lock onto it */
    radio_fields(b->run, end - (uint32_t)ago, len16);
}

static void decode(block_t *b) {
    uint64_t t0 = now_us();
    const uint8_t *ph = b->ph;
    K.samples += b->lost;
    const int gone = b->lost ? fm_cvbs_skip(&D, b->lost) : 0;
    if (gone > 1) V.parity.n += (unsigned)(gone - 1);  /* parity_next tells the fields apart by counting them */
    if (gone > 0) { field_end(b->t_us); field_begin(); }
    /* Pieces shorter than the vertical blanking (20 lines): when one ends a field, the decoder has
     * not started to draw the next one over it. */
    for (unsigned n = (unsigned)b->n, k; n; n -= k, ph += k) {
        k = n < PIECE ? n : PIECE;
        t0 += block_wait(b, (unsigned)b->n - n + k);
        D.hidden_noise = (float)b->hidden * (float)(2 * M_PI / 65536);
        noise(ph, (int)k);
        const int ends = fm_cvbs_process_phase8(&D, ph, k) > 0;
        V.sent = b->ideal - (n - k + (unsigned)D.ph_pend_n + D.vb_len - (double)D.line_start) * 1e6 / RADIO_RATE;
        if (ends) { field_end(b->t_us); field_begin(); fields_tell(b, b->pos + (unsigned)b->n - (n - k)); }
        else field_grow(D.cur_line - (D.out_h == 288 ? 23 : 20));
        K.samples += k;
        camera_rate();
    }
    V.busy += now_us() - t0;
}

/* ---- */
static void level_report(void);
static void report(double s) {
    level_report();
    pthread_mutex_lock(&G.mu);
    if (G.n) printf("line to panel %.1f ms (max %.1f), ahead %.1f ms, missed %.1f%%, panel %dx%d, field %.3f us, skew %.1f ppm, set %u times | ", G.sum / G.n / 1e3, G.max / 1e3, G.p.ahead / 1e3,
                    100.0 * G.tears / G.n, G.p.h, G.p.v, G.p.field, G.p.skew * 1e6, G.sets);
    G.n = G.tears = 0; G.sum = G.max = 0;
    pthread_mutex_unlock(&G.mu);
    static unsigned f0, y0, sh0, n0, l0; static uint64_t b0, sc0, lost0;
    extern uint64_t g_lost;
    radio_stats_t r; screen_stats_t d;
    radio_stats(&r); screen_stats(&d);
    const unsigned f = V.fields - f0, sh = g_out.shown - sh0;
    printf("%.1f fields/s (%u%% synced) %s%s, shown %.1f/s, after the last line %.1f ms (max %.1f), decode %.1f ms, scale %.1f ms"
           " | lost %.2f%%, ring overruns %u (%u of %u waited), restarts %u | no buffer %u, late %u, display skipped %u, errors %u\n",
           f / s, f ? (V.synced - y0) * 100 / f : 0, D.detected_std == CVBS_STD_PAL ? "PAL" : "NTSC",
           D.color_locked ? " colour" : "", sh / s, sh ? g_out.lat_sum / 1e3 / sh : 0, g_out.lat_max / 1e3,
           f ? (V.busy - b0) / 1e3 / f : 0, sh ? (g_out.scale_us - sc0) / 1e3 / sh : 0,
           (g_lost - lost0) * 100.0 / (RADIO_RATE * s), r.overruns, radio_waited(), FRAME_RING, r.restarts, g_out.no_buffer - n0, g_out.late - l0, d.dropped, d.errors);
    fflush(stdout);
    f0 = V.fields; y0 = V.synced; sh0 = g_out.shown; n0 = g_out.no_buffer; l0 = g_out.late;
    b0 = V.busy; sc0 = g_out.scale_us; lost0 = g_lost;
    g_out.lat_sum = g_out.lat_max = 0;
}
uint64_t g_lost;
static struct { uint32_t min, max, n; uint64_t sum; } g_level;     /* the frames' peak, full scale 2047 */

#define GAIN_FAST_START 20              /* dB: a window with the external amplifiers on, which the radio can follow the level in */
#define LED_AGAIN (GAIN_RATE / 20)      /* 50 ms: once it has followed it, its stopping means that a chip did not answer */
#define LED_AFTER (GAIN_RATE / 2)       /* samples, 0.5 s: what the radio may take to find a window it can follow the level in */
static void flight_log(const char *f, ...) __attribute__((format(printf, 1, 2)));
static void gain_follow(const radio_frame_t *r) {
    const struct iqp_frame_hdr *h = &r->u.h;
    static int waited;
    if (r->led) {
        g_gain = r->gain;
        waited = LED_AFTER - LED_AGAIN;
        return;
    }
    if ((g_flags & IQP_F_FAST_GAIN) && waited <= LED_AFTER) {
        if ((waited += h->n) <= LED_AFTER) return;
        /* From here on gain.h. The radio's range is wider, and its registers are not what the window set */
        const uint8_t fm = h->fmt & IQP_FMT_MASK;
        const int max = (fm == IQP_FMT_IQ8X4 || fm == IQP_FMT_IQ8_MRC4) ? GAIN_MAX8 : GAIN_MAX;
        g_gain = g_gain < GAIN_MIN ? GAIN_MIN : g_gain > max ? max : g_gain;
        radio_gain_again(g_gain);
        flight_log("the radio does not follow the level, the goggles do");
        return;
    }
    static gain_t k; static int begun;
    const uint8_t fm = h->fmt & IQP_FMT_MASK;
    const int step = (fm == IQP_FMT_IQ8X4 || fm == IQP_FMT_IQ8_MRC4) ? 16 : 1;
    if (begun != step) { begun = step; gain_init_step(&k, step); }
    const int g = gain_frame(&k, h->n, h->peak, g_gain);
    if (g != g_gain) radio_gain(g_gain = g);
}

static void level_report(void) {
    pthread_mutex_lock(&C.mu);
    if (g_level.n) printf("level %u..%u, mean %u, gain %d | ", g_level.min, g_level.max, (unsigned)(g_level.sum / g_level.n), g_gain);
    memset(&g_level, 0, sizeof g_level);
    if (C.count) printf("offset %.1f%% (%.2f ms per ms) | ", 100 * sqrt(C.sum / C.count), C.busy / 1e3 / C.count);
    if (C.count) printf("antennas %u/%u/%u/%u%%, %u changes | ", C.ant[0] * 100 / C.count, C.ant[1] * 100 / C.count, C.ant[2] * 100 / C.count, C.ant[3] * 100 / C.count, C.changes);
    C.busy = 0; C.sum = 0; C.count = 0; C.changes = 0; memset(C.ant, 0, sizeof C.ant);
    pthread_mutex_unlock(&C.mu);
}

/* A recorded stream (header + samples per frame) at its own pace, over and over */
static int replay(FILE *fp, radio_frame_t *r) {
    if (fread(&r->u.h, sizeof r->u.h, 1, fp) != 1) {
        rewind(fp);
        if (fread(&r->u.h, sizeof r->u.h, 1, fp) != 1) return -1;
    }
    r->body = r->u.bytes + sizeof r->u.h;
    if (r->u.h.magic != IQP_MAGIC || r->u.h.n + sizeof r->u.h > sizeof r->u.bytes ||
        fread(r->u.bytes + sizeof r->u.h, 1, r->u.h.n, fp) != r->u.h.n) return -1;
    static uint64_t start, samples;
    if (!start) start = now_us();
    samples += r->u.h.n + r->u.h.lost;
    const uint64_t due = start + samples * 1000000u / RADIO_RATE;
    for (uint64_t t; (t = now_us()) < due;) usleep((useconds_t)(due - t));
    r->t_us = now_us();
    return 0;
}

static uint32_t heard(const radio_frame_t *r) {
    const struct iqp_frame_hdr *h = &r->u.h;
    const uint8_t *pl = r->body;
    const uint32_t fmt = h->fmt & IQP_FMT_MASK;
    uint32_t ants = 1u << IQP_FMT_ANT(h->fmt);
    if (fmt == IQP_FMT_IQ8_MRC4) {
        uint32_t p[3];
        memcpy(p, pl, sizeof p);
        const hb_report_t hb = hb_report(p[1], p[2]);
        ants |= (uint32_t)(hb.on[0] | hb.on[1] << 1) << 4;
    }
    if (fmt == IQP_FMT_IQ8X4 || fmt == IQP_FMT_IQ8_MRC4) ants |= 15u;
    else if (fmt == IQP_FMT_PH8X2 && (pl[2] & IQP_PH8X2_PAIR)) ants |= 1u << (pl[0] & 3u);
    return h->peak | (uint32_t)(hud_peak_gain(g_file != NULL, r->gain, g_gain) + 128) << 16 | ants << 24;
}

static uint32_t g_owed;                 /* samples frame_direct had no room for; under C.mu */
/* A frame of the radio or of a recording, in the cleaner or in the radio's own thread */
static void frame_in(radio_frame_t *r) {
    pthread_mutex_lock(&C.mu);
    r->u.h.lost += g_owed; g_owed = 0;
    g_lost += r->u.h.lost;
    if (r->u.h.n) {
        const uint32_t pk = r->u.h.peak;
        g_ant = (int)IQP_FMT_ANT(r->u.h.fmt);
        g_peak[g_ant] = (int)pk;
        g_peak_gain[g_ant] = hud_peak_gain(g_file != NULL, r->gain, g_gain);   /* one pair, under C.mu */
        if (!g_level.n || pk < g_level.min) g_level.min = pk;
        if (pk > g_level.max) g_level.max = pk;
        g_level.sum += pk; g_level.n++;
    }
    pthread_mutex_unlock(&C.mu);
    if (r->u.h.n) __atomic_store_n(&g_heard, heard(r), __ATOMIC_RELAXED);
    clock_frame(r);
    if (!g_file && g_auto) gain_follow(r);
    clean(r);
}

static void frame_direct(radio_frame_t *r) {
    if (__atomic_load_n(&C.end, __ATOMIC_RELAXED)) return;
    pthread_mutex_lock(&C.mu);
    const int full = C.wr - C.rd >= BLOCKS - 1;
    if (r && full) g_owed += r->u.h.n + r->u.h.lost;
    pthread_mutex_unlock(&C.mu);
    if (r && full) return;                                              /* the radio's thread never waits for the decoder: its transfers would
                                                                         * run out, and the stream break */
    if (r) { frame_in(r); return; }
    pthread_mutex_lock(&C.mu);
    if (!C.end) C.end = 2;
    pthread_cond_broadcast(&C.cv);
    pthread_mutex_unlock(&C.mu);
}

/* How far ahead of the panel the rows are to be: the radio may have gone over to whole frames (radio_small) */
static int aim_set(void) {
    const int small = !g_file && radio_small();
    pthread_mutex_lock(&G.mu);
    pace_aim(&G.p, small);
    pthread_mutex_unlock(&G.mu);
    return small;
}

static void *cleaner(void *arg) {
    (void)arg;
    static radio_frame_t rec;
    first_in_line(PRIO_WORK);
    int end = 0;
    while (!end && !__atomic_load_n(&C.end, __ATOMIC_RELAXED)) {
        radio_frame_t *r = g_file ? (replay(g_file, &rec) == 0 ? &rec : NULL) : radio_next(500);
        if (!r) {
            radio_stats_t st; radio_stats(&st);
            if (g_file || st.failed) end = 2;
            continue;
        }
        frame_in(r);
        if (!g_file) radio_done();
    }
    pthread_mutex_lock(&C.mu);
    if (!C.end) C.end = end;
    pthread_cond_broadcast(&C.cv);
    pthread_mutex_unlock(&C.mu);
    return NULL;
}

/* Once a second, for the menu. The service looks at g_alive, which needs no storage (alive.h) */
static const char *g_status, *g_name = "";
static int g_alive = -1;
static int g_covered;                   /* the camera view did not go */
/* While the screen is not free yet: we are alive; for the worker in the UI too, and it is still "starting" */
static int still_wanted(void) {
    alive_sign(g_alive);
    if (g_status) utimensat(AT_FDCWD, g_status, NULL, 0);
    if (g_exit) return 0;
    const int lent = camera_wants();    /* DJI's camera view is open already: we have nothing to give */
    static long long since;
    camera_is(lent);
    if (!getenv(VIEW_SEEN_ENV) && camera_covers(&since, lent, (long long)(now_us() / 1000))) {
        fprintf(stderr, "camera view: open for %d s, the picture gives up\n", CAMERA_WAIT_MS / 1000);
        g_covered = 1;
        return 0;
    }
    return lent ? SCREEN_LENT : 1;
}

static int g_video = 1;                 /* status()'s verdict; atomic */

static void tone_read(void);

/* For the HUD's thread, every 200 ms: the lines on time of the last second. Not the fields status() calls clear: a
 * transmitter that deviates far measures as noise with a clean picture */
/* The antennas that listen to other channels while the picture runs, bits as hud_in_t's ants. Written by the scan */
static uint32_t g_ants_scan;
static void hud_sample(hud_in_t *in) {
    static hud_lines_t lines;
    static int listens;                 /* the adjuster is heard from now on (hud.c): what it saved while we started is in the file */
    if (!listens) { listens = 1; tone_read(); }
    const uint32_t w = __atomic_load_n(&g_heard, __ATOMIC_RELAXED);
    in->ants = w >> 24 & 15u;
    in->headband = w >> 28 & 3u;
    in->scans = __atomic_load_n(&g_ants_scan, __ATOMIC_RELAXED);
    for (int a = 0; a < 4; a++) __atomic_load(&g_antnow[a], &in->power[a], __ATOMIC_RELAXED);
    in->video = w ? __atomic_load_n(&g_video, __ATOMIC_RELAXED) : 0;
    in->pal = D.out_h == 288;
    in->counts = __atomic_load_n(&g_kept, __ATOMIC_RELAXED);
    in->sync = hud_lines(&lines, in->counts);
    in->signal_db = w ? signal_db((int)(w & 0xffffu), (int)(w >> 16 & 255u) - 128) : 0;
    in->four = in->ants == 0x0fu;                   /* IQ8X4 carries all four */
    in->channel = g_name;
    in->away = camera_answer() > 0;
    in->bars_beside = g_width < TG_SCREEN_W;         /* black bars beside a 4:3 picture */
}

static void status(int mhz) {
    static unsigned fields, synced, lines, on_time, line_ctr;
    static video_t v = VIDEO_INIT;
    static uint64_t jumps, steps;
    char t[512];
    pthread_mutex_lock(&C.mu);
    const int peak = g_peak[g_ant], gain = g_peak_gain[g_ant];
    pthread_mutex_unlock(&C.mu);
    const unsigned n = g_fields - fields, ok = g_synced - synced;
    fields = g_fields; synced = g_synced;
    const uint64_t s = g_steps - steps;
    const unsigned pct = s ? (unsigned)((g_jumps - jumps) * 100 / s) : 0, l = n ? (g_lines - lines) / n : 0;
    const unsigned all = D.line_ctr - line_ctr, kept = all ? (D.hsync_on_time - on_time) * 100 / all : 0;
    jumps = g_jumps; steps = g_steps; lines = g_lines; line_ctr = D.line_ctr; on_time = D.hsync_on_time;
    const video_second_t sec = { .fields = n, .clear = ok, .noise = pct, .syncs = l, .on_time = kept };
    const int locking = g_fields < 60, video = video_next(&v, &sec, locking), link = video_link(&sec, locking);
    const int battery = hud_battery_known();
    __atomic_store_n(&g_video, video, __ATOMIC_RELAXED);
    snprintf(t, sizeof t, "state=viewing\nlink=%d\nvideo=%d\nnoise=%u\nsync=%u\nlines=%u\nsignal_db=%d\nchannel=%s\nfreq_mhz=%d\nstandard=%s\nhud_battery=%d\nat=%lld\n",
             link, video, pct, n ? 100 * ok / n : 0, kept, signal_db(peak, gain), g_name, mhz,
             D.out_h == 288 ? "PAL" : "NTSC", battery, (long long)(now_us() / 1000));
    /* Every time, also when nothing changed: the file is in RAM (now_dir.h), and `at` says that this program still runs */
    later(LATER_STATUS, g_status, t);
}

/* radio.log and radio-clock are kept over a power-off: in the analog dir, while the status is in RAM (now_dir.h). A status
 * elsewhere (by hand, a test) has them beside it */
static void beside_status(char *out, size_t n, const char *name) {
    const size_t ram = sizeof ANALOG_NOW_DIR - 1;
    if (g_status && !strncmp(g_status, ANALOG_NOW_DIR "/", ram + 1)) { snprintf(out, n, "%s/%s", TG_PATH_ANALOG_DIR, name); return; }
    const char *e = g_status ? strrchr(g_status, '/') : NULL;
    snprintf(out, n, "%.*s%s", (int)(e ? e + 1 - g_status : 0), g_status ? g_status : "", name);
}

/* What a flight looked like, for reading afterwards (service.log is emptied when it grows): every 10 s the picture and
 * the radio's numbers, and every break of the stream as it happens. Wall time, so that it lines up with the flight.
 * Written by later.h's thread; a line that comes while the one before is still being written is dropped. */
static void flight_log(const char *f, ...) {
    char path[300], line[sizeof g_later.f[0].text];
    if (!g_status) return;
    beside_status(path, sizeof path, "radio.log");
    const time_t t = time(NULL);
    struct tm tm;
    localtime_r(&t, &tm);
    int n = snprintf(line, sizeof line, "%04d-%02d-%02d %02d:%02d:%02d ", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec);
    va_list a;
    va_start(a, f);
    vsnprintf(line + n, sizeof line - n - 1, f, a);
    va_end(a);
    n = (int)strlen(line);
    line[n] = '\n';
    line[n + 1] = 0;
    later_to(LATER_FLIGHT, path, line, 1);
}

/* The settings file, read again every second on later.h's thread: the picture's threads do not wait for flash */
static analog_settings_t g_set_next;
static int g_set_read;                  /* atomic: g_set_next holds a reading not taken yet */
/* The drone's own over them. NULL: none for us (radio_drone.h). `text` keeps it */
static const char *drone_text(char text[RADIO_DRONE_MAX]) {
    char boot[64];
    if (!g_status) return NULL;             /* on the bench there is no request */
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    return radio_drone_load(RADIO_ROOT "/" RADIO_DRONE_FILE, boot, RADIO_ME, g_name, text) ? text : NULL;
}
static void settings_now(analog_settings_t *s) {
    static int wide = -1;                   /* first at the start, then on one thread only */
    char text[RADIO_DRONE_MAX];
    settings_read_drone(TG_PATH_CONFIG "/" SETTINGS_FILE, drone_text(text), &wide, s);
}
static void settings_fetch(void) {
    pb_look();
    if (__atomic_load_n(&g_set_read, __ATOMIC_ACQUIRE)) return;
    settings_now(&g_set_next);
    __atomic_store_n(&g_set_read, 1, __ATOMIC_RELEASE);
}

static void panel_say(const char *line) {
    char path[300], text[800], day[32];
    const time_t t = time(NULL);
    struct tm tm;
    localtime_r(&t, &tm);
    strftime(day, sizeof day, "%Y-%m-%d %H:%M:%S", &tm);
    beside_status(path, sizeof path, "radio.log");
    snprintf(text, sizeof text, "%s %s\n", day, line);
    later_to(LATER_PANEL, path, text, 1);
}

static void flight_report(int mhz, uint64_t t, uint64_t start) {
    static uint64_t last, lost0, jumps0, steps0;
    static unsigned single0, pair0;
    static unsigned fields0, synced0, late0;
    static radio_stats_t r0;
    radio_stats_t r;
    radio_stats(&r);
    if (r.restarts != r0.restarts || r.failed != r0.failed)
        flight_log("stream broke after %u ms without the radio's reports%s", r.silent_ms, r.failed ? ", given up" : ", starting it again");
    if (!last) last = t;
    if (t - last < 10000000u) { r0.restarts = r.restarts; r0.failed = r.failed; return; }
    const double s = (t - last) / 1e6;
    const unsigned f = V.fields - fields0;
    pthread_mutex_lock(&C.mu);
    const int pk = g_peak[g_ant], pk_gain = g_peak_gain[g_ant];
    pthread_mutex_unlock(&C.mu);
    const double rate = RADIO_RATE * s;
    const unsigned one = __atomic_load_n(&g_pairs[0], __ATOMIC_RELAXED) - single0, two = __atomic_load_n(&g_pairs[1], __ATOMIC_RELAXED) - pair0;
    double ap[4], at = 0;
    pthread_mutex_lock(&C.mu);
    for (int a = 0; a < 4; a++) { ap[a] = g_antp[a]; at += ap[a]; g_antp[a] = 0; }
    const looks_t lk = g_looks;
    memset(&g_looks, 0, sizeof g_looks);
    pthread_mutex_unlock(&C.mu);
    char share[160] = "";
    if (at > 0) snprintf(share, sizeof share, " | antennas %.0f/%.0f/%.0f/%.0f %%", ap[0] * 100 / at, ap[1] * 100 / at, ap[2] * 100 / at, ap[3] * 100 / at);
    const unsigned looks = lk.looks[0] + lk.looks[1];
    if (looks) {
        const size_t k = strlen(share);
        snprintf(share + k, sizeof share - k, " | headband %u/%u %%, %.0f looks/s, %u changes, %+.1f dB",
                 lk.on[0] * 100 / (lk.looks[0] ? lk.looks[0] : 1), lk.on[1] * 100 / (lk.looks[1] ? lk.looks[1] : 1), looks / s, lk.changes,
                 lk.db / looks * HB_SIDES);
        const size_t w = strlen(share);
        if (lk.weak) snprintf(share + w, sizeof share - w, " (%+.1f in %u%% under %d dB)", lk.weak_db / lk.weak * HB_SIDES, lk.weak * 100 / looks, WEAK_DB);
    }
    single0 += one; pair0 += two;
    char n3[128] = "";
#if TG_CP_LAYOUT == 2
    snprintf(n3, sizeof n3, " | cp %.1f at most, align %x, gain set again %u", (double)r.cp_most / IQP_SMALL_N, r.align, r.gain_again);
#endif
    char waited[96] = "";
    if (!radio_small())         /* else the frames do not pass through the ring */
        snprintf(waited, sizeof waited, " | waited for the decoder: %u of %u frames at most, %u dropped", radio_waited(), FRAME_RING, r.overruns - r0.overruns);
    char late[240] = "";
    pthread_mutex_lock(&G.mu);
    if (G.late[0].fields + G.late[1].fields)
        snprintf(late, sizeof late, " | late at the panel: %u of %u clear fields (%u groups of rows, %.2f ms at most), %u of %u noisy ones (%u, %.2f ms)",
                 G.late[1].late, G.late[1].fields, G.late[1].groups, G.late[1].most / 1e3, G.late[0].late, G.late[0].fields, G.late[0].groups, G.late[0].most / 1e3);
    memset(G.late, 0, sizeof G.late);
    pthread_mutex_unlock(&G.mu);
    const unsigned dropped = g_out.late;            /* fields that were never scaled: the scaler was behind */
    const size_t used = strlen(late);
    snprintf(late + used, sizeof late - used, " | dropped %u", dropped - late0);
    late0 = dropped;
    flight_log("t=%.0f %d MHz bw=%s fields/s=%.1f synced=%u%% noise=%.1f%% weak=%d signal_db=%d gain=%d | lost: decoder %.2f%% ring %.2f%% "
               "pauses %u (%.0f ms) | gain changes %u, restarts %u | hook %.1f cycles/sample, usb %.1f | pairs %u%%%s%s%s%s",
               (t - start) / 1e6, mhz, (g_flags & IQP_F_BW(15)) == IQP_F_BW(5) ? "20" : "10", f / s, f ? (V.synced - synced0) * 100 / f : 0,
               g_steps - steps0 ? (g_jumps - jumps0) * 100.0 / (g_steps - steps0) : 0, D.wk, signal_db(pk, pk_gain), pk_gain,
               (g_lost - lost0) * 100.0 / rate, (r.ring_lost - r0.ring_lost) * 100.0 / rate, r.pauses - r0.pauses, (r.paused - r0.paused) * 1000.0 / RADIO_RATE,
               r.gains - r0.gains, r.restarts - r0.restarts, r.packed - r0.packed ? (double)(r.pack_cycles - r0.pack_cycles) / (r.packed - r0.packed) : 0,
               r.packed - r0.packed ? (double)(r.usb_cycles - r0.usb_cycles) / (r.packed - r0.packed) : 0, one + two ? two * 100u / (one + two) : 0u, n3, share, waited, late);
    last = t; lost0 = g_lost; jumps0 = g_jumps; steps0 = g_steps; fields0 = V.fields; synced0 = V.synced; r0 = r;
}

/* The adjuster's settings (../adjust.c) as it left them; its changes come over a socket (hud.c) */
static void tone_read(void) {
    char path[300], text[256];
    tone_file_t t;
    if (!g_status) return;
    char drone[RADIO_DRONE_MAX];
    tone_set_t own;
    if (drone_text(drone) && settings_drone_tone(drone, &own)) { hud_tone_set(tone_pack(own)); return; }
    beside_status(path, sizeof path, TONE_FILE);
    FILE *f = fopen(path, "r");
    if (!f) return;
    text[fread(text, 1, sizeof text - 1, f)] = 0;
    fclose(f);
    tone_parse(&t, text);
    hud_tone_set(tone_pack(t.set[t.camera]));
}

#if TG_SCAN_BESIDE
/* ---- the other channels while the picture runs (side_scan.h) ---- */
static side_scan g_beside;
static int g_beside_quit;               /* atomic */
static int g_beside_lost;               /* atomic: the radio is to be loaded anew, and that costs no picture of a drone that may fly */
/* SIDE_SENDS stands from before antennas 0 and 1 go until their chip was seen at home as it was: whoever comes after a viewer that died meanwhile
 * finds it. at: since when they are not to go, ms */
static struct { int stands; int64_t at; } g_beside_mark;
/* Before the word to go is given; 1: it may be */
static int beside_may(void) {
    g_beside_mark.at = 0;
    if (g_beside_mark.stands) return 1;
    if (side_mark(ANALOG_NOW_DIR, SIDE_SENDS) != 0) { side_never(&g_beside, "its note cannot be written"); return 0; }
    return g_beside_mark.stands = 1;
}
/* After it was taken back. 1: nothing is open any more. The radio's thread has asked since, so it has seen that */
static int beside_over(void) {
    if (!g_beside_mark.stands) return 1;
    if (!g_beside_mark.at) g_beside_mark.at = (int64_t)(now_us() / 1000u);
    if (__atomic_load_n(&g_beside.clock, __ATOMIC_ACQUIRE) <= g_beside_mark.at || __atomic_load_n(&g_beside.gone, __ATOMIC_ACQUIRE) ||
        __atomic_load_n(&g_beside.anew, __ATOMIC_ACQUIRE)) return 0;
    side_unmark(ANALOG_NOW_DIR, SIDE_SENDS);
    g_beside_mark.stands = 0;
    return 1;
}
#define SEEN_MS 5000                    /* the note of the last clear picture is written anew */
#define LAST_LOOK_MS 300                /* at the end of a viewer: home, and a look, take some 0.15 s */
#ifndef DARK_MS
#define DARK_MS 60000                   /* loading the radio takes seconds without any picture: not while a pilot may come out from behind a wall */
#endif
/* Backpack says "armed": then not after that time either. Not known is not armed: the picture has been gone for a minute */
static int beside_armed(void) {
    char word[64];
    return radio_read(RADIO_ROOT "/run/radio/" SIDE_ARMED, word, sizeof word) > 0 && side_armed(word, (int64_t)(now_us() / 1000u));     /* the time after it was read */
}

/* The picture since the last look, a field at least, as side_guard.h wants it. home: all four antennas were its */
static side_pic beside_pic(int home) {
    static uint64_t kept0, snow0, looked;
    static side_pic last;
    const uint64_t us = now_us(), kept = __atomic_load_n(&g_kept, __ATOMIC_RELAXED), snow = __atomic_load_n(&g_snow, __ATOMIC_RELAXED);
    const uint32_t all = (uint32_t)kept - (uint32_t)kept0, on_time = (uint32_t)(kept >> 32) - (uint32_t)(kept0 >> 32), w = __atomic_load_n(&g_heard, __ATOMIC_RELAXED);
    const uint32_t steps = (uint32_t)snow - (uint32_t)snow0, jumps = (uint32_t)(snow >> 32) - (uint32_t)(snow0 >> 32);
    float a[4], sum = 0;
    if (all < 200u && us - looked < 100000u) { last.home = home; return last; }       /* no whole field since */
    looked = us;
    for (int i = 0; i < 4; i++) { __atomic_load(&g_antnow[i], &a[i], __ATOMIC_RELAXED); sum += a[i]; }
    kept0 = kept; snow0 = snow;
    return last = (side_pic){ .lines = all ? (int)(100ull * (on_time < all ? on_time : all) / all) : 0, .video = w && __atomic_load_n(&g_video, __ATOMIC_RELAXED),
                       .noise = steps ? (int)(1000ull * jumps / steps) : -1, .db = w ? signal_db((int)(w & 0xffffu), (int)(w >> 16 & 255u) - 128) : 0,
                       .share = sum > 0 ? (int)(100 * (a[0] + a[1]) / sum) : -1, .home = home };
}
static void *beside(void *arg) {
    (void)arg;
    side_guard guard = { 0 };
    char text[SIDE_MAX * 20 + 200], word[64];
    int64_t wrote = 0;
    int shown = 0, rested = 0, told = 0, noted = 0, off = 0, kept = 0;
    int64_t dark = 0;                   /* since when there is no picture */
    side_back back = { 0 };
    int said = 0, opened = 0, times = 0;        /* for the log: the rest it told of, since the panel was opened */
    int64_t before = 0, scanned = 0, idle = 0;  /* ms */
    int64_t seen = side_seen(ANALOG_NOW_DIR, g_beside.mhz, (int64_t)(now_us() / 1000u));
    if (seen) { guard.real = seen; guard.seen = (int64_t)(now_us() / 1000u); }        /* the viewer before this one had a picture */
    int went = 0;                       /* went: antennas 0 and 1 were told to go, a moment ago */
    for (int quit = 0; !quit;) {
        quit = __atomic_load_n(&g_beside_quit, __ATOMIC_ACQUIRE);
        const int64_t now = (int64_t)(now_us() / 1000u);
        const side_pic pic = beside_pic(!went && !__atomic_load_n(&g_beside.away, __ATOMIC_ACQUIRE));
        const int open = !quit && (g_beside.no || radio_small()) && radio_read(RADIO_ROOT "/run/radio/" SIDE_FILE, word, sizeof word) > 0 && side_word(word, now);
        if (open && !opened) side_guard_open(&guard, now);
        const int video = pic.video, rests = side_guard_step(&guard, &pic, now);
        if (guard.real - seen >= SEEN_MS) side_seen_keep(ANALOG_NOW_DIR, g_beside.mhz, seen = guard.real);
        const int go = open && !rests && !g_beside.no && __atomic_load_n(&g_beside.state, __ATOMIC_ACQUIRE) >= 0 && beside_may();
        const int st = __atomic_load_n(&g_beside.state, __ATOMIC_ACQUIRE);
        __atomic_store_n(&g_beside.go, go ? now : 0, __ATOMIC_RELEASE);
        if (!go) for (int ms = 0; !beside_over() && quit && ms < LAST_LOOK_MS; ms += 10) usleep(10000);
        const int64_t took = opened ? now - before : 0;
        if (went) { scanned += took; g_beside.heard = now; } else if (said) idle += took;
        before = now;
        went = go && st > 0;
        const int resting = open && side_guard_says(rests) ? rests : 0;
        if (said && !resting && open)
            fprintf(stderr, "background scan goes on: noise %.1f %%, %.0f dBm, antennas 0 and 1 have %.0f %%\n", guard.noise / 10, guard.db, guard.share);
        if (opened && !open)
            fprintf(stderr, "background scan, this opening of the panel: %.1f s scanned, %.1f s rested, %d rests; a piece waited %d us at most for a radio chip\n", (double)scanned / 1e3, (double)idle / 1e3, times,
                    __atomic_load_n(&g_beside.us, __ATOMIC_RELAXED));
        if (open && !opened) { scanned = idle = 0; times = 0; }
        opened = open;
        times += resting && !said;
        const int tells = resting && resting != said;
        said = resting;
        if (tells)
            fprintf(stderr, "background scan rests: %s, noise %.1f %% (%.1f %% with all four), %.0f dBm (%.0f), antennas 0 and 1 have %.0f %%\n", side_guard_says(rests),
                    guard.noise / 10, guard.noise0 / 10, guard.db, guard.db0, guard.share);
        int ms = 0;
        const int say = side_back_step(&back, went, open && rests == SIDE_WAITS, __atomic_load_n(&g_beside.away, __ATOMIC_ACQUIRE), now, &ms);
        if (say == SIDE_LEFT) fprintf(stderr, "antennas: 0 and 1 listen on the other channels\n");
        else if (say == SIDE_HOMED) fprintf(stderr, "antennas: all four are back in the picture after %d ms\n", ms);
        else if (say == SIDE_NOT_HOME) fprintf(stderr, "antennas: 0 and 1 are NOT back in the picture\n");
        const int sent = __atomic_load_n(&g_beside.sent, __ATOMIC_ACQUIRE), anew = __atomic_load_n(&g_beside.anew, __ATOMIC_ACQUIRE);
        /* a transmitter that may be on costs a running picture only when this drone is surely disarmed */
        if (sent == 2 && !quit && radio_read(RADIO_ROOT "/run/radio/" SIDE_FILE, word, sizeof word) > 0 && side_disarmed(word, (int64_t)(now_us() / 1000u))) __atomic_store_n(&g_beside_lost, 1, __ATOMIC_RELEASE);
        if (video || (st != -2 && !anew)) dark = 0;
        else if (!dark) dark = now;
        else if (now - dark > DARK_MS && !beside_armed()) __atomic_store_n(&g_beside_lost, 1, __ATOMIC_RELEASE);
        __atomic_store_n(&g_ants_scan, !quit && (st == -2 || (open && !rests && st > 0)) ? 3u : 0u, __ATOMIC_RELAXED);     /* grey in the strip */
        if (st == -2 && told != -2) side_mark(ANALOG_NOW_DIR, SIDE_OUT);
        if (st > 0 && !noted) {
            noted = 1;
            if (g_beside.note[0]) fprintf(stderr, "background scan: a value of the radio chip is one step beside the table, it is kept:%s\n", g_beside.note);
        }
        if (anew && !kept) {            /* not again before the goggles are switched off and on, and a fresh radio for the next picture */
            kept = 1;
            side_mark(ANALOG_NOW_DIR, SIDE_OFF);
            side_mark(ANALOG_NOW_DIR, SIDE_SENDS);
        }
        if (sent > off) {               /* the one line about it */
            off = sent;
            if (told > -1) told = -1;
            fprintf(stderr, "background scan off: a transmitter register %s\n", sent == 2 ? "is NOT KNOWN to be 0" : "was not 0 and was set to 0");
        }
        if (st < told) { told = st; fprintf(stderr, "scan beside the picture: %s%s\n", g_beside.why, g_beside.odd); }
        if (open != shown || (open && (rests != rested || now - wrote >= SIDE_SAY_MS))) {
            if (open || shown) {
                side_text(&g_beside, open, rests, pic.db, video, text, sizeof text);
                if (radio_levels_store(RADIO_LEVELS, text) != 0 && open != shown) fprintf(stderr, "scan beside the picture: %s cannot be written\n", RADIO_LEVELS);
            }
            shown = open; rested = rests; wrote = now;
        }
        if (!quit) usleep(went || __atomic_load_n(&g_beside.away, __ATOMIC_ACQUIRE) ? SIDE_AWAY_LOOK_MS * 1000 : 100000);
    }
    return NULL;
}
#endif

#if TG_SCAN_DIRECT
/* For the service, and for the next scan */
#define SCAN_DOUBTS() do { if (scan_doubts()) { side_mark(ANALOG_NOW_DIR, SIDE_SENDS); side_mark(ANALOG_NOW_DIR, SIDE_INDIRECT); } } while (0)
#else
#define SCAN_DOUBTS() ((void)0)
#endif

/* What needs neither the radio nor the screen */
static void tables(const analog_settings_t *set) {
    g_width = set->shape == PIC_SHAPE_169 ? PIC_WIDE : set->shape == PIC_SHAPE_2X ? PIC_2X_W : set->shape == PIC_SHAPE_SMALL ? PIC_SMALL_W : PIC_W;
    g_height = set->shape == PIC_SHAPE_2X ? PIC_2X_H : set->shape == PIC_SHAPE_SMALL ? PIC_SMALL_H : PIC_H;
    picture_init(g_width, g_height);
    fm_cvbs_init(&D, RADIO_RATE, 1);
}

/* Started while the radio still loads (ready.h). A setting changed meanwhile is seen as during a picture. 0: it is not to be */
static int early(int fd, const analog_settings_t *set) {
    tables(set);
    if (screen_ready(g_width, g_height) < 0) fprintf(stderr, "screen: not ready before the radio, it is tried again\n");
    start_say("prepared");
    const int go = ready_wait(fd, &g_exit);
    close(fd);
    return go;
}

int main(int argc, char **argv) {
    logstamp_lines();
    int mhz = 0, secs = 0, antennas = RADIO_ALL;
    uint32_t flags = RADIO_FLAGS;
    int fixed_flags = 0, ready = -1;
#if !TG_SCAN_BESIDE && TG_TUNE_LAYOUT == 1 && SCAN_BESIDE_ON
    if (argc == 3 && !strcmp(argv[1], "serve")) {
        const int once = beside_once(TG_PATH_CONFIG, SETTINGS_FILE);
        if (once) fprintf(stderr, once > 0 ? "service: a stored scan_beside=0 is dropped, once\n" : "service: whether scan_beside=0 is stored is not known\n");
    }
#endif
    analog_settings_t set;
    settings_read(TG_PATH_CONFIG "/" SETTINGS_FILE, &set);
    const char *file = NULL;
    struct sigaction sa = { .sa_handler = on_signal };
    sigaction(SIGINT, &sa, NULL); sigaction(SIGTERM, &sa, NULL); sigaction(SIGHUP, &sa, NULL);
    signal(SIGPIPE, SIG_IGN);
#if !TG_SCAN_BESIDE && TG_TUNE_LAYOUT == 1 && SCAN_BESIDE_ON
    if (argc == 3 && !strcmp(argv[1], "serve") && (set.scan_beside || set.scan_direct)) {
        fprintf(stderr, "service: background scan as delivered\n");      /* tools/onepackage/stays_off.py looks for it */
        side_become(argv[2], ANALOG_NOW_DIR);
    }
#endif
#if TG_SCAN_DIRECT
    g_scan_direct = side_marked(ANALOG_NOW_DIR, SIDE_INDIRECT) ? 0 : set.scan_direct;
#endif
    if (argc == 3 && !strcmp(argv[1], "serve")) {
        const int rc = service(TG_PATH_ANALOG_DIR, ANALOG_NOW_DIR, "/proc/self/exe", argv[2], &g_exit);
#if TG_SCAN_BESIDE
        side_well(ANALOG_NOW_DIR);      /* it did not crash */
#endif
        return rc;
    }
    if (argc == 3 && !strcmp(argv[1], "load")) return radio_load(argv[2], &g_exit) < 0 ? (radio_stock(1), 1) : 0;
    if (argc == 2 && !strcmp(argv[1], "stock")) return gfsk_back(), radio_stock(1) < 0;
    if (argc == 2 && !strcmp(argv[1], "panel")) { const int r = screen_back() < 0; fflush(NULL); _exit(r); }    /* as at the end of main */
    if (argc >= 3 && !strcmp(argv[1], "scan")) {
        const int common = argc > 3 && !strcmp(argv[3], "common");
        if (argc > 4 && !strcmp(argv[4], "live")) {
            const uint64_t req_id = argc > 5 ? (uint64_t)strtoull(argv[5], NULL, 16) : 0;
            const int r = scan_live(argv[2], common, req_id, &g_exit);
            SCAN_DOUBTS();
            return r == -2 ? SCAN_DEAF : r == -3 ? SCAN_NO_IPC : r < 0;
        }
        const int r = scan(argv[2], common, &g_exit);
        SCAN_DOUBTS();
        return r == -2 ? SCAN_DEAF : r < 0;
    }
    for (int c; (c = getopt(argc, argv, "f:t:r:F:g:a:s:n:l:p:w")) != -1;) {
        if (c == 'f') mhz = atoi(optarg);
        else if (c == 't') secs = atoi(optarg);
        else if (c == 'r') file = optarg;
        else if (c == 'F') { flags = (uint32_t)strtoul(optarg, NULL, 0); fixed_flags = 1; }
        else if (c == 'g') { g_gain = atoi(optarg); g_auto = 0; }
        else if (c == 'a') antennas = atoi(optarg);
        else if (c == 's') g_status = optarg;
        else if (c == 'n') g_name = optarg;
        else if (c == 'l') g_alive = atoi(optarg);
        else if (c == 'p') ready = atoi(optarg);
        else if (c == 'w') g_chase = 0;         /* whole fields only */
        else mhz = 0, optind = argc;
    }
    if (!mhz == !file) {
        fprintf(stderr, "usage: %s -f MHz [-a antenna: 1, 2, 4, 8; 15 = the best] | -r recording   [-t seconds] [-g gain] [-F stream flags]\n"
                        "       %s load <hook> | stock        restart the radio with the hook or without\n"
                        "       %s scan <results> [common]\n"
                        "       %s serve <hook>               what the menu starts (service.c)\n", argv[0], argv[0], argv[0], argv[0]);
        return 2;
    }
    if (g_status) { start_say("program"); settings_now(&set); }      /* from here on it is known who and what we are */
    if (ready >= 0 && !early(ready, &set)) _exit(0);       /* nothing was touched: there is nothing to put back */

    int rc = 1, scaling = 0, cleaning = 0, pacing = 0;
    pthread_t th, cl, pa;
#if TG_SCAN_BESIDE
    int listening = 0;
    pthread_t be;
#endif
    if (file && !(g_file = fopen(file, "rb"))) { perror(file); return 1; }
    if (!file && radio_open() < 0) return 1;
    const int fast = !file && g_auto && !fixed_flags;
    if (fast) g_gain = GAIN_FAST_START;
    if (!file) radio_gain(g_gain);
    if (!file && radio_tune(mhz) < 0) { fprintf(stderr, "radio: cannot tune to %d MHz\n", mhz); goto out; }
    if (g_status) start_say("tuned");
    if (ready < 0) tables(&set);
    tone_read();
    settings_apply(&set, &D.despike, &D.steady_black, &g_calm, &g_lowpass, &g_follow, &D.flywheel, &g_hold_lost, &g_grain, &g_sharp);
    D.no_weak = !set.weak_picture;
    D.xc_on = set.cross_colour;
    D.burst_cap = set.burst_filter;
    D.late_core = g_calm != 0;
    if (!file) camera_start(g_status);
    if (screen_open(g_width, g_height, still_wanted) < 0) { if (g_covered) rc = VIEW_COVERED; goto out; }
    show_black();
    if (g_status) start_say("screen");
    if (g_status) beside_status(g_clock, sizeof g_clock, "radio-clock");
    clock_read();
    pace_anew(skew_now(&g_skew), g_chase && trim_open() == 0);
    if (pthread_create(&pa, NULL, pacer, NULL) != 0) goto out;
    pacing = 1;
    if (pthread_create(&th, NULL, scaler, NULL) != 0) goto out;
    scaling = 1;
    if (later_start() < 0) goto out;
    PB.least = 1;           /* its small copy is made when the picture is out */
    if (!file && g_status) pb_start(TG_PATH_RUN "/" PB_FILE, NULL, panel_say)      /* (a weak signal is no more work, and the radio's thread goes first) */;
    if (!fixed_flags) {
        flags = (set.wide ? RADIO_FLAGS_20 : RADIO_FLAGS)
              | (set.combine == 2 ? IQP_F_FOUR : set.combine ? IQP_F_COMBINE : 0u)
              | (set.combine == 2 && set.cp_offload ? IQP_F_CP_OFFLOAD : 0u)
              | (fast ? IQP_F_FAST_GAIN : 0u);
    }
    __atomic_store_n(&g_mrc4_dc, (flags & IQP_F_BW(15)) == IQP_F_BW(5) ? 3 : 2, __ATOMIC_RELAXED);
    g_flags = flags;
    if (!file && g_status) hud_start(hud_sample, TG_PATH_CONFIG "/" SETTINGS_FILE);   /* before first_in_line: not real-time */
    if (!file && g_status) flight_log("picture starts: %s, %d MHz, %s MHz wide, gain %d, %s", g_name, mhz, (flags & IQP_F_BW(15)) == IQP_F_BW(5) ? "20" : "10", g_gain, shape_name(set.shape));
    if (!file && g_status && (flags & (IQP_F_COMBINE | IQP_F_FOUR)))
        flight_log("antennas: %s combined%s", (flags & IQP_F_FOUR) ? "all four" : "the best two",
                   (flags & IQP_F_CP_OFFLOAD) ? " (CP offload)" : "");
#if TG_SCAN_BESIDE
    if (set.scan_beside && !file && g_status) {
        uint16_t all[SPEC_MAX];
        const int shown = scan_shown(all);
        side_begin(&g_beside, mhz, all, shown);
        if (side_marked(ANALOG_NOW_DIR, SIDE_OFF)) side_never(&g_beside, "off since the goggles were switched on");
        if (side_marked(ANALOG_NOW_DIR, SIDE_SENDS)) {      /* the viewer before had to end, and the radio was not loaded since: service.c */
            side_never(&g_beside, "not known how the viewer before left the radio chip");
            g_beside.sent = 2; g_beside.anew = 1;
        }
        if ((flags & IQP_F_CP_OFFLOAD) && (flags & IQP_F_FAST_GAIN)) radio_side(&g_beside);
        else {
            g_beside.no = flags & IQP_F_FOUR ? "radio setting" : SIDE_NO_ANTENNAS;
            /* lost before the setting was changed: the radio says so only when it is asked */
            if (side_marked(ANALOG_NOW_DIR, SIDE_OUT)) { g_beside.why = "two antennas are off since an earlier picture"; g_beside.state = -2; }
        }
        listening = pthread_create(&be, NULL, beside, NULL) == 0;       /* before first_in_line: not real-time */
    }
#endif
    if (!file && radio_start(antennas, flags) < 0) goto out;
    if (g_status) start_say("stream");
    if (!file) {
        /* A stream in which the radio writes every sample twice loses half of them to its ring (seen 2026-12-10). The hook held a
         * window from before the antennas' modes were evened out; it waits now (hook.c, WIN_PREPARED), and 18 of 18 fresh
         * starts were right (2026-12-12). Kept for a cause not known yet: the log tells when it was needed. */
        uint64_t from = now_us(), most = 2000000;       /* the first frame can take 0.6 s; then some requests' worth */
        while (now_us() - from < most) if (radio_next(20)) { radio_done(); if (most > 80000) { from = now_us(); most = 80000; } }
        radio_stats_t rs;
        radio_stats(&rs);
        if (rs.packed && rs.ring_lost * 4 > rs.packed) {
            flight_log("radio: %.0f%% lost at the start, the stream starts again", rs.ring_lost * 100.0 / (double)(rs.packed + rs.ring_lost));
            radio_stop();
            if (radio_start(antennas, flags) < 0) goto out;
        }
    }

    const uint64_t start = now_us();
    uint64_t last = start;
    int seen = 0;
    field_begin();
    first_in_line(PRIO_WORK);
    if (aim_set()) {
        radio_direct(frame_direct);
        radio_stats_t st;
        radio_stats(&st);
        if (st.failed) frame_direct(NULL);      /* the radio's thread may have ended before there was anyone to tell */
    } else if (pthread_create(&cl, NULL, cleaner, NULL) != 0) goto out;
    else cleaning = 1;
    rc = 0;
    while (!g_exit && (!secs || now_us() - start < (uint64_t)secs * 1000000u)) {
        struct timespec ts;
        clock_gettime(CLOCK_REALTIME, &ts);
        ts.tv_sec++;
        pthread_mutex_lock(&C.mu);
        while (C.wr == C.rd && !C.end) if (pthread_cond_timedwait(&C.cv, &C.mu, &ts) != 0) break;
        const int have = C.wr != C.rd, end = C.end;
        pthread_mutex_unlock(&C.mu);
        if (have) {
            decode(&C.b[C.rd % BLOCKS]);
            if (g_status && !seen && g_synced) { seen = 1; start_say("first-picture"); }
            pthread_mutex_lock(&C.mu);
            C.rd++;
            pthread_cond_broadcast(&C.cv);
            pthread_mutex_unlock(&C.mu);
        } else if (end) { fprintf(stderr, "the stream broke\n"); rc = 1; break; }
        if (!cleaning && !radio_small()) {
            if (g_status) flight_log("antennas: the radio's second core does not answer, all four combined on the goggles");
            aim_set();
            if (pthread_create(&cl, NULL, cleaner, NULL) != 0) { rc = 1; break; }
            cleaning = 1;
        }
        const uint64_t t = now_us();
        if (!g_status && t - last >= 2000000) { report((t - last) / 1e6); last = t; }
        if (g_status && t - last >= (g_fields < 60 ? 250000 : 1000000)) {
            alive_sign(g_alive); status(mhz); clock_keep(); last = t;
            /* the filters change at once; another bandwidth, antennas, shape or offload start again, which the service does */
            const int wide = set.wide, combine = set.combine, shape = set.shape, cp_off = set.cp_offload;
            if (__atomic_load_n(&g_set_read, __ATOMIC_ACQUIRE)) {
                set = g_set_next;
                __atomic_store_n(&g_set_read, 0, __ATOMIC_RELEASE);
                settings_apply(&set, &D.despike, &D.steady_black, &g_calm, &g_lowpass, &g_follow, &D.flywheel, &g_hold_lost, &g_grain, &g_sharp);
                D.no_weak = !set.weak_picture;
                D.xc_on = set.cross_colour;
                D.burst_cap = set.burst_filter;
                D.late_core = g_calm != 0;
            }
            later_call(LATER_READ, settings_fetch);
            if (!file && !fixed_flags && set.wide != wide) { flight_log("bandwidth set to %s MHz: the picture starts again", set.wide ? "20" : "10"); rc = VIEW_RESTART; break; }
            if (!file && set.shape != shape) { flight_log("picture shape set to %s: the picture starts again", shape_name(set.shape)); rc = VIEW_RESTART; break; }
            if (!file && !fixed_flags && set.combine != combine) { flight_log("antennas: %s, the picture starts again", set.combine == 2 ? "all four combined" : set.combine ? "two combined" : "the best one"); rc = VIEW_RESTART; break; }
            if (!file && !fixed_flags && set.combine == 2 && set.cp_offload != cp_off) { flight_log("CP offload %s: the picture starts again", set.cp_offload ? "on" : "off"); rc = VIEW_RESTART; break; }
        }
        if (g_status) flight_report(mhz, t, start);
#if TG_SCAN_BESIDE
        if (__atomic_load_n(&g_beside_lost, __ATOMIC_ACQUIRE)) { rc = VIEW_PLAIN; break; }
#endif
    }
out:
    pthread_mutex_lock(&C.mu); C.end = 1; pthread_cond_broadcast(&C.cv); pthread_mutex_unlock(&C.mu);
    if (cleaning) pthread_join(cl, NULL);
#if TG_SCAN_BESIDE
    if (listening) { __atomic_store_n(&g_beside_quit, 1, __ATOMIC_RELEASE); pthread_join(be, NULL); }
#endif
    if (scaling) {
        pthread_mutex_lock(&P.mu); P.quit = 1; pthread_cond_broadcast(&P.cv); pthread_mutex_unlock(&P.mu);
        pthread_join(th, NULL);
    }
    if (pacing) {
        pthread_mutex_lock(&G.mu); G.quit = 1; pthread_mutex_unlock(&G.mu);
        pthread_join(pa, NULL);
    }
    pb_stop();
    hud_stop();
    later_stop();
    trim_close();
    camera_stop();
    screen_close();
    radio_close();
    fflush(NULL);
    _exit(rc);                  /* not through the destructors of DJI's libraries */
}
