/* behind.h: the room behind Home's buttons is soft (home_over).
 *
 * Home says where its buttons are (rust/home/src/behind.rs), DJI's video service gives the room as a tiny soft picture (mods/
 * realview_wide, soft.c). That is laid, enlarged, below the page's own pixels inside the buttons. Elsewhere the page is as it was, and
 * the cameras' own picture is seen through it.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef OVER_BEHIND_H
#define OVER_BEHIND_H

#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

enum { BH_W = 1920, BH_H = 1080, BH_CELL = 30, BH_SW = BH_W / BH_CELL, BH_SH = BH_H / BH_CELL, BH_RECTS = 32, BH_WORD_MS = 1500, BH_PICTURE_MS = 1000 };

/* run/display/room_small, as in soft.c. seq is odd while it is written. x, y: where its left upper corner is on the screen */
typedef struct {
    uint32_t magic, seq;
    int64_t at;
    int32_t x, y;
    uint8_t luma[BH_SH][BH_SW], uv[BH_SH / 2][BH_SW];
} bh_small;
#define BH_MAGIC 0x31534d52u

typedef struct { int x, y, w, h, r; } bh_rect;
typedef struct {
    int n;
    int wanted;                         /* so many Home asks for, and why they stay sharp when n is 0 */
    const char *why;
    bh_rect rect[BH_RECTS];
    uint32_t seq;                       /* of the tiny picture that `line` holds */
    int x, y;
    uint32_t much;                      /* of 256: so much of the soft picture; the rest is the room itself, sharp */
    uint32_t line[BH_SH][BH_W];         /* that picture as wide as the screen, each pixel 0x00RRGGBB */
} bh_t;

/* "rect=x,y,w,h,r" for each, "level=1..3", "at=<CLOCK_MONOTONIC ms>" last. How many are to be soft now */
static inline int bh_parse(const char *text, int64_t now, bh_rect *out) {
    int n = 0, level = 0;
    long long at = -1;
    for (const char *p = text; p && *p; p = strchr(p, '\n'), p = p ? p + 1 : NULL) {
        bh_rect b;
        if (n < BH_RECTS && sscanf(p, "rect=%d,%d,%d,%d,%d", &b.x, &b.y, &b.w, &b.h, &b.r) == 5) {
            if (b.x < 0 || b.y < 0 || b.w <= 0 || b.h <= 0 || b.w > BH_W - b.x || b.h > BH_H - b.y || b.r < 0) continue;
            const int most = (b.w < b.h ? b.w : b.h) / 2;
            if (b.r > most) b.r = most;
            out[n++] = b;
        } else if (sscanf(p, "level=%d", &level) != 1) sscanf(p, "at=%lld", &at);
    }
    return level > 0 && at >= 0 && at <= now && now - at <= BH_WORD_MS ? n : 0;
}

