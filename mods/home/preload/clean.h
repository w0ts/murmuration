/*
 * clean.h: whose picture is on the screen, and which of DJI's own signs go for it (clean.c).
 *
 *   run/display/gui_hide     the line of the program that shows a picture. The player's has CLEAN_PLAYER before its keys
 *   run/display/gui_hidden   core.display's: there for as long as that program lives and holds the first one
 *   run/radio/want           Home's: a receiver is asked for
 *   run/radio/strip          Home's: battery=1: the goggles' battery is in our strip, or warned of there
 *
 *                            recording=1: the running recording is in it. DJI's sign of its own recorder goes then
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_CLEAN_H
#define HOME_CLEAN_H

#include <string.h>

#include "dji_ours.h"

#define CLEAN_PLAYER " player keys="
enum {
    CLEAN_SIGNS = 1,        /* the centre point, the lines, the frame, what is left on the cards */
    CLEAN_BATTERY = 2,      /* the goggles' battery */
    CLEAN_ALL = 4,          /* DJI's whole layer of signs, and the two notes about a DJI aircraft that is not there */
    CLEAN_RECORDING = 8,    /* the sign of the goggles' own recorder. fpvOS hides it itself */
    CLEAN_TIPS = 16,        /* DJI's tips. HDZero's stock_ui.c hides that group itself */
    CLEAN_FRESH_MS = 1000,  /* our own thread says it each 0.25 s. Older: it stands still, and nothing is hidden */
};

static inline int clean_is_player(const char *line) {
    const char *at = strstr(line, CLEAN_PLAYER);
    return at && at < line + strcspn(line, "\n");
}

/* line: NULL while nobody shows a picture */
static inline int clean_what(const char *line, int receiver, const char *source, const char *strip, int64_t now) {
    if (!line) return 0;
    if (clean_is_player(line)) return CLEAN_SIGNS | CLEAN_BATTERY | CLEAN_ALL | CLEAN_TIPS;
    if (!receiver) return 0;                        /* a computer's screen, say */
    const int64_t at = ours_number(strip, "at", -1);
    const int told = at >= 0 && now >= at && now - at < OURS_STRIP_MS;
    return CLEAN_SIGNS | (strcmp(source, "open_ofdm") ? CLEAN_TIPS : 0) | (told && ours_number(strip, "battery", 0) == 1 ? CLEAN_BATTERY : 0) |
           (told && strcmp(source, "fpvos") && ours_number(strip, "recording", 0) == 1 ? CLEAN_RECORDING : 0);
}

/* linked: 1, 0, -1 when nobody knows. battery: the goggles', percent. With a low one DJI's sign of it stays, and so its layer */
static inline int clean_now(int what, int linked, int battery) {
    if (linked != 0) return 0;
    return battery > OURS_LOW ? what : what & (CLEAN_SIGNS | CLEAN_RECORDING | CLEAN_TIPS);
}

#endif
