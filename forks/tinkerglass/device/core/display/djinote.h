/*
 * djinote.h: what the base can say by itself about a DJI aircraft, and the text of run/radio/dji (djinote.c).
 *
 * The same lines and the same meaning as mods/home's part writes there (preload/dji_say.h), and never more than is known:
 *   linked=1   DJI's UI says so
 *   linked=0   DJI's UI says so, and DJI's radio itself has just answered twice that nobody is linked. The UI begins with "not
 *              connected" before it has asked, and stays with its last word when the radio does not answer
 *   linked=-1  anything else
 *   armed=0    only when nobody is linked and none was lost. A linked one: 1 with its motors on, else -1 (it cannot be proven)
 *   lost=<n>   the link went. It stays until one is linked again or the goggles are switched off: the base cannot ask the user
 *
 *   aloft=<n>  the same loss, when its motors were on
 *
 * One difference: after a UI that left linked=-1 lost=0, Home's part counts a loss and asks the user (dji_track_again). The base does
 * not: nobody was seen, and it cannot ask.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef DJINOTE_H
#define DJINOTE_H

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "atstart.h"

#define DN_MOST 256
#define DN_CALM_MS 10000        /* armed for so long after the link went */
#define DN_HEARD_MS 1600        /* DJI's UI asks the radio every 0.5 s */
#define DN_TWICE_MS 400
#define DN_RADIO_NOBODY 6       /* fw 01.00.1600 */

/* DJI's radio: the same "nobody is linked" since, and the last one. 0: it said something else, or nothing */
typedef struct { int64_t since, last; } dn_radio;

/* Each answer. state: -1: it gave none */
static inline dn_radio dn_answer(dn_radio r, int state, int64_t now) {
    if (state != DN_RADIO_NOBODY) return (dn_radio){ 0, 0 };
    return (dn_radio){ r.since && now - r.last < DN_HEARD_MS ? r.since : now, now };
}

static inline int dn_nobody(dn_radio r, int64_t now) {
    return r.since && r.last - r.since >= DN_TWICE_MS && now - r.last < DN_HEARD_MS;
}

typedef struct {
    int linked, armed, lost, aloft, losses;
    int known;                  /* something was known once: before that nothing is written */
    int64_t until;              /* armed for so long, whatever comes */
} dn_track;

/* was: the file as the UI before this one left it, "" when there is none of this power-on. One that was there may be flying */
static inline dn_track dn_begin(const char *was) {
    const int lost = (int)as_number(was, "lost", 0), losses = (int)as_number(was, "losses", 0);
    dn_track t = { .linked = -1, .armed = -1, .lost = lost > 0 ? lost : 0, .losses = losses > lost ? losses : lost };
    if (t.losses < 0) t.losses = 0;
    if (as_number(was, "linked", 0) == 1 || as_number(was, "armed", 0) == 1) t.lost = ++t.losses;
    t.aloft = as_number(was, "armed", 0) == 1 || as_number(was, "aloft", 0) > 0 ? t.lost : 0;
    t.known = t.lost > 0;
    return t;
}

/* Every look. ui: 1, 0, as DJI's UI says; -1: it cannot be asked */
static inline dn_track dn_step(dn_track t, int ui, int motors, int nobody, int64_t now) {
    const int linked = ui == 1 ? 1 : ui == 0 && nobody ? 0 : -1;
    if (linked == 1) {
        t.until = motors ? now + DN_CALM_MS : 0;
        t.armed = motors ? 1 : -1;
        t.lost = t.aloft = 0;
    } else {
        if (t.linked == 1) { t.lost = ++t.losses; t.aloft = t.armed == 1 ? t.lost : 0; }
        t.armed = now < t.until ? 1 : t.lost || linked < 0 ? -1 : 0;
    }
    t.linked = linked;
    t.known |= linked >= 0;
    return t;
}

/* unit, owes: for Home's part, when it comes after this one: it asks the user about the loss */
static inline void dn_say(char out[DN_MOST], const char *boot, int pid, dn_track t) {
    snprintf(out, DN_MOST, "boot=%s\npid=%d\nlinked=%d\narmed=%d\nlost=%d\naloft=%d\nlosses=%d\nunit=0\nowes=%d\ntype=0\naircraft=\n%sby=base\n",
             boot, pid, t.linked, t.armed, t.lost, t.aloft, t.losses, t.lost, t.linked == 0 ? "heard=1\n" : "");
}

#endif
