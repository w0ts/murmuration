/*
 * fpvos_air_set.h — the settings for the air unit's camera, encoder and rate choice: their names in mod.json, the values, the commands, and
 * which one is still to be sent.
 *
 * As with fpvOS's own receiver the air unit gets all of them. Each is sent once to each air unit, and again each time that starts: it says so with a number of its own
 * (`run`). It keeps most of them, but the cap of the bitrate, the longest exposure and the anti-flicker not. What it has is not known: kestrel-air
 * reports it only after the large configuration message (0x10), which would also overwrite what we have no setting for. So what was sent is
 * remembered (fpvos_told), also from one receiver to the next.
 *
 * Its power is another matter: fpvos_air.h.
 *
 * Pure logic with no I/O or clock, for the host test.
 *
 * Parts of this file are ported from kestrel-gnd, the receiver of fpvOS (https://github.com/gehee/kestrel-gnd):
 * the values and labels of system/air/encoder.hpp and system/air/camera.hpp.
 * Copyright (C) 2026 gehee and the kestrel-gnd contributors.
 * Those parts are free software under the GNU General Public License, version 3, as published by the Free
 * Software Foundation, and come WITHOUT ANY WARRANTY; see LICENSES/GPL-3.0-only.txt. Changed for this mod
 * since 2026-12-28.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later AND GPL-3.0-only
 */
#ifndef FPVOS_AIR_SET_H
#define FPVOS_AIR_SET_H

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "ar8030_osd.h"
#include "tg_fpvos_contract.h"

#define FPVOS_SET_NONE INT32_MIN /* nothing was sent */

/* (what is seen first is sent first) */
enum { FPVOS_SET_ROTATE, FPVOS_SET_SCENE, FPVOS_SET_EV, FPVOS_SET_WB, FPVOS_SET_SATURATION, FPVOS_SET_CONTRAST, FPVOS_SET_SHARPNESS,
       FPVOS_SET_DNR, FPVOS_SET_FOCUS, FPVOS_SET_EXPOSURE, FPVOS_SET_FLICKER, FPVOS_SET_KBPS, FPVOS_SET_STRATEGY, FPVOS_SETS };

typedef struct { const char *label; int32_t value; } fpvos_choice;

#define FPVOS_WB_KELVIN INT32_MAX /* the one "White balance temperature" says */

static const fpvos_choice k_fpvos_rotate[] = { { "Off", 0 }, { "180 degrees", 1 }, { NULL, 0 } };
static const fpvos_choice k_fpvos_scene[] = { { "Race", 0 }, { "Standard", 2 }, { NULL, 0 } };
static const fpvos_choice k_fpvos_ev[] = { { "-1.0", -10 }, { "-0.7", -7 }, { "-0.3", -3 }, { "0", 0 }, { "+0.3", 3 }, { "+0.7", 7 }, { "+1.0", 10 }, { NULL, 0 } };
static const fpvos_choice k_fpvos_wb[] = { { "Auto", 0 }, { "Temperature", FPVOS_WB_KELVIN }, { "Lock current", -1 }, { NULL, 0 } };
static const fpvos_choice k_fpvos_level[] = { { "Auto", 0 }, { "1", 1 }, { "2", 2 }, { "3", 3 }, { "4", 4 }, { "5", 5 }, { "6", 6 }, { "7", 7 }, { "8", 8 },
                                              { "9", 9 }, { "10", 10 }, { NULL, 0 } };
static const fpvos_choice k_fpvos_dnr[] = { { "Off", 0 }, { "Low", 2 }, { "Medium", 3 }, { "High", 4 }, { "Auto", 5 }, { NULL, 0 } };
static const fpvos_choice k_fpvos_focus[] = { { "Auto", 0 }, { "On", 1 }, { "Off", 2 }, { NULL, 0 } };
static const fpvos_choice k_fpvos_exposure[] = { { "No limit", 0 }, { "1 ms", 1000 }, { "2 ms", 2000 }, { "3 ms", 3000 }, { "4 ms", 4000 }, { "5 ms", 5000 },
                                                 { "6 ms", 6000 }, { "8 ms", 8000 }, { "10 ms", 10000 }, { NULL, 0 } };
