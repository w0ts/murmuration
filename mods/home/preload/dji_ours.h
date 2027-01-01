/*
 * dji_ours.h: DJI's own link as one more receiver of ours (dji_ours.c). What its values look like in Home's strip, when one of
 * DJI's own signs may be hidden, and what a wish for the brightness, the enhanced display or the defogging fan has to look like.
 *
 *   run/radio/signs     what the strip shows, the same file as every receiver writes: source=dji link= kbps= latency= aircraft= at=
 *                       After a link that had settled is gone, for OURS_LOST_MS: source=dji lost=<since> at=
 *   run/radio/strip     Home's: up=1, and which signs are in the strip (bitrate, link, battery), at=
 *   run/radio/dji_wish  Home's: boot= seq= until= and one of brightness=0..6, enhanced=0|1, defog=0|1
 *   run/radio/dji_has   ours: boot= seq=<the last wish that was looked at> brightness= enhanced= defog=
 *                       Below 0: DJI does not say it
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_DJI_OURS_H
#define HOME_DJI_OURS_H

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "dji_say.h"
#include "radio_want.h"

enum { OURS_BITRATE = 1, OURS_LINK = 2, OURS_BATTERY = 4 };         /* DJI's signs that ours can stand for */
enum {
    OURS_SETTLE_MS = 3000,      /* a new link: what DJI's UI knows may be the last aircraft's until then */
    OURS_STRIP_MS = 1200,       /* Home writes run/radio/strip every 0.4 s */
    OURS_LATENCY_MS = 3000,     /* older: not said any more */
    OURS_AGAIN_MS = 1000,       /* the strip takes 2.5 s for old */
    OURS_WISH_MS = 5000,        /* no wish is good for longer */
    OURS_LEVELS = 7,            /* DJI's menu has 0 to 6; BrightnessManager makes 4 of anything above */
    OURS_HIDE_MS = 1000,        /* our own thread says each 0.25 s what may be hidden. Older: it stands still, and nothing is */
    OURS_WEAK = 25,             /* percent: DJI's own sign of the signal may warn then, it stays */
    OURS_LOST_MS = 30000,       /* "Signal lost" is said for so long: after that it was switched off, more likely */
    OURS_LOW = 20,              /* percent: DJI's own battery sign warns then, it stays */
};

/* As DJI's UI has them. Below 0: not known */
typedef struct { int kbps, quality, battery, air_unit; } ours_values;

/* Microseconds, one after the other */
typedef struct { int us; int64_t at; } ours_latency;

static inline ours_latency ours_latency_add(ours_latency l, unsigned us, int64_t now) {
    if (us < 1000 || us > 1000000) return l;                        /* no time a picture can take */
    const int fresh = l.at && now - l.at < OURS_LATENCY_MS;
    return (ours_latency){ fresh ? l.us + ((int)us - l.us) / 8 : (int)us, now };
}

static inline int ours_latency_ms(ours_latency l, int64_t now) {
    return l.at && now - l.at < OURS_LATENCY_MS ? (l.us + 500) / 1000 : -1;
}

/* The lines without at= */
static inline void ours_say(char *out, size_t cap, const ours_values *v, int latency) {
    char kbps[24] = "", link[16] = "", ms[24] = "", aircraft[24] = "";
    if (v->quality >= 0) snprintf(link, sizeof link, "link=%d\n", dji_bars(v->quality));
    if (v->kbps > 0) snprintf(kbps, sizeof kbps, "kbps=%d\n", v->kbps);
    if (latency > 0) snprintf(ms, sizeof ms, "latency=%d\n", latency);
    /* an air unit has the battery of somebody else's flight controller: DJI's sign shows volts then */
    if (!v->air_unit && v->battery > 0 && v->battery <= 100) snprintf(aircraft, sizeof aircraft, "aircraft=%d\n", v->battery);
    snprintf(out, cap, "source=dji\n%s%s%s%s", link, kbps, ms, aircraft);
}

/* Since when the link is lost, 0: it is not, or nobody is to say so. `had`: when a link that had settled was last there */
typedef struct { int64_t had, since; } ours_loss;

static inline ours_loss ours_loss_step(ours_loss l, int linked, int settled, int64_t now) {
    if (settled) return (ours_loss){ now, 0 };
    if (linked == 1) return (ours_loss){ 0, 0 };                    /* a new one: nothing of it has been seen yet */
    if (linked == 0 && l.had && !l.since) l.since = now;
    if (l.since && now - l.since >= OURS_LOST_MS) return (ours_loss){ 0, 0 };
    return l;
}

static inline int64_t ours_number(const char *text, const char *key, int64_t none) {
    char v[24], *end;
    if (!radio_field(text, key, v, sizeof v) || !v[0]) return none;
    const long long n = strtoll(v, &end, 10);
    return *end ? none : (int64_t)n;
}

/* Which of the values that we have told are in the strip, by Home's word */
static inline int ours_shown(const char *strip, const ours_values *v, int64_t now) {
    const int64_t at = ours_number(strip, "at", -1);
    if (at < 0 || now < at || now - at >= OURS_STRIP_MS || ours_number(strip, "up", 0) != 1) return 0;
    return (v->kbps > 0 && ours_number(strip, "bitrate", 0) == 1 ? OURS_BITRATE : 0) |
           (v->quality >= 0 && ours_number(strip, "link", 0) == 1 ? OURS_LINK : 0) |
           (ours_number(strip, "battery", 0) == 1 ? OURS_BATTERY : 0);
}

typedef enum { OURS_NOTHING, OURS_BRIGHTNESS, OURS_ENHANCED, OURS_DEFOG } ours_what;
typedef struct { ours_what what; int value; unsigned seq; } ours_wish;

/* seq 0: nothing that can be read, or not of this boot. Too late or no such value: the number alone, so it is answered */
static inline ours_wish ours_wish_parse(const char *text, const char *boot, int64_t now) {
    ours_wish w = { OURS_NOTHING, 0, 0 };
    char b[64];
    const int64_t seq = ours_number(text, "seq", 0), until = ours_number(text, "until", 0);
    if (!boot[0] || !radio_field(text, "boot", b, sizeof b) || strcmp(b, boot) || seq <= 0 || seq > INT32_MAX) return w;
    w.seq = (unsigned)seq;
    if (now >= until || until - now > OURS_WISH_MS) return w;
    static const struct { const char *key; ours_what what; int values; } KEYS[] = {
        { "brightness", OURS_BRIGHTNESS, OURS_LEVELS }, { "enhanced", OURS_ENHANCED, 2 }, { "defog", OURS_DEFOG, 2 },
    };
    int named = 0;
    for (size_t i = 0; i < sizeof KEYS / sizeof *KEYS; i++) {
        char v[24];
        if (!radio_field(text, KEYS[i].key, v, sizeof v)) continue;
        const int64_t value = ours_number(text, KEYS[i].key, -1);
        named++;
        if (value >= 0 && value < KEYS[i].values) { w.what = KEYS[i].what; w.value = (int)value; }
    }
    if (named != 1) { w.what = OURS_NOTHING; w.value = 0; }         /* two at once: neither */
    return w;
}

#endif
