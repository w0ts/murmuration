/*
 * fpvos_hz.h — how often something happens, over a long stretch: the camera's pictures and the screen's refreshes.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_HZ_H
#define FPVOS_HZ_H

#include <stdint.h>

#define FPVOS_HZ_GAP_US 200000.0 /* nothing for so long: begun anew */

typedef struct {
    double   t0, t, c, period; /* us: the first and the last on the clock that measures; the last and the period on the one that counts */
    uint64_t n;                /* periods from t0 to t */
} fpvos_hz;

/* One at `t_us` by the clock that measures, `count_us` by the one that tells how many there were since the last one (the same for
 * the screen; the air unit's for the camera, as arrival jitters by more than it takes to lose count) */
static inline void fpvos_hz_add(fpvos_hz *h, double count_us, double t_us) {
    const double d = count_us - h->c;
    if (h->t0 <= 0.0 || d <= 0.0 || d > FPVOS_HZ_GAP_US || t_us - h->t > FPVOS_HZ_GAP_US) {
        h->t0 = h->t = t_us, h->c = count_us, h->period = 0.0, h->n = 0u;
        return;
    }
    if (h->period <= 0.0) h->period = d;
    const uint64_t k = (uint64_t)(d / h->period + 0.5);
    if (!k) return; /* the same one again */
    h->period += (d / (double)k - h->period) * 0.05;
    h->n += k, h->c = count_us, h->t = t_us;
}

static inline double fpvos_hz_of(const fpvos_hz *h) { return h->t > h->t0 ? (double)h->n * 1e6 / (h->t - h->t0) : 0.0; }
/* How long it has been measured, s */
static inline double fpvos_hz_over(const fpvos_hz *h) { return (h->t - h->t0) / 1e6; }

#endif
