/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * panel_blur.h: the picture, blurred, where a panel of the home screen lies over it. All of the panel's ground is the blurred picture,
 * and nothing of the sharp one. The same file in Analog and fpvOS.
 *
 * The home screen says where its panel is (run/radio/behind) and says so again every half second. Without such a word, with an
 * old or a senseless one, there is no blur: a home screen that hangs or was killed takes nothing from the picture.
 *
 *   level=1..3  on; 0: only measured, nothing is softened (by hand, measure.sh; never from the home screen)
 *   px=<n>      the radius, in pixels of the screen (one standard deviation). Without it, or with a senseless one: light, medium or
 *               strong, as level says
 *   x= y= w= h= the panel, in pixels of the screen, and r= the radius of its corners
 *   at=<ms>     CLOCK_MONOTONIC when it was said. The last line: a file without it is not whole
 *
 * The picture's thread draws its rows as ever. While a panel is open it also keeps a small copy of its pictures (pb_field,
 * pb_nv12), of as many as our thread has time for, and finer for a small radius. It lays the softened rows over its own (pb_rows),
 * for which it mixes two rows that lie ready. The softening itself is done by a thread of our own, behind all others. Armed or not,
 * and the picture comes first:
 *   - it waits for nothing here. The last finished softened rows stay under the panel until the next ones are finished, however
 *     long that takes; half finished ones are never seen, and a picture has them in all of the panel or not at all;
 *   - pictures late again and again that would have been in time without us, more often than before the panel, or on which we spent far
 *     too much: from then on in a cheaper way (PB.eco), without a plain picture in between. The same once more: plain, and tried again
 *     after a while (PB_REST_US), longer each time. Behind a panel it is to be soft always, so it is never given up. Late
 *     pictures close together count once: that is one stall, whoever made it, and there are such without us. Nearly all of them late
 *     for a second is no stall: the processor is full, and that is enough by itself. The log says all of it;
 *   - a weak signal, where that costs the receiver time: plain, until it has been better for a while;
 *   - a panel that has become plain stays so until the next one is opened: never soft and plain in turn behind an open one.
 *
 * Without a request there is no thread and no memory, and the picture's thread tests one flag a picture. The same while nothing is
 * to be shown.
 */
#ifndef PANEL_BLUR_H
#define PANEL_BLUR_H

#include <math.h>
#include <pthread.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#if defined(__linux__)
#include <sys/resource.h>
#endif
#include <time.h>
#include <unistd.h>

#define PB_FILE      "radio/behind" /* in run/ */
#define PB_COLS      640            /* of the small copy, at most */
#define PB_ROWS      360
#define PB_W         1920
#define PB_H         1080
#define PB_OLD_MS    1500           /* the home screen's word */
#ifndef PB_STALE_US
#define PB_STALE_US  5000000        /* so old, something is wrong: plain. Less, and it is plain for a moment after each longer loss of the signal */
#endif
#define PB_HUNG_US   1000000        /* no sign of our thread for so long: plain. It is the one that sees that the panel is closed */
#define PB_SELDOM    8              /* a small copy of every so many-th picture at least, ... */
#define PB_SHARE     8              /* ... of more if our thread needs no more than this part of a core for them */
#define PB_CHEAP     4              /* the cheaper way: at most of every so many-th */
#ifndef PB_FINE
#define PB_FINE      8              /* px: a smaller radius needs a fine copy, one below PB_MIDDLE a middling one */
#define PB_MIDDLE    24
#endif
#ifndef PB_DRAW_US
#define PB_DRAW_US   4000           /* more of the picture's time is too much, be it in time or not */
#endif
#define PB_OVER_MAX  3              /* so often that ... */
#define PB_OVER_OF   300            /* ... in so many pictures: enough */
#define PB_APART     15             /* pictures: late ones so close together are one stall */
#define PB_SETTLE    60             /* pictures after a change: what made it necessary is not held against the new way */
#define PB_FULL      60             /* late ones more than ones in time: this is no stall */
#ifndef PB_REST_US
#define PB_REST_US   5000000        /* the cheaper way was too much, too: plain for so long, then twice as long, ... */
#define PB_REST_MOST 40000000       /* ... at most. In time for so long: as at first */
#endif
#define PB_CALM_US   2000000        /* the signal has to be good for so long */
#define PB_NICE      10             /* our thread */
#define PB_POLL_US   50000
#define PB_LOG_US    10000000
#define PB_CORNER    64
#define PB_LEAST     1              /* px */
#define PB_FURTHEST  200
#define PB_REACH     13             /* the filter's, in cells */
#define PB_WIDE      4.4            /* a wider filter than that, in cells, works on a copy of half the size */

typedef struct { int level, x, y, w, h, r; int64_t at; int px; } pb_ask_t;       /* px 0: as level says */

/* Y, Cb, Cr. cols, rows: [0] of Y, [1] of the colours */
typedef struct { int cols[2], rows[2], w, h; uint64_t born; uint8_t p[3][PB_ROWS][PB_COLS]; } pb_small_t;

typedef struct {
    int x, y, w, h, r, pic_h, level;            /* in the picture's own pixels, all even */
    int span[2];                                /* of Y and of the colours: the picture's height in 1/256 of a row of cells */
    int ask;                                    /* for which request: PB.asked */
    uint64_t born;
    int16_t inset[PB_CORNER];                   /* of the rows at the round corners */
    uint8_t luma[PB_ROWS][PB_W], chroma[PB_ROWS][PB_W];
} pb_soft_t;

