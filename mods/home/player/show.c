/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "show.h"
#include "back.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { QUIET_US = 300000 /* after the last encoded picture: no more will come out */, LATE_US = 200000 /* behind by more: it goes on from there */,
       STUCK_US = 3000000, SOON_US = 100000 };

int show_begin(show *w, source *s, int64_t from_us, int percent, int64_t now) {
    *w = (show){ .s = s, .goes = 1, .percent = percent, .number = 1, .spare.picture = -1, .next = { .cap = INPUT_BYTES } };
    w->next.data = malloc(INPUT_BYTES);
    if (!w->next.data) return -1;
    show_jump(w, from_us, now);
    return 0;
}

void show_end(show *w) { free(w->next.data); w->next.data = NULL; }

static void drop_spare(show *w) {
    if (w->spare.picture >= 0) out_drop(w->spare.picture);
    w->spare.picture = -1;
}

void show_jump(show *w, int64_t us, int64_t now) {
    if (us > w->s->us) us = w->s->us;
    if (us < 0) us = 0;
    drop_spare(w);
    for (int i = 0; i < w->n; i++) out_drop(w->q[i].picture);
    w->n = w->has_next = w->over = w->bad = w->ended = 0;
    w->valid_from = w->number;
    w->at = us;
    w->searching = 1;
    if (w->percent < 0) { back_from(w, us + 1, 0, now); return; }
    w->asked = w->heard = now;
    if (w->s->jump(w->s, us) != 0) w->why = "It cannot be read";
}

int64_t show_gone(const show *w, int64_t now) { return (now - w->clock_at) * (w->percent < 0 ? -w->percent : w->percent) / 100; }

/* The picture on the screen stays until the next one is due */
void show_speed(show *w, int percent, int64_t now) {
    const int turns = (percent < 0) != (w->percent < 0), searches = w->searching;
    w->percent = percent;
    w->clock_us = w->at;
    w->clock_at = now;
    if (!turns) return;
    if (percent > 0) { back_leave(w); show_jump(w, w->at, now); return; }
    drop_spare(w);
    back_from(w, searches ? w->at + 1 : w->at, !searches, now);
}

void show_go(show *w, int goes, int64_t now) {
    if (goes && !w->goes) { w->clock_us = w->at; w->clock_at = now; w->heard = now; }
    w->goes = goes;
}

static void feed(show *w) {
    while (!w->over && out_room()) {
        if (!w->has_next) {
            const int r = w->s->next(w->s, &w->next);
            if (r != NEXT_PICTURE) { w->over = 1; w->bad = r == NEXT_BAD; return; }
            w->has_next = 1;
        }
        w->times[w->number % RING] = w->next.us;
        if (out_give(w->next.data, w->next.len, w->number) != 0) return;       /* again at the next step */
        w->number++;
        w->has_next = 0;
    }
}

void show_put(show *w, waiting p, int64_t now) {
    if (!w->shown) fprintf(stderr, "player: first picture after %lld ms\n", (long long)(now - w->asked) / 1000);
    else if (w->searching) fprintf(stderr, "player: jump to %lld ms took %lld ms\n", (long long)p.us / 1000, (long long)(now - w->asked) / 1000);
    w->shown++;
    w->at = p.us;
    if (w->searching) { w->clock_us = p.us; w->clock_at = now; }
    w->searching = 0;
    out_show(p.picture);
}

static void take(show *w, int64_t now) {
    uint32_t number;
    for (int p; w->n < PICTURES_MAX && (p = out_ready(&number)) >= 0;) {
        if ((int32_t)(number - w->valid_from) < 0 || (int32_t)(number - w->number) >= 0) { out_drop(p); continue; }
        w->heard = now;
        const waiting one = { p, w->times[number % RING] };
        if (!w->searching) w->q[w->n++] = one;
        else if (one.us < w->at) { drop_spare(w); w->spare = one; }
        else { drop_spare(w); show_put(w, one, now); }
    }
}

/* The newest one whose time has come */
static void due(show *w, int64_t now) {
    int64_t t = w->clock_us + show_gone(w, now);
    if (w->n && t - w->q[0].us > (int64_t)LATE_US * w->percent / 100) { w->clock_us = t = w->q[0].us; w->clock_at = now; }
    int k = 0;
    while (k < w->n && w->q[k].us <= t) k++;
    if (!k) return;
    for (int i = 0; i < k - 1; i++) { out_drop(w->q[i].picture); w->late++; }
    show_put(w, w->q[k - 1], now);
    w->n -= k;
    memmove(w->q, w->q + k, (size_t)w->n * sizeof w->q[0]);
}

int64_t show_step(show *w, int64_t now) {
    if (w->why) return now + SOON_US;
    if (w->b.on) return back_step(w, now);
    take(w, now);
    feed(w);
    if (w->goes && !w->searching) due(w, now);
    const int quiet = now - w->heard > QUIET_US;
    if (w->over && quiet && w->searching && w->spare.picture >= 0) {    /* a jump to behind the last picture shows that one */
        const waiting last = w->spare;
        w->spare.picture = -1;
        show_put(w, last, now);
    }
    if (w->over && quiet && !w->n && (w->goes || w->searching)) {
        if (!w->shown) w->why = w->bad ? "It cannot be read" : "The decoder gives no picture";
        else if (w->bad && !w->ended) fprintf(stderr, "player: the recording breaks off at %lld ms\n", (long long)w->at / 1000);
        w->ended = 1;
        w->searching = 0;
    }
    if (!w->over && !w->n && (w->goes || w->searching) && now - w->heard > STUCK_US) w->why = "The decoder does not go on";
    const int64_t next = w->goes && w->n ? w->clock_at + (w->q[0].us - w->clock_us) * 100 / w->percent : now + SOON_US;
    return next < now + SOON_US ? next : now + SOON_US;
}
