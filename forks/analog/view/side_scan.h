/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * side_scan.h: listening on the other channels while the picture runs (side.h, TG_SCAN_BESIDE).
 *
 * Only while Home's channel panel is open: Home writes run/radio/beside, one line `at=<CLOCK_MONOTONIC in ms>`, again every half
 * second, and removes it when the panel closes. An old word counts for nothing: Home that hangs or was killed ends the scan.
 * It rests while the picture is weak, and longer each time that happens. The levels go to run/radio/levels as in a scan, with
 * `live analog` and, while it rests, `say ...`.
 *
 * Two threads. The radio's own asks and is told, once a request (34 ms): side_ask, side_told, no lock and no waiting. A thread of
 * ordinary priority does the rest every 100 ms: side_turn.
 */
#ifndef TG_ANALOG_SIDE_SCAN_H
#define TG_ANALOG_SIDE_SCAN_H
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "chip_tune.h"

#define SIDE_FILE     "beside"      /* in run/radio/ */
#define SIDE_OLD_MS   1500          /* Home's word */
#define SIDE_NEAR_MHZ 10            /* channels nearer to the picture's are left out: a guess, to be measured */
#define SIDE_MAX      64
#define SIDE_WEAK     90            /* % of the lines on time in the last 0.1 s: weaker rests */
#define SIDE_GOOD     97            /* and this, for a while, goes on */
#define SIDE_REST_MS  3000          /* the first rest; each one that follows soon is twice as long */
#define SIDE_REST_MAX 48000
#define SIDE_CALM_MS  30000         /* so long without a rest: the next one is short again */
#define SIDE_LOUD     900.0         /* of 2047: that channel is listened to with less gain the next time */
#define SIDE_DB       11            /* the table's step next to the search's gain (scan.c, 10) */
#define SIDE_DB_LOUD  (-19)
#define SIDE_LOUD_BIT 0x100u

/* fpvOS's table of the gain registers, 2 dB a step from +45 dB (include/fpvos_l1c_lite.h, MIT) */
static inline uint8_t side_gain(int db)
{
    static const uint8_t lut[44] = { 0x16, 0x15, 0x14, 0x13, 0x12, 0x11, 0x10, 0x0f, 0x0e, 0x0d, 0x0c, 0x0b, 0x0a, 0x09, 0x08, 0x07, 0x06, 0x28, 0x27, 0x26,
        0x48, 0x47, 0x46, 0x45, 0x44, 0x43, 0x6b, 0x6a, 0x69, 0x68, 0x67, 0x66, 0x8b, 0x8a, 0x89, 0x88, 0x87, 0x86, 0x85, 0x84, 0x83, 0x82, 0x81, 0x80 };
    return lut[(45 - db) / 2];
}

/* What the chip has on a channel we know, against what it should have: 0 and how far its synthesizer is off, or -1: not what we
 * expect, nothing may be written */
static inline int side_know(const uint8_t *have, int mhz, int32_t *off)
{
    uint8_t v[SIDE_REGS + SIDE_GAINS];
    if (chip_regs_of(mhz, v) < 0) return -1;
    for (int i = 0; i < SIDE_REGS; i++) if ((i < CHIP_PLL || i >= CHIP_PLL + 4) && have[i] != v[i]) return -1;
    if (abs(chip_khz(have) - chip_khz(v)) > 200) return -1;
    *off = (int32_t)(chip_pll(have) - chip_pll(v));
    return 0;
}

/* ---- the guard ---- */
typedef struct { int had, rests; int64_t since, rest, last; } side_guard;       /* rests: 1 weak, 2 the picture is gone */
/* lines: % on time, video: there is a picture. 0: listen, else side_guard.rests */
static inline int side_guard_step(side_guard *g, int lines, int video, int64_t now)
{
    const int good = video && lines >= SIDE_GOOD, bad = g->had && (!video || lines < SIDE_WEAK);
    if (good) g->had = 1;
    if (bad) {
        if (!g->rests) {
            g->rest = g->last && now - g->last < SIDE_CALM_MS ? g->rest * 2 : SIDE_REST_MS;
            if (g->rest > SIDE_REST_MAX) g->rest = SIDE_REST_MAX;
        }
        g->rests = video ? 1 : 2; g->since = g->last = now;
    } else if (g->rests) {
        if (!good) g->since = now;
        else if (now - g->since >= g->rest) { g->rests = 0; g->last = now; }
    }
    return g->rests;
}

/* Home's word: 1, the panel is open */
static inline int side_word(const char *text, int64_t now)
{
    long long at;
    char end;
    return text && sscanf(text, "at=%lld%c", &at, &end) == 2 && end == '\n' && at <= now + 100 && now - at <= SIDE_OLD_MS;
}

/* ---- the scan ---- */
typedef struct {
    int mhz, n;                         /* the picture's channel; the others */
    int16_t at[SIDE_MAX];
    /* atomic, between the threads */
    int go;                             /* side_turn's: listen now */
    int state;                          /* 0: chip 0's registers are not known, 1: they are, -1: never again (why), -2: and the two antennas are off */
    int dbm[SIDE_MAX];                  /* 0: not heard yet */
    int now;                            /* MHz, where it listens */
    /* the radio thread's */
    uint8_t home[SIDE_REGS + SIDE_GAINS];
    int32_t off;
    uint8_t loud[SIDE_MAX];
    int next, asked;
    const char *why;
} side_scan;