/* Three of something: one is written, one is read, one changes hands. Neither side ever waits */
typedef struct { int mid, back, front; } pb_three_t;
#define PB_THREE { 1, 0, 2 }
static inline void pb_give(pb_three_t *t) { t->back = __atomic_exchange_n(&t->mid, t->back | 4, __ATOMIC_ACQ_REL) & 3; }
static inline int pb_take(pb_three_t *t) {
    if (!(__atomic_load_n(&t->mid, __ATOMIC_RELAXED) & 4)) return 0;
    t->front = __atomic_exchange_n(&t->mid, t->front, __ATOMIC_ACQ_REL) & 3;
    return 1;
}

typedef struct { uint32_t n, late, over; uint64_t sum, most, draw, draw_most, age, age_most; } pb_count_t;

static struct {
    int live;                                   /* atomic; the one flag */
    int (*weak)(void);                          /* 1: the receiver needs its time for the signal. NULL: that costs it none */
    void (*say)(const char *line);
    char file[200];
    pthread_t th;
    int runs, quit;
    int told;                                   /* that it cannot run */
    int tired;                                  /* atomic: it cost the picture too much */
    int asked;                                  /* atomic: another number for each other panel, place or level */
    pthread_mutex_t mu; pthread_cond_t cv; int posted;
    pb_small_t *small; pb_soft_t *soft;         /* three each */
    pb_three_t in, out;
    int draws;                                  /* atomic: softened rows may be laid over the picture */
    uint64_t seen;                              /* atomic: when our thread last came by */
    int far;                                    /* atomic: the radius */
    int eco;                                    /* atomic: the cheaper way, until pb_stop */
    int off;                                    /* our thread's: not even that was cheap enough. Plain for a while */
    int every;                                  /* atomic: a small copy of every so many-th picture */
    int least;                                  /* of every one, where a copy holds up no picture: 1. For who draws, before pb_look */
    /* the picture's thread */
    const pb_soft_t *now;
    uint32_t cost;                              /* us, atomic */
    uint32_t recent, recent_of, nth;
    int quiet;                                  /* in so many pictures none is counted as late */
    int slow, full;                             /* this one is; so many more were than were not */
    uint32_t alone, alone_of, usual;            /* late without us: in these pictures, and in as many before */
    uint64_t begun;
    uint32_t gap;                               /* atomic: us from picture to picture */
    int step;                                   /* of its small copy: 0 fine, 1, 2 coarse */
    int wide;                                   /* the picture that is drawn: so many pixels in a row */
    int laid;                                   /* its panel is begun */
    uint64_t age;                               /* of what lies over this picture */
    int copies;                                 /* a small copy of this picture is wanted */
    /* both: atomic counts, [0] measured only, [1] softened */
    pb_count_t count[2];
} PB = { .mu = PTHREAD_MUTEX_INITIALIZER, .cv = PTHREAD_COND_INITIALIZER, .in = PB_THREE, .out = PB_THREE, .every = 2, .least = 2 };

static inline uint64_t pb_us(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000u + (uint64_t)t.tv_nsec / 1000u;
}

/* ---- what the home screen says ---- */
static inline int pb_number(const char *text, const char *key, long long most, long long *out) {
    const size_t n = strlen(key);
    for (const char *l = text; l && *l; l = strchr(l, '\n'), l = l ? l + 1 : NULL) {
        if (strncmp(l, key, n) || l[n] != '=') continue;
        char *end;
        const long long v = strtoll(l + n + 1, &end, 10);
        if (end == l + n + 1 || *end != '\n' || v < 0 || v > most) return 0;
        *out = v;
        return 1;
    }
    return 0;
}

/* 1: a request that makes sense and is not old */
static inline int pb_ask_read(const char *text, int64_t now_ms, pb_ask_t *a) {
    long long level = 0, x = 0, y = 0, w = 0, h = 0, r = 0, at = 0, px = 0;
    if (!pb_number(text, "level", 3, &level) || !pb_number(text, "x", PB_W, &x) || !pb_number(text, "y", PB_H, &y) ||
        !pb_number(text, "w", PB_W, &w) || !pb_number(text, "h", PB_H, &h) || !pb_number(text, "r", PB_CORNER, &r) ||
        !pb_number(text, "at", INT64_MAX, &at)) return 0;
    if (w < 64 || h < 64 || x + w > PB_W || y + h > PB_H || 2 * r > w || 2 * r > h) return 0;
    if (at > now_ms + 100 || now_ms - at > PB_OLD_MS) return 0;
    if (pb_number(text, "px", PB_FURTHEST, &px) && px < PB_LEAST) px = PB_LEAST;
    *a = (pb_ask_t){ (int)level, (int)x, (int)y, (int)w, (int)h, (int)r, at, (int)px };
    return 1;
}

static inline int pb_ask_file(const char *path, pb_ask_t *a) {
    char text[256];
    FILE *f = fopen(path, "r");
    if (!f) return 0;
    const size_t n = fread(text, 1, sizeof text - 1, f);
    fclose(f);
    text[n] = 0;
    return pb_ask_read(text, (int64_t)(pb_us() / 1000u), a);
}

/* ---- the softening: our own thread ---- */
static inline int pb_cells(int span) { return (span + 255) >> 8; }
/* Where the middle of pixel i of n lies among cells that are `span` / 256 long together, in 1/256 of a cell */
static inline int pb_at(int i, int n, int span) {
    const int t = (int)(((int64_t)(2 * i + 1) * span) / (2 * n)) - 128, most = (pb_cells(span) - 1) * 256;
    return t < 0 ? 0 : t > most ? most : t;
}

/* Half of a bell, `k[0]` its middle; all of it is 256. Its reach. What rounding leaves over goes to the next weight, not to the
 * middle: there it would let the sharp picture shine through */
