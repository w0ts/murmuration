/* Does the updater check or update a chip? Read from a log like the updater's (src/chips.h). test/run.sh runs it.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#undef NDEBUG
#include <assert.h>

#include "chips.h"
#include "policy.h"

#define SAID "12-29 16:06:45.327  1010  2333 I DUSS63  : [set_compatible_status  :311]:compatible status change from "

static char log_path[300], old_path[310];

static void add(const char *text) {
    FILE *f = fopen(log_path, "a");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}

static void add_long(int kilobytes) {
    static const char line[] = "12-29 16:22:59.718  1026  1026 I DUSS63  : a line of sixty-four signs\n";
    FILE *f = fopen(log_path, "a");
    assert(f);
    for (size_t n = 0; n < (size_t)kilobytes * 1024; n += sizeof line - 1) assert(fputs(line, f) >= 0);
    assert(fclose(f) == 0);
}

/* The setting is turned from Off to On while a chip gets an update and the log has grown by so much since it said so */
static void turned_on_in_an_update(int kilobytes) {
    unlink(log_path);
    add_long(200);
    add(SAID "255 -> 3 success\n");
    add_long(kilobytes);
    ub_chips c;
    ub_chips_init(&c);
    ub_memory m;
    ub_state s;
    ub_reset(&m, 0);
    for (long t = 100; t < 200; t++) {
        const ub_input off = { 0, t, "running", "1", "idle", "idle", 0, 0 };
        assert(ub_step(&m, &off, &s) == UB_NONE);
    }
    for (long t = 200; t < 260; t++) {
        const ub_input on = { 1, t, "running", "1", "idle", "idle", 0, ub_chips_busy(&c, log_path, t) };
        assert(ub_step(&m, &on, &s) == UB_NONE && s == (t < 215 ? UB_WAITING : UB_BUSY));
    }
    ub_chips_close(&c);
}

int main(int argc, char **argv) {
    assert(argc == 2);
    snprintf(log_path, sizeof log_path, "%s/upgrade.log", argv[1]);
    snprintf(old_path, sizeof old_path, "%s.1", log_path);
    ub_chips c;
    ub_chips_init(&c);

    /* no log: only the updater's own status counts */
    assert(!ub_chips_busy(&c, log_path, 100));

    /* one check, as DJI writes it */
    add(SAID "255 -> 3 success\n");
    assert(ub_chips_busy(&c, log_path, 101));
    add("other line\n" SAID "3 -> 4 success\n");
    assert(ub_chips_busy(&c, log_path, 102));
    add(SAID "4 -> 2");
    assert(ub_chips_busy(&c, log_path, 103));      /* half a line */
    add("55 success\n");
    assert(!ub_chips_busy(&c, log_path, 104));

    /* the log is changed for a new one between two looks: the end of the old one is still read */
    add(SAID "255 -> 3 success\n");
    assert(rename(log_path, old_path) == 0);
    add("first line of the new one\n");
    assert(ub_chips_busy(&c, log_path, 105));
    add(SAID "4 -> 255 success\n");
    assert(!ub_chips_busy(&c, log_path, 106));

    /* power was cut in the middle of a check: that is over */
    add(SAID "255 -> 3 success\n");
    assert(ub_chips_busy(&c, log_path, 107));
    add("=========================[New AP Boot]========================\n");
    assert(!ub_chips_busy(&c, log_path, 108));

    /* nobody writes the log any more: it does not keep updates possible for ever */
    add(SAID "255 -> 3 success\n");
    assert(ub_chips_busy(&c, log_path, 200));
    assert(ub_chips_busy(&c, log_path, 200 + UB_LOG_S - 1));
    assert(!ub_chips_busy(&c, log_path, 200 + UB_LOG_S));
    add("a line\n");
    assert(ub_chips_busy(&c, log_path, 600));

    /* begun anew in the middle of a long log: the last word counts, many lines later too */
    for (int i = 0; i < 700; i++) add("12-29 16:22:59.718  1026  1026 I DUSS63  : a line of about seventy characters\n");
    ub_chips_close(&c);
    assert(c.fd < 0 && ub_chips_busy(&c, log_path, 700));
    add(SAID "4 -> 255 success\n");
    ub_chips_close(&c);
    assert(!ub_chips_busy(&c, log_path, 701));
    ub_chips_close(&c);

    turned_on_in_an_update(90);
    turned_on_in_an_update(120);
    turned_on_in_an_update(3800);

    /* emptied and written anew, the same file: read from its start */
    assert(ub_chips_busy(&c, log_path, 800));
    assert(truncate(log_path, 0) == 0);
    add(SAID "4 -> 255 success\n");
    assert(!ub_chips_busy(&c, log_path, 801));

    /* a power cut leaves half a line and zero bytes, and the next start is written behind them */
    add(SAID "255 -> 3 succ");
    FILE *f = fopen(log_path, "a");
    static const char zeros[5000];
    assert(f && fwrite(zeros, 1, sizeof zeros, f) == sizeof zeros && fclose(f) == 0);
    assert(ub_chips_busy(&c, log_path, 802));
    add("=========================[New AP Boot]========================\n");
    assert(!ub_chips_busy(&c, log_path, 803));
    ub_chips_close(&c);
    assert(!ub_chips_busy(&c, log_path, 804));
    ub_chips_close(&c);
#ifndef RED
    /* said once whether it could be opened, and again only when that changes */
    int said = -1;
    assert(!ub_chips_busy(&c, "/nowhere/upgrade.log", 805));
    assert(ub_chips_news(&c, &said) && !said && !ub_chips_news(&c, &said));
    ub_chips_busy(&c, log_path, 806);
    assert(ub_chips_news(&c, &said) && said && !ub_chips_news(&c, &said));
    ub_chips_close(&c);
#endif
    puts("ok");
    return 0;
}
