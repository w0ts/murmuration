/*
 * trial.h: the user's own picture is tried once. Before DJI's UI opens it for the first time, "it is being tried" is on the disk,
 * with the picture's size and sum. Once the UI has gone on for a while with it, that becomes "good". A UI that ended in
 * between leaves the first note, and its next start uses DJI's picture and says so, instead of ending at every start.
 *
 *   data/home/tried/background:   state=chosen | trying | good, bytes=, sum=      (a folder of its own: a change in data/home is news)
 *
 * A note that is missing or cannot be understood counts as none. One that cannot be written: DJI's picture. Nothing here waits
 * for anything but the disk. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_TRIAL_H
#define HOME_TRIAL_H

#include "tg.h"

#ifndef TRIAL_HEALTHY_MS
#define TRIAL_HEALTHY_MS 10000          /* the UI has gone on for so long after it opened the picture */
#endif
#define TRIAL_FAILED "the menus stopped with it. To retry, pick another, then it"
#define TRIAL_NO_NOTE "nothing can be saved on the goggles"

typedef struct { unsigned long long bytes, sum; } trial_id;

int trial_id_of(const char *path, trial_id *id);                /* 0, or -1 */
void trial_ui(const tg_display_api *display);                   /* how to find out that the UI goes on; NULL: by the time alone */
const char *trial_ask(const tg_host *h, const trial_id *id);    /* NULL: this one may be used, after trial_begin(). Else why not */
int trial_begin(void);                                          /* it is opened now. 1: the note is on the disk. Any thread */
void trial_again(const tg_host *h);                             /* forget that it failed */

#endif
