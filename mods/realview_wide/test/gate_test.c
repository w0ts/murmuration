/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* cc -std=gnu11 -Wall -Wextra -I <tinkerglass>/device/sdk -o gate_test test/gate_test.c && ./gate_test <an empty folder> */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <sys/stat.h>

#include "../gate.h"

#define BOOT "b-1"

static char g_root[200];

static void put(const char *name, const char *text) {
    char path[400];
    snprintf(path, sizeof path, "%s/%s", g_root, name);
    const int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    assert(fd >= 0 && write(fd, text, strlen(text)) == (ssize_t)strlen(text));
    close(fd);
}

static void drop(const char *name) {
    char path[400];
    snprintf(path, sizeof path, "%s/%s", g_root, name);
    assert(unlink(path) == 0);
}

static void says(const char *text, int age) {
    char all[400];
    snprintf(all, sizeof all, "%s", text);
    assert(tg_dji_stamp(all, sizeof all, tg_dji_now_ms() - age) == 0);
    put("run/radio/dji", all);
}

static void folders(void) {
    static const char *const all[] = { "run", "run/radio", "run/fpvos", "run/open_ofdm", "run/twotoz_analog", "data", "data/analog" };
    for (size_t i = 0; i < sizeof all / sizeof *all; i++) {
        char path[400];
        snprintf(path, sizeof path, "%s/%s", g_root, all[i]);
        assert(mkdir(path, 0755) == 0);
    }
}

static void link_is_free_only_when_all_is_known(void) {
#define SAYS(rest) "boot=" BOOT "\npid=7\n" rest
    assert(gate_link(SAYS("linked=0\narmed=0\nlost=0\nowes=0\n"), BOOT, 7) == GATE_FREE);
    assert(gate_link(SAYS("linked=1\narmed=0\nlost=0\nowes=0\n"), BOOT, 7) == GATE_AIRCRAFT);
    assert(gate_link(SAYS("linked=0\narmed=1\nlost=1\nowes=0\n"), BOOT, 7) == GATE_AIRCRAFT);
    assert(gate_link(SAYS("linked=0\narmed=-1\nlost=2\naloft=2\nowes=2\n"), BOOT, 7) == GATE_LOST);
    assert(gate_link(SAYS("linked=0\narmed=1\nlost=2\naloft=2\nowes=2\n"), BOOT, 7) == GATE_AIRCRAFT);
    /* lost, and nobody knows of its motors: that locks nothing */
    assert(gate_link(SAYS("linked=0\narmed=-1\nlost=1\naloft=0\nlosses=1\nunit=0\nowes=1\ntype=126\naircraft=Mini 4 Pro\n"), BOOT, 7) == GATE_FREE);
    assert(gate_link(SAYS("linked=-1\narmed=-1\nlost=1\naloft=0\nowes=1\n"), BOOT, 7) == GATE_UNKNOWN);
    assert(gate_link(SAYS("linked=0\narmed=-1\nlost=0\nowes=0\n"), BOOT, 7) == GATE_UNKNOWN);
    assert(gate_link(SAYS("linked=-1\narmed=-1\nlost=0\nowes=0\n"), BOOT, 7) == GATE_UNKNOWN);
    assert(gate_link(SAYS("linked=0\n"), BOOT, 7) == GATE_UNKNOWN);
    assert(gate_link("", BOOT, 7) == GATE_UNKNOWN);
    /* of another user interface, none, another start of the goggles */
    assert(gate_link(SAYS("linked=0\narmed=0\nlost=0\nowes=0\n"), BOOT, 8) == GATE_UNKNOWN);
    assert(gate_link(SAYS("linked=0\narmed=0\nlost=0\nowes=0\n"), BOOT, 0) == GATE_UNKNOWN);
    assert(gate_link(SAYS("linked=0\narmed=0\nlost=0\nowes=0\n"), "b-2", 7) == GATE_UNKNOWN);
    assert(gate_link(SAYS("linked=0\narmed=0\nlost=0\nowes=0\n"), "", 7) == GATE_UNKNOWN);
}

static void files(void) {
    assert(gate_look(g_root, BOOT, 7) == GATE_UNKNOWN);
    static const char nobody[] = SAYS("linked=0\narmed=0\nlost=0\nowes=0\n");
    says(nobody, 11000);                    /* the user interface hangs */
    assert(gate_look(g_root, BOOT, 7) == GATE_UNKNOWN);
    says(SAYS("linked=1\narmed=0\nlost=0\nowes=0\n"), 11000);
    assert(gate_look(g_root, BOOT, 7) == GATE_AIRCRAFT);
    put("run/radio/dji", nobody);           /* without its time, or cut off */
    assert(gate_look(g_root, BOOT, 7) == GATE_UNKNOWN);
    says(nobody, 7300);                     /* slow for 5 s */
    assert(gate_look(g_root, BOOT, 7) == GATE_FREE);
    put("run/radio/flying", "1\n");
    assert(gate_look(g_root, BOOT, 7) == GATE_AIRCRAFT);
    drop("run/radio/flying");

    put("run/radio/want", "boot=" BOOT "\nseq=1\nsource=analog\nup=0\nchannel=R5\nmhz=5800\n");
    assert(gate_look(g_root, BOOT, 7) == GATE_RECEIVER);
    put("run/radio/want", "boot=" BOOT "\nseq=2\nsource=none\nup=0\nchannel=-\nmhz=0\n");
    assert(gate_look(g_root, BOOT, 7) == GATE_FREE);

    put("run/fpvos/view.lock", "");
    assert(gate_look(g_root, BOOT, 7) == GATE_FREE);
    char path[400];
    snprintf(path, sizeof path, "%s/run/fpvos/view.lock", g_root);
    const int fd = open(path, O_RDWR);
    assert(fd >= 0 && flock(fd, LOCK_EX) == 0);
    assert(gate_look(g_root, BOOT, 7) == GATE_RECEIVER);
    close(fd);
    assert(gate_look(g_root, BOOT, 7) == GATE_FREE);
}

static void view(void) {
    gate_view v = { 0 };
    assert(!gate_view_settled(&v, 0, 100000));          /* the first look knows nothing of before */
    assert(!gate_view_settled(&v, 0, 101000));
    assert(!gate_view_settled(&v, 1, 102000));
    assert(!gate_view_settled(&v, 0, 103000));
    assert(!gate_view_settled(&v, 0, 104000));
    assert(gate_view_settled(&v, 0, 105000));
    assert(!gate_view_settled(&v, 0, 200000));          /* nobody looked for long */
}

static void home_makes_way(void) {
    for (int why = GATE_FREE; why <= GATE_RECEIVER; why++) {
        assert(!gate_asks_home(0, why));
        assert(gate_asks_home(1, why) == (why == GATE_FREE || why == GATE_VIEW));
    }
}

static void words_fit(void) {
    for (int why = GATE_FREE; why <= GATE_RECEIVER; why++) assert(strlen(gate_says(why)) < 96);
}

int main(int argc, char **argv) {
    assert(argc == 2);
    snprintf(g_root, sizeof g_root, "%s", argv[1]);
    folders();
    link_is_free_only_when_all_is_known();
    files();
    view();
    home_makes_way();
    words_fit();
    puts("gate: ok");
    return 0;
}
