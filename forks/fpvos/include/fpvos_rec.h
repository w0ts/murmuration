/*
 * fpvos_rec.h — recording by itself: is the aircraft armed? What the goggles' recorder does about it: fpvos_rec_arm.h.
 *
 * Pure logic with no I/O or clock, for the host test.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_REC_H
#define FPVOS_REC_H

#include <stdint.h>

/* also on the wire to the preload, where only NO and YES change anything. LOST: nothing was said yet */
enum { FPVOS_ARMED_LOST = -1, FPVOS_ARMED_NO = 0, FPVOS_ARMED_YES = 1, FPVOS_ARMED_UNTOLD = 2 };
#define FPVOS_ARMED_SETTLE_US 1000000u  /* the setting comes in another report than the power: that one may still be the old one */

/* fpvos_view: the air unit does not say it, but it leaves low power when its flight controller is armed, if it is set to
 * (ar8030_air_report). `since`: when that setting was first seen, 0 at first. */
static inline int fpvos_armed(uint64_t *since, int low_power, int low_setting, uint64_t now) {
    if (low_setting != 1) *since = 0;
    else if (!*since) *since = now;
    if (!*since || now - *since < FPVOS_ARMED_SETTLE_US || low_power < 0) return FPVOS_ARMED_UNTOLD;
    return low_power ? FPVOS_ARMED_NO : FPVOS_ARMED_YES;
}

#endif
