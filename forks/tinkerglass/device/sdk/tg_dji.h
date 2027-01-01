/*
 * tg_dji.h: how old a word about DJI's link (run/radio/dji) is, and what an old one is still good for.
 *
 * mods/home writes the file from a thread of its own inside DJI's UI (preload/dji.c), also when nothing changes: every 2 s, with
 * at=<ms since power-on> as the last line, in memory (preload/dji_keep.h). When that thread hangs, the UI is stopped, or nothing can be written any more, the words stay
 * and the process may still be there. So an old word may warn, but not clear: "linked", "armed" and "lost" stay, "nobody is linked",
 * "not armed" and "none lost" are taken out of the text. A line that is missing is "not known" to every reader. The same for a file
 * without at= (cut off, or an older Home's) or with a time that is still to come.
 *
 * at= is CLOCK_BOOTTIME, as /proc/uptime: setting the goggles' clock does not touch it, and it goes on in sleep. The same rules in Rust:
 * os/plugins/receivers/src/dji.rs (the services) and rust/home/src/link.rs (Home).
 *
 * Header-only. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef TG_DJI_H
#define TG_DJI_H

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define TG_DJI_OLD_MS   10000       /* five words missed: a UI that is slow for 5 s is not taken for a dead one */
#define TG_DJI_AHEAD_MS 1000
#define TG_DJI_CLOCK    7           /* CLOCK_BOOTTIME, which a strict C hides: it must not become another clock then */

/* Since power-on, ms */
static inline int64_t tg_dji_now_ms(void) {
    struct timespec t;
#ifdef __linux__
    clock_gettime(TG_DJI_CLOCK, &t);
#else
    clock_gettime(CLOCK_MONOTONIC, &t);     /* a computer's tests */
#endif
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* For who writes it: the last line. -1: no room, and the text is as it was */
static inline int tg_dji_stamp(char *text, size_t cap, int64_t now_ms) {
    const size_t n = strlen(text);
    const int k = snprintf(text + n, cap - n, "at=%lld\n", (long long)now_ms);
    if (k > 0 && (size_t)k < cap - n) return 0;
    text[n] = 0;
    return -1;
}

/* Said a moment ago, and whole */
static inline int tg_dji_is_fresh(const char *text, int64_t now_ms) {
    const size_t n = strlen(text);
    if (!n || text[n - 1] != '\n') return 0;
    for (const char *l = text; *l; l += strcspn(l, "\n") + 1) {
        if (strncmp(l, "at=", 3)) continue;
        char *end;
        const long long at = strtoll(l + 3, &end, 10);
        return end != l + 3 && *end == '\n' && at > 0 && at <= now_ms + TG_DJI_AHEAD_MS && now_ms - at <= TG_DJI_OLD_MS;
    }
    return 0;
}

/* A line that only a word of this moment may say */
static inline int tg_dji_clears(const char *line) {
    if (!strncmp(line, "linked=", 7)) return strtol(line + 7, NULL, 10) != 1;
    if (!strncmp(line, "armed=", 6)) return strtol(line + 6, NULL, 10) != 1;
    if (!strncmp(line, "lost=", 5)) return strtol(line + 5, NULL, 10) <= 0;
    if (!strncmp(line, "aloft=", 6)) return strtol(line + 6, NULL, 10) <= 0;
    if (!strncmp(line, "owes=", 5)) return strtol(line + 5, NULL, 10) <= 0;
    return !strncmp(line, "heard=", 6);
}

/* Every reader, right after it has read the file and before it looks at a line. The time is to be taken after the reading.
 * 1: fresh, nothing was changed */
static inline int tg_dji_weigh(char *text, int64_t now_ms) {
    if (tg_dji_is_fresh(text, now_ms)) return 1;
    char *to = text;
    for (const char *l = text; *l; ) {
        const size_t n = strcspn(l, "\n"), whole = n + (l[n] == '\n');
        const int goes = tg_dji_clears(l);
        if (!goes) memmove(to, l, whole);
        l += whole;
        if (!goes) to += whole;
    }
    *to = 0;
    return 0;
}

#endif