static inline int pb_bell(double sigma, uint16_t k[PB_REACH + 1]) {
    if (sigma < 0.2) { k[0] = 256; k[1] = 0; return 1; }
    int reach = (int)ceil(2.6 * sigma), given = 0;
    if (reach < 1) reach = 1;
    if (reach > PB_REACH) reach = PB_REACH;
    double v[PB_REACH + 1], all = 0, sum = 0;
    for (int i = 0; i <= reach; i++) { v[i] = exp(-0.5 * i * i / (sigma * sigma)); all += i ? 2 * v[i] : v[i]; }
    for (int i = reach; i > 0; i--) {
        sum += v[i] * 256 / all;
        k[i] = (uint16_t)((int)(sum + 0.5) - given);
        given += k[i];
    }
    k[0] = (uint16_t)(256 - 2 * given);
    return reach;
}

/* Beyond the picture's edge it is seen in a mirror: one bright spot at the edge does not become a stripe */
static inline int pb_mirror(int i, int n) {
    i = i < 0 ? -1 - i : i >= n ? 2 * n - 1 - i : i;
    return i < 0 ? 0 : i >= n ? n - 1 : i;
}

/* A copy with half as many columns, or rows. With an odd number the last one stands for itself */
static inline void pb_half(uint8_t (*p)[PB_COLS], int cols, int rows, int across, uint8_t (*to)[PB_COLS]) {
    if (across) {
        for (int r = 0; r < rows; r++) for (int i = 0; i < (cols + 1) / 2; i++) to[r][i] = (uint8_t)((p[r][2 * i] + p[r][2 * i + 1 < cols ? 2 * i + 1 : 2 * i] + 1) >> 1);
        return;
    }
    for (int r = 0; r < (rows + 1) / 2; r++) {
        const uint8_t *a = p[2 * r], *b = p[2 * r + 1 < rows ? 2 * r + 1 : 2 * r];
        for (int i = 0; i < cols; i++) to[r][i] = (uint8_t)((a[i] + b[i] + 1) >> 1);
    }
}

static inline void pb_add(uint16_t *restrict to, const uint8_t *restrict a, const uint8_t *restrict b, unsigned k, int n) {
    for (int i = 0; i < n; i++) to[i] = (uint16_t)(to[i] + (unsigned)(a[i] + b[i]) * k);
}

static inline void pb_done(uint8_t *restrict to, const uint16_t *restrict from, int n) {
    for (int i = 0; i < n; i++) to[i] = (uint8_t)(from[i] >> 8);
}

/* Between `a` and `b` lies `m`: made sharper by k / 64 of each. A radius below half a cell: the cells alone would blur more than that */
static inline void pb_edge(uint8_t *restrict to, const uint8_t *restrict a, const uint8_t *restrict m, const uint8_t *restrict b, int k, int n) {
    const int16_t s = (int16_t)k, all = (int16_t)(64 + 2 * k);
    for (int i = 0; i < n; i++) {
        const int16_t v = (int16_t)((int16_t)(m[i] * all - (a[i] + b[i]) * s + 32) >> 6);
        to[i] = (uint8_t)(v < 0 ? 0 : v > 255 ? 255 : v);
    }
}

/* One direction of the filter: a bell, or `edge` instead of it */
typedef struct { uint16_t k[PB_REACH + 1]; int n, edge; } pb_filter_t;

/* Rows [r0, r1) of a plane, softened both ways into `to` */
static inline void pb_soften(uint8_t (*p)[PB_COLS], int cols, int rows, int r0, int r1, const pb_filter_t *fx, const pb_filter_t *fy, uint8_t (*to)[PB_COLS]) {
    const uint16_t *const kx = fx->k, *const ky = fy->k;
    const int nx = fx->n, ny = fy->n;
    static uint8_t across[PB_ROWS][PB_COLS];
    static const uint8_t none[PB_COLS];
    const int a = r0 - ny < 0 ? 0 : r0 - ny, b = r1 + ny > rows ? rows : r1 + ny;
    uint16_t sum[PB_COLS];
    for (int r = a; r < b; r++) {
        uint8_t line[PB_COLS + 2 * PB_REACH];
        memcpy(line + PB_REACH, p[r], (size_t)cols);
        for (int i = 1; i <= nx; i++) { line[PB_REACH - i] = p[r][pb_mirror(-i, cols)]; line[PB_REACH + cols - 1 + i] = p[r][pb_mirror(cols - 1 + i, cols)]; }
        if (fx->edge) { pb_edge(across[r], line + PB_REACH - 1, line + PB_REACH, line + PB_REACH + 1, fx->edge, cols); continue; }
        for (int i = 0; i < cols; i++) sum[i] = 128;
        pb_add(sum, line + PB_REACH, none, kx[0], cols);
        for (int i = 1; i <= nx; i++) pb_add(sum, line + PB_REACH - i, line + PB_REACH + i, kx[i], cols);
        pb_done(across[r], sum, cols);
    }
    for (int r = r0; r < r1; r++) {
        if (fy->edge) { pb_edge(to[r], across[r > 0 ? r - 1 : 0], across[r], across[r + 1 < rows ? r + 1 : r], fy->edge, cols); continue; }
        for (int i = 0; i < cols; i++) sum[i] = 128;
        pb_add(sum, across[r], none, ky[0], cols);
        for (int i = 1; i <= ny; i++) pb_add(sum, across[pb_mirror(r - i, rows)], across[pb_mirror(r + i, rows)], ky[i], cols);
        pb_done(to[r], sum, cols);
    }
}

