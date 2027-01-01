/* dji_ours_in.h: how dji.c drives dji_ours.c and clean.c. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_DJI_OURS_IN_H
#define HOME_DJI_OURS_IN_H

#include <stdint.h>

#include "tg.h"

void dji_ours_init(const tg_host *host);
void dji_ours_changed(void);                                                /* the settings; not on the UI's thread */
void dji_ours_look(void *root, int linked, int type, int64_t now);          /* the UI's thread, four times a second */
void dji_ours_step(const char *boot, int64_t now);                          /* our own thread, as often */

void clean_init(const tg_host *host);
void clean_look(void *root, int linked, int64_t now);
void clean_step(int64_t now);

#endif
