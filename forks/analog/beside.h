// SPDX-License-Identifier: AGPL-3.0-or-later
/* A damaged file's copy beside it, before it is written anew: .broken, .broken2 to .broken99, as Home names them. None is written
 * over, and none is made when one of them holds the same. */
#ifndef ANALOG_BESIDE_H
#define ANALOG_BESIDE_H
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

/* 1: the open file `a` and the one called `name` hold the same; 0 not, or not to be read */
static inline int beside_same(int a, const char *name)
{
    char x[1024], y[1024];
    const int b = open(name, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    int same = b >= 0;
    for (off_t at = 0; same;) {
        const ssize_t n = pread(a, x, sizeof x, at), m = pread(b, y, sizeof y, at);
        same = n >= 0 && n == m && !memcmp(x, y, (size_t)n);
        if (n <= 0) break;
        at += n;
    }
    if (b >= 0) close(b);
    return same;
}

/* from: the damaged file, open; path: its name; to: the copy's name, for the log, empty when there was one. 0, or -1 with errno */
static inline int beside_copy(const char *path, int from, char *to, size_t size)
{
    struct stat st, is;
    char tmp[512], b[1024], n[12] = "";
    if (fstat(from, &st) != 0) return -1;
    for (int i = 1;; i++) {
        if (i == 100) { errno = EEXIST; return -1; }
        if (i > 1) snprintf(n, sizeof n, "%d", i);
        const int len = snprintf(to, size, "%s.broken%s", path, n);
        if (len < 0 || (size_t)len >= size) { errno = ENAMETOOLONG; return -1; }
        if (lstat(to, &is) != 0) {
            if (errno == ENOENT) break;
            return -1;
        }
        if (S_ISREG(is.st_mode) && is.st_size == st.st_size && beside_same(from, to)) { *to = 0; return 0; }
    }
    const int len = snprintf(tmp, sizeof tmp, "%s.copy.%d", path, (int)getpid());
    if (len < 0 || (size_t)len >= sizeof tmp) { errno = ENAMETOOLONG; return -1; }
    const int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW | O_CLOEXEC, 0600);
    if (fd < 0) return -1;
    int ok = 1;
    ssize_t r = 0;
    for (off_t at = 0; ok && (r = pread(from, b, sizeof b, at)) > 0; at += r) {
        errno = ENOSPC;                 /* what a short write means */
        ok = write(fd, b, (size_t)r) == r;
    }
    ok = ok && r == 0 && fchmod(fd, st.st_mode & 0777) == 0 && fsync(fd) == 0 && rename(tmp, to) == 0;
    const int err = errno;
    close(fd);
    if (!ok) unlink(tmp);
    errno = err;
    return ok ? 0 : -1;
}
#endif
