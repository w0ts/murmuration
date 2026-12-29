/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* camera_first.h: DJI's camera view (a double tap on the goggles) and a receiver, the receiver's side. The same file in Raven and
 * fpvOS; camera_view.h is OpenOFDM's.
 *
 * DJI's media service shows the view with the plane the receiver's picture is on. A view that is open while the receiver has the
 * plane aborts dji_media_server when it is closed, and every restart of it again (Goggles 3, 2026-12-28). So the two are never
 * there at once: while the receiver's lock is held, DJI's UI lets no tap through (camera_view.c), and a receiver that starts waits
 * here, with its lock and before it takes the radio or the screen, until a view that is open is closed.
 *
 * The lock is taken before the file is read; a tap writes the file before it looks at the lock. One of the two sees the other. */
#ifndef CAMERA_FIRST_H
#define CAMERA_FIRST_H
#include <stdio.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "camera_view.h"

#define CAMERA_FIRST_MS  14000          /* a tap may be 8 s on its way (CV_OPEN_MS); closing took 1 s, and 1.5 s until it is settled */
#define CAMERA_FIRST_WHY "Close DJI's camera view first"

enum { CAMERA_GO, CAMERA_STOPPED, CAMERA_STAYS };

/* run: the receiver's run folder. stop: it is to end. alive: called each round, may be NULL */
static inline int camera_first(const char *run, int (*stop)(void), void (*alive)(void)) {
    char want[300], ask[300];
    struct timespec t;
    snprintf(want, sizeof want, "%s/" CAMVIEW_FILE, run);
    snprintf(ask, sizeof ask, "%s/" CAMVIEW_CLOSE, run);
    if (cv_read(want) <= 0) return CAMERA_GO;
    int r = CAMERA_STAYS;
    clock_gettime(CLOCK_MONOTONIC, &t);
    const long long end = (long long)t.tv_sec * 1000 + t.tv_nsec / 1000000 + CAMERA_FIRST_MS;
    (void)cv_write(ask, 1);
    for (long long now = 0; now < end; now = (long long)t.tv_sec * 1000 + t.tv_nsec / 1000000) {
        if (alive) alive();
        if (stop()) { r = CAMERA_STOPPED; break; }
        if (cv_read(want) <= 0) { r = CAMERA_GO; break; }
        usleep(50000);
        clock_gettime(CLOCK_MONOTONIC, &t);
    }
    (void)unlink(ask);
    return r;
}

#endif
