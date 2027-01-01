/*
 * fpvos_unhang.h: a session, or a receiver whose session is gone, that hangs is ended, so that DJI gets its radio and the screen back. The session
 * writes into its lock's file who runs; the guard in DJI's UI (preload/guard.c) reads that while the lock is held.
 *
 * The sign is that a thread has not run at all: one that waits a few ms for something runs hundreds of times a second, one that is stopped or stuck in
 * a driver never. Not a file it writes: with a full storage that stands still, too. Counted in rounds and not in time: when the goggles as a
 * whole stand still for a moment, that is one round.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_UNHANG_H
#define FPVOS_UNHANG_H

#include <dirent.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

/* A program: its number, and when it was started, in the kernel's ticks since power-on. pid 0: none */
typedef struct { long pid; unsigned long long start; } fpvos_who;

static inline int fpvos_proc_read(const char *path, char *out, size_t cap) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    const ssize_t n = fd < 0 ? -1 : read(fd, out, cap - 1u);
    if (fd >= 0) close(fd);
    out[n > 0 ? n : 0] = 0;
    return n > 0 ? 0 : -1;
}

typedef struct { char state; long parent, threads; unsigned long long ticks, start; } fpvos_stat;
/* /proc/<pid>/stat, or that of a thread. -1: there is none */
static inline int fpvos_stat_read(const char *path, fpvos_stat *s) {
    char b[1024];
    unsigned long long user = 0, sys = 0;
    if (fpvos_proc_read(path, b, sizeof b) != 0) return -1;
    const char *p = strrchr(b, ')'); /* the name may have anything in it */
    if (!p || sscanf(p + 1, " %c %ld %*d %*d %*d %*d %*u %*u %*u %*u %*u %llu %llu %*d %*d %*d %*d %ld %*d %llu", &s->state, &s->parent, &user, &sys, &s->threads, &s->start) != 6) return -1;
    s->ticks = user + sys;
    return 0;
}
/* It runs, or hangs: 1. Dead, but with threads of it still in a driver, it holds the screen as before */
static inline int fpvos_who_is(const fpvos_who *w, fpvos_stat *s) {
    char p[64];
    snprintf(p, sizeof p, "/proc/%ld/stat", w->pid);
    return w->pid > 1 && fpvos_stat_read(p, s) == 0 && s->start == w->start && s->state != 'X' && !(s->state == 'Z' && s->threads <= 1);
}
static inline fpvos_who fpvos_who_now(long pid) {
    char p[64];
    fpvos_stat s;
    snprintf(p, sizeof p, "/proc/%ld/stat", pid);
    return pid > 1 && fpvos_stat_read(p, &s) == 0 ? (fpvos_who){ pid, s.start } : (fpvos_who){ 0, 0u };
}

/* Into the lock's file, by who has the lock. Always as long, in one go and over the old one: with a full storage there is still room for it. It never
 * begins like FPVOS_LOCK_LOOKS */
static inline int fpvos_who_say(int fd, fpvos_who session, fpvos_who receiver) {
    char b[96];
    const int n = snprintf(b, sizeof b, "runs %10ld %20llu %10ld %20llu\n", session.pid, session.start, receiver.pid, receiver.start);
    return n < (int)sizeof b && pwrite(fd, b, (size_t)n, 0) == n ? 0 : -1;
}
static inline int fpvos_who_read(const char *path, fpvos_who *session, fpvos_who *receiver) {
    char b[96], end = 0;
    if (fpvos_proc_read(path, b, sizeof b) == 0 && sscanf(b, "runs %ld %llu %ld %llu%c", &session->pid, &session->start, &receiver->pid, &receiver->start, &end) == 5 && end == '\n') return 0;
    *session = *receiver = (fpvos_who){ 0, 0u };
    return -1;
}

