/*
 * fpvos_air_pwr.h — how strong the air unit is asked to send, by how its bursts arrive.
 *
 * At full power its amplifier squashes the signal's peaks, and that costs more than the last dB bring while the signal is strong. The air
 * unit takes requests for another level as long as it is set to "up to" one (kestrel-air's 101, 201, ...), forgets them with the link, and
 * goes back to its highest level by itself then. So we ask for less only while there is plenty, and for all of it as soon as there is not.
 *
 * What counts is the signal over the noise in the gap before the burst: that is the way between us alone, and does not know of the
 * amplifier's own error, so another level moves it dB for dB. The passes of the error correction are the rate's and the width's matter
 * (fpvos_rate.h, fpvos_width.h); here only half bursts that failed count. How squashed the signal arrives is not used: it is not measured
 * at every width, nor with every way of combining, and close by our own receiver does the same.
 *
 * The request is Open8030's (MIT, src/pwr_auto.c): control message 8, sub-type 6. "Up" to a level it already has makes the air unit go one
 * dB further, so a request said twice would climb; "down" takes the level as it is, also a higher one. So all of ours say "down".
 *
 * It does not run at 5 MHz, where the link begins and where it ends up when the signal is weak: full power there.
 *
 * It runs on the modem (fpvos_reply_loop.h). Pure logic with no I/O or clock, for the host test.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_AIR_PWR_H
#define FPVOS_AIR_PWR_H

#include <stdint.h>

#define FPVOS_PWR_LEAST        16       /* dBm. Below, nothing is gained, and it takes that much longer to come back */
/* The level that suits: with this much signal over noise (all antennas together, 1/10 dB) at the highest level that one; for each
 * 1/10 of SLOPE dB more, 1 dB less. Fitted to the C model: docs/status.md */
#define FPVOS_PWR_ENOUGH       200
#define FPVOS_PWR_SLOPE        25
#define FPVOS_PWR_DOWN_US      2000000u /* the weakest moment of so long decides on less */
#define FPVOS_PWR_DOWN_BY      2        /* dB at once, at most */
#define FPVOS_PWR_DOWN_N       100u     /* bursts in it */
#define FPVOS_PWR_UP_BY        2        /* so many dB too low: all of it */
#define FPVOS_PWR_HOLD_US      3000000u /* no less for so long after that. A fade comes and goes; but if half bursts got lost AGAIN_US or less after
                                         * a step down, it may have been too much: twice as long each time */
#define FPVOS_PWR_HOLD_MAX     48000000u
#define FPVOS_PWR_AGAIN_US     10000000u
#define FPVOS_PWR_LOST         3u       /* half bursts lost within LOST_US: all of it. One burst has two */
#define FPVOS_PWR_LOST_US      500000u
#define FPVOS_PWR_CHANGE_US    60000u   /* until the air unit has it: what comes meanwhile is of either level */
#define FPVOS_PWR_RATE_US      1000000u /* no less so soon after another rate or width */
#define FPVOS_PWR_SAYS_US      800000u  /* its report is older than the request until then */
#define FPVOS_PWR_OFF_BY       8        /* 1/4 dB its reading may be off: 1.5 dB at 23 dBm, 0.75 at 19 on a P1 */
#define FPVOS_PWR_DEAF         3u       /* so often it stayed where it was: it takes no requests */
#define FPVOS_PWR_SHORT        3u       /* so often in a row it did not go up as far as asked: not a lost request. It is hot, or has no more: that is
                                         * its highest level then, */
#define FPVOS_PWR_CAP_US       10000000u /* and only so often it is asked for more, if that is needed */
#define FPVOS_PWR_UP_TIMES     6u       /* replies a request goes into */
#define FPVOS_PWR_DOWN_TIMES   3u

/* Why: also on the wire to the host */
enum { FPVOS_PWR_NONE, FPVOS_PWR_STRONG, FPVOS_PWR_WEAK, FPVOS_PWR_FAILS, FPVOS_PWR_NARROW, FPVOS_PWR_SAID, FPVOS_PWR_FIXED, FPVOS_PWR_NO_ANSWER, FPVOS_PWR_AGAIN };

/* What is on the air at a look */
typedef struct {
    int      linked, mhz;
    int      changes;       /* the width does */
    int      rate;          /* wanted; any number for it */
    uint64_t halves_bad;    /* so far */
} fpvos_pwr_seen;

typedef struct {
    int32_t  most;          /* its highest level, dBm; 0: it takes no requests */
    int32_t  fixed;         /* bench: this one and no other; 0: as it suits */
    int32_t  is, asked;     /* the level we take it to have, the one last asked for */
    int32_t  top;           /* how far it really goes: `most`, or less by its own reports */
    uint32_t on, deaf, short_of, why, requests;
    uint32_t twice;         /* "all of it" is to be said once more: if that gets lost with 2 dB missing, its reports do not show it */
    int32_t  fast, low, last; /* signal over noise, 1/10 dB: of the last few bursts, the least of that since `t0`, as it was at the last request */
    uint32_t n;             /* bursts since */
    uint64_t t0, since;     /* since when `low` is; the last request */
    uint64_t up_at, down_at, hold, rate_at, lost_at;
    uint32_t lost, checked;
    uint64_t bad;
    int      rate, mhz;
} fpvos_air_pwr;

