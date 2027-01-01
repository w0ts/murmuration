/*
 * fpvos_power_ours.c: see fpvos_power_ours.h.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "fpvos_power_ours.h"

void fpvos_ours_begin(fpvos_ours *o, int session, const char *held, int mw, int mhz) {
    memset(o, 0, sizeof *o);
    (void)pthread_mutex_init(&o->mu, NULL);
    o->session = session;
    o->mw = fpvos_held_is_mw(mw) ? mw : 0;
    o->mhz = fpvos_held_is_mhz(mhz) ? mhz : FPVOS_HELD_LEAST_MHZ;
    if (session && (!held || fpvos_keep_open(&o->words, held) != 0)) printf("join: the session gives no power: %d mW\n", FPVOS_HELD_LEAST_MW);
}

void fpvos_ours_end(fpvos_ours *o) {
    fpvos_say_end(&o->power);
    fpvos_say_end(&o->width);
}

void fpvos_ours_link(fpvos_ours *o, const uint8_t *air, uint64_t now_us) {
    pthread_mutex_lock(&o->mu);
    fpvos_use_link(&o->use, air, now_us);
    fpvos_keep_linked(&o->words, air);
    pthread_mutex_unlock(&o->mu);
}

/* The bench: what it was given; without that the unit keeps its own, within the region's limit */
static int ours_bench(const fpvos_ours *o, int reports, const fpvos_region *r) {
    if (!o->use.linked) return 0;
    if (o->mw) return fpvos_region_power(o->mw, r);
    const int least = reports ? fpvos_region_power(reports, r) : 0;
    return least < reports ? least : 0;
}

int fpvos_ours_power(fpvos_ours *o, int reports, const fpvos_region *r, uint64_t now_us) {
    pthread_mutex_lock(&o->mu);
    const fpvos_held_word w = fpvos_keep_held(&o->words);
    const int mw = o->session ? fpvos_use_power(&o->use, &w, reports, r, now_us) : ours_bench(o, reports, r);
    pthread_mutex_unlock(&o->mu);
    return mw;
}

static int ours_width(const fpvos_ours *o) {
    if (!o->words.held) return o->mhz;
    const fpvos_held_word w = fpvos_keep_held(&o->words);
    return fpvos_held_width(&w);
}

int fpvos_ours_width(fpvos_ours *o) {
    pthread_mutex_lock(&o->mu);
    const int mhz = ours_width(o);
    pthread_mutex_unlock(&o->mu);
    return mhz;
}

/* What was lowered here for the linked unit and is not the session's yet, 0: nothing */
static int ours_own(const fpvos_ours *o) { return o->use.linked ? fpvos_use_own(&o->use, o->use.air) : 0; }

/* What counts for the linked unit before the region's limit, 0: not known */
static int ours_counts(const fpvos_ours *o) {
    if (!o->use.linked) return 0;
    const fpvos_held_word w = fpvos_keep_held(&o->words);
    const int own = ours_own(o), word = fpvos_held_power(&w, o->use.air);
    return own && (!word || own < word) ? own : word;
}

static void ours_say_power(fpvos_ours *o, int shown, int wanted, int64_t ms) {
    fpvos_ask a = { .what = FPVOS_ASK_POWER, .shown = shown, .wanted = wanted };
    memcpy(a.air, o->use.air, 4u);
    fpvos_say_begin(&o->power, &a, ms);
    o->power_ms = ms;
}

static void ours_step(fpvos_ours *o, int64_t ms) {
    if (fpvos_say_runs(&o->power)) {
        const int is = fpvos_say_step(&o->power, ms);
        if (is == FPVOS_SAY_TAKEN || is == FPVOS_SAY_SAVED || is == FPVOS_SAY_NOT_SAVED) fpvos_use_taken(&o->use, o->power.ask.air);
        o->power_ms = ms;
    }
    if (fpvos_say_runs(&o->width)) {
        (void)fpvos_say_step(&o->width, ms);
        o->width_ms = ms;
    }
    const int own = ours_own(o);
    if (own && !fpvos_say_runs(&o->power) && ms - o->power_ms >= FPVOS_OURS_AGAIN_MS) ours_say_power(o, own, own, ms);
}

