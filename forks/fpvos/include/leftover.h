// SPDX-License-Identifier: AGPL-3.0-or-later
/*
 * A service that is killed leaves its picture behind. That one is told to end (PR_SET_PDEATHSIG), but one that hangs does not
 * hear it: it keeps the display planes and the radio's samples. So the service writes down which program it started, and the
 * next service ends that one before it starts its own.
 * Only ever that program: the same boot, process number, start time and path. Never by name.
 */
#ifndef TG_LEFTOVER_H
#define TG_LEFTOVER_H
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define LEFTOVER_FILE "child"           /* beside the note that our firmware is on the radio */
typedef struct { char boot[64], exe[300]; long pid; unsigned long long start; } leftover_t;

static inline long leftover_read(const char *path, char *b, size_t n) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    const ssize_t k = fd < 0 ? -1 : read(fd, b, n - 1);
    if (fd >= 0) close(fd);
    b[k > 0 ? k : 0] = 0;
    return (long)k;
}

/* When it was started, in the kernel's ticks since power-on; 0: there is no such process, or it is dead already */
static inline unsigned long long leftover_start(long pid) {
    char p[64], b[1024], state = 0;
    unsigned long long start = 0;
    long threads = 0;
    snprintf(p, sizeof p, "/proc/%ld/stat", pid);
    if (leftover_read(p, b, sizeof b) <= 0) return 0;
    const char *s = strrchr(b, ')');    /* the name may have anything in it */
    if (!s || sscanf(s + 1, " %c %*d %*d %*d %*d %*d %*u %*u %*u %*u %*u %*u %*u %*d %*d %*d %*d %ld %*d %llu", &state, &threads, &start) != 3) return 0;
    /* dead, but with threads of it still in a driver it holds the screen as before */
    return state == 'X' || (state == 'Z' && threads <= 1) ? 0 : start;
}

static inline int leftover_exe(long pid, char *b, size_t n) {
    static const char GONE[] = " (deleted)";        /* its package was replaced while it ran: still the one we started */
    char p[64];
    snprintf(p, sizeof p, "/proc/%ld/exe", pid);
    const ssize_t k = readlink(p, b, n - 1);
    if (k <= 0) return -1;
    b[k] = 0;
    if (k > (ssize_t)sizeof GONE && !strcmp(b + k - (sizeof GONE - 1), GONE)) b[k - (ssize_t)(sizeof GONE - 1)] = 0;
    return 0;
}

static inline void leftover_boot(char *b, size_t n) {
    leftover_read("/proc/sys/kernel/random/boot_id", b, n);
    b[strcspn(b, "\n")] = 0;
}

/* It was just started. The same path as ours, before its exec and after. 0, or -1: not written, and the file is gone */
static inline int leftover_note(const char *path, long pid) {
    char boot[64], exe[300], text[500], tmp[320];
    leftover_boot(boot, sizeof boot);
    const unsigned long long start = leftover_start(pid);
    if (boot[0] && start && leftover_exe(getpid(), exe, sizeof exe) == 0 && snprintf(tmp, sizeof tmp, "%s.tmp", path) < (int)sizeof tmp) {
        const int n = snprintf(text, sizeof text, "%s\n%ld %llu\n%s\n", boot, pid, start, exe), fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
        const int whole = fd >= 0 && write(fd, text, (size_t)n) == n;
        if (fd >= 0 && close(fd) == 0 && whole && rename(tmp, path) == 0) return 0;
        unlink(tmp);
    }
    unlink(path);
    return -1;
}

static inline int leftover_is(const leftover_t *l) {
    char exe[300];
    if (leftover_start(l->pid) != l->start) return 0;
    /* a program that is ending has no path any more, but may still hold the screen: the boot, the number and the start time say
     * enough then. A path that is there and is another one: never */
    return leftover_exe(l->pid, exe, sizeof exe) != 0 || !strcmp(exe, l->exe);
}

/* `stop`, where there is one: the caller has to end now, so no more than STOP_MS */
#define LEFTOVER_STOP_MS 100
static inline int leftover_goes(const leftover_t *l, int ms, const volatile int *stop) {
    for (int t = 0; t < (stop && *stop && ms > LEFTOVER_STOP_MS ? LEFTOVER_STOP_MS : ms); t += 10) {
        if (leftover_start(l->pid) != l->start) return 1;
        const struct timespec w = { .tv_nsec = 10000000 };
        nanosleep(&w, NULL);
    }
    return leftover_start(l->pid) != l->start;
}

enum { LEFTOVER_STAYS = -1, LEFTOVER_NONE, LEFTOVER_ENDED, LEFTOVER_KILLED };
/* Ends what the last service started, if it still runs: asked, and after ask_ms killed. It is ours, but not our child any more */
static inline int leftover_end(const char *path, int ask_ms, int kill_ms, const volatile int *stop) {
    char b[500], boot[64];
    leftover_t l = { .pid = 0 };
    if (leftover_read(path, b, sizeof b) <= 0) return LEFTOVER_NONE;
    leftover_boot(boot, sizeof boot);
    if (sscanf(b, "%63[^\n]\n%ld %llu\n%299[^\n]", l.boot, &l.pid, &l.start, l.exe) != 4 || strcmp(l.boot, boot) || l.pid <= 1 || !l.start || !leftover_is(&l)) {
        unlink(path);
        return LEFTOVER_NONE;
    }
    kill((pid_t)l.pid, SIGTERM);
    int how = LEFTOVER_ENDED;
    if (!leftover_goes(&l, ask_ms, stop)) {
        how = LEFTOVER_KILLED;
        if (leftover_is(&l)) kill((pid_t)l.pid, SIGKILL);
        if (!leftover_goes(&l, kill_ms, stop)) return LEFTOVER_STAYS;       /* in a driver. The file stays: the next one tries again */
    }
    unlink(path);
    return how;
}
#endif
