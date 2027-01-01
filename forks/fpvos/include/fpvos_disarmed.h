/*
 * fpvos_disarmed.h: is the air unit known to be disarmed? For what must not be done to one that may be flying: moving it to another channel
 * (join_place()), giving the screen away (join_screen_look()), pairing, another HUD (fpvos_join_front.h).
 *
 * Only the flight controller's own word says so (fpvos_fc_said.h). Not the air unit's low power: it goes there when it is hot, too, and without a word
 * of the flight controller's. And not a text on the OSD: a pilot's or a craft's name may be the same, and an old screen stays.
 *
 * Pure logic with no I/O or clock, for the host test.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_DISARMED_H
#define FPVOS_DISARMED_H

#include <stdint.h>

#include "ar8030_osd.h"
#include "fpvos_air.h"
#include "fpvos_rec.h"

#define FPVOS_DISARMED_OLD_US 3000000u /* it reports some times a second: without one for so long, the last says nothing any more */

typedef struct {
    uint32_t links, count;    /* the link it is about; the air unit's reports at the last look */
    uint64_t since, count_us; /* fpvos_armed()'s; when the last new report came, 0: none in this link */
    uint64_t hot_us;          /* fpvos_low_said()'s */
    uint64_t link_us;         /* when this link was first seen: a word from before may be of the last one */
} fpvos_armed_seen;

/* The reported low power as a word on arming: -1, none, while the air unit is so hot that it may have gone there by itself (fpvos_air.h: only disarmed,
 * but nothing here has seen that), and a while after that. *hot_us: when it last was, 0 at first */
static inline int fpvos_low_said(uint64_t *hot_us, int low_power, int temp_c, uint64_t now) {
    if (temp_c != AR8030_NO_TEMP && temp_c >= FPVOS_AIR_HOT_C) *hot_us = now;
    return low_power > 0 && *hot_us && now - *hot_us < FPVOS_DISARMED_OLD_US ? -1 : low_power;
}

/* One look. `fc`: the flight controller's own word, 1 armed, 0 disarmed, -1 none. 1 only when that says so; full power, where that means armed, still
 * contradicts it */
static inline int fpvos_disarmed(fpvos_armed_seen *g, int fc, uint32_t links, const ar8030_air_report *r, uint64_t now) {
    const uint32_t count = (uint32_t)r->count;
    if (links != g->links) *g = (fpvos_armed_seen){ .links = links, .count = count, .link_us = now };
    if (count != g->count) g->count = count, g->count_us = now;
    int low_power = r->low_power, low_setting = r->low_setting;
    if (!g->count_us || now - g->count_us > FPVOS_DISARMED_OLD_US) low_power = low_setting = -1;
    const int full = fpvos_armed(&g->since, low_power, low_setting, now) == FPVOS_ARMED_YES;
    return fc == 0 && !full && now - g->link_us >= FPVOS_DISARMED_OLD_US;
}

/* May the link be ended for pairing? With one that is known to be disarmed, or with none, unless the last one may be flying out there: it was not known
 * to be disarmed less than a minute ago. may_fly_us: when a link was last looked at that was not, 0: never */
#define FPVOS_MAY_FLY_US 60000000u
static inline int fpvos_pair_may(int linked, int disarmed, uint64_t may_fly_us, uint64_t now) {
    return linked ? disarmed : !may_fly_us || now - may_fly_us >= FPVOS_MAY_FLY_US;
}

#endif /* FPVOS_DISARMED_H */
