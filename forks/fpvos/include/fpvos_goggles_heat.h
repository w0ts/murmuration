/*
 * fpvos_goggles_heat.h — How hot the goggles' own transmitter is, for the pilot, and the second stop.
 *
 * The radio core decides (fpvos_tx_pwr.h, fpvos_heat.h); here is what it said, from the telemetry of a slot: a warning
 * FPVOS_GH_AHEAD_C before the throttle, one at the throttle, one at the cut-off.
 *
 * The second stop is the main chip's own monitor, which neither the radio chip nor our program on it has a part in. It feels
 * another place of the goggles, so a cool main chip never says that the transmitter is cool: it can only stop.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_GOGGLES_HEAT_H
#define FPVOS_GOGGLES_HEAT_H

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#include "fpvos_air.h"
#include "fpvos_tx_pwr.h"

enum { FPVOS_GH_OK = 0, FPVOS_GH_WARM, FPVOS_GH_LOW, FPVOS_GH_HOT, FPVOS_GH_BLIND };

#define FPVOS_GH_AHEAD_C  5 /* a warning so much before the throttle, */
#define FPVOS_GH_BACK_C   5 /* which goes when it is so much below that */

typedef struct { int is, value; } fpvos_goggles_heat; /* FPVOS_GH_*; the C of the sensor nearest to its limit */

/* temps, flags: S2_FIQ_TXTEMP_OFF, S2_FIQ_TXFLAG_OFF. Returns the FPVOS_AIR_SAY_* that is to be said now, or FPVOS_AIR_SAY_NONE. */
static inline int fpvos_goggles_heat_step(fpvos_goggles_heat *h, uint32_t temps, uint32_t flags)
{
    if (!temps && !flags) return FPVOS_AIR_SAY_NONE; /* the radio core has said nothing yet */
    const int pa0 = (int8_t)(temps & 0xffu), pa1 = (int8_t)(temps >> 8 & 0xffu), die = (int16_t)(temps >> 16) / 10;
    const int pa = pa0 > pa1 ? pa0 : pa1, more = FPVOS_TX_TEMP_DIE_THROTTLE_D / 10 - FPVOS_TX_TEMP_PA_THROTTLE_C;
    const int top = pa > die - more ? pa : die - more; /* as if it were an amplifier's */
    const int was = h->is, warm = FPVOS_TX_TEMP_PA_THROTTLE_C - FPVOS_GH_AHEAD_C;
    h->value = pa > die - more ? pa : die;
    h->is = !(flags & 1u) ? FPVOS_GH_BLIND : (flags & 4u) ? FPVOS_GH_HOT : (flags & 2u) ? FPVOS_GH_LOW
          : top >= warm || (was != FPVOS_GH_OK && top >= warm - FPVOS_GH_BACK_C) ? FPVOS_GH_WARM : FPVOS_GH_OK;
    if (h->is <= was) return FPVOS_AIR_SAY_NONE; /* it gets better: the picture says so */
    return h->is == FPVOS_GH_BLIND ? FPVOS_AIR_SAY_OWN_BLIND : h->is == FPVOS_GH_HOT ? FPVOS_AIR_SAY_OWN_STOP
         : h->is == FPVOS_GH_LOW ? FPVOS_AIR_SAY_OWN_LOW : FPVOS_AIR_SAY_OWN_WARM;
}

static inline int fpvos_goggles_heat_stopped(const fpvos_goggles_heat *h) { return h->is >= FPVOS_GH_HOT; }

/* Whether the radio core has it cut off. For heat it holds that until all sensors are below the throttle; blind it does the same and does not say
 * whether it was hot before, so that counts as hot */
#define FPVOS_GH_CUT_OFF 4u
static inline int fpvos_goggles_cut_off(uint32_t flags) { return (flags & FPVOS_GH_CUT_OFF) != 0u; }