/* The panel in the picture, which lies in the middle of the screen. 0: nothing of it is there */
static inline int pb_place(const pb_ask_t *a, int w, int h, pb_soft_t *s) {
    const int dx = (PB_W - w) / 2, dy = (PB_H - h) / 2;
    const int x0 = (a->x - dx + 1) & ~1, y0 = (a->y - dy + 1) & ~1, x1 = (a->x + a->w - dx) & ~1, y1 = (a->y + a->h - dy) & ~1;
    const int whole = x0 >= 0 && y0 >= 0 && x1 <= w && y1 <= h;
    s->x = x0 < 0 ? 0 : x0;
    s->y = y0 < 0 ? 0 : y0;
    s->w = (x1 > w ? w : x1) - s->x;
    s->h = (y1 > h ? h : y1) - s->y;
    s->r = whole ? a->r : 0;                    /* cut off by the picture's edge: no round corners there */
    s->level = a->level;
    s->pic_h = h;
    if (s->w < 16 || s->h < 16) return 0;
    for (int i = 0; i < s->r; i++) {
        const double up = s->r - i - 0.5;
        s->inset[i] = (int16_t)(((int)(s->r - sqrt(s->r * (double)s->r - up * up)) + 1) & ~1);
    }
    return 1;
}

static const int PB_SIGMA[4] = { 0, 12, 30, 60 };       /* light, medium, strong, for a home screen that names no radius */

static inline int pb_far(const pb_ask_t *a) { return a->px ? a->px : PB_SIGMA[a->level]; }

/* What the cells and the straight line from one to the next blur by themselves, the filter need not: 1/12 and 1/6 of a cell, squared */
static inline double pb_rest(double sigma) { return sigma * sigma > 0.25 ? sqrt(sigma * sigma - 0.25) : 0; }
static inline void pb_filter(double sigma, pb_filter_t *f) {
    f->n = pb_bell(pb_rest(sigma), f->k);
    f->edge = (int)((0.25 - sigma * sigma) * 32 + 0.5);
    if (f->edge < 0) f->edge = 0;
}

/* Planes [p0, p1) of the small copy (Y, or both colours) softened, and as wide as the picture. of: 1, or 2 for the colours */
static inline int pb_planes(const pb_small_t *in, int far, int p0, int p1, pb_soft_t *s) {
    static uint8_t soft[2][PB_ROWS][PB_COLS], half[2][2][PB_ROWS][PB_COLS];
    static uint16_t cell[PB_W], part[PB_W];
    const int c = p0 > 0, w = s->w >> c, x = s->x >> c, wide = in->w >> c, high = in->h >> c, y = s->y >> c, h = s->h >> c;
    if (in->cols[c] < 2 || in->rows[c] < 2 || in->cols[c] > PB_COLS || in->rows[c] > PB_ROWS) return 0;
    double sx = (double)far * in->cols[c] / in->w, sy = (double)far * in->rows[c] / in->h;
    int span_x = in->cols[c] * 256, span_y = in->rows[c] * 256;
    uint8_t (*from)[PB_ROWS][PB_COLS] = (uint8_t (*)[PB_ROWS][PB_COLS])in->p + p0;       /* only read */
    for (int n = 0; sx > PB_WIDE || sy > PB_WIDE; n ^= 1) {
        const int across = sx > PB_WIDE;
        for (int k = 0; k < p1 - p0; k++) pb_half(from[k], pb_cells(span_x), pb_cells(span_y), across, half[n][k]);
        if (across) { sx /= 2; span_x /= 2; } else { sy /= 2; span_y /= 2; }
        from = half[n];
    }
    const int cols = pb_cells(span_x), rows = pb_cells(span_y);
    if (cols < 2 || rows < 2) return 0;
    pb_filter_t fx, fy;
    pb_filter(sx, &fx);
    pb_filter(sy, &fy);
    const int r0 = pb_at(y, high, span_y) >> 8, last = (pb_at(y + h - 1, high, span_y) >> 8) + 2;
    const int r1 = last > rows ? rows : last;
    for (int k = 0; k < p1 - p0; k++) pb_soften(from[k], cols, rows, r0, r1, &fx, &fy, soft[k]);
    for (int i = 0; i < w; i++) {
        const int t = pb_at(x + i, wide, span_x), at = t >> 8 > cols - 2 ? cols - 2 : t >> 8;
        cell[i] = (uint16_t)at;
        part[i] = (uint16_t)(t - at * 256);
    }
    for (int r = r0; r < r1; r++) {
        const uint8_t *a = soft[0][r], *b = soft[1][r];
        uint8_t *to = c ? s->chroma[r] : s->luma[r];
        if (!c) for (int i = 0; i < w; i++) {
            const unsigned at = cell[i], f = part[i];
            to[i] = (uint8_t)((a[at] * (256 - f) + a[at + 1] * f + 128) >> 8);
        } else for (int i = 0; i < w; i++) {
            const unsigned at = cell[i], f = part[i];
            to[2 * i] = (uint8_t)((a[at] * (256 - f) + a[at + 1] * f + 128) >> 8);
            to[2 * i + 1] = (uint8_t)((b[at] * (256 - f) + b[at + 1] * f + 128) >> 8);
        }
    }
    s->span[c] = span_y;
    return 1;
}

static inline int pb_make(const pb_small_t *in, const pb_ask_t *a, pb_soft_t *s) {
    if (in->w < 2 || in->h < 2 || in->w > PB_W || in->h > PB_H || a->level < 1 || a->level > 3 || !pb_place(a, in->w, in->h, s)) return 0;
    if (!pb_planes(in, pb_far(a), 0, 1, s) || !pb_planes(in, pb_far(a), 1, 3, s)) return 0;
    s->born = in->born;
    return 1;
}

/* ---- the picture's thread ---- */
static inline void pb_mix(uint8_t *restrict to, const uint8_t *restrict a, const uint8_t *restrict b, unsigned f, int n) {
    const uint16_t g = (uint16_t)(256 - f), h = (uint16_t)f;
    for (int i = 0; i < n; i++) to[i] = (uint8_t)((uint16_t)((uint16_t)(a[i] * g) + (uint16_t)(b[i] * h) + 128) >> 8);
}

