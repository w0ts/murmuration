/* SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "enlarge.h"

#include <dlfcn.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

enum { MAX_W = 1920, MAX_H = 1080, STEP = 16 /* open_ofdm: the engine's widths */, WORTH = 5 /* % */, TOO_LONG_S = 2 };

typedef struct { uint32_t x, y, w, h; } rect;
typedef struct { uint32_t cap; rect crop; uint32_t more[7]; void *frame; } plane;      /* cap 0: the whole picture */
typedef struct {
    uint32_t blending;              /* 0: one plane */
    uint8_t software, enable[2], pad;
    plane plane[2];
    uint32_t cap;
    rect window;
    uint32_t format, rotate, more[9], one, pad2;
    void *out;
    uint32_t result, pad3;
    uint64_t pad4;
} job;
enum { OUT_WINDOW = 2, NV12 = 2 };
_Static_assert(sizeof(void *) != 8 || (sizeof(job) == 0xd8 && offsetof(job, plane[0].frame) == 0x38 && offsetof(job, cap) == 0x78 && offsetof(job, window) == 0x7c &&
               offsetof(job, format) == 0x8c && offsetof(job, one) == 0xb8 && offsetof(job, out) == 0xc0 && offsetof(job, result) == 0xc8), "as duss_hal_2d_draw() reads it");

static struct { int (*draw)(void *, void *); void *inst; } e;

fit enlarge_fit(int w, int h, int wide, int high) {
    const fit as_it_is = { w, h };
    if (w <= 0 || h <= 0 || w > MAX_W || h > MAX_H || w % STEP || h % 2) return as_it_is;
    if (wide <= 0 || high <= 0 || wide > 3LL * high || high > 3LL * wide) wide = high = 1;      /* nonsense */
    const int64_t x = (int64_t)w * wide, y = (int64_t)h * high;
    const int flat = x * MAX_H >= y * MAX_W;                                /* its width is what fits */
    const fit f = { flat ? MAX_W : (int)((MAX_H * x / y + STEP / 2) / STEP * STEP), flat ? (int)((MAX_W * y / x + 1) / 2 * 2) : MAX_H };
    if (f.w < w || f.h < h || f.w > MAX_W) return as_it_is;                 /* it would have to become smaller */
    return f.w * 100 < w * (100 + WORTH) && f.h * 100 < h * (100 + WORTH) ? as_it_is : f;
}

int enlarge_open(void) {
    static uint64_t zero;
    static const uint8_t CONFIG[4] = { 0, 1, 1 };       /* the first: draw returns when it is done */
    int (*device_open)(void *, void **), (*create)(void *, const uint8_t *, void **);
    void *dev = NULL;
    *(void **)&e.draw = dlsym(RTLD_DEFAULT, "duss_hal_2d_draw");
    *(void **)&device_open = dlsym(RTLD_DEFAULT, "duss_hal_2d_device_open");
    *(void **)&create = dlsym(RTLD_DEFAULT, "duss_hal_2d_create_instance");
    const int good = e.draw && device_open && create && device_open(&zero, &dev) == 0 && create(dev, CONFIG, &e.inst) == 0;
    if (!good) fprintf(stderr, "player: no 2D engine: the picture stays small\n");
    return good;
}

int enlarge_picture(void *to, void *from, int w, int h) {
    job j = { .enable = { 1 }, .plane = { { .frame = from } }, .cap = OUT_WINDOW, .window = { 0, 0, (uint32_t)w, (uint32_t)h }, .format = NV12, .one = 1, .out = to };
    alarm(TOO_LONG_S);              /* it never came back: the player ends, and the screen is free */
    const int r = e.draw(e.inst, &j);
    alarm(0);
    if (r || j.result) fprintf(stderr, "player: the 2D engine fails (%d, %u): the picture stays small\n", r, j.result);
    return !r && !j.result;
}