static inline void side_begin(side_scan *s, int mhz, const uint16_t *all, int n)
{
    memset(s, 0, sizeof *s);
    s->mhz = mhz;
    for (int i = 0; i < n && s->n < SIDE_MAX; i++)
        if (abs(all[i] - mhz) >= SIDE_NEAR_MHZ && all[i] >= CHIP_MHZ_MIN && all[i] <= CHIP_MHZ_MAX && (!s->n || all[i] - s->at[s->n - 1] > 2)) s->at[s->n++] = (int16_t)all[i];
}
static inline void side_never(side_scan *s, const char *why) { s->why = why; __atomic_store_n(&s->state, -1, __ATOMIC_RELEASE); }

/* What goes behind the next request. 1: chip 0 is away or on its way, the headband's antennas are not to be looked at */
static inline int side_ask(side_scan *s, struct iqp_side *q)
{
    const int state = __atomic_load_n(&s->state, __ATOMIC_ACQUIRE);
    memset(q, 0, sizeof *q);
    if (state < 0 || !s->n || !__atomic_load_n(&s->go, __ATOMIC_ACQUIRE)) { s->asked = 0; return 0; }
    if (!state) {
        if (++s->asked > 100) { side_never(s, "the radio chip cannot be read"); return 0; }
        q->id = SIDE_LOOK;
        return 1;
    }
    uint8_t v[SIDE_REGS + SIDE_GAINS];
    const int i = s->next;
    s->next = (i + 1) % s->n;
    if (chip_regs_of(s->at[i], v) < 0) return 0;
    chip_pll_set(v, chip_pll(v) + (uint32_t)s->off);
    v[SIDE_REGS] = v[SIDE_REGS + 1] = side_gain(s->loud[i] ? SIDE_DB_LOUD : SIDE_DB);
    q->n_to = (uint16_t)chip_words(v, q->to);
    q->n_home = (uint16_t)chip_words(s->home, q->home);
    q->id = (uint32_t)i + 1u + (s->loud[i] ? SIDE_LOUD_BIT : 0u);
    __atomic_store_n(&s->now, s->at[i], __ATOMIC_RELAXED);
    return 1;
}

/* What stood at the end of an answer */
static inline void side_told(side_scan *s, const struct iqp_side_told *t)
{
    const int state = __atomic_load_n(&s->state, __ATOMIC_ACQUIRE);
    if (state < 0) return;
    if (t->state >> 8) { side_never(s, (t->state >> 8) >= SIDE_LOST ? "the radio chip does not answer, two antennas are off" : "the radio chip did not answer"); if ((t->state >> 8) >= SIDE_LOST) __atomic_store_n(&s->state, -2, __ATOMIC_RELEASE); return; }
    if (!state) {
        if (t->id != SIDE_LOOK) return;
        memcpy(s->home, t->reg, sizeof s->home);
        if (side_know(s->home, s->mhz, &s->off) < 0) { side_never(s, "the radio chip has other values than expected"); return; }
        __atomic_store_n(&s->state, 1, __ATOMIC_RELEASE);
        return;
    }
    const uint32_t i = (t->id & 0xffu) - 1u;
    if (!t->id || t->id == SIDE_LOOK || i >= (uint32_t)s->n || t->n < 3u) return;
    const int loud = (t->id & SIDE_LOUD_BIT) != 0;
    const uint32_t most = t->sum[0] > t->sum[1] ? t->sum[0] : t->sum[1];
    /* the meter: the samples' mean I * I + Q * Q of a millisecond, taken for 12 bits as the peaks are: to be measured */
    const double level = sqrt(16.0 * most / t->n), db = 20.0 * log10((level < 1 ? 1 : level) / 2047.0) - (loud ? SIDE_DB_LOUD : SIDE_DB) - 30;
    const int dbm = db < -120 ? -120 : db > -1 ? -1 : (int)lrint(db);
    if (!loud) s->loud[i] = level > SIDE_LOUD;
    else if (level < SIDE_LOUD / 100) s->loud[i] = 0;
    if (loud || level <= SIDE_LOUD) __atomic_store_n(&s->dbm[i], dbm, __ATOMIC_RELAXED);      /* too loud: its next turn tells */
}

/* The file for Home. open: the panel; without it only what was heard stays. pic_db: the picture's own level; 0: none */
static inline void side_text(const side_scan *s, int open, int rests, int pic_db, int video, char *o, size_t cap)
{
    const int state = __atomic_load_n(&s->state, __ATOMIC_ACQUIRE);
    size_t n = 0;
#define SAY(...) do { const int k_ = snprintf(o + n, cap - n, __VA_ARGS__); if (k_ > 0 && n + (size_t)k_ < cap) n += (size_t)k_; else o[n] = 0; } while (0)
    o[0] = 0;
    if (open) {
        if (state >= 0) SAY("live analog\n");
        if (state >= 0 && rests) SAY("say Scan paused: %s\n", rests == 1 ? "weak picture" : "no picture");
        if (state > 0 && !rests && s->now) SAY("now %d\n", __atomic_load_n(&s->now, __ATOMIC_RELAXED));
    }
    if (pic_db < 0) SAY("%d %d %d\n", s->mhz, pic_db < -120 ? -120 : pic_db, video != 0);
    for (int i = 0; i < s->n; i++) {
        const int d = __atomic_load_n(&s->dbm[i], __ATOMIC_RELAXED);
        if (d) SAY("%d %d 0\n", s->at[i], d);
    }
#undef SAY
}
#endif
