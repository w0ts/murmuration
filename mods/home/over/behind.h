/* behind.h: the room behind Home's buttons is blurred (home_over).
 *
 * Home says where its buttons are and how large the radius is (rust/home/src/behind.rs), DJI's video service gives the room as a small
 * picture (mods/realview_wide, soft.c). That is blurred and enlarged here, and laid below the page's own pixels inside the buttons, all
 * of it: the room itself, sharp, is not seen through a button. The page's pixels, with their own transparency, lie on top and change
 * nothing about it. Elsewhere the page is as it was.
 *
 * The radius is one standard deviation, in pixels of the screen: the same as behind a receiver's panel (view/panel_blur.h) and over the
 * background (rust/flock/src/blur.rs). What the cells of the small picture and the way between them soften by themselves is taken off.
 * It ends at 15 px, and is made for few: the cells are blurred as they are, only those below the buttons, and become pixels where they are laid.
 *
 * While nothing moves behind the buttons, nothing is drawn: a new small picture is held against the one that was drawn last, in blocks. What
 * nearly all of them are off by is the camera's noise, much of it in the dark, and does not count. When it moves, DJI's video service is asked
 * for more of them.
 *
 * A picture that is laid here is a refresh or more older than the one around it. So the video service is asked to lay the ground into the
 * cameras' picture itself (realview_wide, soft.c: "in step"). As long as it says that it does, nothing is laid here, and the page is
 * see-through there as elsewhere.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef OVER_BEHIND_H
#define OVER_BEHIND_H

#include <fcntl.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>
/* BH_PLAIN: without them, for a test: the picture is the same to the bit */
#if defined(__aarch64__) && defined(__ARM_NEON) && !defined(BH_PLAIN)
#define BH_NEON
#include <arm_neon.h>
#endif

enum { BH_W = 1920, BH_H = 1080, BH_SW = 960, BH_SH = 540,          /* the most columns and rows of the small picture */
       BH_RECTS = 32, BH_WORD_MS = 1500, BH_PICTURE_MS = 1000, BH_AHEAD_MS = 100,
       BH_PAGE_MS = 100,                /* so long the places wait for the page that they were said for */
       BH_MOST = 15,                    /* px */
       BH_REACH = 11 };                 /* the filter's, in cells: 2.8 times BH_MOST on the coarse ones */
enum { BH_BLOCK = 16,                   /* px of the screen: the average of so much is held against that of before (the colours: twice as much) */
       BH_SMALL = 12,                   /* px: and with a larger radius of twice as much, less of the noise is left in it */
       BH_BW = BH_W / BH_BLOCK, BH_BH = (BH_H + BH_BLOCK - 1) / BH_BLOCK,
       BH_STILL = 4, BH_NOISY = 24,     /* of 255: so far off an average may be, and in much noise */
       BH_TIMES = 8,                    /* noise alone is not so many times as far off as half of the blocks are (5.4 times its deviation) */
       BH_FLOOR_MS = 2000,              /* the noise is the least of the last one or two of these: movement would add to it */
       BH_TIRED_MS = 10000,             /* so long without a rest, nothing that is far off, and cells that differ each for itself: that is noise all the same */
       BH_ALIKE = 4,                    /* noise is much less in a block than in a cell. More than a so-many-th of it left (squared): the cells go together */
       BH_EACH = 4,                     /* that is looked at in every so many-th row of cells */
       BH_REST_MS = 1000,               /* and so long: then it is drawn as it is */
       BH_WANTS_MS = 1000, BH_STEP_MS = 150,      /* so long we ask for that, and so long its word counts */
       BH_HURRY_MS = 400 };             /* so long after something moved many small pictures are wanted */
enum { BH_COARSE = 4 };                 /* px of the screen in a cell. In a finer picture, for a small radius, 2 (soft.c) */

/* run/display/room_small, as in soft.c. seq is odd while it is written. x, y: where its left upper corner is on the screen */
typedef struct {
    uint32_t magic, seq;
    int64_t at;
    int32_t x, y;
    int32_t cell, cols;                 /* a cell in pixels of the screen, and BH_W / cell: so much of each row is used */
    int64_t hurry;                      /* ours, the rest is the video service's: until then (ms) they are wanted as fast as they come */
    uint8_t luma[BH_SH][BH_SW], uv[BH_SH / 2][BH_SW];
    int64_t of;                         /* us, CLOCK_MONOTONIC: when DJI's picture came that it is made of */
    int64_t ours, ours_at, before;      /* ours, for the video service's log: bh_seen_at() */
    int64_t wants, step;                /* ms. Ours: until then we want the ground laid into the cameras' picture. The service's: when it did so last */
} bh_small;
#define BH_MAGIC 0x36534d52u

typedef struct { int x, y, w, h, r; } bh_rect;                 /* a part of it may be off the screen */
typedef struct {
    int n;
    int wanted;                         /* so many Home asks for, and why they stay sharp when n is 0 */
    const char *why;
    bh_rect rect[BH_RECTS];
    int px;                             /* the radius */
    int64_t ahead;                      /* since then the places are for a page that is not there yet. 0: they are not */
    int cell;                           /* of `cells`, in pixels of the screen */
    uint32_t seq;                       /* of the small picture that `cells` holds */
    int64_t of;                         /* and its `of` */
    int x, y;
    uint8_t cells[3][BH_SH][BH_SW];     /* Y, and both colours with half as many columns and rows */
    uint16_t drawn[3][BH_BH][BH_BW];    /* the blocks of the picture that is in `soft`, in 1/16. Since then: */
    uint8_t rows[3][BH_SH / BH_EACH][BH_SW];   /* of its cells, some rows */
    int64_t drawn_at, moved_at;         /* and when something moved last, so that more pictures are wanted. 0: nothing has */
    int64_t moving_since, clear_at;     /* without a rest since then, 0: it rests; and when it could not be noise */
    int64_t moves_at;                   /* moved last, noise or not */
    int64_t floor_at;
    int noise[2][3];                    /* the least that half of the blocks were off by, in the time before and in this one, in 1/16. -1: not known */
    int seen;                           /* cells in a row that the camera sees. Beyond them the last one goes on */
    bh_small *map;                      /* the file */
    int may_ask;                        /* `hurry` can be written */
    int beside;                         /* the ground is to be laid here, always */
    uint32_t ground;                    /* another number for each other `soft` */
    int step, left;                     /* a cell of `soft` is 1 << step pixels of the screen, and the first one in a row begins at this column */
    uint32_t soft[BH_SH][BH_SW + 16];   /* blurred, each cell 0x00RRGGBB. Only what lies below the buttons, and one more around it */
} bh_t;

