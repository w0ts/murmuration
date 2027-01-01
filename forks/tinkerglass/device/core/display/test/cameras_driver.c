/* Host driver for cameras.h: a made-up view that opens and closes some time after a call. Prints "ok <checks>".
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../air.h"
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

/* What the page is told beside this word of DJI's part, with no receiver, as cameras_poll() and cam_why() put it together */
static const char *said(const char *dji, const char *answered) {
    const char *why = cam_why_not(1, 0, air_lets(dji, answered, "b1", 77, 0, 1, 1), 0, 0);
    return why ? why : "";
}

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
    run(0, 1, 0, 0, CAM_RECEIVER_MS);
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
    for (int i = 0; i < 10; i++) {      /* on the forehead for a moment, again and again: it stays */
        off_head = 1;
        run(1, 1, 1, 0, CAM_OFF_MS - 100);
        off_head = 0;
        run(1, 1, 1, 0, 20);
    }
    CHECK(calls == 1 && open_now && !cam_is_off(&c, now));
    off_head = 1;                       /* taken off: the page leaves its layer, then it is closed, and stays so */
    run(1, 1, 1, 0, CAM_OFF_MS + 40);
    CHECK(calls == 1 && cam_is_off(&c, now));
    run(1, 1, 0, 0, 20);
    CHECK(calls == 2 && open_now && cam_is_off(&c, now));
    run(1, 1, 0, 0, 2 * 3600 * 1000L);
    CHECK(calls == 2 && !open_now);
    off_head = 0;                       /* and put on: at once */
    run(1, 1, 0, 0, 40);
    CHECK(calls == 3 && !cam_is_off(&c, now));
    run(1, 1, 0, 0, 1000);
    CHECK(open_now);

    fresh();                            /* the page's program hangs on its layer: not for ever */
    run(1, 1, 1, 0, 3000);
    off_head = 1;
    run(1, 1, 1, 0, CAM_OFF_MS + CAM_LEAVES_MS + 40);
    CHECK(calls == 2);

    fresh();                            /* put on while it closes: no second call that would undo the first, and it comes again */
    run(1, 1, 0, 0, 3000);
    off_head = 1;
    run(1, 1, 0, 0, CAM_OFF_MS + 100);
    off_head = 0;
    run(1, 1, 0, 0, 700);
    CHECK(calls == 2 && open_now && cam_is_off(&c, now));
    run(1, 1, 0, 0, 5000);
    CHECK(calls == 3 && open_now && !cam_is_off(&c, now));

    fresh();                            /* Home closes while it closes: the same */
    run(1, 1, 0, 0, 3000);
    off_head = 1;
    run(1, 1, 0, 0, CAM_OFF_MS + 100);
    run(0, 1, 0, 0, 5000);
    CHECK(calls == 2 && !open_now);

    fresh();                            /* an aircraft comes while it closes: the same */
    run(1, 1, 0, 0, 3000);
    off_head = 1;
    run(1, 1, 0, 0, CAM_OFF_MS + 100);
    run(1, 0, 0, 0, 5000);
    CHECK(calls == 2 && !open_now);

    fresh();                            /* DJI does not close it: asked again, seldom. Put on, the page comes back over it */
    run(1, 1, 0, 0, 3000);
    off_head = refuses = 1;
    run(1, 1, 0, 0, CAM_OFF_MS + 100);
    CHECK(calls == 2);
    run(1, 1, 0, 0, CAM_LATER_MS);
    CHECK(calls == 3 && open_now);
    off_head = 0;
    run(1, 1, 0, 0, CAM_CLOSES_MS);
    CHECK(calls == 3 && open_now && !cam_is_off(&c, now));

    fresh();                            /* the User had it open, and takes the goggles off: DJI's matter */
    open_now = 1;
    run(1, 1, 1, 0, 3000);
    off_head = 1;
    run(1, 1, 1, 0, 3600 * 1000L);
    CHECK(!calls && open_now && !cam_is_off(&c, now));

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

    fresh();                            /* a receiver starts, and closes it before we do: no call of ours */
    run(1, 1, 1, 0, 3000);
    run(0, 1, 1, 1, 100);
    open_now = 0;
    run(0, 0, 0, 1, 20000);
    CHECK(calls == 1);

    fresh();                            /* it starts, and may do nothing for long: closed as soon as the page is off its layer */
    run(1, 1, 1, 0, 3000);
    run(0, 1, 1, 1, 100);
    CHECK(calls == 1);
    run(0, 1, 0, 1, 20);
    CHECK(calls == 2);
    run(0, 1, 0, 1, 20000);
    CHECK(calls == 2 && !open_now);

    fresh();                            /* the same, and its own call has undone ours: closed once more, before the page's cover ends */
    run(1, 1, 1, 0, 3000);
    run(0, 1, 0, 1, 40);
    turn_at = 0;
    run(0, 1, 0, 1, 3400);
    CHECK(calls == 3 && !open_now);
    CHECK(cam_left_to("home\nreceiver\n") && cam_left_to("home\nreceiver") && !cam_left_to("home\n") && !cam_left_to(""));     /* as room.rs writes it */

    fresh();                            /* it closes for somebody who watches, and the receiver starts before our call: one call all the same */
    run(1, 1, 1, 0, 3000);
    run(0, 1, 1, 0, 200);
    run(0, 1, 1, 1, 1500);
    CHECK(calls == 2 && !open_now);
    run(0, 1, 0, 1, 10000);
    CHECK(calls == 2 && cam_rests(&c, 0, 0));

    fresh();                            /* after our call: its own call opens the view again. Closed once more */
    run(1, 1, 0, 0, 3000);
    run(0, 1, 0, 0, 1000);
    CHECK(calls == 2 && !open_now);
    open_now = 1;
    run(0, 1, 0, 1, 2500);
    CHECK(calls == 3 && !open_now);
    open_now = 1;                       /* but only once */
    run(0, 1, 0, 1, 20000);
    CHECK(calls == 3 && open_now);

    fresh();                            /* the same, and our call was enough */
    run(1, 1, 0, 0, 3000);
    run(0, 1, 0, 0, 500);
    run(0, 1, 0, 1, 10000);
    CHECK(calls == 2 && !open_now);

    fresh();                            /* it has closed, a receiver starts, and the User opens it later: the User's */
    run(1, 1, 0, 0, 3000);
    run(0, 1, 0, 0, 1000);
    CHECK(calls == 2 && !open_now);
    run(0, 1, 0, 1, 2000);
    open_now = 1;
    run(0, 1, 0, 1, 10000);
    CHECK(calls == 2 && open_now);

    fresh();                            /* the User opens it then, and no receiver is there: the User's */
    run(1, 1, 0, 0, 3000);
    run(0, 1, 0, 0, 1000);
    open_now = 1;
    run(0, 1, 0, 0, 10000);
    CHECK(calls == 2 && open_now);

    fresh();                            /* DJI is slow, and Home has given up by then: closed all the same */
    refuses = 1;
    run(1, 1, 0, 0, 5000);
    refuses = 0;
    run(0, 1, 0, 0, 1000);
    open_now = 1;
    run(0, 1, 0, 0, 3000);
    CHECK(calls == 3 && !open_now);

    CHECK(!cam_why_not(0, 1, 0, 1, 1) && !cam_why_not(1, 0, 1, 0, 0));      /* why it is not there for the page: as room.rs reads it */
    CHECK(!strcmp(cam_why_not(1, 0, 0, 1, 1), "aircraft") && !strcmp(cam_why_not(1, 0, 1, 1, 1), "screen"));
    CHECK(!strcmp(cam_why_not(1, 1, 1, 0, 0), "aside") && !strcmp(cam_why_not(1, 0, 1, 0, 1), "not worn"));

    /* A drone switched off, its motors not reported. Its cameras are there again, by themselves */
    #define LOSS(aloft) "boot=b1\npid=77\nlinked=0\narmed=-1\nlost=1\n" aloft "losses=1\nunit=0\nowes=1\ntype=126\naircraft=Mini 4 Pro\n"
    CHECK(!*said(LOSS("aloft=0\n"), "") && !*said(LOSS(""), ""));
    CHECK(!strcmp(said(LOSS("aloft=1\n"), ""), "aircraft") && !*said(LOSS("aloft=1\n"), "boot=b1\nlost=1\n"));
    CHECK(!strcmp(said("boot=b1\npid=77\nlinked=1\narmed=-1\nlost=0\naloft=0\n", ""), "aircraft"));

    int aside = 0;                      /* a double tap: the page makes way, and comes back */
    CHECK(!cam_tap(0, 1, 1, &aside) && !cam_tap(1, 0, 1, &aside) && !cam_tap(1, 1, 0, &aside) && !aside);
    CHECK(cam_tap(1, 1, 1, &aside) && aside && cam_tap(1, 1, 0, &aside) && !aside);

    cam_full_t f = { 0 };               /* a double tap over Home, with another ground: the view has the screen alone from before it opens until DJI's screen is in its place */
    CHECK(cam_full(&f, 1, 0, 0, 1000) == CAM_FULL_NOT && cam_full(&f, 1, 0, 1, 1000) == CAM_FULL_NOT);
    CHECK(cam_full(&f, 1, 5000, 0, 5010) == CAM_FULL_OPENS && cam_full(&f, 1, 5000, 1, 5400) == CAM_FULL_IS);
    CHECK(cam_full(&f, 1, 5000, 1, 3600000) == CAM_FULL_IS && cam_full(&f, 1, 3600010, 1, 3600020) == CAM_FULL_IS);
    CHECK(cam_full(&f, 1, 3600010, 0, 3600300) == CAM_FULL_OPENS && cam_full(&f, 1, 3600010, 0, 3600020 + CAM_FULL_ENDS_MS) == CAM_FULL_NOT);
    CHECK(cam_full(&f, 1, 4000000, 0, 4000000) == CAM_FULL_OPENS && cam_full(&f, 1, 4000000, 0, 4000000 + CAM_FULL_MS) == CAM_FULL_NOT);    /* DJI did not open it */
    CHECK(cam_full(&f, 1, 5000000, 0, 5000000) && cam_full(&f, 0, 5000000, 1, 5000500) == CAM_FULL_NOT);     /* a DJI aircraft, or Home has gone: DJI's own at once */
    CHECK(cam_full(&f, 1, 5000000, 1, 5000520) == CAM_FULL_NOT && cam_full(&f, 0, 6000000, 0, 6000000) == CAM_FULL_NOT && cam_full(&f, 1, 6000000, 1, 6000500) == CAM_FULL_NOT);

    f = (cam_full_t){ 0 };              /* buttons in it: the first closes it, one more while it closes does not open it again */
    CHECK(cam_full(&f, 1, 5000, 0, 5010) && cam_full(&f, 1, 5000, 1, 5400) == CAM_FULL_IS && cam_full_shut(&f, 5500));
    CHECK(cam_full(&f, 1, 5000, 1, 5800) == CAM_FULL_IS && !cam_full_shut(&f, 5800) && cam_full_shut(&f, 5500 + CAM_CLOSES_MS));
    CHECK(cam_full(&f, 1, 20000, 1, 20010) == CAM_FULL_IS && !cam_full_shut(&f, 20300));                  /* the same after a double tap that closes it */
    printf("ok %d\n", checks);
    return 0;
}
