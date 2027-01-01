/*
 * fpvos_heat.h — A temperature sensor that is blind must not look cool: what is asked of the readings beyond
 * fpvos_thermal.h. All of it only ever keeps the transmitter off; the limits are those of fpvos_tx_pwr.h.
 *
 *   - in the bridge (ap_fpvos.c): each raw reading must be one a working sensor gives, and must move: when the others do, and now and then by itself
 *   - in the radio core (txdfe.c): new readings must have been seen to come before the first burst, not only a first one
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_HEAT_H
#define FPVOS_HEAT_H

#include <stdint.h>

#include "fpvos_thermal.h"

/* ---- The radio core's: were new readings seen to come? ---- */

#define FPVOS_HEAT_PROOF_TICKS 2u /* looks, 0.1 s apart, that all three sensors had something new at */

struct fpvos_heat_proof {
    uint32_t seq[3];
    uint8_t  ticks;
};

/* At each look of the 10 Hz monitor, and whenever the readings are no good (ok == 0): then it starts anew. */
static inline void fpvos_heat_proof_tick(struct fpvos_heat_proof *p, int ok, const uint32_t seq[3])
{
    uint32_t moved = 0u;
    for (uint32_t i = 0u; i < 3u; i++) {
        if (seq[i] != 0u && seq[i] != p->seq[i]) moved++;
        p->seq[i] = seq[i];
    }
    if (!ok) p->ticks = 0u;
    else if (moved == 3u && p->ticks < FPVOS_HEAT_PROOF_TICKS) p->ticks++;
}

static inline int fpvos_heat_proven(const struct fpvos_heat_proof *p) { return p->ticks >= FPVOS_HEAT_PROOF_TICKS; }

/* ---- The bridge's: does each sensor still feel anything? ---- */

#define FPVOS_HEAT_PA0      0u
#define FPVOS_HEAT_PA1      1u
#define FPVOS_HEAT_DIE      2u /* and the four after it: the chip's five */
#define FPVOS_HEAT_SENSORS  (FPVOS_HEAT_DIE + FPVOS_SARADC_TSEN_COUNT)
#define FPVOS_HEAT_TSEN4_GLOBAL 0x712001bcu /* the chip's fifth, raw, for the log: the box (struct fpvos_l1c_temp) has room for four. The last word
                                             * before it, behind struct fpvos_l1c_hop, which uses half of its place */
#define FPVOS_HEAT_MOVE_D10 80     /* another one has changed by 8 C, and this one's raw number not by one */
#define FPVOS_HEAT_STILL_MS 60000u /* its own raw number has not changed: a working one's noise does that within 10 s (9.2 s at most on a Goggles 3) */

struct fpvos_heat_look {
    uint32_t seen;                                        /* bit per sensor: has had a reading */
    uint32_t moved_ms[FPVOS_HEAT_SENSORS];                /* when each last changed */
    uint16_t raw[FPVOS_HEAT_SENSORS];
    int16_t  d10[FPVOS_HEAT_SENSORS];                     /* the same in 0.1 C */
    int16_t  was[FPVOS_HEAT_SENSORS][FPVOS_HEAT_SENSORS]; /* [i][j]: j's when i last changed */
    uint8_t  stuck[FPVOS_HEAT_SENSORS];                   /* until it changes */
};

/* A reading that a working sensor gives. Colder than the thermistor's table is an open wire, not a cold amplifier. */
static inline int fpvos_heat_pa_plausible(uint16_t raw) { return raw < 1005u && fpvos_ntc_raw_to_c(raw) != FPVOS_THERM_FAULT_PA_C; }
static inline int16_t fpvos_heat_die_d10(uint16_t raw) { return (int16_t)((650 - (int32_t)raw) * 10000 / 3376); }
static inline int fpvos_heat_die_plausible(uint16_t raw)
{
    const int16_t d10 = fpvos_heat_die_d10(raw);
    return raw != 0u && raw != 0x3ffu && d10 > -400 && d10 < 1400;
}

static inline void fpvos_heat_note(struct fpvos_heat_look *h, uint32_t i, uint16_t raw, int16_t d10, uint32_t now_ms)
{
    const uint32_t bit = 1u << i;
    if (!(h->seen & bit) || h->raw[i] != raw) {
        for (uint32_t j = 0u; j < FPVOS_HEAT_SENSORS; j++) {
            h->was[i][j] = h->d10[j];
            if (!(h->seen & bit)) h->was[j][i] = d10; /* its first: nobody has missed a change of it */
        }
        h->raw[i]      = raw;
        h->stuck[i]    = 0u;
        h->moved_ms[i] = now_ms;
        h->seen       |= bit;
    }
    h->d10[i] = d10;
    for (uint32_t k = 0u; k < FPVOS_HEAT_SENSORS; k++) {
        const int32_t by = (int32_t)d10 - h->was[k][i];
        if (k != i && (h->seen >> k & 1u) && (by >= FPVOS_HEAT_MOVE_D10 || by <= -FPVOS_HEAT_MOVE_D10)) h->stuck[k] = 1u;
    }
}

static inline int fpvos_heat_blind(const struct fpvos_heat_look *h, uint32_t i, uint32_t now_ms)
{
    return h->stuck[i] || (uint32_t)(now_ms - h->moved_ms[i]) >= FPVOS_HEAT_STILL_MS;
}

/* An amplifier's in C, or FPVOS_THERM_FAULT_PA_C */
static inline int16_t fpvos_heat_pa(struct fpvos_heat_look *h, uint32_t i, uint16_t raw, uint32_t now_ms)
{
    if (!fpvos_heat_pa_plausible(raw)) return (int16_t)FPVOS_THERM_FAULT_PA_C;
    const int16_t c = fpvos_ntc_raw_to_c(raw);
    fpvos_heat_note(h, i, raw, (int16_t)(c * 10), now_ms);
    return fpvos_heat_blind(h, i, now_ms) ? (int16_t)FPVOS_THERM_FAULT_PA_C : c;
}

/* The chip's in 0.1 C, or FPVOS_THERM_FAULT_DIE_D10: one bad sensor of the five would pull the mean down */
static inline int16_t fpvos_heat_die(struct fpvos_heat_look *h, const uint16_t raw[FPVOS_SARADC_TSEN_COUNT], uint32_t now_ms)
{
    int bad = 0;
    for (uint32_t i = 0u; i < FPVOS_SARADC_TSEN_COUNT; i++) {
        if (!fpvos_heat_die_plausible(raw[i])) bad = 1;
        else fpvos_heat_note(h, FPVOS_HEAT_DIE + i, raw[i], fpvos_heat_die_d10(raw[i]), now_ms);
    }
    for (uint32_t i = 0u; i < FPVOS_SARADC_TSEN_COUNT; i++) bad |= fpvos_heat_blind(h, FPVOS_HEAT_DIE + i, now_ms);
    return bad ? (int16_t)FPVOS_THERM_FAULT_DIE_D10 : fpvos_tsen_avg_d10(raw);
}

#endif /* FPVOS_HEAT_H */
