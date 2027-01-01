/*
 * radio_drone.h — what the drone that is on keeps for itself, over the receiver's own settings.
 *
 * Only the home screen writes run/radio/drone, before each request in run/radio/want, and removes it when no receiver runs or the drone
 * keeps nothing. The original is the home screen's; the same file is in the receivers that read it.
 *
 *   boot=<boot id>  source=<name>  channel=<label>  drone=<n>      as in the request, one per line
 *   <key>=<value>                                                  the receiver's own keys and values
 *   end=1                                                          the last line
 *
 * It is for one receiver on one channel. A file for another one, from before the last restart, cut short or too long is as none: the
 * receiver's own settings count. So does each value that the receiver does not take. Nothing here is written to the receiver's settings.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RADIO_DRONE_H
#define RADIO_DRONE_H

#include "radio_want.h"

#define RADIO_DRONE_FILE "run/radio/drone"  /* under /data/tinkerglass */
#define RADIO_DRONE_MAX  1024

/* Whether this text is whole, and for this receiver on this channel */
static inline int radio_drone_is_for(const char *text, const char *boot, const char *me, const char *channel) {
    static const char end[] = "\nend=1\n";
    const size_t n = strlen(text), e = sizeof end - 1;
    char v[64];
    if (!boot[0] || n < e || strcmp(text + n - e, end) != 0) return 0;
    if (!radio_field(text, "boot", v, sizeof v) || strcmp(v, boot) != 0) return 0;
    if (!radio_field(text, "source", v, sizeof v) || strcmp(v, me) != 0) return 0;
    return radio_field(text, "channel", v, sizeof v) && !strcmp(v, channel);
}

/* 1: out is what counts for this receiver now. 0: nothing does, and out is "" */
static inline int radio_drone_load(const char *path, const char *boot, const char *me, const char *channel, char out[RADIO_DRONE_MAX]) {
    const long n = radio_read(path, out, RADIO_DRONE_MAX);
    /* a 0 inside: not ours */
    if (n > 0 && strlen(out) == (size_t)n && radio_drone_is_for(out, boot, me, channel)) return 1;
    out[0] = 0;
    return 0;
}

#endif /* RADIO_DRONE_H */
