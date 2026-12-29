/* Host driver for display.c's life_poll, which hung_file.test.ts cuts out of it (LIFE_POLL). A made-up clock, a real popup file.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "tg_life.h"
#include "tg_popup.h"

#define TG_LOG(h, level, ...) ((void)0)
#define TG_SCREEN_W 1920
#define TG_SCREEN_H 1080
#define HUNG_ENDS_MS 3000
static char g_pop[256];
static int g_home_card, g_home_due, g_has_home;
static long g_now = 1000;
static long mono_ms(void) { return g_now; }
static volatile int g_hidden_now;
static int g_flight = 1;                        /* then 1.5 s of silence are enough, on a Mac too */
static int life_flight(void) { return g_flight; }
static int hung_again(void) { return 0; }
static void ask_menu(const char *line, const char *what) { (void)line; (void)what; }

#include LIFE_POLL

static int fd;
static void card(void) {
    const tg_popup_hdr h = { .magic = TG_POPUP_MAGIC, .w = 8, .h = 8, .seq = 1 };
    const tg_life l = { .magic = TG_LIFE_MAGIC, .beat = 1, .start = 1, .pid = getpid() };
    fd = open(g_pop, O_RDWR | O_CREAT | O_EXCL, 0600);
    assert(fd >= 0 && pwrite(fd, &h, sizeof h, 0) == (ssize_t)sizeof h);
    assert(pwrite(fd, &l, sizeof l, (off_t)tg_popup_life_at(8, 8)) == (ssize_t)sizeof l);
}
/* what the drawing thread (1) or the second one (LIFE_DRAWN + 1) counts */
static void count(uint32_t by) {
    tg_life l;
    const off_t at = (off_t)tg_popup_life_at(8, 8);
    assert(pread(fd, &l, sizeof l, at) == (ssize_t)sizeof l);
    l.beat += by;
    assert(pwrite(fd, &l, sizeof l, at) == (ssize_t)sizeof l);
}
static int rounds(int n, int held) {
    int gone = 0;
    for (; n > 0; n--) { g_now += 20; gone = life_poll(held); }
    return gone;
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    snprintf(g_pop, sizeof g_pop, "%s/popup", argv[1]);
    /* it has the popup and never draws */
    printf("empty %d", rounds(70, 1));
    printf(" %d", rounds(10, 1));
    printf(" let go %d", rounds(1, 0));
    g_flight = 0;
    printf(" nobody there %d", rounds(240, 1));
    printf(" %d\n", rounds(20, 1));
    g_flight = 1;
    card();
    printf("fresh %d\n", rounds(10, 1));
    printf("hung %d\n", rounds(100, 1));
    assert(ftruncate(fd, 0) == 0);
    printf("emptied %d\n", rounds(100, 1));
    assert(unlink(g_pop) == 0 && close(fd) == 0);
    printf("closed %d\n", rounds(1, 0));
    card();
    printf("next %d\n", rounds(10, 1));
    assert(ftruncate(fd, (off_t)tg_popup_life_at(8, 8)) == 0);
    printf("older %d\n", rounds(100, 1));          /* one without a sign of life is never judged */
    assert(unlink(g_pop) == 0 && close(fd) == 0);
    rounds(1, 0);

    g_flight = 0;
    card();
    printf("no flight %d", rounds(200, 1));
    printf(" %d", rounds(60, 1));
    count(1);
    printf(" goes on %d\n", rounds(1, 1));
    int gone = 0, n = 0;
    while (!gone && n < 1000) { if (n++ % 12 == 0) count(LIFE_DRAWN + 1); gone = rounds(1, 1); }
    printf("busy, only the second counts: %s\n", n * 20 >= 9900 && n * 20 <= 10100 ? "10 s" : "wrong");
    count(1);
    rounds(1, 1);
    g_flight = 1;
    for (n = gone = 0; !gone && n < 1000; n++) { if (n % 12 == 0) count(LIFE_DRAWN + 1); gone = rounds(1, 1); }
    printf("in flight: %s\n", n * 20 >= 1480 && n * 20 <= 1600 ? "1.5 s" : "wrong");
    return 0;
}
