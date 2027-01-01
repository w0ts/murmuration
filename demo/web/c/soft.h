/* soft.h: the blurred picture below Home's page, as home_over has it (mods/home/over/behind.h, bh_lay), for a browser, which needs it many
 * times a second: it does sixteen pixels in one go, and straight into the screen's picture.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef DEMO_SOFT_H
#define DEMO_SOFT_H

#include <stdint.h>
#include <wasm_simd128.h>

#include "behind.h"

enum { SOFT_CELLS = BH_SW + 24 };       /* four in one go: some beyond the last one are read */

/* The averages of two, rounded down and up */
static inline v128_t soft_lower(v128_t a, v128_t b) { return wasm_i8x16_sub(wasm_u8x16_avgr(a, b), wasm_v128_and(wasm_v128_xor(a, b), wasm_i8x16_splat(1))); }
static inline v128_t soft_upper(v128_t a, v128_t b) { return wasm_u8x16_avgr(a, b); }

/* As bh_across(): from cells to pixels, `count` cells from the first one on, rounded up to four */
static void soft_across(uint32_t *restrict to, const uint32_t *restrict cells, int step, int count) {
    for (int j = 0; j < count; j += 4) {
        const v128_t p = wasm_v128_load(cells + j), q = wasm_v128_load(cells + j - 1), n = wasm_v128_load(cells + j + 1);
        const v128_t a = soft_lower(q, p), b = soft_lower(p, n), l = soft_upper(p, a), r = soft_upper(p, b);
        if (step == 1) {
            wasm_v128_store(to, wasm_i32x4_shuffle(l, r, 0, 4, 1, 5));
            wasm_v128_store(to + 4, wasm_i32x4_shuffle(l, r, 2, 6, 3, 7));
            to += 8;
            continue;
        }
        const v128_t m = soft_lower(l, r), one = soft_upper(a, l), two = soft_upper(l, m), three = soft_upper(r, m), four = soft_upper(b, r);
        const v128_t s = wasm_i32x4_shuffle(one, two, 0, 4, 1, 5), t = wasm_i32x4_shuffle(one, two, 2, 6, 3, 7);
        const v128_t u = wasm_i32x4_shuffle(three, four, 0, 4, 1, 5), v = wasm_i32x4_shuffle(three, four, 2, 6, 3, 7);
        wasm_v128_store(to, wasm_i64x2_shuffle(s, u, 0, 2));
        wasm_v128_store(to + 4, wasm_i64x2_shuffle(s, u, 1, 3));
        wasm_v128_store(to + 8, wasm_i64x2_shuffle(t, v, 0, 2));
        wasm_v128_store(to + 12, wasm_i64x2_shuffle(t, v, 1, 3));
        to += 16;
    }
}

/* n pixels of a page, premultiplied, over opaque ones. It ends at white: a colour may be one more than its own share */
static void soft_over(uint32_t *to, const uint32_t *page, const uint32_t *below, int n) {
    const v128_t half = wasm_i16x8_splat(128);
    for (int i = 0; i < n; i += 4) {
        uint32_t last[3][4] = { { 0 } };
        const int whole = i + 4 <= n;
        if (!whole) for (int k = i; k < n; k++) { last[0][k - i] = page[k]; last[1][k - i] = below[k]; }
        const v128_t own = wasm_v128_load(whole ? page + i : last[0]), b = wasm_v128_load(whole ? below + i : last[1]);
        const v128_t left = wasm_v128_not(wasm_i8x16_shuffle(own, own, 3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15));
        v128_t lo = wasm_i16x8_add(wasm_u16x8_extmul_low_u8x16(b, left), half), hi = wasm_i16x8_add(wasm_u16x8_extmul_high_u8x16(b, left), half);
        lo = wasm_u16x8_shr(wasm_i16x8_add(lo, wasm_u16x8_shr(lo, 8)), 8);
        hi = wasm_u16x8_shr(wasm_i16x8_add(hi, wasm_u16x8_shr(hi, 8)), 8);
        wasm_v128_store(whole ? to + i : last[2], wasm_u8x16_add_sat(own, wasm_u8x16_narrow_i16x8(lo, hi)));
        if (!whole) for (int k = i; k < n; k++) to[k] = last[2][k - i];
    }
}

/* `much` of 256 of b, the rest of a */
static inline uint32_t soft_mix(uint32_t a, uint32_t b, uint32_t much) {
    const uint32_t rb = ((a & 0xff00ff) * (256 - much) + (b & 0xff00ff) * much) >> 8 & 0xff00ff;
    return rb | (((a >> 8 & 0xff) * (256 - much) + (b >> 8 & 0xff) * much) >> 8) << 8;
}

/* Row `line` of the screen's picture is soft where the buttons are. What lies over it, a strip and then Home's page, comes after that */
static void soft_row(const bh_t *b, uint32_t *to, int line) {
    static uint32_t wide[BH_W + 64];
    for (int i = 0; i < b->n; i++) {
        const bh_rect *k = &b->rect[i];
        const bh_part in = bh_seen(k);
        if (line < in.y0 || line >= in.y1) continue;
        uint32_t cells[SOFT_CELLS];
        const int step = b->step, rows = BH_H >> step, down = line - b->y, r = down >> step;
        const int j0 = ((in.x0 - b->left) >> step) - 1, j1 = ((in.x1 - 1 - b->left) >> step) + 1;
        bh_down(cells + j0, b->soft[bh_within(r - 1, rows)] + j0, b->soft[bh_within(r, rows)] + j0, b->soft[bh_within(r + 1, rows)] + j0, down & ((1 << step) - 1), step, j1 - j0 + 1);
        for (int j = 1; j <= 4; j++) cells[j1 + j] = cells[j1];
        soft_across(wide, cells + j0 + 1, step, j1 - j0 - 1);
        const uint32_t *soft = wide - b->left - (j0 + 1) * (1 << step);
        const int y = line - k->y, dy = y < k->r ? k->r - 1 - y : y >= k->h - k->r ? y - (k->h - k->r) : -1;
        int left = in.x0, right = in.x1;                            /* between its corners */
        if (dy >= 0) {
            left = bh_within(k->x + k->r, BH_W + 1) < in.x1 ? bh_within(k->x + k->r, BH_W + 1) : in.x1;
            right = k->x + k->w - k->r > in.x1 ? in.x1 : k->x + k->w - k->r < left ? left : k->x + k->w - k->r;
            for (int x = in.x0; x < left; x++) to[x] = soft_mix(to[x], soft[x], bh_inside(k->r, k->x + k->r - 1 - x, dy));
            for (int x = right; x < in.x1; x++) to[x] = soft_mix(to[x], soft[x], bh_inside(k->r, x - (k->x + k->w - k->r), dy));
        }
        memcpy(to + left, soft + left, (size_t)(right - left) * sizeof *to);
    }
}

#endif
