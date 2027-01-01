/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * visits.h: what a scan has heard on each channel, visit after visit, and the line it writes about it to run/radio/levels.
 *
 * A visit is many short readings: their middle one, the least and the greatest. Wi-Fi comes in short bursts, which a mean hides. So
 *   typical      the last visit's middle reading if it was a long one, else the middle of the last three visits
 *   least, most  of the last VISITS_MS, or of the last VISITS_LEAST visits where a round takes longer: an old peak goes again
 * All in dBm as the scans estimate it: the gain is calculated out, nothing was compared with a known signal.
 *
 * The line: <MHz> <typical> <video 0|1> <least> <most> <age ms>, and without the least and the greatest while there was no long visit:
 * the quick first round would say too little about them
 */
#ifndef TG_ANALOG_VISITS_H
#define TG_ANALOG_VISITS_H
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define VISITS_MS     20000
#define VISITS_LEAST  4
#define VISITS_KEPT   24            /* of the quickest round there is without a picture (0.5 s), 12 s are kept */
#define VISITS_OLDEST 99999         /* ms, as written */
#define VISITS_LINE   32            /* the longest line */

typedef struct { int64_t at; int16_t mid, least, most, is_long; } visit;
typedef struct { visit v[VISITS_KEPT]; uint32_t count; } visits;            /* all zero: never heard */
typedef struct { int typical, least, most, age, ranged; } visits_now;     /* ranged: a long visit is among them */

static inline void visits_add(visits *s, int mid, int least, int most, int is_long, int64_t now)
{
    s->v[s->count++ % VISITS_KEPT] = (visit){ now, (int16_t)mid, (int16_t)least, (int16_t)most, (int16_t)(is_long != 0) };
}

/* back: 0 the last one */
static inline const visit *visits_back(const visits *s, uint32_t back) { return &s->v[(s->count - 1u - back) % VISITS_KEPT]; }

static inline int visits_middle(int a, int b, int c) { return a > b ? (b > c ? b : a > c ? c : a) : (a > c ? a : b > c ? c : b); }

/* 0: never heard */
static inline int visits_say(const visits *s, int64_t now, visits_now *o)
{
    const uint32_t have = s->count < VISITS_KEPT ? s->count : VISITS_KEPT;
    if (!have) return 0;
    const visit *const last = visits_back(s, 0);
    const int64_t age = now - last->at;
    *o = (visits_now){ last->mid, last->least, last->most, age < 0 ? 0 : age > VISITS_OLDEST ? VISITS_OLDEST : (int)age, last->is_long };
    if (!last->is_long && have >= 3) o->typical = visits_middle(last->mid, visits_back(s, 1)->mid, visits_back(s, 2)->mid);
    for (uint32_t k = 1; k < have; k++) {
        const visit *const v = visits_back(s, k);
        if (k >= VISITS_LEAST && now - v->at > VISITS_MS) break;
        if (v->least < o->least) o->least = v->least;
        if (v->most > o->most) o->most = v->most;
        o->ranged |= v->is_long;
    }
    if (o->typical < o->least) o->least = o->typical;
    if (o->typical > o->most) o->most = o->typical;
    return 1;
}

/* Its line at o + n. The new length; the same when it does not fit or nothing was heard */
static inline size_t visits_line(const visits *s, int mhz, int video, int64_t now, char *o, size_t cap, size_t n)
{
    visits_now is;
    if (!visits_say(s, now, &is)) return n;
    const int k = is.ranged ? snprintf(o + n, cap - n, "%d %d %d %d %d %d\n", mhz, is.typical, video != 0, is.least, is.most, is.age)
                            : snprintf(o + n, cap - n, "%d %d %d %d\n", mhz, is.typical, video != 0, is.age);
    if (k > 0 && n + (size_t)k < cap) return n + (size_t)k;
    o[n] = 0;
    return n;
}
#endif
