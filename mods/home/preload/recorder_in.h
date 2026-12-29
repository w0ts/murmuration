/* recorder_in.h: between Home's parts. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_RECORDER_IN_H
#define HOME_RECORDER_IN_H

#include "tg.h"

#ifndef REC_CARD                        /* tests have their own */
#define REC_CARD "/mnt/media_rw/sdcard0"
#endif

void recorder_init(const tg_host *host);

/* dji.c: DJI's own link. 1: an aircraft, 0: none, -1: not known. *lost: one was lost that may still be in the air. Any thread */
int dji_link(int *lost);

#endif
