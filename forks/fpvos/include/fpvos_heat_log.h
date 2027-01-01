/*
 * fpvos_heat_log.h — Which temperature sensor failed, for the log. It only looks on: fpvos_heat.h decides, and nothing here is asked
 * whether to transmit.
 *
 *   - the bridge (ap_fpvos.c) notes each sensor's last failure and its longest standstill, and tells one sensor after the other in the
 *     telemetry of its slots, two words each (S2_FIQ_HEAT_OFF)
 *   - the receiver (fpvos_join.c) writes a line for each failure, and all the longest ones when the session ends
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_HEAT_LOG_H
#define FPVOS_HEAT_LOG_H

#include <stdint.h>

#include "fpvos_heat.h"

enum fpvos_heat_why {
    FPVOS_HEAT_WORKS,
    FPVOS_HEAT_STILL,    /* no change for FPVOS_HEAT_STILL_MS */
    FPVOS_HEAT_OTHERS,   /* no change while another one's went FPVOS_HEAT_MOVE_D10 */
    FPVOS_HEAT_NONSENSE, /* a number no working sensor gives */
    FPVOS_HEAT_SILENT,   /* no new reading at all */
};
#define FPVOS_HEAT_SILENT_MS 1000u /* as long as the radio core waits (FPVOS_THERM_STALE_LIMIT) */
#define FPVOS_HEAT_LOG_VALID 0x80000000u

/* Times in 0.1 s, at most 0xffff */
struct fpvos_heat_log {
    uint32_t since_ms[FPVOS_HEAT_SENSORS]; /* its raw number is the same since */
    uint32_t read_ms[FPVOS_HEAT_SENSORS];  /* the last reading */
    uint16_t raw[FPVOS_HEAT_SENSORS];
    uint16_t longest[FPVOS_HEAT_SENSORS];
    uint8_t  why[FPVOS_HEAT_SENSORS];      /* enum fpvos_heat_why, now */
    uint8_t  fails[FPVOS_HEAT_SENSORS];    /* so often, at most 255; of the last one: */
    uint8_t  fail_why[FPVOS_HEAT_SENSORS];
    uint16_t fail_raw[FPVOS_HEAT_SENSORS];
    uint16_t fail_still[FPVOS_HEAT_SENSORS];
    uint32_t seen;                         /* bit per sensor: has had a reading */
    uint32_t next;                         /* whose turn it is to be told */
};

/* Once, when the bridge is loaded, which every session does: what an earlier one noted is not told again */
static inline void fpvos_heat_log_clear(struct fpvos_heat_log *l)
{
    volatile uint32_t *w = (volatile uint32_t *)(void *)l; /* volatile: the bridge has no memset */
    for (uint32_t i = 0u; i < sizeof *l / sizeof *w; i++) w[i] = 0u;
}

static inline void fpvos_heat_log_state(struct fpvos_heat_log *l, uint32_t i, uint32_t why, uint32_t now_ms)
{
    const uint32_t still = (uint32_t)(now_ms - l->since_ms[i]) / 100u;
    if (why != FPVOS_HEAT_WORKS && l->why[i] == FPVOS_HEAT_WORKS) {
        if (l->fails[i] < 255u) l->fails[i]++;
        l->fail_why[i]   = (uint8_t)why;
        l->fail_raw[i]   = l->raw[i];
        l->fail_still[i] = (uint16_t)(still < 0xffffu ? still : 0xffffu);
    }
    l->why[i] = (uint8_t)why;
}

/* After fpvos_heat_pa() or fpvos_heat_die() has judged this reading. */
static inline void fpvos_heat_log_reading(struct fpvos_heat_log *l, const struct fpvos_heat_look *h, uint32_t i, uint16_t raw, uint32_t now_ms)
{
    const uint32_t bit = 1u << i;
    if (!(l->seen & bit) || l->raw[i] != raw) {
        l->raw[i]      = raw;
        l->since_ms[i] = now_ms;
        l->seen       |= bit;
    }
    l->read_ms[i] = now_ms;
    const uint32_t still = (uint32_t)(now_ms - l->since_ms[i]) / 100u;
    if (still > l->longest[i]) l->longest[i] = (uint16_t)(still < 0xffffu ? still : 0xffffu);
    const int sane = i < FPVOS_HEAT_DIE ? fpvos_heat_pa_plausible(raw) : fpvos_heat_die_plausible(raw);
    fpvos_heat_log_state(l, i, !sane ? FPVOS_HEAT_NONSENSE : !fpvos_heat_blind(h, i, now_ms) ? FPVOS_HEAT_WORKS : h->stuck[i] ? FPVOS_HEAT_OTHERS : FPVOS_HEAT_STILL, now_ms);
}

/* At every look, also when the converter has nothing new */
static inline void fpvos_heat_log_look(struct fpvos_heat_log *l, uint32_t now_ms)
{
    for (uint32_t i = 0u; i < FPVOS_HEAT_SENSORS; i++)
        if ((l->seen >> i & 1u) && (uint32_t)(now_ms - l->read_ms[i]) >= FPVOS_HEAT_SILENT_MS) fpvos_heat_log_state(l, i, FPVOS_HEAT_SILENT, now_ms);
}

/* The next sensor's: which | why << 3 | raw << 6 | failures << 16 | VALID; how long it had stood still when it failed | its longest << 16 */
static inline void fpvos_heat_log_words(struct fpvos_heat_log *l, uint32_t w[2])
{
    const uint32_t i = l->next;
    l->next = i + 1u < FPVOS_HEAT_SENSORS ? i + 1u : 0u;
    w[0] = i | (uint32_t)l->fail_why[i] << 3 | (uint32_t)(l->fail_raw[i] & 0x3ffu) << 6 | (uint32_t)l->fails[i] << 16 | ((l->seen >> i & 1u) ? FPVOS_HEAT_LOG_VALID : 0u);
    w[1] = l->fail_still[i] | (uint32_t)l->longest[i] << 16;
}

#endif /* FPVOS_HEAT_LOG_H */
