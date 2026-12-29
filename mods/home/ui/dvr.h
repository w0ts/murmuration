/*
 * dvr.h: the recorder, as the receiver that runs says it is, and what Home asks of it (radio_rec.h); and the room on the card.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_DVR_H
#define HOME_DVR_H

#include <stdint.h>

typedef struct {
    char root[256], boot[64];
    unsigned seq;
    int known, on;                  /* the receiver says so; on: it records */
    int64_t since;                  /* and since when */
    int asked;                      /* 1 + what a press asked for, until it is so; 0: nothing */
    int64_t until;                  /* no longer than this */
    char why[96];                   /* the last recording did not begin, or ended by itself: why (recorder.h). For who shows it, then "" */
} dvr;

void dvr_init(dvr *d, const char *root, const char *boot);
int dvr_look(dvr *d, const char *source, int64_t now);      /* 1: something changed. asked ends here; -1: it ended without being so */
int dvr_ask(dvr *d, const char *source, int on, int64_t now);       /* 0, or -1: not written */

enum { CARD_MISSING = -1, CARD_LOCKED = -2 };
int64_t card_free(const char *folder);                      /* bytes, or one of these */

#endif