static inline void pb_line(const pb_soft_t *s, uint8_t (*from)[PB_W], int span, uint8_t *to, int t, int inset) {
    const int i = t >> 8, n = i + 1 < pb_cells(span) ? i + 1 : i;
    pb_mix(to + s->x + inset, from[i] + inset, from[n] + inset, (unsigned)(t & 255), s->w - 2 * inset);
}

static inline int pb_inset(const pb_soft_t *s, int from_top) {
    const int below = s->h - 1 - from_top, d = from_top < below ? from_top : below;
    return d < s->r ? s->inset[d] : 0;
}

/* The panel's part of the picture's rows [r0, r1), even numbers, on top of what was drawn there. The cheaper way: each second one is
 * the one above it once more */
static inline void pb_lay(const pb_soft_t *s, uint8_t *y, uint8_t *uv, int stride, int r0, int r1) {
    const int a = r0 > s->y ? r0 : s->y, b = r1 < s->y + s->h ? r1 : s->y + s->h, eco = __atomic_load_n(&PB.eco, __ATOMIC_RELAXED);
    pb_soft_t *const m = (pb_soft_t *)s;        /* only read; for the rows' type */
    for (int r = a; r < b; r++) {
        uint8_t *to = y + (size_t)r * (size_t)stride;
        const int inset = pb_inset(s, r - s->y);
        if (eco && (r & 1) && r > a && inset == pb_inset(s, r - 1 - s->y)) memcpy(to + s->x + inset, to - stride + s->x + inset, (size_t)(s->w - 2 * inset));
        else pb_line(s, m->luma, s->span[0], to, pb_at(r, s->pic_h, s->span[0]), inset);
    }
    for (int r = a / 2; r < b / 2; r++) pb_line(s, m->chroma, s->span[1], uv + (size_t)r * (size_t)stride, pb_at(r, s->pic_h / 2, s->span[1]), pb_inset(s, 2 * r - s->y));
}

/* What our thread finished last, if it is for this panel and this picture */
static inline const pb_soft_t *pb_last(int w, int h) {
    const uint64_t t = pb_us();
    const pb_soft_t *s = &PB.soft[PB.out.front];
    const int good = __atomic_load_n(&PB.draws, __ATOMIC_RELAXED) && s->born && s->ask == __atomic_load_n(&PB.asked, __ATOMIC_RELAXED) &&
                     t - s->born < PB_STALE_US && (int64_t)(t - __atomic_load_n(&PB.seen, __ATOMIC_RELAXED)) < PB_HUNG_US &&
                     s->pic_h == h && s->x + s->w <= w;
    PB.age = good ? t - s->born : 0u;
    return good ? s : NULL;
}

/* A new picture of w x h. 0: no panel is open, and nothing else here is to be called for it but pb_plain */
static inline int pb_begin(int w, int h) {
    if (__builtin_expect(!__atomic_load_n(&PB.live, __ATOMIC_ACQUIRE), 1)) return 0;
    pb_take(&PB.out);
    PB.now = pb_last(w, h);
    PB.wide = w;
    PB.laid = 0;
    const uint64_t t = pb_us(), gap = t - PB.begun;
    PB.begun = t;
    if (gap < 100000u) __atomic_store_n(&PB.gap, PB.gap ? (PB.gap * 7u + (uint32_t)gap) / 8u : (uint32_t)gap, __ATOMIC_RELAXED);
    const int far = __atomic_load_n(&PB.far, __ATOMIC_RELAXED);
    PB.step = __atomic_load_n(&PB.eco, __ATOMIC_RELAXED) || far >= PB_MIDDLE ? 2 : far >= PB_FINE;
    PB.copies = ++PB.nth >= (uint32_t)__atomic_load_n(&PB.every, __ATOMIC_RELAXED);
    if (PB.copies) PB.nth = 0;
    __atomic_store_n(&PB.cost, 0u, __ATOMIC_RELAXED);
    return 1;
}

/* For who draws from top to bottom with one thread, before pb_rows: the panel begins in rows [r0, r1), and what was finished since
 * pb_begin is newer. Only before its first row, so a panel is of one picture */
static inline void pb_fresh(int r0, int r1) {
    if (!PB.now || PB.laid || r1 <= PB.now->y) return;
    PB.laid = 1;
    if (!pb_take(&PB.out)) return;
    const pb_soft_t *s = pb_last(PB.wide, PB.now->pic_h);          /* the one before is our thread's again */
    PB.now = s && r0 <= s->y ? s : NULL;
}

/* After rows [r0, r1) were drawn and before they are brought out of the cache */
static inline void pb_rows(uint8_t *y, uint8_t *uv, int stride, int r0, int r1) {
    const pb_soft_t *s = PB.now;
    if (!s || r1 <= s->y || r0 >= s->y + s->h) return;
    const uint64_t t = pb_us();
    pb_lay(s, y, uv, stride, r0, r1);
    __atomic_add_fetch(&PB.cost, (uint32_t)(pb_us() - t), __ATOMIC_RELAXED);      /* begun is finished: no half soft panel */
}

/* The middle of 2 x 2, into `n` cells */
static inline void pb_quarter(uint8_t *restrict to, const uint8_t *restrict a, const uint8_t *restrict b, int n) {
    for (int i = 0; i < n; i++) to[i] = (uint8_t)((a[2 * i] + a[2 * i + 1] + b[2 * i] + b[2 * i + 1] + 2) >> 2);
}