/* "rect=x,y,w,h,r" for each, "px=" the radius, "page=" the number of the page from which on they lie there (tg_popup.h, seq), and
 * "at=<CLOCK_MONOTONIC ms>" last. How many are to be blurred now */
static inline int bh_parse(const char *text, int64_t now, bh_rect *out, int *px, uint32_t *page) {
    int n = 0;
    long long at = -1;
    *px = 0;
    *page = 0;
    for (const char *p = text; p && *p; p = strchr(p, '\n'), p = p ? p + 1 : NULL) {
        bh_rect b;
        if (n < BH_RECTS && sscanf(p, "rect=%d,%d,%d,%d,%d", &b.x, &b.y, &b.w, &b.h, &b.r) == 5) {
            if (b.w <= 0 || b.h <= 0 || b.w > 4 * BH_W || b.h > 4 * BH_H || b.r < 0 || b.x >= BH_W || b.y >= BH_H || b.x <= -b.w || b.y <= -b.h) continue;
            const int most = (b.w < b.h ? b.w : b.h) / 2;
            if (b.r > most) b.r = most;
            out[n++] = b;
        } else if (sscanf(p, "px=%d", px) != 1 && sscanf(p, "page=%u", page) != 1) sscanf(p, "at=%lld", &at);
    }
    if (*px <= 0 || at < 0 || at > now + BH_AHEAD_MS || now - at > BH_WORD_MS) return 0;
    if (*px > BH_MOST) *px = BH_MOST;
    return n;
}

static inline uint32_t bh_rgb(int y, int u, int v) {
    /* as the display shows a video: BT.709, 16 to 235 */
    const int c = 298 * (y - 16), d = u - 128, e = v - 128;
    int r = (c + 459 * e + 128) >> 8, g = (c - 55 * d - 136 * e + 128) >> 8, b = (c + 541 * d + 128) >> 8;
    r = r < 0 ? 0 : r > 255 ? 255 : r;
    g = g < 0 ? 0 : g > 255 ? 255 : g;
    b = b < 0 ? 0 : b > 255 ? 255 : b;
    return (uint32_t)r << 16 | (uint32_t)g << 8 | (uint32_t)b;
}

/* ---- the blur -------------------------------------------------------------------------------------------------------------------- */

/* Beyond an edge the picture is seen in a mirror */
static inline int bh_mirror(int i, int n) {
    i = i < 0 ? -1 - i : i >= n ? 2 * n - 1 - i : i;
    return i < 0 ? 0 : i >= n ? n - 1 : i;
}
static inline int bh_within(int i, int n) { return i < 0 ? 0 : i >= n ? n - 1 : i; }

/* Half of a bell for `px` with cells of `cell` px, `k[0]` its middle; all of it is 256. Its reach. The cells themselves (1/12 of a cell
 * squared) soften, too, and each doubling up to the screen's pixels (3/16 for the first, a quarter of that for the next): that much less is
 * left to do */
static inline int bh_bell(double px, double cell, int doubled, uint16_t k[BH_REACH + 1]) {
    double own = 1.0 / 12, part = 1;
    for (int i = 0; i < doubled; i++) { own += part * 3 / 16; part /= 4; }
    const double all2 = px * px / (cell * cell) - own, s = sqrt(all2 > 0.04 ? all2 : 0.04);
    int reach = (int)ceil(2.8 * s), given = 0;
    if (reach > BH_REACH) reach = BH_REACH;
    double v[BH_REACH + 1], all = 0, sum = 0;
    for (int i = 0; i <= reach; i++) { v[i] = exp(-0.5 * i * i / (s * s)); all += i ? 2 * v[i] : v[i]; }
    for (int i = reach; i > 0; i--) {
        sum += v[i] * 256 / all;
        k[i] = (uint16_t)((int)(sum + 0.5) - given);
        given += k[i];
    }
    k[0] = (uint16_t)(256 - 2 * given);
    return reach;
}

/* n cells: the middle one of `rows[reach]` by k[0], and those as far off on both sides by k[1], k[2]... */
static inline void bh_sum(uint8_t *restrict to, const uint8_t *const *rows, int reach, const uint16_t *k, int n) {
    int i = 0;
#ifdef BH_NEON
    for (; i + 16 <= n; i += 16) {
        const uint8x16_t m = vld1q_u8(rows[reach] + i);
        uint16x8_t lo = vmulq_n_u16(vmovl_u8(vget_low_u8(m)), k[0]), hi = vmulq_n_u16(vmovl_high_u8(m), k[0]);
        for (int r = 1; r <= reach; r++) {
            const uint8x16_t a = vld1q_u8(rows[reach - r] + i), b = vld1q_u8(rows[reach + r] + i);
            lo = vmlaq_n_u16(lo, vaddl_u8(vget_low_u8(a), vget_low_u8(b)), k[r]);
            hi = vmlaq_n_u16(hi, vaddl_high_u8(a, b), k[r]);
        }
        vst1q_u8(to + i, vrshrn_high_n_u16(vrshrn_n_u16(lo, 8), hi, 8));
    }
#endif
    for (; i < n; i++) {
        unsigned sum = 128 + rows[reach][i] * (unsigned)k[0];
        for (int r = 1; r <= reach; r++) sum += (unsigned)(rows[reach - r][i] + rows[reach + r][i]) * k[r];
        to[i] = (uint8_t)(sum >> 8);
    }
}

/* Cells [c0, c1] of rows [r0, r1] of a plane, both ways */
static inline void bh_soften(uint8_t (*restrict to)[BH_SW], const uint8_t (*restrict p)[BH_SW], int cols, int rows, int r0, int r1, int c0, int c1, const uint16_t *k, int reach) {
    static uint8_t across[BH_SH][BH_SW];
    const uint8_t *from[2 * BH_REACH + 1];
    const int a = bh_within(r0 - reach, rows), b = bh_within(r1 + reach, rows), n = c1 - c0 + 1;
    for (int r = a; r <= b; r++) {
        uint8_t line[BH_SW + 2 * BH_REACH];
        memcpy(line + BH_REACH, p[r], (size_t)cols);
        for (int i = 1; i <= reach; i++) { line[BH_REACH - i] = p[r][bh_mirror(-i, cols)]; line[BH_REACH + cols - 1 + i] = p[r][bh_mirror(cols - 1 + i, cols)]; }
        for (int i = -reach; i <= reach; i++) from[reach + i] = line + BH_REACH + c0 + i;
        bh_sum(across[r] + c0, from, reach, k, n);
    }
    for (int r = r0; r <= r1; r++) {
        for (int i = -reach; i <= reach; i++) from[reach + i] = across[bh_mirror(r + i, rows)] + c0;
        bh_sum(to[r] + c0, from, reach, k, n);
    }
}

