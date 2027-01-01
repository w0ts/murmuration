/*
 * fpvos_again.h — a burst that could not be read: have the air unit send it again.
 *
 * Its radio sends a block again until a reply comes that it can read. The replies go out by the clock, and are ordered up to 2 ms ahead,
 * before the burst is over. So the one that belongs to such a burst is spoilt while it is on the air, just before its header.
 * What the air unit then sends is not that burst again, but the second half of the one before it and its first half (measured in flight
 * 2026-12-25: of 40 bursts that were copies only, all 40). So a second half comes again if the reply to the burst after it is spoilt, and
 * there is time to know of it. Before that was known, 6 of 7 single first halves came back and 2 of 8 second ones.
 * What came right and comes again is thrown away by its number (fpvos_rx.c).
 * For a first half that used to be too late: one that cannot be read takes all the passes there are, and at 40 MHz, with the samples kept
 * first, its correction only began as the header went out. In the flights up to 2026-12-28 1 of 9 came again there where the whole burst was
 * damaged, 10 of 42 at 20 MHz. Blanking the reply's data once its header was out did not help: flown 2026-12-29, 0 of 11 came again at
 * 40 MHz, also where two replies in a row were treated so. A reply with a good header counts as received, whatever its data is. So the
 * header it has to be, and the bridge has to know in time: it unpacks the first half and corrects its first pairs before the second half's
 * samples are kept (ap_fpvos.c, burst_early()), asks at the first pair that fails, and asks before that if a pair is too far from right
 * after the passes it had (fpvos_early.h).
 *
 * Pure logic with no I/O, shared with the host test.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_AGAIN_H
#define FPVOS_AGAIN_H

#include <stdint.h>

/* us after the burst's begin, at 5 to 20 MHz; at 40 the reply and with it all of this is 1,311 us sooner (fpvos_width_shift), which the
 * caller adds. The reply is on the air from 3,285 on, its header from 3,560; by 2,600 the L1C has taken it */
#define FPVOS_AGAIN_FROM    2600
#define FPVOS_AGAIN_TO      3500
#define FPVOS_AGAIN_MOST    8u      /* in a row, 45 ms: without any reply the air unit gives the link up after 1 s */

typedef struct {
    uint32_t bad[2], at[2];         /* the reply to the burst at `at` is still to be spoilt: for its own first half; for the second half of the one before */
    uint32_t row, times;            /* so many in a row; ever */
    uint32_t have, last;            /* the reply to the burst at `last` was spoilt last */
} fpvos_again;

/* `half` of the burst at `at` could not be read; the next burst is at `next` */
static inline void fpvos_again_bad(fpvos_again *a, uint32_t half, uint32_t at, uint32_t next) {
    a->bad[half & 1u] = 1u;
    a->at[half & 1u] = half & 1u ? next : at;
}
static inline void fpvos_again_good(fpvos_again *a) { a->row = a->have = 0u; }
static inline void fpvos_again_none(fpvos_again *a) { a->bad[0] = a->bad[1] = a->row = a->have = 0u; }

/* `us` since the burst at at[i] began. 1: spoil the header of the reply that is on its way, now */
static inline int fpvos_again_due(fpvos_again *a, uint32_t i, int32_t us, uint32_t playing) {
    if (!a->bad[i] || us < FPVOS_AGAIN_FROM) return 0;
    if (us <= FPVOS_AGAIN_TO && !playing) return 0;
    a->bad[i] = 0u;
    if (us > FPVOS_AGAIN_TO) return 0;             /* its header is out: nothing done to it now makes the air unit send again */
    if (a->have && a->last == a->at[i]) return 0;  /* it has been, for the other half */
    if (a->bad[i ^ 1u] && a->at[i ^ 1u] == a->at[i]) a->bad[i ^ 1u] = 0u; /* it is for both */
    if (a->row >= FPVOS_AGAIN_MOST) return 0;
    a->have = 1u;
    a->last = a->at[i];
    a->row++;
    a->times++;
    return 1;
}

#endif /* FPVOS_AGAIN_H */
