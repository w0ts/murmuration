/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * side_guard.h: whether antennas 0 and 1 may leave the picture (side_scan.h). The picture comes first.
 *
 * Asked every 100 ms, every 33 while they are away, also while the panel is closed, so that it knows the picture before they leave. With a good signal they always go,
 * whoever carries the picture, and only lost lines bring them back. With one near weak they go only from a clear
 * picture, and come back when it gets worse than it was with all four. Without a picture
 * they take turns: for a moment all four look for it, for a moment two of them listen elsewhere. One that was clear in the last minute may be
 * that of a drone in flight: all four wait for it first, as for a weak one that was there for a second. Else somebody looks for a channel:
 * they leave at once, and come home now and then. Not in the first second of a viewer: nobody knows yet what is on its channel.
 */
#ifndef TG_ANALOG_SIDE_GUARD_H
#define TG_ANALOG_SIDE_GUARD_H
#include <stddef.h>
#include <stdint.h>
#include "video.h"

#define SIDE_WEAK     90            /* % of the lines on time in the last 0.1 s: weaker rests */
#define SIDE_GOOD     97            /* and this, for a while, goes on */
#define SIDE_AWAY_LOOK_MS 33        /* while they are away: two fields */
#define SIDE_BROKEN   70            /* % of the lines in such a short look: home at once. Between it and SIDE_WEAK two in a row: 2 ms of Wi-Fi take 12 % of a field */
#define SIDE_QUICK_MS 120           /* wrong in every look for so long, as it is, not smoothed: home. A gain step makes 0.1 s of noise */
#define SIDE_REST_MS  1000          /* the first rest; each one that the scan brings on soon after is twice as long */
#define SIDE_REST_MAX 8000
#define SIDE_CALM_MS  30000         /* so long without a rest: the next one is short again */
#define SIDE_GONE_MS  5000          /* a picture that went is waited for so long, with all four; a guess */
#define SIDE_HOME_MS  1200          /* then in turns: all four at home (they need up to 0.1 s for the way), */
#define SIDE_AWAY_MS  1000          /* and two of them listening */
#define SIDE_FLOWN_MS 60000         /* a clear picture so lately: it was lost, and is waited for */
#define SIDE_CLEAR    5             /* looks in a row that make a picture a clear one */
#define SIDE_BEGIN_MS 1000          /* from the first field on: until the gain and the offsets are found, as status() has it (view.c, locking) */
#define SIDE_FAINT_MS 1000          /* lines for so long: a weak picture, waited for as a clear one is */
#define SIDE_LIKE_MS  500           /* none lately: something like a picture is waited for so long */
#define SIDE_SEEK_MS  6000          /* none lately: two of them listen so long, some two rounds, before all four are home for SIDE_HOME_MS */
#define SIDE_LIKE     15            /* % of the lines on time without a picture: something like one. In noise and on a bare carrier 8 at most (video.h) */
#define SIDE_SNOW     110           /* with `video`, less noise than this for most of a second is something like one too: about 1 dB, shapes are seen and hardly a line is
                                     * on time. Empty channels on the goggles: 200 to 280 as a rule, but on some 45 to 110 for 10 s and longer */
#define SIDE_SNOW_MS  1000          /* so much longer under it than over it, or the other way round: one look decides nothing */
#define SIDE_SNOW_MOST_MS 10000     /* that alone, without lines, is waited for so long in all, each time the panel is opened */
/* Noise as video.h counts it, in 0.1 %: 0 for a good picture, 70 at 3 dB, 130 at 0 dB. Two antennas less cost 3 dB when all hear alike.
 * At most NOISE_CLEAR less SIDE_WORSE when they leave, so that one that gets as much worse as is allowed is still a clear one */
#define SIDE_NOISE    (NOISE_CLEAR * 10)
#define SIDE_WORSE    30
/* The loudest antenna, on signal_db's scale. view.c calls -75 weak (WEAK_DB), the edge of range is near -88. 3 dB between leaving and coming back */
#define SIDE_DBM      (-75)
#define SIDE_DBM_LEAST (-78)
#define SIDE_STRONG   (-65)         /* from here on, and under SIDE_NOISE, the signal is good: 10 dB over weak */
#define SIDE_FELL     6             /* dB, against the moment before they left: the loudest one was among them, or the drone went away: a guess */
#define SIDE_KNOWS    5             /* looks with a picture until its noise and level are known */

enum { SIDE_RUNS, SIDE_POOR, SIDE_NONE, SIDE_FAINT, SIDE_NOISY, SIDE_WAITS };      /* WAITS: at home for a moment, nothing to say about it. */

