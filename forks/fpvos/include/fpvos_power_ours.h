/*
 * fpvos_power_ours.h: power and bandwidth in the receiver. It has the session's word and nothing else: it reads and writes no file of them. Its menu
 * says a choice to the session, and may lower at once by itself (fpvos_power_use.h).
 *
 * The receiver's round and the menu's thread both use it.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_POWER_OURS_H
#define FPVOS_POWER_OURS_H

#include <pthread.h>

#include "fpvos_power_keep.h"
#include "fpvos_power_say.h"
#include "fpvos_power_use.h"

#define FPVOS_OURS_AGAIN_MS 2000 /* what was lowered here is said again so often, until the session has taken it */
#define FPVOS_OURS_SHOW_MS  5000 /* how long the row says that a choice was not taken */

typedef struct {
    pthread_mutex_t  mu;
    fpvos_keep_words words;
    int              session;
    int              mw, mhz; /* the bench's, without a session: 0 mW leaves the power as it is. mhz also where the session has no memory to share */
    fpvos_use        use;
    fpvos_say        power, width;
    int64_t          power_ms, width_ms; /* their last step */
} fpvos_ours;

/* What the menu shows */
typedef struct {
    int         mw, mhz;             /* what counts. 0 mW: not known yet */
    const char *power_is, *width_is; /* NULL: nothing to say */
} fpvos_ours_shown;

/* held: the value of "--held=", NULL: there is none */
void fpvos_ours_begin(fpvos_ours *o, int session, const char *held, int mw, int mhz);
void fpvos_ours_end(fpvos_ours *o);

/* The receiver's round. air NULL: not linked */
void fpvos_ours_link(fpvos_ours *o, const uint8_t *air, uint64_t now_us);
/* The power to ask the air unit for, 0: nothing. reports: as in fpvos_use_power() */
int  fpvos_ours_power(fpvos_ours *o, int reports, const fpvos_region *r, uint64_t now_us);
int  fpvos_ours_width(fpvos_ours *o);

/* The menu's: a choice (FPVOS_ASK_*) with the value that was on the screen, a step at each round, and what to show */
void fpvos_ours_choose(fpvos_ours *o, int what, int shown, int wanted, uint64_t now_us);
void fpvos_ours_step(fpvos_ours *o, uint64_t now_us);
void fpvos_ours_show(fpvos_ours *o, fpvos_ours_shown *s, uint64_t now_us);

#endif /* FPVOS_POWER_OURS_H */
