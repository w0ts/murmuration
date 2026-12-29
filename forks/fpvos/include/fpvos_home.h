/*
 * fpvos_home.h — fpvOS under a home screen: which channel it wants, and what it is told of the picture.
 *
 * Only with the home screen installed (radio_managed(), radio_obey.h). run/radio/status, a line each:
 *
 *   source=fpvos  channel=CH 15  mhz=5839  video=0|1  signal=0..4     signal is left out while there is none to tell
 *
 * The session and its receiver write it, one after the other. It goes with the session; what a killed one leaves behind
 * the preload removes (preload/guard.c).
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_HOME_H
#define FPVOS_HOME_H

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_channels.h"
#include "radio_obey.h"
#include "radio_signs.h"
#include "radio_status.h"

#define FPVOS_HOME_ME        "fpvos"
#define FPVOS_HOME_STATUS    "radio/status"     /* in the run directory */

/* "CH 15" as a channel of the list, else -1. We transmit: nothing else is taken. */
static inline int fpvos_home_channel(const char *label) {
    if (strncmp(label, "CH ", 3) != 0 || label[3] < '0' || label[3] > '9') return -1;
    char *end;
    const long ch = strtol(label + 3, &end, 10);
    return !*end && ch < 1000 && fpvos_ch_row((int)ch) >= 0 ? (int)ch : -1;
}

static inline int fpvos_home_status_ours(const char *text) {
    char source[24];
    return radio_field(text, "source", source, sizeof source) && !strcmp(source, FPVOS_HOME_ME);
}

/* level: signal bars 0..4, -1 none. armed: 1, 0, or -1 not known. Called again and again by the receiver itself, though nothing
 * changed (radio_status.h). 0: it says so now, 1: too soon after the last change, ask again, -1: cannot be written. */
static inline int fpvos_home_status_store(const char *run_root, int ch, int video, int level, int armed) {
    char path[320], text[160], old[256], bars[16] = "";
    const int row = fpvos_ch_row(ch);
    if (row < 0 || snprintf(path, sizeof path, "%s/" FPVOS_HOME_STATUS, run_root) >= (int)sizeof path) return -1;
    if (level >= 0) snprintf(bars, sizeof bars, "signal=%d\n", level > 4 ? 4 : level);
    snprintf(text, sizeof text, "source=" FPVOS_HOME_ME "\nchannel=CH %d\nmhz=%d\nvideo=%d\n%s", ch, FPVOS_CH[row].mhz, video != 0, bars);
    struct timespec up;
    clock_gettime(CLOCK_MONOTONIC, &up);
    if (radio_status_end(text, sizeof text, armed, (int64_t)up.tv_sec * 1000 + up.tv_nsec / 1000000) != 0) return -1;
    struct stat st;
    if (radio_read(path, old, sizeof old) > 0 && fpvos_home_status_ours(old) && stat(path, &st) == 0) {
        struct timespec now;
        clock_gettime(CLOCK_REALTIME, &now);
#ifdef __APPLE__
        const struct timespec was = st.st_mtimespec;
#else
        const struct timespec was = st.st_mtim;
#endif
        const long long ms = (long long)(now.tv_sec - was.tv_sec) * 1000 + (now.tv_nsec - was.tv_nsec) / 1000000;
        const int due = radio_status_due(old, text, ms); /* (below 0: the clock was set) */
        if (due <= 0) return due < 0;
    }
    return radio_levels_store(path, text); /* status.tmp, then renamed */
}

/* Only our own: another receiver may have written it since */
static inline void fpvos_home_status_drop(const char *run_root) {
    char path[320], old[256];
    if (snprintf(path, sizeof path, "%s/" FPVOS_HOME_STATUS, run_root) >= (int)sizeof path) return;
    if (radio_read(path, old, sizeof old) > 0 && fpvos_home_status_ours(old)) (void)unlink(path);
}

/* ---- the strip over the picture (radio_signs.h) ---- */

/* What the last receiver of this channel left there: since when there is no picture, 0: there was none to lose. `at`: when it said so.
 * Only the word of just now: a session that was killed long ago leaves the file behind */
#define FPVOS_SIGNS_PAST_MS 10000
static inline int64_t fpvos_home_lost(const char *text, const char *channel, int64_t now, int64_t *at) {
    char is[24], num[24], bars[8];
    *at = 0;
    if (!fpvos_home_status_ours(text) || !radio_field(text, "channel", is, sizeof is) || strcmp(is, channel) != 0 ||
        !radio_field(text, "at", num, sizeof num)) return 0;
    *at = strtoll(num, NULL, 10);
    if (now < *at || now - *at > FPVOS_SIGNS_PAST_MS) return *at = 0;
    if (radio_field(text, "lost", num, sizeof num)) return strtoll(num, NULL, 10);
    return radio_field(text, "link", bars, sizeof bars) ? *at : 0;
}

#define FPVOS_SIGNS_QUIET_MS 1500   /* the receiver writes each second */

/* In the session, every round: while no receiver writes (it starts, or crashed) the strip stays, and says that the signal is lost */
static inline void fpvos_home_signs_keep(int ch) {
    static radio_signs_said said;
    char text[512], channel[16];
    int64_t at = 0, lost = 0;
    const int64_t now = radio_ms();
    if (!radio_managed()) return;
    snprintf(channel, sizeof channel, "CH %d", ch);
    if (radio_read(RADIO_SIGNS, text, sizeof text) > 0) lost = fpvos_home_lost(text, channel, now, &at);
    if (at && now - at < FPVOS_SIGNS_QUIET_MS) return;
    radio_signs s = RADIO_SIGNS_INIT;
    s.source = FPVOS_HOME_ME;
    s.channel = channel;
    s.lost = lost;
    said.at = 0;                        /* the file is another process' as well */
    (void)radio_signs_say(&said, &s, now);
}

/* The antennas in use, as bits of the strip's order: those that give an eighth or more of what the strongest does. share: of the
 * antennas 0 to 3, as the modem combines them. -1: not known. Antennas 2 and 3 come first, as A2 and A3 with the other receivers */
static inline int fpvos_home_ants(const uint32_t share[4]) {
    uint32_t most = 0;
    int bits = 0;
    for (int a = 0; a < 4; a++) if (share[a] > most) most = share[a];
    for (int a = 0; a < 4; a++) if (share[a] && share[a] >= most / 8u) bits |= 1 << (a ^ 2);
    return most ? bits : -1;
}

#endif /* FPVOS_HOME_H */
