/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "ground.h"

#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "radio_obey.h"

ground ground_of(const dji_status *s, int lost_ok) {
    if (s->linked == 1) return GROUND_LINKED;
    if (s->linked != 0 || s->lost < 0) return GROUND_UNKNOWN;
    return s->lost && s->lost != lost_ok ? GROUND_LOST : GROUND_FREE;
}

int ground_good_for(ground why, int losses) { return why == GROUND_FREE || losses < 0 || losses == INT_MAX ? 0 : losses + (why != GROUND_LOST); }

int ground_after(int lost_ok, int good_for, int lost) { return lost > 0 && lost <= good_for ? lost : lost_ok; }

int ground_load(const char *path, const char *boot) {
    char text[128], by[64], v[12], *end;
    if (!boot[0] || radio_read(path, text, sizeof text) <= 0 || !radio_field(text, "boot", by, sizeof by) || strcmp(by, boot)) return 0;
    if (!radio_field(text, "lost", v, sizeof v) || !v[0]) return 0;
    const long n = strtol(v, &end, 10);
    return *end || n < 0 || n > INT_MAX ? 0 : (int)n;
}

int ground_keep(const char *path, const char *boot, int lost_ok) {
    char text[128];
    snprintf(text, sizeof text, "boot=%s\nlost=%d\n", boot, lost_ok);
    return radio_text_store(path, text);
}

const char *ground_title(ground g, const char *aircraft, char *out, int cap) {
    const char *who = aircraft[0] ? aircraft : "A DJI aircraft";
    if (g == GROUND_LINKED) snprintf(out, (size_t)cap, "%s is connected", who);
    else if (g == GROUND_LOST) snprintf(out, (size_t)cap, "%s lost its connection", who);
    else snprintf(out, (size_t)cap, "A DJI aircraft may be connected");
    return out;
}
