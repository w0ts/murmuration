/*
 * tg_popup.h — the popup frame file shared by tg_ui (the app writes) and core.display (the UI
 * shows it): run/display/popup (normally a link to a file in RAM), a tg_popup_hdr and then w x h
 * premultiplied BGRA pixels. The
 * overlay card (run/display/overlay: always on, never takes a key) uses the same format.
 *
 * One writer, one reader, no lock between them: the sequence number is a seqlock. The writer
 * makes it odd while it changes pixels and even again when the frame is complete; a reader
 * copies only while it is even and checks it did not move meanwhile. Each frame also names the
 * part that changed since the previous frame (dirty), so a reader that has the previous frame
 * copies and redraws only that part; one that missed a frame copies everything.
 *
 * Behind the pixels lies the app's sign of life (tg_life.h). A file without it, an older app's, is
 * shown all the same.
 *
 * Header-only so a host test can drive both sides. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef TG_POPUP_H
#define TG_POPUP_H

#include <limits.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>
#ifdef __linux__
#include <linux/futex.h>
#include <sys/syscall.h>
#include <time.h>
#endif

#define TG_POPUP_MAGIC 0x32504754u   /* "TGP2" */
#define TG_POPUP_MAGIC_VIDEO 0x56504754u   /* "TGPV": the pixels, and a header with their numbers, lie elsewhere (tg_popvideo.h) */

typedef struct {
    uint32_t magic;
    uint32_t seq;                    /* 0: no frame yet; odd: being written; even: complete */
    int32_t x, y, w, h;              /* the card on the screen */
    int32_t dx0, dy0, dx1, dy1;      /* changed since the previous frame (card coordinates, x1/y1
                                        exclusive; empty when dx1 <= dx0) */
} tg_popup_hdr;

typedef struct { int x0, y0, x1, y1; } tg_popup_rect;

static inline uint32_t *tg_popup_pixels(tg_popup_hdr *h) { return (uint32_t *)(h + 1); }

static inline int tg_popup_is(uint32_t magic) { return magic == TG_POPUP_MAGIC || magic == TG_POPUP_MAGIC_VIDEO; }

/* Where the sign of life lies in the file */
static inline size_t tg_popup_life_at(int w, int h) { return (sizeof(tg_popup_hdr) + (size_t)w * (size_t)h * 4 + 7) & ~(size_t)7; }

/* Writer: publish the card from `card`, its first pixel, `stride` pixels per line; straight alpha
 * is premultiplied here, `premultiplied` pixels are taken as they are. Only pixels that differ
 * from the previous frame are written; a frame without changes is not published. `areas` (card
 * coordinates) name every place that can differ: the rest is not even read, which on the goggles
 * costs more than the drawing. The first frame is the whole card whatever they say. Returns 1
 * published, 0 nothing changed. `lines`, for a card of whole multiples of 16 pixels and areas that begin at one: a bit for each
 * 16 pixels, from the top left on. What has none is not read either, and what has one is not compared first. NULL: all of the areas. */
static inline int tg_popup_write_lines(tg_popup_hdr *h, const uint32_t *card, int stride, int premultiplied,
                                       const tg_popup_rect *areas, int nareas, const uint64_t *lines) {
    uint32_t seq = __atomic_load_n(&h->seq, __ATOMIC_RELAXED);
    int first = seq == 0;
    const tg_popup_rect whole = { 0, 0, h->w, h->h };
    if (first) { areas = &whole; nareas = 1; lines = NULL; }
    __atomic_store_n(&h->seq, seq + 1, __ATOMIC_RELAXED);
    __atomic_thread_fence(__ATOMIC_RELEASE);
    int x0 = h->w, y0 = h->h, x1 = 0, y1 = 0;
    uint32_t *o = tg_popup_pixels(h);
    for (int k = 0; k < nareas; k++) {
        int ax0 = areas[k].x0 < 0 ? 0 : areas[k].x0, ax1 = areas[k].x1 > h->w ? h->w : areas[k].x1;
        int ay0 = areas[k].y0 < 0 ? 0 : areas[k].y0, ay1 = areas[k].y1 > h->h ? h->h : areas[k].y1;
        for (int y = ay0; y < ay1; y++) {
            const uint32_t *s = card + (size_t)y * stride;
            uint32_t *d = o + (size_t)y * h->w;
            int lo = -1, hi = -1;
            for (int b = ax0; b < ax1; b += 16) {
                int e = b + 16 < ax1 ? b + 16 : ax1;
                const size_t line = ((size_t)y * h->w + b) / 16;
                if (lines && !(lines[line / 64] >> (line % 64) & 1)) continue;
                if (lines && e - b == 16) {
                    uint32_t all = 0xffffffffu;
                    for (int i = 0; i < 16; i++) all &= s[b + i];
                    if (premultiplied || all >> 24 == 255) {
                        memcpy(d + b, s + b, 64);
                        if (lo < 0) lo = b;
                        hi = e - 1;
                        continue;
                    }
                }
                /* skip equal pixels 16 at a time. Opaque ones only, unless premultiplied: the
                 * others are not in the file as they are on the canvas. */
                if (!first && e - b == 16) {
                    uint32_t diff = 0, all = 0xffffffffu;
                    for (int i = 0; i < 16; i++) { diff |= s[b + i] ^ d[b + i]; all &= s[b + i]; }
                    if (!diff && (premultiplied || all >> 24 == 255)) continue;
                }
                for (int x = b; x < e; x++) {
                    uint32_t p = s[x], a = p >> 24;
                    if (a != 255 && !premultiplied) {
                        uint32_t r = (((p >> 16) & 255) * a + 127) / 255, g = (((p >> 8) & 255) * a + 127) / 255,
                                 bl = ((p & 255) * a + 127) / 255;
                        p = a << 24 | r << 16 | g << 8 | bl;
                    }
                    if (!first && d[x] == p) continue;
                    d[x] = p;
                    if (lo < 0) lo = x;
                    hi = x;
                }
            }
            if (lo < 0) continue;
            if (lo < x0) x0 = lo;
            if (hi + 1 > x1) x1 = hi + 1;
            if (y < y0) y0 = y;
            if (y + 1 > y1) y1 = y + 1;
        }
    }
    if (x1 <= x0) {                  /* nothing changed: the previous frame stands */
        __atomic_store_n(&h->seq, seq, __ATOMIC_RELEASE);
        return 0;
    }
    h->dx0 = x0; h->dy0 = y0; h->dx1 = x1; h->dy1 = y1;
    uint32_t next = seq + 2;
    if (next == 0) next = 2;         /* 0 means "no frame" */
    __atomic_store_n(&h->seq, next, __ATOMIC_RELEASE);
    return 1;
}

