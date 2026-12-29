/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <string.h>
#include "levels.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

int main(void) {
    levels l = levels_parse("");
    CHECK(l.n == 0 && levels_at(&l, 5806).what == HEARD_NOT);
    l = levels_parse("5658 -96 0\n5695 -95 0\n5732 -97 0\n5769 -80 0\n5880 -66 0\n5806 -45 1\n5843 -94 0\n");
    CHECK(l.n == 7 && l.floor == -95);
    CHECK(levels_at(&l, 5806).what == HEARD_VIDEO && levels_at(&l, 5806).dbm == -45);
    CHECK(levels_at(&l, 5805).what == HEARD_VIDEO);          /* fpvOS CH 25 */
    CHECK(levels_at(&l, 5769).what == HEARD_WEAK && levels_at(&l, 5843).what == HEARD_FREE && levels_at(&l, 5880).what == HEARD_BUSY);
    CHECK(levels_at(&l, 5820).what == HEARD_NOT);
    l = levels_parse("5806\n5806 x 1\n99 -50 0\n5806 -500 0\n5806 -50 1 9\n5740 -60 0");
    CHECK(l.n == 1 && l.l[0].mhz == 5740);
    l = levels_parse("now 5806\n5806 -50 0\n");
    CHECK(l.n == 1 && levels_now(&l, 5805) && levels_now(&l, 5806) && !levels_now(&l, 5825));
    l = levels_parse("5806 -50 0\nnow x\n");
    CHECK(l.n == 1 && !levels_now(&l, 5806));
    CHECK(!l.say[0]);
    l = levels_parse("live analog\nsay Scan paused: weak picture\nnow 5806\n5806 -50 0\n");
    CHECK(l.n == 1 && l.now == 5806 && !strcmp(l.say, "Scan paused: weak picture") && !strcmp(l.live, "analog"));
    static char many[4000];
    int at = 0;
    for (int i = 0; i < LEVELS_MAX + 20; i++) at += snprintf(many + at, sizeof many - (size_t)at, "%d -90 0\n", 5500 + i);
    CHECK(levels_parse(many).n == LEVELS_MAX);
    printf("levels: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