/* Between two cells there are two new ones, a quarter of the way in from each: a smooth way, where a straight one has a bend at each cell */
static inline void bh_nearer(uint8_t *restrict to, const uint8_t *restrict a, const uint8_t *restrict b, int n) {
    for (int i = 0; i < n; i++) to[i] = (uint8_t)((3 * a[i] + b[i] + 2) >> 2);
}
/* Which row or column of the smaller plane is the other neighbour of the new one r */
static inline int bh_other(int r, int n) { return bh_mirror(r & 1 ? r / 2 + 1 : r / 2 - 1, n); }

static inline void bh_rgbs(uint32_t *restrict to, const uint8_t *restrict y, const uint8_t *restrict u, const uint8_t *restrict v, int n) {
    int i = 0;
#ifdef BH_NEON
    for (; i + 8 <= n; i += 8) {        /* to the bit what bh_rgb() makes of them */
        const int16x8_t c = vreinterpretq_s16_u16(vsubl_u8(vld1_u8(y + i), vdup_n_u8(16))), d = vreinterpretq_s16_u16(vsubl_u8(vld1_u8(u + i), vdup_n_u8(128))),
                        e = vreinterpretq_s16_u16(vsubl_u8(vld1_u8(v + i), vdup_n_u8(128)));
        const int32x4_t cl = vmull_n_s16(vget_low_s16(c), 298), ch = vmull_high_n_s16(c, 298);
        const int16x8_t r = vrshrn_high_n_s32(vrshrn_n_s32(vmlal_n_s16(cl, vget_low_s16(e), 459), 8), vmlal_high_n_s16(ch, e, 459), 8);
        const int16x8_t g = vrshrn_high_n_s32(vrshrn_n_s32(vmlal_n_s16(vmlal_n_s16(cl, vget_low_s16(d), -55), vget_low_s16(e), -136), 8), vmlal_high_n_s16(vmlal_high_n_s16(ch, d, -55), e, -136), 8);
        const int16x8_t b = vrshrn_high_n_s32(vrshrn_n_s32(vmlal_n_s16(cl, vget_low_s16(d), 541), 8), vmlal_high_n_s16(ch, d, 541), 8);
        vst4_u8((uint8_t *)(to + i), ((uint8x8x4_t){ { vqmovun_s16(b), vqmovun_s16(g), vqmovun_s16(r), vdup_n_u8(0) } }));
    }
#endif
    for (; i < n; i++) to[i] = bh_rgb(y[i], u[i], v[i]);
}

/* The part of a button that is on the screen: pixels [x0, x1) and rows [y0, y1) */
typedef struct { int x0, x1, y0, y1; } bh_part;
static inline bh_part bh_seen(const bh_rect *k) {
    return (bh_part){ k->x < 0 ? 0 : k->x, k->x + k->w > BH_W ? BH_W : k->x + k->w, k->y < 0 ? 0 : k->y, k->y + k->h > BH_H ? BH_H : k->y + k->h };
}

/* `soft` for the buttons that there are, from `cells`. Y has its own cells, the colours have half as many: like the picture itself */
static inline void bh_blur(bh_t *b) {
    static uint8_t p[3][BH_SH][BH_SW], need[BH_SH];
    const int cell = b->cell, step = cell == BH_COARSE ? 2 : 1, cols = BH_W / cell, rows = BH_H / cell, c_cols = cols / 2, c_rows = rows / 2;
    int x0 = BH_W, x1 = 0, r0 = rows, r1 = -1;
    memset(need, 0, sizeof need);
    for (int i = 0; i < b->n; i++) {
        const bh_part k = bh_seen(&b->rect[i]);
        if (k.x0 < x0) x0 = k.x0;
        if (k.x1 > x1) x1 = k.x1;
        const int from = bh_within(((k.y0 - b->y) >> step) - 1, rows), to = bh_within(((k.y1 - 1 - b->y) >> step) + 1, rows);
        memset(need + from, 1, (size_t)(to - from + 1));
        if (from < r0) r0 = from;
        if (to > r1) r1 = to;
    }
    if (r1 < 0) return;
    b->step = step;
    b->left = (b->x & (cell - 1)) - 2 * cell;
    const int off = (b->left - b->x) >> step;                       /* column j of `soft` is cell j + off */
    const int j0 = ((x0 - b->left) >> step) - 1, j1 = ((x1 - 1 - b->left) >> step) + 1, l0 = bh_within(j0 + off, cols), l1 = bh_within(j1 + off, cols);
    uint16_t k[BH_REACH + 1];
    int reach = bh_bell(b->px, cell, step, k);
    bh_soften(p[0], (const uint8_t (*)[BH_SW])b->cells[0], cols, rows, r0, r1, l0, l1, k, reach);
    reach = bh_bell(b->px, 2 * cell, step + 1, k);
    const int u0 = bh_within(l0 / 2 - 1, c_cols), u1 = bh_within(l1 / 2 + 1, c_cols);
    for (int c = 1; c < 3; c++) bh_soften(p[c], (const uint8_t (*)[BH_SW])b->cells[c], c_cols, c_rows, bh_within(r0 / 2 - 1, c_rows), bh_within(r1 / 2 + 1, c_rows), u0, u1, k, reach);
    for (int r = r0; r <= r1; r++) {
        if (!need[r]) continue;
        uint8_t uv[2][BH_SW + 2], new[BH_SW / 2 + 2];
        const int cr = bh_within(r / 2, c_rows), n = u1 - u0 + 1;
        for (int c = 0; c < 2; c++) {
            bh_nearer(new + 1, p[c + 1][cr] + u0, p[c + 1][bh_other(r, c_rows)] + u0, n);
            new[0] = new[1];
            new[n + 1] = new[n];
            uint8_t *restrict to = uv[c];
            for (int i = 0; i < n; i++) {
                to[2 * i] = (uint8_t)((3 * new[i + 1] + new[i] + 2) >> 2);
                to[2 * i + 1] = (uint8_t)((3 * new[i + 1] + new[i + 2] + 2) >> 2);
            }
        }
        uint32_t *line = b->soft[r];
        const int a = l0 - off, z = l1 - off;                       /* the columns that have a cell of their own */
        bh_rgbs(line + a, p[0][r] + l0, uv[0] + l0 - 2 * u0, uv[1] + l0 - 2 * u0, l1 - l0 + 1);
        for (int j = j0; j < a; j++) line[j] = line[a];
        for (int j = z + 1; j <= j1; j++) line[j] = line[z];
    }
}

