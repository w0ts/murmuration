/* Host driver for refused.h: the worker's rounds of 20 ms, and a display that refuses while the view is open. Prints "ok <checks>".
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>

#include "../refused.h"

static int checks;
#define CHECK(x) do { checks++; if (!(x)) { printf("line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

int main(void) {
    refused_t r = { 0, 0, 0, 0 };
    long now = 1000, done = 0;
    int asked = 0, said = 0;
    const long closes = now + 1210;             /* as on the goggles, 2026-12-30 */
    for (; !done; now += 20) {
        const int open = now < closes;
        if (refused_rests(&r, open, now)) continue;
        asked++;
        if (!open) done = now;
        else said += refused_is_new(&r, -1001, now);
    }
    CHECK(said == 1);                           /* was a line each round */
    CHECK(asked <= 8);
    CHECK(done - closes < 20);                  /* at once when it is closed */
    CHECK(r.since == 1000);
    CHECK(refused_is_new(&r, -5, now));         /* another reason */
    CHECK(!refused_rests(&r, 0, now));          /* without the view: each round, as before */
    CHECK(!refused_is_new(&r, -5, now + 20));

    refused_ends(&r);                           /* refused without a lease, then one is taken: the code is not new, and it is told */
    CHECK(refused_is_new(&r, -1001, now) && !refused_tells(&r, 0));
    CHECK(!refused_is_new(&r, -1001, now + 200) && refused_tells(&r, 1) == 1 && !refused_tells(&r, 1));
    CHECK(refused_tells(&r, 0) == -1 && refused_tells(&r, 1) == 1);     /* the view has closed, and is there again */
    refused_ends(&r);
    CHECK(!r.code && refused_tells(&r, 1) == 1);                        /* the next one */
    printf("ok %d\n", checks);
    return 0;
}