/* For the strip, as long as it lasts: FPVOS_AIR_SAY_*, and its words. 0: nothing to say */
static inline int fpvos_goggles_heat_say(const fpvos_goggles_heat *h)
{
    static const int say[] = { FPVOS_AIR_SAY_NONE, FPVOS_AIR_SAY_OWN_WARM, FPVOS_AIR_SAY_OWN_LOW, FPVOS_AIR_SAY_OWN_STOP, FPVOS_AIR_SAY_OWN_BLIND };
    return say[h->is];
}
static inline int fpvos_goggles_heat_text(const fpvos_goggles_heat *h, char *out, size_t cap)
{
    return h->is != FPVOS_GH_OK && fpvos_air_text(fpvos_goggles_heat_say(h), h->value, out, cap);
}

/* ---- the second stop ---- */

#define FPVOS_SOC_SENSORS   5
#define FPVOS_SOC_STOP_MC   95000 /* the limit the radio chip has (FPVOS_TX_TEMP_DIE_CUTOFF_D), */
#define FPVOS_SOC_START_MC  90000 /* and from where on it may again */
#define FPVOS_SOC_NONE      (-1000000)
#define FPVOS_SOC_LEAST_MC  (-40000) /* outside these it is no temperature, nor is a bare 0 */
#define FPVOS_SOC_MOST_MC   150000

static inline int fpvos_soc_number(const char *dir, const char *name, long *v)
{
    char path[200], text[32], *end;
    if (snprintf(path, sizeof path, "%s/%s", dir, name) >= (int)sizeof path) return 0;
    FILE *f = fopen(path, "re");
    if (!f) return 0;
    const int got = fgets(text, sizeof text, f) != NULL;
    fclose(f);
    if (!got) return 0;
    *v = strtol(text, &end, 0);
    return end != text;
}

/* The hottest place of the main chip in 0.001 C. FPVOS_SOC_NONE: not known, a monitor that is stopped keeps its last values. */
static inline long fpvos_soc_hottest(const char *dir)
{
    long v, most = FPVOS_SOC_NONE;
    if (!fpvos_soc_number(dir, "start", &v) || v == 0) return FPVOS_SOC_NONE;
    for (int i = 0; i < FPVOS_SOC_SENSORS; i++) {
        char name[16];
        snprintf(name, sizeof name, "temp%d", i);
        if (fpvos_soc_number(dir, name, &v) && v != 0 && v > FPVOS_SOC_LEAST_MC && v < FPVOS_SOC_MOST_MC && v > most) most = v;
    }
    return most;
}

/* Whether nothing may be sent for it. `sending`: it does now. "Not known" is no reason here: the radio core has its own sensors. */
static inline int fpvos_soc_stops(long hottest, int sending) { return hottest >= (sending ? FPVOS_SOC_STOP_MC : FPVOS_SOC_START_MC); }

#define FPVOS_SOC_WARN_MC   90000 /* the pilot is told */
#define FPVOS_SOC_CALM_MC   85000 /* and no more */
#define FPVOS_SOC_LOOKS     2     /* a second apart: one odd reading ends no flight */

typedef struct { int warm, over, value; } fpvos_soc_watch; /* value: C */

/* Once a second while sending. 1: the end. *say: what is to be said now, or FPVOS_AIR_SAY_NONE. */
static inline int fpvos_soc_step(fpvos_soc_watch *w, long hottest, int *say)
{
    const int was = w->warm;
    *say = FPVOS_AIR_SAY_NONE;
    w->over = fpvos_soc_stops(hottest, 1) ? w->over + 1 : 0;
    w->warm = hottest >= (was ? FPVOS_SOC_CALM_MC : FPVOS_SOC_WARN_MC);
    w->value = w->warm ? (int)(hottest / 1000) : 0;
    if (w->over >= FPVOS_SOC_LOOKS) *say = FPVOS_AIR_SAY_OWN_STOP;
    else if (w->warm && !was) *say = FPVOS_AIR_SAY_OWN_WARM;
    return w->over >= FPVOS_SOC_LOOKS;
}

/* For the receiver after one that ended for heat: the radio core begins without its memory of that, and would send again between the throttle and
 * the cut-off. `flags`: S2_FIQ_TXFLAG_OFF's. 1: not yet */
#define FPVOS_WAS_HOT_ENV "FPVOS_WAS_HOT"
static inline int fpvos_goggles_still_hot(int was, uint32_t flags) { return was && (flags & 6u) != 0u; }

#endif
