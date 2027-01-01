/*
 * cameras.h: DJI's camera view for a page that lies over it on a layer of its own (Home's see-through page, mods/home/over).
 *
 * The page's program holds the lock of run/display/cameras.want while it wants the view. Then the view is opened as a double tap
 * would do it, and as long as the page wants it it comes back: after the User or a receiver has closed it, after an aircraft has
 * gone, and when the goggles are worn again (DJI refuses it while they are not). When the lock goes, also because that program
 * ended, a view that was opened for it is closed again; one that the User opened stays.
 *
 * Closed: dji_arhome takes layer 6 back about 300 ms after the cameras go. So the page has to leave that layer first; it is
 * waited for, but not for ever: it also leaves by itself when the cameras' layer goes off.
 *
 * DJI leaves a view open when the goggles are taken off, for hours (2026-12-30: 60 % of a processor for the cameras alone). So one that
 * was opened for the page is closed when nobody has worn them for CAM_OFF_MS without a break, and comes back with the wearer.
 *
 * A receiver that starts wants the view closed, too, and its see_through.c would do that with a double tap's own call. It may start late,
 * or not at all (2026-12-31: DJI's small picture was seen for 5 s), so with "receiver" in the lock's file the view is closed here as
 * always, at once. Our call goes through the receiver's own, which takes it for its own then, or drops it if it has just made one. One
 * that has undone ours all the same: then the view is closed once more.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef CAMERAS_H
#define CAMERAS_H

#include <string.h>

#define CAM_OPENS_MS   8000         /* after our call: it is there because of us. 1.5 s was the longest seen */
#define CAM_AGAIN_MS   3000         /* until the next try: a receiver that has just ended lets none through. While it opens, DJI opens it only once */
#define CAM_LATER_MS   10000        /* the same after CAM_TRIES in vain */
#define CAM_TRIES      3
#define CAM_HOLDS_MS   5000
#define CAM_BACK_MS    1800         /* closed, until it is opened again: the layers go back for 1.5 s */
#define CAM_LEAVES_MS  500          /* the page, from its layer */
#define CAM_RECEIVER_MS 6000        /* after our call: so long a receiver's own may undo it */
#define CAM_OFF_MS     20000        /* not worn: on the forehead for a moment is shorter */
#define CAM_CLOSES_MS  2000         /* after our call: 1.2 s was the longest seen */
#define CAM_FULL_MS    2000         /* after the User's double tap, until it opens: 1.5 s was the longest seen */
#define CAM_FULL_ENDS_MS 500        /* it has closed: DJI's screen takes its own place again within 300 ms */

typedef struct {
    int wanted;                     /* in the last round */
    int ours;                       /* the view that is open, or opens, is there because of us */
    int was_open;
    int tries;                      /* in vain */
    long at;                        /* our last call that opens it, while nothing came of it; 0: none */
    long opened;                    /* since when it is, or was, open */
    long shut;                      /* since when it is closed; 0: it was not open yet */
    long gone;                      /* since when it is not wanted any more; 0: it is */
    long closing;                   /* our last call that closes it, before a receiver came; 0: none, or long ago */
    long off;                       /* our open view is there and nobody wears the goggles since then; 0: somebody does */
    long laid;                      /* our last call that closes it for that; 0: none, or it has done its work */
} cam_t;

/* Nobody has worn them for so long, or the view still closes for that: it is not for the page */
static inline int cam_is_off(const cam_t *c, long now) { return c->laid || (c->off && now - c->off >= CAM_OFF_MS); }

/* Each round. want: the lock is held. open: DJI's view. may: no DJI aircraft, and no other picture. worn: DJI would open it, or nobody knows. over:
 * the page is on its layer. left_to: a receiver starts, and may call, too. 1: call the view's switch now */