/* Analog: a whole field, 640 wide, Y and both colours apart, once all of it is on the screen */
static inline void pb_field(const uint8_t *y, const uint8_t *cb, const uint8_t *cr, int lines, int w, int h) {
    if (!PB.copies || lines > PB_ROWS) return;
    const uint64_t t = pb_us();
    pb_small_t *s = &PB.small[PB.in.back];
    const int step = PB.step, high = 1 << step, fine = !step;
    s->cols[0] = 640 >> step; s->rows[0] = lines / high;
    s->cols[1] = fine ? 320 : 160; s->rows[1] = lines / (fine ? 2 : 4);
    s->w = w; s->h = h;
    for (int r = 0; r < s->rows[0]; r++) {
        const uint8_t *a = y + (size_t)(high * r) * 640;
        if (fine) memcpy(s->p[0][r], a, 640);
        else if (step == 1) pb_quarter(s->p[0][r], a, a + 640, 320);
        else for (int i = 0; i < 160; i++) {                                    /* two lines of four: it is softened anyway */
            const uint8_t *b = a + 2 * 640;
            s->p[0][r][i] = (uint8_t)((a[4 * i] + a[4 * i + 1] + a[4 * i + 2] + a[4 * i + 3] + b[4 * i] + b[4 * i + 1] + b[4 * i + 2] + b[4 * i + 3] + 4) >> 3);
        }
    }
    for (int k = 1; k < 3; k++) for (int r = 0; r < s->rows[1]; r++) {
        const uint8_t *a = (k == 1 ? cb : cr) + (size_t)((fine ? 2 : 4) * r) * 320, *b = a + (fine ? 1 : 2) * 320;
        if (!fine) pb_quarter(s->p[k][r], a, b, 160);
        else for (int i = 0; i < 320; i++) s->p[k][r][i] = (uint8_t)((a[i] + b[i] + 1) >> 1);
    }
    __atomic_add_fetch(&PB.cost, (uint32_t)(pb_us() - t), __ATOMIC_RELAXED);
}

/* fpvOS: the small copy as the 2D unit made it, NV12, at most PB_COLS x PB_ROWS, of a picture of w x h */
static inline void pb_nv12(const uint8_t *y, const uint8_t *uv, int stride, int cols, int rows, int w, int h) {
    if (!PB.copies) return;
    const uint64_t t = pb_us();
    pb_small_t *s = &PB.small[PB.in.back];
    s->cols[0] = cols; s->rows[0] = rows; s->cols[1] = cols / 2; s->rows[1] = rows / 2; s->w = w; s->h = h;
    for (int r = 0; r < rows; r++) memcpy(s->p[0][r], y + (size_t)r * (size_t)stride, (size_t)cols);
    for (int r = 0; r < rows / 2; r++) {
        uint8_t line[PB_COLS];
        memcpy(line, uv + (size_t)r * (size_t)stride, (size_t)cols);            /* once: that memory may be slow to read */
        for (int i = 0; i < cols / 2; i++) { s->p[1][r][i] = line[2 * i]; s->p[2][r][i] = line[2 * i + 1]; }
    }
    __atomic_add_fetch(&PB.cost, (uint32_t)(pb_us() - t), __ATOMIC_RELAXED);
}
/* What else the picture had to wait for because of us */
static inline void pb_cost(uint32_t us) { __atomic_add_fetch(&PB.cost, us, __ATOMIC_RELAXED); }

static inline void pb_most(uint64_t *to, uint64_t v) {
    if (v > __atomic_load_n(to, __ATOMIC_RELAXED)) __atomic_store_n(to, v, __ATOMIC_RELAXED);
}

/* A picture without a panel. late: so many us too late for the display, 0: in time. How many are late by themselves, by as little as we
 * may be to blame for: only more than that count against us */
static inline void pb_plain(uint32_t late) {
    if (PB.quiet) PB.quiet--;
    else if (late != 0 && late <= PB_DRAW_US) { PB.alone++; PB.quiet = PB_APART; }
    if (++PB.alone_of < PB_OVER_OF) return;
    __atomic_store_n(&PB.usual, PB.alone, __ATOMIC_RELAXED);
    PB.alone = PB.alone_of = 0;
}

/* This picture was too much, whatever pb_end is told. Before that */
static inline void pb_slow(void) { PB.slow = 1; }

/* Whether it cost this picture too much. Now and then does not matter */
static inline void pb_judge(int slow) {
    PB.full = slow ? PB.full + 1 : PB.full ? PB.full - 1 : 0;
    int enough = PB.full >= PB_FULL;
    if (PB.quiet) PB.quiet--;
    else if (slow) {
        PB.quiet = PB_APART;
        const uint32_t usual = __atomic_load_n(&PB.usual, __ATOMIC_RELAXED);
        enough |= __atomic_add_fetch(&PB.recent, 1u, __ATOMIC_RELAXED) >= PB_OVER_MAX + (usual < 2 * PB_OVER_MAX ? usual : 2u * PB_OVER_MAX);
    }
    if (!enough) return;
    PB.quiet = PB_SETTLE;
    PB.full = 0;
    __atomic_store_n(&PB.tired, 1, __ATOMIC_RELAXED);
}

/* The picture is drawn. whole: its small copy is all there. us: what the picture took in all. late: so many us too late for the
 * panel, 0: in time. No later than what we took of it: that is our fault */
