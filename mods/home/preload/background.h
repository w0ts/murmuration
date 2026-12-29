/* background.h: the picture behind DJI's menus (background.c). SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_BACKGROUND_H
#define HOME_BACKGROUND_H

#include "tg.h"

void background_init(const tg_host *host);
void background_changed(void);  /* Home's settings, or the files in its data folder */

#endif
