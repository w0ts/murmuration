/*
 * alone.h: a receiver is still asked for, but no home screen lives. Only Home takes a request back or serves
 * it again; until then nobody gives the radio back to DJI. core.display starts Home again, hidden.
 *
 *  - Not in a gap: ALONE_MS without a break, added up in rounds, each for ALONE_ROUND_MS at most (when the whole
 *    goggles stand still, no time passes). A Home that was asked for gets ALONE_COMES_MS to come first.
 *  - Not in a loop: each start makes the next wait ten times as long, and display.c counts them since power-on,
 *    together with those after a hang.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef ALONE_H
#define ALONE_H

#include <stdint.h>
#include <string.h>

#define ALONE_LOOK_MS  200
#define ALONE_ROUND_MS 400
#define ALONE_MS       1000
#define ALONE_COMES_MS 3000

typedef struct { int64_t at; long quiet_ms, wait_ms; } alone_watch;

/* The value of a line of run/radio/want (mods/home/radio/radio_want.h); its length, or -1 */
static inline long alone_field(const char *text, const char *key, const char **value) {
    const size_t k = strlen(key);
    for (const char *p = text; p && *p; p = strchr(p, '\n') ? strchr(p, '\n') + 1 : NULL) {
        if (strncmp(p, key, k) || p[k] != '=') continue;
        *value = p + k + 1;
        return (long)strcspn(*value, "\n");
    }
    return -1;
}

/* A whole request of this power-on that names a receiver */
static inline int alone_wanted(const char *text, const char *boot) {
    const char *v;
    long n = alone_field(text, "boot", &v);
    if (!boot[0] || n != (long)strlen(boot) || memcmp(v, boot, (size_t)n)) return 0;
    if (alone_field(text, "mhz", &v) <= 0) return 0;         /* the last line */
    n = alone_field(text, "source", &v);
    return n > 0 && !(n == 4 && !memcmp(v, "none", 4));
}

/* A look. 1: it is time to start Home */
static inline int alone_look(alone_watch *w, int64_t now, int no_home) {
    const int64_t gone = now - w->at;
    w->at = now;
    if (!w->wait_ms) w->wait_ms = ALONE_MS;
    if (!no_home) w->quiet_ms = 0;
    else w->quiet_ms += gone < 0 ? 0 : gone > ALONE_ROUND_MS ? ALONE_ROUND_MS : (long)gone;
    return w->quiet_ms >= w->wait_ms;
}

static inline void alone_started(alone_watch *w) { w->quiet_ms = 0; w->wait_ms *= 10; }
static inline void alone_not_now(alone_watch *w) { w->quiet_ms = 0; }

#endif
