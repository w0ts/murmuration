/*
 * radio.h — switches between receivers: one at a time, and never the next before the last one has let go.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_RADIO_H
#define HOME_RADIO_H

#include <stdint.h>

#include "radio_want.h"

#define RADIO_STOP_MS  80000    /* fpvOS that hangs: ended after 45 s, then up to 25 s for DJI's firmware */
#define RADIO_START_MS 40000
#define RADIO_CALM_MS  4000     /* one that was only just asked for may still come up: seen before the next is asked */

typedef enum { RADIO_OFF, RADIO_STOPPING, RADIO_STARTING, RADIO_UP, RADIO_FAILED } radio_phase;

typedef enum { RADIO_OK = 0, RADIO_ARMED, RADIO_UNKNOWN, RADIO_WRITE } radio_error;

typedef struct {
    char root[256], want[320], boot[64];
    radio_phase phase;
    radio_want next;            /* what the user chose last */
    unsigned seq;
    int64_t since;              /* when this phase began */
    int64_t calm;               /* RADIO_STOPPING: not over before this */
    const char *why;            /* RADIO_FAILED: for the screen. RADIO_OFF: why it ended, when it said so */
    int left;                   /* RADIO_OFF after RADIO_UP: the user ended it outside the home screen; 0: it crashed */
    char told[RADIO_WHY_MAX];   /* the receiver's own words */
    int again;                  /* set before each step: a receiver that crashes is asked for again, with the radio it has */
    int stayed;                 /* what was asked last began with the radio that the receiver had already */
    int named;                  /* the file names a receiver. In RADIO_FAILED: "none" could not be written and is owed */
} radio_switch;

/* root: /data/tinkerglass; boot_path: RADIO_BOOT_ID. Takes over what runs already. 0, or -1. */
int radio_init(radio_switch *r, const char *root, const char *boot_path, int64_t now);

/* The user chose a receiver, or RADIO_NONE for DJI's own link. Refused while an aircraft is armed. */
radio_error radio_choose(radio_switch *r, const char *source, const char *channel, int mhz, int64_t now);

/* DJI's own link, although an aircraft is armed: only when the user was told so and wants it. */
radio_error radio_let_go(radio_switch *r, int64_t now);

/* RADIO_UP is what the file says; this looks whether the receiver is there. */
int radio_runs(const radio_switch *r);

/* The user has changed the channel in the receiver's own menu: after a crash it is asked for this one. */
void radio_moved(radio_switch *r, const char *channel, int mhz);

/* Call some ten times a second. RADIO_UP to RADIO_STARTING: it crashed and was asked for again. The radio is not given back
 * in between, or DJI's aircraft could connect, and would lose it again. */
radio_phase radio_step(radio_switch *r, int64_t now);

/* The receiver that holds the radio or has left it with its own firmware on it, or NULL. */
const char *radio_holder(const radio_switch *r);
/* Whether a DJI aircraft is armed, as the receiver mods report it. */
int radio_armed(const radio_switch *r);

#endif /* HOME_RADIO_H */