static inline int tg_popup_write_areas(tg_popup_hdr *h, const uint32_t *card, int stride, int premultiplied,
                                       const tg_popup_rect *areas, int nareas) {
    return tg_popup_write_lines(h, card, stride, premultiplied, areas, nareas, NULL);
}

/* Writer: as above, for a writer that does not know what changed */
static inline int tg_popup_write_card(tg_popup_hdr *h, const uint32_t *card, int stride, int premultiplied) {
    const tg_popup_rect whole = { 0, 0, h->w, h->h };
    return tg_popup_write_areas(h, card, stride, premultiplied, &whole, 1);
}

/* Writer: the card (w x h at the header's place) out of a canvas of the screen, straight alpha */
static inline int tg_popup_write(tg_popup_hdr *h, const uint32_t *canvas, int stride) {
    return tg_popup_write_card(h, canvas + (size_t)h->y * stride + h->x, stride, 0);
}

/* Reader, before copying: the frame's sequence number if a complete one is there (0 if not). */
static inline uint32_t tg_popup_begin(const tg_popup_hdr *h) {
    uint32_t s = __atomic_load_n(&h->seq, __ATOMIC_ACQUIRE);
    return (s & 1) ? 0 : s;
}

/* Both on the number in the file itself, also when the pixels lie elsewhere: the kernel does not wake up anybody through video memory. */

/* Writer, after a frame: whoever waits for it goes on at once */
static inline void tg_popup_wake(const tg_popup_hdr *file) {
#ifdef __linux__
    (void)syscall(SYS_futex, &file->seq, FUTEX_WAKE, INT_MAX, NULL, NULL, 0);
#else
    (void)file;
#endif
}

/* Reader: until that number is no longer `seen`, `ms` at most. With a writer that wakes nobody, an older one, that long */
static inline void tg_popup_wait(const tg_popup_hdr *file, uint32_t seen, int ms) {
#ifdef __linux__
    const struct timespec most = { ms / 1000, ms % 1000 * 1000000L };
    (void)syscall(SYS_futex, &file->seq, FUTEX_WAIT, seen, &most, NULL, 0);
#else
    (void)file; (void)seen;
    usleep((useconds_t)ms * 1000);
#endif
}

/* Reader: what to copy for frame `seq` when the reader has frame `have` (0: nothing usable).
 * Only the dirty part when `seq` is the very next frame, else the whole card. */
static inline tg_popup_rect tg_popup_area(const tg_popup_hdr *h, uint32_t seq, uint32_t have) {
    uint32_t next = have + 2 ? have + 2 : 2;
    if (have && seq == next && h->dx1 > h->dx0 && h->dy1 > h->dy0 && h->dx0 >= 0 && h->dy0 >= 0 &&
        h->dx1 <= h->w && h->dy1 <= h->h)
        return (tg_popup_rect){ h->dx0, h->dy0, h->dx1, h->dy1 };
    return (tg_popup_rect){ 0, 0, h->w, h->h };
}

/* Reader, after copying: 1 if the frame did not change meanwhile (the copy is good). */
static inline int tg_popup_end(const tg_popup_hdr *h, uint32_t seq) {
    __atomic_thread_fence(__ATOMIC_ACQUIRE);
    return __atomic_load_n(&h->seq, __ATOMIC_RELAXED) == seq;
}

#endif /* TG_POPUP_H */
