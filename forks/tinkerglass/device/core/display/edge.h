/*
 * edge.h: our panel at the left edge of DJI's picture. When is Left ours, what follows from it, and when does DJI get the
 * screen and the buttons back? Off unless the setting says so (core.display, dji_panels).
 *
 *  - Up, Down and Right are always DJI's, whose own panels they open: nothing here takes them,
 *    but for the moment after a warning of DJI's below, in which no button counts.
 *  - Left is ours only while Home shows a sign of life (EDGE_BEAT_MS), DJI's flight view has the focus, and nothing of
 *    DJI's (a dialog, a menu) and no card of ours is on the screen. Else it is DJI's, as ever.
 *  - A press that was taken is never given back later: it opens a panel, or it is lost. So a button does nothing it was not
 *    pressed for. After Home has died that is at most what is pressed in EDGE_BEAT_MS.
 *  - A panel that was asked for has EDGE_COMES_MS to come. Meanwhile Left once more does nothing; every other button is DJI's,
 *    and takes the wish back. A card that comes later is not shown.
 *  - None came in that time, though Home gives signs of life: Left is DJI's for EDGE_FAILED_MS, then it is tried
 *    again. So a Home that lives and never draws costs one press now and then.
 *  - A card without its first picture holds no buttons and is not shown, however long its program takes: none that was asked
 *    for here, and none at all over an armed aircraft.
 *  - Home can leave Left to DJI for a while (edge_theirs): DJI legacy.
 *  - DJI's dialog or a new notification: the panel goes at once and does not come back. For EDGE_CALM_MS no button counts, so
 *    that an OK meant for the panel does not answer DJI's question. A notification without a panel changes nothing.
 *  - Without a sign of life for EDGE_HANGS_MS an open panel goes.
 *  - Over an armed aircraft only a panel that was asked for is shown, and only where edge_fits() allows it.
 *  - The worker says all this anew each round. Is its word older than EDGE_WORD_MS, it does not count: everything is DJI's.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef EDGE_H
#define EDGE_H

#include <stdint.h>
#include <stdio.h>

#define EDGE_BEAT_MS   500
#define EDGE_COMES_MS  1000
#define EDGE_FAILED_MS 10000
#define EDGE_CALM_MS   350
#define EDGE_HANGS_MS  1500
#define EDGE_WORD_MS   200
#define EDGE_SAME_MS   3000            /* DJI's same notification, this long after the last: a new one */
#define EDGE_AIR_MS    100             /* between two looks at the files that say whether an aircraft is there */

#define EDGE_BACK_WAITS 1              /* over an armed aircraft Back opens nothing. 0: it asks for Home, whose page edge_shows() then has to allow */

#define EDGE_JOYSTICK  "omc_keys"
#define EDGE_WISH      TG_PATH_RAM_TMP "/tinkerglass-panel"      /* read by Home: edge_text() */
#define EDGE_THEIRS    TG_PATH_RAM_TMP "/tinkerglass-panel-dji"  /* Home's: until=<ms>, Left is DJI's */
#define EDGE_THEIRS_MS 5000            /* and never for longer */
/* DJI's notification object, fw 01.00.1600 (as forks/fpvos reads it) */
#define EDGE_NOTE_KIND 128
#define EDGE_NOTE_CODE 132

/* DJI's battery, signal and distance lie at the bottom. How high, nobody has measured yet */
#define EDGE_W         1920
#define EDGE_H_        1080
#define EDGE_FOOT      160
#define EDGE_MOST      40              /* a panel's part of the screen, in percent */

typedef enum { EDGE_NONE, EDGE_LEFT } edge_side;
typedef enum { EDGE_REST, EDGE_ASKED, EDGE_OPEN, EDGE_SENT_OFF } edge_phase;
enum { EDGE_OURS = 1 /* Left opens the panel */, EDGE_DEAF = 2 /* Left does nothing */, EDGE_CALM = 4 /* no button counts */ };
typedef enum { EDGE_NOTHING, EDGE_ASK, EDGE_TAKE_BACK /* the wish, or the panel */ } edge_does;

typedef struct {
    int on, view;                       /* the setting; DJI's flight view has the focus */
    int taken;                          /* a hidden GUI, a menu, or a card that is not the answer */
    int dialog, notes;                  /* DJI's: one is there; how many notifications have come so far */
    long quiet_ms;                      /* since Home's last sign of life; -1: no Home */
    int held;                           /* a program has a card open, with a picture or not yet */
    uint32_t card;                      /* the number the card on the screen answers; 0: none */
} edge_sees;

typedef struct { edge_phase phase; edge_side side; uint32_t seq; long until, calm_until, djis_until; int notes; } edge_state;

