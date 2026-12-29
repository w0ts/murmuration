/* rec_owed.h: what of DJI's is changed for a recording and has to be given back, also by the UI after this one. It is written
 * down before anything is changed; of another boot it means nothing. SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HOME_REC_OWED_H
#define HOME_REC_OWED_H

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "radio_obey.h"
#include "rec_dji.h"
#include "rec_files.h"

typedef struct {
    rec_rate rate;                      /* DJI's own, den 0: not changed */
    rec_rate ours;                      /* what we set */
    int every;                          /* DJI's capture takes every refresh */
    int source;                         /* it was on the wireless picture */
    int runs;                           /* a recording of ours, for: */
    char me[24];
    rec_take take;
} rec_owed;

static inline int owed_any(const rec_owed *o) { return o->rate.den || o->every || o->source || o->runs; }

/* 0: it is on the flash as given; nothing owed: no file */
static inline int owed_store(const char *path, const char *boot, const rec_owed *o) {
    char text[420];
    if (!owed_any(o)) return unlink(path) == 0 || errno == ENOENT ? 0 : -1;
    if (!boot[0]) return -1;
    snprintf(text, sizeof text, "boot=%s\nnum=%u\nden=%u\nour_num=%u\nour_den=%u\nevery=%d\nsource=%d\nme=%s\nlast=%s\nt0=%lld\nreal0=%lld\nfield=%.9f\n"
             "slowest=%.6f\nruns=%d\n", boot, o->rate.num, o->rate.den, o->ours.num, o->ours.den, o->every, o->source, o->me, o->take.last,
             (long long)o->take.t0, (long long)o->take.real0, o->take.field, o->take.slowest, o->runs);
    return radio_text_store(path, text);
}

static inline double owed_field(const char *text, const char *key) {
    char v[32];
    return radio_field(text, key, v, sizeof v) ? strtod(v, NULL) : 0;
}

static inline uint32_t owed_count(const char *text, const char *key) {
    const double v = owed_field(text, key);
    return v > 0 && v <= UINT32_MAX ? (uint32_t)v : 0;
}

static inline int64_t owed_time(const char *text, const char *key) {
    const double v = owed_field(text, key);
    return v > 0 && v < 9e15 ? (int64_t)v : 0;
}

static inline rec_owed owed_load(const char *path, const char *boot) {
    rec_owed o = { .every = 0 };
    char text[480], was[64];
    if (radio_read(path, text, sizeof text) <= 0) return o;
    if (!boot[0] || !radio_field(text, "boot", was, sizeof was) || strcmp(was, boot) != 0) { (void)unlink(path); return o; }
    o.rate = (rec_rate){ owed_count(text, "num"), owed_count(text, "den") };
    o.ours = (rec_rate){ owed_count(text, "our_num"), owed_count(text, "our_den") };
    o.every = owed_field(text, "every") > 0;
    o.source = owed_field(text, "source") > 0;
    o.take.t0 = owed_time(text, "t0");
    o.take.real0 = owed_time(text, "real0");
    o.take.field = owed_field(text, "field");
    o.take.slowest = owed_field(text, "slowest");
    (void)radio_field(text, "last", o.take.last, sizeof o.take.last);
    o.runs = owed_field(text, "runs") > 0 && radio_field(text, "me", o.me, sizeof o.me);
    return o;
}

#endif
