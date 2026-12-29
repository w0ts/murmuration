/* A few of the air unit's samples, out of a flight, without costing the link anything: a second half at MCS 6 leaves 4 KB of its slot on USB
 * free. With four antennas at 20 and 40 MHz the bridge puts some of that half's samples there, which the DSP has kept: turned and added up,
 * not corrected yet. What was sent the same slot tells, so the rest is what the air unit and the way did to it.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef FPVOS_PEEK_H
#define FPVOS_PEEK_H

#include "fpvos_bend.h"
#include "fpvos_burst.h"

#define FPVOS_PEEK_EVERY   8u   /* bursts */
#define FPVOS_PEEK_RATE    1u   /* FPVOS_BURST_RATE at MCS 6: 16 pairs of 5 vectors */
#define FPVOS_PEEK_AT      ((FPVOS_BURST_BITS + 16 * 5 * 64) / 4) /* words, in the slot's payload */
#define FPVOS_PEEK_MAGIC   0x4b454550u /* 'PEEK', XOR the slot's number: an old one does not count */
#define FPVOS_PEEK_WHERE   1    /* symbol | first sample << 16 */
#define FPVOS_PEEK_TIMES   2    /* the samples' shift up */
#define FPVOS_PEEK_STEP    3    /* the turn taken out, 1/2^32 of a turn a sample */
#define FPVOS_PEEK_BEND    4    /* fpvos_bend.h's words of this burst */
#define FPVOS_PEEK_WEIGHTS 40   /* [4][2] */
#define FPVOS_PEEK_POWERS  48   /* [4]: the antennas' */
#define FPVOS_PEEK_INFO    64
#define FPVOS_PEEK_SAMPLES 448  /* words, I | Q << 16 */
/* What the host keeps of a slot: so much, the telemetry at the end */
#define FPVOS_PEEK_FILE    8192
#define FPVOS_PEEK_FILE_TLM 7936
typedef char fpvos_peek_fits[64 + 4 * (FPVOS_PEEK_AT + FPVOS_PEEK_INFO + FPVOS_PEEK_SAMPLES) <= FPVOS_PEEK_FILE_TLM ? 1 : -1];

/* Another kind, whenever a signal gets louder within a first half at MCS 6 or 8 (fpvos_ease.h), with four antennas: each antenna's samples as they came, some
 * of data symbol 0 and some of data symbol 11. Did all of them get louder, or one, and by the same? It goes with the first half's slot, behind its bits */
#define FPVOS_JUMP_MAGIC   0x504d554au /* 'JUMP', XOR the slot's number */
#define FPVOS_JUMP_EASED   1    /* FPVOS_BURST_EASED's first word */
#define FPVOS_JUMP_TIMES   2    /* the samples' shift up, at the burst's beginning */
#define FPVOS_JUMP_STEP    3
#define FPVOS_JUMP_WEIGHTS 40   /* as above */
#define FPVOS_JUMP_POWERS  48
#define FPVOS_JUMP_EACH    56   /* samples: [2: before, after][4: antenna][56] from FPVOS_PEEK_INFO on */
#define FPVOS_JUMP_APART   12   /* between two bursts with some, at least */
typedef char fpvos_jump_fits[2 * 4 * FPVOS_JUMP_EACH == FPVOS_PEEK_SAMPLES &&
                             64 + FPVOS_BURST_BITS + 16 * 7 * 64 + 4 * (FPVOS_PEEK_INFO + FPVOS_PEEK_SAMPLES) <= FPVOS_BURST_SLOT_TLM ? 1 : -1];
/* Where in the payload, words; 0: no room */
static inline uint32_t fpvos_jump_at(uint32_t rate) { return rate == 1u || rate == 2u ? (FPVOS_BURST_BITS + 16u * FPVOS_BURST_VECS(rate) * 64u) / 4u : 0u; }
static inline void fpvos_jump_put(volatile uint32_t *payload, uint32_t rate, uint32_t seq, const uint32_t raw[FPVOS_PEEK_SAMPLES], uint32_t eased,
                                  const int32_t w[][2], const int32_t *powers, uint32_t times, int32_t step) {
    volatile uint32_t *to = payload + fpvos_jump_at(rate);
    to[FPVOS_JUMP_EASED] = eased;
    to[FPVOS_JUMP_TIMES] = times;
    to[FPVOS_JUMP_STEP] = (uint32_t)step;
    for (uint32_t i = 4u; i < FPVOS_PEEK_INFO; i++) to[i] = 0u;
    for (uint32_t i = 0u; i < 8u; i++) to[FPVOS_JUMP_WEIGHTS + i] = (uint32_t)w[i / 2u][i % 2u];
    for (uint32_t i = 0u; i < 4u; i++) to[FPVOS_JUMP_POWERS + i] = (uint32_t)powers[i];
    for (uint32_t i = 0u; i < FPVOS_PEEK_SAMPLES; i++) to[FPVOS_PEEK_INFO + i] = raw[i];
    to[0] = FPVOS_JUMP_MAGIC ^ seq;
}
/* A slot's (with its head), or 0 */
static inline const uint32_t *fpvos_jump_there(const uint32_t *slot) {
    const uint32_t at = slot[7] == FPVOS_BURST_BYTES ? fpvos_jump_at(slot[16 + FPVOS_BURST_RATE]) : 0u;
    return at && slot[16u + at] == (FPVOS_JUMP_MAGIC ^ slot[0]) ? slot + 16u + at : 0;
}

/* Which piece the n-th one is: symbols 15 to 26 in turn, and all parts of them */
static inline uint32_t fpvos_peek_where(uint32_t n) { return (15u + n % 12u) | (n / 12u % 4u * 512u) << 16; }

/* `kept`: symbol 15's samples, 2,048 words a symbol; `payload`: the slot's behind its head */
static inline void fpvos_peek_put(volatile uint32_t *payload, uint32_t seq, uint32_t where, const volatile uint32_t *kept, const volatile uint32_t *bend,
                                  const int32_t w[][2], const int32_t *powers, uint32_t times, int32_t step) {
    volatile uint32_t *to = payload + FPVOS_PEEK_AT;
    const volatile uint32_t *from = kept + 2048u * ((where & 0xffffu) - 15u) + (where >> 16);
    to[FPVOS_PEEK_WHERE] = where;
    to[FPVOS_PEEK_TIMES] = times;
    to[FPVOS_PEEK_STEP] = (uint32_t)step;
    for (uint32_t i = 0u; i < FPVOS_BEND_WORDS; i++) to[FPVOS_PEEK_BEND + i] = bend[i];
    for (uint32_t i = 0u; i < 8u; i++) to[FPVOS_PEEK_WEIGHTS + i] = (uint32_t)w[i / 2u][i % 2u];
    for (uint32_t i = 0u; i < 4u; i++) to[FPVOS_PEEK_POWERS + i] = (uint32_t)powers[i];
    for (uint32_t i = 0u; i < FPVOS_PEEK_SAMPLES; i++) to[FPVOS_PEEK_INFO + i] = from[i];
    to[0] = FPVOS_PEEK_MAGIC ^ seq;
}
/* Whether a slot (with its head) has some */
static inline int fpvos_peek_there(const uint32_t *slot) {
    return slot[7] == FPVOS_BURST_BYTES && slot[16 + FPVOS_BURST_RATE] == FPVOS_PEEK_RATE && slot[16 + FPVOS_PEEK_AT] == (FPVOS_PEEK_MAGIC ^ slot[0]);
}

#endif
