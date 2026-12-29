/*
 * atstart.h — does our home screen (mods/home) come up by itself after the start? Once per session: a UI
 * that crashed or was reloaded does not bring it back.
 *
 *  - The picture of an armed aircraft must not be covered. After a reload DJI's UI says "not linked" until its services
 *    have told it otherwise, so that word counts only after it stood for AS_SETTLE_MS. With start_fast=1 it counts at
 *    once when DJI's radio itself has said so, twice (heard=1, mods/home): that is no first value.
 *  - Over a linked one Home opens and asks "DJI drone connected". "Disarmed" is never said about one whose
 *    motors have not run in this link, so "armed" gets AS_LINKED_MS to be said. Said later, Home closes by itself (--start).
 *  - In rescue only core.display runs, and the rescue menu has the screen.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef ATSTART_H
#define ATSTART_H

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define AS_WAIT_MS   3000
#define AS_SETTLE_MS 1000
#define AS_LINKED_MS 3000

enum { AS_UNKNOWN = -1, AS_NO, AS_YES, AS_LINKED };       /* an aircraft: AS_YES is armed, AS_LINKED not known to be */

/* The number behind "<key>=", which starts the text or follows a space or a line's end */
static inline long as_number(const char *text, const char *key, long missing) {
    const size_t n = strlen(key);
    for (const char *f = text; (f = strstr(f, key)); f += n) {
        if ((f != text && f[-1] != ' ' && f[-1] != '\n') || f[n] != '=') continue;
        char *end;
        const long v = strtol(f + n + 1, &end, 10);
        return end == f + n + 1 ? missing : v;
    }
    return missing;
}

/* run/session: is it about this UI (AS_UNKNOWN: not yet), with every module (AS_NO: rescue)? */
static inline int as_whole(const char *session, int pid, long *tgd) {
    *tgd = as_number(session, "tgd", 0);
    if (*tgd <= 0 || as_number(session, "ui", 0) != pid) return AS_UNKNOWN;
    return as_number(session, "partial", 0) == 1 ? AS_NO : AS_YES;
}

/* run/radio/dji, written by mods/home in this same process; an older UI's word means nothing */
static inline int as_aircraft(const char *dji, int pid) {
    if (as_number(dji, "pid", 0) != pid) return AS_UNKNOWN;
    const long linked = as_number(dji, "linked", -1);
    if (as_number(dji, "armed", -1) == 1) return AS_YES;
    return linked == 1 ? AS_LINKED : linked == 0 ? AS_NO : AS_UNKNOWN;
}

/* DJI's radio itself has answered this UI that nobody is linked */
static inline int as_heard(const char *dji, int pid) {
    return as_aircraft(dji, pid) == AS_NO && as_number(dji, "heard", 0) == 1;
}

typedef enum { AS_LOOK, AS_OPEN, AS_AIRCRAFT, AS_RESCUE, AS_TAKEN, AS_NO_SESSION } as_step_t;

typedef struct { long first, free_since, linked_since; } as_clock;      /* -1: not yet */

/* Every look after the UI's first frame. sure: AS_NO need not stand any longer. taken: an app has the screen or the buttons.
 * Anything but AS_LOOK is final. */
static inline as_step_t as_step(as_clock *c, long now, int whole, int aircraft, int sure, int taken) {
    if (c->first < 0) c->first = now;
    if (aircraft != AS_NO) c->free_since = -1;
    else if (c->free_since < 0) c->free_since = now;
    if (aircraft != AS_LINKED) c->linked_since = -1;
    else if (c->linked_since < 0) c->linked_since = now;
    if (whole == AS_NO) return AS_RESCUE;
    if (aircraft == AS_YES) return AS_AIRCRAFT;
    if (taken) return AS_TAKEN;
    const int late = now - c->first >= AS_WAIT_MS;
    if (whole == AS_UNKNOWN) return late ? AS_NO_SESSION : AS_LOOK;
    if (aircraft == AS_LINKED) return now - c->linked_since >= AS_LINKED_MS ? AS_OPEN : AS_LOOK;
    return late || (c->free_since >= 0 && (sure || now - c->free_since >= AS_SETTLE_MS)) ? AS_OPEN : AS_LOOK;
}

#endif
