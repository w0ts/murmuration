/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "back.h"

#include <stdio.h>
#include <string.h>

enum { QUIET_US = 300000, STUCK_US = 3000000, SOON_US = 100000, LATE_US = 100000, APART_US = 10000 /* two pictures, when it catches up */, PANEL_HZ = 60 /* more in a second are not seen */, FEW = 8 /* too few to measure by */, EMPTY_MOST = 3 /* rounds without a picture, one after the other */ };
static const double SURE = 0.45;        /* of what the decoder was measured to do: at the edge of a group two rounds follow each other */

int back_every(double shown_s, double group, double decodes_s, int keeps) {
    if (decodes_s <= 0) return 1;       /* not measured yet: the first round tells */
    const double by_decoder = shown_s * group / (SURE * decodes_s * keeps), by_panel = shown_s / PANEL_HZ, most = by_decoder > by_panel ? by_decoder : by_panel;
    if (!(most < EVERY_MOST)) return EVERY_MOST;
    int n = 1;
    while (n < most - 0.01) n++;
    return n;
}

static double per_second(const show *w) { return -w->percent / 100.0 * 1e6 / (double)w->s->frame_us; }

static void forget(show *w) {
    for (int i = 0; i < w->n; i++) out_drop(w->q[i].picture);
    w->n = w->b.fresh = 0;
}

void back_leave(show *w) {
    forget(w);
    w->b.on = w->b.runs = 0;
}

void back_from(show *w, int64_t us, int now_shown, int64_t now) {
    const double speed = w->b.speed;
    const int64_t group = w->b.group;
    forget(w);
    w->b = (back){ .on = 1, .before = us, .speed = speed, .group = group > 0 ? group : 1, .group_at = -1 };
    w->has_next = w->ended = w->over = w->bad = 0;
    w->valid_from = w->number;
    w->searching = !now_shown;
    w->clock_us = us;
    w->clock_at = w->asked = w->heard = now;
}

/* ---- one round: from the key picture to what was shown last ---- */

static int read_next(show *w) {
    if (w->has_next) return 1;
    const int r = w->s->next(w->s, &w->next);
    w->has_next = r == NEXT_PICTURE;
    if (r == NEXT_BAD) w->bad = 1;
    return w->has_next;
}

/* q: first the ones of the rounds before, the next to be shown in front; then this round's (fresh), the oldest in front */
static void round_begin(show *w, int64_t now) {
    back *b = &w->b;
    if (w->s->jump(w->s, b->before - 1) != 0) { w->why = "It cannot be read"; return; }
    w->has_next = 0;
    w->valid_from = w->number;
    b->fed = b->got = 0;
    b->last = b->came = -1;
    w->heard = now;
    if (!read_next(w) || w->next.us >= b->before) { b->first = 1; return; }     /* nothing is before it */
    b->key = w->next.us;
    const int64_t long_ = (b->before - b->key) / w->s->frame_us + 1;
    if (b->key != b->group_at) { b->group_at = b->key; b->group = long_; }
    b->every = back_every(per_second(w), (double)b->group, b->speed, out_keeps());
    b->runs = 1;
}

static void round_end(show *w) {
    back *b = &w->b;
    const int64_t oldest = b->fresh ? w->q[w->n - b->fresh].us : b->key;
    if (b->got >= FEW && b->last_at > b->first_at) {
        const double now = (b->got - 1) * 1e6 / (double)(b->last_at - b->first_at);
        b->speed = b->speed > 0 ? (b->speed + now) / 2 : now;
    }
    b->empty = b->fresh ? 0 : b->empty + 1;
    b->before = oldest;
    if (oldest <= b->key) {                             /* on in the group before, at the same distance; but not past the very first picture */
        b->before -= (b->every - 1) * w->s->frame_us;
        if (b->before < 1 && oldest > 0) b->before = 1;
    }
    if (b->before <= 0) b->first = 1;
    for (int i = w->n - b->fresh, k = w->n - 1; i < k; i++, k--) { const waiting p = w->q[i]; w->q[i] = w->q[k]; w->q[k] = p; }      /* from behind */
    b->fresh = b->runs = 0;
    b->rounds++;
}