static inline int cam_step(cam_t *c, int want, int open, int may, int worn, int over, int left_to, long now) {
    if (want && !c->wanted) c->tries = 0;
    c->wanted = want;
    if (want || now - c->closing >= CAM_RECEIVER_MS) c->closing = 0;
    if (c->was_open && !open) { c->ours = 0; c->shut = now; }                    /* closed, by whomever */
    if (open && !c->was_open) { c->at = 0; c->opened = now; }
    if (open && now - c->opened >= CAM_HOLDS_MS) c->tries = 0;                  /* one that DJI closes right away was in vain, too */
    if (c->ours && !open && !c->was_open && now - c->at >= CAM_OPENS_MS) c->ours = 0;   /* DJI has refused */
    c->was_open = open;
    if (!want || !may || !open || !c->ours || worn) c->off = 0;
    else if (!c->off) c->off = now;
    const int closes = c->laid && now - c->laid < CAM_CLOSES_MS;                  /* a second call would undo it */
    if (!closes && (!open || worn)) c->laid = 0;
    if (want && may) {
        c->gone = 0;
        if (open) {
            if (!c->off || now - c->off < CAM_OFF_MS || (c->laid && now - c->laid < CAM_LATER_MS)) return 0;
            if (over && now - c->off < CAM_OFF_MS + CAM_LEAVES_MS) return 0;
            c->laid = now;
            return 1;
        }
        if (!worn) return 0;
        if (c->at && now - c->at < (c->tries < CAM_TRIES ? CAM_AGAIN_MS : CAM_LATER_MS)) return 0;
        if (c->shut && now - c->shut < (c->tries < CAM_TRIES ? CAM_BACK_MS : CAM_LATER_MS)) return 0;
        c->ours = 1;
        c->at = now;
        c->tries++;
        return 1;
    }
    if (!c->ours) {
        c->gone = 0;
        if (!c->closing || now - c->closing < CAM_CLOSES_MS) return 0;
        c->closing = 0;                                                        /* looked at once: one that opens later is the User's */
        return open && left_to;
    }
    if (!c->gone) c->gone = now;
    if (!open || closes) return 0;                                             /* on its way: closed once it is there */
    if (over && now - c->gone < CAM_LEAVES_MS) return 0;
    c->ours = 0;
    c->closing = now;
    return 1;
}

/* What Home has written into the lock's file: a line for each thing it says, the newest last */
static inline int cam_left_to(const char *text) { return strstr(text, "\nreceiver") != NULL; }

/* The User's double tap while the page is over the view, or was until the last one: 1, and it is not DJI's. The page goes to the small
 * picture and leaves the room to itself, and comes back with the next. DJI's own answer would be to close the view */
static inline int cam_tap(int want, int open, int shown, int *aside) {
    if (!want || !open || (!shown && !*aside)) return 0;
    *aside = !*aside;
    return 1;
}

/* The User's own view, opened with a double tap while Home is in front and does not want it as its ground */
typedef struct {
    long tap;                       /* the last one that was looked at */
    long at;                        /* when it began, and then when it was last open */
    long shuts;                     /* the last tap or call of ours while it was open: it closes. 0: none */
    int is, opened;
} cam_full_t;

enum { CAM_FULL_NOT, CAM_FULL_OPENS, CAM_FULL_IS };

/* Each round. may: Home is in front, no DJI aircraft, no other picture. tap: when DJI last got one, 0: never. While it is not CAM_FULL_NOT the
 * view has the screen alone: Home, which would be a small picture in it, asks for that to be clear (cameras.full) */
static inline int cam_full(cam_full_t *f, int may, long tap, int open, long now) {
    const int is_new = tap != f->tap && now - tap < CAM_FULL_MS;
    if (tap != f->tap && f->is && f->opened && open) f->shuts = now;
    f->tap = tap;
    if (!may) f->is = 0;
    else if (!f->is && is_new && !open) { f->is = 1; f->opened = 0; f->at = now; f->shuts = 0; }
    if (f->is && open) { f->opened = 1; f->at = now; }
    if (f->is && now - f->at >= (f->opened ? CAM_FULL_ENDS_MS : CAM_FULL_MS)) f->is = 0;
    return !f->is ? CAM_FULL_NOT : open ? CAM_FULL_IS : CAM_FULL_OPENS;
}

/* A button in it. 1: close it now. Not while it closes already: a second call would open it again */
static inline int cam_full_shut(cam_full_t *f, long now) {
    if (f->shuts && now - f->shuts < CAM_CLOSES_MS) return 0;
    f->shuts = now;
    return 1;
}

/* Why it is wanted, and not there for the page: rust/app/src/room.rs reads it. NULL: nothing stands against it. aside: tapped away.
 * hidden: another program has the screen. unworn: DJI would not open it */
static inline const char *cam_why_not(int want, int aside, int may, int hidden, int unworn) {
    if (!want) return NULL;
    if (!may) return "aircraft";
    if (hidden) return "screen";
    if (aside) return "aside";
    return unworn ? "not worn" : NULL;
}

/* Nothing to look at: DJI's code is not even asked */
static inline int cam_rests(const cam_t *c, int want, int over) { return !want && !over && !c->ours && !c->wanted && !c->closing; }

#endif
