/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* ground.h: the blurred ground of Home's buttons, laid into the cameras' picture itself (soft.c). So it is the same picture as the sharp
 * one around it, always.
 *
 * Home says where its buttons are and how large the radius is (run/display/buttons, rust/home/src/behind.rs). The radius is one standard
 * deviation in pixels of the screen, as in mods/home/over/behind.h, which does the same beside the picture, one refresh or more later.
 * It is made from a small picture with cells of 4 px, whose own softness is taken off; 1 and 2 px are as soft as these cells are, 2.3 px.
 *
 * Only written to the large picture, never read: its memory is not cached. Corners are cut at whole pixels for that; Home's page has a
 * smooth edge of its own there. No libm: this lies in DJI's process. */
#ifndef RVW_GROUND_H
#define RVW_GROUND_H

#include <stdint.h>
#include <stdio.h>
#include <string.h>
/* G_PLAIN: without them, for a test: the same to the bit */
#if defined(__aarch64__) && defined(__ARM_NEON) && !defined(G_PLAIN)
#define G_NEON
#include <arm_neon.h>
#endif

enum { G_W = 1920, G_H = 1080, G_CELL = 4, G_COLS = G_W / G_CELL, G_ROWS = G_H / G_CELL, G_BUTTONS = 32, G_MOST = 15, G_REACH = 11, G_EDGE = 2 * G_REACH,
       G_WORD_MS = 1500, G_AHEAD_MS = 100 };
typedef struct { int x, y, w, h, r; } g_rect;
typedef struct { int n, px; g_rect rect[G_BUTTONS]; } g_places;

/* "rect=x,y,w,h,r" for each, "px=" the radius, "at=<CLOCK_MONOTONIC ms>" last. How many there are now */
static int g_parse(const char *text, int64_t now, g_places *out) {
    long long at = -1;
    out->n = out->px = 0;
    for (const char *p = text; p && *p; p = strchr(p, '\n'), p = p ? p + 1 : NULL) {
        g_rect b;
        if (out->n < G_BUTTONS && sscanf(p, "rect=%d,%d,%d,%d,%d", &b.x, &b.y, &b.w, &b.h, &b.r) == 5) {
            if (b.w <= 0 || b.h <= 0 || b.w > 4 * G_W || b.h > 4 * G_H || b.r < 0 || b.x >= G_W || b.y >= G_H || b.x <= -b.w || b.y <= -b.h) continue;
            const int most = (b.w < b.h ? b.w : b.h) / 2;
            if (b.r > most) b.r = most;
            out->rect[out->n++] = b;
        } else if (sscanf(p, "px=%d", &out->px) != 1) sscanf(p, "at=%lld", &at);
    }
    if (out->px <= 0 || at < 0 || at > now + G_AHEAD_MS || now - at > G_WORD_MS) out->n = 0;
    if (out->px > G_MOST) out->px = G_MOST;
    return out->n;
}

/* e to the power of -x, for x from 0 on */
static float g_fall(float x) {
    if (x > 40) return 0;
    if (x > 1) { const float half = g_fall(x / 2); return half * half; }
    float sum = 1, part = 1;
    for (int n = 1; n < 10; n++) sum += part *= -x / (float)n;
    return sum;
}

/* Half of a bell for `px`, k[0] its middle; all of it is 256. Its reach. cell: of the plane, in pixels of the screen. What the cells (1/12) and
 * the way between them (3/16 and a quarter of it) soften by themselves is less to do */
static int g_bell(int px, int cell, uint16_t k[G_REACH + 1]) {
    float own = 1.0f / 12 + 3.0f / 16 + 3.0f / 64, v[G_REACH + 1], all = 1, sum = 0;
    if (cell > G_CELL) own += 3.0f / 256;                       /* the colours' last way, from half of the pixels to all, is the display's */
    float s2 = (float)(px * px) / (float)(cell * cell) - own;
    if (s2 < 0.04f) s2 = 0.04f;
    int reach = 1, given = 0;
    while (reach < G_REACH && (float)(reach * reach) < 7.84f * s2) reach++;
    v[0] = 1;
    for (int i = 1; i <= reach; i++) all += 2 * (v[i] = g_fall((float)(i * i) / (2 * s2)));
    for (int i = reach; i > 0; i--) {
        sum += v[i] * 256 / all;
        k[i] = (uint16_t)((int)(sum + 0.5f) - given);
        given += k[i];
    }
    k[0] = (uint16_t)(256 - 2 * given);
    return reach;
}

