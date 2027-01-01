/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* gate.h: whether DJI's camera may be restarted and code loaded into DJI's media server now.
 *
 * The media server draws the picture of an aircraft on DJI's link, and DJI's remote goes through the goggles. So nothing
 * is touched while an aircraft is linked or armed, or was armed when it was lost, nor while nothing is said of the link; nor while a receiver of ours has the
 * radio (its aircraft may be flying); nor while the camera view is open, or was a moment ago.
 *
 * What is known comes from Home: run/radio/dji (its preload/dji_say.h), run/radio/want and the receivers' locks. No Home,
 * no DJI user interface, or a file of another one: not known. Files only, so a host test can drive it. */
#ifndef RVW_GATE_H
#define RVW_GATE_H

#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <unistd.h>

#include "radio_want.h"
#include "tg_dji.h"

/* DJI's service still closes the view and gives its planes back after it says "off" (1.5 s: camera_view.h, CV_SETTLE_MS) */
#define GATE_SETTLE_MS 2500
#define GATE_LOOK_MS   1000             /* between two looks while something is in the way */

enum { GATE_FREE, GATE_VIEW, GATE_AIRCRAFT, GATE_LOST, GATE_UNKNOWN, GATE_RECEIVER };

/* For the settings' row, 95 bytes at most (tg_status.h) */
static inline const char *gate_says(int why) {
    static const char *const says[] = {
        [GATE_FREE] = "Cameras restarting, about 10 seconds",
        [GATE_VIEW] = "Applies when the camera view is closed",
        [GATE_AIRCRAFT] = "Applies when the DJI drone is disconnected",
        [GATE_LOST] = "Applies later: DJI drone lost while armed",
        [GATE_UNKNOWN] = "Applies when no DJI drone is connected. Status unknown",
        [GATE_RECEIVER] = "Applies when the receiver is off",
    };
    return says[why];
}

/* One number of run/radio/dji; -1 is its "not known", and so is a missing line */
static inline int gate_number(const char *text, const char *key) {
    char v[16], *end;
    if (!radio_field(text, key, v, sizeof v) || !v[0]) return -1;
    const long n = strtol(v, &end, 10);
    return *end || n < 0 || n > 1000000 ? -1 : (int)n;
}

/* text: run/radio/dji, "" when there is none. ui: the pid of DJI's user interface, 0: it does not run */
static inline int gate_link(const char *text, const char *boot, int ui) {
    char of[64];
    if (!boot[0] || ui <= 0 || !radio_field(text, "boot", of, sizeof of) || strcmp(of, boot) || gate_number(text, "pid") != ui)
        return GATE_UNKNOWN;
    const int linked = gate_number(text, "linked"), armed = gate_number(text, "armed");
    const int lost = gate_number(text, "lost");
    if (linked == 1 || armed == 1) return GATE_AIRCRAFT;
    if (linked == 0 && lost > 0) return gate_number(text, "aloft") > 0 ? GATE_LOST : GATE_FREE;
    return linked == 0 && armed == 0 && lost == 0 ? GATE_FREE : GATE_UNKNOWN;
}

/* Held by a process, or in a state nobody can tell: both are "yes" (Home's radio.c) */
static inline int gate_locked(const char *path) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return errno != ENOENT;
    const int held = flock(fd, LOCK_SH | LOCK_NB) != 0;
    close(fd);
    return held;
}

/* root: /data/tinkerglass. One that is asked for counts, too: it is on its way */
static inline int gate_receiver(const char *root, const char *boot) {
    static const char *const locks[] = {
        "data/analog/service.lock", "run/twotoz_analog/view.lock", "run/fpvos/view.lock", "run/open_ofdm/view.lock",
    };
    char path[400], text[512];
    snprintf(path, sizeof path, "%s/" RADIO_WANT_FILE, root);
    if (radio_read(path, text, sizeof text) > 0 && strcmp(radio_want_parse(text, boot).source, RADIO_NONE)) return 1;
    for (size_t i = 0; i < sizeof locks / sizeof *locks; i++) {
        snprintf(path, sizeof path, "%s/%s", root, locks[i]);
        if (gate_locked(path)) return 1;
    }
    return 0;
}

/* Everything but the view */
static inline int gate_look(const char *root, const char *boot, int ui) {
    char path[400], text[512];
    snprintf(path, sizeof path, "%s/" RADIO_FLYING_FILE, root);
    if (access(path, F_OK) == 0) return GATE_AIRCRAFT;
    snprintf(path, sizeof path, "%s/run/radio/dji", root);
    if (radio_read(path, text, sizeof text) <= 0) text[0] = 0;
    (void)tg_dji_weigh(text, tg_dji_now_ms());      /* an old word may warn, never clear */
    const int link = gate_link(text, boot, ui);
    if (link != GATE_FREE) return link;
    return gate_receiver(root, boot) ? GATE_RECEIVER : GATE_FREE;
}

/* Home is asked to close its room, or not to open it: DJI's video service has started anew and has lost our part, which only comes in
 * while the view is closed. Not for the sake of anything else that is in the way: Home would lose its room for nothing */
static inline int gate_asks_home(int lacks_part, int why) { return lacks_part && (why == GATE_FREE || why == GATE_VIEW); }

/* The view was closed long enough. Looks further apart than 3 s begin anew: it may have been open in between */
typedef struct { int64_t since, looked; } gate_view;

static inline int gate_view_settled(gate_view *v, int open, int64_t now) {
    if (open || !v->looked || now - v->looked > 3 * GATE_LOOK_MS) v->since = now;
    v->looked = now;
    return !open && now - v->since >= GATE_SETTLE_MS;
}

#endif
