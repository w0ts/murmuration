/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * arhome_guard.h: puts dji_arhome back when the bridge was killed while it had switched it off for GFX1.
 *
 * A small process of its own waits at a pipe that only the bridge writes to. The pipe closes with the bridge, however that
 * ends. Only when the last word was OFF does it restore; then it ends too, so it is never there without a bridge for long.
 * In a group of its own and without the bridge's environment: who kills the bridge finds programs by these two, and would
 * kill this one before it has seen the bridge's end. tgd (stop_apps) finds it by its file and tells it to end at the same
 * time as the bridge, and kills both 3 s later: it then waits a shorter time, and restores also when the bridge still hangs.
 */
#ifndef ARHOME_GUARD_H
#define ARHOME_GUARD_H

#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdint.h>
#include <time.h>
#include <unistd.h>

#define ARHOME_OFF  'c'                 /* said before we switch it off: killed in between, it is only switched on twice */
#define ARHOME_BACK 'b'

#define ARHOME_TOLD_MS 2000             /* surely before tgd's 3 s are over */

static int g_arhome_guard = -1;
static pid_t g_arhome_guard_pid = -1;
static int g_arhome_told[2] = { -1, -1 };

static void arhome_guard_told(int sig) {
    const int was = errno;
    (void)sig;
    (void)!write(g_arhome_told[1], "", 1);
    errno = was;
}

static int64_t arhome_guard_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static void arhome_guard_term(int how) {
    sigset_t term;
    sigemptyset(&term);
    sigaddset(&term, SIGTERM);
    sigprocmask(how, &term, NULL);
}

/* Until the other side closed, or ARHOME_TOLD_MS after a SIGTERM. 1: dji_arhome is still switched off */
static int arhome_guard_wait(int from) {
    char last = ARHOME_BACK, said;
    int64_t until = 0;
    if (pipe(g_arhome_told) == 0) signal(SIGTERM, arhome_guard_told);
    arhome_guard_term(SIG_UNBLOCK);
    for (;;) {
        struct pollfd p[2] = { { .fd = from, .events = POLLIN }, { .fd = until ? -1 : g_arhome_told[0], .events = POLLIN } };
        const int64_t left = until ? until - arhome_guard_ms() : -1;
        if (until && left <= 0) return last == ARHOME_OFF;
        const int ready = poll(p, 2, (int)left);
        if (ready < 0 && errno != EINTR) return last == ARHOME_OFF;
        if (ready <= 0) continue;
        if (p[1].revents) until = arhome_guard_ms() + ARHOME_TOLD_MS;
        if (!p[0].revents) continue;
        const ssize_t n = read(from, &said, 1);
        if (n == 1) last = said;
        else if (n == 0 || errno != EINTR) return last == ARHOME_OFF;
    }
}

/* Before any thread. self: this program's file, started with `arg` as the guard; without it the copy of us does the same */
static int arhome_guard_start(const char *self, const char *arg, void (*restore)(void)) {
    int p[2];
    if (pipe(p) != 0) return -1;
    arhome_guard_term(SIG_BLOCK);       /* one that comes too early waits for arhome_guard_wait */
    const pid_t pid = fork();
    if (pid == 0) {
        char *const argv[] = { (char *)"arhome_guard", (char *)arg, NULL }, *const none[] = { NULL };
        setpgid(0, 0);
        close(p[1]);
        if (dup2(p[0], 0) < 0) _exit(1);
        const int null = open("/dev/null", O_WRONLY);
        for (int fd = 1; null >= 0 && fd <= 2; fd++) dup2(null, fd);
        for (int fd = 3; fd < 256; fd++) close(fd);             /* the lock of the bridge among them */
        execve(self, argv, none);
        if (arhome_guard_wait(0)) restore();
        _exit(0);
    }
    arhome_guard_term(SIG_UNBLOCK);
    if (pid > 0) setpgid(pid, pid);     /* on both sides, whoever comes first: afterwards it is surely not in our group */
    close(p[0]);
    if (pid < 0 || fcntl(p[1], F_SETFD, FD_CLOEXEC) != 0) { close(p[1]); return -1; }
    g_arhome_guard = p[1];
    g_arhome_guard_pid = pid;
    return 0;
}

/* 0: it knows */
static inline int arhome_guard_say(char what) {
    ssize_t n;
    if (g_arhome_guard < 0) return -1;
    do n = write(g_arhome_guard, &what, 1); while (n < 0 && errno == EINTR);
    return n == 1 ? 0 : -1;
}

#endif
