/* back_every(): how many pictures are left out.  SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include "back.h"

static int bad;
static void is(int got, int want, const char *what) { if (got != want) { bad++; printf("BAD %s: %d, not %d\n", what, got, want); } }

int main(void) {
    is(back_every(15, 30, 240, 6), 1, "60 a second at a quarter");
    is(back_every(15, 60, 120, 6), 3, "long groups, a slower decoder");
    is(back_every(120, 1, 240, 6), 2, "each stands alone: more than the display shows");
    is(back_every(15, 216000, 240, 6), EVERY_MOST, "an hour without a key picture");
    is(back_every(15, 4e6, 1e-9, 1), EVERY_MOST, "a decoder that gives next to nothing");
    is(back_every(1e300 * 1e10, 30, 240, 6), EVERY_MOST, "without end");
    printf("every: %d bad\n", bad);
    return bad != 0;
}
