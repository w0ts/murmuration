/*
 * background_choice.h: which picture is behind DJI's menus, from the setting. From tinkerglass (mods/background/choice.h, by
 * grom-labs and Zuim). Header-only so a test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_BACKGROUND_CHOICE_H
#define HOME_BACKGROUND_CHOICE_H

#include <stdio.h>
#include <string.h>

#include "trial.h"

enum { BG_MINE = -1, BG_PLAIN, BG_LAST_LIGHT };     /* else one of ours: an index into BG_OURS */

/* As mod.json's options, in their order. The files are assets/<slug>.jpg, 1920x1080. Home computes the looks itself; for DJI's screen
 * rust/flock/stills.sh makes pictures of them. Aurora and Stars have their grain from rust/flock/smooth.sh. All but Plain are finer than any that DJI's decoder is known to have taken, so each
 * is tried first (trial.h) */
static const struct { const char *name, *slug; trial_which tried; } BG_OURS[] = {
    { "Plain", "plain", TRIAL_NONE }, { "Last light", "last-light", TRIAL_LAST_LIGHT }, { "Dusk", "dusk", TRIAL_DUSK },
    { "Long exposure", "long-exposure", TRIAL_LONG_EXPOSURE }, { "Aurora", "aurora", TRIAL_AURORA }, { "Stars", "stars", TRIAL_STARS },
};
enum { BG_OURS_COUNT = (int)(sizeof BG_OURS / sizeof BG_OURS[0]) };

/* As Home shows it. mine: the user's own picture is there; without it the plain one. For a setting that is not known ("DJI picture",
 * "tinkerglass" and "Contours" were some), or none, mod.json's default. DJI's whale is not wanted anywhere */
static inline int bg_decide(const char *picture, int mine) {
    if (!strcmp(picture, "My picture")) return mine ? BG_MINE : BG_PLAIN;
    for (int i = 0; i < BG_OURS_COUNT; i++) if (!strcmp(picture, BG_OURS[i].name)) return i;
    return BG_LAST_LIGHT;
}

#endif
