/* fpvos_power_use_test.c: which power the receiver asks for, through links, losses, hangs and regions. SPDX-License-Identifier: AGPL-3.0-or-later */
#define _GNU_SOURCE
#include "fpvos_power_use.h"

static int g_red, g_all;
#define IS(got, want) do { const int g_ = (got); g_all++; if (g_ != (want)) g_red++, printf("RED   line %d: %d, not %d\n", __LINE__, g_, want); } while (0)
static const uint8_t A[4] = { 10, 27, 44, 61 }, B[4] = { 2, 2, 2, 2 };
static fpvos_held_word word(const uint8_t *air, int mw) {
    fpvos_held_word w = { .valid = air != NULL, .mw = mw, .mhz = 20 };
    if (air) memcpy(w.air, air, 4u);
    return fpvos_held_unpack(fpvos_held_pack(&w));
}

int main(void) {
    const fpvos_region us = fpvos_region_of("US"), de = fpvos_region_of("DE");
    const fpvos_held_word a500 = word(A, 501), a25 = word(A, 25), none = word(NULL, 0);
    const uint64_t s = 1000000u;
    static fpvos_use u;
    IS(fpvos_use_power(&u, &a500, 501, &us, s), 0); /* not linked */
    fpvos_use_link(&u, A, s);
    IS(fpvos_use_power(&u, &a500, 0, &us, s), 501); /* its own: at once */
    IS(fpvos_use_power(&u, &a500, 25, &de, s), 25);
    fpvos_use_link(&u, NULL, 2 * s), fpvos_use_link(&u, A, 60 * s);
    IS(fpvos_use_power(&u, &a500, 501, &us, 60 * s), 501);
    fpvos_use_link(&u, B, 70 * s); /* another one: never with A's */
    IS(fpvos_use_power(&u, &a500, 0, &us, 70 * s), 0);
    IS(fpvos_use_power(&u, &a500, 201, &us, 71 * s), 0);
    IS(fpvos_use_power(&u, &a500, 4001, &us, 71 * s), 1001);
    IS(fpvos_use_power(&u, &a500, 201, &de, 71 * s), 25);
    fpvos_use_link(&u, B, 71 * s); /* seen again: the time goes on */
    IS(fpvos_use_power(&u, &a500, 201, &us, 72 * s - 1), 0);
    IS(fpvos_use_power(&u, &a500, 201, &us, 72 * s), 25);
    IS(fpvos_use_power(&u, &none, 201, &us, 72 * s), 25);
    fpvos_use_link(&u, NULL, 73 * s), fpvos_use_link(&u, B, 73 * s + 1); /* a link that comes and goes does not begin the wait again */
    IS(fpvos_use_power(&u, &none, 201, &us, 73 * s + 1), 25);
    /* lowered while the session hangs: for this unit only, never up, until it is "taken" */
    fpvos_use_link(&u, A, 80 * s);
    fpvos_use_lower(&u, A, 101), fpvos_use_lower(&u, A, 201);
    IS(fpvos_use_power(&u, &a500, 501, &us, 80 * s), 101);
    IS(fpvos_use_power(&u, &a25, 101, &us, 80 * s), 25);
    IS(fpvos_use_own(&u, B), 0);
    fpvos_use_lower(&u, B, 25);
    fpvos_use_taken(&u, B);
    IS(fpvos_use_own(&u, B), 0);
    IS(fpvos_use_power(&u, &a500, 501, &us, 80 * s), 101);
    fpvos_use_taken(&u, A);
    IS(fpvos_use_power(&u, &a500, 25, &us, 80 * s), 501);
    fpvos_use_lower(&u, B, 101);
    fpvos_use_link(&u, B, 90 * s); /* and it counts in the wait too */
    IS(fpvos_use_power(&u, &a500, 201, &us, 90 * s), 101);
    /* more than there is room for: then for all */
    for (int i = 0; i < FPVOS_USE_OWN + 1; i++) fpvos_use_lower(&u, (const uint8_t[4]){ 9, 9, 9, (uint8_t)i }, 201);
    fpvos_use_link(&u, A, 100 * s);
    IS(fpvos_use_power(&u, &a500, 501, &us, 100 * s), 201);
    printf("%d of %d red\n", g_red, g_all);
    return g_red != 0;
}
