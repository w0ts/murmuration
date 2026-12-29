/*
 * fpvos_bars.h — the signal bars, by what is left until the picture breaks.
 *
 * Failed half bursts alone tell of the end when it is there: none fails until 1 dB before most of them do. The error correction's
 * passes tell it long before (fpvos_width.h), and the receiver counts them anyway. With the rate and the width of what came they give the
 * signal over the noise; what counts is how far that is above what the lowest rate at 5 MHz needs. For the link gives up rate and width
 * first when it gets weaker, so the present rate is always near its limit and says little about the picture. That the air unit
 * may send at less than its full power is left out: it does so only while there is plenty (fpvos_air_pwr.h).
 *
 * The table is of the DSP's C model at 5 MHz, a steady channel and noise; dB in each tone, all antennas together. The other widths' passes
 * are the same at the same dB in a tone, and twice the width is 3 dB less in each.
 *
 * The value is the second lowest quarter of a second of the last 5 s: a fade or a disturbance counts while it is likely to come back, a
 * single slip does not, and nothing jumps. Where even the passes run out (a base rate far above its limit, for the moment until a higher one
 * is on the air) it is not taken for a weak signal.
 *
 * Pure logic with no I/O or clock, for the host test.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_BARS_H
#define FPVOS_BARS_H

#include "fpvos_rate.h"
#include "fpvos_width.h"

#define FPVOS_BARS_MOST        4
#define FPVOS_BARS_PART_US     250000u  /* a value for each of these; 350 to 470 half bursts come in a second */
#define FPVOS_BARS_PARTS       20u      /* so many are looked at */
#define FPVOS_BARS_LEAST       3u       /* and so many it takes to begin with */
#define FPVOS_BARS_GONE_N      8u       /* fewer blocks in a part: nothing comes */
#define FPVOS_BARS_ONLY_US     3000000u /* nothing better than "at least so much" for so long: then that. Nothing at all: not known */
#define FPVOS_BARS_UP_US       5000000u /* the status is on flash: more bars at most this often, fewer at once */
#define FPVOS_BARS_FAILED      600.0    /* 1/100 passes a pair a failed half burst counts on top: it would have taken more */
#define FPVOS_BARS_HYST        1.0      /* dB more to get another bar than to keep it */
#define FPVOS_BARS_NONE        (-99.0)

#define FPVOS_BARS_POINTS      9
static const double k_fpvos_bars_passes[FPVOS_BARS_POINTS] = { 600, 400, 300, 200, 150, 110, 90, 50, 10 }; /* 1/100 a pair */
/* By k_fpvos_rate. The first is where 1 to 5 in 100 half bursts fail */
static const double k_fpvos_bars_db[FPVOS_RATES][FPVOS_BARS_POINTS] = {
    { -2.7, -2.2, -1.6, -0.3,  0.8,  1.6,  3.9,  4.7,  5.8 },
    { -0.5,  0.4,  1.1,  2.8,  3.9,  4.8,  7.3,  8.2,  9.2 },
    {  2.9,  3.2,  4.1,  6.0,  7.0,  8.0, 10.5, 11.3, 12.4 },
    {  4.9,  5.3,  5.7,  6.7,  7.6,  8.4, 10.5, 11.4, 12.4 },
    {  8.6,  9.2, 10.1, 12.2, 13.5, 14.6, 17.4, 18.3, 19.4 },
    { 11.2, 11.4, 12.0, 13.2, 14.2, 15.1, 17.4, 18.3, 19.4 },
    { 16.0, 16.2, 16.8, 18.7, 19.8, 20.9, 23.3, 24.5, 25.6 },
};
/* Less than so many dB in reserve: one bar, two, three */
static const double k_fpvos_bars_reserve[FPVOS_BARS_MOST - 1] = { 8.0, 11.0, 14.0 };

