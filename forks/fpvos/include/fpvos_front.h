/*
 * fpvos_front.h — run/fpvos/front: what another program shows and does for the session, a home screen for one. A line each, "key=1":
 *
 *   readings   wants run/fpvos/readings and run/fpvos/letters (fpvos_readings.h)
 *   signs      shows the link's signal and bitrate:       DJI's go away (preload/stock_osd.c)
 *   battery    shows the goggles' battery:                likewise
 *   rec        shows that the goggles record:             likewise
 *   recorder   starts and ends recordings by itself:      ours leaves that alone (preload/record.c)
 *   keys       reads up, down and right by itself:       they are kept from DJI's UI (service/fpvos_join_front.h), and
 *              the fpvOS UI is its HUD alone, without menu (fpvos_ui.h)
 *              Whoever does that may also ask a session to pair: "1" in run/fpvos/pair
 *   again      starts a killed session anew:              DJI's firmware is not put back in between, for FPVOS_FRONT_AGAIN_MS
 *              at most (preload/guard.c)
 *   osd=S      takes the flight controller's OSD off the screen after so many seconds without new data, "osd=off": never. 3 without this
 *   at=MS      when this was written, CLOCK_MONOTONIC. The last line
 *
 * Without the file nothing is different. It has to be written anew at least once a second (as a whole: rename()): one from a program that crashed or
 * hangs does not count any more, and the pilot gets our own signs back.
 *
 * Pure logic with no I/O or clock but for fpvos_front_read().
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_FRONT_H
#define FPVOS_FRONT_H

#include <fcntl.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define FPVOS_FRONT_OLD_MS   2500
#define FPVOS_OSD_OLD_S      3
#define FPVOS_OSD_LATE_US    500000u
#define FPVOS_FRONT_AGAIN_MS 10000 /* a session has the lock some seconds after it was asked for */

typedef struct { int readings, signs, battery, rec, recorder, keys, again, osd_s /* -1: never, 0: not said */; } fpvos_front; /* all 0: there is none */

static inline const char *fpvos_front_line(const char *text, const char *key) {
    const size_t n = strlen(key);
    for (const char *p = text; p; p = strchr(p, '\n'), p = p ? p + 1 : NULL)
        if (!strncmp(p, key, n) && p[n] == '=') return p + n + 1;
    return NULL;
}
static inline int fpvos_front_has(const char *text, const char *key) {
    const char *v = fpvos_front_line(text, key);
    return v && v[0] == '1' && v[1] == '\n';
}

static inline fpvos_front fpvos_front_of(const char *text, int64_t now_ms) {
    fpvos_front f = { 0 };
    const char *at = fpvos_front_line(text, "at");
    char *end = NULL;
    const int64_t ms = at ? strtoll(at, &end, 10) : 0;
    if (!at || end == at || *end != '\n' || now_ms < ms || now_ms - ms >= FPVOS_FRONT_OLD_MS) return f;
    f.readings = fpvos_front_has(text, "readings");
    f.signs = fpvos_front_has(text, "signs");
    f.battery = fpvos_front_has(text, "battery");
    f.rec = fpvos_front_has(text, "rec");
    f.recorder = fpvos_front_has(text, "recorder");
    f.keys = fpvos_front_has(text, "keys");
    f.again = fpvos_front_has(text, "again");
    const char *osd = fpvos_front_line(text, "osd");
    const long s = osd ? strtol(osd, &end, 10) : 0;
    f.osd_s = osd && !strncmp(osd, "off\n", 4) ? -1 : s >= FPVOS_OSD_OLD_S && s <= 60 && *end == '\n' ? (int)s : 0;
    return f;
}

/* One that does not change comes once a second and a little later (Betaflight, INAV), so 3 s bear two of them lost in a row. No shorter
 * one: it would go now and then on a good link. at_us: when the last one came, 0: none yet */
static inline int fpvos_osd_is_old(const fpvos_front *f, uint64_t at_us, uint64_t now_us) {
    const uint64_t s = f->osd_s > 0 ? (uint64_t)f->osd_s : FPVOS_OSD_OLD_S;
    return f->osd_s >= 0 && at_us && now_us > at_us && now_us - at_us >= s * 1000000u + FPVOS_OSD_LATE_US;
}

/* No session, and its firmware is still on the radio. 1: not put back yet, who starts another one is at it. *since: when that began, 0 before; now_ms > 0 */
static inline int fpvos_front_keeps(const fpvos_front *f, int64_t *since, int64_t now_ms) {
    if (!f->again) return 0;
    if (!*since) *since = now_ms;
    return now_ms - *since < FPVOS_FRONT_AGAIN_MS;
}

static inline fpvos_front fpvos_front_read(const char *path) {
    char text[256];
    struct timespec t;
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return (fpvos_front){ 0 };
    const ssize_t n = read(fd, text, sizeof text - 1u);
    close(fd);
    text[n > 0 ? n : 0] = 0;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return fpvos_front_of(text, (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000);
}

#endif /* FPVOS_FRONT_H */
