/*
 * tg_icon.h — reads an icon file row by row: width and height (LE32) behind four letters, then the
 * pixels as RGBA. "NC01": as they are. "NC02": in runs, for the size limit of a try from memory
 * (host/core/src/icon.ts writes them): a byte c, then for c >= 128 one pixel that comes c - 127
 * times, otherwise c + 1 different pixels.
 *
 * It runs in the stock UI's process: a damaged file ends the reading, and no run gets past the
 * pixels the caller asked for.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef TG_ICON_H
#define TG_ICON_H

#include <fcntl.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>

typedef struct {
    int fd, w, h, packed, same;
    size_t run, at, have;            /* pixels left of the run; the part of buf not used yet */
    unsigned char px[4], buf[1024];
} tg_icon;

static inline int tg_icon_bytes(tg_icon *i, unsigned char *to, size_t n) {
    while (n) {
        if (i->at == i->have) {
            const ssize_t r = read(i->fd, i->buf, sizeof i->buf);
            if (r <= 0) return 0;
            i->at = 0;
            i->have = (size_t)r;
        }
        const size_t k = n < i->have - i->at ? n : i->have - i->at;
        memcpy(to, i->buf + i->at, k);
        i->at += k;
        to += k;
        n -= k;
    }
    return 1;
}

static inline void tg_icon_close(tg_icon *i) { close(i->fd); }

/* 1: open, with w and h within the limits; 0: no such icon, and nothing to close */
static inline int tg_icon_open(tg_icon *i, const char *path, int maxw, int maxh) {
    unsigned char h[12];
    memset(i, 0, sizeof *i);
    i->fd = open(path, O_RDONLY | O_CLOEXEC);
    if (i->fd < 0) return 0;
    if (tg_icon_bytes(i, h, sizeof h) && (!memcmp(h, "NC01", 4) || !memcmp(h, "NC02", 4))) {
        const uint32_t w = h[4] | h[5] << 8 | h[6] << 16 | (uint32_t)h[7] << 24;
        const uint32_t n = h[8] | h[9] << 8 | h[10] << 16 | (uint32_t)h[11] << 24;
        i->packed = h[3] == '2';
        i->w = (int)w;
        i->h = (int)n;
        if (w >= 1 && w <= (uint32_t)maxw && n >= 1 && n <= (uint32_t)maxh) return 1;
    }
    tg_icon_close(i);
    return 0;
}

/* The next n pixels, 4 bytes each; 0: the file ends before them */
static inline int tg_icon_read(tg_icon *i, unsigned char *rgba, size_t n) {
    if (!i->packed) return tg_icon_bytes(i, rgba, n * 4);
    while (n) {
        if (!i->run) {
            unsigned char c;
            if (!tg_icon_bytes(i, &c, 1)) return 0;
            i->same = c >= 128;
            i->run = (size_t)(c & 127) + 1;
            if (i->same && !tg_icon_bytes(i, i->px, 4)) return 0;
        }
        const size_t k = n < i->run ? n : i->run;
        if (i->same) for (size_t j = 0; j < k; j++) memcpy(rgba + j * 4, i->px, 4);
        else if (!tg_icon_bytes(i, rgba, k * 4)) return 0;
        i->run -= k;
        rgba += k * 4;
        n -= k;
    }
    return 1;
}

#endif