typedef struct {
    int      mhz;           /* 5 if no other */
    int      automatic;     /* the rate is; else what comes is all there is */
    uint64_t blocks[FPVOS_RATE_STATS], bad[FPVOS_RATE_STATS]; /* so far, as fpvos_rx_stats has them */
    uint64_t halves, passes; /* those whose passes are known */
} fpvos_bars_seen;

typedef struct {
    int             begun;
    fpvos_bars_seen was;    /* when this part began */
    uint64_t        part_t0;
    double          part[FPVOS_BARS_PARTS];    /* dB in reserve */
    uint64_t        part_at[FPVOS_BARS_PARTS]; /* 0: none */
    uint32_t        parts;
    uint64_t        came, came_us; /* blocks so far, and when the last ones came */
    uint64_t        known_us;   /* the last one that was no "at least" */
    int             level;      /* -1: not known */
    uint64_t        level_us;
} fpvos_bars;

static inline void fpvos_bars_init(fpvos_bars *b) {
    memset(b, 0, sizeof *b);
    b->level = -1;
}

/* 1/100 passes a pair that rate `r` takes at `db` */
static inline double fpvos_bars_curve(int r, double db) {
    const double *x = k_fpvos_bars_db[r], *y = k_fpvos_bars_passes;
    int i = 1;
    if (db <= x[0]) return y[0];
    if (db >= x[FPVOS_BARS_POINTS - 1]) return y[FPVOS_BARS_POINTS - 1];
    while (db > x[i]) i++;
    return y[i - 1] + (db - x[i - 1]) * (y[i] - y[i - 1]) / (x[i] - x[i - 1]);
}

static inline double fpvos_bars_width_db(int mhz) { return mhz >= 40 ? 9.0 : mhz >= 20 ? 6.0 : mhz >= 10 ? 3.0 : 0.0; }

/* The reserve in dB by what came between `a` and `b`. Returns 1, 2: at least so much, 0: no telling */
static inline int fpvos_bars_part(const fpvos_bars_seen *a, const fpvos_bars_seen *b, double *reserve) {
    double pairs[FPVOS_RATES], took = 0.0;
    uint64_t n = 0u, bad = 0u;
    int lowest = -1, highest = 0;
    for (int r = 0; r < FPVOS_RATES; r++) {
        const int s = k_fpvos_rate[r].stat;
        const uint64_t dn = b->blocks[s] - a->blocks[s], db = b->bad[s] - a->bad[s];
        pairs[r] = (double)dn * fpvos_width_pairs2(b->mhz, k_fpvos_rate[r].mcs) / 2.0;
        took += FPVOS_BARS_FAILED * (double)db * fpvos_width_pairs2(b->mhz, k_fpvos_rate[r].mcs) / 2.0;
        n += dn;
        bad += db;
        if (dn && lowest < 0) lowest = r;
        if (dn) highest = r;
    }
    *reserve = FPVOS_BARS_NONE;
    if (n < FPVOS_BARS_GONE_N || 2u * bad > n) return 1;
    const uint64_t halves = b->halves - a->halves;
    if (2u * halves < n) return 0;          /* corrected here, not by the DSP */
    took += 100.0 * (double)(b->passes - a->passes) * (double)n / (double)halves;
    double low = k_fpvos_bars_db[lowest][0], high = k_fpvos_bars_db[highest][FPVOS_BARS_POINTS - 1];
    for (int i = 0; i < 10; i++) {          /* the dB at which all rates together take as many */
        const double db = 0.5 * (low + high);
        double most = 0.0;
        for (int r = lowest; r <= highest; r++) most += pairs[r] * fpvos_bars_curve(r, db);
        if (most > took) low = db;
        else high = db;
    }
    *reserve = low + fpvos_bars_width_db(b->mhz) - (b->automatic ? k_fpvos_bars_db[0][0] : k_fpvos_bars_db[lowest][0] + fpvos_bars_width_db(b->mhz));
    return low > k_fpvos_bars_db[highest][FPVOS_BARS_POINTS - 1] - 0.1 ? 2 : 1;
}