static void feed(show *w) {
    back *b = &w->b;
    while (out_room() && (!b->fed || w->s->reorders)) {         /* reordered: more push the last ones out */
        if (!read_next(w)) { b->fed = 1; return; }
        if (w->next.decode_us >= b->before) {
            b->fed = 1;
            if (!w->s->reorders) return;
        }
        w->times[w->number % RING] = w->next.us;
        if (out_give(w->next.data, w->next.len, w->number) != 0) return;
        if (w->next.us < b->before && w->next.us > b->last) b->last = w->next.us;
        w->number++;
        w->has_next = 0;
    }
}

static void keep(show *w, waiting p) {
    back *b = &w->b;
    if (w->n >= out_keeps()) {
        if (!b->fresh) { out_drop(p.picture); return; }         /* cannot be: a round begins with room */
        const int oldest = w->n - b->fresh;
        out_drop(w->q[oldest].picture);
        memmove(w->q + oldest, w->q + oldest + 1, (size_t)(b->fresh - 1) * sizeof w->q[0]);
        w->n--;
        b->fresh--;
    }
    w->q[w->n++] = p;
    b->fresh++;
}

static void take(show *w, int64_t now) {
    back *b = &w->b;
    uint32_t number;
    for (int p; (p = out_ready(&number)) >= 0;) {
        if ((int32_t)(number - w->valid_from) < 0 || (int32_t)(number - w->number) >= 0 || !b->runs) { out_drop(p); continue; }
        const waiting one = { p, w->times[number % RING] };
        w->heard = b->last_at = now;
        if (!b->got) b->first_at = now;
        const int wanted = one.us < b->before && b->got % b->every == 0 && one.us > b->came;
        b->got++;
        if (wanted) keep(w, one); else out_drop(p);
        if (one.us > b->came) b->came = one.us;
    }
}

/* ---- the screen ---- */

static int64_t due_at(const show *w) { return w->clock_at + (w->clock_us - w->q[0].us) * 100 / -w->percent; }

static void show_first(show *w, int64_t now) {
    w->b.shown_at = now;
    show_put(w, w->q[0], now);
    w->n--;
    memmove(w->q, w->q + 1, (size_t)w->n * sizeof w->q[0]);
}

static void due(show *w, int64_t now) {
    back *b = &w->b;
    if (!(w->n - b->fresh)) {                       /* the decoder is late: the clock waits */
        if (!b->dry && !b->first) b->waits++;
        b->dry = 1;
        return;
    }
    const int64_t late = now - due_at(w);
    if (late < 0 || now - b->shown_at < APART_US) return;
    if (b->dry || late > LATE_US) { w->clock_us = w->q[0].us; w->clock_at = now; }      /* on from here: none is left out */
    b->dry = 0;
    show_first(w, now);
}

/* Early enough that it is done when the kept ones have been shown, and not before a good part of the room is free */
static int is_time(const show *w) {
    const back *b = &w->b;
    const int keeps = out_keeps();
    if (b->runs || b->first || w->n >= keeps) return 0;
    const double lasts = w->n * b->every / per_second(w), takes = b->speed > 0 ? (double)b->group / b->speed : 0;
    return w->n <= keeps / 2 || lasts < takes / SURE;
}

int64_t back_step(show *w, int64_t now) {
    back *b = &w->b;
    if (is_time(w)) round_begin(w, now);
    if (w->why) return now + SOON_US;
    take(w, now);
    if (b->runs) feed(w);
    if (b->runs && b->fed && (b->came >= b->last || now - w->heard > QUIET_US)) round_end(w);       /* the last ones may not come out: without them */
    if (b->runs && !b->fed && now - w->heard > STUCK_US) w->why = "The decoder does not go on";
    if (b->empty >= EMPTY_MOST && !w->n) w->why = w->shown ? "The decoder does not go on" : "The decoder gives no picture";       /* not through all of a long recording */
    if (w->searching && w->n - b->fresh) show_first(w, now);
    else if (w->goes && !w->ended) due(w, now);
    if (b->first && !w->n && !b->runs && !w->ended && (w->goes || w->searching)) {
        if (!w->shown) w->why = w->bad ? "It cannot be read" : "The decoder gives no picture";
        w->ended = 1;
        w->searching = 0;
    }
    if (is_time(w)) return now;
    int64_t next = w->goes && w->n - b->fresh ? due_at(w) : now + SOON_US;
    if (next < b->shown_at + APART_US) next = b->shown_at + APART_US;
    return next < now + SOON_US ? next : now + SOON_US;
}
