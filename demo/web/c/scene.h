/* What a camera would see, computed: hills, a lake and an evening sky. For the recordings, their small pictures and the front camera.
 * Nobody's footage, and no file. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef DEMO_SCENE_H
#define DEMO_SCENE_H
#include <stdint.h>

enum { SCENE_LOOKS = 3, SCENE_LOOP_MS = 12000 };      /* a flight is a round of so long: it goes on without a seam */

/* For a slow computer: each column of the picture twice, so half of them are computed */
void scene_spare(int is);
/* A flight in one of the looks at that time; w to h as 16 to 9. 0x00RRGGBB */
void scene_flight(int look, int64_t ms, uint32_t *out, int w, int h);
/* What lies in front of who wears the goggles. ms: their head is never quite still */
void scene_room(int64_t ms, uint32_t *out, int w, int h);
#endif
