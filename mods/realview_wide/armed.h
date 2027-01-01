/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* armed.h: whether our part already works in this very process of DJI's media server.
 *
 * It is loaded once per process. Whatever changes later goes through display.conf, which it watches. That the library is mapped is no
 * proof: it may have been refused (rvw_display_arm()). So main.c writes a word after the part has said yes: this boot, the process and
 * when it began, and a sum of the library's bytes (the builds carry no build id). Another version has another sum and is loaded. */
#ifndef RVW_ARMED_H
#define RVW_ARMED_H

#include <fcntl.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "radio_want.h"

#define ARMED_FILE "armed"              /* in the run folder */

/* FNV-1a of a file; 0: it cannot be read */
static inline uint64_t armed_sum(const char *path) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    uint64_t h = 0xcbf29ce484222325u;
    unsigned char b[4096];
    ssize_t n;
    while ((n = read(fd, b, sizeof b)) > 0)
        for (ssize_t i = 0; i < n; i++) h = (h ^ b[i]) * 0x100000001b3u;
    close(fd);
    return n < 0 ? 0 : h;
}

/* began: the process's start time in ticks (/proc/<pid>/stat). false: something of it is not known, then nothing is said */
static inline bool armed_word(char *out, size_t len, const char *boot, int pid, long long began, const char *lib) {
    const uint64_t sum = armed_sum(lib);
    if (!boot[0] || pid <= 0 || began <= 0 || !sum) return false;
    const int n = snprintf(out, len, "%s %d %lld %016llx\n", boot, pid, began, (unsigned long long)sum);
    return n > 0 && (size_t)n < len;
}

static inline bool armed_is(const char *file, const char *word) {
    char text[200];
    return radio_read(file, text, sizeof text) > 0 && !strcmp(text, word);
}

#endif