static const fpvos_choice k_fpvos_flicker[] = { { "Off", 0 }, { "50 Hz", 50 }, { "60 Hz", 60 }, { NULL, 0 } };
static const fpvos_choice k_fpvos_kbps[] = { { "No limit", 0 }, { "6 Mbps", 6000 }, { "8 Mbps", 8000 }, { "10 Mbps", 10000 }, { "12 Mbps", 12000 },
                                             { "15 Mbps", 15000 }, { "18 Mbps", 18000 }, { "20 Mbps", 20000 }, { "22 Mbps", 22000 }, { "25 Mbps", 25000 },
                                             { "30 Mbps", 30000 }, { "35 Mbps", 35000 }, { "40 Mbps", 40000 }, { NULL, 0 } };
static const fpvos_choice k_fpvos_strategy[] = { { "Race", 0 }, { "Wing", 2 }, { NULL, 0 } };

/* By FPVOS_SET_*. `has`: what the air unit has to say it has; usual: the default */
static const struct {
    const char *key;
    uint8_t     cmd, len;
    uint32_t    has;
    int32_t     usual;
    const fpvos_choice *choices;
} k_fpvos_set[FPVOS_SETS] = {
    { TG_FPVOS_ROTATE_KEY,     0x06u, 4u, AR8030_CAM_ROTATE,    0, k_fpvos_rotate },
    { TG_FPVOS_SCENE_KEY,      0x01u, 4u, AR8030_CAM_SCENE,     0, k_fpvos_scene },
    { TG_FPVOS_EV_KEY,         0x02u, 4u, AR8030_CAM_EV,        0, k_fpvos_ev },
    { TG_FPVOS_WB_KEY,         0x05u, 4u, AR8030_CAM_WB,        0, k_fpvos_wb },
    { TG_FPVOS_SATURATION_KEY, 0x03u, 4u, AR8030_CAM_SAT,       0, k_fpvos_level },
    { TG_FPVOS_CONTRAST_KEY,   0x27u, 4u, AR8030_CAM_CONTRAST,  0, k_fpvos_level },
    { TG_FPVOS_SHARPNESS_KEY,  0x04u, 4u, AR8030_CAM_SHARPNESS, 0, k_fpvos_level },
    { TG_FPVOS_DNR_KEY,        0x1bu, 4u, AR8030_CAM_3DNR,      5, k_fpvos_dnr },
    { TG_FPVOS_FOCUS_KEY,      0x0eu, 2u, AR8030_CAM_FOCUS,     0, k_fpvos_focus },
    { TG_FPVOS_EXPOSURE_KEY,   0x43u, 4u, AR8030_AIR_MAXEXP,    0, k_fpvos_exposure },
    { TG_FPVOS_FLICKER_KEY,    0x45u, 1u, AR8030_AIR_FLICKER,   0, k_fpvos_flicker },
    { TG_FPVOS_KBPS_KEY,       0x40u, 4u, 0u,                   0, k_fpvos_kbps },
    { TG_FPVOS_STRATEGY_KEY,   0x25u, 1u, 0u,                   0, k_fpvos_strategy },
};

/* What the settings file has for one, up to its line's end */
static inline int32_t fpvos_choice_parse(const fpvos_choice *c, const char *s, int32_t other) {
    const size_t n = strcspn(s, "\r\n");
    for (; c->label; c++)
        if (strlen(c->label) == n && !memcmp(c->label, s, n)) return c->value;
    return other;
}

/* A setting's data as it is sent. Returns the length */
static inline unsigned fpvos_set_data(int id, int32_t value, uint8_t out[4]) {
    memset(out, 0, 4u);
    if (id == FPVOS_SET_FOCUS) out[1] = (uint8_t)value; /* channel 0: the live view */
    else for (unsigned i = 0; i < k_fpvos_set[id].len; i++) out[i] = (uint8_t)((uint32_t)value >> (8u * i));
    return k_fpvos_set[id].len;
}

