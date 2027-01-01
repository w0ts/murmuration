/* djinote_in.h: djinote.c, for display.c. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef DJINOTE_IN_H
#define DJINOTE_IN_H

#include "tg.h"

void djinote_init(const tg_host *host);     /* before the two others */
void djinote_look(void);                    /* the UI's thread, every round */
void djinote_write(void);                   /* one other thread */

#endif