/* The newest small picture into `cells`. 1: there is a fresh one */
static inline int bh_take(bh_t *b, const bh_small *from, int64_t now) {
    for (int n = 0; n < 3; n++) {
        static bh_small s;
        const uint32_t seq = __atomic_load_n(&from->seq, __ATOMIC_ACQUIRE);
        if (seq & 1) continue;
        if (seq == b->seq && from->magic == BH_MAGIC) return now - __atomic_load_n(&from->at, __ATOMIC_RELAXED) <= BH_PICTURE_MS;     /* we have it */
        memcpy(&s, from, offsetof(bh_small, luma));
        s.of = from->of;
        const int cols = s.cell == BH_COARSE || s.cell == BH_COARSE / 2 ? BH_W / s.cell : 0, rows = cols ? BH_H / s.cell : 0;
        for (int y = 0; y < rows; y++) memcpy(s.luma[y], from->luma[y], (size_t)cols);
        for (int y = 0; y < rows / 2; y++) memcpy(s.uv[y], from->uv[y], (size_t)cols);
        __atomic_thread_fence(__ATOMIC_ACQUIRE);
        if (__atomic_load_n(&from->seq, __ATOMIC_RELAXED) != seq) continue;
        /* (it may have been written since `now` was taken) */
        if (s.magic != BH_MAGIC || !seq || !cols || s.at > now + BH_AHEAD_MS || now - s.at > BH_PICTURE_MS) return 0;
        if (s.x <= -BH_W || s.x >= BH_W || s.y <= -BH_H || s.y >= BH_H) return 0;                    /* nothing of it is on the screen */
        b->seq = seq;
        b->of = s.of;
        b->x = s.x;
        b->y = s.y;
        b->cell = s.cell;
        for (int y = 0; y < rows; y++) memcpy(b->cells[0][y], s.luma[y], (size_t)cols);
        for (int y = 0; y < rows / 2; y++) for (int x = 0; x < cols / 2; x++) { b->cells[1][y][x] = s.uv[y][2 * x]; b->cells[2][y][x] = s.uv[y][2 * x + 1]; }
        return 1;
    }
    return b->seq != 0;                 /* written just now: the last one once more */
}

/* ---- below the page --------------------------------------------------------------------------------------------------------------- */

/* From the cells to pixels: twice between two there are two new ones, a quarter of the way in from each (once for the finer cells), with
 * averages of bytes alone: a cell p has four pixels between its neighbours q and n. Rounded down and up in turn, so nothing gets darker */
static inline uint32_t bh_lower(uint32_t a, uint32_t b) { return (a & b) + (((a ^ b) & 0xfefefefe) >> 1); }
static inline uint32_t bh_upper(uint32_t a, uint32_t b) { return (a | b) - (((a ^ b) & 0xfefefefe) >> 1); }
static inline uint32_t bh_way(uint32_t q, uint32_t p, uint32_t n, int at, int step) {
    if (at >= 1 << step >> 1) { const uint32_t t = q; q = n; n = t; at = (1 << step) - 1 - at; }
    const uint32_t a = bh_lower(q, p), l = bh_upper(p, a);
    return step == 1 ? l : at == 0 ? bh_upper(a, l) : bh_upper(l, bh_lower(l, bh_upper(p, bh_lower(p, n))));
}

/* n cells of the row that lies there on the way down */
static inline void bh_down(uint32_t *restrict to, const uint32_t *q, const uint32_t *p, const uint32_t *n, int at, int step, int count) {
    int i = 0;
#ifdef BH_NEON
    const int far = at >= 1 << step >> 1, near = far ? (1 << step) - 1 - at : at;
    const uint32_t *one = far ? n : q, *two = far ? q : n;
#define BH_ROW(of) vreinterpretq_u8_u32(vld1q_u32((of) + i))
    for (; i + 4 <= count; i += 4) {
        const uint8x16_t is = BH_ROW(p), a = vhaddq_u8(BH_ROW(one), is), l = vrhaddq_u8(is, a);
        const uint8x16_t out = step == 1 ? l : near == 0 ? vrhaddq_u8(a, l) : vrhaddq_u8(l, vhaddq_u8(l, vrhaddq_u8(is, vhaddq_u8(is, BH_ROW(two)))));
        vst1q_u32(to + i, vreinterpretq_u32_u8(out));
    }
#undef BH_ROW
#endif
    for (; i < count; i++) to[i] = bh_way(q[i], p[i], n[i], at, step);
}

/* Pixels [x0, x1) of the screen from a row of cells, cell 0 of which begins at `left` */
static inline void bh_across(uint32_t *restrict to, const uint32_t *restrict cells, int left, int step, int x0, int x1) {
    int x = x0;
#ifdef BH_NEON
    const int most = 4 << step;                 /* pixels in one go */
    for (x = left + ((x0 - left) >> step) * (1 << step); x < x1; x += most) {
        const uint32_t *at = cells + ((x - left) >> step);
        const uint8x16_t p = vreinterpretq_u8_u32(vld1q_u32(at)), q = vreinterpretq_u8_u32(vld1q_u32(at - 1)), n = vreinterpretq_u8_u32(vld1q_u32(at + 1));
        const uint8x16_t a = vhaddq_u8(q, p), b = vhaddq_u8(p, n), l = vrhaddq_u8(p, a), r = vrhaddq_u8(p, b);
        uint32_t some[16];
        const int whole = x >= x0 && x + most <= x1;
        uint32_t *out = whole ? to + x : some;
        if (step == 1) vst2q_u32(out, ((uint32x4x2_t){ { vreinterpretq_u32_u8(l), vreinterpretq_u32_u8(r) } }));
        else {
            const uint8x16_t m = vhaddq_u8(l, r);
            vst4q_u32(out, ((uint32x4x4_t){ { vreinterpretq_u32_u8(vrhaddq_u8(a, l)), vreinterpretq_u32_u8(vrhaddq_u8(l, m)), vreinterpretq_u32_u8(vrhaddq_u8(r, m)), vreinterpretq_u32_u8(vrhaddq_u8(b, r)) } }));
        }
        if (whole) continue;
        const int from = x < x0 ? x0 : x, end = x + most > x1 ? x1 : x + most;
        memcpy(to + from, some + (from - x), (size_t)(end - from) * 4);
    }
#else
    for (; x < x1; x++) {
        const uint32_t *at = cells + ((x - left) >> step);
        to[x] = bh_way(at[-1], at[0], at[1], (x - left) & ((1 << step) - 1), step);
    }
#endif
}

