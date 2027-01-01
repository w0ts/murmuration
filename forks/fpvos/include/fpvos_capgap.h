/* Pictures missing from the video, told by the capture times of those that arrive. A gap with no loss seen since the
 * picture before is one the air unit never sent. */
#ifndef FPVOS_CAPGAP_H
#define FPVOS_CAPGAP_H

#include <stdint.h>

typedef struct { unsigned arrived, unsent, lost; } fpvos_capgap_count;

typedef struct {
    uint64_t last;      /* capture time of the picture before, on the air unit's clock */
    double   period;    /* of one picture, us */
    uint32_t damaged;   /* the receiver's count of losses then */
    unsigned long_run;  /* gaps in a row: that many mean the camera became slower */
    fpvos_capgap_count count;
} fpvos_capgap;

static inline void fpvos_capgap_add(fpvos_capgap *g, uint64_t capture_us, uint32_t damaged) {
    if (!capture_us) return;
    const uint64_t last = g->last;
    const int loss = damaged != g->damaged;
    g->last = capture_us, g->damaged = damaged, g->count.arrived++;
    if (!last || capture_us <= last || capture_us - last > 1000000u) return; /* the first, or a new start */
    const double d = (double)(capture_us - last);
    if (g->period <= 0.0 || d < g->period * 0.75) { /* the first step, or the camera became faster */
        g->period = d, g->long_run = 0u;
        return;
    }
    const unsigned k = (unsigned)(d / g->period + 0.5);
    if (k <= 1u) {
        g->period += (d - g->period) * 0.05, g->long_run = 0u;
        return;
    }
    if (++g->long_run >= 30u) {
        g->period = d, g->long_run = 0u;
        return;
    }
    if (loss) g->count.lost += k - 1u;
    else g->count.unsent += k - 1u;
}

static inline fpvos_capgap_count fpvos_capgap_take(fpvos_capgap *g) {
    const fpvos_capgap_count c = g->count;
    g->count = (fpvos_capgap_count){ 0u, 0u, 0u };
    return c;
}

#endif
