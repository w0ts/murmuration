/*
 * fpvos_join_heat.h: what the goggles' own heat (include/fpvos_goggles_heat.h) changes in the receiver, all in one place. Part of fpvos_join.c,
 * which includes it once behind its join_ctx and has only the calls. The radio core stops by itself; here the pilot is told, the main chip's
 * monitor can stop too, and the next receiver learns of it.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_JOIN_HEAT_H
#define FPVOS_JOIN_HEAT_H

#include "tg_contract.h"

#ifndef FPVOS_SOC_DIR
#define FPVOS_SOC_DIR TG_PATH_SOC_MONITOR
#endif

/* What the last slot said of our transmitter: tx_tlm_w[2] its temperatures, [3] its flags */
static uint32_t join_own_temps(const join_ctx *c) { return __atomic_load_n(&c->tx_tlm_w[2], __ATOMIC_RELAXED); }
static uint32_t join_own_flags(const join_ctx *c) { return __atomic_load_n(&c->tx_tlm_w[3], __ATOMIC_RELAXED); }

/* What each slot says of the sensors themselves (fpvos_heat_log.h) */
static void join_heat_slot(join_ctx *c, const uint8_t *slot) {
    uint32_t w[2];
    memcpy(w, slot + S2_FIQ_HEAT_OFF, sizeof w);
    fpvos_heat_told_take(&c->heat_told, w);
}

/* The second stop: the main chip's monitor */
static long join_soc_look(join_ctx *c) {
    const long hottest = fpvos_soc_hottest(FPVOS_SOC_DIR);
    if (hottest == FPVOS_SOC_NONE && !c->soc_told++) printf("join: the main chip's temperature cannot be read: no second stop\n");
    return hottest;
}

/* Before the radio is given any power, at every start of it. 1: not now, and c->end says why */
static int join_heat_refuses(join_ctx *c) {
    const long hottest = join_soc_look(c);
    if (!fpvos_soc_stops(hottest, 0)) return 0;
    printf("join: the goggles' main chip has %.1f C: no transmitting\n", 1e-3 * (double)hottest);
    c->end = FPVOS_END_HOT;
    return 1;
}

/* And after it was: `reject` and `flags` are the radio core's. After a cut-off nothing is sent before all sensors are below the throttle: the radio
 * core that was loaded anew does not know of it */
static int join_heat_refused(join_ctx *c, uint32_t reject, uint32_t flags, uint32_t temps) {
    if (reject) {
        if (reject == FPVOS_TX_REJ_THERMAL_TRIP) c->end = (flags & 1u) ? FPVOS_END_HOT : FPVOS_END_BLIND;
        return 1;
    }
    if (!fpvos_goggles_still_hot(c->was_hot || fpvos_was_hot(), flags)) return 0;
    printf("join: still too hot to transmit again (temps 0x%08x)\n", temps);
    c->end = FPVOS_END_HOT;
    return 1;
}

/* Once a second while transmitting: what the pilot is told. 1: the end */
static int join_own_heat(join_ctx *c) {
    const uint32_t temps = join_own_temps(c), flags = join_own_flags(c);
    int say = fpvos_goggles_heat_step(&c->own, temps, flags);
    if (say != FPVOS_AIR_SAY_NONE) {
        char text[64];
        (void)fpvos_air_text(say, c->own.value, text, sizeof text);
        printf("join: %s (temps 0x%08x flags 0x%08x)\n", text, temps, flags);
        (void)fpvos_osd_link_say(&c->osd, say, c->own.value);
    }
    /* Noted at once: a crash asks nobody. It sends again: that is below the throttle, so there is nothing to tell any more */
    const int cut = fpvos_goggles_cut_off(flags);
    if (cut != c->own_cut && (cut || (flags & 1u))) {
        c->own_cut = c->was_hot = cut;
        (void)fpvos_hot_note(cut);
    }
    const int end = fpvos_soc_step(&c->soc, join_soc_look(c), &say);
    if (say != FPVOS_AIR_SAY_NONE) {
        printf("join: the goggles' main chip has %d C%s\n", c->soc.value, end ? ": no transmitting" : "");
        (void)fpvos_osd_link_say(&c->osd, say, c->soc.value);
    }
    const int lasts = fpvos_goggles_heat_say(&c->own), own = lasts != FPVOS_AIR_SAY_NONE, value = own ? c->own.value : c->soc.value;
    const uint32_t what = own ? (uint32_t)lasts : c->soc.warm ? (uint32_t)FPVOS_AIR_SAY_OWN_WARM : 0u;
    __atomic_store_n(&c->own_say, what ? what << 16 | ((uint32_t)value & 0xffffu) : 0u, __ATOMIC_RELAXED);
    return end;
}

/* Why the air unit went away: it got no replies, if the radio core had stopped them. Else `why` */
static int join_heat_lost(const join_ctx *c, int why) {
    if (!c->live_tx) return why;
    return c->own.is == FPVOS_GH_BLIND ? FPVOS_END_BLIND : c->own.is == FPVOS_GH_HOT ? FPVOS_END_HOT : why;
}

/* A link ended while it was cut off, for whatever reason: the next radio core knows nothing of it, so it is noted. Most endings keep their own
 * reason, but a link that is lost and a missing mode would say that it had cooled down */
static void join_heat_end(join_ctx *c) {
    const uint32_t flags = join_own_flags(c);
    if (!c->live_tx || (c->end != FPVOS_END_HOT && !fpvos_goggles_cut_off(flags))) return;
    c->was_hot = c->own_cut = 1;
    const int noted = fpvos_hot_note(1) == 0;
    if (c->end == FPVOS_END_HOT || (noted && c->end != FPVOS_END_LOST && c->end != FPVOS_END_NO_MODE)) return;
    c->end = !noted || (flags & 1u) ? FPVOS_END_HOT : FPVOS_END_BLIND;
}

#endif /* FPVOS_JOIN_HEAT_H */