static int g_within(int i, int n) { return i < 0 ? 0 : i >= n ? n - 1 : i; }
static int g_mirror(int i, int n) { return g_within(i < 0 ? -1 - i : i >= n ? 2 * n - 1 - i : i, n); }

/* Bytes [a, z) of `to`: those of rows[reach] by k[0], and those as far off on both sides by k[1], k[2]... */
static void g_sum(uint8_t *restrict to, const uint8_t *const *rows, int reach, const uint16_t *k, int a, int z) {
    int i = a;
#ifdef G_NEON
    for (; i + 16 <= z; i += 16) {
        const uint8x16_t m = vld1q_u8(rows[reach] + i);
        uint16x8_t lo = vmulq_n_u16(vmovl_u8(vget_low_u8(m)), k[0]), hi = vmulq_n_u16(vmovl_high_u8(m), k[0]);
        for (int r = 1; r <= reach; r++) {
            const uint8x16_t p = vld1q_u8(rows[reach - r] + i), q = vld1q_u8(rows[reach + r] + i);
            lo = vmlaq_n_u16(lo, vaddl_u8(vget_low_u8(p), vget_low_u8(q)), k[r]);
            hi = vmlaq_n_u16(hi, vaddl_high_u8(p, q), k[r]);
        }
        vst1q_u8(to + i, vrshrn_high_n_u16(vrshrn_n_u16(lo, 8), hi, 8));
    }
#endif
    for (; i < z; i++) {
        unsigned sum = 128 + rows[reach][i] * (unsigned)k[0];
        for (int r = 1; r <= reach; r++) sum += (unsigned)(rows[reach - r][i] + rows[reach + r][i]) * k[r];
        to[i] = (uint8_t)(sum >> 8);
    }
}

/* Cells [c0, c1] of rows [r0, r1] of a plane with `gap` bytes in a cell, both ways */
static void g_soften(uint8_t (*restrict to)[G_COLS], const uint8_t *from, int stride, int rows, int gap, int r0, int r1, int c0, int c1, const uint16_t *k, int reach) {
    static uint8_t across[G_ROWS][G_COLS];
    const uint8_t *row[2 * G_REACH + 1];
    const int cols = G_COLS / gap, a = c0 * gap, z = (c1 + 1) * gap;
    for (int r = g_within(r0 - reach, rows); r <= g_within(r1 + reach, rows); r++) {
        uint8_t line[G_COLS + 2 * G_EDGE];
        memcpy(line + G_EDGE, from + r * stride, G_COLS);
        for (int i = 1; i <= reach; i++) for (int g = 0; g < gap; g++) {
            line[G_EDGE - i * gap + g] = line[G_EDGE + g_mirror(-i, cols) * gap + g];
            line[G_EDGE + (cols - 1 + i) * gap + g] = line[G_EDGE + g_mirror(cols - 1 + i, cols) * gap + g];
        }
        for (int i = -reach; i <= reach; i++) row[reach + i] = line + G_EDGE + i * gap;
        g_sum(across[r], row, reach, k, a, z);
    }
    for (int r = r0; r <= r1; r++) {
        for (int i = -reach; i <= reach; i++) row[reach + i] = across[g_mirror(r + i, rows)];
        g_sum(to[r], row, reach, k, a, z);
    }
}

