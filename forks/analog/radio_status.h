/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * radio_status.h: what all receivers of ours have in common in run/radio/status. The same file in each of them.
 *
 *   at=<ms>     CLOCK_MONOTONIC when the receiving program itself last said so. It is written again every 2 s though nothing
 *               changed: the word of a program that hangs or was killed grows old by itself. Always the last line
 *   armed=1     the aircraft's own text said DISARMED on this connection, and has not for 2 s, while it comes
 *   armed=0     it says DISARMED now
 *   neither     not known: another language, an aircraft that does not show it, no text, an old one, another aircraft
 *
 * For one question only: does the home screen ask before it stops a receiver. armed=0 is no proof that something is on the
 * ground, and is never a guess: the home screen stops without asking then.
 */
#ifndef RADIO_STATUS_H
#define RADIO_STATUS_H

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define RADIO_STATUS_MS   1800  /* a round is up to 1 s: so every 2 s */
#define RADIO_TEXT_NOW_MS 1000  /* DISARMED was read within this time: it is there now */
#define RADIO_TEXT_OLD_MS 2000  /* no text for so long: the connection was lost, and what was known does not count on */
#define RADIO_TEXT_GONE_MS 2000 /* the text comes, without DISARMED, for so long: armed */

typedef struct {
    int mhz, known;             /* known: DISARMED was read on this connection */
    uint64_t texts, said;       /* as below, when last looked */
    int64_t heard, read, gone;  /* the last text, the last DISARMED, the first text without it; 0: none */
} radio_armed;                  /* all zero: nothing known */

/* Every round. texts: a count that grows with every text received; said: where that count stood when the DISARMED that is on the
 * screen came, 0: there is none on it. now: ms, more than 0. 1, 0, or -1: not known */
static inline int radio_armed_step(radio_armed *a, int mhz, uint64_t texts, uint64_t said, int64_t now) {
    if (mhz != a->mhz) {                /* what is on the screen is still the other aircraft's */
        *a = (radio_armed){ .mhz = mhz, .texts = texts, .said = said };
        return -1;
    }
    if (texts != a->texts) {
        a->texts = texts;
        a->heard = now;
    }
    const int again = said && said != a->said;
    a->said = said;
    if (!a->heard || now - a->heard > RADIO_TEXT_OLD_MS) {
        a->known = 0;
        a->heard = a->read = a->gone = 0;
        return -1;
    }
    if (said) {
        a->gone = 0;
        if (again) {
            a->known = 1;
            a->read = now;
        }
        return a->read && now - a->read <= RADIO_TEXT_NOW_MS ? 0 : -1;
    }
    a->read = 0;
    if (!a->known) return -1;
    if (!a->gone) a->gone = now;
    return now - a->gone >= RADIO_TEXT_GONE_MS ? 1 : -1;
}

/* Puts the two lines at the end of `text`. at 0: not known, armed < 0: not known. 0, or -1: no room */
static inline int radio_status_end(char *text, size_t cap, int armed, int64_t at) {
    const size_t n = strlen(text);
    char end[48] = "", when[32] = "";
    if (at > 0) snprintf(when, sizeof when, "at=%lld\n", (long long)at);
    snprintf(end, sizeof end, "%s%s", armed < 0 ? "" : armed ? "armed=1\n" : "armed=0\n", when);
    if (n + strlen(end) >= cap) return -1;
    memcpy(text + n, end, strlen(end) + 1);
    return 0;
}

static inline int radio_status_has(const char *text, const char *line) {
    const char *at = strstr(text, line);
    return at && (at == text || at[-1] == '\n');
}

/* Is `text` written over `was`, which has been there for `age` ms? 1: now, 0: there is nothing new, -1: later.
 * At once when a stop could now end a flight: a picture came, it is armed, or it is not surely disarmed any more */
static inline int radio_status_due(const char *was, const char *text, int64_t age) {
    if (!was[0]) return 1;
    if (!strcmp(was, text)) return 0;
    const int often = age >= 0 && age < RADIO_STATUS_MS;    /* below 0: the clock was set */
    const char *a = strstr(was, "\nat="), *b = strstr(text, "\nat=");
    const size_t n = a ? (size_t)(a - was) + 1 : strlen(was), m = b ? (size_t)(b - text) + 1 : strlen(text);
    if (n == m && !memcmp(was, text, n)) return often ? 0 : 1;
    if ((radio_status_has(text, "video=1\n") && !radio_status_has(was, "video=1\n")) ||
        (radio_status_has(text, "armed=1\n") && !radio_status_has(was, "armed=1\n")) ||
        (radio_status_has(was, "armed=0\n") && !radio_status_has(text, "armed=0\n"))) return 1;
    return often ? -1 : 1;
}

#endif
