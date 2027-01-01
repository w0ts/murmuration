// SPDX-License-Identifier: AGPL-3.0-or-later
/* A key=value file that somebody else may write, too: its good lines, and a copy of a damaged one beside it. The same rules as the core
 * has for the settings (tgc.c). Also in mods/backpack/src, which changes analog.conf */
#ifndef ANALOG_CONF_LINES_H
#define ANALOG_CONF_LINES_H
#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <unistd.h>

#include "beside.h"

/* key=value, a comment, or nothing but spaces. Flash that lost its power gives zeros, or ones */
static inline int conf_is_line(const char *l, size_t n)
{
    size_t at = 0;
    for (size_t i = 0; i < n; i++) {
        const unsigned char c = (unsigned char)l[i];
        if ((c < ' ' && c != '\t' && c != '\r') || c >= 0xf8) return 0;
    }
    while (at < n && (l[at] == ' ' || l[at] == '\t' || l[at] == '\r')) at++;
    return at == n || l[at] == '#' || memchr(l, '=', n) != NULL;
}

/* The file's good lines in `text`, nothing for a missing one. Damaged is one with another line in it, or with no end to its last
 * one: then there is a copy beside it, `copy` is its name, empty when there was one. copy NULL: only looked at, no copy.
 * 0, 1: it is damaged, or -1 with errno: not to be written. So is one that does not fit: nothing of it would be lost by leaving it */
static inline int conf_lines(const char *path, char *text, size_t size, char *copy, size_t copy_size)
{
    size_t got = 0, used = 0;
    ssize_t r;
    text[0] = 0;
    if (copy) *copy = 0;
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return errno == ENOENT ? 0 : -1;
    while ((r = read(fd, text + got, size - got)) > 0 || (r < 0 && errno == EINTR))
        if (r > 0 && (got += (size_t)r) == size) break;
    int rc = r < 0 ? -1 : 0, damaged = 0;
    if (got == size) { errno = EFBIG; rc = -1; }
    for (size_t at = 0; rc == 0 && at < got;) {
        const char *const nl = memchr(text + at, '\n', got - at);
        const size_t len = nl ? (size_t)(nl - (text + at)) : got - at, whole = len + (nl != NULL);
        const int good = conf_is_line(text + at, len);
        if (!nl || !good) damaged = 1;
        if (good) { memmove(text + used, text + at, whole); used += whole; }
        at += whole;
    }
    text[used] = 0;
    if (rc == 0 && damaged) rc = copy && beside_copy(path, fd, copy, copy_size) != 0 ? -1 : 1;
    const int err = errno;
    close(fd);
    errno = err;
    return rc;
}
#endif
