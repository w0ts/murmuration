/* Host driver for cameras.h: a made-up view that opens and closes some time after a call. Prints "ok <checks>".
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../cameras.h"

static cam_t c;
static long now = 100000, turn_at;
static int open_now, calls, checks, refuses, off_head;

#define CHECK(x) do { checks++; if (!(x)) { printf("line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

/* Rounds of 20 ms. A call turns the view 900 ms later */
static void run(int want, int may, int over, int left_to, long ms) {
    for (const long end = now + ms; now < end; now += 20) {
        if (turn_at && now >= turn_at) { open_now = !open_now; turn_at = 0; }
        if (!cam_step(&c, want, open_now, may, !off_head, over, left_to, now)) continue;
        CHECK(!turn_at);                /* never two on their way */
        calls++;
        if (!refuses) turn_at = now + 900;
    }
}

static void fresh(void) { memset(&c, 0, sizeof c); open_now = calls = refuses = off_head = 0; turn_at = 0; now += 100000; }

int main(void) {
    run(0, 1, 0, 0, 1000);              /* nobody wants it */
    CHECK(!calls && cam_rests(&c, 0, 0) && !cam_rests(&c, 1, 0) && !cam_rests(&c, 0, 1));
    run(1, 1, 0, 0, 2000);              /* opened once, and closed when the page is off its layer */
    CHECK(calls == 1 && open_now);
    run(1, 1, 1, 0, 5000);
    run(0, 1, 1, 0, 200);
    CHECK(calls == 1 && open_now);
    run(0, 1, 0, 0, 20);
    CHECK(calls == 2);
    run(0, 1, 0, 0, 5000);
    CHECK(calls == 2 && !open_now && cam_rests(&c, 0, 0));

    fresh();                            /* the page's program hangs on its layer: not for ever */
    run(1, 1, 1, 0, 3000);
    run(0, 1, 1, 0, CAM_LEAVES_MS + 40);
    CHECK(calls == 2);

    fresh();                            /* the User had it open: it stays */
    open_now = 1;
    run(1, 1, 1, 0, 3000);
    run(0, 1, 0, 0, 10000);
    CHECK(!calls && open_now);

    fresh();                            /* it was closed, by the User or DJI: it comes back at once, but not before the layers are free */
    run(1, 1, 1, 0, 3000);
    open_now = 0;
    run(1, 1, 1, 0, CAM_BACK_MS - 20);
    CHECK(calls == 1);
    run(1, 1, 0, 0, 1000);
    CHECK(calls == 2 && open_now);
    run(0, 1, 0, 0, 5000);
    CHECK(calls == 3 && !open_now);

    fresh();                            /* the User opens it before that: it is the User's */
    run(1, 1, 0, 0, 3000);
    open_now = 0;
    run(1, 1, 0, 0, 1000);
    open_now = 1;
    run(1, 1, 0, 0, 1000);
    run(0, 1, 0, 0, 10000);
    CHECK(calls == 1 && open_now);

    fresh();                            /* refused, nobody knows why: tried again, less and less */
    refuses = 1;
    run(1, 1, 0, 0, 20000);
    CHECK(calls == 4 && !open_now);
    run(1, 1, 0, 0, 60000);
    CHECK(calls == 10);
    run(0, 1, 0, 0, 10000);
    CHECK(calls == 10);

    fresh();                            /* DJI closes it each time: not for ever that fast */
    for (const long end = now + 60000; now < end; ) {
        run(1, 1, 0, 0, 100);
        if (open_now) { run(1, 1, 0, 0, 200); open_now = 0; }
    }
    CHECK(calls >= 6 && calls <= 9);

    fresh();                            /* nobody wears the goggles: not even tried, and at once when somebody does */
    off_head = 1;
    run(1, 1, 0, 0, 20000);
    CHECK(!calls);
    off_head = 0;
    run(1, 1, 0, 0, 1000);
    CHECK(calls == 1 && open_now);
    off_head = 1;                       /* taken off: DJI's matter */
    run(1, 1, 1, 0, 5000);
    CHECK(calls == 1 && open_now);

    fresh();                            /* not wanted any more while it opens: closed once it is there */
    run(1, 1, 0, 0, 200);
    run(0, 1, 0, 0, 5000);
    CHECK(calls == 2 && !open_now);

    fresh();                            /* wanted again while it closes: it goes, and comes again */
    run(1, 1, 0, 0, 3000);
    run(0, 1, 0, 0, 200);
    CHECK(calls == 2 && open_now);
    run(1, 1, 0, 0, 5000);
    CHECK(calls == 3 && open_now);

    fresh();                            /* an aircraft comes: closed, and back when it has gone */
    run(1, 1, 0, 0, 3000);
    run(1, 0, 0, 0, 3000);
    CHECK(calls == 2 && !open_now);
    run(1, 1, 0, 0, 5000);
    CHECK(calls == 3 && open_now);

    fresh();                            /* and never opened while one is there */
    run(1, 0, 0, 0, 5000);
    CHECK(!calls);

    fresh();                            /* a receiver starts and closes it: no call of ours */
    run(1, 1, 1, 0, 3000);
    run(0, 1, 1, 1, 2000);
    open_now = 0;
    run(0, 0, 0, 1, 20000);
    CHECK(calls == 1);

    fresh();                            /* the receiver did not */
    run(1, 1, 1, 0, 3000);
    run(0, 1, 0, 1, CAM_RECEIVER_MS + 2000);
    CHECK(calls == 2 && !open_now);
    CHECK(cam_left_to("home\nreceiver\n") && cam_left_to("home\nreceiver") && !cam_left_to("home\n") && !cam_left_to(""));     /* as room.rs writes it */

    fresh();                            /* DJI is slow, and Home has given up by then: closed all the same */
    refuses = 1;
    run(1, 1, 0, 0, 5000);
    refuses = 0;
    run(0, 1, 0, 0, 1000);
    open_now = 1;
    run(0, 1, 0, 0, 3000);
    CHECK(calls == 3 && !open_now);

    int aside = 0;                      /* a double tap: the page makes way, and comes back */
    CHECK(!cam_tap(0, 1, 1, &aside) && !cam_tap(1, 0, 1, &aside) && !cam_tap(1, 1, 0, &aside) && !aside);
    CHECK(cam_tap(1, 1, 1, &aside) && aside && cam_tap(1, 1, 0, &aside) && !aside);
    printf("ok %d\n", checks);
    return 0;
}
