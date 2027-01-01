/*
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * A look at the first half of a wide burst before its reply goes out.
 *
 * A first half comes again only if the header of the reply to its own burst is taken away (fpvos_again.h), and at 40 MHz that header is due
 * before the half's error correction is through: the second half's samples have to be out of the ring first. So the bridge corrects as many
 * of the first half's pairs as the ring leaves time for, before it keeps the second half (ap_fpvos.c, burst_early()), and this says what
 * such a job's result means.
 *
 * A pair that had all its passes and is still wrong is wrong: the half is lost, and is asked for. One whose passes the look cut short is
 * judged by the failing checks its better word has left. The limits are from 34,000 first halves replayed over recorded 40 MHz channels at
 * the levels where halves begin to fail (2026-12-29, ~/fpvos-bench/first-half-check-2026-12-29): the most that any pair of a half had left
 * that twelve passes did correct, and 15 % on top. So a half that would have been corrected is almost never asked for; of those that
 * were lost at these levels a look of 200 us finds 53 to 66 %, and all of those that are lost by more than half a dB.
 *
 * Pure logic with no I/O, shared with the host test.
 */
#ifndef FPVOS_EARLY_H
#define FPVOS_EARLY_H

#include <stdint.h>

#define FPVOS_EARLY_FINE   0u
#define FPVOS_EARLY_CUT    1u   /* it had the passes there were, and they were not all a pair may have */
#define FPVOS_EARLY_WRONG  2u   /* it had all a pair may have, or the DSP gave it up */
#define FPVOS_EARLY_PASSES 12u

/* The fewer failing checks of a pair's two words: `word` as at FPVOS_BURST_H_FAILS */
static inline uint32_t fpvos_early_least(uint32_t word) {
    const uint32_t a = word & 0xfffu, b = word >> 16;
    return a < b ? a : b;
}

/* A pair's result, of a job that had `budget` passes left for it, where a pair may have `most` */
static inline uint32_t fpvos_early_pair(uint32_t word, uint32_t budget, uint32_t most) {
    const uint32_t took = word >> 12 & 15u;
    if (!(word & 0xffff0fffu)) return FPVOS_EARLY_FINE;
    if (took >= most) return FPVOS_EARLY_WRONG;
    return took >= budget ? FPVOS_EARLY_CUT : FPVOS_EARLY_WRONG;
}

/* A pair cut short after `took` passes with `least` failing checks in its better word: will more passes not do? `rate` as the DSP
 * numbers them: 1 = MCS 6 (rate 1/2), 2 = MCS 8 (3/4), 7 = MCS 10 (2/3). Others are not judged. */
static inline int fpvos_early_hopeless(uint32_t rate, uint32_t took, uint32_t least) {
    static const uint16_t limit[3][FPVOS_EARLY_PASSES] = {
        { 591, 279, 229, 195, 168, 149, 107, 89, 60, 21, 8, 1 },
        { 307, 149, 125, 107,  99,  88,  88, 70, 65, 38, 19, 6 },
        { 391, 185, 143, 130, 118,  96,  85, 81, 53, 20, 11, 4 },
    };
    const uint32_t i = rate == 1u ? 0u : rate == 2u ? 1u : rate == 7u ? 2u : 3u;
    if (i > 2u || took >= FPVOS_EARLY_PASSES) return 0;
    return least > limit[i][took];
}

/* The passes a job of `pairs` pairs may have when the ring leaves `slack_us`: 0 if it is not worth one */
static inline uint32_t fpvos_early_passes(int32_t slack_us, uint32_t pairs, int32_t pair_us, int32_t pass_us) {
    const int32_t n = (slack_us - (int32_t)pairs * pair_us) / pass_us;
    return n < 2 ? 0u : (uint32_t)n;
}

#endif /* FPVOS_EARLY_H */