/* How much of the pixel this far from an edge's corner is inside, of 256 */
static inline uint32_t bh_inside(int r, int dx, int dy) {
    const float d = (float)r + 0.5f - __builtin_sqrtf((float)(dx * dx + dy * dy));
    return d <= 0 ? 0 : d >= 1 ? 256 : (uint32_t)(d * 256);
}

/* All that the page lets through, `much` of 256, is the blurred picture. No branch: most of a button is done in one go */
static inline uint32_t bh_under(uint32_t own, uint32_t soft, uint32_t inside) {
    const uint32_t left = 255 - (own >> 24), much = (left + (left >> 7)) * inside >> 8;
    const uint32_t rb = ((soft & 0xff00ff) * much + 0x800080) >> 8 & 0xff00ff, g = ((soft & 0xff00) * much + 0x8000) >> 8 & 0xff00;
    return own + (rb | g) + ((much * 255 >> 8) << 24);
}

enum { BH_FLAT = 16 };                  /* so many pixels of one colour, side by side, are done in one go */
/* So many pixels from here on are the page's one colour: most of a tile is */
static inline int bh_alike(const uint32_t *row, int n) {
    int i = 1;
#ifdef BH_NEON
    const uint32x4_t is = vdupq_n_u32(*row);
    for (i = 0; i + 8 <= n && vminvq_u32(vandq_u32(vceqq_u32(vld1q_u32(row + i), is), vceqq_u32(vld1q_u32(row + i + 4), is))); i += 8) {}
#endif
    while (i < n && row[i] == *row) i++;
    return i;
}
/* And so many before the next ones of one colour */
static inline int bh_mixed(const uint32_t *row, int n) {
    int i = 1, alike = 1;
    for (; i < n && alike < BH_FLAT; i++) alike = row[i] == row[i - 1] ? alike + 1 : 1;
    return alike < BH_FLAT ? n : i - alike;
}

/* The page's pixels from the one before up to `end`: of one colour, or not */
typedef struct { uint16_t end, flat; uint32_t own; } bh_run;
/* Those of pixels [x0, x1): BH_W / BH_FLAT * 2 + 1 at most. How many */
static inline int bh_runs(const uint32_t *page, int x0, int x1, bh_run *out) {
    int n = 0;
    for (int x = x0, len; x < x1; x += len, n++) {
        const int flat = (len = bh_alike(page + x, x1 - x)) >= BH_FLAT;
        if (!flat) len = bh_mixed(page + x, x1 - x);
        out[n] = (bh_run){ (uint16_t)(x + len), (uint16_t)flat, page[x] };
    }
    return n;
}
enum { BH_ROW_RUNS = 2 * BH_W / BH_FLAT + 1, BH_POOL = 40000 };
/* Remembered for each button and row, so a page is read once and not for each picture of the room */
typedef struct { int32_t at[BH_RECTS][BH_H]; uint16_t n[BH_RECTS][BH_H]; int used; bh_run pool[BH_POOL]; } bh_page;     /* at: 0 is unknown, else one more */
/* Rows [y0, y1) of the page are others now */
static inline void bh_forget(bh_page *g, int y0, int y1) {
    for (int i = 0; i < BH_RECTS && y1 > y0; i++) memset(g->at[i] + y0, 0, (size_t)(y1 - y0) * sizeof **g->at);
    if (y0 <= 0 && y1 >= BH_H) g->used = 0;
}

/* The page's one colour over n cells: how much it lets through is the same for all of them, so it is done before they are pixels */
static inline void bh_tint(uint32_t *restrict to, const uint32_t *restrict soft, uint32_t own, int n) {
    int i = 0;
#ifdef BH_NEON
    const uint32_t left = 255 - (own >> 24), much = left + (left >> 7);
    const uint32x4_t page = vdupq_n_u32(own + ((much * 255 >> 8) << 24));
    const uint8x8_t part = vdup_n_u8((uint8_t)much);
    for (; much < 256 && i + 4 <= n; i += 4) {
        const uint8x16_t p = vreinterpretq_u8_u32(vld1q_u32(soft + i));
        vst1q_u32(to + i, vaddq_u32(page, vreinterpretq_u32_u8(vrshrn_high_n_u16(vrshrn_n_u16(vmull_u8(vget_low_u8(p), part), 8), vmull_high_u8(p, vcombine_u8(part, part)), 8))));
    }
#endif
    for (; i < n; i++) to[i] = bh_under(own, soft[i], 256);
}

#ifdef BH_NEON
/* One channel of sixteen: soft * (left + (left >> 7)) / 256, rounded, and the page's own. half: where left is 128 and up, which counts one more */
static inline uint8x16_t bh_below(uint8x16_t own, uint8x16_t soft, uint8x16_t left, uint8x16_t half) {
    const uint8x16_t more = vandq_u8(soft, half);
    const uint16x8_t a = vaddw_u8(vmull_u8(vget_low_u8(soft), vget_low_u8(left)), vget_low_u8(more)), b = vaddw_high_u8(vmull_high_u8(soft, left), more);
    return vaddq_u8(own, vrshrn_high_n_u16(vrshrn_n_u16(a, 8), b, 8));
}
#endif
/* n pixels of the page, each with its own colour, and all of what lies below them: as bh_under, sixteen at a time. The page is premultiplied. `to` may be the page */
static inline void bh_mix(uint32_t *to, const uint32_t *page, const uint32_t *soft, int n) {
    int i = 0;
#ifdef BH_NEON
    for (; i + 16 <= n; i += 16) {
        uint8x16x4_t own = vld4q_u8((const uint8_t *)(page + i));
        const uint8x16x4_t s = vld4q_u8((const uint8_t *)(soft + i));
        const uint8x16_t left = vmvnq_u8(own.val[3]), half = vcgeq_u8(left, vdupq_n_u8(128));
        for (int c = 0; c < 3; c++) own.val[c] = bh_below(own.val[c], s.val[c], left, half);
        own.val[3] = vaddq_u8(own.val[3], vqsubq_u8(left, vbicq_u8(vdupq_n_u8(1), half)));
        vst4q_u8((uint8_t *)(to + i), own);
    }
#endif
    for (; i < n; i++) to[i] = bh_under(page[i], soft[i], 256);
}

