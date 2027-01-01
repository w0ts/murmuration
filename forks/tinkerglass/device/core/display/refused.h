/*
 * refused.h: the display refuses a change of DJI's layer (-1001). It does so while DJI's camera view is open, whose program has that
 * layer then. A lease that is taken meanwhile waits until the view has closed: asked again at once then, seldom before, and said once.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef REFUSED_H
#define REFUSED_H

#define REFUSED_MS 200          /* between two tries while the view is open */

typedef struct {
    int code;                   /* the last answer; 0: not refused */
    long since, at;             /* the first, and the last time */
    int told;                   /* the waiting lease knows that the view is in its way */
} refused_t;

/* Not asked in this round */
static inline int refused_rests(const refused_t *r, int view_open, long now) {
    return r->code && view_open && now - r->at < REFUSED_MS;
}

/* Refused with this. 1: to be said */
static inline int refused_is_new(refused_t *r, int code, long now) {
    const int is_new = r->code != code;
    if (!r->code) r->since = now;
    r->code = code;
    r->at = now;
    return is_new;
}

/* waits: a lease waits for the open view. 1: it is to be told, -1: not any more, 0: it knows. The same answer may have come before for
 * somebody else, so this does not go by whether it is new */
static inline int refused_tells(refused_t *r, int waits) {
    if (waits == r->told) return 0;
    r->told = waits;
    return waits ? 1 : -1;
}

/* Done, or nothing waits any more */
static inline void refused_ends(refused_t *r) { r->code = r->told = 0; }

#endif
