/*
 * ground.h: may the radio be taken from DJI's own link? With a DJI remote that ends the aircraft's control.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_GROUND_H
#define HOME_GROUND_H

#include "status.h"

typedef enum { GROUND_FREE, GROUND_LINKED, GROUND_LOST, GROUND_UNKNOWN } ground;    /* all but the first: only when the user says so */

/* lost_ok: the loss that the user has answered for, or that followed from it; 0: none */
ground ground_of(const dji_status *s, int lost_ok);
/* The user said of a question that it is so. losses: as it was when they were asked. The last loss that this is about: taking the
 * radio from an aircraft that is, or may be, connected is a loss too. 0: none */
int ground_good_for(ground why, int losses);
/* DJI has the radio again: the loss that is answered for now */
int ground_after(int lost_ok, int good_for, int lost);
/* run/radio/answered: boot=, lost=. For Home when it starts again, and for who takes the radio by itself. 0: none */
#define GROUND_FILE "run/radio/answered"
int ground_load(const char *path, const char *boot);
int ground_keep(const char *path, const char *boot, int lost_ok);
#define GROUND_ASK "Are all DJI aircraft on the ground and disarmed?"   /* all: only the last loss has a number */
#define GROUND_YES "All are disarmed"
const char *ground_title(ground g, const char *aircraft, char *out, int cap);

#endif