/* Button i in row `line` of the screen: the page's pixels with what lies below them, all of it. They may be the same row. known: what is
 * remembered of the page, or NULL. The page is read only where it is not of one colour: it may lie in video memory, which is slow to read */
static inline void bh_button(const bh_t *b, int i, int line, const uint32_t *page, uint32_t *to, bh_page *known) {
    const bh_rect *k = &b->rect[i];
    const bh_part in = bh_seen(k);
    if (line < in.y0 || line >= in.y1) return;
    const int y = line - k->y, dy = y < k->r ? k->r - 1 - y : y >= k->h - k->r ? y - (k->h - k->r) : -1;
    int left = dy < 0 ? in.x0 : k->x + k->r, right = dy < 0 ? in.x1 : k->x + k->w - k->r;      /* between its corners */
    left = left < in.x0 ? in.x0 : left > in.x1 ? in.x1 : left;
    right = right < left ? left : right > in.x1 ? in.x1 : right;

    bh_run own[BH_ROW_RUNS];
    const bh_run *run = own;
    int runs;
    if (known && known->at[i][line]) {
        run = known->pool + known->at[i][line] - 1;
        runs = known->n[i][line];
    } else {
        runs = bh_runs(page, left, right, own);
        if (known) {
            if (known->used + runs > BH_POOL) bh_forget(known, 0, BH_H);
            memcpy(known->pool + known->used, own, (size_t)runs * sizeof *own);
            known->at[i][line] = known->used + 1;
            known->n[i][line] = (uint16_t)runs;
            known->used += runs;
        }
    }

    /* the row of cells here. Four in one go: up to three beyond the last one are read, and not used */
    uint32_t soft[BH_SW + 16], tinted[BH_SW + 16], wide[BH_W];
    const int step = b->step, rows = BH_H >> step, down = line - b->y, r = down >> step;
    const int j0 = ((in.x0 - b->left) >> step) - 1, j1 = ((in.x1 - 1 - b->left) >> step) + 1;
    bh_down(soft + j0, b->soft[bh_within(r - 1, rows)] + j0, b->soft[bh_within(r, rows)] + j0, b->soft[bh_within(r + 1, rows)] + j0, down & ((1 << step) - 1), step, j1 - j0 + 1);
    for (int j = 1; j <= 4; j++) soft[j1 + j] = soft[j1];

    if (left > in.x0) bh_across(wide, soft, b->left, step, in.x0, left);
    for (int x = in.x0; x < left; x++) to[x] = bh_under(page[x], wide[x], bh_inside(k->r, k->x + k->r - 1 - x, dy));
    for (int n = 0, x = left; n < runs; x = run[n++].end) {
        const int end = run[n].end;
        if (run[n].flat) {
            const int c0 = ((x - b->left) >> step) - 1, c1 = ((end - 1 - b->left) >> step) + 4;
            bh_tint(tinted + c0, soft + c0, run[n].own, (c1 > j1 + 4 ? j1 + 4 : c1) - c0 + 1);
            for (int j = j1 + 5; j <= c1 + 1; j++) tinted[j] = 0;
            bh_across(to, tinted, b->left, step, x, end);
        } else {
            bh_across(wide, soft, b->left, step, x, end);
            bh_mix(to + x, page + x, wide + x, end - x);
        }
    }
    if (right < in.x1) bh_across(wide, soft, b->left, step, right, in.x1);
    for (int x = right; x < in.x1; x++) to[x] = bh_under(page[x], wide[x], bh_inside(k->r, x - (k->x + k->w - k->r), dy));
}

/* Row y of the screen, for each button there: one may lie on another */
static inline void bh_lay(const bh_t *b, uint32_t *row, int line) {
    for (int i = 0; i < b->n; i++) bh_button(b, i, line, row, row, NULL);
}
static inline int bh_overlap(const bh_t *b) {
    for (int i = 0; i < b->n; i++) for (int k = 0; k < i; k++) {
        const bh_part p = bh_seen(&b->rect[i]), q = bh_seen(&b->rect[k]);
        if (p.x0 < q.x1 && q.x0 < p.x1 && p.y0 < q.y1 && q.y0 < p.y1) return 1;
    }
    return 0;
}

/* ---- does it move ---------------------------------------------------------------------------------------------------------------- */

