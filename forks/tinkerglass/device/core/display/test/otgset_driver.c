/* Host test of otgset.h. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include "../otgset.h"

#define CHECK(c, m) do { if (!(c)) { printf("FAIL: %s\n", m); fails++; } } while (0)

static int calls, answer, last_status;
static void *manager, *last_manager;
static void *instance(void) { return manager; }
static int status(void *m, int st) { calls++; last_manager = m; last_status = st; return answer; }

int main(void) {
    int fails = 0, object;
    otgset s = { 0 };

    CHECK(otgset_step(&s, 0, instance, status) == 0 && !calls, "no manager yet: not called");
    manager = &object;
    answer = -1001;
    CHECK(otgset_step(&s, 10, instance, status) == 0 && !calls, "not before the retry time");
    CHECK(otgset_step(&s, 1000, instance, status) == 0 && calls == 1, "the UI is not ready: tried once");
    CHECK(last_manager == &object && last_status == OTGSET_AVAILABLE, "called with the manager and the status");
    answer = 0;
    CHECK(otgset_step(&s, 2000, instance, status) == 1 && calls == 2, "taken");
    CHECK(otgset_step(&s, 9000, instance, status) == 0 && calls == 2, "once only");

    otgset refused = { 0 };
    int said = 0;
    calls = 0;
    answer = 7;
    for (long t = 0; t < 100 * OTGSET_RETRY_MS && !said; t += OTGSET_RETRY_MS) said = otgset_step(&refused, t, instance, status);
    CHECK(said == -1 && calls == OTGSET_CALLS, "not taken: called three times at most");
    otgset late = { 0 };
    calls = said = 0;
    manager = NULL;
    for (long t = 0; t < 40 * OTGSET_RETRY_MS; t += OTGSET_RETRY_MS) said |= otgset_step(&late, t, instance, status);
    CHECK(!said && !calls && !late.done, "the manager may come late");
    manager = &object;
    answer = 0;
    CHECK(otgset_step(&late, 40 * OTGSET_RETRY_MS, instance, status) == 1 && calls == 1, "and is told then");
    calls = 2;

    otgset none = { 0 };
    int r = 0, rounds = 0;
    for (long t = 0; !r && rounds < 1000; t += OTGSET_RETRY_MS, rounds++) r = otgset_step(&none, t, NULL, NULL);
    CHECK(r == -1 && rounds == OTGSET_TRIES, "another firmware without the symbols: gives up");
    CHECK(otgset_step(&none, 1000000, instance, status) == 0 && calls == 2, "and stays quiet");

    otgset rescue = { 0 }, early = { 0 };
    CHECK(!otgset_wanted(&rescue, AS_NO) && rescue.done, "rescue: never");
    CHECK(!otgset_wanted(&early, AS_UNKNOWN) && !early.done, "the session is not written yet: later");
    CHECK(otgset_wanted(&early, AS_YES) && !early.done, "with every module: now");
    if (!fails) printf("OK\n");
    return fails != 0;
}
