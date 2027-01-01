/*
 * fpvos_power_ours_test.c: the receiver's side of power and bandwidth (service/fpvos_power_ours.c, fpvos_power_say.c), against a session that this test
 * plays: one word in memory and a socket that answers, is silent, or is not there.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

#include "fpvos_power_ours.h"
#include "fpvos_session.h"

static char g_run[80];
int fpvos_run_file(char *out, size_t cap, const char *name) { const int n = snprintf(out, cap, "%s/%s", g_run, name); return n > 0 && (size_t)n < cap ? 0 : -1; }

static const uint8_t A[4] = { 0x0a, 0x1b, 0x2c, 0x3d }, B[4] = { 2, 2, 2, 2 };
static volatile uint64_t g_word, g_linked;
static fpvos_ours g_o;
static uint64_t g_us = 1000000u;
static int g_listen = -1, g_conn = -1;
static const fpvos_region k_wide = { 1000, 5725, 5850 }, k_low = { 25, 5725, 5850 };

int fpvos_keep_open(fpvos_keep_words *w, const char *arg) {
    if (strcmp(arg, "3,4") != 0) return -1;
    w->held = &g_word, w->linked = &g_linked;
    return 0;
}
fpvos_held_word fpvos_keep_held(const fpvos_keep_words *w) { return fpvos_held_unpack(w->held ? *w->held : 0u); }
void fpvos_keep_linked(const fpvos_keep_words *w, const uint8_t *air) { if (w->linked) *w->linked = air ? FPVOS_HELD_LINKED | fpvos_held_air(air) : 0u; }

static void word(const uint8_t air[4], int mw, int mhz, int kept) {
    fpvos_held_word w = { .valid = 1, .mw = mw, .mhz = mhz, .kept = kept };
    memcpy(w.air, air, 4u);
    g_word = fpvos_held_pack(&w);
}

static void session_up(void) {
    struct sockaddr_un at = { .sun_family = AF_UNIX };
    assert(fpvos_run_file(at.sun_path, sizeof at.sun_path, FPVOS_ASK_FILE) == 0);
    g_listen = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
    assert(g_listen >= 0 && bind(g_listen, (struct sockaddr *)&at, sizeof at) == 0 && listen(g_listen, 8) == 0);
}

static void session_gone(void) {
    char p[108];
    assert(fpvos_run_file(p, sizeof p, FPVOS_ASK_FILE) == 0 && unlink(p) == 0 && close(g_listen) == 0);
    g_listen = -1;
}

/* The next request there is, read by the session. 0: none */
static int asked(fpvos_ask *a) {
    char line[FPVOS_ASK_LINE];
    const int fd = g_listen < 0 ? -1 : accept4(g_listen, NULL, NULL, SOCK_CLOEXEC);
    if (fd < 0) return 0;
    if (g_conn >= 0) (void)close(g_conn);
    g_conn = fd;
    const ssize_t n = recv(fd, line, sizeof line - 1u, 0);
    assert(n > 0);
    line[n] = 0;
    assert(fpvos_ask_read(line, (size_t)n, a));
    return 1;
}
static void drain(void) { fpvos_ask a; while (asked(&a)) {} }
static void answer(const char *text) { assert(send(g_conn, text, strlen(text), MSG_NOSIGNAL) == (ssize_t)strlen(text)); }

static void after(int ms) { g_us += (uint64_t)ms * 1000u; fpvos_ours_step(&g_o, g_us); }
static int power(int reports) { return fpvos_ours_power(&g_o, reports, &k_wide, g_us); }
static void choose(int what, int shown, int wanted) { fpvos_ours_choose(&g_o, what, shown, wanted, g_us); }
static fpvos_ours_shown now(void) { fpvos_ours_shown s; fpvos_ours_show(&g_o, &s, g_us); return s; }
static int says(const char *is, const char *want) { return want ? is && !strcmp(is, want) : !is; }

static void begin(int mw) {
    fpvos_ours_end(&g_o);
    word(A, mw, 20, FPVOS_KEPT_SAVED);
    fpvos_ours_begin(&g_o, 1, "3,4", 0, 40);
    fpvos_ours_link(&g_o, A, g_us);
    drain();
}

