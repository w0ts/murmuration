/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "status.h"

#include <stdio.h>
#include <string.h>

rx_status status_parse(const char *text) {
    rx_status s = { .video = -1, .signal = -1, .armed = -1 };
    for (const char *p = text; *p; p += strcspn(p, "\n"), p += *p == '\n') {
        int v;
        if (sscanf(p, "at=%lld", &s.at) == 1) continue;
        if (sscanf(p, "source=%15[^\n]", s.source) == 1 || sscanf(p, "channel=%7[^\n]", s.channel) == 1) continue;
        if (sscanf(p, "mhz=%d", &v) == 1) s.mhz = v;
        else if (sscanf(p, "video=%d", &v) == 1 && (v == 0 || v == 1)) s.video = v;
        else if (sscanf(p, "signal=%d", &v) == 1 && v >= 0 && v <= STATUS_BARS) s.signal = v;
        else if (sscanf(p, "armed=%d", &v) == 1 && (v == 0 || v == 1)) s.armed = v;
    }
    return s;
}

int status_is(const rx_status *s, const char *source, const char *channel) {
    return s->source[0] && !strcmp(s->source, source) && !strcmp(s->channel, channel);
}

dji_status dji_parse(const char *text, const char *boot) {
    const dji_status none = { .linked = -1, .armed = -1, .lost = -1, .losses = -1, .signal = -1 };
    dji_status s = none;
    char by[64] = "";
    for (const char *p = text; *p; p += strcspn(p, "\n"), p += *p == '\n') {
        int v;
        if (sscanf(p, "boot=%63[^\n]", by) == 1 || sscanf(p, "aircraft=%23[^\n]", s.aircraft) == 1) continue;
        if (sscanf(p, "linked=%d", &v) == 1 && (v == 0 || v == 1)) s.linked = v;
        else if (sscanf(p, "pid=%d", &v) == 1) s.pid = v;
        else if (sscanf(p, "lost=%d", &v) == 1 && v >= 0) s.lost = v;
        else if (sscanf(p, "losses=%d", &v) == 1 && v >= 0) s.losses = v;
        else if (sscanf(p, "armed=%d", &v) == 1 && (v == 0 || v == 1)) s.armed = v;
        else if (sscanf(p, "signal=%d", &v) == 1 && v >= 0 && v <= STATUS_BARS) s.signal = v;
    }
    if (s.losses < s.lost) s.losses = s.lost;
    return by[0] && !strcmp(by, boot) ? s : none;
}