static void ours_choose_power(fpvos_ours *o, int shown, int wanted, int64_t ms) {
    if (!o->session) {
        o->mw = wanted;
    } else if (!o->use.linked) {
        fpvos_say_end(&o->power);
        o->power = (fpvos_say){ .is = FPVOS_SAY_NO_UNIT };
        o->power_ms = ms;
    } else {
        const int counts = ours_counts(o);
        if (!counts || wanted < counts) fpvos_use_lower(&o->use, o->use.air, wanted);
        ours_say_power(o, shown, wanted, ms);
    }
}

static void ours_choose_width(fpvos_ours *o, int shown, int wanted, int64_t ms) {
    if (!o->session) {
        o->mhz = wanted;
        return;
    }
    const fpvos_ask a = { .what = FPVOS_ASK_WIDTH, .shown = shown, .wanted = wanted };
    fpvos_say_begin(&o->width, &a, ms);
    o->width_ms = ms;
}

void fpvos_ours_choose(fpvos_ours *o, int what, int shown, int wanted, uint64_t now_us) {
    const int64_t ms = (int64_t)(now_us / 1000u);
    pthread_mutex_lock(&o->mu);
    if (what == FPVOS_ASK_POWER && fpvos_held_is_mw(wanted)) ours_choose_power(o, fpvos_held_is_mw(shown) ? shown : wanted, wanted, ms);
    if (what == FPVOS_ASK_WIDTH && fpvos_held_is_mhz(wanted)) ours_choose_width(o, fpvos_held_is_mhz(shown) ? shown : wanted, wanted, ms);
    pthread_mutex_unlock(&o->mu);
}

void fpvos_ours_step(fpvos_ours *o, uint64_t now_us) {
    pthread_mutex_lock(&o->mu);
    ours_step(o, (int64_t)(now_us / 1000u));
    pthread_mutex_unlock(&o->mu);
}

/* What came of the last choice. That it was not taken is said for a while */
static const char *ours_came(const fpvos_say *s, int64_t at, int64_t ms) {
    const int passes = s->is == FPVOS_SAY_NOT_TAKEN || s->is == FPVOS_SAY_OTHER || s->is == FPVOS_SAY_NO_UNIT || s->is == FPVOS_SAY_NOBODY;
    return passes && ms - at >= FPVOS_OURS_SHOW_MS ? NULL : fpvos_say_text(s->is);
}

static const char *ours_power_is(const fpvos_ours *o, int64_t ms) {
    const fpvos_held_word w = fpvos_keep_held(&o->words);
    const fpvos_say *s = &o->power;
    if (ours_own(o)) return s->is == FPVOS_SAY_ASKED && s->ask.shown != s->ask.wanted ? "Saving" : "Not saved"; /* it counts, but only here */
    const int refused = s->is == FPVOS_SAY_NO_UNIT || s->is == FPVOS_SAY_OTHER || ((s->is == FPVOS_SAY_ASKED || s->is == FPVOS_SAY_NOT_TAKEN || s->is == FPVOS_SAY_NOBODY) && !memcmp(s->ask.air, o->use.air, 4u));
    const char *came = refused ? ours_came(s, o->power_ms, ms) : NULL;
    if (came || !o->use.linked || !fpvos_held_power(&w, o->use.air)) return came;
    return w.kept == FPVOS_KEPT_SAVING ? "Saving" : w.kept == FPVOS_KEPT_NOT ? "Not saved" : NULL;
}

void fpvos_ours_show(fpvos_ours *o, fpvos_ours_shown *s, uint64_t now_us) {
    const int64_t ms = (int64_t)(now_us / 1000u);
    pthread_mutex_lock(&o->mu);
    *s = (fpvos_ours_shown){ .mw = o->session ? ours_counts(o) : o->mw, .mhz = ours_width(o), .power_is = ours_power_is(o, ms), .width_is = ours_came(&o->width, o->width_ms, ms) };
    pthread_mutex_unlock(&o->mu);
}
