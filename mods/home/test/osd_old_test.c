/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* osd_old.h: cc -Iradio test/osd_old_test.c && ./a.out */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>

#include "osd_old.h"

int main(void) {
    const int64_t t = 5000;
    assert(!osd_is_old(0, 1, 3000) && !osd_is_old(0, INT64_MAX, 3000));     /* none yet: nothing is old */
    static const int limits[] = { 3000, 5000, 10000 };
    for (int i = 0; i < 3; i++) assert(!osd_is_old(t, t, limits[i]) && !osd_is_old(t, t + limits[i], limits[i]) && !osd_is_old(t, t + limits[i] + 499, limits[i]) &&
                                       osd_is_old(t, t + limits[i] + 500, limits[i]) && osd_is_old(t, t + limits[i] + 600, limits[i]));
    assert(!osd_is_old(t, INT64_MAX, 0));                                   /* Off */
    assert(!osd_is_old(t, t - 1, 3000) && !osd_is_old(t, 0, 3000) && !osd_is_old(INT64_MAX, 1, 3000));  /* read before, or a clock that jumped back */
    assert(osd_is_old(t, INT64_MAX, 3000));                                 /* and one that jumped ahead */

    assert(osd_old_limit("timeout=off\n") == 0 && osd_old_limit("timeout=3\n") == 3000);
    assert(osd_old_limit("timeout=5\n") == 5000 && osd_old_limit("battery=off\ntimeout=10\nplace=top\n") == 10000 && osd_old_limit("a=b\n\ntimeout=5") == 5000);
    static const char *const broken[] = { "", "\n", "timeout=", "timeout=\n", "timeout=1\n", "timeout=2\n", "timeout=0\n", "timeout=-5\n", "timeout=2 \n", "timeout=100\n", "timeout=1000000000000000000000\n",
                                          "timeout=Off\n", "timeout\n", "timeout=of", "fpvos.timeout=off\n", "xtimeout=off\n", "battery=always\n", "\xff\xfetimeout=off\n" };
    for (size_t i = 0; i < sizeof broken / sizeof *broken; i++) assert(osd_old_limit(broken[i]) == OSD_OLD_MS);
    puts("osd_old ok");
    return 0;
}
