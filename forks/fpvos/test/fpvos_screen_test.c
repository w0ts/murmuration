/*
 * fpvos_screen_test.c — who gets the screen, and what they are told.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "fpvos_screen.h"

static fpvos_screen S;
/* A look, and what comes of it. armed: or not known. works: giving it, or taking it, succeeds */
static const char *look(int away, int lend, int armed, int busy, int works) {
    const fpvos_screen_in in = { .away = away, .lend = lend, .disarmed = !armed, .busy = busy };
    const int to = fpvos_screen_step(&S, &in);
    if (to != S.has) fpvos_screen_done(&S, to, works);
    const char *w = fpvos_screen_word(&S);
    return w ? w : "";
}
#define IS(call, word, who) assert(!strcmp(call, word) && S.has == FPVOS_SCREEN_##who)

int main(void) {
    IS(look(0, 0, 0, 0, 1), "", OURS);
    IS(look(0, 1, 0, 0, 1), "lent", LENT);
    IS(look(0, 1, 0, 0, 1), "lent", LENT);
    IS(look(0, 0, 0, 0, 0), "lent", LENT); /* let go, and the plane is not free yet */
    IS(look(0, 0, 0, 0, 1), "", OURS);

    /* armed, or not known: not given, or taken back, and disarmed again it has to ask anew */
    IS(look(0, 1, 1, 0, 1), "kept", OURS);
    IS(look(0, 1, 0, 0, 1), "kept", OURS);
    IS(look(0, 0, 0, 0, 1), "", OURS);
    IS(look(0, 1, 0, 0, 1), "lent", LENT);
    IS(look(0, 1, 1, 0, 0), "kept", LENT); /* it hears it before it lets go of the plane */
    IS(look(0, 1, 0, 0, 0), "kept", LENT);
    IS(look(0, 1, 0, 0, 1), "kept", OURS);
    IS(look(0, 0, 0, 0, 1), "", OURS);

    /* DJI's camera view: armed or not, it is the pilot's own */
    IS(look(1, 0, 1, 0, 1), "away", AWAY);
    IS(look(1, 0, 1, 1, 1), "away", AWAY); /* a recording that begins meanwhile is of what the panel shows */
    IS(look(0, 0, 1, 0, 1), "", OURS);
    IS(look(1, 0, 0, 1, 1), "kept", OURS);
    IS(look(1, 0, 0, 0, 1), "kept", OURS);
    IS(look(0, 0, 0, 0, 1), "", OURS);

    /* it cannot be given */
    IS(look(1, 0, 0, 0, 0), "kept", OURS);
    IS(look(1, 0, 0, 0, 1), "kept", OURS);
    IS(look(0, 0, 0, 0, 1), "", OURS);

    /* both: one at a time, and the screen is ours in between, for the first one has to let go of the plane */
    IS(look(0, 1, 0, 0, 1), "lent", LENT);
    IS(look(1, 1, 0, 0, 1), "lent", LENT);
    IS(look(1, 0, 0, 0, 1), "kept", OURS);
    IS(look(0, 0, 0, 0, 1), "", OURS);
    IS(look(1, 1, 0, 0, 1), "away", AWAY);
    IS(look(1, 1, 0, 0, 1), "away", AWAY);
    IS(look(0, 1, 0, 0, 1), "kept", OURS);
    IS(look(0, 0, 0, 0, 1), "", OURS);
    IS(look(1, 0, 0, 0, 1), "away", AWAY);
    IS(look(0, 1, 0, 0, 0), "away", AWAY); /* let go, the plane is not free yet, and somebody else asks */
    IS(look(0, 1, 0, 0, 1), "", OURS);
    IS(look(0, 1, 0, 0, 1), "lent", LENT);
    IS(look(0, 0, 0, 0, 1), "", OURS);
    printf("fpvos_screen_test: ok\n");
    return 0;
}