/* until: what Home has written, 0: nothing. A time further away than EDGE_THEIRS_MS is none */
static inline int edge_theirs(long until, long now) { return now < until && until - now <= EDGE_THEIRS_MS; }

static inline int edge_may(const edge_state *e, const edge_sees *s, long now) {
    return s->on && s->view && !s->taken && !s->dialog && s->quiet_ms >= 0 && s->quiet_ms < EDGE_BEAT_MS && now >= e->calm_until && now >= e->djis_until;
}

/* What the reader of the buttons goes by until the next round */
static inline int edge_word(const edge_state *e, const edge_sees *s, long now) {
    if (!s->on) return 0;
    if (now < e->calm_until) return EDGE_CALM;
    if (e->phase == EDGE_ASKED) return EDGE_DEAF;
    return e->phase == EDGE_REST && edge_may(e, s, now) ? EDGE_OURS : 0;
}

/* ... and that word, read at `now`: too old, the worker hangs, and everything is DJI's */
static inline int edge_heard(int word, long at, long now) { return now - at <= EDGE_WORD_MS ? word : 0; }

static inline edge_does edge_rest(edge_state *e, edge_phase to) {
    e->phase = to;
    e->side = EDGE_NONE;
    return EDGE_TAKE_BACK;
}

/* Left, that the reader took. The world may have changed since: then it is lost */
static inline edge_does edge_press(edge_state *e, edge_side side, const edge_sees *s, long now) {
    if (e->phase != EDGE_REST || !edge_may(e, s, now)) return EDGE_NOTHING;
    e->phase = EDGE_ASKED;
    e->side = side;
    if (!++e->seq) e->seq = 1;
    e->until = now + EDGE_COMES_MS;
    return EDGE_ASK;
}

/* DJI got another button */
static inline edge_does edge_other(edge_state *e, const edge_sees *s) {
    return e->phase == EDGE_ASKED ? edge_rest(e, s->held ? EDGE_SENT_OFF : EDGE_REST) : EDGE_NOTHING;
}

/* Every round, before edge_word */
static inline edge_does edge_round(edge_state *e, const edge_sees *s, long now) {
    const int busy = e->phase == EDGE_ASKED || e->phase == EDGE_OPEN, note = s->notes != e->notes;
    e->notes = s->notes;
    if (!busy) {
        if (e->phase == EDGE_SENT_OFF && (s->card ? s->card != e->seq : !s->held)) e->phase = EDGE_REST;      /* its card is really gone */
        return EDGE_NOTHING;
    }
    if (s->dialog || note) {
        if (e->phase == EDGE_OPEN) e->calm_until = now + EDGE_CALM_MS;
        return edge_rest(e, EDGE_SENT_OFF);
    }
    if (!s->on || s->taken || s->quiet_ms < 0) return edge_rest(e, EDGE_SENT_OFF);
    if (e->phase == EDGE_ASKED) {
        if (s->card == e->seq) e->phase = EDGE_OPEN;
        else if (now >= e->until || s->quiet_ms >= EDGE_BEAT_MS) {
            if (now >= e->until) e->djis_until = now + EDGE_FAILED_MS;
            return edge_rest(e, s->held ? EDGE_SENT_OFF : EDGE_REST);
        }
        return EDGE_NOTHING;
    }
    if (s->card != e->seq) return edge_rest(e, EDGE_REST);                              /* closed by Home */
    return s->quiet_ms >= EDGE_HANGS_MS ? edge_rest(e, EDGE_SENT_OFF) : EDGE_NOTHING;
}

/* On the screen, not too big, and DJI's lower strip stays free */
static inline int edge_fits(int x, int y, int w, int h) {
    if (w <= 0 || h <= 0 || x < 0 || y < 0 || w > EDGE_W - x || h > EDGE_H_ - EDGE_FOOT - y) return 0;
    return (long)w * h * 100 <= (long)EDGE_W * EDGE_H_ * EDGE_MOST;
}

/* May this card be shown, and have the buttons? drawn: its first picture is there. answers: its number, 0: it answers nothing.
 * With the setting off as ever; only a panel that is still there goes */
static inline int edge_shows(const edge_state *e, int on, int armed, int drawn, uint32_t answers, int fits) {
    if (!on) return !answers;
    if (!drawn) return e->phase == EDGE_REST && !armed;
    if (answers) return answers == e->seq && (e->phase == EDGE_ASKED || e->phase == EDGE_OPEN) && fits;
    return !armed;
}

/* The wish, for Home. until: CLOCK_MONOTONIC, ms */
static inline int edge_text(const edge_state *e, char *out, size_t n) {
    static const char *const SAYS[] = { "none", "left" };
    return snprintf(out, n, "seq=%u\nside=%s\nuntil=%ld\n", e->seq, SAYS[e->side], e->side ? e->until : 0);
}

#endif
