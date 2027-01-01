// SPDX-License-Identifier: AGPL-3.0-or-later
/*
 * radio_say.h: what the home screen is told about the picture, in run/radio/status:
 *
 *   source=analog  channel=R5  mhz=5806  video=0|1  signal=0..4  at=<ms>      a line each
 *
 * Made from the viewer's analog.status, by the entry worker (entry.c) and not by the service: so it also goes when the
 * service was killed. It is there only while a channel is being watched: not during a scan, a pause or a start.
 * `at` is the viewer's own time, not the time of this copy: the word of a viewer that hangs grows old, and the home screen
 * asks before it stops analog. Whether the aircraft is armed is never known here, so that is never said (radio_status.h).
 */
#ifndef ANALOG_RADIO_SAY_H
#define ANALOG_RADIO_SAY_H

#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "radio_obey.h"
#include "radio_status.h"
#include "signal_bars.h"

#define SAY_FILE     "run/radio/status"     /* under RADIO_ROOT */
#define SAY_EVERY_MS 2000
#define SAY_WOBBLE   2                      /* dB either way that are no change, as on the HUD */

typedef struct {
    char text[160];         /* what the file says; "": there is none of ours */
    int64_t at;             /* the last write, or the last change of channel */
    char channel[8];
    int clear;              /* this channel had a clear picture: until then the viewer's video=1 only means "not known yet" */
    int heard, db;          /* the level the bars are for */
} radio_say;

/* The file's text for a whole analog.status; "" when that is not about a picture */
static inline void radio_say_text(radio_say *s, const char *me, const char *status, char *out, size_t n)
{
    char channel[sizeof s->channel], mhz[8], video[8], link[8], db[8], at[24], faint[4], bars[40] = "";
    out[0] = 0;
    if (strncmp(status, "state=viewing\n", 14) || !radio_field(status, "channel", channel, sizeof channel) || !channel[0] ||
        !radio_field(status, "freq_mhz", mhz, sizeof mhz) || !radio_field(status, "video", video, sizeof video)) {
        s->channel[0] = 0;
        return;
    }
    if (strcmp(channel, s->channel)) {
        snprintf(s->channel, sizeof s->channel, "%s", channel);
        s->clear = s->heard = 0;
    }
    if (radio_field(status, "link", link, sizeof link) && atoi(link)) s->clear = 1;
    const int picture = s->clear && atoi(video);
    if (radio_field(status, "signal_db", db, sizeof db)) {
        const int now = atoi(db);
        if (!s->heard || abs(now - s->db) > SAY_WOBBLE) s->db = now;
        s->heard = 1;
        const int weak = radio_field(status, "weak", faint, sizeof faint) && atoi(faint);    /* something is there: never "nothing" */
        const int n4 = picture ? signal_bars(s->db) : 0;                                     /* as the HUD: no picture, no bars */
        snprintf(bars, sizeof bars, "signal=%d\n", weak && !n4 ? 1 : n4);
    }
    const int k = snprintf(out, n, "source=%s\nchannel=%s\nmhz=%d\nvideo=%d\n%s", me, channel, atoi(mhz), picture, bars);
    if (k < 0 || (size_t)k >= n || radio_status_end(out, n, -1, radio_field(status, "at", at, sizeof at) ? strtoll(at, NULL, 10) : 0) != 0) out[0] = 0;
}

/* The file goes, unless another receiver has written it meanwhile. 0, or -1 */
static inline int radio_say_clear(const char *path, const char *me)
{
    char text[256], source[24];
    if (radio_read(path, text, sizeof text) < 0) return errno == ENOENT ? 0 : -1;
    if (radio_field(text, "source", source, sizeof source) && strcmp(source, me)) return 0;
    return unlink(path) == 0 || errno == ENOENT ? 0 : -1;
}

/* Another channel was asked for, or none: what the viewer says from now on is about the old one for up to a second (the
 * service lets the old picture end first), so nothing is written for SAY_EVERY_MS */
static inline int radio_say_forget(radio_say *s, const char *path, const char *me, int64_t now)
{
    const int there = s->text[0] != 0;
    *s = (radio_say){ .at = now };
    return there ? radio_say_clear(path, me) : 0;
}

/* Every round. status: analog.status, or "" when no service runs or its word is old. now: a clock in ms that never goes back.
 * 0, or -1: could not be written or removed */
static inline int radio_say_step(radio_say *s, const char *path, const char *me, const char *status, int64_t now)
{
    char text[sizeof s->text];
    radio_say_text(s, me, status, text, sizeof text);
    if (!text[0] && !s->text[0]) return 0;
    if (!text[0]) {
        s->text[0] = 0;
        return radio_say_clear(path, me);
    }
    if (s->text[0] ? radio_status_due(s->text, text, now - s->at) != 1 : s->at && now - s->at < SAY_EVERY_MS) return 0;
    s->at = now;
    if (radio_levels_store(path, text) != 0) return -1;     /* whole, by a rename */
    snprintf(s->text, sizeof s->text, "%s", text);
    return 0;
}

#endif