/* What the picture is like. noise: 0.1 %, -1 not known this time; db: 0 not known; share: % of antennas 0 and 1, for the log, -1 not known; home: all four are its */
typedef struct { int lines, video, noise, db, share, home; } side_pic;
typedef struct {
    int rests, looks;
    int clear, dip;             /* dip: the last look had too few lines, but not under SIDE_BROKEN */
    int64_t begun, faint;       /* the first field; since when there are lines of a picture */
    int snowy, snow, snowed;    /* noise under SIDE_SNOW, for most of the time; ms: how far it is with that, and how long it was all there was */
    int64_t at, bad;            /* the last look; since when each look is wrong */
    int64_t since, rest, last, seen, turn, real;        /* real: the last clear picture */
    double noise, db, share, noise0, db0;       /* smoothed over some 0.4 s; 0: with all four, the last time */
} side_guard;

static inline void side_guard_learn(side_guard *g, const side_pic *p, int64_t ms)
{
    const double k = !g->looks ? 1.0 : ms < 100 ? 0.0025 * (double)ms : 0.25;
    if (p->noise >= 0) g->noise += (p->noise - g->noise) * k;
    if (p->db) g->db += (p->db - g->db) * (g->db < 0 ? k : 1.0);
    if (p->home) {
        if (p->share >= 0) g->share += (p->share - g->share) * k;
        g->noise0 = g->noise; g->db0 = g->db;
    }
    if (p->noise >= 0 && g->looks < SIDE_KNOWS) g->looks++;
}

/* What is wrong with a picture of this noise and level, for antennas that are to leave (home) or that are away */
static inline int side_guard_wrong(const side_guard *g, const side_pic *p, double noise, double db)
{
    if (p->lines < SIDE_WEAK) return SIDE_POOR;
    if (g->looks < SIDE_KNOWS || (db < 0 && db >= SIDE_STRONG && noise <= SIDE_NOISE)) return SIDE_RUNS;
    if ((db < 0 && db < (p->home ? SIDE_DBM : SIDE_DBM_LEAST)) || (!p->home && db < g->db0 - SIDE_FELL)) return SIDE_FAINT;
    if (noise > (p->home ? SIDE_NOISE - SIDE_WORSE : SIDE_NOISE) || (!p->home && noise > g->noise0 + SIDE_WORSE)) return SIDE_NOISY;      /* the level is well */
    return SIDE_RUNS;
}

/* The picture that is not there may be that of a drone in flight */
static inline int side_guard_flown(const side_guard *g, int64_t now) { return g->real && now - g->real < SIDE_FLOWN_MS; }

/* Without a picture: for some seconds all four wait for one that was lost, then they take turns */
static inline int side_guard_dark(side_guard *g, int flown, int64_t now)
{
    g->looks = 0; g->noise = g->db = g->share = 0;
    if (g->seen && now - g->seen < (flown ? SIDE_GONE_MS : SIDE_LIKE_MS)) { g->turn = 0; return g->rests = SIDE_NONE; }
    if (g->rests) g->last = now;
    g->rests = 0;
    if (!g->turn) g->turn = now;
    if (!flown) return (now - g->turn) % (SIDE_SEEK_MS + SIDE_HOME_MS) < SIDE_SEEK_MS ? SIDE_RUNS : SIDE_WAITS;
    return (now - g->turn) % (SIDE_HOME_MS + SIDE_AWAY_MS) < SIDE_HOME_MS ? SIDE_WAITS : SIDE_RUNS;
}

/* Shapes in the snow. Lines begin the time anew */
static inline int side_guard_snowy(side_guard *g, const side_pic *p, int lines, int64_t ms)
{
    const int step = ms > 100 ? 100 : (int)ms;
    if (p->noise >= 0) g->snow += p->noise < SIDE_SNOW ? step : -step;
    if (g->snow >= SIDE_SNOW_MS) { g->snow = SIDE_SNOW_MS; g->snowy = 1; }
    if (g->snow <= 0) g->snow = g->snowy = 0;
    if (lines) g->snowed = 0;
    if (lines || !p->video || !g->snowy || g->snowed >= SIDE_SNOW_MOST_MS) return 0;
    g->snowed += step;
    return 1;
}

