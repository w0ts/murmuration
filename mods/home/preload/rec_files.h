/* rec_files.h: DJI's files of one recording, found by name, and their times put right after it. Worker only: reads the card.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_REC_FILES_H
#define HOME_REC_FILES_H

#include <stdint.h>

#include "tg.h"

enum { REC_NAME = 24 };                 /* "101MEDIA/DJI_0101.MOV" */

/* The last movie on the card by name, "" for none: what comes after it is the next recording's. Not by the time: the goggles'
 * clock can go back when they are switched on. 0, or -1: the card's folder cannot be read (none yet on a new card) */
int rec_files_last(char last[REC_NAME]);

typedef struct {
    char last[REC_NAME];                /* rec_files_last() right before it began */
    int64_t t0, t1;                     /* asked for and ended, ms on the monotonic clock */
    int64_t real0;                      /* t0 on the real clock, ms */
    double field;                       /* s between two refreshes when all were recorded, else 0 */
    double slowest;                     /* else: s, the longest between two of them; every second one is recorded */
} rec_take;

/* Gives each frame of the take's files its true time, in place. 1: done, or left as they are; 0: no file to read yet */
int rec_files_times(const tg_host *host, const rec_take *t);

/* The time between frames that recorded every refresh: a whole number of `field` that makes `frames` last `wall`; 0: none does.
 * Frames get lost all along, so what is allowed grows with the time (Analog, d76a018) */
double rec_period_locked(double wall, unsigned frames, double field);
/* And of every second refresh of a panel that is not locked: spread evenly, long gaps (hole_s in all) kept (OpenOFDM) */
double rec_period_spread(double wall, unsigned frames, double hole_s, double slot, double slow, int *holes);

/* The current, or the card, failed while times were being written: they are written once more. 0: no card yet, none to read, or it
 * failed again and has tries left; 1: nothing is left to do */
int rec_files_finish(const tg_host *host);
void rec_files_forget(void);            /* that card does not come any more */

#endif
