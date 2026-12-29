/*
 * radio_rec.h — the home screen starts and stops the goggles' recorder while a receiver of ours has the picture. DJI's
 * recorder can only be reached from DJI's UI, where each receiver has a worker of its own; that one obeys here.
 *
 *   run/radio/record      Home's:         boot seq source on     "on" or not, once for each seq
 *   run/radio/recording   the receiver's: boot source on since   as it is now; since: ms of the monotonic clock
 *
 * The same file is in each of our forks; the original is the home mod's (mods/home/radio), test/run.sh compares them.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RADIO_REC_H
#define RADIO_REC_H

#include <time.h>

#include "radio_obey.h"

#define RADIO_RECORD_FILE    "run/radio/record"
#define RADIO_RECORDING_FILE "run/radio/recording"

typedef struct { unsigned seq; char source[24]; int on; } radio_record;
typedef struct { char source[24]; int on; int64_t since; } radio_recording;
typedef struct {
    unsigned served;                /* the request that was obeyed, or that is older than the picture */
    int runs, said;                 /* the receiver ran in the last round; what the file says: 1 + on, 0: nothing */
} radio_rec;

static inline int64_t radio_rec_now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* source empty: nothing is asked for in this boot. "on" comes last: a file cut short has none */
static inline radio_record radio_record_parse(const char *text, const char *boot) {
    const radio_record none = { .seq = 0 };
    radio_record r = none;
    char b[64], n[16];
    if (!boot[0] || !radio_field(text, "boot", b, sizeof b) || strcmp(b, boot) != 0) return none;
    if (!radio_field(text, "seq", n, sizeof n) || !radio_field(text, "source", r.source, sizeof r.source)) return none;
    r.seq = (unsigned)strtoul(n, NULL, 10);
    if (!radio_field(text, "on", n, sizeof n)) return none;
    r.on = n[0] == '1';
    return r;
}

static inline radio_recording radio_recording_parse(const char *text, const char *boot) {
    const radio_recording none = { .on = 0 };
    radio_recording r = none;
    char b[64], n[24];
    if (!boot[0] || !radio_field(text, "boot", b, sizeof b) || strcmp(b, boot) != 0) return none;
    if (!radio_field(text, "source", r.source, sizeof r.source) || !radio_field(text, "on", n, sizeof n)) return none;
    r.on = n[0] == '1';
    if (!radio_field(text, "since", n, sizeof n)) return none;
    r.since = strtoll(n, NULL, 10);
    return r;
}

/* Each round of the worker (some four a second). runs: my picture is on; on: the recorder runs, or starts.
 * 1: press Record now, as a finger would. What was asked for before the picture came does not count. */
static inline int radio_rec_step(radio_rec *r, const char *me, int runs, int on) {
    char boot[64], text[200];
    if (!runs) {
        if (r->said) (void)unlink(RADIO_ROOT "/" RADIO_RECORDING_FILE);
        *r = (radio_rec){ .served = r->served };
        return 0;
    }
    radio_boot_id(RADIO_BOOT_ID, boot, sizeof boot);
    if (r->said != 1 + !!on) {
        snprintf(text, sizeof text, "boot=%s\nsource=%s\non=%d\nsince=%lld\n", boot, me, !!on, (long long)radio_rec_now());
        if (radio_text_store(RADIO_ROOT "/" RADIO_RECORDING_FILE, text) == 0) r->said = 1 + !!on;
    }
    const radio_record w = radio_record_parse(radio_read(RADIO_ROOT "/" RADIO_RECORD_FILE, text, sizeof text) > 0 ? text : "", boot);
    const int first = !r->runs, fresh = w.source[0] && w.seq != r->served;
    r->runs = 1;
    r->served = w.source[0] ? w.seq : r->served;
    return !first && fresh && !strcmp(w.source, me) && w.on != !!on;
}

#endif /* RADIO_REC_H */
