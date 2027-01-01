/*
 * clip.h: DJI's question for its last background clip, answered from memory while no aircraft of DJI's is linked (clip.c).
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_CLIP_H
#define HOME_CLIP_H

#include <stdint.h>

#include "tg.h"

/* Way back without another load: while this file is there every question goes to DJI's media server */
#define CLIP_OFF "clip_as_dji"

void clip_init(const tg_host *host);            /* before it every question passes */
/* Of DJI's UI, each 0.25 s. 1: linked, 0: not, below 0: nobody knows. `lost`: one was, armed, and may be in the air. Milliseconds of the
 * monotonic clock */
void clip_look(int linked, int lost, int64_t now);

#endif
