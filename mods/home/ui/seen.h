/*
 * seen.h: a paired aircraft of the user's was switched on (PAIRED.md). Who found it writes, whole each time:
 *
 *   boot=<boot id> seq=<of the request> source=fpvos
 *   seen id=<stable id> channel=<label> mhz=<n> dbm=<n or -> age_ms=<n> state=<free|busy> name=<to the end of the line>
 *   end=<ok|nothing|failed|stopped> listened_ms=<n>
 *
 * run/radio/seen: the answer to a look (channel "probe" in run/radio/want). run/radio/seen.dji: the same for the aircraft
 * that DJI's own link has now, without a request (seq=0); its id is a hash of the serial number (preload/dji_id.h).
 * "nothing" means not heard, never not there.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_SEEN_H
#define HOME_SEEN_H

#include <stdint.h>

#include "fleet.h"

#define SEEN_FILE     "run/radio/seen"
#define SEEN_DJI_FILE "run/radio/seen.dji"
#define SEEN_LATER_S  3600              /* "Not for a while" */
enum { SEEN_MOST = 4 };

typedef struct { int src, whole, n; unsigned seq; char id[SEEN_MOST][CRAFT_ID]; } seen_list;    /* whole: it says what is there now */

/* Another power-on's, or cut short: not whole */
seen_list seen_parse(const char *text, const char *boot);
int seen_has(const seen_list *l, const craft *c);
/* An id that no aircraft of the list has yet, to the only fpvOS aircraft, as the goggles remember one. Otherwise nobody gets
 * it: whose a DJI id is, only the user can say. */
fleet seen_bind(const fleet *f, const seen_list *l);
/* A DJI aircraft that no aircraft of the list is known to be: which one (index) the user is to be asked about. `now` (or -1),
 * the one they are connected to, comes first. -1: nobody, or all have been asked about. */
int seen_who(const fleet *f, const seen_list *l, int now);
fleet seen_tie(const fleet *f, int i, const char *id, int yes);     /* the answer to that */
/* The user is not to be asked about it now. wall: seconds; a clock that was set back does not make it longer */
int seen_later(const craft *c, int64_t wall);

#endif