/* Only the word counts, for the unit it names */
static void test_word(void) {
    begin(201);
    assert(g_linked == (FPVOS_HELD_LINKED | 0x0a1b2c3du) && power(25) == 201 && fpvos_ours_width(&g_o) == 20 && now().mw == 201 && now().mhz == 20);
    assert(fpvos_ours_power(&g_o, 25, &k_low, g_us) == 25);
    word(A, 101, 10, FPVOS_KEPT_NOT);
    assert(power(201) == 101 && fpvos_ours_width(&g_o) == 10 && says(now().power_is, "Not saved"));
    fpvos_ours_link(&g_o, B, g_us);
    assert(now().mw == 0 && says(now().power_is, NULL) && power(25) == 0);
    after(1000);
    assert(power(101) == 0);
    after(1000);
    assert(power(101) == 25);
    fpvos_ours_link(&g_o, NULL, g_us);
    assert(!g_linked && power(501) == 0 && now().mw == 0);
}

/* A lower one counts here at once, is said, and stays until the session has it */
static void test_lower(void) {
    fpvos_ask a;
    begin(201);
    choose(FPVOS_ASK_POWER, 201, 101);
    assert(power(201) == 101 && now().mw == 101 && says(now().power_is, "Saving"));
    assert(asked(&a) && a.what == FPVOS_ASK_POWER && !memcmp(a.air, A, 4u) && a.shown == 201 && a.wanted == 101);
    word(A, 101, 20, FPVOS_KEPT_SAVING);
    answer("1 taken\n");
    after(100);
    assert(power(201) == 101 && says(now().power_is, "Saving") && !fpvos_use_own(&g_o.use, A));
    word(A, 101, 20, FPVOS_KEPT_SAVED);
    answer("1 saved\n");
    after(100);
    assert(says(now().power_is, NULL) && !asked(&a));
    word(A, 501, 20, FPVOS_KEPT_SAVED); /* chosen higher elsewhere: nothing here holds it */
    assert(power(101) == 501);
}

/* The session hangs: the lower one counts, a higher one never does. It is said again until it is taken */
static void test_hangs(void) {
    fpvos_ask a;
    begin(501);
    choose(FPVOS_ASK_POWER, 501, 25);
    after(500);
    assert(power(501) == 25 && says(now().power_is, "Saving"));
    after(600);
    assert(power(501) == 25 && says(now().power_is, "Not saved") && now().mw == 25);
    choose(FPVOS_ASK_POWER, 25, 201);
    assert(power(501) == 25);
    after(1100);
    assert(power(501) == 25);
    drain();
    after(2000);
    assert(asked(&a) && a.shown == 25 && a.wanted == 25);
    word(A, 25, 20, FPVOS_KEPT_SAVED);
    answer("1 taken\n1 saved\n"); /* both at once */
    after(100);
    assert(!fpvos_use_own(&g_o.use, A) && power(25) == 25 && says(now().power_is, NULL));
    after(5000);
    assert(!asked(&a));
}

/* Two choices in a row: only the last one's answer counts. The session tells them apart by their numbers */
static void test_twice(void) {
    fpvos_ask a, b;
    begin(501);
    choose(FPVOS_ASK_POWER, 501, 201);
    choose(FPVOS_ASK_POWER, 201, 101);
    assert(asked(&a) && a.wanted == 201);
    (void)send(g_conn, "1 taken\n", 8u, MSG_NOSIGNAL);
    after(50);
    assert(power(501) == 101 && fpvos_use_own(&g_o.use, A) == 101);
    assert(asked(&b) && b.wanted == 101 && b.number > a.number && b.asker == a.asker);
    word(A, 101, 20, FPVOS_KEPT_SAVED);
    answer("1 taken\n");
    after(50);
    assert(!fpvos_use_own(&g_o.use, A) && power(501) == 101);
}

/* The link went to another air unit while a lower one was not taken: it is still the first one's, and is said when that is linked again */
static void test_other_unit(void) {
    fpvos_ask a;
    begin(501);
    choose(FPVOS_ASK_POWER, 501, 25);
    drain();
    fpvos_ours_link(&g_o, B, g_us);
    word(B, 201, 20, FPVOS_KEPT_SAVED);
    after(3000);
    after(3000);
    assert(power(25) == 201 && says(now().power_is, NULL) && !asked(&a));
    fpvos_ours_link(&g_o, A, g_us);
    word(A, 501, 20, FPVOS_KEPT_SAVED);
    assert(power(501) == 25);
    after(3000);
    assert(asked(&a) && !memcmp(a.air, A, 4u) && a.wanted == 25);
}

