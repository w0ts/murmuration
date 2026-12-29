/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * radio_signs.h: the signs over a receiver's picture, which the home screen draws for all receivers alike. The same file in each
 * of them. Two files in memory:
 *
 *   run/radio/signs   from the receiver, a line each. What is not known has no line
 *     source=analog  channel=R5
 *     ants=12        bits, the antennas in use: 1 and 2 are the first two of the strip (A2, A3), 4 and 8 the last (R0, R1)
 *     bars=0,0,3,3   each antenna's signal, 0..4, only when each was measured. Else link=3, of all together
 *     db=-62  picture=720p60  kbps=24310  latency=28 (ms)  heat=62 (C, the air unit)  loss=4 (of a thousand)
 *     lost=<ms>      no picture since then
 *     away=1         DJI's camera view has the screen
 *     warn=<text>    up to three     note=<text>
 *     at=<ms>        the last line; written again each second though nothing changed
 *   run/radio/strip   from the home screen, at least every 0.4 s
 *     up=1           its strip is on the screen: the receiver draws nothing
 *     battery=1  recording=1     these are in it: DJI's own signs for them may go
 *     at=<ms>
 *
 * All times: CLOCK_MONOTONIC. The home screen may hang or end in flight: then its word grows old, and the receiver draws its own
 * strip again, over whatever is left of the other one (radio_card_step).
 */
#ifndef RADIO_SIGNS_H
#define RADIO_SIGNS_H

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <time.h>

#include "radio_obey.h"

#define RADIO_SIGNS     RADIO_ROOT "/run/radio/signs"
#define RADIO_STRIP     RADIO_ROOT "/run/radio/strip"
#define RADIO_SIGN_NONE      (-100000)       /* a number that is not known */
#define RADIO_SIGNS_MS  1000
#define RADIO_STRIP_MS  1500            /* the home screen's word is old */
#define RADIO_CARD_FREE_MS   800             /* the card is left to the home screen for so long, at the start and when it asks for it */
#define RADIO_CARD_AGAIN_MS  10000           /* and when it did not take it, again after this */

static inline int64_t radio_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

typedef struct {
    const char *source, *channel, *picture, *note;      /* NULL or "": none */
    const char *warn[3];
    int ants;                                           /* -1: not known */
    int each, bars[4], link;                            /* each: bars[] was measured. link: else, or RADIO_SIGN_NONE */
    int db, kbps, latency, heat, loss;
    int64_t lost;                                       /* 0: a picture comes, or there was none yet */
    int away;
} radio_signs;
#define RADIO_SIGNS_INIT { .ants = -1, .link = RADIO_SIGN_NONE, .db = RADIO_SIGN_NONE, .kbps = RADIO_SIGN_NONE, .latency = RADIO_SIGN_NONE, .heat = RADIO_SIGN_NONE, .loss = RADIO_SIGN_NONE }

typedef struct { char text[480]; int64_t at; } radio_signs_said;

static inline void radio_sign_text(char *out, size_t cap, const char *key, const char *v) {
    const size_t n = strlen(out);
    if (v && *v) snprintf(out + n, cap - n, "%s=%.40s\n", key, v);
}
static inline void radio_sign_int(char *out, size_t cap, const char *key, int v) {
    const size_t n = strlen(out);
    if (v != RADIO_SIGN_NONE) snprintf(out + n, cap - n, "%s=%d\n", key, v);
}

/* Without `at` */
static inline void radio_signs_text(char *out, size_t cap, const radio_signs *s) {
    out[0] = 0;
    radio_sign_text(out, cap, "source", s->source);
    radio_sign_text(out, cap, "channel", s->channel);
    radio_sign_int(out, cap, "ants", s->ants < 0 ? RADIO_SIGN_NONE : s->ants);
    if (s->each) {
        const size_t n = strlen(out);
        snprintf(out + n, cap - n, "bars=%d,%d,%d,%d\n", s->bars[0], s->bars[1], s->bars[2], s->bars[3]);
    } else radio_sign_int(out, cap, "link", s->link);
    radio_sign_int(out, cap, "db", s->db);
    radio_sign_text(out, cap, "picture", s->picture);
    radio_sign_int(out, cap, "kbps", s->kbps);
    radio_sign_int(out, cap, "latency", s->latency);
    radio_sign_int(out, cap, "heat", s->heat);
    radio_sign_int(out, cap, "loss", s->loss);
    if (s->lost > 0) {
        const size_t n = strlen(out);
        snprintf(out + n, cap - n, "lost=%lld\n", (long long)s->lost);
    }
    radio_sign_int(out, cap, "away", s->away ? 1 : RADIO_SIGN_NONE);
    for (int i = 0; i < 3; i++) radio_sign_text(out, cap, "warn", s->warn[i]);
    radio_sign_text(out, cap, "note", s->note);
}

