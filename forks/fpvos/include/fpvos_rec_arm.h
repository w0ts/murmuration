/*
 * fpvos_rec_arm.h — "Record on Arm", as fpvOS does it: the recording starts when the aircraft arms and stops 3 s after
 * it disarms, unless it arms again by then. A recording the pilot started or stopped with Record is left as it is.
 * A start that nothing came of is asked again while armed (kestrel-gnd ui/record_on_arm.hpp).
 *
 * Parts of this file are ported from kestrel-gnd, the receiver of fpvOS (https://github.com/gehee/kestrel-gnd):
 * ui/record_on_arm.hpp.
 * Copyright (C) 2026 gehee and the kestrel-gnd contributors.
 * Those parts are free software under the GNU General Public License, version 3, as published by the Free
 * Software Foundation, and come WITHOUT ANY WARRANTY; see LICENSES/GPL-3.0-only.txt. Changed for this mod
 * since 2026-12-29.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later AND GPL-3.0-only
 */
#ifndef FPVOS_REC_ARM_H
#define FPVOS_REC_ARM_H

#include <stdint.h>

#define FPVOS_REC_ARM_STOP_MS  3000 /* after disarming */
#define FPVOS_REC_ARM_START_MS 2000 /* a recorder that does not run by then refused */
#define FPVOS_REC_ARM_STARTS   4    /* the arming's start and its repeats */

typedef struct {
    int      armed, ours, seen; /* ours: started here; seen: and the recorder has run since */
    uint32_t started, disarmed; /* ms */
    int      starts;
} fpvos_rec_arm;

enum { FPVOS_REC_KEEP, FPVOS_REC_START, FPVOS_REC_STOP };

/* One round. `recording`: the recorder runs or is starting. `ms` may wrap. */
static inline int fpvos_rec_arm_step(fpvos_rec_arm *s, int armed, int recording, uint32_t ms) {
    const int rose = armed && !s->armed, fell = !armed && s->armed;
    s->armed = armed;
    if (fell) s->disarmed = ms;
    if (s->ours) {
        if (recording) s->seen = 1;
        else if (s->seen) s->ours = 0; /* stopped by hand */
        else if (ms - s->started >= FPVOS_REC_ARM_START_MS) {
            if (armed && s->starts < FPVOS_REC_ARM_STARTS) {
                s->starts++;
                s->started = ms;
                return FPVOS_REC_START;
            }
            s->ours = 0;
        }
    }
    if (rose && !s->ours && !recording) {
        s->ours = 1;
        s->seen = 0;
        s->started = ms;
        s->starts = 1;
        return FPVOS_REC_START;
    }
    /* asked again each round until the recorder has stopped */
    if (!armed && s->ours && ms - s->disarmed >= FPVOS_REC_ARM_STOP_MS) return FPVOS_REC_STOP;
    return FPVOS_REC_KEEP;
}

/* The pilot pressed Record: whatever runs or stops now is theirs */
static inline void fpvos_rec_arm_by_hand(fpvos_rec_arm *s) { s->ours = 0; }

/* The recorder said it runs and then that it cannot record. Soon after our start that is a start that failed, to be
 * asked again; later it is a recording that ended */
static inline void fpvos_rec_arm_failed(fpvos_rec_arm *s, uint32_t ms) {
    if (s->ours && ms - s->started < FPVOS_REC_ARM_START_MS) s->seen = 0;
}

#endif