/* "mix=1..100": percent of the soft picture. Without it, or with a senseless one: all */
static inline uint32_t bh_share(const char *text) {
    const char *p = strstr(text, "\nmix=");
    int n = 100;
    if (p && (sscanf(p, "\nmix=%d", &n) != 1 || n < 1 || n > 100)) n = 100;
    return (uint32_t)n * 256 / 100;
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

/* Between two pixels, f of 256. The spare byte stays 0 */
static inline uint32_t bh_mix(uint32_t a, uint32_t b, uint32_t f) {
    const uint32_t rb = ((a & 0xff00ff) * (256 - f) + (b & 0xff00ff) * f) >> 8 & 0xff00ff, g = ((a & 0xff00) * (256 - f) + (b & 0xff00) * f) >> 8 & 0xff00;
    return rb | g;
}

/* The newest tiny picture into `line`. 1: there is a fresh one */
static inline int bh_take(bh_t *b, const bh_small *from, int64_t now) {
    for (int n = 0; n < 3; n++) {
        static bh_small s;
        const uint32_t seq = __atomic_load_n(&from->seq, __ATOMIC_ACQUIRE);
        if (seq & 1) continue;
        memcpy(&s, from, sizeof s);
        __atomic_thread_fence(__ATOMIC_ACQUIRE);
        if (__atomic_load_n(&from->seq, __ATOMIC_RELAXED) != seq) continue;
        if (s.magic != BH_MAGIC || !seq || s.at > now || now - s.at > BH_PICTURE_MS) return 0;
        if (seq == b->seq) return 1;
        b->seq = seq;
        b->x = s.x;
        b->y = s.y;
        for (int y = 0; y < BH_SH; y++) {
            uint32_t rgb[BH_SW];
            for (int x = 0; x < BH_SW; x++) rgb[x] = bh_rgb(s.luma[y][x], s.uv[y / 2][x & ~1], s.uv[y / 2][x | 1]);
            for (int x = 0; x < BH_W; x++) {
                /* the middle of a cell is its value */
                int at = (x - s.x) * 2 + 1 - BH_CELL;
                if (at < 0) at = 0;
                if (at > (BH_SW - 1) * BH_CELL * 2) at = (BH_SW - 1) * BH_CELL * 2;
                const int cell = at / (BH_CELL * 2), next = cell + 1 < BH_SW ? cell + 1 : cell;
                b->line[y][x] = bh_mix(rgb[cell], rgb[next], (uint32_t)(at % (BH_CELL * 2)) * 256 / (BH_CELL * 2));
            }
        }
        return 1;
    }
    return b->seq != 0;                 /* written just now: the last one once more */
}

/* How much of the pixel this far from an edge's corner is inside, of 256 */
static inline uint32_t bh_inside(int r, int dx, int dy) {
    const float d = (float)r + 0.5f - __builtin_sqrtf((float)(dx * dx + dy * dy));
    return d <= 0 ? 0 : d >= 1 ? 256 : (uint32_t)(d * 256);
}

/* Row y of the screen, all of it, in ordinary memory: it is read, and reading video memory may be slow */
static inline void bh_lay(const bh_t *b, uint32_t *row, int line) {
    for (int i = 0; i < b->n; i++) {
        const bh_rect *k = &b->rect[i];
        const int y = line - k->y;
        if (y < 0 || y >= k->h) continue;
        int at = (line - b->y) * 2 + 1 - BH_CELL;
        if (at < 0) at = 0;
        if (at > (BH_SH - 1) * BH_CELL * 2) at = (BH_SH - 1) * BH_CELL * 2;
        const int cell = at / (BH_CELL * 2);
        const uint32_t f = (uint32_t)(at % (BH_CELL * 2)) * 256 / (BH_CELL * 2);
        const uint32_t *one = b->line[cell] + k->x, *two = b->line[cell + 1 < BH_SH ? cell + 1 : cell] + k->x;
        uint32_t *to = row + k->x;
        const int dy = y < k->r ? k->r - 1 - y : y >= k->h - k->r ? y - (k->h - k->r) : -1;
        for (int x = 0; x < k->w; x++) {
            const uint32_t own = to[x], left = 255 - (own >> 24);
            if (!left) continue;
            uint32_t much = (left + (left >> 7)) * b->much >> 8;            /* of 256 */
            if (dy >= 0 && (x < k->r || x >= k->w - k->r)) {
                much = much * bh_inside(k->r, x < k->r ? k->r - 1 - x : x - (k->w - k->r), dy) >> 8;
                if (!much) continue;
            }
            to[x] = own + bh_mix(0, bh_mix(one[x], two[x], f), much) + ((much * 255 >> 8) << 24);
        }
    }
}

/* ---- the files ------------------------------------------------------------------------------------------------------------------- */

/* A new look at both files. 1: what is behind the buttons is not what was drawn last */
static inline int bh_look(bh_t *b, const char *buttons, const char *small, int64_t now) {
    static const bh_small *map;
    static ino_t ino;
    char text[2048];
    bh_rect was[BH_RECTS];
    const int had = b->n;
    const uint32_t seq = b->seq, much = b->much;
    memcpy(was, b->rect, sizeof was);
    b->n = 0;
    int fd = open(buttons, O_RDONLY | O_CLOEXEC);
    if (fd >= 0) {
        const ssize_t n = read(fd, text, sizeof text - 1);
        close(fd);
        text[n > 0 ? n : 0] = 0;
        b->n = bh_parse(text, now, b->rect);
        b->much = bh_share(text);
    }
    b->wanted = b->n;
    if (b->n) {
        struct stat st;
        fd = open(small, O_RDONLY | O_CLOEXEC);
        if (fd >= 0 && fstat(fd, &st) == 0 && st.st_size >= (off_t)sizeof *map && (!map || st.st_ino != ino)) {
            void *m = mmap(NULL, sizeof *map, PROT_READ, MAP_SHARED, fd, 0);
            if (m != MAP_FAILED) {
                if (map) munmap((void *)(uintptr_t)map, sizeof *map);
                map = m;
                ino = st.st_ino;
                b->seq = 0;
            }
        }
        b->why = fd < 0 || !map ? "DJI's video service gives no soft picture" : !bh_take(b, map, now) ? "the soft picture is an old one" : NULL;
        if (b->why) b->n = 0;
        if (fd >= 0) close(fd);
    }
    return b->n != had || (b->n && (b->seq != seq || b->much != much || memcmp(was, b->rect, (size_t)b->n * sizeof *was)));
}

#endif
