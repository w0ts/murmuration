/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * panel_blur.h: the picture, softened, where a panel of the home screen lies over it. The same file in Analog, HDZero and
 * fpvOS.
 *
 * The home screen says where its panel is (run/radio/behind) and says so again every half second. Without such a word, with an
 * old or a senseless one, there is no blur: a home screen that hangs or was killed takes nothing from the picture.
 *
 *   level=1..3  light, medium, strong; 0: only measured, nothing is softened (by hand, measure.sh; never from the home screen)
 *   px=<n>      how far exactly, in pixels of the screen (one standard deviation). Without it, or with a senseless one: as level says
 *   x= y= w= h= the panel, in pixels of the screen, and r= the radius of its corners
 *   at=<ms>     CLOCK_MONOTONIC when it was said. The last line: a file without it is not whole
 *
 * The picture's thread draws its rows as ever. While a panel is open it also keeps a small copy of every third picture (pb_row,
 * pb_field, pb_nv12) and lays the softened rows over its own (pb_rows), for which it mixes two rows that lie ready. The softening
 * itself is done by a thread of our own, behind all others. Armed or not, and the picture comes first:
 *   - it waits for nothing here. The last finished softened rows stay under the panel until the next ones are finished, however
 *     long that takes; half finished ones are never seen, and a picture has them in all of the panel or not at all;
 *   - a few pictures late that would have been in time without us, or on which we spent far too much: plain, until the panel is
 *     closed, and the log says so once. (Light, medium and strong cost the picture the same: a lower one would save nothing);
 *   - a weak signal, where that costs the receiver time: plain, until it has been better for a while.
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
#define PB_COLS      240            /* of the small copy: 1920 / 8 */
#define PB_ROWS      136
#define PB_W         1920
#define PB_H         1080
#define PB_OLD_MS    1500           /* the home screen's word */
#define PB_STALE_US  1000000        /* so old, something is wrong: plain */
#define PB_NTH       3              /* a small copy of every so many-th picture */
#ifndef PB_DRAW_US
#define PB_DRAW_US   4000           /* more of the picture's time is too much, be it in time or not */
#endif
#define PB_OVER_MAX  3              /* so often that ... */
#define PB_OVER_OF   300            /* ... in so many pictures: enough */
#define PB_CALM_US   2000000        /* the signal has to be good for so long */
#define PB_NICE      10             /* our thread */
#define PB_POLL_US   50000
#define PB_LOG_US    10000000
#define PB_CORNER    64
#define PB_LEAST     8              /* px: a cell of the small copy. Less is not to be had */
#define PB_FURTHEST  600
#define PB_REACH     16             /* the filter's, in cells */
#define PB_WIDE      5.5            /* a wider filter than that, in cells, works on a copy of half the size */

typedef struct { int level, x, y, w, h, r; int64_t at; int px; } pb_ask_t;       /* px 0: as level says */

typedef struct { int cols, rows, w, h; uint64_t born; uint8_t p[3][PB_ROWS][PB_COLS]; } pb_small_t;     /* Y, Cb, Cr */

typedef struct {
    int x, y, w, h, r, span, pic_h, level;      /* in the picture's own pixels, all even; span: its height in 1/256 of a row of cells */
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
    int tired;                                  /* atomic: it cost the picture too much */
    int asked;                                  /* atomic: another number for each other panel, place or level */
    pthread_mutex_t mu; pthread_cond_t cv; int posted;
    pb_small_t *small; pb_soft_t *soft;         /* three each */
    pb_three_t in, out;
    int draws;                                  /* atomic: softened rows may be laid over the picture */
    /* the picture's thread */
    const pb_soft_t *now;
    uint32_t cost;                              /* us, atomic: HDZero may draw with two threads */
    uint32_t recent, recent_of, nth;
    uint64_t age;                               /* of what lies over this picture */
    int copies;                                 /* a small copy of this picture is wanted */
    /* both: atomic counts, [0] measured only, [1] softened */
    pb_count_t count[2];
} PB = { .mu = PTHREAD_MUTEX_INITIALIZER, .cv = PTHREAD_COND_INITIALIZER, .in = PB_THREE, .out = PB_THREE };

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

