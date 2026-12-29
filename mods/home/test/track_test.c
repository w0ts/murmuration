/* A damaged index is refused at once: one of a few bytes that says 4 billion pictures. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "track.h"

static uint8_t b[512];
static size_t n;
static void num(uint32_t v) { for (int i = 3; i >= 0; i--) b[n++] = (uint8_t)(v >> (8 * i)); }
static void table_of(const char *type, const uint32_t *v, int count) {
    num((uint32_t)(8 + 4 * count));
    memcpy(b + n, type, 4);
    n += 4;
    for (int i = 0; i < count; i++) num(v[i]);
}

/* 1 it opens, 0 it does not; -1: it takes too long */
static int opens(uint32_t pictures) {
    char path[] = "/tmp/track_test.XXXXXX";
    const int fd = mkstemp(path);
    track *t = malloc(sizeof *t);
    place p;
    n = 0;
    table_of("stsz", (uint32_t[]){ 0, 1, pictures }, 3);
    table_of("stts", (uint32_t[]){ 0, 1, pictures, 0 }, 4);
    table_of("stsc", (uint32_t[]){ 0, 1, 1, pictures, 1 }, 5);
    table_of("stco", (uint32_t[]){ 0, 1, 0 }, 3);
    if (fd < 0 || !t || write(fd, b, n) != (ssize_t)n) exit(2);
    unlink(path);
    const clock_t from = clock();
    const int good = track_open(t, fd, (part_of){ 0, (int64_t)n }, 1000) && track_find(t, 1000000, &p);
    free(t);
    close(fd);
    return clock() - from > 3 * CLOCKS_PER_SEC ? -1 : good;
}

int main(void) {
    const int few = opens(1000), hours = opens(4000000), most = opens(4000000000u);
    printf("track: 1000 pictures %d, 4 million %d, 4 billion %d\n", few, hours, most);
    return !(few == 1 && hours == 1 && most == 0);
}
