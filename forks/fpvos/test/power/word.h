/*
 * word.h: for tests that have the receiver itself (service/fpvos_join.c included): the session's word, and which air unit is linked. Also RV_WORD_H.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_TEST_WORD_H
#define FPVOS_TEST_WORD_H

static volatile uint64_t g_test_held, g_test_linked;

/* What the session would write. unit 0: a word that is not valid */
static void rv_word(join_ctx *c, uint32_t unit, int mw, int mhz) {
    const fpvos_held_word w = { .valid = unit != 0u, .air = { (uint8_t)(unit >> 24), (uint8_t)(unit >> 16), (uint8_t)(unit >> 8), (uint8_t)unit }, .mw = mw, .mhz = mhz, .kept = FPVOS_KEPT_SAVED };
    g_test_held = fpvos_held_pack(&w);
    c->mine.session = 1;
    c->mine.words = (fpvos_keep_words){ .held = &g_test_held, .linked = &g_test_linked };
}

/* This unit is linked now: the next join_air(c, 1, ...) finds it */
static void rv_unit(join_ctx *c, uint32_t unit) {
    for (int i = 0; i < 4; i++) c->link.air[i] = (uint8_t)(unit >> (24 - 8 * i));
}

#endif /* FPVOS_TEST_WORD_H */
