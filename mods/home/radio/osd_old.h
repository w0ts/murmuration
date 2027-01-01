/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * osd_old.h: when the aircraft's OSD is too old to be shown. The same rule, and the same file, in each receiver that gets it as data.
 *
 * Without new data for the user's "OSD timeout" the OSD leaves the screen, and it is back with the next data, not before: another
 * timeout brings nothing back. The same content once more is new data: only silence makes it old. A flight controller whose screen does
 * not change sends it whole once a second and a little later (Betaflight, INAV as they come), hence OSD_OLD_LATE_MS on top: 3 s bear two
 * of them lost in a row. No shorter timeout: at 2 s a healthy OSD would go some 8 times an hour with 5 % of the screens lost, at 3 s
 * once in two hours (a model, sent 5 to 80 ms late).
 * Only the aircraft's own OSD: our strip and the warnings go by themselves.
 *
 * The setting is one line of OSD_OLD_FILE, which only Home writes (rust/home/src/osd_set.rs) and each receiver reads twice a second or
 * more often. Without the line, or with another value in it: OSD_OLD_MS.
 */
#ifndef OSD_OLD_H
#define OSD_OLD_H

#include <stdint.h>
#include <string.h>

#define OSD_OLD_MS   3000
#define OSD_OLD_LATE_MS 500
#define OSD_OLD_FILE "data/home/osd"        /* under /data/tinkerglass */
#define OSD_OLD_MOST 4097                   /* bytes of it, with the 0 behind */

/* text: of the file. ms, 0: "Off", nothing gets old */
static inline int osd_old_limit(const char *text) {
    static const struct { const char *line; int ms; } all[] = {
        { "timeout=off", 0 }, { "timeout=3", OSD_OLD_MS }, { "timeout=5", 5000 }, { "timeout=10", 10000 },
    };
    for (const char *p = text; *p; p += strcspn(p, "\n"), p += *p == '\n') {
        if (strncmp(p, "timeout=", 8) != 0) continue;
        const size_t n = strcspn(p, "\n");
        for (size_t i = 0; i < sizeof all / sizeof *all; i++) if (n == strlen(all[i].line) && !strncmp(p, all[i].line, n)) return all[i].ms;
        break;
    }
    return OSD_OLD_MS;
}

/* at: when the last data came, 0: none yet; now: both in ms of CLOCK_MONOTONIC. `now` may have been read before `at` */
static inline int osd_is_old(int64_t at, int64_t now, int limit) { return limit > 0 && at > 0 && now - at >= limit + OSD_OLD_LATE_MS; }

#endif
