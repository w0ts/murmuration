/*
 * canvas.h — a full-screen canvas in the goggles' video memory instead of the ordinary memory, of which there is little.
 *
 * Measured on the goggles, 2026-12-28: cached video memory is as fast as ordinary memory for clearing, copying and blending, and
 * can be given back while the program goes on. Only the processor uses a canvas, so nothing has to be synchronised for a frame.
 *
 * DJI's own programs and the receivers live from the same memory: it is taken only while UI_CANVAS_KEEP stays free. Refused, or
 * how much is free is not known: ordinary memory, as before.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef TG_UI_CANVAS_H
#define TG_UI_CANVAS_H

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define UI_CANVAS_HEAP "/sys/kernel/debug/ion/heaps/carveout_heap1"
#define UI_CANVAS_KEEP (64LL << 20)
#define UI_CANVAS_CACHED 0x10       /* the last value of duss_hal_mem_alloc */

typedef struct {
    int (*mem_alloc)(void *ion, void **mem, uint32_t size, uint32_t align, uint32_t a5, uint32_t flags);
    int (*mem_map)(void *mem, void **va);
    int (*mem_sync)(void *mem, uint32_t to_device);
    int (*mem_free)(void *mem);     /* unmaps too */
} ui_canvas_hal;

/* mem NULL: ordinary memory */
typedef struct { uint32_t *px; void *mem; } ui_canvas;

/* Bytes free in the video memory, -1: not known */
static inline long long ui_canvas_free_bytes(const char *heap) {
    char line[256];
    long long n = -1;
    FILE *f = fopen(heap, "re");
    if (!f) return -1;
    while (fgets(line, sizeof line, f)) if (sscanf(line, " free size: %lld", &n) == 1) break;
    fclose(f);
    return n;
}

/* Zeroed. hal NULL: ordinary memory. px NULL: there is none */
static inline ui_canvas ui_canvas_take(const ui_canvas_hal *hal, void *ion, const char *heap, size_t size) {
    ui_canvas c = { NULL, NULL };
    if (hal && ui_canvas_free_bytes(heap) >= UI_CANVAS_KEEP + (long long)size) {
        void *va = NULL;
        if (hal->mem_alloc(ion, &c.mem, (uint32_t)size, 0x80, 0, UI_CANVAS_CACHED) != 0) c.mem = NULL;
        else if (hal->mem_map(c.mem, &va) != 0 || !va) { (void)hal->mem_free(c.mem); c.mem = NULL; }
        else { c.px = memset(va, 0, size); return c; }
    }
    c.px = calloc(1, size);
    return c;
}

/* What the processor still holds of it goes out first: later it could land in the next owner's memory. Does that fail, the
 * memory stays ours until the program ends: -1 */
static inline int ui_canvas_give(const ui_canvas_hal *hal, ui_canvas *c) {
    int r = 0;
    if (!c->mem) free(c->px);
    else if (hal->mem_sync(c->mem, 1) != 0 || hal->mem_free(c->mem) != 0) r = -1;
    *c = (ui_canvas){ NULL, NULL };
    return r;
}

#endif
