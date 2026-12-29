// SPDX-License-Identifier: AGPL-3.0-or-later
/* For Home, which offers the aircraft that is on: what the radio says of its link, and the call of a sender in the
 * radio's module bay. Passed on as heard, to a socket that Home has only while it offers something; Home judges */
#ifndef BACKPACK_HOME_H
#define BACKPACK_HOME_H
#include <stdint.h>

typedef struct {
    long long heard, linked, since;     /* the radio's last word on the link, the last that had an aircraft, and since when; 0 never */
    int none;                           /* the last word was: no aircraft */
    unsigned number;                    /* of this link: another one after 10 s without */
} link_t_;

enum { LINK_UNKNOWN, LINK_OFF, LINK_ON };
void link_take(link_t_ *l, int quality, long long now);     /* MSG_LINK's quality */
/* Silence is not off: the radio may be set to telemetry only while disarmed. On only after 3 s of it */
int link_now(const link_t_ *l, long long now);

void home_start(const char *run);       /* the mod's run directory, beside which Home's is */
void home_link(const link_t_ *l, long long now);            /* "elrs on 3", "elrs off", "elrs unknown" */
/* An ESP-NOW frame of anybody's (RING_FRAME bytes): 1 it was a call and went to Home, or would have */
int home_frame(const uint8_t *frame);
unsigned home_calls(void);              /* how many so far */
void home_take(const uint8_t *frame);   /* the same, for radio_others */
#endif
