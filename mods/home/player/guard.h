/* guard.h: when a recording must not have the screen. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef PLAYER_GUARD_H
#define PLAYER_GUARD_H

/* The pictures lie in the video memory (carveout_heap1), which is not part of the ordinary memory: seen on the goggles, 2026-12-28: fpvOS's
 * 48 MB of pictures are listed there, and nothing of any program in the ordinary system_heap. So each is asked for on its own.
 * VIDEO_LEAVE_MB: fpvOS, the largest that may start next, takes 48. OWN_MB: a guess with room; guard_say_used() tells what it really is */
enum { LEAVE_MB = 40 /* what must stay for the others while a recording plays */, SPARE_MB = 20, OWN_MB = 10, VIDEO_LEAVE_MB = 64 };

const char *guard_memory_but(int need_kb, int leave_mb);    /* of the ordinary memory */
const char *guard_memory(int need_kb, int *close);          /* for the pictures, and the player itself. NULL: enough is free. Else why not, for the screen; close: a little more would do */
int guard_has(int need_kb);                 /* so much for pictures, and room to spare: for what is only nice to have */
void guard_say_used(const char *when);      /* what this program takes of the ordinary memory, into the log */
const char *guard_aircraft(void);           /* NULL: no DJI aircraft is on, or nobody knows: then Home has asked the user */

#endif
