/*
 * fpvos_power_use.h: which power the receiver asks the air unit for. The session's word counts for the unit it names (fpvos_power_held.h), the
 * region's limit and what the pilot has lowered in the receiver's own menu while the session did not answer can only lower it.
 *
 * Pure logic with no I/O, for the receiver's thread.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_POWER_USE_H
#define FPVOS_POWER_USE_H

#include "fpvos_power_held.h"
#include "fpvos_region.h"

#define FPVOS_USE_WAIT_US 2000000u /* so long another air unit's power may take to come. The receiver looks once a second */
#define FPVOS_USE_OWN     32       /* so many air units lowered while one session hangs */

typedef struct {
    int      linked;
    uint8_t  air[4];
    uint64_t since_us; /* linked to it since, 0: to none yet */
    struct { uint8_t air[4]; int mw; } own[FPVOS_USE_OWN]; /* mW 0: free */
    int      rest;     /* no place for one more: for all, 0: none */
} fpvos_use;

/* air NULL: not linked. The same one again changes nothing, also after a loss: one that comes and goes would else never have waited long enough */
static inline void fpvos_use_link(fpvos_use *u, const uint8_t *air, uint64_t now_us) {
    if (air && (!u->since_us || memcmp(u->air, air, 4u) != 0)) {
        memcpy(u->air, air, 4u);
        u->since_us = now_us;
    }
    u->linked = air != NULL;
}

/* The pilot's own limit for this unit, 0: none */
static inline int fpvos_use_own(const fpvos_use *u, const uint8_t air[4]) {
    int mw = u->rest;
    for (int i = 0; i < FPVOS_USE_OWN; i++)
        if (u->own[i].mw && !memcmp(u->own[i].air, air, 4u) && (!mw || u->own[i].mw < mw)) mw = u->own[i].mw;
    return mw;
}

/* Lower, from now on, whatever the session says. Never higher than it was */
static inline void fpvos_use_lower(fpvos_use *u, const uint8_t air[4], int mw) {
    int at = -1;
    if (!fpvos_held_is_mw(mw)) mw = FPVOS_HELD_LEAST_MW;
    for (int i = 0; i < FPVOS_USE_OWN; i++) {
        if (u->own[i].mw && !memcmp(u->own[i].air, air, 4u)) {
            if (mw < u->own[i].mw) u->own[i].mw = mw;
            return;
        }
        if (!u->own[i].mw && at < 0) at = i;
    }
    if (at < 0) {
        if (!u->rest || mw < u->rest) u->rest = mw;
        return;
    }
    memcpy(u->own[at].air, air, 4u);
    u->own[at].mw = mw;
}

/* The session has said "taken" to the lower value of this unit: it has it in its word */
static inline void fpvos_use_taken(fpvos_use *u, const uint8_t air[4]) {
    for (int i = 0; i < FPVOS_USE_OWN; i++)
        if (!memcmp(u->own[i].air, air, 4u)) u->own[i].mw = 0;
}

/* The power to ask for now, 0: nothing is asked for. reports: what the unit says it has, 0: it has not said it */
static inline int fpvos_use_power(const fpvos_use *u, const fpvos_held_word *w, int reports, const fpvos_region *r, uint64_t now_us) {
    if (!u->linked) return 0;
    const int own = fpvos_use_own(u, u->air), word = fpvos_held_power(w, u->air);
    int mw = word;
    if (!word) { /* not the session's yet: what the unit has, within the limits, and then the least */
        if (now_us - u->since_us >= FPVOS_USE_WAIT_US) return FPVOS_HELD_LEAST_MW;
        if (!reports) return 0;
        mw = reports;
    }
    if (own && own < mw) mw = own;
    mw = fpvos_region_power(mw, r);
    return !word && mw >= reports ? 0 : mw;
}

#endif /* FPVOS_POWER_USE_H */
