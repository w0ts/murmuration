/*
 * background_choice.h: which picture is behind DJI's menus, from the setting. From tinkerglass (mods/background/choice.h, by
 * grom-labs and Zuim). Header-only so a test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_BACKGROUND_CHOICE_H
#define HOME_BACKGROUND_CHOICE_H

#include <stdio.h>
#include <string.h>

enum { BG_MINE = -1, BG_PLAIN = 0 };     /* else one of ours: an index into BG_OURS */

/* In the order of mod.json's options; the first is the default. The files are assets/<slug>.jpg, 1920x1080 */
static const struct { const char *name, *slug; } BG_OURS[] = {
    { "Plain", "plain" }, { "Aurora", "aurora" }, { "Stars", "stars" },
};
enum { BG_OURS_COUNT = (int)(sizeof BG_OURS / sizeof BG_OURS[0]) };

/* mine: the user's own picture is there. Without it, and without a setting that is known ("DJI picture", "tinkerglass" and "Contours"
 * were some), the plain one,
 * and for the looks that only Home computes (rust/home/src/sky.rs: "Last light", "Dusk", "Long exposure"):
 * DJI's whale is not wanted anywhere */
static inline int bg_decide(const char *picture, int mine) {
    if (!strcmp(picture, "My picture")) return mine ? BG_MINE : BG_PLAIN;
    for (int i = 0; i < BG_OURS_COUNT; i++) if (!strcmp(picture, BG_OURS[i].name)) return i;
    return BG_PLAIN;
}

#endif