/* Between two cells there are four pixels: so much of the cell before, of this one and of the next, of 16 */
static const uint8_t G_WAY[4][3] = { { 6, 10, 0 }, { 3, 12, 1 }, { 1, 12, 3 }, { 0, 10, 6 } };
static void g_way(uint8_t *restrict to, const uint8_t *restrict q, const uint8_t *restrict p, const uint8_t *restrict n, const uint8_t *w, int count) {
    const uint8_t a = w[0], b = w[1], c = w[2];
    int i = 0;
#ifdef G_NEON
    const uint8x16_t va = vdupq_n_u8(a), vb = vdupq_n_u8(b), vc = vdupq_n_u8(c);
    for (; i + 16 <= count; i += 16) {
        const uint8x16_t x = vld1q_u8(q + i), y = vld1q_u8(p + i), u = vld1q_u8(n + i);
        const uint16x8_t lo = vmlal_u8(vmlal_u8(vmull_u8(vget_low_u8(x), vget_low_u8(va)), vget_low_u8(y), vget_low_u8(vb)), vget_low_u8(u), vget_low_u8(vc));
        const uint16x8_t hi = vmlal_high_u8(vmlal_high_u8(vmull_high_u8(x, va), y, vb), u, vc);
        vst1q_u8(to + i, vrshrn_high_n_u16(vrshrn_n_u16(lo, 4), hi, 4));
    }
#endif
    for (; i < count; i++) to[i] = (uint8_t)((q[i] * a + p[i] * b + n[i] * c + 8) >> 4);
}

/* Row `line` of the large plane, from the cells [c0, c1]: into out[4 * c0 * gap] and on */
static void g_line(uint8_t *restrict out, const uint8_t (*soft)[G_COLS], int rows, int gap, int line, int c0, int c1) {
    uint8_t mid[G_COLS + 4], part[4][G_COLS];
    const int r = line / G_CELL, n = (c1 - c0 + 1) * gap, a = c0 * gap;
    uint8_t *const in = mid + gap;
    g_way(in, soft[g_within(r - 1, rows)] + a, soft[g_within(r, rows)] + a, soft[g_within(r + 1, rows)] + a, G_WAY[line % G_CELL], n);
    memcpy(mid, in, (size_t)gap);                               /* beyond the last one it goes on as that one */
    memcpy(in + n, in + n - gap, (size_t)gap);
    for (int i = 0; i < 4; i++) g_way(part[i], in - gap, in, in + gap, G_WAY[i], n);
    out += 4 * a;
    int i = 0;
#ifdef G_NEON
    for (; i + 16 <= n; i += 16) {
        const uint8x16_t p = vld1q_u8(part[0] + i), q = vld1q_u8(part[1] + i), u = vld1q_u8(part[2] + i), v = vld1q_u8(part[3] + i);
        if (gap == 1) vst4q_u8(out + 4 * i, ((uint8x16x4_t){ { p, q, u, v } }));
        else {                                                  /* pairs of bytes: first of p and q, then of u and v, then of both */
            const uint16x8_t a16 = vreinterpretq_u16_u8(p), b16 = vreinterpretq_u16_u8(q), c16 = vreinterpretq_u16_u8(u), d16 = vreinterpretq_u16_u8(v);
            const uint32x4_t ab = vreinterpretq_u32_u16(vzip1q_u16(a16, b16)), ab2 = vreinterpretq_u32_u16(vzip2q_u16(a16, b16));
            const uint32x4_t cd = vreinterpretq_u32_u16(vzip1q_u16(c16, d16)), cd2 = vreinterpretq_u32_u16(vzip2q_u16(c16, d16));
            vst1q_u8(out + 4 * i, vreinterpretq_u8_u32(vzip1q_u32(ab, cd)));
            vst1q_u8(out + 4 * i + 16, vreinterpretq_u8_u32(vzip2q_u32(ab, cd)));
            vst1q_u8(out + 4 * i + 32, vreinterpretq_u8_u32(vzip1q_u32(ab2, cd2)));
            vst1q_u8(out + 4 * i + 48, vreinterpretq_u8_u32(vzip2q_u32(ab2, cd2)));
        }
    }
#endif
    for (; i < n; i += gap) for (int w = 0; w < 4; w++) for (int g = 0; g < gap; g++) out[4 * i + w * gap + g] = part[w][i + g];
}