/* 100 log10(v) */
static inline int32_t fpvos_pwr_db10(uint32_t v) {
    if (!v) return 0;
    const uint32_t top = 31u - (uint32_t)__builtin_clz(v), f = (top >= 8u ? v >> (top - 8u) : v << (8u - top)) & 255u;
    return (int32_t)((top * 1024u + 4u * f + (f * (256u - f) * 351u >> 16)) * 1927u >> 16);
}

/* Signal over noise in 1/10 dB, all `n` antennas' together, of the powers p in the burst and q before it; bit i of `excl`: without that one */
static inline int32_t fpvos_pwr_snr10(const int32_t *p, const int32_t *q, uint32_t n, uint32_t excl) {
    uint32_t sum = 0u;
    for (uint32_t i = 0u; i < n; i++) {
        uint32_t noise = q[i] > 48 ? (uint32_t)q[i] : 48u, s = p[i] > q[i] ? (uint32_t)p[i] - (uint32_t)(q[i] > 0 ? q[i] : 0) : 0u;
        if (excl >> i & 1u) continue;
        while (s >= 1u << 26) s >>= 1, noise >>= 1;
        s = (s << 5) / (noise ? noise : 1u);
        sum += s < 1u << 25 ? s : 1u << 25;
    }
    return fpvos_pwr_db10(sum) - 150;
}

static inline void fpvos_pwr_window(fpvos_air_pwr *a, uint64_t now) {
    a->n = 0u;
    a->t0 = now;
}

/* Another highest level (0: leave it alone), or another fixed one. The air unit begins at the highest */
static inline void fpvos_pwr_set(fpvos_air_pwr *a, int32_t most, int32_t fixed) {
    if (most == a->most && fixed == a->fixed) return;
    a->most = most;
    a->fixed = fixed;
    a->on = 0u;
}

/* The level that suits a signal that is `snr` (1/10 dB) over the noise at level `at` */
static inline int32_t fpvos_pwr_suits(const fpvos_air_pwr *a, int32_t snr, int32_t at) {
    const int32_t least = a->top < FPVOS_PWR_LEAST ? a->top : FPVOS_PWR_LEAST, more = snr + 10 * (a->top - at) - FPVOS_PWR_ENOUGH;
    const int32_t level = more > 0 ? a->top - more / FPVOS_PWR_SLOPE : a->top;
    return level < least ? least : level;
}

/* A burst of the air unit's */
static inline void fpvos_pwr_burst(fpvos_air_pwr *a, uint64_t now, int32_t snr) {
    if (!a->on || now - a->since < FPVOS_PWR_CHANGE_US) return;
    if (!a->n++) a->fast = a->low = snr, a->t0 = now;
    a->fast += (snr - a->fast) / (snr < a->fast ? 2 : 4); /* less counts at once */
    if (a->fast < a->low) a->low = a->fast;
}

static inline int32_t fpvos_pwr_ask(fpvos_air_pwr *a, uint64_t now, int32_t level, uint32_t why) {
    a->last = a->fast;
    const int32_t gets = level < a->top ? level : a->top; /* "all of it" is always `most`: it may have more again than it had */
    if (gets > a->is) {
        const int soon = why == FPVOS_PWR_FAILS && a->down_at && now - a->down_at < FPVOS_PWR_AGAIN_US;
        a->hold = !soon ? FPVOS_PWR_HOLD_US : a->hold >= FPVOS_PWR_HOLD_MAX / 2u ? FPVOS_PWR_HOLD_MAX : a->hold * 2u;
        a->up_at = now;
    } else if (gets < a->is) {
        a->down_at = now;
    }
    a->twice = level == a->most && why != FPVOS_PWR_AGAIN;
    a->is = gets;
    a->asked = level;
    a->why = why;
    a->since = now;
    a->requests++;
    a->checked = 0u;
    a->lost = 0u;
    fpvos_pwr_window(a, now);
    return level;
}

/* The level it says it sends at, 1/4 dBm. It is right, whatever we asked for */
static inline void fpvos_pwr_said(fpvos_air_pwr *a, uint64_t now, int32_t said) {
    if (!a->on || !said || a->deaf >= FPVOS_PWR_DEAF || now - a->since < FPVOS_PWR_SAYS_US) return;
    const int32_t off = said - 4 * a->is, level = (said + 2) / 4;
    if (off <= FPVOS_PWR_OFF_BY && off >= -FPVOS_PWR_OFF_BY) {
        if (!a->checked && a->is < a->most - 2) a->deaf = 0u; /* (nearer the top the reading does not tell) */
        a->checked = 1u;
        if (a->is == a->asked || a->is == a->top) a->short_of = 0u;
        return;
    }
    if (off > 0) {
        if (a->is >= a->most) return;   /* its reading runs high */
        a->is = level < a->most ? level : a->most;
        if (a->is > a->top) a->top = a->is; /* it has more than we thought: no longer hot */
        else a->deaf++;                 /* it did not go down, or it is back */
    } else {
        a->is = level;                  /* it did not go up, or does so when hot */
        if (a->short_of < FPVOS_PWR_SHORT) a->short_of++;
        if (a->short_of == FPVOS_PWR_SHORT && a->asked >= a->top) a->top = level;
    }
    a->why = FPVOS_PWR_SAID;
    a->checked = 1u;
    fpvos_pwr_window(a, now);
}

