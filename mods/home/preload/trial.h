/*
 * trial.h: the user's own picture, and each of our looks, is tried once. Before DJI's UI opens it for the first time, "it is being
 * tried" is on the disk, with the picture's size and sum. Once the UI has gone on for a while with it, that becomes "good". A UI that
 * ended in between leaves the first note, and its next start uses the plain picture and says so, instead of ending at every start.
 *
 *   data/home/tried/background, and with -<look> behind it for ours:       (a folder of its own: a change in data/home is news)
 *       state=chosen | trying | failed | good, bytes=, sum=, boot= of the goggles when it was tried, tries=
 *
 * A try of another boot tells nothing: the goggles may just have been switched off. So it is tried again, TRIAL_MOST times in all, as
 * it may also be the picture that stops the goggles as a whole. The same after a failure: the UI may
 * have ended for another reason, or tgd has stopped it. Another file, or trial_again(), begins anew.
 *
 * A note that is missing or cannot be understood counts as none. One that cannot be written: the plain picture. Nothing here waits
 * for anything but the disk. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_TRIAL_H
#define HOME_TRIAL_H

#include "tg.h"

#ifndef TRIAL_HEALTHY_MS
#define TRIAL_HEALTHY_MS 10000          /* the UI has gone on for so long after it opened the picture */
#endif
#define TRIAL_FAILED "the menus stopped with it. To retry, pick another, then it"
#define TRIAL_NEVER_GOOD "ended early 3 times. To retry, pick another, then it"
#define TRIAL_NO_NOTE "nothing can be saved on the goggles"

enum { TRIAL_MOST = 3 };
typedef enum { TRIAL_NONE /* it needs no try */, TRIAL_OWN, TRIAL_LAST_LIGHT, TRIAL_DUSK, TRIAL_LONG_EXPOSURE, TRIAL_AURORA, TRIAL_STARS, TRIAL_COUNT } trial_which;
typedef struct { unsigned long long bytes, sum; } trial_id;

int trial_id_of(const char *path, trial_id *id);                /* 0, or -1 */
void trial_ui(const tg_display_api *display);                   /* how to find out that the UI goes on; NULL: by the time alone */
const char *trial_ask(const tg_host *h, trial_which w, const trial_id *id);    /* NULL: this one may be used, after trial_begin(). Else why not */
int trial_begin(trial_which w);                                 /* it is opened now. 1: the note is on the disk. Any thread */
void trial_again(const tg_host *h, trial_which but);            /* forget that any other one failed */

#endif
