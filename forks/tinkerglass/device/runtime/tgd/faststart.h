/*
 * faststart.h: a faster start at power-on. Off, unless home.conf has
 *   start_fast=1        no fixed pause after DJI's UI has ended (the core reads it too: its services start after Home)
 *   start_settle=13     DJI's UI may be stopped at this age in seconds, 13 or 14, instead of ui_settle_s, once it is ready: its
 *                       first picture is there and it has no connection to the secure part of the chip. Not ready: ui_settle_s
 *   start_keys=1        only with start_settle in use: the look for Back takes FAST_KEYS_MS before the rest goes on, and lasts
 *                       until the stop, beside it, FAST_KEYS_LEAST_MS in all or longer. Back leads to rescue all the time, and
 *                       from the SELinux switch on (about half a second later) a key that is only held counts too
 *   start_settle=ready  no fixed age: as soon as DJI's UI is ready, but never younger than FAST_READY_S
 *   start_held=1        Back held since power-on opens the rescue menu, however long it is held, also after a failed start:
 *                       it is seen after the SELinux switch, until the stop. With start_keys in use nothing waits for Back:
 *                       FAST_HELD_LOOKS looks are enough for a held key, and a tap has the watch until the stop. While the
 *                       state of the keys cannot be read, FAST_KEYS_LEAST_MS counts as before
 *
 * The settle time is there because the goggles once crashed about two minutes after DJI's UI had been stopped too young
 * (docs/safety.md). So a start with less is noted before the stop, and the note goes when that start has lasted. After
 * FAST_TRIES of them in a row that did not last, the usual time counts again, until start_settle is taken out once.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FASTSTART_H
#define FASTSTART_H

#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "tgc.h"

#define FAST_CONFIG "home"
#define FAST_NOTE "start_settle"        /* in state/: starts in a row that have not lasted yet */
#define FAST_TRIES 3
#define FAST_LEAST_S 13
#define FAST_READY_S 10               /* start_settle=ready: the one crash came after a stop at 1.5 s */
#define FAST_HELD_LOOKS 5             /* 50 ms apart; the key's driver settles in 30 ms */
#define FAST_KEYS_MS 1000
#define FAST_KEYS_LEAST_MS 3000       /* as the usual look: a tap that is in time there is in time here */
#define FAST_SECURE_MS 1000              /* no connection to the secure part for this long */
#define FAST_LASTED_MS 180000           /* the crash came after about two minutes */

static inline int fast_pause_off(void) {
    char v[16];
    return tgc_cfg_get(FAST_CONFIG, "start_fast", v, sizeof v) > 0 && !strcmp(v, "1");
}

/* What the setting asks for in ms; usual: it is not there, or no shorter time */
static inline long fast_settle_wanted(long usual) {
    char v[16], *end;
    if (tgc_cfg_get(FAST_CONFIG, "start_settle", v, sizeof v) <= 0) return usual;
    if (!strcmp(v, "ready")) return FAST_READY_S * 1000L < usual ? FAST_READY_S * 1000L : usual;
    const long s = strtol(v, &end, 10);
    if (end == v || *end || s <= 0 || s > 60) return usual;
    const long ms = (s < FAST_LEAST_S ? FAST_LEAST_S : s) * 1000;
    return ms < usual ? ms : usual;
}

/* The shorter look for Back: only if start_settle will be used in this start too */
static inline int fast_keys(const char *note, long usual) {
    char v[16];
    const long tries = tgc_exists(note) ? tgc_read_long(note, FAST_TRIES) : 0;
    return tgc_cfg_get(FAST_CONFIG, "start_keys", v, sizeof v) > 0 && !strcmp(v, "1") && fast_settle_wanted(usual) < usual && tries >= 0 && tries < FAST_TRIES;
}

/* Back is held from power-on, and that never means DJI's UI. Nobody has to be waited for if fast_keys() is true too */
static inline int fast_held(void) {
    char v[16];
    return tgc_cfg_get(FAST_CONFIG, "start_held", v, sizeof v) > 0 && !strcmp(v, "1");
}

/* Only for a start at power-on whose last one was healthy. note: the file's path. The time to use; less than usual: noted. */
static inline long fast_settle(const char *note, long usual) {
    const long wanted = fast_settle_wanted(usual);
    if (wanted >= usual) {
        if (unlink(note) < 0 && errno != ENOENT) tgc_log('W', "tgd", "%s: %s", note, strerror(errno));
        return usual;
    }
    const long tries = tgc_exists(note) ? tgc_read_long(note, FAST_TRIES) : 0;      /* unreadable = used up */
    if (tries < 0 || tries >= FAST_TRIES) {
        tgc_log('W', "tgd", "start_settle is not used: %d starts with it did not last", FAST_TRIES);
        return usual;
    }
    if (tgc_write_long(note, tries + 1) < 0) {
        tgc_log('W', "tgd", "start_settle is not used: it cannot be noted: %s", strerror(errno));
        return usual;
    }
    return wanted;
}

/* It has lasted, or nothing was stopped */
static inline void fast_settle_fine(const char *note) {
    if (unlink(note) < 0 && errno != ENOENT) tgc_log('W', "tgd", "%s: %s", note, strerror(errno));
}

#endif