/* n cells in pairs, added to what is there */
static inline void bh_pairs(uint16_t *restrict to, const uint8_t *restrict from, int n) {
    int i = 0;
#ifdef BH_NEON
    for (; i + 16 <= n; i += 16) vst1q_u16(to + i / 2, vpadalq_u8(vld1q_u16(to + i / 2), vld1q_u8(from + i)));
#endif
    for (; i < n; i++) to[i / 2] = (uint16_t)(to[i / 2] + from[i]);
}
/* The averages of a plane's blocks, in 1/16. each: columns and rows of a block, 4 to 16. Of the last ones there may be only a part */
static inline void bh_blocks(uint16_t (*to)[BH_BW], const uint8_t (*p)[BH_SW], int cols, int rows, int each) {
    for (int y = 0; y * each < rows; y++) {
        uint16_t pair[BH_SW / 2] = { 0 };
        const int most = (y + 1) * each < rows ? (y + 1) * each : rows, high = most - y * each;
        for (int r = y * each; r < most; r++) bh_pairs(pair, p[r], cols);
        for (int x = 0; x * each < cols; x++) {
            const int here = cols - x * each < each ? cols - x * each : each;
            unsigned sum = 0;
            for (int i = 0; 2 * i < here; i++) sum += pair[x * each / 2 + i];
            to[y][x] = (uint16_t)(sum * 16 / (unsigned)(here * high));
        }
    }
}
static inline int bh_block(const bh_t *b) { return b->px > BH_SMALL ? 2 * BH_BLOCK : BH_BLOCK; }
static inline void bh_all_blocks(const bh_t *b, uint16_t to[3][BH_BH][BH_BW]) {
    const int each = bh_block(b) / b->cell, rows = BH_H / b->cell;
    bh_blocks(to[0], b->cells[0], b->seen, rows, each);
    for (int c = 1; c < 3; c++) bh_blocks(to[c], b->cells[c], b->seen / 2, rows / 2, each);
}
/* How many cells of a row are the camera's: soft.c repeats the last one up to the edge. All of them when it is not to be told */
static inline int bh_seen_cells(const bh_t *b) {
    const int cols = BH_W / b->cell, rows = BH_H / b->cell;
    int seen = 0;
    for (int y = 0; y < rows; y++) for (int x = cols - 1; x > seen; x--) if (b->cells[0][y][x] != b->cells[0][y][x - 1]) { seen = x; break; }
    return seen + 1 < cols / 2 ? cols : (seen + 2) & ~1;
}
/* The one in the middle of n numbers. Those beyond -4096 and 4095 count as these */
static inline int bh_middle(const int16_t *of, int n) {
    static uint16_t count[8192];
    memset(count, 0, sizeof count);
    for (int i = 0; i < n; i++) count[of[i] < -4096 ? 0 : of[i] > 4095 ? 8191 : of[i] + 4096]++;
    int at = 0;
    for (int sum = count[0]; sum <= n / 2 && at < 8191; ) sum += count[++at];
    return at - 4096;
}
/* Whether what lies in plane c of the picture goes elsewhere, or each cell differs for itself, as in noise. Lighter or darker as a whole is
 * neither. The colours' noise is coarser: more has to be left of it in a block */
static inline int bh_goes(const bh_t *b, uint16_t now[3][BH_BH][BH_BW], int c) {
    const int half = c ? 2 : 1, rows = BH_H / b->cell / half, cols = b->seen / half, size = bh_block(b) * half, w = b->seen * b->cell / size, h = BH_H / size;
    int64_t sum = 0, all = 0, some = 0, squares = 0;
    for (int y = 0; y < rows; y += BH_EACH) {
        const uint8_t *restrict is = b->cells[c][y], *restrict was = b->rows[c][y / BH_EACH];
        int32_t of = 0, squared = 0;
        for (int x = 0; x < cols; x++) { const int d = is[x] - was[x]; of += d; squared += d * d; }
        sum += of;
        all += squared;
    }
    for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) { const int d = now[c][y][x] - b->drawn[c][y][x]; some += d; squares += d * d; }
    const double n = (double)cols * ((rows + BH_EACH - 1) / BH_EACH), m = (double)w * h;
    const double cell = (double)all / n - (double)sum / n * ((double)sum / n), block = ((double)squares / m - (double)some / m * ((double)some / m)) / 256;
    return block * (c ? BH_ALIKE / 2 : BH_ALIKE) > cell;
}
enum { BH_RESTS, BH_DOUBT, BH_MOVES, BH_FAR };      /* BH_DOUBT: it may be noise or not. It is drawn, and no more of them are wanted */
/* Whether the picture that `cells` holds is another one behind the buttons, and as far around them as the blur reaches */
static inline int bh_moves(bh_t *b, uint16_t now[3][BH_BH][BH_BW], int64_t t) {
    const int reach = 3 * b->px, seen = b->seen * b->cell, block = bh_block(b);
    int most[3], moves = 0, some = 0;
    if (!b->floor_at || t - b->floor_at >= BH_FLOOR_MS || t < b->floor_at) {
        for (int c = 0; c < 3; c++) { b->noise[0][c] = b->floor_at ? b->noise[1][c] : -1; b->noise[1][c] = -1; }
        b->floor_at = t;
    }
    for (int c = 0; c < 3; c++) {               /* all of the picture: lighter or darker as a whole, and what is left */
        static int16_t off[BH_BH * BH_BW];
        const int size = c ? 2 * block : block, w = seen / size, h = BH_H / size;
        int n = 0;
        for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) off[n++] = (int16_t)(now[c][y][x] - b->drawn[c][y][x]);
        const int all = bh_middle(off, n);
        if (all > BH_STILL * 16 || all < -BH_STILL * 16) moves = 1;
        for (int i = 0; i < n; i++) { const int d = off[i] < all ? all - off[i] : off[i] - all; off[i] = (int16_t)(d > 4095 ? 4095 : d); }
        const int half = bh_middle(off, n);
        int *least = &b->noise[1][c];
        if (*least < 0 || half < *least) *least = half;
        const int before = b->noise[0][c], noise = (before >= 0 && before < *least ? before : *least) * BH_TIMES;
        most[c] = noise < BH_STILL * 16 ? BH_STILL * 16 : noise > BH_NOISY * 16 ? BH_NOISY * 16 : noise;
    }
    for (int i = 0; i < b->n; i++) {
        const bh_part k = bh_seen(&b->rect[i]);
        for (int c = 0; c < 3; c++) {
            const int size = c ? 2 * block : block, w = (seen + size - 1) / size, h = (BH_H + size - 1) / size;
            const int x0 = (k.x0 - b->x - reach) / size, x1 = (k.x1 - 1 - b->x + reach) / size, y0 = (k.y0 - b->y - reach) / size, y1 = (k.y1 - 1 - b->y + reach) / size;
            for (int y = y0 < 0 ? 0 : y0; y <= y1 && y < h; y++)
                for (int x = x0 < 0 ? 0 : x0; x <= x1 && x < w; x++) {
                    const int off = now[c][y][x] < b->drawn[c][y][x] ? b->drawn[c][y][x] - now[c][y][x] : now[c][y][x] - b->drawn[c][y][x];
                    const int may = (x + 1) * size > seen ? 2 * most[c] : most[c];      /* fewer cells: more noise */
                    if (off > 2 * may) return BH_FAR;
                    moves |= off > may;
                    some |= off > BH_STILL * 16;
                }
        }
    }
    if (!some && !moves) return BH_RESTS;
    const int goes = bh_goes(b, now, 0);
    if (moves) return goes ? BH_FAR : BH_MOVES;
    return goes || bh_goes(b, now, 1) || bh_goes(b, now, 2) ? BH_DOUBT : BH_RESTS;
}

