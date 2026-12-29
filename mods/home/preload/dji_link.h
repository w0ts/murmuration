/*
 * dji_link.h: what DJI's own radio link is set to, for our Right panel (dji_link.c). Pure, so a host test can drive it.
 *
 *   run/radio/dji_link_wish   Home's, while the panel is open: boot= open=<until> seq= until= and one <key>=<row>
 *   run/radio/dji_link        ours: boot= seq=<the last wish that was looked at> tried=<the last one that was only logged>, and
 *                             <key>=<row that is set, or -1> <key>.all=<name>|... <key>.locked=1, at=
 *
 * power has no .all: it is shown and never changed. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_DJI_LINK_H
#define HOME_DJI_LINK_H

#include "dji_ours.h"

typedef enum { LINK_CHANNEL, LINK_CHOICE, LINK_BAND, LINK_WIDTH, LINK_RACE, LINKS } link_what;
/* The rows of DJI's own menus, in their order; `from`: DJI's value of the first one */
static const struct { const char *key, *names; int rows, from; } LINK[LINKS] = {
    [LINK_CHANNEL] = { "channel", NULL, 0, 0 },         /* as many as this aircraft says */
    [LINK_CHOICE] = { "choice", "DJI chooses|By hand", 2, 1 },
    [LINK_BAND] = { "band", "Both|2.4 GHz|5.8 GHz", 3, 0 },
    [LINK_WIDTH] = { "bandwidth", "60 MHz|40 MHz|20 MHz|10 MHz", 4, 1 },
    [LINK_RACE] = { "race", "Off|On", 2, 0 },
};
enum { LINK_CHANNELS = 8, LINK_TEXT = 600 };

typedef struct { int value[LINKS], channels, power, air_unit, armed; } link_values;      /* below 0: not known */
typedef struct { int what, row; unsigned seq; int64_t open; } link_wish;

static inline int link_rows(link_what what, const link_values *v) {
    if (what == LINK_CHANNEL) return v->air_unit && v->channels > 0 && v->channels <= LINK_CHANNELS ? v->channels : 0;
    if (what == LINK_RACE && !v->air_unit) return 0;
    return LINK[what].rows;
}

static inline int link_row(link_what what, const link_values *v) {
    const int row = v->value[what] - LINK[what].from;
    return v->value[what] >= 0 && row >= 0 && row < link_rows(what, v) ? row : -1;
}

static inline link_wish link_wish_parse(const char *text, const char *boot, int64_t now) {
    link_wish w = { -1, 0, 0, 0 };
    char b[64];
    if (!boot[0] || !radio_field(text, "boot", b, sizeof b) || strcmp(b, boot)) return w;
    const int64_t open = ours_number(text, "open", 0), seq = ours_number(text, "seq", 0), until = ours_number(text, "until", 0);
    if (open > now && open - now <= OURS_WISH_MS) w.open = open;
    if (seq <= 0 || seq > INT32_MAX) return w;
    w.seq = (unsigned)seq;
    if (now >= until || until - now > OURS_WISH_MS) return w;
    for (int i = 0; i < LINKS; i++) {
        const int64_t row = ours_number(text, LINK[i].key, -1);
        if (row < 0 || row > 63) continue;
        if (w.what >= 0) { w.what = -1; break; }
        w.what = i;
        w.row = (int)row;
    }
    return w;
}

/* Never while the aircraft is armed, or nobody knows. A channel only where it is chosen by hand */
static inline int link_locked(link_what what, const link_values *v) {
    return v->armed != 0 || (what == LINK_CHANNEL && link_row(LINK_CHOICE, v) == 0);
}

static inline void link_say(char *out, size_t cap, const link_values *v, unsigned seq, unsigned tried) {
    size_t n = (size_t)snprintf(out, cap, "seq=%u\ntried=%u\n", seq, tried);
    for (int i = 0; i < LINKS && n < cap; i++) {
        const int rows = link_rows((link_what)i, v);
        if (!rows || v->value[i] < 0) continue;
        n += (size_t)snprintf(out + n, cap - n, "%s=%d\n%s.all=", LINK[i].key, link_row((link_what)i, v), LINK[i].key);
        if (LINK[i].names && n < cap) n += (size_t)snprintf(out + n, cap - n, "%s\n", LINK[i].names);
        for (int c = 1; !LINK[i].names && c <= rows && n < cap; c++) n += (size_t)snprintf(out + n, cap - n, "%d%s", c, c < rows ? "|" : "\n");
        if (link_locked((link_what)i, v) && n < cap) n += (size_t)snprintf(out + n, cap - n, "%s.locked=1\n", LINK[i].key);
    }
    if (v->power >= 0 && n < cap) snprintf(out + n, cap - n, "power=%d\n", v->power);
}

#endif
