/* ask.h: a press in DJI's own menus that needs the radio waits until our receiver has given it back. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_ASK_H
#define HOME_ASK_H

#include <stdint.h>

#include "tg.h"

void ask_init(const tg_host *host);     /* does nothing on another firmware, or when a part of DJI's UI is missing */
void ask_step(int64_t now);             /* on the UI's thread, some four times a second */

#endif
