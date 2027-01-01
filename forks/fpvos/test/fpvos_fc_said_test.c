/*
 * fpvos_fc_said_test.c: armed only by the flight controller's own word.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "fpvos_fc_said.h"

static fpvos_fc_said f;

/* MSP v1 in one packet of the air unit's MSP stream; `dir`: '>' an answer, '<' a question */
static void say(char dir, uint8_t func, const uint8_t *d, uint8_t n, int broken, uint64_t now) {
    uint8_t m[7 + 6 + 64 + 5] = { 0xfe, 0xa5, 0, 0, 0, 0, 2, '$', 'M', (uint8_t)dir };
    const size_t len = 7u + n; /* the type byte counts */
    assert(n <= 64);
    m[4] = (uint8_t)(len << 4), m[5] = (uint8_t)(len >> 4);
    m[10] = n, m[11] = func;
    memcpy(m + 12, d, n);
    uint8_t sum = n ^ func;
    for (int i = 0; i < n; i++) sum ^= d[i];
    m[12 + n] = (uint8_t)(sum + broken);
    fpvos_fc_said_bytes(&f, m, 18u + n, now);
}

static void status(uint8_t func, uint8_t flags, uint64_t now) {
    uint8_t d[11] = { 0 };
    d[6] = flags;
    say('>', func, d, sizeof d, 0, now);
}

int main(void) {
    const uint64_t t = 5000000u, old = FPVOS_DISARMED_OLD_US;
    const uint8_t batt[11] = { 4, 0, 0, 154 }, armed[11] = { 0, 0, 0, 0, 0, 0, 1 };

    fpvos_fc_said_new(&f);
    assert(fpvos_fc_said_armed(&f, 1, t) == -1);
    say('>', 130, batt, sizeof batt, 0, t); /* other answers are no word on it */
    assert(fpvos_fc_said_armed(&f, 1, t) == -1);
    say('>', 101, armed, sizeof armed, 1, t); /* damaged */
    say('<', 101, armed, sizeof armed, 0, t); /* the question */
    say('>', 101, armed, 9, 0, t);            /* too short to have the flags */
    assert(fpvos_fc_said_armed(&f, 1, t) == -1);

    status(101, 1, t);
    assert(fpvos_fc_said_armed(&f, 1, t) == 1);
    assert(fpvos_fc_said_armed(&f, 0, t) == -1);     /* no link: it may be anything by now */
    assert(fpvos_fc_said_armed(&f, 1, t - 1u) == 1); /* another thread's clock was read before */
    status(150, 0, t + 100u);
    assert(fpvos_fc_said_armed(&f, 1, t + 100u) == 0);

    /* before the first list another flag may be ARM: that is no word, and takes none back */
    fpvos_fc_said_new(&f);
    status(101, 8, t);
    assert(fpvos_fc_said_armed(&f, 1, t) == -1 && !fpvos_fc_says_disarmed(&f, t));
    status(101, 0, t);
    assert(fpvos_fc_said_armed(&f, 1, t) == 0);
    status(101, 8, t + 1u);
    assert(!fpvos_fc_says_disarmed_since(&f, t, t + 1u));

    /* it stands for three seconds, whatever else comes */
    status(101, 1, t);
    say('>', 130, batt, sizeof batt, 0, t + old - 1u);
    assert(fpvos_fc_said_armed(&f, 1, t + old - 1u) == 1 && fpvos_fc_said_armed(&f, 1, t + old) == -1);
    status(101, 0, t);
    assert(fpvos_fc_said_armed(&f, 1, t + old - 1u) == 0 && fpvos_fc_said_armed(&f, 1, t + old) == -1);

    /* the order that the flight controller says */
    const uint8_t late[3] = { 1, 2, 0 }, none[2] = { 1, 2 };
    say('>', 119, late, sizeof late, 0, t);
    /* One list may be damaged: two bytes that changed places pass its check. Until the next one says the same, either place counts as armed */
    status(101, 1, t);
    assert(fpvos_fc_said_armed(&f, 1, t) == 1);
    status(101, 4, t);
    assert(fpvos_fc_said_armed(&f, 1, t) == 1);
    status(101, 2, t);
    assert(fpvos_fc_said_armed(&f, 1, t) == 0);
    say('>', 119, late, sizeof late, 0, t);
    status(101, 1, t); /* ANGLE */
    assert(fpvos_fc_said_armed(&f, 1, t) == 0);
    status(101, 4, t);
    assert(fpvos_fc_said_armed(&f, 1, t) == 1);
    const uint8_t bad[3] = { 0, 2, 1 }; /* a damaged one between good ones */
    say('>', 119, bad, sizeof bad, 0, t);
    status(101, 4, t);
    assert(fpvos_fc_said_armed(&f, 1, t) == 1);
    say('>', 119, late, sizeof late, 0, t);
    status(101, 1, t);
    assert(fpvos_fc_said_armed(&f, 1, t) == 0);
    fpvos_fc_said_new(&f);
    assert(fpvos_fc_said_armed(&f, 1, t) == -1); /* the next link's has said nothing yet */
    say('>', 119, none, sizeof none, 0, t);
    status(101, 0, t);
    assert(fpvos_fc_said_armed(&f, 1, t) == -1);
    say('>', 119, none, sizeof none, 0, t);
    status(101, 1, t);
    assert(fpvos_fc_said_armed(&f, 1, t) == -1);

    printf("fpvos_fc_said_test: ok\n");
    return 0;
}