/* Pixels [*x0, *x1) of this button in this row of the picture. 0: none */
static int g_span(const g_rect *k, int line, int *x0, int *x1) {
    const int y = line - k->y;
    if (y < 0 || y >= k->h) return 0;
    const int dy = y < k->r ? k->r - 1 - y : y >= k->h - k->r ? y - (k->h - k->r) : -1;
    int in = 0;                                                 /* so much the corner takes */
    if (dy >= 0) for (int dx = k->r - 1; dx >= 0 && dx * dx + dy * dy > k->r * k->r; dx--) in++;
    *x0 = k->x + in < 0 ? 0 : k->x + in;
    *x1 = k->x + k->w - in > G_W ? G_W : k->x + k->w - in;
    return *x0 < *x1;
}

/* The ground of `all` buttons (their places in the picture) into the large picture: `to`, and its colours `uv` with the same stride. small:
 * the same picture with G_COLS x G_ROWS cells, NV12, its colours after its rows. px: the radius */
static void g_lay(const g_rect *all, int n, int px, const uint8_t *small, int s_stride, uint8_t *to, uint8_t *uv, int stride) {
    static uint8_t soft[2][G_ROWS][G_COLS];
    uint8_t out[G_W], need[G_ROWS] = { 0 };
    uint16_t k[G_REACH + 1];
    int x0 = G_W, x1 = 0, y0 = G_H, y1 = 0;
    for (int i = 0; i < n; i++) {
        const g_rect *b = &all[i];
        if (b->x < x0) x0 = b->x;
        if (b->y < y0) y0 = b->y;
        if (b->x + b->w > x1) x1 = b->x + b->w;
        if (b->y + b->h > y1) y1 = b->y + b->h;
    }
    x0 = g_within(x0, G_W); x1 = g_within(x1 - 1, G_W); y0 = g_within(y0, G_H); y1 = g_within(y1 - 1, G_H);
    if (n <= 0 || x0 > x1 || y0 > y1) return;
    /* rows of cells that no button is near are left out */
    for (int i = 0; i < n; i++) for (int r = g_within(all[i].y / G_CELL - 4, G_ROWS); r <= g_within((all[i].y + all[i].h) / G_CELL + 4, G_ROWS); r++) need[r] = 1;
    for (int plane = 0; plane < 2; plane++) {
        const int gap = plane + 1, cell = G_CELL * gap, rows = G_ROWS / gap;
        const int c0 = g_within(x0 / cell - 1, G_COLS / gap), c1 = g_within(x1 / cell + 1, G_COLS / gap);
        const int reach = g_bell(px, cell, k);
        for (int a = g_within(y0 / cell - 1, rows), z, end = g_within(y1 / cell + 1, rows); a <= end; a = z) {
            while (a <= end && !need[g_within(a * gap, G_ROWS)]) a++;
            for (z = a; z <= end && need[g_within(z * gap, G_ROWS)]; ) z++;
            if (z > a) g_soften(soft[plane], small + plane * G_ROWS * s_stride, s_stride, rows, gap, a, z - 1, c0, c1, k, reach);
        }
        for (int line = y0 / gap; line <= y1 / gap; line++) {
            int from[G_BUTTONS * 2], end[G_BUTTONS * 2], many = 0, least = G_W, most = 0;
            for (int i = 0; i < n && many < G_BUTTONS * 2; i++) {
                if (!g_span(&all[i], line * gap, &from[many], &end[many])) continue;
                if (from[many] < least) least = from[many];
                if (end[many] > most) most = end[many];
                many++;
            }
            if (!many) continue;
            g_line(out, (const uint8_t (*)[G_COLS])soft[plane], rows, gap, line, g_within(least / cell - 1, G_COLS / gap), g_within((most - 1) / cell + 1, G_COLS / gap));
            for (int i = 0; i < many; i++) {
                const int a = plane ? (from[i] + 1) & ~1 : from[i], z = plane ? end[i] & ~1 : end[i];
                if (z > a) memcpy((plane ? uv : to) + (size_t)line * (size_t)stride + a, out + a, (size_t)(z - a));
            }
        }
    }
}

#endif