/* Rows [r0, r1) of a plane, softened both ways into `to` */
static inline void pb_soften(uint8_t (*p)[PB_COLS], int cols, int rows, int r0, int r1, const uint16_t *kx, int nx, const uint16_t *ky, int ny,
                             uint8_t (*to)[PB_COLS]) {
    static uint8_t across[PB_ROWS][PB_COLS];
    static const uint8_t none[PB_COLS];
    const int a = r0 - ny < 0 ? 0 : r0 - ny, b = r1 + ny > rows ? rows : r1 + ny;
    uint16_t sum[PB_COLS];
    for (int r = a; r < b; r++) {
        uint8_t line[PB_COLS + 2 * PB_REACH];
        memcpy(line + PB_REACH, p[r], (size_t)cols);
        for (int i = 1; i <= nx; i++) { line[PB_REACH - i] = p[r][pb_mirror(-i, cols)]; line[PB_REACH + cols - 1 + i] = p[r][pb_mirror(cols - 1 + i, cols)]; }
        for (int i = 0; i < cols; i++) sum[i] = 128;
        pb_add(sum, line + PB_REACH, none, kx[0], cols);
        for (int i = 1; i <= nx; i++) pb_add(sum, line + PB_REACH - i, line + PB_REACH + i, kx[i], cols);
        pb_done(across[r], sum, cols);
    }
    for (int r = r0; r < r1; r++) {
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

static const int PB_SIGMA[4] = { 0, 180, 320, 600 };    /* pixels of the screen. Strong: only where it is lighter, and its colour */

static inline int pb_far(const pb_ask_t *a) { return a->px ? a->px : PB_SIGMA[a->level]; }

static inline int pb_make(const pb_small_t *in, const pb_ask_t *a, pb_soft_t *s) {
    static uint8_t soft[3][PB_ROWS][PB_COLS], half[2][3][PB_ROWS][PB_COLS];
    static uint16_t cell[2][PB_W], part[2][PB_W];
    if (in->cols < 2 || in->rows < 2 || in->cols > PB_COLS || in->rows > PB_ROWS || in->w > PB_W || in->h > PB_H) return 0;
    if (a->level < 1 || a->level > 3 || !pb_place(a, in->w, in->h, s)) return 0;
    uint8_t (*from)[PB_ROWS][PB_COLS] = (uint8_t (*)[PB_ROWS][PB_COLS])in->p;       /* only read */
    double sx = (double)pb_far(a) * in->cols / in->w, sy = (double)pb_far(a) * in->rows / in->h;
    int span_x = in->cols * 256, span_y = in->rows * 256;
    for (int n = 0; sx > PB_WIDE || sy > PB_WIDE; n ^= 1) {
        const int across = sx > PB_WIDE;
        for (int k = 0; k < 3; k++) pb_half(from[k], pb_cells(span_x), pb_cells(span_y), across, half[n][k]);
        if (across) { sx /= 2; span_x /= 2; } else { sy /= 2; span_y /= 2; }
        from = half[n];
    }
    const int cols = pb_cells(span_x), rows = pb_cells(span_y);
    if (cols < 2 || rows < 2) return 0;
    uint16_t kx[PB_REACH + 1], ky[PB_REACH + 1];
    const int nx = pb_bell(sx, kx), ny = pb_bell(sy, ky);
    const int r0 = pb_at(s->y, in->h, span_y) >> 8, last = (pb_at(s->y + s->h - 1, in->h, span_y) >> 8) + 2;
    const int r1 = last > rows ? rows : last;
    for (int k = 0; k < 3; k++) pb_soften(from[k], cols, rows, r0, r1, kx, nx, ky, ny, soft[k]);
    for (int k = 0; k < 2; k++) for (int i = 0; i < s->w >> k; i++) {      /* k: the colours are half as wide */
        const int t = pb_at((s->x >> k) + i, in->w >> k, span_x), at = t >> 8 > cols - 2 ? cols - 2 : t >> 8;
        cell[k][i] = (uint16_t)at;
        part[k][i] = (uint16_t)(t - at * 256);
    }
    for (int r = r0; r < r1; r++) {
        const uint8_t *y = soft[0][r], *u = soft[1][r], *v = soft[2][r];
        uint8_t *l = s->luma[r], *c = s->chroma[r];
        for (int i = 0; i < s->w; i++) {
            const unsigned at = cell[0][i], f = part[0][i];
            l[i] = (uint8_t)((y[at] * (256 - f) + y[at + 1] * f + 128) >> 8);
        }
        for (int i = 0; i < s->w / 2; i++) {
            const unsigned at = cell[1][i], f = part[1][i];
            c[2 * i] = (uint8_t)((u[at] * (256 - f) + u[at + 1] * f + 128) >> 8);
            c[2 * i + 1] = (uint8_t)((v[at] * (256 - f) + v[at + 1] * f + 128) >> 8);
        }
    }
    s->span = span_y;
    s->born = in->born;
    return 1;
}

/* ---- the picture's thread ---- */
static inline void pb_mix(uint8_t *restrict to, const uint8_t *restrict a, const uint8_t *restrict b, unsigned f, int n) {
    const uint16_t g = (uint16_t)(256 - f), h = (uint16_t)f;
    for (int i = 0; i < n; i++) to[i] = (uint8_t)((uint16_t)((uint16_t)(a[i] * g) + (uint16_t)(b[i] * h) + 128) >> 8);
}

static inline void pb_line(const pb_soft_t *s, uint8_t (*from)[PB_W], uint8_t *to, int t, int inset) {
    const int i = t >> 8, n = i + 1 < pb_cells(s->span) ? i + 1 : i;
    pb_mix(to + s->x + inset, from[i] + inset, from[n] + inset, (unsigned)(t & 255), s->w - 2 * inset);
}

static inline int pb_inset(const pb_soft_t *s, int from_top) {
    const int below = s->h - 1 - from_top, d = from_top < below ? from_top : below;
    return d < s->r ? s->inset[d] : 0;
}

/* The panel's part of the picture's rows [r0, r1), even numbers, on top of what was drawn there */
static inline void pb_lay(const pb_soft_t *s, uint8_t *y, uint8_t *uv, int stride, int r0, int r1) {
    const int a = r0 > s->y ? r0 : s->y, b = r1 < s->y + s->h ? r1 : s->y + s->h;
    pb_soft_t *const m = (pb_soft_t *)s;        /* only read; for the rows' type */
    for (int r = a; r < b; r++) pb_line(s, m->luma, y + (size_t)r * (size_t)stride, pb_at(r, s->pic_h, s->span), pb_inset(s, r - s->y));
    for (int r = a / 2; r < b / 2; r++) pb_line(s, m->chroma, uv + (size_t)r * (size_t)stride, pb_at(r, s->pic_h / 2, s->span), pb_inset(s, 2 * r - s->y));
}

/* A new picture of w x h. 0: no panel is open, and nothing else here is to be called for it */
static inline int pb_begin(int w, int h) {
    if (__builtin_expect(!__atomic_load_n(&PB.live, __ATOMIC_ACQUIRE), 1)) return 0;
    pb_take(&PB.out);
    const uint64_t t = pb_us();
    const pb_soft_t *s = &PB.soft[PB.out.front];
    const int good = __atomic_load_n(&PB.draws, __ATOMIC_RELAXED) && s->born && s->ask == __atomic_load_n(&PB.asked, __ATOMIC_RELAXED) &&
                     t - s->born < PB_STALE_US && s->pic_h == h && s->x + s->w <= w;
    PB.now = good ? s : NULL;
    PB.age = good ? t - s->born : 0u;
    PB.copies = PB.nth++ % PB_NTH == 0;
    __atomic_store_n(&PB.cost, 0u, __ATOMIC_RELAXED);
    return 1;
}

/* After rows [r0, r1) were drawn and before they are brought out of the cache */
static inline void pb_rows(uint8_t *y, uint8_t *uv, int stride, int r0, int r1) {
    const pb_soft_t *s = PB.now;
    if (!s || r1 <= s->y || r0 >= s->y + s->h) return;
    const uint64_t t = pb_us();
    pb_lay(s, y, uv, stride, r0, r1);
    __atomic_add_fetch(&PB.cost, (uint32_t)(pb_us() - t), __ATOMIC_RELAXED);      /* begun is finished: no half soft panel */
}

static inline void pb_size(int cols, int rows, int w, int h) {
    pb_small_t *s = &PB.small[PB.in.back];
    s->cols = cols; s->rows = rows; s->w = w; s->h = h;
}

/* HDZero: a row of 8 lines as decoded, `w` wide, into the row of cells `r` */
static inline void pb_row(int r, const uint8_t *y, const uint8_t *uv, int stride, int w) {
    if (!PB.copies || r >= PB_ROWS || w > PB_COLS * 8) return;
    pb_small_t *s = &PB.small[PB.in.back];
    const uint64_t t = pb_us();
    for (int i = 0; i < w / 8; i++) {
        unsigned l = 16, u = 8, v = 8;
        for (int k = 0; k < 4; k++) {           /* every second line: it is softened anyway */
            const uint8_t *a = y + (size_t)(2 * k) * (size_t)stride + 8 * i;
            for (int n = 0; n < 8; n++) l += a[n];
        }
        for (int k = 0; k < 4; k++) {
            const uint8_t *a = uv + (size_t)k * (size_t)stride + 8 * i;
            for (int n = 0; n < 4; n++) { u += a[2 * n]; v += a[2 * n + 1]; }
        }
        s->p[0][r][i] = (uint8_t)(l >> 5); s->p[1][r][i] = (uint8_t)(u >> 4); s->p[2][r][i] = (uint8_t)(v >> 4);
    }
    __atomic_add_fetch(&PB.cost, (uint32_t)(pb_us() - t), __ATOMIC_RELAXED);
}

/* Analog: a whole field, 640 wide, Y and both colours apart, once all of it is on the screen */
static inline void pb_field(const uint8_t *y, const uint8_t *cb, const uint8_t *cr, int lines, int w, int h) {
    if (!PB.copies) return;
    const uint64_t t = pb_us();
    pb_small_t *s = &PB.small[PB.in.back];
    pb_size(160, lines / 4, w, h);
    for (int r = 0; r < lines / 4; r++) {
        const uint8_t *a = y + 4 * r * 640, *b = a + 2 * 640, *u = cb + 4 * r * 320, *v = cr + 4 * r * 320;
        for (int i = 0; i < 160; i++) {
            s->p[0][r][i] = (uint8_t)((a[4 * i] + a[4 * i + 1] + a[4 * i + 2] + a[4 * i + 3] + b[4 * i] + b[4 * i + 1] + b[4 * i + 2] + b[4 * i + 3] + 4) >> 3);
            s->p[1][r][i] = (uint8_t)((u[2 * i] + u[2 * i + 1] + u[640 + 2 * i] + u[640 + 2 * i + 1] + 2) >> 2);
            s->p[2][r][i] = (uint8_t)((v[2 * i] + v[2 * i + 1] + v[640 + 2 * i] + v[640 + 2 * i + 1] + 2) >> 2);
        }
    }
    __atomic_add_fetch(&PB.cost, (uint32_t)(pb_us() - t), __ATOMIC_RELAXED);
}

/* fpvOS: the small copy as the 2D unit made it, NV12, at most PB_COLS x PB_ROWS, of a picture of w x h */
static inline void pb_nv12(const uint8_t *y, const uint8_t *uv, int stride, int cols, int rows, int w, int h) {
    if (!PB.copies) return;
    const uint64_t t = pb_us();
    pb_small_t *s = &PB.small[PB.in.back];
    pb_size(cols, rows, w, h);
    for (int r = 0; r < rows; r++) {
        uint8_t line[PB_COLS];
        memcpy(s->p[0][r], y + (size_t)r * (size_t)stride, (size_t)cols);
        memcpy(line, uv + (size_t)(r / 2) * (size_t)stride, (size_t)cols);     /* once: that memory may be slow to read */
        for (int i = 0; i < cols; i++) { s->p[1][r][i] = line[i & ~1]; s->p[2][r][i] = line[i | 1]; }
    }
    __atomic_add_fetch(&PB.cost, (uint32_t)(pb_us() - t), __ATOMIC_RELAXED);
}
/* What else the picture had to wait for because of us */
static inline void pb_cost(uint32_t us) { __atomic_add_fetch(&PB.cost, us, __ATOMIC_RELAXED); }

static inline void pb_most(uint64_t *to, uint64_t v) {
    if (v > __atomic_load_n(to, __ATOMIC_RELAXED)) __atomic_store_n(to, v, __ATOMIC_RELAXED);
}

/* It cost the picture too much once more. Now and then does not matter */
static inline void pb_slow(void) {
    if (__atomic_add_fetch(&PB.recent, 1u, __ATOMIC_RELAXED) >= PB_OVER_MAX) __atomic_store_n(&PB.tired, 1, __ATOMIC_RELAXED);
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
    if (over || (late && late <= cost)) pb_slow();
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
    static const char *const LEVEL[4] = { "measured only", "light", "medium", "strong" };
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
        at += (size_t)snprintf(t + at, sizeof t - at, "%spanel blur: %s, %d px, %dx%d, %.1f s: %u pictures %s, %.2f ms each (most %.2f), of that ours %.3f (most %.2f), %u late, %u over",
                 at ? "\n" : "", LEVEL[a->level], pb_far(a), a->w, a->h, s, n, i ? "softened" : "plain", sum / 1e3 / n, most / 1e3, draw / 1e3 / n, draw_most / 1e3, late, over);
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
    uint64_t looked = 0, faded = 0;             /* faded: when the signal was last weak */
    int live = 0, told = 0;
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
        if (t - looked >= PB_POLL_US) {
            looked = t;
            pb_ask_t fresh = ask;
            const int is = pb_ask_file(PB.file, &fresh);
            if (!is) {                                                  /* closed: the next panel tries again */
                __atomic_store_n(&PB.recent, 0u, __ATOMIC_RELAXED);
                __atomic_store_n(&PB.tired, 0, __ATOMIC_RELAXED);
                told = 0;
            }
            if (PB.weak && PB.weak()) faded = t;
            const int tired = __atomic_load_n(&PB.tired, __ATOMIC_RELAXED);
            const int draws = is && fresh.level > 0 && !tired && (!faded || t - faded > PB_CALM_US);
            const int on = draws || (is && !fresh.level);               /* else the picture's thread copies nothing either */
            if (live && (!on || t - work.since > PB_LOG_US)) pb_report(&work, &ask, draws);
            if (on && !live) work.since = t;
            const int other = is && (fresh.level != ask.level || fresh.px != ask.px || fresh.x != ask.x || fresh.y != ask.y || fresh.w != ask.w || fresh.h != ask.h || fresh.r != ask.r);
            if (other || (on && !live)) __atomic_add_fetch(&PB.asked, 1, __ATOMIC_RELAXED);      /* what was made before is of no use */
            if (is) ask = fresh;
            if (is && tired && !told) { told = 1; PB.say("panel blur: it made pictures late, plain until the panel is closed"); }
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
    if (!PB.small || !PB.soft) return;
    PB.runs = pthread_create(&PB.th, NULL, pb_thread, NULL) == 0;
}

static inline void pb_start(const char *file, int (*weak)(void), void (*say)(const char *)) {
    snprintf(PB.file, sizeof PB.file, "%s", file);
    PB.weak = weak;
    PB.say = say;
}

/* Once the picture's thread is gone, or draws no more */
static inline void pb_stop(void) {
    PB.file[0] = 0;
    if (!PB.runs) return;
    __atomic_store_n(&PB.live, 0, __ATOMIC_RELEASE);
    __atomic_store_n(&PB.quit, 1, __ATOMIC_RELAXED);
    pthread_join(PB.th, NULL);
    PB.runs = PB.quit = 0;
}
#endif