static inline void pb_end(int whole, uint32_t us, uint32_t late) {
    const uint32_t cost = __atomic_load_n(&PB.cost, __ATOMIC_RELAXED);
    pb_count_t *c = &PB.count[PB.now != NULL];
    __atomic_add_fetch(&c->n, 1u, __ATOMIC_RELAXED);
    __atomic_add_fetch(&c->late, (uint32_t)(late != 0), __ATOMIC_RELAXED);
    __atomic_add_fetch(&c->sum, us, __ATOMIC_RELAXED);
    __atomic_add_fetch(&c->draw, cost, __ATOMIC_RELAXED);
    pb_most(&c->most, us);
    pb_most(&c->draw_most, cost);
    __atomic_add_fetch(&c->age, PB.age, __ATOMIC_RELAXED);
    pb_most(&c->age_most, PB.age);
    const int over = PB.now && cost > PB_DRAW_US;
    if (over) __atomic_add_fetch(&c->over, 1u, __ATOMIC_RELAXED);
    pb_judge(PB.slow || over || (late && late <= cost));
    PB.slow = 0;
    if (++PB.recent_of >= PB_OVER_OF) { PB.recent_of = 0; __atomic_store_n(&PB.recent, 0u, __ATOMIC_RELAXED); }
    PB.now = NULL;
    if (!whole || !PB.copies) return;
    PB.small[PB.in.back].born = pb_us();
    pb_give(&PB.in);
    if (pthread_mutex_trylock(&PB.mu) == 0) {   /* never waits: our thread looks by itself, too */
        PB.posted = 1;
        pthread_cond_signal(&PB.cv);
        pthread_mutex_unlock(&PB.mu);
    }
}

/* ---- our thread ---- */
typedef struct { uint32_t n; uint64_t cpu, most, since; } pb_work_t;

static inline void pb_report(pb_work_t *w, const pb_ask_t *a, int draws) {
    char t[700] = "";                           /* one text: who writes it may have room for one at a time */
    size_t at = 0;
    const uint64_t now = pb_us();
    const double s = (double)(now - w->since) / 1e6;
    for (int i = 0; i < 2; i++) {
        pb_count_t *c = &PB.count[i];
        const uint32_t n = __atomic_exchange_n(&c->n, 0u, __ATOMIC_RELAXED), late = __atomic_exchange_n(&c->late, 0u, __ATOMIC_RELAXED),
                       over = __atomic_exchange_n(&c->over, 0u, __ATOMIC_RELAXED);
        const uint64_t sum = __atomic_exchange_n(&c->sum, 0u, __ATOMIC_RELAXED), most = __atomic_exchange_n(&c->most, 0u, __ATOMIC_RELAXED),
                       draw = __atomic_exchange_n(&c->draw, 0u, __ATOMIC_RELAXED), draw_most = __atomic_exchange_n(&c->draw_most, 0u, __ATOMIC_RELAXED),
                       age = __atomic_exchange_n(&c->age, 0u, __ATOMIC_RELAXED), age_most = __atomic_exchange_n(&c->age_most, 0u, __ATOMIC_RELAXED);
        if (!n) continue;
        at += (size_t)snprintf(t + at, sizeof t - at, "%spanel blur: %d px%s, %dx%d, a copy of every %d, %.1f s: %u pictures %s, %.2f ms each (most %.2f), of that ours %.3f (most %.2f), %u late, %u over",
                 at ? "\n" : "", a->level ? pb_far(a) : 0, __atomic_load_n(&PB.eco, __ATOMIC_RELAXED) ? ", cheap" : "", a->w, a->h, __atomic_load_n(&PB.every, __ATOMIC_RELAXED), s, n, i ? "softened" : "plain", sum / 1e3 / n, most / 1e3, draw / 1e3 / n, draw_most / 1e3, late, over);
        if (at >= sizeof t) at = sizeof t - 1;
        if (i) at += (size_t)snprintf(t + at, sizeof t - at, ", soft part %.0f ms behind (most %.0f)", age / 1e3 / n, age_most / 1e3);
        if (at >= sizeof t) at = sizeof t - 1;
    }
    if (w->n)
        snprintf(t + at, sizeof t - at, "%spanel blur: softening %.2f ms each (most %.2f), %.1f %% of a core%s", at ? "\n" : "", w->cpu / 1e3 / w->n,
                 w->most / 1e3, s > 0 ? w->cpu / 1e4 / s : 0.0, draws ? "" : ", not shown now");
    if (t[0]) PB.say(t);
    *w = (pb_work_t){ .since = now };
}