/* ---- the files ------------------------------------------------------------------------------------------------------------------- */

/* A small picture has come that was not looked at */
static inline int bh_newer(const bh_t *b) {
    if (!b->n || !b->map) return 0;
    const uint32_t seq = __atomic_load_n(&b->map->seq, __ATOMIC_ACQUIRE);
    return seq != b->seq && !(seq & 1);
}
static inline int bh_hurries(const bh_t *b, int64_t now) { return b->n && b->moved_at && now - b->moved_at < BH_HURRY_MS; }

/* Since `at` (us) a page is on the panel that lies on the picture `of` */
static inline void bh_seen_at(const bh_t *b, int64_t of, int64_t at) {
    if (!b->map || !b->may_ask || b->map->magic != BH_MAGIC || b->map->ours_at == at) return;
    b->map->before = b->map->ours;
    b->map->ours = of;
    __atomic_store_n(&b->map->ours_at, at, __ATOMIC_RELEASE);
}

/* A new look at both files. page: the number of the one that is there. 1: what is behind the buttons is not what was drawn last. Home says
 * the places before it shows the page: until that is there the ones of now stay. hurries: somebody waits for this page: it lies on the
 * picture that is here already, if there is one, and a newer one comes with the next look */
static inline int bh_look(bh_t *b, const char *buttons, const char *small, uint32_t page, int64_t now, int hurries) {
    static ino_t ino;
    char text[2048];
    bh_rect was[BH_RECTS];
    const int had = b->n, px = b->px, x = b->x, y = b->y, cell = b->cell;
    const uint32_t seq = b->seq;
    memcpy(was, b->rect, sizeof was);
    int fd = open(buttons, O_RDONLY | O_CLOEXEC);
    bh_rect said[BH_RECTS];
    int n = 0, far = 0;
    uint32_t from = 0;
    if (fd >= 0) {
        const ssize_t got = read(fd, text, sizeof text - 1);
        close(fd);
        text[got > 0 ? got : 0] = 0;
        n = bh_parse(text, now, said, &far, &from);
    }
    if (n && from && page && (int32_t)(from - page) > 0) {
        if (!b->ahead) b->ahead = now;
        if (now - b->ahead < BH_PAGE_MS) return 0;
    } else b->ahead = 0;
    b->n = n;
    b->px = far;
    memcpy(b->rect, said, (size_t)n * sizeof *said);
    b->wanted = b->n;
    if (b->n) {
        struct stat st;
        fd = open(small, O_RDWR | O_CLOEXEC);
        const int writes = fd >= 0;
        if (!writes) fd = open(small, O_RDONLY | O_CLOEXEC);
        if (fd >= 0 && fstat(fd, &st) == 0 && st.st_size >= (off_t)sizeof *b->map && (!b->map || st.st_ino != ino)) {
            void *m = mmap(NULL, sizeof *b->map, writes ? PROT_READ | PROT_WRITE : PROT_READ, MAP_SHARED, fd, 0);
            if (m != MAP_FAILED) {
                if (b->map) munmap(b->map, sizeof *b->map);
                b->map = m;
                b->may_ask = writes;
                ino = st.st_ino;
                b->seq = 0;
            }
        }
        if (fd >= 0 && b->map && b->map->magic == BH_MAGIC && b->may_ask) {
            __atomic_store_n(&b->map->wants, b->beside ? 0 : now + BH_WANTS_MS, __ATOMIC_RELAXED);
            const int64_t ago = now - __atomic_load_n(&b->map->step, __ATOMIC_ACQUIRE);
            if (!b->beside && ago >= -BH_AHEAD_MS && ago <= BH_STEP_MS) {
                close(fd);
                b->n = b->wanted = 0;
                b->why = NULL;
                return had != 0;
            }
        }
        const int keeps = hurries && had && b->seq && fd >= 0 && b->map;
        b->why = fd < 0 || !b->map ? "DJI's video service gives no soft picture" : !keeps && !bh_take(b, b->map, now) ? "the soft picture is an old one" : NULL;
        if (b->why) b->n = 0;
        if (fd >= 0) close(fd);
    }
    if (!b->n) return had != 0;
    const int same = b->n == had && b->px == px && b->x == x && b->y == y && b->cell == cell && !memcmp(was, b->rect, (size_t)b->n * sizeof *was);
    if (same && b->seq == seq) return 0;
    if (b->seq == seq && b->seen && b->px == px && b->cell == cell) {       /* other places on the same picture: nothing has moved */
        b->ground++;
        bh_blur(b);
        return 1;
    }
    static uint16_t blocks[3][BH_BH][BH_BW];
    const int seen = b->seen;
    b->seen = bh_seen_cells(b);
    bh_all_blocks(b, blocks);
    if (b->px != px || b->cell != cell) b->floor_at = 0;                           /* other blocks, another noise */
    if (now - b->drawn_at > 2 * BH_REST_MS) b->moving_since = 0;                   /* there were no buttons meanwhile */
    if (same) {
        const int moves = b->seen != seen ? BH_MOVES : bh_moves(b, blocks, now);
        if (!b->moving_since || moves == BH_FAR) b->clear_at = now;
        if (moves >= BH_MOVES) {
            b->moves_at = now;
            if (!b->moving_since) b->moving_since = now;
        } else if (now - b->moves_at >= BH_HURRY_MS) b->moving_since = 0;             /* one still picture in much noise is no rest */
        if (moves >= BH_MOVES && (now - b->moving_since < BH_TIRED_MS || now - b->clear_at < BH_HURRY_MS)) {
            b->moved_at = now;
            if (b->may_ask) __atomic_store_n(&b->map->hurry, now + BH_HURRY_MS, __ATOMIC_RELAXED);
        }
        if (moves == BH_RESTS && now - b->drawn_at < BH_REST_MS) return 0;
    }
    memcpy(b->drawn, blocks, sizeof blocks);
    for (int c = 0; c < 3; c++) {
        const int each = c ? 2 * b->cell : b->cell;
        for (int y = 0; y < BH_H / each; y += BH_EACH) memcpy(b->rows[c][y / BH_EACH], b->cells[c][y], (size_t)(BH_W / each));
    }
    b->drawn_at = now;
    b->ground++;                        /* only now: a picture of a room that rests leaves `soft` as it is */
    bh_blur(b);
    return 1;
}

#endif