/* Every round, from a thread that may wait for a file. 1 written, 0 nothing new, -1 it cannot be written */
static inline int radio_signs_say(radio_signs_said *was, const radio_signs *s, int64_t now) {
    char text[sizeof was->text], all[sizeof was->text + 32];
    if (!radio_managed()) return 0;
    radio_signs_text(text, sizeof text, s);
    if (was->at && now - was->at < RADIO_SIGNS_MS && !strcmp(text, was->text)) return 0;
    snprintf(all, sizeof all, "%sat=%lld\n", text, (long long)now);
    if (radio_text_store(RADIO_SIGNS, all) != 0) return -1;
    memcpy(was->text, text, sizeof text);
    was->at = now;
    return 1;
}

/* The picture ends. Only our own: another receiver may have written it since */
static inline void radio_signs_end(const char *me) {
    char text[512], source[24];
    if (radio_read(RADIO_SIGNS, text, sizeof text) > 0 && radio_field(text, "source", source, sizeof source) && !strcmp(source, me))
        (void)unlink(RADIO_SIGNS);
}

typedef struct { int fresh, up, battery, recording; } radio_strip;      /* all zero: nobody draws for us */

static inline radio_strip radio_strip_of(const char *text, int64_t now) {
    char up[4] = "", battery[4] = "", recording[4] = "", at[24] = "";
    radio_strip s = { 0 };
    if (!radio_field(text, "at", at, sizeof at)) return s;
    const int64_t age = now - strtoll(at, NULL, 10);
    if (age < 0 || age >= RADIO_STRIP_MS) return s;
    s.fresh = 1;
    s.up = radio_field(text, "up", up, sizeof up) && up[0] == '1';
    s.battery = s.up && radio_field(text, "battery", battery, sizeof battery) && battery[0] == '1';
    s.recording = s.up && radio_field(text, "recording", recording, sizeof recording) && recording[0] == '1';
    return s;
}
static inline radio_strip radio_strip_now(void) {
    char text[128];
    if (radio_read(RADIO_STRIP, text, sizeof text) <= 0) return (radio_strip){ 0 };
    return radio_strip_of(text, radio_ms());
}

/* Who draws on core.display's card. It is shown while somebody holds the lock beside it */
typedef struct { int held; int64_t free_until, again; } radio_card;     /* all zero at the start */

/* Every round. lock: that file, open. managed: there is a home screen. away: DJI's camera view has the screen, nobody draws. 1: we draw, 0: not, and nothing of ours may stay there */
static inline int radio_card_step(radio_card *c, int lock, const radio_strip *s, int managed, int away, int64_t now) {
    if (!c->free_until) c->free_until = managed ? now + RADIO_CARD_FREE_MS : 1;
    if (s->up || away || (s->fresh && c->held && now >= c->again)) {
        if (c->held) (void)flock(lock, LOCK_UN);
        c->held = 0;
        c->free_until = s->up || !managed ? 1 : now + RADIO_CARD_FREE_MS;
    }
    if (s->up || away || now < c->free_until) return 0;
    if (!c->held) {
        c->held = flock(lock, LOCK_EX | LOCK_NB) == 0;
        c->again = now + RADIO_CARD_AGAIN_MS;
    }
    if (!s->fresh) c->again = 0;        /* the home screen is back: it has the card at once */
    /* a home screen that hangs keeps the lock, so the card stays on the screen: ours goes there in place of its old one */
    return c->held || (managed && !s->fresh);
}

#endif
