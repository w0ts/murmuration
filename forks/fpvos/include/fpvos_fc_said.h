/*
 * fpvos_fc_said.h: whether the aircraft is armed, by the flight controller's own word alone: its answer to the air unit's MSP_STATUS (101, or 150),
 * ten times a second with fpvOS on the air unit, which sends each answer on. Nothing is concluded from the text on its OSD or from the air unit's
 * power, and it does not need the fpvOS HUD. For another program (fpvos_readings.h).
 *
 * One thread gives it the bytes, any other may ask. Pure logic with no I/O or clock.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_FC_SAID_H
#define FPVOS_FC_SAID_H

#include "fpvos_disarmed.h"
#include "fpvos_ui_air.h"
#include "fpvos_ui_menu.h"

typedef struct {
    fpvos_ui_parser p;
    int      arm, next;     /* where ARM is among the flags, by two lists in a row, and by the last one alone. -1: it has none */
    uint8_t  lists, listed; /* fpvos_ui_fc's, looked at; 1: there was one in this link */
    uint64_t word;          /* __atomic: when it was said, us, and in the last bit whether it is armed. 0: not said */
} fpvos_fc_said;

/* Another link: what the last one said is of no use */
static inline void fpvos_fc_said_new(fpvos_fc_said *f) {
    fpvos_ui_air_init(&f->p);
    f->arm = f->next = 0;
    f->lists = f->listed = 0u;
    __atomic_store_n(&f->word, 0u, __ATOMIC_RELAXED);
}

/* Where ARM is among the flags. The flight controllers have it first; where one says its order (MSP_BOXIDS), that counts, once two lists in a row
 * agree: the check of a list misses two bytes that changed places */
static inline void fpvos_fc_said_list(fpvos_fc_said *f) {
    const fpvos_ui_fc *fc = &f->p.fc;
    if (fc->lists == f->lists) return;
    f->lists = fc->lists;
    f->listed = 1u;
    int at = -1;
    for (int i = 0; i < fc->n_boxes && at < 0; i++)
        if (fc->box[i] == 0u) at = i;
    if (at == f->next) f->arm = at;
    f->next = at;
}

/* 1: either place says armed, 0: neither, -1: there is none. Before the first list ARM may stand anywhere: then only no flag at all is "disarmed" */
static inline int fpvos_fc_said_flag(const fpvos_fc_said *f) {
    const uint32_t flags = f->p.fc.flags;
    if ((f->arm >= 0 && flags >> f->arm & 1u) || (f->next >= 0 && flags >> f->next & 1u)) return 1;
    return f->arm < 0 || f->next < 0 || (!f->listed && flags) ? -1 : 0;
}

/* A packet from the air unit, as ar8030_osd_push() takes it */
static inline void fpvos_fc_said_bytes(fpvos_fc_said *f, const uint8_t *data, size_t len, uint64_t now_us) {
    fpvos_ui_air_push(&f->p, data, len);
    fpvos_fc_said_list(f);
    const int said = (f->p.fc.heard & FPVOS_UI_FC_MODE) != 0u, armed = said ? fpvos_fc_said_flag(f) : -1;
    f->p.fc.heard = 0u;
    if (armed >= 0) __atomic_store_n(&f->word, now_us << 1 | (uint64_t)armed, __ATOMIC_RELAXED);
}

/* 1 armed, 0 disarmed, -1: no link, or it has not said so for three seconds */
static inline int fpvos_fc_said_armed(const fpvos_fc_said *f, int linked, uint64_t now_us) {
    const uint64_t word = __atomic_load_n(&f->word, __ATOMIC_RELAXED), at = word >> 1;
    if (!linked || !word || (now_us > at && now_us - at >= FPVOS_DISARMED_OLD_US)) return -1;
    return (int)(word & 1u);
}

/* Why it is not known to be disarmed, for the channel's row; under the lock of who gives it the bytes. A list that is missing or stands alone comes first:
 * any mode may look like "armed" then */
static inline int fpvos_fc_why(const fpvos_fc_said *f, uint64_t now_us) {
    if (!f->listed && f->p.fc.flags) return FPVOS_FC_NO_LIST;
    if (f->listed && f->arm != f->next) return FPVOS_FC_LIST_ONCE;
    if (f->listed && f->arm < 0) return FPVOS_FC_NO_ARM;
    const int armed = fpvos_fc_said_armed(f, 1, now_us);
    return armed > 0 ? FPVOS_FC_ARMED : armed < 0 ? FPVOS_FC_SILENT : FPVOS_FC_DISARMED;
}

/* For what must not be too late: it says right now that it is disarmed */
#define FPVOS_FC_NOW_US 300000u
static inline int fpvos_fc_says_disarmed(const fpvos_fc_said *f, uint64_t now_us) {
    const uint64_t word = __atomic_load_n(&f->word, __ATOMIC_RELAXED), at = word >> 1;
    return word && !(word & 1u) && (now_us <= at || now_us - at < FPVOS_FC_NOW_US);
}

/* ... and it has said so after `us`, so how often it speaks does not matter */
static inline int fpvos_fc_says_disarmed_since(const fpvos_fc_said *f, uint64_t us, uint64_t now_us) {
    return fpvos_fc_says_disarmed(f, now_us) && __atomic_load_n(&f->word, __ATOMIC_RELAXED) >> 1 > us;
}

#endif /* FPVOS_FC_SAID_H */