/* The second lowest part of the last 5 s; how many there are in *n */
static inline double fpvos_bars_reserve(const fpvos_bars *b, uint64_t now, uint32_t *n) {
    double least = 1e9, second = 1e9;
    *n = 0u;
    for (uint32_t i = 0u; i < FPVOS_BARS_PARTS; i++) {
        if (!b->part_at[i] || now - b->part_at[i] > FPVOS_BARS_PARTS * (uint64_t)FPVOS_BARS_PART_US) continue;
        const double v = b->part[i];
        ++*n;
        if (v < least) second = least, least = v;
        else if (v < second) second = v;
    }
    return second;
}

/* Every 50 ms or so. The silence before a link, or 5 s of it, says nothing of the signal that comes then: that begins anew. */
static inline void fpvos_bars_look(fpvos_bars *b, uint64_t now, const fpvos_bars_seen *s) {
    uint64_t came = 0u;
    for (int i = 0; i < FPVOS_RATE_STATS; i++) came += s->blocks[i];
    if (came < b->came || (came != b->came && now - b->came_us > FPVOS_BARS_PARTS * (uint64_t)FPVOS_BARS_PART_US)) fpvos_bars_init(b);
    if (came != b->came) b->came = came, b->came_us = now;
    if (!came) return;
    if (!b->begun || s->mhz != b->was.mhz || s->automatic != b->was.automatic || s->halves < b->was.halves) { /* the passes are of one width each */
        if (!b->begun) b->known_us = now;
        b->begun = 1;
        b->was = *s;
        b->part_t0 = now;
        return;
    }
    if (now - b->part_t0 < FPVOS_BARS_PART_US) return;
    double reserve;
    const int tells = fpvos_bars_part(&b->was, s, &reserve);
    b->was = *s;
    b->part_t0 = now;
    if (!tells) return;
    if (tells == 1 || reserve >= k_fpvos_bars_reserve[FPVOS_BARS_MOST - 2] + FPVOS_BARS_HYST) b->known_us = now;
    else if (now - b->known_us < FPVOS_BARS_ONLY_US) return;
    b->part[b->parts % FPVOS_BARS_PARTS] = reserve;
    b->part_at[b->parts++ % FPVOS_BARS_PARTS] = now;
}

/* Once a second: the bars, -1: not known. `failing`: those by the failed blocks alone; never more than these. */
static inline int fpvos_bars_level(fpvos_bars *b, uint64_t now, int failing) {
    uint32_t n;
    const double reserve = fpvos_bars_reserve(b, now, &n);
    int level = -1;
    if (n >= FPVOS_BARS_LEAST || (n && b->level >= 0)) {
        level = reserve <= FPVOS_BARS_NONE ? 0 : 1;
        for (int i = 0; level && i < FPVOS_BARS_MOST - 1; i++) level += reserve >= k_fpvos_bars_reserve[i] + (b->level > i + 1 ? 0.0 : FPVOS_BARS_HYST);
    }
    if (b->level < 0 || level < 0 || level < b->level || (level > b->level && now - b->level_us >= FPVOS_BARS_UP_US)) {
        if (level != b->level) b->level_us = now;
        b->level = level;
    }
    if (b->level < 0) return failing < FPVOS_BARS_MOST - 1 ? failing : -1; /* that much is known */
    return b->level < failing ? b->level : failing;
}

/* For DJI's own signal sign, 0..100, which has no "not known" and warns from 55 down (fpvos_rate_quality): never more than the bars
 * allow, one bar warns. Bars not known (-1): `failing`, by the failed blocks, which was measured. */
static inline int fpvos_bars_quality(int bars, int failing) {
    static const int most[FPVOS_BARS_MOST + 1] = { 10, 50, 65, 85, 100 };
    if (bars < 0 || bars > FPVOS_BARS_MOST) return failing;
    return failing < most[bars] ? failing : most[bars];
}

#endif /* FPVOS_BARS_H */