/* What was sent, and to whom */
typedef struct {
    uint8_t  air[4];
    uint32_t run;
    int32_t  value[FPVOS_SETS]; /* FPVOS_SET_NONE: nothing */
} fpvos_told;

typedef struct {
    fpvos_told told;
    int      known;    /* the air unit has said what it is and has, since the link began */
    uint32_t infos;    /* so often it had, before that */
} fpvos_air_set;

static inline void fpvos_told_none(fpvos_told *t) {
    memset(t, 0, sizeof *t);
    for (int i = 0; i < FPVOS_SETS; i++) t->value[i] = FPVOS_SET_NONE;
}

/* As a line of text. Reading back anything else is as if nothing had been sent */
static inline int fpvos_told_text(const fpvos_told *t, char *out, size_t cap) {
    int n = snprintf(out, cap, "%02x%02x%02x%02x %x", t->air[0], t->air[1], t->air[2], t->air[3], (unsigned)t->run);
    for (int i = 0; i < FPVOS_SETS && n > 0 && (size_t)n < cap; i++) n += snprintf(out + n, cap - (size_t)n, " %d", (int)t->value[i]);
    return n > 0 && (size_t)n < cap ? 0 : -1;
}

static inline void fpvos_told_read(fpvos_told *t, const char *s) {
    unsigned a[4], run;
    int at = 0;
    fpvos_told_none(t);
    if (sscanf(s, "%2x%2x%2x%2x %x%n", &a[0], &a[1], &a[2], &a[3], &run, &at) != 5) return;
    fpvos_told r;
    for (int i = 0; i < 4; i++) r.air[i] = (uint8_t)a[i];
    r.run = run;
    s += at;
    for (int i = 0; i < FPVOS_SETS; i++) {
        char *end;
        r.value[i] = (int32_t)strtol(s, &end, 10);
        if (end == s) return;
        s = end;
    }
    *t = r;
}

/* Once a second, while no other command of this kind is on its way. want: the settings by FPVOS_SET_*.
 * Returns the one to send now, which counts as sent from then on; -1: none. After FPVOS_SET_ROTATE the video mode has to be sent
 * as well: the air unit stops its video, and turns the picture only when the camera starts anew. So not in flight. */
static inline int fpvos_air_set_step(fpvos_air_set *s, const int32_t want[FPVOS_SETS], const ar8030_air_report *r, const uint8_t air[4],
                                     int linked, int armed) {
    if (!linked) {
        s->known = 0;
        s->infos = r->infos;
        return -1;
    }
    if (!s->known || (r->run && r->run != s->told.run)) { /* (a short restart may pass without the link counting as gone) */
        if (!s->known && r->infos == s->infos) return -1;
        s->known = 1;
        const int other = memcmp(s->told.air, air, 4u) != 0;
        if (other || !r->run || r->run != s->told.run) { /* (one that does not say a number: at each link) */
            const int32_t turned = other ? FPVOS_SET_NONE : s->told.value[FPVOS_SET_ROTATE]; /* it has kept that, and it costs a second of video */
            fpvos_told_none(&s->told);
            s->told.value[FPVOS_SET_ROTATE] = turned;
        }
        memcpy(s->told.air, air, 4u);
        s->told.run = r->run;
    }
    for (int i = 0; i < FPVOS_SETS; i++) {
        if (want[i] == s->told.value[i] || (k_fpvos_set[i].has & ~r->has) || (i == FPVOS_SET_ROTATE && armed)) continue;
        if (i == FPVOS_SET_WB && want[i] == -1 && !(r->has & AR8030_CAM_WB_LOCK)) continue;
        s->told.value[i] = want[i];
        return i;
    }
    return -1;
}

#endif /* FPVOS_AIR_SET_H */
