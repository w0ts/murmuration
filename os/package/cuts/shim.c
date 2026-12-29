/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* Loaded into tgd: notes every change below $SHIM_ROOT/{vendor,data,cache} in $SHIM_OUT/log, and after a write the file's
 * contents as $SHIM_OUT/<n>. states.mts makes from it what a power cut can leave. $SHIM_FULL=<k> with $SHIM_FULL_FS=/vendor
 * (or /data): from the k-th write there on, that disk is full. After next-home/test/cuts/shim.c, which copies whole trees. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#define NAMES (4 * PATH_MAX)
static int n, writes, dead;

static long kernel(long number, long a, long b, long c, long d, long e) {
    static long (*real)(long, ...);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "syscall");
    return real(number, a, b, c, d, e);
}
static int raw_open(const char *p, int f, int m) { return (int)kernel(SYS_openat, AT_FDCWD, (long)p, f, m, 0); }

static const char *below(const char *p) {      /* the goggles' own path, or NULL: not one of the three disks */
    const char *r = getenv("SHIM_ROOT");
    size_t l = r ? strlen(r) : 0;
    if (!l || strncmp(p, r, l) || p[l] != '/') return NULL;
    p += l;
    static const char *const other[] = { "/data/tinkerglass/log", "/data/tinkerglass/run", "/data/tinkerglass/stage", "/data/tinkerglass/tmp" };
    for (size_t i = 0; i < sizeof other / sizeof other[0]; i++) if (!strncmp(p, other[i], strlen(other[i]))) return NULL;
    return !strncmp(p, "/vendor", 7) || !strncmp(p, "/data", 5) || !strncmp(p, "/cache", 6) ? p : NULL;
}

static void copy(const char *from, const char *to) {
    static char buf[1 << 20];
    int in = raw_open(from, O_RDONLY | O_CLOEXEC, 0), out = raw_open(to, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    ssize_t r;
    while (in >= 0 && out >= 0 && (r = read(in, buf, sizeof buf)) > 0)
        if (kernel(SYS_write, out, (long)buf, r, 0, 0) != r) abort();
    if (in < 0 || out < 0) abort();
    close(in); close(out);
}

/* log: n, operation, path, extra. An empty extra is "-". */
static void did(const char *op, const char *path, const char *extra) {
    const int e = errno;
    const char *out = getenv("SHIM_OUT"), *p = path ? below(path) : "-";
    if (!out || !p) return;
    char line[NAMES], at[PATH_MAX];
    n++;
    if (!strcmp(op, "write")) { snprintf(at, sizeof at, "%s/%d", out, n); copy(path, at); }
    snprintf(at, sizeof at, "%s/log", out);
    int fd = raw_open(at, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644), l = snprintf(line, sizeof line, "%d\t%s\t%s\t%s\n", n, op, p, extra);
    if (fd < 0 || kernel(SYS_write, fd, (long)line, l, 0, 0) != l) abort();
    close(fd); errno = e;
}

static int full(const char *path) {
    const char *k = getenv("SHIM_FULL"), *fs = getenv("SHIM_FULL_FS"), *p = below(path);
    if (!k || !fs || !p || strncmp(p, fs, strlen(fs))) return 0;
    if (++writes >= atoi(k)) dead = 1;
    if (dead) errno = ENOSPC;
    return dead;
}

static void path_of(int fd, char *p, size_t s) {
    char l[64]; snprintf(l, sizeof l, "/proc/self/fd/%d", fd);
    ssize_t r = readlink(l, p, s - 1); p[r < 0 ? 0 : r] = 0;
}
static const char *octal(mode_t m) { static char s[16]; snprintf(s, sizeof s, "%o", m & 07777); return s; }
static const char *mode_of(const char *p) { struct stat st; return kernel(SYS_newfstatat, AT_FDCWD, (long)p, (long)&st, AT_SYMLINK_NOFOLLOW, 0) == 0 ? octal(st.st_mode) : "644"; }

static int do_open(const char *p, int f, int m) {
    if (!(f & (O_CREAT | O_TRUNC)) || !below(p)) return raw_open(p, f, m);
    struct stat st;
    const int had = kernel(SYS_newfstatat, AT_FDCWD, (long)p, (long)&st, 0, 0) == 0;
    if (!had && full(p)) return -1;
    int r = raw_open(p, f, m);
    if (r >= 0 && (!had || (f & O_TRUNC))) did("create", p, mode_of(p));
    return r;
}
#define OPEN(name) int name(const char *p, int f, ...) { va_list a; va_start(a, f); int m = f & O_CREAT ? va_arg(a, int) : 0; va_end(a); return do_open(p, f, m); }
OPEN(open)
OPEN(open64)

ssize_t write(int fd, const void *b, size_t l) {
    char p[PATH_MAX]; path_of(fd, p, sizeof p);
    const int ours = below(p) != NULL;
    if (ours && full(p)) return -1;
    ssize_t r = kernel(SYS_write, fd, (long)b, (long)l, 0, 0);
    if (r > 0 && ours) did("write", p, "-");
    return r;
}
int rename(const char *a, const char *b) {
    int r = (int)kernel(SYS_renameat2, AT_FDCWD, (long)a, AT_FDCWD, (long)b, 0);
    if (r == 0) did("rename", b, below(a) ? below(a) : "?");
    return r;
}
long syscall(long number, ...) {      /* tgd exchanges two versions by number */
    va_list v; va_start(v, number);
    long a = va_arg(v, long), b = va_arg(v, long), c = va_arg(v, long), d = va_arg(v, long), e = va_arg(v, long);
    va_end(v);
    long r = kernel(number, a, b, c, d, e);
    if (number == SYS_renameat2 && r == 0) did("exchange", (const char *)d, below((const char *)b));
    return r;
}
int unlink(const char *p) { int r = (int)kernel(SYS_unlinkat, AT_FDCWD, (long)p, 0, 0, 0); if (r == 0) did("remove", p, "-"); return r; }
int rmdir(const char *p) { int r = (int)kernel(SYS_unlinkat, AT_FDCWD, (long)p, AT_REMOVEDIR, 0, 0); if (r == 0) did("remove", p, "-"); return r; }
int mkdir(const char *p, mode_t m) {
    if (below(p) && full(p)) return -1;
    int r = (int)kernel(SYS_mkdirat, AT_FDCWD, (long)p, m, 0, 0);
    if (r == 0) did("mkdir", p, mode_of(p));
    return r;
}
int symlink(const char *to, const char *p) {
    if (below(p) && full(p)) return -1;
    int r = (int)kernel(SYS_symlinkat, (long)to, AT_FDCWD, (long)p, 0, 0);
    if (r == 0) did("symlink", p, to);
    return r;
}
int chmod(const char *p, mode_t m) { int r = (int)kernel(SYS_fchmodat, AT_FDCWD, (long)p, m, 0, 0); if (r == 0) did("mode", p, octal(m)); return r; }
int fchmod(int fd, mode_t m) {
    char p[PATH_MAX]; path_of(fd, p, sizeof p);
    int r = (int)kernel(SYS_fchmod, fd, m, 0, 0, 0);
    if (r == 0) did("mode", p, octal(m));
    return r;
}
int fsync(int fd) {
    char p[PATH_MAX]; path_of(fd, p, sizeof p);
    int r = (int)kernel(SYS_fsync, fd, 0, 0, 0, 0);
    if (r == 0) did("fsync", p, "-");
    return r;
}
void sync(void) { did("sync", NULL, "-"); }
int syncfs(int fd) { char p[PATH_MAX]; path_of(fd, p, sizeof p); did("syncfs", p, "-"); return 0; }