/* How often a thread was put on a core or taken off it, and how long it ran. -1: not known */
static inline int fpvos_thread_ran(long pid, long tid, unsigned long long *ran) {
    char p[96], b[4096];
    unsigned long long own = 0, taken = 0;
    fpvos_stat s;
    snprintf(p, sizeof p, "/proc/%ld/task/%ld/stat", pid, tid);
    if (fpvos_stat_read(p, &s) != 0) return -1;
    snprintf(p, sizeof p, "/proc/%ld/task/%ld/status", pid, tid);
    if (fpvos_proc_read(p, b, sizeof b) != 0) return -1;
    const char *v = strstr(b, "\nvoluntary_ctxt_switches:"), *n = strstr(b, "\nnonvoluntary_ctxt_switches:");
    if (!v || !n || sscanf(v, " voluntary_ctxt_switches: %llu", &own) != 1 || sscanf(n, " nonvoluntary_ctxt_switches: %llu", &taken) != 1) return -1;
    *ran = own + taken + s.ticks;
    return 0;
}
/* The same of all its threads together */
static inline int fpvos_all_ran(long pid, unsigned long long *ran) {
    char p[64];
    unsigned long long one = 0;
    int bad = 0, n = 0;
    snprintf(p, sizeof p, "/proc/%ld/task", pid);
    DIR *d = opendir(p);
    if (!d) return -1;
    *ran = 0;
    for (const struct dirent *e; (e = readdir(d));) {
        if (e->d_name[0] == '.') continue;
        bad |= fpvos_thread_ran(pid, strtol(e->d_name, NULL, 10), &one) != 0; /* one that ends just now: then it runs */
        *ran += one + 1u;
        n++;
    }
    closedir(d);
    return bad || !n ? -1 : 0;
}

typedef struct {
    fpvos_who who;
    unsigned long long main, all, asleep;   /* how often it had run; `main` when it was last told to end */
    int still, dead;                        /* for how many rounds its main thread has not run, and none of its threads */
    int told, since;                        /* the last step; rounds since then */
} fpvos_hang;

enum { FPVOS_UNHANG_NOT, FPVOS_UNHANG_ASKED, FPVOS_UNHANG_KILLED, FPVOS_UNHANG_STAYS /* in a driver: only off and on helps */ };

/* Every round. *who: who may hang, pid 0: nobody. hangs: for so many rounds its main thread has not run and it is to end: 0: nobody has asked. dead: for
 * so many rounds not one of its threads has run, 0: that is no reason either. wakes: so long it has after each step. Each step comes once */
static inline int fpvos_unhang_step(fpvos_hang *h, const fpvos_who *who, int hangs, int dead, int wakes) {
    fpvos_stat s;
    unsigned long long ran = 0, all = 0;
    if (!fpvos_who_is(who, &s)) { *h = (fpvos_hang){ 0 }; return FPVOS_UNHANG_NOT; }
    if (who->pid != h->who.pid || who->start != h->who.start) *h = (fpvos_hang){ .who = *who };
    if (fpvos_thread_ran(who->pid, who->pid, &ran) != 0) h->still = 0;
    else h->still = ran == h->main ? h->still + 1 : 0;
    if (dead && fpvos_all_ran(who->pid, &all) == 0) h->dead = all == h->all ? h->dead + 1 : 0;
    else h->dead = 0;
    h->main = ran;
    h->all = all;
    h->since++;
    const int is = (hangs && h->still >= hangs) || (dead && h->dead >= dead);
    if (h->told ? h->since < wakes || !(hangs || dead) : !is) return FPVOS_UNHANG_NOT;
    if (h->told == FPVOS_UNHANG_STAYS) return FPVOS_UNHANG_NOT;
    if (h->told == FPVOS_UNHANG_ASKED && ran != h->asleep) { /* it woke up, and ends by itself. If it hangs once more: from the beginning */
        h->told = h->still = h->dead = 0;
        return FPVOS_UNHANG_NOT;
    }
    if (h->told < FPVOS_UNHANG_KILLED) (void)kill((pid_t)who->pid, h->told ? SIGKILL : SIGTERM);
    h->asleep = ran;
    h->since = 0;
    return ++h->told;
}

#endif
