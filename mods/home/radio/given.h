/*
 * given.h: what Home's part inside DJI's UI (preload/) could do of what the settings ask for, for the pages that show them.
 * The part inside writes it, the pages only read it:   boot=<this start>, then
 *   buzzer=        ok; other: tinkerglass's own `sounds` has it; none: DJI's buzzer cannot be reached, so no warning either
 *   background=    ok; other; or why the picture that was chosen is not used, for the screen
 *   bf_font=  inav_font=  goggles_font=     the same
 *   bf_kept=  inav_kept=     KB of fonts chosen before: DJI's UI may still draw from them, until it starts again
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_GIVEN_H
#define HOME_GIVEN_H

#define GIVEN_FILE "run/radio/given"    /* under /data/tinkerglass */
#define GIVEN_OK    "ok"
#define GIVEN_OTHER "other"
#define GIVEN_NONE  "none"
enum { GIVEN_MOST = 1024, GIVEN_WHY = 80 };

#endif
