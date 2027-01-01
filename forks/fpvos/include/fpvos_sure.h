/*
 * fpvos_sure.h: reads a settings file, and says whether it is whole. Damaged is what the core says it is (tgc.c, cfg_is_whole()).
 *
 * (A file that was cut off at the end of a line looks whole.)
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_SURE_H
#define FPVOS_SURE_H

#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define FPVOS_SURE_MOST 8191 /* the core's readers see no more */

static inline int fpvos_sure_line(const char *l, size_t n) {
    size_t at = 0;
    for (size_t i = 0; i < n; i++) {
        const unsigned char c = (unsigned char)l[i];
        if ((c < 32u && c != '\t' && c != '\r') || c >= 0xf8u) return 0; /* flash that lost its power: zeros, or ones */
    }
    while (at < n && strchr(" \t\r", l[at])) at++;
    return at == n || l[at] == '#' || memchr(l, '=', n) != NULL;
}

static inline int fpvos_sure_whole(const char *text, size_t n) {
    for (size_t at = 0; at < n;) {
        const char *end = (const char *)memchr(text + at, '\n', n - at);
        if (!end || !fpvos_sure_line(text + at, (size_t)(end - text) - at)) return 0;
        at = (size_t)(end - text) + 1u;
    }
    return n > 0u;
}

/* All of a file, up to `cap` - 1 bytes. Its length; -1: there is none, -2: it cannot be read, is longer, or is a link that leads to nothing */
static inline int fpvos_sure_read(const char *path, char *text, size_t cap) {
    struct stat st;
    size_t got = 0;
    ssize_t n = -1;
    const int f = open(path, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
    if (f < 0) return errno == ENOENT && lstat(path, &st) != 0 && errno == ENOENT ? -1 : -2;
    while (got < cap && ((n = read(f, text + got, cap - got)) > 0 || (n < 0 && errno == EINTR))) got += n > 0 ? (size_t)n : 0u;
    (void)close(f);
    if (n != 0 || got >= cap) return -2;
    text[got] = 0;
    return (int)got;
}

#endif /* FPVOS_SURE_H */
