/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "track.h"

#include <string.h>

enum { FIRST_LOOK = 32 };           /* the first one shown is among so many */
enum { PICTURES_MOST = 1 << 22 };    /* 19 hours at 60 a second. A damaged index of a few bytes can say 4 billion: counting through them takes minutes */

static const uint8_t *entry(track *t, int which, uint32_t i) {
    table *b = &t->t[which];
    if (i >= b->n) return NULL;
    if (i < b->first || i >= b->first + b->have) {
        const uint32_t room = (uint32_t)(WINDOW / b->width), left = b->n - i;
        b->first = i;
        b->have = left < room ? left : room;
        if (!box_get(t->fd, b->box, b->head + (int64_t)i * b->width, b->b, (size_t)b->have * (size_t)b->width)) { b->have = 0; return NULL; }
    }
    return b->b + (i - b->first) * (uint32_t)b->width;
}

static int table_open(track *t, int which, part_of stbl, const char *type, int head, int width) {
    uint8_t n[4];
    table *b = &t->t[which];
    *b = (table){ .head = head, .width = width };
    if (!box_find(t->fd, stbl, type, 0, &b->box) || !box_get(t->fd, b->box, head - 4, n, 4)) return 0;
    b->n = be32(n);
    return (int64_t)b->n * width <= b->box.end - b->box.at - head;
}

/* A run is <how many> <value>; empty ones are left out */
static int run_next(track *t, int which, uint32_t *i, uint32_t *left, uint32_t *value) {
    for (; !*left; (*i)++) {
        const uint8_t *e = entry(t, which, *i);
        if (!e) return 0;
        *left = be32(e);
        *value = be32(e + 4);
    }
    return 1;
}

static int chunk_begin(track *t, place *p) {
    const uint8_t *e = entry(t, T_RUNS, p->run + 1);
    if (e && be32(e) - 1 <= p->chunk) p->run++;
    if (!(e = entry(t, T_RUNS, p->run))) return 0;
    p->per_chunk = be32(e + 4);
    if (!(e = entry(t, T_CHUNKS, p->chunk))) return 0;
    p->at = t->t[T_CHUNKS].width == 8 ? be64(e) : (int64_t)be32(e);
    p->in_chunk = 0;
    return p->per_chunk > 0 && p->at >= 0;
}

/* What the tables say of picture n */
static int look(track *t, place *p) {
    uint32_t shift = (uint32_t)p->shift;
    const uint8_t *e;
    if (!run_next(t, T_TIMES, &p->times_i, &p->times_left, &p->step)) return 0;
    if (t->t[T_SHIFTS].n && !run_next(t, T_SHIFTS, &p->shifts_i, &p->shifts_left, &shift)) return 0;
    p->shift = (int32_t)shift;
    p->size = t->same_size;
    if (!p->size) {
        if (!(e = entry(t, T_SIZES, p->n))) return 0;
        p->size = be32(e);
    }
    p->key = !t->t[T_KEYS].n;
    while (!p->key && (e = entry(t, T_KEYS, p->keys_i)) && be32(e) <= p->n + 1) {
        if (be32(e) == p->n + 1) p->key = 1;
        p->keys_i++;
    }
    return 1;
}

int track_first(track *t, place *p) {
    *p = (place){ .n = 0 };
    return t->pictures && chunk_begin(t, p) && look(t, p);
}

int track_step(track *t, place *p) {
    if (p->n + 1 >= t->pictures) return 0;
    p->n++;
    p->decode += p->step;
    p->times_left--;
    if (p->shifts_left) p->shifts_left--;
    p->at += p->size;
    if (++p->in_chunk >= p->per_chunk) {
        p->chunk++;
        if (!chunk_begin(t, p)) return -1;
    }
    return look(t, p) ? 1 : -1;
}

static int64_t to_us(const track *t, int64_t v) { return v / t->scale * 1000000 + v % t->scale * 1000000 / t->scale; }
int64_t track_us(const track *t, const place *p) { return to_us(t, p->decode + p->shift - t->zero); }
int64_t track_decode_us(const track *t, const place *p) { return to_us(t, p->decode - t->zero); }

static void remember(track *t, const place *p) {
    if (t->nkeys == KEYS) memmove(t->keys, t->keys + 1, (size_t)--t->nkeys * sizeof t->keys[0]);
    t->keys[t->nkeys++] = *p;
}

/* From the last known key picture on, or from the very first one when it is before all that are known */
static int find_from(track *t, int64_t us, place *p) {
    if (t->nkeys && us >= track_us(t, &t->keys[0])) { *p = t->keys[t->nkeys - 1]; return 1; }
    t->nkeys = 0;
    t->passed = -1;
    if (!track_first(t, p)) return 0;
    remember(t, p);                         /* also when it is none: nothing is before it */
    return 1;
}

int track_find(track *t, int64_t us, place *best) {
    place p;
    if (!find_from(t, us, &p)) return 0;
    if (us > t->passed) {
        while (track_step(t, &p) > 0) {
            if (track_us(t, &p) - to_us(t, p.shift) > us) break;       /* decoded after it: so are all that follow */
            if (p.key && track_us(t, &p) <= us) remember(t, &p);
        }
        t->passed = us;
    }
    int i = t->nkeys - 1;
    while (i > 0 && track_us(t, &t->keys[i]) > us) i--;
    *best = t->keys[i];
    return 1;
}

int track_reorders(track *t) {
    const uint8_t *e;
    uint32_t one = 0;
    for (uint32_t i = 0; (e = entry(t, T_SHIFTS, i)); i++) {
        if (!i) one = be32(e + 4);
        else if (be32(e + 4) != one) return 1;
    }
    return 0;
}

int track_open(track *t, int fd, part_of stbl, uint32_t scale) {
    uint8_t b[12];
    part_of sizes;
    place p;
    memset(t, 0, sizeof *t);
    t->fd = fd;
    t->scale = scale;
    if (!scale || !box_find(fd, stbl, "stsz", 0, &sizes) || !box_get(fd, sizes, 0, b, sizeof b)) return 0;
    t->same_size = be32(b + 4);
    t->pictures = be32(b + 8);
    if (t->pictures > PICTURES_MOST) return 0;
    if (!t->same_size && !table_open(t, T_SIZES, stbl, "stsz", 12, 4)) return 0;
    if (!table_open(t, T_TIMES, stbl, "stts", 8, 8) || !table_open(t, T_RUNS, stbl, "stsc", 8, 12)) return 0;
    if (!table_open(t, T_CHUNKS, stbl, "stco", 8, 4) && !table_open(t, T_CHUNKS, stbl, "co64", 8, 8)) return 0;
    if (!table_open(t, T_SHIFTS, stbl, "ctts", 8, 8)) t->t[T_SHIFTS].n = 0;     /* these two may be missing */
    if (!table_open(t, T_KEYS, stbl, "stss", 8, 4)) t->t[T_KEYS].n = 0;
    if (!track_first(t, &p)) return 0;
    int64_t zero = p.decode + p.shift;
    for (int i = 0; i < FIRST_LOOK && track_step(t, &p) > 0; i++) if (p.decode + p.shift < zero) zero = p.decode + p.shift;
    t->zero = zero;
    return 1;
}
