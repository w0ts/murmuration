/* SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "cells.h"

#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define MAGIC 0x4c43464fu
enum { HEAD = 128, ALIGN = 4096, MOST = 4 << 20 /* bytes a picture */, LOOKS = 1024 /* places where the next one may begin: 4 MB of damage */ };
typedef struct { uint32_t size, seq, period_ns; uint64_t us; int w, h; } head;

static uint32_t le(const uint8_t *p, int n) { uint32_t v = 0; while (n--) v = v << 8 | p[n]; return v; }

static int head_at(int fd, int64_t at, int64_t end, head *h) {
    uint8_t b[HEAD];
    if (pread(fd, b, HEAD, at) != HEAD || le(b, 4) != MAGIC || le(b + 6, 2) != 1 /* a picture */) return 0;
    *h = (head){ .size = le(b + 8, 4), .seq = le(b + 12, 4), .us = le(b + 16, 4) | (uint64_t)le(b + 20, 4) << 32, .w = (int)le(b + 36, 2), .h = (int)le(b + 38, 2),
                 .period_ns = le(b + 120, 4) };
    return h->size && h->size % ALIGN == 0 && h->size <= MOST && at + h->size <= end && h->w && h->h;
}

/* The first picture (by 1), or the last one (-1) */
static int find(const char *path, int by, head *h) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0) return 0;
    const int64_t end = lseek(fd, 0, SEEK_END) / ALIGN * ALIGN;
    int64_t at = by > 0 ? 0 : end - ALIGN;
    int is = 0;
    for (int i = 0; i < LOOKS && at >= 0 && at < end && !(is = head_at(fd, at, end, h)); i++) at += by * ALIGN;
    close(fd);
    return is;
}

int cells_part(const char *name) {
    char *end;
    if (strncmp(name, "OFDM_", 5) || name[5] < '0' || name[5] > '9') return 0;
    (void)strtol(name + 5, &end, 10);
    if (!strcmp(end, ".cells")) return 1;
    if (end[0] != '_' || end[1] < '1' || end[1] > '9') return 0;
    const long part = strtol(end + 1, &end, 10);
    return part >= 2 && part <= CELLS_PARTS && !strcmp(end, ".cells") ? (int)part : 0;
}

movie cells_read(const char *first, const char *last) {
    movie m = { .is = MOVIE_BROKEN };
    head a, b;
    if (!find(first, 1, &a) || !find(last, -1, &b) || b.us <= a.us) return m;
    const uint64_t us = b.us - a.us;
    m = (movie){ .is = MOVIE_GOOD, .w = a.w, .h = a.h, .ms = (int64_t)(us / 1000), .codec = "lossless" };
    /* older ones do not say the camera's rate: then it is counted */
    m.rate = a.period_ns ? (int)((1000000000u + a.period_ns / 2) / a.period_ns) : (int)(((uint64_t)(b.seq - a.seq) * 1000000u + us / 2) / us);
    return m;
}
