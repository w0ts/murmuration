/*
 * lens.h — DJI's card with the lenses' values (DuDiopterResidentLayer), shown for two seconds when a lens
 * knob is turned, above every picture.
 *
 *  - Its place among the UI's views: the layer is the last child DJI adds to the UI's root, but what is added
 *    later (a popup, the pills, the overlay card) lies above it. It is raised only when the card shows: each
 *    move draws the whole screen again. An open popup stays above everything else of DJI's.
 *  - Over a hidden GUI (a lease at alpha 0): the UI draws the card and nothing else, and once such a frame is
 *    on its way the GUI's plane comes back with its own transparency. The UI thread draws, the worker sets the
 *    plane; lens_ui and lens_plane are their halves of one state, each moved only by compare and swap.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef LENS_H
#define LENS_H

#include <stddef.h>

typedef struct { int (*count)(void *group); void *(*at)(void *group, int i); } lens_views;

/* Where `view` is in `group` (-1: not in it), how many views lie above it, and the nearest of them. `skip`
 * is not counted (NULL: none); skipped: it lies above. */
typedef struct { int at, above, skipped; void *nearest; } lens_place;

static inline lens_place lens_find(const lens_views *v, void *group, const void *view, const void *skip) {
    lens_place p = { -1, 0, 0, NULL };
    for (int i = v->count(group) - 1; view && i >= 0; i--) {
        void *o = v->at(group, i);
        if (o == view) { p.at = i; return p; }
        if (skip && o == skip) { p.skipped = 1; continue; }
        p.above++;
        p.nearest = o;
    }
    return (lens_place){ -1, 0, 0, NULL };
}

/* What still lay above the popup after it was raised (a view with a higher priority): not tried again for
 * every frame, only when it changes. */
typedef struct { const void *popup; void *nearest; int above; } lens_memo;

static inline int lens_raise_popup(const lens_memo *m, const void *popup, lens_place p) {
    return p.at >= 0 && p.above && !(m->popup == popup && m->nearest == p.nearest && m->above == p.above);
}

enum {
    LENS_OFF,       /* the UI draws everything */
    LENS_DRAW,      /* it draws only the card; the plane is still hidden */
    LENS_READY,     /* such a frame was pushed: the plane may show */
    LENS_SHOWN,     /* the worker shows it */
    LENS_LEAVE,     /* the card is gone: the plane may be hidden */
    LENS_HIDDEN,    /* it is: the UI may draw everything again */
};

static inline int lens_only(int state) { return state != LENS_OFF; }

/* UI thread, every round. hidden: a lease hides the GUI; card: DJI shows it; pushed: a frame drawn with only
 * the card was pushed. */
static inline int lens_ui(int state, int hidden, int card, int pushed) {
    if (!hidden) return LENS_OFF;
    switch (state) {
    case LENS_OFF:    return card ? LENS_DRAW : LENS_OFF;
    case LENS_DRAW:   return !card ? LENS_OFF : pushed ? LENS_READY : LENS_DRAW;
    case LENS_READY:  return card ? LENS_READY : LENS_OFF;
    case LENS_SHOWN:  return card ? LENS_SHOWN : LENS_LEAVE;
    case LENS_LEAVE:  return card ? LENS_SHOWN : LENS_LEAVE;
    case LENS_HIDDEN: return card ? LENS_READY : LENS_OFF;    /* turned again: the picture is still right */
    }
    return LENS_OFF;
}

/* DJI's UI shows the card for its first values too, 60 ms after its layers were there and for 2 s (measured) */
#define LENS_EARLY_MS 4000
static inline int lens_early(long first, long now) { return first < 0 || now - first < LENS_EARLY_MS; }

/* The whole screen has to be drawn again after this change */
static inline int lens_redraw(int was, int now) { return lens_only(was) != lens_only(now); }

/* Worker, before it sets the plane; alpha: the lease's (-1: none) */
static inline int lens_plane(int state, int alpha) { return state == LENS_READY && alpha == 0 ? LENS_SHOWN : state; }

/* The alpha the plane gets */
static inline int lens_alpha(int state, int alpha) { return state == LENS_SHOWN && alpha == 0 ? 255 : alpha; }

/* Worker, after the plane was set for `state` */
static inline int lens_plane_set(int state, int alpha) { return state == LENS_LEAVE && alpha == 0 ? LENS_HIDDEN : state; }

#endif
