/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * radio_hung.h: does the program that a receiver wrote down (leftover.h) hang? For the part of the receiver in DJI's UI, which
 * then ends it: it holds the receiver's lock, and nobody else would. The same file in Raven and fpvOS.
 *
 * The sign is that its main thread has not run at all: a loop that waits a few ms for something runs hundreds of times a second,
 * one that is stopped or stuck in a driver never. Not a file it writes: with a full storage that stands still too. Counted in
 * rounds and not in time: when the goggles as a whole stand still for a moment, that is one round.
 */
#ifndef RADIO_HUNG_H
#define RADIO_HUNG_H

#include "leftover.h"

typedef struct { long pid; unsigned long long runs; int rounds; } radio_hung;

/* The program written down at `path`, if it still runs, or 0 */
static inline long radio_noted(const char *path) {
    char b[500], boot[64];
    leftover_t l = { .pid = 0 };
    if (leftover_read(path, b, sizeof b) <= 0) return 0;
    leftover_boot(boot, sizeof boot);
    if (sscanf(b, "%63[^\n]\n%ld %llu\n%299[^\n]", l.boot, &l.pid, &l.start, l.exe) != 4 || strcmp(l.boot, boot) || l.pid <= 1 || !l.start) return 0;
    return leftover_is(&l) ? l.pid : 0;
}

/* Every round. For how many rounds its main thread has not run */
static inline int radio_hung_rounds(radio_hung *h, long pid) {
    char p[64], b[4096];
    unsigned long long own = 0, taken = 0;
    snprintf(p, sizeof p, "/proc/%ld/task/%ld/status", pid, pid);
    const char *v = pid > 0 && leftover_read(p, b, sizeof b) > 0 ? strstr(b, "\nvoluntary_ctxt_switches:") : NULL;
    const char *n = v ? strstr(b, "\nnonvoluntary_ctxt_switches:") : NULL;
    if (!n || sscanf(v, " voluntary_ctxt_switches: %llu", &own) != 1 || sscanf(n, " nonvoluntary_ctxt_switches: %llu", &taken) != 1) {
        *h = (radio_hung){ .pid = 0 };
        return 0;
    }
    if (pid != h->pid || own + taken != h->runs) *h = (radio_hung){ .pid = pid, .runs = own + taken };
    else h->rounds++;
    return h->rounds;
}

/* Its parent is another program: the one that started it is gone */
static inline int radio_orphan(long pid) {
    char p[64], b[1024], mine[300], parents[300];
    long parent = 0;
    snprintf(p, sizeof p, "/proc/%ld/stat", pid);
    if (leftover_read(p, b, sizeof b) <= 0) return 0;
    const char *s = strrchr(b, ')');
    if (!s || sscanf(s + 1, " %*c %ld", &parent) != 1 || leftover_exe(pid, mine, sizeof mine) != 0) return 0;
    return leftover_exe(parent, parents, sizeof parents) != 0 || strcmp(mine, parents) != 0;
}

#endif
