/* sound.h: the buttons' sound (sound.c). SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_SOUND_H
#define HOME_SOUND_H

#include "tg.h"

void sound_init(const tg_host *host);
void sound_changed(void);       /* Home's settings changed */

void sound_started(void);        /* the UI runs, for the first time since the goggles were switched on */

#endif
