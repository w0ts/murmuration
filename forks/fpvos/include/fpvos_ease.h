/* A signal that gets louder within a burst of a wide link: in the flight of 2026-12-25 19:22 it was twice as large from the middle of a data symbol on,
 * in 4 of the 9 losses there are numbers of. The samples' shift, the curve of fpvos_bend.h and the borders between the points all go by the burst's
 * beginning. The DSP moves the borders by itself; the samples run over 16 bits, or the curve is one for others. So the bridge looks at each data
 * symbol's pilots, and from the next one on shifts the samples up by less: then all is again as it was at the beginning. Those which are kept already
 * (FPVOS_BURST_KEEP) stay as they are, there the curve moves.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef FPVOS_EASE_H
#define FPVOS_EASE_H

#include "fpvos_bend.h"
#include "fpvos_burst.h"

#define FPVOS_EASE_MOST   3u     /* bits: 8 times as loud */
#define FPVOS_EASE_BITS   2u     /* a symbol's in the report */
#define FPVOS_EASE_FROM   2u     /* data symbols: fpvos_bend.h's sums are made of the first two */

/* By how many bits less now, after data symbol d, when it was `eased` for that one. `seen`: how much of that its pilots show: `eased`, or 0 if only the
 * curve was moved. Louder: twice the power of what it should be. Back: a third of it, so it does not go to and fro. */
static inline uint32_t fpvos_ease(uint32_t eased, uint32_t seen, uint32_t most, const volatile uint32_t *num, uint32_t m, uint32_t d) {
    const volatile uint32_t *p = num + FPVOS_BURST_SUMS + 4u * d;
    const int32_t re = (int32_t)p[0] >> (4u + m / 2u), im = (int32_t)p[1] >> (4u + m / 2u), want = (int32_t)num[FPVOS_BURST_DUE];
    const uint64_t due = (uint64_t)((int64_t)want * want) << 8;
    uint64_t size = (uint64_t)((int64_t)re * re + (int64_t)im * im) << 8 >> 2u * (eased - seen);
    if (d < FPVOS_EASE_FROM || want <= 0) return eased;
    if (most > FPVOS_EASE_MOST) most = FPVOS_EASE_MOST;
    for (; size >= 2u * due && eased < most; size >>= 2) eased++;
    for (; 3u * size < due && eased; size <<= 2) eased--;
    return eased;
}

/* The curve for samples 2^eased times as large as those it was made for; `up`, `limit`: as fpvos_bend_due() left them */
static inline uint32_t fpvos_ease_curve_most(uint32_t up) { return up / 2u; }
static inline void fpvos_ease_curve(volatile uint32_t *bend, uint32_t up, uint32_t limit, uint32_t eased) {
    const uint32_t to = (((limit & 0xffffu) - 1u) << 2u * eased) + 1u;
    bend[FPVOS_BEND_UP] = up - 2u * eased;
    bend[FPVOS_BEND_LIMIT] = fpvos_bend_word((int32_t)(to < 32767u ? to : 32767u), 1);
}

/* For the report: symbols d .. d + n - 1 were eased so much */
static inline void fpvos_ease_tell(volatile uint32_t *num, uint32_t d, uint32_t n, uint32_t eased) {
    for (uint32_t i = d; i < d + n && i < 2u * FPVOS_BURST_HALF; i++) {
        volatile uint32_t *w = num + FPVOS_BURST_EASED + i / FPVOS_BURST_HALF;
        const uint32_t at = i % FPVOS_BURST_HALF * FPVOS_EASE_BITS;
        *w = (*w & ~(3u << at)) | eased << at;
    }
}
static inline uint32_t fpvos_eased(const volatile uint32_t *num, uint32_t d) { return num[FPVOS_BURST_EASED + d / FPVOS_BURST_HALF] >> d % FPVOS_BURST_HALF * FPVOS_EASE_BITS & 3u; }

#endif