/* Every 50 ms or so. The level to ask for in the next replies, 0: none */
static inline int32_t fpvos_pwr_step(fpvos_air_pwr *a, uint64_t now, const fpvos_pwr_seen *s) {
    if (!s->linked || !a->most) {
        a->on = 0u;
        return 0;
    }
    const uint64_t bad = s->halves_bad - a->bad;
    a->bad = s->halves_bad;
    if (!a->on) {
        a->on = 1u;
        a->is = a->asked = a->top = a->most;
        a->deaf = a->short_of = a->why = a->lost = a->checked = a->twice = 0u;
        a->hold = FPVOS_PWR_HOLD_US;
        a->up_at = a->rate_at = a->since = now;
        a->down_at = 0u;
        a->rate = s->rate;
        a->mhz = s->mhz;
        fpvos_pwr_window(a, now);
        return 0;
    }
    if (s->rate != a->rate || s->mhz != a->mhz || s->changes) {
        if (s->mhz != a->mhz || s->changes) fpvos_pwr_window(a, now); /* the noise is another one */
        a->rate = s->rate;
        a->mhz = s->mhz;
        a->rate_at = now;
    }
    if (a->fixed) {
        const int32_t least = a->fixed < a->most ? a->fixed : a->most;
        return a->is != least && now - a->since >= FPVOS_PWR_SAYS_US ? fpvos_pwr_ask(a, now, least, FPVOS_PWR_FIXED) : 0;
    }
    if (a->deaf >= FPVOS_PWR_DEAF) { /* once more all of it, in case it is not as deaf as that */
        if (a->why == FPVOS_PWR_NO_ANSWER) return 0;
        a->top = a->most;
        a->is = a->most - 1;
        return fpvos_pwr_ask(a, now, a->most, FPVOS_PWR_NO_ANSWER);
    }
    if (s->changes) return 0;           /* what fails now says nothing */
    if (bad) {
        a->lost = a->lost && now - a->lost_at < FPVOS_PWR_LOST_US ? a->lost + (uint32_t)bad : (uint32_t)bad;
        a->lost_at = now;
    }
    /* All of it once more. And if it says it has less: was that lost, or has it no more? */
    if (now - a->since >= FPVOS_PWR_SAYS_US && (a->twice || (a->is < a->top && a->asked == a->most && a->short_of && a->short_of < FPVOS_PWR_SHORT)))
        return fpvos_pwr_ask(a, now, a->most, FPVOS_PWR_AGAIN);
    /* All it has, as far as we know, and that is not enough: now and then once more. It may have more again, or never have heard us */
    const int fails = a->lost >= FPVOS_PWR_LOST && now - a->lost_at < FPVOS_PWR_LOST_US;
    if (a->is >= a->top && now - a->since >= FPVOS_PWR_CAP_US &&
        (fails || (a->top < a->most && (s->mhz < 10 || (a->n && fpvos_pwr_suits(a, a->fast, a->is) >= a->top))))) return fpvos_pwr_ask(a, now, a->most, FPVOS_PWR_AGAIN);
    if (a->is < a->top) {
        if (s->mhz < 10) return fpvos_pwr_ask(a, now, a->most, FPVOS_PWR_NARROW);
        if (a->lost >= FPVOS_PWR_LOST) return fpvos_pwr_ask(a, now, a->most, FPVOS_PWR_FAILS);
        if (a->n && fpvos_pwr_suits(a, a->fast, a->is) >= a->is + FPVOS_PWR_UP_BY) return fpvos_pwr_ask(a, now, a->most, FPVOS_PWR_WEAK);
    }
    if (s->mhz < 10 || now - a->up_at < a->hold || now - a->rate_at < FPVOS_PWR_RATE_US || now - a->t0 < FPVOS_PWR_DOWN_US) return 0;
    const int32_t suits = a->n >= FPVOS_PWR_DOWN_N ? fpvos_pwr_suits(a, a->low, a->is) : a->most;
    if (suits < a->is) return fpvos_pwr_ask(a, now, suits < a->is - FPVOS_PWR_DOWN_BY ? a->is - FPVOS_PWR_DOWN_BY : suits, FPVOS_PWR_STRONG);
    fpvos_pwr_window(a, now);
    return 0;
}

#endif /* FPVOS_AIR_PWR_H */
