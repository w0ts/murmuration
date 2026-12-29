/* SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "boxes.h"

#include <string.h>
#include <unistd.h>

enum { BOXES_MAX = 256 };           /* on one level: a broken file must not keep us */

uint32_t be32(const uint8_t *p) { return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3]; }
int64_t be64(const uint8_t *p) { return (int64_t)((uint64_t)be32(p) << 32 | be32(p + 4)); }

int box_get(int fd, part_of in, int64_t at, void *b, size_t n) {
    return in.at + at + (int64_t)n <= in.end && pread(fd, b, n, (off_t)(in.at + at)) == (ssize_t)n;
}

int box_find(int fd, part_of in, const char *type, int nth, part_of *out) {
    for (int i = 0; i < BOXES_MAX && in.at + 8 <= in.end; i++) {
        uint8_t h[16];
        int64_t head = 8;
        if (!box_get(fd, in, 0, h, 8)) return 0;
        int64_t size = be32(h);
        if (size == 1) {
            if (!box_get(fd, in, 8, h + 8, 8)) return 0;
            size = be64(h + 8);
            head = 16;
        } else if (size == 0) size = in.end - in.at;
        if (size < head || size > in.end - in.at) return 0;
        if (!memcmp(h + 4, type, 4) && nth-- == 0) { *out = (part_of){ in.at + head, in.at + size }; return 1; }
        in.at += size;
    }
    return 0;
}
