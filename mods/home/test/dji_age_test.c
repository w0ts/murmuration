/* dji_age_test.c: what an old, cut off or impossible word about DJI's link is still good for (sdk/tg_dji.h). The same cases in Rust:
 * os/plugins/receivers/src/dji.rs, rust/home/src/link.rs. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>

#include "tg_dji.h"
#include "../preload/dji_say.h"

#define FREE "boot=abc\npid=5\nlinked=0\narmed=0\nlost=0\nlosses=2\nowes=0\nheard=1\nat=100000\n"
#define OLD  "boot=abc\npid=5\nlosses=2\nat=100000\n"
static int g_bad;
#define CHECK(ok, what) do { if (!(ok)) { printf("  WRONG: %s (line %d)\n", what, __LINE__); g_bad++; } } while (0)

static const char *at(const char *text, int64_t now) {
    static char b[512];
    snprintf(b, sizeof b, "%s", text);
    CHECK(tg_dji_weigh(b, now) == !strcmp(b, text) || !strcmp(b, text), "it says whether it is fresh");
    return b;
}

int main(void) {
    static const int64_t LIVES[] = { 99990, 100000, 102300, 107300, 110000 }, OVER[] = { 110001, 3600000, 98999, 0 };
    for (size_t i = 0; i < sizeof LIVES / sizeof *LIVES; i++) CHECK(!strcmp(at(FREE, LIVES[i]), FREE), "Home lives, or was slow for 5 s");
    for (size_t i = 0; i < sizeof OVER / sizeof *OVER; i++) CHECK(!strcmp(at(FREE, OVER[i]), OLD), "it hangs, was killed, or the time is from nowhere");
    static const char *const BAD[] = { "at=0\n", "at=-5\n", "at=\n", "at=x\n", "at=100000 \n", "at=100000", "ta=100000\n", "at=99999999999999999999\n" };
    for (size_t i = 0; i < sizeof BAD / sizeof *BAD; i++) {
        char text[128];
        snprintf(text, sizeof text, "pid=5\nlinked=0\nlost=0\n%s", BAD[i]);
        CHECK(!strstr(at(text, 100000), "linked"), BAD[i]);
    }
    static const char again[] = "boot=abc\npid=9\nlinked=-1\narmed=-1\nlost=0\nat=120000\n", flies[] = "linked=1\narmed=1\nlost=3\nowes=3\nat=100000\n";
    CHECK(!strcmp(at(again, 120100), again), "the next Home does not know yet, and says so");
    CHECK(!strcmp(at(flies, 500000), flies), "an old word still warns");
    CHECK(!strcmp(at("linked=01\narmed=-1\nlost=x\nowes=-1\n", 500000), "linked=01\n"), "and only that");
    CHECK(!strcmp(at("", 5), ""), "no file");
    for (size_t cut = 0; cut < sizeof FREE - 1; cut++) {
        char part[sizeof FREE];
        memcpy(part, FREE, cut);
        part[cut] = 0;
        const char *left = at(part, 100000);
        CHECK(!strstr(left, "linked=0") && !strstr(left, "armed=0") && !strstr(left, "lost=0") && !strstr(left, "aloft=") && !strstr(left, "owes=") && !strstr(left, "heard="), part);
    }
    char small[16] = "linked=0\n";
    CHECK(tg_dji_stamp(small, sizeof small, 123456) == -1 && !strcmp(small, "linked=0\n"), "no room for the time: the text stays, and is an old one");
    CHECK(!tg_dji_is_fresh(small, 123456), "without its time it is nobody's word");
    char fits[64] = "linked=0\n";
    CHECK(tg_dji_stamp(fits, sizeof fits, 123456) == 0 && tg_dji_is_fresh(fits, 123456) && !strcmp(fits, "linked=0\nat=123456\n"), "the last line");
    /* the longest that is ever said has room for its time, here and at the reader with the least room (Home: 255 bytes) */
    const int most = 2147483647;
    const dji_track t = { .linked = 1, .armed = -1, .lost = most, .losses = most, .unit = 1, .owes = most };
    char text[DJI_SAY_MOST];
    for (int type = 0; type < 256; type++) {
        dji_say(text, sizeof text, "01234567-0123-0123-0123-0123456789ab", 4194304, &t, type, 100, "d0123456789abcdef");
        CHECK(strstr(text, "\nid=d0123456789abcdef\n") && tg_dji_stamp(text, sizeof text, 9999999999LL) == 0 && strlen(text) < 255, dji_model(type));
    }
    if (!g_bad) puts("the age of DJI's state: ok");
    return g_bad != 0;
}
