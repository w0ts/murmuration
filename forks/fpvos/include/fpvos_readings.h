/*
 * fpvos_readings.h — what the receiver knows, for another program that shows it (fpvos_front.h). Two files, once a second while one asks, and
 * at once when the picture is lost or comes back:
 *
 *   run/fpvos/readings   "key=value" a line. What is not known has no line
 *     linked=1  pairing=1    a link; answers air units in pairing mode
 *     channel=15  mhz=5839  width=20 (MHz)  mcs=3
 *     ants=12                bits: the antennas that are added up, lane 0 is 1
 *     levels=-70,-,-61,-64   of lanes 0..3, dBm
 *     quality=97             0..100, as DJI's OSD has it: 80 where 1 in 100 blocks of the last second was lost, 55 where 5 were, 20 where 20 were
 *     kbps=24310  fps=60  latency=28 (ms)  picture=1280x720@60
 *     last=MS                when the last picture came. None yet in this link: no line
 *     screen=59.940          the panel's refreshes a second
 *     armed=1                the aircraft, 0: disarmed. May be concluded, from the text on its OSD or the air unit's power
 *     fc_armed=1             the same by the flight controller's own word alone, no older than 3 s (fpvos_fc_said.h). No line: it is not known
 *     power=200 (mW)  air_temp=62 (C)  model=...    the air unit's
 *     warn=...               the goggles' heat, as long as it lasts
 *     hud=1                  the fpvOS HUD is on the picture: other signs would be there twice
 *     at=MS                  when this was written, the last line. All times: CLOCK_MONOTONIC
 *   run/fpvos/letters    the flight controller's OSD: "at=MS cols=53 rows=20\n", then the letters row by row, two bytes each: letter, font page
 *
 * Pure logic with no I/O or clock.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_READINGS_H
#define FPVOS_READINGS_H

#include <limits.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

#include "ar8030_osd.h"

#define FPVOS_READ_NONE INT_MIN
#define FPVOS_READ_TEXT 640

typedef struct {
    int linked, pairing, hud;
    int channel, mhz, width, mcs, quality, kbps, fps, latency, armed, fc_armed, power, air_temp; /* FPVOS_READ_NONE: not known */
    unsigned ants;
    uint32_t levels;                        /* dBm + 128 of lanes 0..3, 8 bits each; 0: not known */
    unsigned video_width, video_height, video_fps; /* 0: not known */
    int64_t last_ms;                        /* 0: none */
    double screen_hz;                       /* 0: not known */
    const char *model, *warn;               /* NULL or "": none */
} fpvos_readings;

/* `used`: so far; more than cap: it does not fit */
static inline size_t fpvos_read_put(char *out, size_t cap, size_t used, const char *fmt, ...) __attribute__((format(printf, 4, 5)));
static inline size_t fpvos_read_put(char *out, size_t cap, size_t used, const char *fmt, ...) {
    if (used >= cap) return used;
    va_list a;
    va_start(a, fmt);
    const int n = vsnprintf(out + used, cap - used, fmt, a);
    va_end(a);
    return n < 0 ? cap : used + (size_t)n;
}
static inline size_t fpvos_read_int(char *out, size_t cap, size_t used, const char *key, int v) {
    return v == FPVOS_READ_NONE ? used : fpvos_read_put(out, cap, used, "%s=%d\n", key, v);
}
/* A text of the air unit's: one line, printable */
static inline size_t fpvos_read_word(char *out, size_t cap, size_t used, const char *key, const char *v) {
    if (!v || !v[0]) return used;
    used = fpvos_read_put(out, cap, used, "%s=", key);
    for (; *v; v++) used = fpvos_read_put(out, cap, used, "%c", *v >= 32 && *v < 127 ? *v : ' ');
    return fpvos_read_put(out, cap, used, "\n");
}

/* Its length, 0: it does not fit */
static inline size_t fpvos_readings_text(char *out, size_t cap, const fpvos_readings *r, int64_t now_ms) {
    size_t n = fpvos_read_put(out, cap, 0u, "linked=%d\n", r->linked != 0);
    if (r->pairing) n = fpvos_read_put(out, cap, n, "pairing=1\n");
    n = fpvos_read_int(out, cap, n, "channel", r->channel);
    n = fpvos_read_int(out, cap, n, "mhz", r->mhz);
    n = fpvos_read_int(out, cap, n, "width", r->width);
    n = fpvos_read_int(out, cap, n, "mcs", r->mcs);
    n = fpvos_read_put(out, cap, n, "ants=%u\n", r->ants);
    for (unsigned i = 0u; r->levels && i < 4u; i++) {
        const int raw = (int)(r->levels >> 8u * i & 0xffu);
        n = fpvos_read_put(out, cap, n, "%s", i ? "," : "levels=");
        n = raw ? fpvos_read_put(out, cap, n, "%d", raw - 128) : fpvos_read_put(out, cap, n, "-");
    }
    if (r->levels) n = fpvos_read_put(out, cap, n, "\n");
    n = fpvos_read_int(out, cap, n, "quality", r->quality);
    n = fpvos_read_int(out, cap, n, "kbps", r->kbps);
    n = fpvos_read_int(out, cap, n, "fps", r->fps);
    n = fpvos_read_int(out, cap, n, "latency", r->latency);
    if (r->video_width) n = fpvos_read_put(out, cap, n, "picture=%ux%u@%u\n", r->video_width, r->video_height, r->video_fps);
    if (r->last_ms) n = fpvos_read_put(out, cap, n, "last=%lld\n", (long long)r->last_ms);
    if (r->screen_hz > 0.0) n = fpvos_read_put(out, cap, n, "screen=%.3f\n", r->screen_hz);
    n = fpvos_read_int(out, cap, n, "armed", r->armed);
    n = fpvos_read_int(out, cap, n, "fc_armed", r->fc_armed);
    n = fpvos_read_int(out, cap, n, "power", r->power);
    n = fpvos_read_int(out, cap, n, "air_temp", r->air_temp);
    n = fpvos_read_word(out, cap, n, "model", r->model);
    n = fpvos_read_word(out, cap, n, "warn", r->warn);
    if (r->hud) n = fpvos_read_put(out, cap, n, "hud=1\n");
    n = fpvos_read_put(out, cap, n, "at=%lld\n", (long long)now_ms);
    return n < cap ? n : 0u;
}

#define FPVOS_LETTERS_MOST (64u + 2u * AR8030_OSD_ROWS * AR8030_OSD_COLS)
static inline size_t fpvos_letters_text(uint8_t *out, const ar8030_osd_screen *s, int64_t now_ms) {
    size_t n = (size_t)snprintf((char *)out, 64u, "at=%lld cols=%d rows=%d\n", (long long)now_ms, AR8030_OSD_COLS, AR8030_OSD_ROWS);
    for (int r = 0; r < AR8030_OSD_ROWS; r++)
        for (int k = 0; k < AR8030_OSD_COLS; k++) {
            out[n++] = s->cell[r][k];
            out[n++] = s->attr[r][k] & 3u;
        }
    return n;
}

#endif /* FPVOS_READINGS_H */
