/* cc -Wall -Wextra -Isrc test/policy_test.c -o out/policy_test && out/policy_test
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>

#include "policy.h"

static ub_memory m;
static ub_state s;
static int taken, chips;

static ub_action at(int block, long now, const char *svc, const char *on, const char *status, const char *dev) {
    ub_input in = { block, now, svc, on, status, dev, taken, chips };
    return ub_step(&m, &in, &s);
}

int main(void) {
    /* only an Off that was read is one: not a failed read, and not nothing */
    assert(!ub_wanted(1, "0"));
    assert(ub_wanted(1, "1") && ub_wanted(-1, "") && ub_wanted(0, "") && ub_wanted(-1, "0"));

    /* off: a running updater is left alone, also one that stopped by itself */
    ub_reset(&m, 0);
    for (long t = 0; t < 300; t++) assert(at(0, t, "running", "1", "idle", "idle") == UB_NONE && s == UB_ALLOWED);
    assert(at(0, 300, "stopped", "1", "idle", "idle") == UB_NONE);

    /* on at power-on: nothing until it was idle for 15 s, then one stop */
    ub_reset(&m, 0);
    for (long t = 15; t < 20; t++) assert(at(1, t, "running", "1", "", "") == UB_NONE && s == UB_UNKNOWN);
    for (long t = 20; t < 35; t++) assert(at(1, t, "running", "1", "idle", "idle") == UB_NONE && s == UB_WAITING);
    assert(at(1, 35, "running", "1", "idle", "idle") == UB_STOP);
    assert(at(1, 36, "running", "0", "idle", "idle") == UB_NONE);
    assert(at(1, 37, "stopped", "0", "idle", "idle") == UB_NONE && s == UB_BLOCKED);

    /* the first boot after an update: left alone, as the updater continues it */
    ub_reset(&m, 0);
    for (long t = 20; t < 27; t++) assert(at(1, t, "running", "1", "continue", "") == UB_NONE && s == UB_BUSY);
    for (long t = 27; t < 30; t++) assert(at(1, t, "running", "1", "upgrading", "") == UB_NONE && s == UB_BUSY);
    for (long t = 30; t < 600; t++) assert(at(1, t, "running", "1", "success", "") == UB_NONE && s == UB_BUSY);
    ub_reset(&m, 0);
    assert(at(0, 199, "stopped", "0", "idle", "idle") == UB_START);
    ub_reset(&m, 0);

    /* off again: started once */
    assert(at(0, 200, "stopped", "0", "idle", "idle") == UB_START);
    assert(at(0, 201, "stopped", "1", "idle", "idle") == UB_NONE);
    assert(at(0, 202, "running", "1", "idle", "idle") == UB_NONE && s == UB_ALLOWED);

    /* on after a long idle time: at once; soon after a restart of the updater: 15 s first */
    ub_reset(&m, 0);
    for (long t = 100; t < 200; t++) at(0, t, "running", "1", "idle", "idle");
    assert(at(1, 200, "running", "1", "idle", "idle") == UB_STOP);
    assert(at(1, 201, "stopped", "0", "idle", "idle") == UB_NONE && s == UB_BLOCKED);
    assert(at(0, 202, "stopped", "0", "idle", "idle") == UB_START);
    assert(at(0, 203, "running", "1", "idle", "idle") == UB_NONE);
    for (long t = 204; t < 218; t++) assert(at(1, t, "running", "1", "idle", "idle") == UB_NONE && s == UB_WAITING);
    assert(at(1, 218, "running", "1", "idle", "idle") == UB_STOP);

    /* on right after an update ended, the setting off meanwhile: 30 s first */
    ub_reset(&m, 0);
    for (long t = 100; t < 250; t++) at(0, t, "running", "1", "transfer", "idle");
    assert(at(1, 250, "running", "1", "idle", "idle") == UB_NONE && s == UB_WAITING);

    /* off while a stand-in has the updater's address: started only once that is free */
    ub_reset(&m, 0);
    taken = 1;
    for (long t = 100; t < 160; t++) assert(at(0, t, "stopped", "0", "idle", "idle") == UB_NONE && s == UB_WAITING);
    taken = 0;
    assert(at(0, 160, "stopped", "0", "idle", "idle") == UB_START);

    /* never during an update, by either property, and 30 s of idle afterwards */
    for (long t = 300; t < 900; t++) assert(at(1, t, "running", "1", "transfer", "") == UB_NONE && s == UB_BUSY);
    for (long t = 900; t < 1500; t++) assert(at(1, t, "running", "1", "idle", "upgrading") == UB_NONE && s == UB_BUSY);
    for (long t = 1500; t < 1530; t++) assert(at(1, t, "running", "1", "idle", "idle") == UB_NONE);
    assert(at(1, 1530, "running", "1", "idle", "") == UB_STOP);

    /* the chips are checked while the status stays idle: no stop falls into it, and the idle time goes on */
    ub_reset(&m, 0);
    for (long t = 100; t < 114; t++) assert(at(1, t, "running", "1", "idle", "idle") == UB_NONE);
    chips = 1;
    for (long t = 114; t < 118; t++) assert(at(1, t, "running", "1", "idle", "idle") == UB_NONE && s == UB_WAITING);
    chips = 0;
    assert(at(1, 118, "running", "1", "idle", "idle") == UB_STOP);

    /* longer than any check: a chip gets an update. Left alone, and 30 s afterwards */
    ub_reset(&m, 0);
    chips = 1;
    for (long t = 100; t < 115; t++) assert(at(1, t, "running", "1", "idle", "idle") == UB_NONE && s == UB_WAITING);
    for (long t = 115; t < 500; t++) assert(at(1, t, "running", "1", "idle", "idle") == UB_NONE && s == UB_BUSY);
    chips = 0;
    for (long t = 500; t < 530; t++) assert(at(1, t, "running", "1", "idle", "idle") == UB_NONE && s == UB_WAITING);
    assert(at(1, 530, "running", "1", "idle", "idle") == UB_STOP);

    /* unknown state: never stopped */
    ub_reset(&m, 0);
    for (long t = 100; t < 500; t++) assert(at(1, t, "running", "1", "", "") == UB_NONE && s == UB_UNKNOWN);
    for (long t = 500; t < 900; t++) assert(at(1, t, "", "", "", "") == UB_NONE && s == UB_UNKNOWN);

    /* the switch does nothing: three tries, then it says so */
    ub_reset(&m, 0);
    int stops = 0;
    for (long t = 100; t < 400; t++) stops += at(1, t, "running", "0", "idle", "idle") == UB_STOP;
    assert(stops == UB_TRIES && s == UB_FAILED);
    puts("ok");
    return 0;
}
