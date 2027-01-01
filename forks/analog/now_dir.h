// SPDX-License-Identifier: AGPL-3.0-or-later
/* What is only true now: analog.cmd, analog.status, "flying" and the note that our firmware is on the radio. They are below run/,
 * which tgd puts into the memory: a full storage stops neither a picture nor the way back, and nothing survives a power-off.
 * The settings and service.lock stay in the analog dir. Other programs look there for all of them: entry.c makes links. */
#ifndef ANALOG_NOW_DIR_H
#define ANALOG_NOW_DIR_H
#include "tg_contract.h"
#ifndef ANALOG_NOW_DIR          /* a test has its own */
#define ANALOG_NOW_DIR TG_PATH_RUN "/analog"
#endif
#endif