/* 0: listen, else why not */
static inline int side_guard_step(side_guard *g, const side_pic *p, int64_t now)
{
    const int64_t ms = now - g->at;
    g->at = now;
    const int lines = p->lines >= SIDE_LIKE, like = side_guard_snowy(g, p, lines, ms) || lines;
    if (!g->begun && (p->lines > 0 || p->noise >= 0)) g->begun = now;
    if (!lines) g->faint = 0;
    else if (!g->faint) g->faint = now;
    const int flown = side_guard_flown(g, now);
    if (!p->video || p->lines < SIDE_WEAK) g->clear = 0;
    else if (g->clear < SIDE_CLEAR) g->clear++;
    if (g->clear == SIDE_CLEAR || (lines && flown) || (g->faint && p->video && now - g->faint >= SIDE_FAINT_MS)) g->real = now;       /* faint for a while: still the same flight */
    if (like || (p->video && flown)) g->seen = now;
    if (!p->video || (!like && !flown)) {       /* `video` is said some seconds longer than there is one */
        const int why = side_guard_dark(g, flown, now);
        return why == SIDE_RUNS && (!g->begun || now - g->begun < SIDE_BEGIN_MS) ? SIDE_WAITS : why;
    }
    g->turn = 0;
    side_guard_learn(g, p, ms);
    side_pic q = *p;
    const int dips = !p->home && p->lines < SIDE_WEAK && p->lines >= SIDE_BROKEN;
    if (dips && !g->dip) q.lines = SIDE_WEAK;
    g->dip = dips;
    const int quick = p->home ? SIDE_RUNS : side_guard_wrong(g, &q, p->noise < 0 ? g->noise : p->noise, p->db ? p->db : g->db);
    if (!quick) g->bad = 0;
    else if (!g->bad) g->bad = now;
    const int slow = side_guard_wrong(g, &q, g->noise, g->db), wrong = slow ? slow : quick && now - g->bad >= SIDE_QUICK_MS ? quick : SIDE_RUNS;
    if (wrong) {
        if (!g->rests) {        /* twice as long only when it came with the scan */
            g->rest = !p->home && g->last && now - g->last < SIDE_CALM_MS ? g->rest * 2 : SIDE_REST_MS;
            if (g->rest > SIDE_REST_MAX) g->rest = SIDE_REST_MAX;
        }
        g->since = g->last = now;
        return g->rests = wrong;
    }
    if (g->rests) {
        if (g->rests == SIDE_NONE) { g->rests = SIDE_POOR; g->rest = SIDE_REST_MS; g->since = now; }       /* it is back */
        if (p->lines < SIDE_GOOD) g->since = now;
        else if (now - g->since >= g->rest) { g->rests = 0; g->last = now; }
    }
    return g->rests ? g->rests : g->looks < SIDE_KNOWS ? SIDE_WAITS : SIDE_RUNS;
}

/* The panel was opened: who looks for a channel does not wait for a turn that began before */
static inline void side_guard_open(side_guard *g, int64_t now) { g->snowed = 0; if (!side_guard_flown(g, now)) g->turn = 0; }

static inline const char *side_guard_says(int rests)
{
    return rests == SIDE_POOR ? "weak picture" : rests == SIDE_NONE ? "no picture" : rests == SIDE_FAINT ? "weak signal" : rests == SIDE_NOISY ? "noise" : NULL;
}

/* For the log: whether antennas 0 and 1 have come home, also in the turns without a picture. Well is said once for all turns in a row */
#define SIDE_BACK_MS 2000           /* the chip needs some 50 ms */
enum { SIDE_QUIET, SIDE_LEFT, SIDE_HOMED, SIDE_NOT_HOME };
typedef struct { int scans, turn, said; int64_t left; } side_back;      /* left: since when they are to come home, 0: not awaited */
/* went: they were told to go. waits: SIDE_WAITS with the panel open. away: the radio says so, some 34 ms late. ms: how long it took */
static inline int side_back_step(side_back *b, int went, int waits, int away, int64_t now, int *ms)
{
    if (went) {
        const int late = b->turn && b->left, first = !b->scans;
        b->scans = 1; b->turn = 0; b->left = 0;
        return late ? SIDE_NOT_HOME : first ? SIDE_LEFT : SIDE_QUIET;
    }
    if (b->scans && !waits) { b->scans = b->turn = b->said = 0; b->left = now; }
    else if (b->scans && !b->turn) { b->turn = 1; b->left = now; }
    if (!b->left || now - b->left < 100) return SIDE_QUIET;
    *ms = (int)(now - b->left);
    if (away && *ms <= SIDE_BACK_MS) return SIDE_QUIET;
    b->left = 0;
    if (away) return SIDE_NOT_HOME;
    if (b->turn && b->said) return SIDE_QUIET;
    b->said = b->turn;
    return SIDE_HOMED;
}
#endif