/* A higher one waits for the session */
static void test_higher(void) {
    fpvos_ask a;
    begin(25);
    choose(FPVOS_ASK_POWER, 25, 201);
    assert(power(25) == 25 && now().mw == 25 && asked(&a) && a.shown == 25 && a.wanted == 201);
    answer("1 refused changed\n");
    after(50);
    assert(power(25) == 25 && says(now().power_is, "Not accepted by fpvOS"));
    after(FPVOS_OURS_SHOW_MS);
    assert(says(now().power_is, NULL));
    choose(FPVOS_ASK_POWER, 25, 201);
    assert(asked(&a));
    word(A, 201, 20, FPVOS_KEPT_SAVING);
    answer("1 taken\n");
    after(50);
    assert(power(25) == 201);
    choose(FPVOS_ASK_POWER, 201, 501);
    assert(asked(&a));
    answer("1 refused other\n");
    after(50);
    assert(says(now().power_is, "Changed meanwhile"));
    choose(FPVOS_ASK_POWER, 201, 200000); /* no such level */
    assert(!asked(&a) && power(25) == 201);
    choose(FPVOS_ASK_POWER, 201, 501);
    assert(asked(&a) && close(g_conn) == 0); /* the session ends */
    g_conn = -1;
    after(50);
    assert(power(25) == 201 && says(now().power_is, "Not accepted by fpvOS"));
    fpvos_ours_link(&g_o, NULL, g_us);
    choose(FPVOS_ASK_POWER, 201, 25);
    assert(!asked(&a) && says(now().power_is, "No VTX linked"));
}

static void test_width(void) {
    fpvos_ask a;
    begin(25);
    choose(FPVOS_ASK_WIDTH, 20, 40);
    assert(fpvos_ours_width(&g_o) == 20 && asked(&a) && a.what == FPVOS_ASK_WIDTH && a.shown == 20 && a.wanted == 40 && says(now().width_is, "Saving"));
    word(A, 25, 40, FPVOS_KEPT_SAVED);
    answer("1 taken\n");
    after(50);
    assert(fpvos_ours_width(&g_o) == 40);
    answer("1 notsaved\n");
    after(50);
    assert(says(now().width_is, "Not saved") && says(now().power_is, NULL));
    choose(FPVOS_ASK_WIDTH, 40, 30);
    assert(!asked(&a));
}

/* No memory of the session's: the least power, and the width it was started with. The bench: what it was given, and the power left alone without that */
static void test_without(void) {
    fpvos_ours_begin(&g_o, 1, NULL, 501, 40);
    fpvos_ours_link(&g_o, A, g_us);
    g_us += FPVOS_USE_WAIT_US;
    assert(power(501) == 25 && fpvos_ours_width(&g_o) == 40);
    fpvos_ours_begin(&g_o, 0, NULL, 0, 20);
    fpvos_ours_link(&g_o, A, g_us);
    assert(power(501) == 0 && fpvos_ours_width(&g_o) == 20);
    assert(fpvos_ours_power(&g_o, 501, &k_low, g_us) == 25 && fpvos_ours_power(&g_o, 25, &k_low, g_us) == 0 && fpvos_ours_power(&g_o, 0, &k_low, g_us) == 0);
    fpvos_ours_begin(&g_o, 0, NULL, 201, 20);
    assert(power(501) == 0); /* not linked */
    fpvos_ours_link(&g_o, A, g_us);
    assert(power(501) == 201 && fpvos_ours_power(&g_o, 501, &k_low, g_us) == 25);
}

int main(void) {
    const char *tmp = getenv("TMPDIR");
    assert(snprintf(g_run, sizeof g_run, "%s/ours_XXXXXX", tmp ? tmp : "/tmp") < (int)sizeof g_run && mkdtemp(g_run));
    session_up();
    test_word();
    test_lower();
    test_hangs();
    test_twice();
    test_other_unit();
    test_higher();
    test_width();
    session_gone();
    begin(501); /* nobody there */
    choose(FPVOS_ASK_POWER, 501, 25);
    assert(power(501) == 25 && says(now().power_is, "Not saved"));
    choose(FPVOS_ASK_WIDTH, 20, 10);
    assert(says(now().width_is, "fpvOS off"));
    test_without();
    assert(rmdir(g_run) == 0);
    printf("fpvos_power_ours_test: OK\n");
    return 0;
}
