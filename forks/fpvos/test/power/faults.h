/*
 * faults.h: the calls by which fpvos_power_files.c changes the storage, each of them a step that can fail, take long, or be the last one before the
 * power goes. To be included before that file, which is then compiled into the test. The control is shared, so it works on a forked session too.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_POWER_FAULTS_H
#define FPVOS_POWER_FAULTS_H

#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

typedef struct {
    volatile int  step;     /* so many steps were done */
    volatile int  die;      /* the process ends right before this one, 1: the first. 0: never */
    volatile int  fail;     /* this one fails, and with `on` all after it */
    volatile int  on;
    volatile int  hold;     /* a step waits while this is set */
    volatile int  held;     /* one does */
    volatile char kinds[8]; /* these fail always */
    volatile char trace[512];
} faults;
static faults *g_f;

static void faults_begin(void) {
    g_f = mmap(NULL, sizeof *g_f, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (g_f == MAP_FAILED) _exit(2);
}
static void faults_clear(void) { memset(g_f, 0, sizeof *g_f); }

/* 0: go on */
static int fault(char what) {
    while (g_f->hold) g_f->held = 1, usleep(500);
    g_f->held = 0;
    const int n = ++g_f->step;
    if (n < (int)sizeof g_f->trace) g_f->trace[n - 1] = what;
    if (g_f->die && n >= g_f->die) _exit(77);
    if ((g_f->fail && (n == g_f->fail || (g_f->on && n > g_f->fail))) || strchr((const char *)g_f->kinds, what)) {
        errno = ENOSPC;
        return -1;
    }
    return 0;
}

static int f_open(const char *path, int flags, ...) {
    va_list a;
    va_start(a, flags);
    const int mode = flags & O_CREAT ? va_arg(a, int) : 0;
    va_end(a);
    if (flags & (O_WRONLY | O_RDWR) && fault(flags & O_CREAT ? 'n' : 't') != 0) return -1; /* new, or emptied */
    return open(path, flags, mode);
}
static ssize_t f_write(int fd, const void *b, size_t n) {
    if (fault('w') == 0) return write(fd, b, n);
    const ssize_t half = write(fd, b, n / 2u); /* the storage is full: half of it may be there */
    (void)half;
    errno = ENOSPC;
    return -1;
}
static int f_fsync(int fd) {
    struct stat st;
    return fault(fstat(fd, &st) == 0 && S_ISDIR(st.st_mode) ? 'd' : 's') == 0 ? fsync(fd) : -1;
}
static int f_rename(const char *a, const char *b) { return fault('r') == 0 ? rename(a, b) : -1; }
static int f_unlink(const char *a) { return fault('u') == 0 ? unlink(a) : -1; }
static int f_mkdir(const char *a, mode_t m) { return fault('m') == 0 ? mkdir(a, m) : -1; }
static int f_rmdir(const char *a) { return fault('x') == 0 ? rmdir(a) : -1; }

#endif /* FPVOS_POWER_FAULTS_H */
