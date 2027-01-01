/*
 * levels.h: how strong each channel is, as the scanning receiver last wrote it.
 *
 *   run/radio/levels, whole each time, a line a frequency:   <MHz> <dBm, typical> <video: 0|1>
 *                                                              the same and <age ms>, or the same and <least> <most> <age ms>
 *                                                              by <source> <ms>   this receiver has measured it, the last time then
 *                                                              now <MHz>   where it listens at this moment
 *                                                              live <source>   this receiver listens beside its own picture now
 *                                                              say <text>  only then, and only when there is something to say: "Scan paused: weak picture"
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_LEVELS_H
#define HOME_LEVELS_H

#define LEVELS_FILE "run/radio/levels"
#define LEVELS_MAX  64
#define LEVELS_LOW  (-105)      /* the ends of the bar, dBm */
#define LEVELS_HIGH (-35)

enum { LEVELS_SAY = 64 };
enum { HEARD_NOT, HEARD_FREE, HEARD_WEAK, HEARD_BUSY, HEARD_VIDEO };    /* not: not measured yet */

typedef struct { int mhz, dbm, video, range, least, most, age; } level;     /* range: least and most were said. age: -1 not said */
typedef struct { int n, floor, now; level l[LEVELS_MAX]; char say[LEVELS_SAY], live[16], by[16]; } levels;   /* floor: what most channels have, the noise. now: 0, say, live: "" when it does not say */
typedef struct { int what, dbm; } heard;

levels levels_parse(const char *text);
heard levels_at(const levels *l, int mhz);      /* the nearest one measured, at most 3 MHz off */
int levels_now(const levels *l, int mhz);       /* it listens to this channel right now */

#endif
