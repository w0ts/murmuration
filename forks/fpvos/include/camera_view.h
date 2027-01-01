/*
 * camera_view.h: DJI's camera view (Real View) beside a session: what becomes of a double tap on the goggles, which opens it, or closes it.
 *
 * With the aircraft's video in a corner (vst type 1, the usual one) DJI's media service shows that video on VIDEO0, the plane our picture is on.
 * Opened over our picture, the corner never gets its plane, and closing the view aborts dji_media_server ("Can't get mb_channel, the rmlsync
 * channel attr is not enabled", VirtualBackVST::stop); every restart of it aborts again in DisplaySink::deinit while the plane is ours, about every
 * 5 s. So the plane goes back first (fpvos_screen.h, "away"): a tap that would open the view is held until the receiver has let go, and when the
 * view is closed, and the UI has had CV_SETTLE_MS for its planes, the receiver takes it back.
 *
 * Taps come to cv_tap, what VstManager tells to cv_state, and the guard's rounds to cv_step. After the camera_view.h of the OpenOFDM mod.
 * Pure logic with no I/O or clock, for the host test.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef CAMERA_VIEW_H
#define CAMERA_VIEW_H
#include <stdint.h>

#define CV_ASK_MS    4500               /* for the receiver to give the screen up (it takes some 100 ms, up to 3 s with the panel at the camera's rate) */
#define CV_OPEN_MS   8000               /* for the view to open after the tap (1.5 s seen) */
#define CV_SETTLE_MS 1500               /* after it closed: DJI's liveview lets VIDEO0 go (the Analog mod's) */
#define CV_SHUT_MS   2000               /* VstManager says closed while nothing was pushed: a push missed */

enum { CV_IDLE, CV_ASKED, CV_OPENING, CV_OPEN, CV_CLOSING };
enum { CV_PASS, CV_HOLD, CV_DROP };                     /* what becomes of a tap */
enum { CV_NOTHING, CV_TOGGLE, CV_GIVE_UP };             /* cv_step: the held tap now; or never */

typedef struct {
    int st, id;
    int64_t until;                      /* ms: ASKED, OPENING, CLOSING end then */
    int64_t shut;                       /* ms: since VstManager says closed while OPEN, 0: it does not */
} cv_t;

/* Which view wants the screen, 0: none */
static inline int cv_want(const cv_t *c) { return c->st == CV_IDLE ? 0 : c->id; }

static inline void cv_new(cv_t *c, int st, int64_t until) {
    c->id = c->id > 0 && c->id < 999999 ? c->id + 1 : 1;
    c->st = st;
    c->until = until;
    c->shut = 0;
}

/* A double tap. viewer: a receiver runs. HOLD: not to DJI yet, cv_step says when */
static inline int cv_tap(cv_t *c, int viewer, int64_t now) {
    switch (c->st) {
    case CV_IDLE:
        if (!viewer) { cv_new(c, CV_OPENING, now + CV_OPEN_MS); return CV_PASS; }      /* a viewer that starts now keeps off */
        cv_new(c, CV_ASKED, now + CV_ASK_MS);
        return CV_HOLD;
    case CV_OPEN:
        return CV_PASS;                 /* closes it */
    default:
        return CV_DROP;                 /* on its way: a second tap would undo it */
    }
}

/* VstManager's state as pushed to the UI: on (not 0) or off. An off while it opens is one of its failed attempts on
 * the way (seen before every opening): the time decides. */
static inline void cv_state(cv_t *c, int on, int64_t now) {
    if (on) {
        if (c->st == CV_IDLE) cv_new(c, CV_OPEN, 0);    /* not by a tap that came here */
        else c->st = CV_OPEN;
        c->shut = 0;
        return;
    }
    if (c->st == CV_OPEN) { c->st = CV_CLOSING; c->until = now + CV_SETTLE_MS; }
}

/* The guard's round. ack: the number of the view that has the screen, negative if it does not get it; viewer: a receiver runs; open: VstManager says open (-1: not known) */
static inline int cv_step(cv_t *c, int ack, int viewer, int open, int64_t now) {
    switch (c->st) {
    case CV_IDLE:
        if (open == 1) cv_new(c, CV_OPEN, 0);
        return CV_NOTHING;
    case CV_ASKED:
        if (ack == c->id || !viewer) { c->st = CV_OPENING; c->until = now + CV_OPEN_MS; return CV_TOGGLE; }
        if (ack == -c->id || now >= c->until) { c->st = CV_IDLE; return CV_GIVE_UP; }
        return CV_NOTHING;
    case CV_OPENING:
        if (open == 1) { c->st = CV_OPEN; c->shut = 0; }
        else if (now >= c->until) c->st = CV_IDLE;
        return CV_NOTHING;
    case CV_OPEN:
        if (open != 0) { c->shut = 0; return CV_NOTHING; }
        if (!c->shut) c->shut = now;
        else if (now - c->shut >= CV_SHUT_MS) { c->st = CV_CLOSING; c->until = now; }   /* settled long since */
        return CV_NOTHING;
    case CV_CLOSING:
        if (open == 1) c->st = CV_OPEN;
        else if (now >= c->until) c->st = CV_IDLE;
        return CV_NOTHING;
    }
    return CV_NOTHING;
}

/* A close request at the guard's round. open: VstManager says open (-1: not known); age_ms: since it was made. CV_CLOSE_NOW: toggle the view now, as a
 * closing tap (and forget the request); CV_CLOSE_LATER: it is on its way open, keep the request; CV_CLOSE_DONE: nothing (any more) to close */
enum { CV_CLOSE_DONE, CV_CLOSE_NOW, CV_CLOSE_LATER };
#define CV_CLOSE_MAX_MS 15000           /* a request older than this is forgotten: the view did not open in that time */
static inline int cv_close(const cv_t *c, int open, int64_t age_ms) {
    if (age_ms > CV_CLOSE_MAX_MS) return CV_CLOSE_DONE;
    switch (c->st) {
    case CV_OPEN:
        return open == 0 ? CV_CLOSE_LATER : CV_CLOSE_NOW;     /* (state says closed, no push yet: cv_step settles it) */
    case CV_ASKED:
    case CV_OPENING:
        return CV_CLOSE_LATER;                                /* a toggle now would open it, not close it */
    case CV_CLOSING:
        return CV_CLOSE_DONE;                                 /* on its way closed: a toggle could open it again */
    default:
        return open == 1 ? CV_CLOSE_LATER : CV_CLOSE_DONE;    /* IDLE, but open: cv_step makes it OPEN at this round */
    }
}

#endif