static void *pb_thread(void *arg) {
    (void)arg;
    pthread_setname_np(
#if !defined(__APPLE__)
        pthread_self(),
#endif
        "panel_blur");
    const struct sched_param usual = { .sched_priority = 0 };
    pthread_setschedparam(pthread_self(), SCHED_OTHER, &usual);     /* whoever started us may be ahead of the others */
#if defined(__linux__)
    setpriority(PRIO_PROCESS, 0, PB_NICE);                          /* this thread only */
#endif
    pb_ask_t ask = { 0 };
    pb_work_t work = { .since = pb_us() };
    uint64_t looked = 0, faded = 0;             /* when the signal was last weak */
    uint64_t rest = PB_REST_US, until = 0;      /* plain until then, and for how long the next time */
    int live = 0, open = 0, plain = 0;          /* plain: this panel is, until another one is opened */
    uint32_t takes = 0;                         /* us that one takes */
    while (!__atomic_load_n(&PB.quit, __ATOMIC_RELAXED)) {
        pthread_mutex_lock(&PB.mu);
        if (!PB.posted) {
            struct timespec ts;
            clock_gettime(CLOCK_REALTIME, &ts);
            ts.tv_nsec += PB_POLL_US * 1000;
            if (ts.tv_nsec >= 1000000000) { ts.tv_sec++; ts.tv_nsec -= 1000000000; }
            pthread_cond_timedwait(&PB.cv, &PB.mu, &ts);
        }
        PB.posted = 0;
        pthread_mutex_unlock(&PB.mu);
        const uint64_t t = pb_us();
        __atomic_store_n(&PB.seen, t, __ATOMIC_RELAXED);
        if (t - looked >= PB_POLL_US) {
            looked = t;
            pb_ask_t fresh = ask;
            const int is = pb_ask_file(PB.file, &fresh);
            if (PB.weak && PB.weak()) faded = t;
            const int other = is && (fresh.level != ask.level || fresh.px != ask.px || fresh.x != ask.x || fresh.y != ask.y || fresh.w != ask.w || fresh.h != ask.h || fresh.r != ask.r);
            const int opened = is && (!open || other);
            if (opened) plain = 0;
            if (opened && PB.off && t >= until) {
                PB.off = 0;
                PB.say("panel blur: tried again");
            }
            if (__atomic_load_n(&PB.tired, __ATOMIC_RELAXED) && !PB.off) {
                PB.off = __atomic_exchange_n(&PB.eco, 1, __ATOMIC_RELAXED);
                if (PB.off) {
                    if (until && t - until > PB_REST_MOST) rest = PB_REST_US;
                    char line[120];
                    snprintf(line, sizeof line, "panel blur: it made pictures late again, plain for %.1f s", (double)rest / 1e6);
                    PB.say(line);
                    until = t + rest;
                    rest = 2 * rest < PB_REST_MOST ? 2 * rest : PB_REST_MOST;
                } else PB.say("panel blur: it made pictures late, cheaper from now on");
                __atomic_store_n(&PB.recent, 0u, __ATOMIC_RELAXED);
                __atomic_store_n(&PB.tired, 0, __ATOMIC_RELAXED);
            }
            plain |= PB.off || (faded && t - faded <= PB_CALM_US);
            const int draws = is && fresh.level > 0 && !plain;
            const int on = draws || (is && !fresh.level);               /* else the picture's thread copies nothing either */
            if (live && (!on || t - work.since > PB_LOG_US)) pb_report(&work, &ask, draws);
            if (on && !live) work.since = t;
            if (opened && !on) {        /* a panel is opened: why it is not soft. If it is, pb_report says how it was */
                char line[160];
                snprintf(line, sizeof line, "panel blur: %d px, %dx%d, not drawn: %s", pb_far(&fresh), fresh.w, fresh.h, PB.off ? "it made pictures late" : "weak signal");
                PB.say(line);
            }
            open = is;
            if (other || (on && !live)) __atomic_add_fetch(&PB.asked, 1, __ATOMIC_RELAXED);      /* what was made before is of no use */
            if (is) ask = fresh;
            __atomic_store_n(&PB.far, pb_far(&ask), __ATOMIC_RELAXED);
            __atomic_store_n(&PB.draws, draws, __ATOMIC_RELAXED);
            __atomic_store_n(&PB.live, on, __ATOMIC_RELEASE);
            live = on;
        }
        if (!pb_take(&PB.in) || !live || !__atomic_load_n(&PB.draws, __ATOMIC_RELAXED)) continue;
        struct timespec c0, c1;
        clock_gettime(CLOCK_THREAD_CPUTIME_ID, &c0);
        const int made = pb_make(&PB.small[PB.in.front], &ask, &PB.soft[PB.out.back]);
        clock_gettime(CLOCK_THREAD_CPUTIME_ID, &c1);
        const uint64_t cpu = (uint64_t)((c1.tv_sec - c0.tv_sec) * 1000000 + (c1.tv_nsec - c0.tv_nsec) / 1000);
        if (!made) continue;
        PB.soft[PB.out.back].ask = __atomic_load_n(&PB.asked, __ATOMIC_RELAXED);        /* (only we change it) */
        work.n++; work.cpu += cpu;
        if (cpu > work.most) work.most = cpu;
        takes = takes ? (takes * 7u + (uint32_t)cpu) / 8u : (uint32_t)cpu;
        const uint32_t gap = __atomic_load_n(&PB.gap, __ATOMIC_RELAXED), n = gap ? (takes * PB_SHARE + gap - 1) / gap : 2;
        const int often = (int)n < PB.least ? PB.least : n > PB_SELDOM ? PB_SELDOM : (int)n;
        __atomic_store_n(&PB.every, __atomic_load_n(&PB.eco, __ATOMIC_RELAXED) && often < PB_CHEAP ? PB_CHEAP : often, __ATOMIC_RELAXED);
        pb_give(&PB.out);
    }
    if (live) pb_report(&work, &ask, 0);
    return NULL;
}

/* Now and then, from a thread that has time: the home screen asks for the first time? */
static inline void pb_look(void) {
    if (PB.runs || !PB.file[0] || access(PB.file, F_OK) != 0) return;
    if (!PB.small) PB.small = (pb_small_t *)calloc(3, sizeof *PB.small);
    if (!PB.soft) PB.soft = (pb_soft_t *)calloc(3, sizeof *PB.soft);
    const int room = PB.small && PB.soft;
    if (room) PB.runs = pthread_create(&PB.th, NULL, pb_thread, NULL) == 0;
    if (!PB.runs && !PB.told) PB.say(room ? "panel blur: not drawn: no thread" : "panel blur: not drawn: no memory");
    PB.told = !PB.runs;
}

static inline void pb_start(const char *file, int (*weak)(void), void (*say)(const char *)) {
    snprintf(PB.file, sizeof PB.file, "%s", file);
    PB.weak = weak;
    PB.say = say;
}

/* Once the picture's thread is gone, or draws no more */
static inline void pb_stop(void) {
    if (PB.runs) {
        __atomic_store_n(&PB.quit, 1, __ATOMIC_RELAXED);
        pthread_join(PB.th, NULL);
        __atomic_store_n(&PB.live, 0, __ATOMIC_RELEASE);        /* (it may just have set it) */
    }
    PB.file[0] = 0;                             /* not before: the thread reads it */
    PB.runs = PB.quit = PB.eco = PB.off = PB.tired = PB.told = PB.quiet = PB.slow = PB.full = 0;
    PB.recent = PB.recent_of = PB.alone = PB.alone_of = PB.usual = 0;
}
#endif
