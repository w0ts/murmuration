// SPDX-License-Identifier: AGPL-3.0-or-later
/* For Home, which offers the aircraft that is on: what the radio says of its link, and the call of a sender in the
 * radio's module bay. Passed on as heard, to a socket that Home has only while it offers something; Home judges */
#ifndef BACKPACK_HOME_H
#define BACKPACK_HOME_H
#include <stddef.h>
#include <stdint.h>

typedef struct {
    long long heard, linked, since;     /* the radio's last word on the link, the last that had an aircraft, and since when; 0 never */
    int none;                           /* the last word was: no aircraft */
    int armed;                          /* the flight controller's last word on it */
    unsigned signs;                     /* `number` + 1 of the link that has said "disarmed"; 0 none */
    unsigned arms;                      /* how many of those; 0 never */
    long long arm_at;                   /* when that came */
    long long pace_at, pace_long;       /* since when their intervals are counted for the log, and the longest */
    unsigned paces;
    unsigned number;                    /* of this link: another one after 10 s without */
    char craft[17];                     /* what the aircraft of this link calls itself, empty: not said */
} link_t_;

enum { LINK_UNKNOWN, LINK_OFF, LINK_ON };
void link_take(link_t_ *l, int quality, long long now);     /* MSG_LINK's quality */
int link_arm(link_t_ *l, int armed, long long now);         /* MSG_LINK's arm. 1: it is another word than the last.
 * "Armed" is only the lack of a sign in the flight mode, and some flight controllers never send that sign: it is no word before this
 * very link has once said "disarmed" */
/* For the log, once a minute while they come: how far apart they are. 0: not now */
int link_pace(link_t_ *l, long long now, char *out, size_t cap);
/* Silence is not off: the radio may be set to telemetry only while disarmed. On only after 3 s of it */
int link_now(const link_t_ *l, long long now);

void home_start(const char *run);       /* the mod's run directory, beside which Home's is */
void home_link(const link_t_ *l, long long now);            /* "elrs on 3", "elrs off", "elrs unknown"; after "on", when it was
 * said, "craft Kestrel 5". That is not signed */
/* MSG_LINK's craft, after link_take. It counts for this link only. 1: the first one of it, for the log: two
 * aircraft that take turns do not fill that */
int link_craft(link_t_ *l, const char *craft);
/* An ESP-NOW frame of anybody's (RING_FRAME bytes): 1 it was a call and went to Home, or would have */
int home_frame(const uint8_t *frame);
unsigned home_calls(void);              /* how many so far */
void home_take(const uint8_t *frame);   /* the same, for radio_others */
#endif
