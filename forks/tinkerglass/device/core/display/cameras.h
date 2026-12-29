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
 * A receiver that starts closes the view itself, with a double tap's own call (its see_through.c). Two such calls would open it
 * again. So with "receiver" in the lock's file the view is left to it, and only closed here if it is still open much later.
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
#define CAM_RECEIVER_MS 6000

typedef struct {
    int wanted;                     /* in the last round */
    int ours;                       /* the view that is open, or opens, is there because of us */
    int was_open;
    int tries;                      /* in vain */
    long at;                        /* our last call that opens it, while nothing came of it; 0: none */
    long opened;                    /* since when it is, or was, open */
    long shut;                      /* since when it is closed; 0: it was not open yet */
    long gone;                      /* since when it is not wanted any more; 0: it is */
} cam_t;

/* Each round. want: the lock is held. open: DJI's view. may: no DJI aircraft, and no other picture. worn: DJI would open it. over:
 * the page is on its layer. left_to: a receiver closes it. 1: call the view's switch now */
static inline int cam_step(cam_t *c, int want, int open, int may, int worn, int over, int left_to, long now) {
    if (want && !c->wanted) c->tries = 0;
    c->wanted = want;
    if (c->was_open && !open) { c->ours = 0; c->shut = now; }                    /* closed, by whomever */
    if (open && !c->was_open) { c->at = 0; c->opened = now; }
    if (open && now - c->opened >= CAM_HOLDS_MS) c->tries = 0;                  /* one that DJI closes right away was in vain, too */
    if (c->ours && !open && !c->was_open && now - c->at >= CAM_OPENS_MS) c->ours = 0;   /* DJI has refused */
    c->was_open = open;
    if (want && may) {
        c->gone = 0;
        if (open || !worn) return 0;
        if (c->at && now - c->at < (c->tries < CAM_TRIES ? CAM_AGAIN_MS : CAM_LATER_MS)) return 0;
        if (c->shut && now - c->shut < (c->tries < CAM_TRIES ? CAM_BACK_MS : CAM_LATER_MS)) return 0;
        c->ours = 1;
        c->at = now;
        c->tries++;
        return 1;
    }
    if (!c->ours) { c->gone = 0; return 0; }
    if (!c->gone) c->gone = now;
    if (!open) return 0;                                                       /* on its way: closed once it is there */
    if (over && now - c->gone < CAM_LEAVES_MS) return 0;
    if (left_to && now - c->gone < CAM_RECEIVER_MS) return 0;
    c->ours = 0;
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

/* Nothing to look at: DJI's code is not even asked */
static inline int cam_rests(const cam_t *c, int want, int over) { return !want && !over && !c->ours && !c->wanted; }

#endif
