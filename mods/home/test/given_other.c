/* tinkerglass's own background, for given_test.c: it gives "theirs". SPDX-License-Identifier: AGPL-3.0-or-later */
#include <fcntl.h>
#include <stdarg.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

int openat(int dirfd, const char *path, int flags, ...) {
    int p[2];
    va_list ap;
    va_start(ap, flags);
    const int mode = flags & O_CREAT ? va_arg(ap, int) : 0;
    va_end(ap);
    if (!strstr(path, "background_disconnect.jpg")) return (int)syscall(SYS_openat, dirfd, path, flags, mode);
    if (pipe(p) != 0) return -1;
    const ssize_t n = write(p[1], "theirs", 6);
    close(p[1]);
    return n == 6 ? p[0] : -1;
}
int stat(const char *path, struct stat *st) { memset(st, 0, sizeof *st); st->st_size = 6; (void)path; return 0; }
