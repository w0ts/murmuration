/* times.h: how long a press takes until the page that follows from it is seen, for the log. Only while run/home/times is there: Home
 * (rust/app/src/times.rs) notes in it which page that is, and when it was pressed, read and drawn, in microseconds of CLOCK_MONOTONIC.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef OVER_TIMES_H
#define OVER_TIMES_H

#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <time.h>
#include <unistd.h>

typedef struct { uint32_t page; int64_t pressed, read, draws, drawn; } tm_page;

static inline int64_t tm_us(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (int64_t)t.tv_sec * 1000000 + t.tv_nsec / 1000; }

/* What Home says of this page. 0: nothing, or something senseless */
static inline int tm_parse(const char *text, uint32_t page, int64_t now, tm_page *out) {
    long long pressed, read, draws, drawn;
    unsigned said;
    if (sscanf(text, "page=%u pressed=%lld read=%lld draws=%lld drawn=%lld", &said, &pressed, &read, &draws, &drawn) != 5) return 0;
    if (!page || said != page || pressed <= 0 || read < pressed || draws < read || drawn < draws || now < drawn || now - pressed > 10000000) return 0;
    *out = (tm_page){ said, pressed, read, draws, drawn };
    return 1;
}
static inline int tm_read(const char *path, uint32_t page, tm_page *out) {
    char text[256];
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    const ssize_t n = read(fd, text, sizeof text - 1);
    close(fd);
    text[n > 0 ? n : 0] = 0;
    return tm_parse(text, page, tm_us(), out);
}

#endif
