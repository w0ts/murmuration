/*
 * fpvos_heat_told.h — The receiver's side of fpvos_heat_log.h: what the bridge tells of the temperature sensors, written into the log.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_HEAT_TOLD_H
#define FPVOS_HEAT_TOLD_H

#include <stdint.h>
#include <stdio.h>

#include "fpvos_heat_log.h"

struct fpvos_heat_told {
    uint64_t is[FPVOS_HEAT_SENSORS];   /* the two words, the first one low; __atomic: another thread takes them than writes them */
    uint8_t  said[FPVOS_HEAT_SENSORS]; /* failures */
};

static inline void fpvos_heat_told_take(struct fpvos_heat_told *t, const uint32_t w[2])
{
    if ((w[0] & FPVOS_HEAT_LOG_VALID) && (w[0] & 7u) < FPVOS_HEAT_SENSORS)
        __atomic_store_n(&t->is[w[0] & 7u], (uint64_t)w[1] << 32 | w[0], __ATOMIC_RELAXED);
}

static inline const char *fpvos_heat_name(uint32_t i)
{
    static const char *const k_name[FPVOS_HEAT_SENSORS] = { "PA0", "PA1", "chip0", "chip1", "chip2", "chip3", "chip4" };
    return k_name[i];
}

/* One line for each new failure */
static inline void fpvos_heat_told_failures(struct fpvos_heat_told *t, FILE *to)
{
    static const char *const k_why[8] = { "?", "no change for too long", "no change while another one's moved", "a number no working sensor gives", "no new reading", "?", "?", "?" };
    for (uint32_t i = 0u; i < FPVOS_HEAT_SENSORS; i++) {
        const uint64_t is = __atomic_load_n(&t->is[i], __ATOMIC_RELAXED);
        const uint8_t fails = (uint8_t)(is >> 16);
        if (fails == t->said[i]) continue;
        t->said[i] = fails;
        fprintf(to, "join: heat sensor %s failed: %s, last raw %u, the same for %.1f s (failure %u)\n", fpvos_heat_name(i), k_why[is >> 3 & 7u],
                (unsigned)(is >> 6 & 0x3ffu), 0.1 * (double)(is >> 32 & 0xffffu), fails);
        fflush(to);
    }
}

/* When the session ends */
static inline void fpvos_heat_told_end(struct fpvos_heat_told *t, FILE *to)
{
    fpvos_heat_told_failures(t, to);
    int any = 0;
    for (uint32_t i = 0u; i < FPVOS_HEAT_SENSORS; i++) any |= __atomic_load_n(&t->is[i], __ATOMIC_RELAXED) != 0u;
    if (!any) return; /* the radio never ran */
    fprintf(to, "join: heat sensors, longest without a change:");
    for (uint32_t i = 0u; i < FPVOS_HEAT_SENSORS; i++) {
        const uint64_t is = __atomic_load_n(&t->is[i], __ATOMIC_RELAXED);
        if (is) fprintf(to, " %s %.1f s", fpvos_heat_name(i), 0.1 * (double)(is >> 48));
        else fprintf(to, " %s no reading", fpvos_heat_name(i));
    }
    fprintf(to, "\n");
}

#endif /* FPVOS_HEAT_TOLD_H */
