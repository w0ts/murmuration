/*
 * tg_life.h: is a program of ours hung, or only slow? The program counts in a record that lies in RAM
 * (behind a popup's pixels, tg_popup.h; Home's own file while it is hidden), another one looks.
 *
 *  - The record is read with pread, never mapped by the one who looks: the file may be emptied meanwhile.
 *  - The one who looks adds up its own rounds, each for LIFE_ROUND_MS at most: when the whole goggles
 *    stand still, no time passes.
 *  - Without a count for LIFE_QUIET_MS (or the time the program has promised) /proc decides: waiting for
 *    the storage (D), or ready to run (R) and hardly any processor time since: slow, it gets LIFE_SLOW_MS.
 *    Asleep, halted, or running all the time: hung.
 *  - The count is two in one: its low half is the thread that draws and takes the buttons (life_beat), its high half a second
 *    thread that waits for nothing (life_aside). That one goes on for the first while the first may be only slow: LIFE_STILL_MS, and
 *    longer while the storage or its turn is what it waits for. It never hides a hang: life_ended.
 *
 * Header-only so a host test can drive it. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef TG_LIFE_H
#define TG_LIFE_H

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "tg_status.h"

#define TG_LIFE_MAGIC    0x3146494cu    /* "LIF1" */
#define LIFE_ROUND_MS    60
#define LIFE_LOOK_MS     500            /* so long without a count: its processor time is noted */
#define LIFE_QUIET_MS    1500
#define LIFE_SLOW_MS     5000
#define LIFE_PROMISE_MS  10000          /* no promise counts for longer */
#define LIFE_ASIDE_MS    250            /* the second thread's round */
#define LIFE_STILL_MS    3500           /* with LIFE_QUIET_MS: LIFE_SLOW_MS */
#define LIFE_DRAWN       0xffffu        /* the first thread's half of the count */
#define LIFE_CPU_MS      800            /* so much processor time since LIFE_LOOK_MS, and still no count: in a circle */

/* how. Behind a popup: hung, it goes; or the program is ended and Home started again, hidden.
 * In Home's own file: it has closed as it should; or it runs, and its page cannot be opened */
enum { TG_LIFE_HIDE, TG_LIFE_END, TG_LIFE_DONE, TG_LIFE_BLIND };

typedef struct {
    uint32_t magic, beat;
    uint64_t start;                     /* field 22 of /proc/<pid>/stat: not a later process with this number */
    int32_t pid;
    uint32_t promise_ms, how, spare;
} tg_life;

typedef struct { char state; unsigned long long start; long cpu_ms; } life_proc;

/* /proc/<pid>/stat; 0, or -1: not readable or not understood */
static inline int life_parse(const char *stat, long hz, life_proc *p) {
    const char *s = strrchr(stat, ')');
    unsigned long user, sys;
    unsigned long long start;
    char state;
    if (!s || hz <= 0 || sscanf(s + 1, " %c %*d %*d %*d %*d %*d %*u %*u %*u %*u %*u %lu %lu %*d %*d %*d %*d %*d %*d %llu", &state, &user, &sys, &start) != 4) return -1;
    *p = (life_proc){ state, start, (long)((user + sys) * 1000 / (unsigned long)hz) };
    return 0;
}

static inline int life_stat_read(const char *path, life_proc *p) {
    char text[512];
    return tg_status_read(path, text, sizeof text) < 0 ? -1 : life_parse(text, sysconf(_SC_CLK_TCK), p);
}

static inline int life_proc_read(long pid, life_proc *p) {
    char path[48];
    snprintf(path, sizeof path, "/proc/%ld/stat", pid);
    return life_stat_read(path, p);
}

/* The program's side */
static inline void life_begin(tg_life *l) {
    life_proc p;
    const int known = life_proc_read((long)getpid(), &p) == 0;
    *l = (tg_life){ .beat = 1, .start = known ? p.start : 0, .pid = (int32_t)getpid() };
    __atomic_store_n(&l->magic, known ? TG_LIFE_MAGIC : 0, __ATOMIC_RELEASE);      /* unknown: nobody looks */
}

static inline void life_beat(tg_life *l) { if (l) __atomic_add_fetch(&l->beat, 1, __ATOMIC_RELAXED); }

static inline void life_promise(tg_life *l, int ms) {
    if (!l) return;
    __atomic_store_n(&l->promise_ms, ms > 0 ? (uint32_t)ms : 0, __ATOMIC_RELAXED);
    life_beat(l);
}

/* The second thread, every LIFE_ASIDE_MS. first: what /proc says of the thread that draws, NULL: nothing. 1: it counted for it */
typedef struct { uint32_t drawn; int64_t at; long quiet_ms, cpu_ms; } life_first;

static inline int life_aside(tg_life *l, life_first *f, const life_proc *first, int64_t now) {
    const uint32_t drawn = __atomic_load_n(&l->beat, __ATOMIC_RELAXED) & LIFE_DRAWN;
    const int64_t gone = now - f->at;
    const long step = gone < 0 ? 0 : gone > 2 * LIFE_ASIDE_MS ? 2 * LIFE_ASIDE_MS : (long)gone;
    const int waits = first && (first->state == 'D' || (first->state == 'R' && first->cpu_ms - f->cpu_ms < step / 2));
    f->quiet_ms = drawn != f->drawn ? 0 : f->quiet_ms + step;
    f->drawn = drawn;
    f->at = now;
    if (first) f->cpu_ms = first->cpu_ms;
    if (f->quiet_ms >= LIFE_STILL_MS && !waits) return 0;
    __atomic_add_fetch(&l->beat, LIFE_DRAWN + 1, __ATOMIC_RELAXED);
    return 1;
}

/* The other side */
typedef struct { tg_life last; int64_t at; long quiet_ms, cpu_ms; int noted; } life_watch;

static inline int life_at(int fd, off_t at, tg_life *l) {
    return pread(fd, l, sizeof *l, at) == (ssize_t)sizeof *l && l->magic == TG_LIFE_MAGIC && l->pid > 1 && l->start ? 0 : -1;
}

/* A round: how long it has been quiet. A count, or another program, starts again */
static inline long life_round(life_watch *w, const tg_life *l, int64_t now) {
    const int same = w->last.magic == l->magic && w->last.pid == l->pid && w->last.start == l->start && w->last.beat == l->beat && w->last.promise_ms == l->promise_ms;
    const int64_t gone = now - w->at;
    if (!same) *w = (life_watch){ .last = *l };
    else w->quiet_ms += gone < 0 ? 0 : gone > LIFE_ROUND_MS ? LIFE_ROUND_MS : (long)gone;
    w->at = now;
    return w->quiet_ms;
}

/* p: NULL when /proc cannot be read. 1: hung */
static inline int life_hung(life_watch *w, const life_proc *p) {
    const long promised = w->last.promise_ms > LIFE_PROMISE_MS ? LIFE_PROMISE_MS : (long)w->last.promise_ms;
    if (p && !w->noted) { w->noted = 1; w->cpu_ms = p->cpu_ms; }
    if (w->quiet_ms < LIFE_QUIET_MS || w->quiet_ms < promised) return 0;
    if (w->quiet_ms >= LIFE_SLOW_MS) return 1;
    return p && p->state != 'D' && !(p->state == 'R' && p->cpu_ms - w->cpu_ms < LIFE_CPU_MS);
}

/* Both, with the real /proc. 1: hung; 0: not, or it is gone */
static inline int life_look(life_watch *w, const tg_life *l, int64_t now) {
    life_proc p;
    if (life_round(w, l, now) < LIFE_LOOK_MS) return 0;
    const int known = life_proc_read(l->pid, &p) == 0;
    if (known && p.start != l->start) return 0;
    return life_hung(w, known ? &p : NULL);
}

/* A page of ours may be ended. all: a watch of the whole count; drawn: one of the drawing thread's half. A program without a second
 * thread has both the same. Not before LIFE_SLOW_MS or what it promised, and a second thread that goes on is believed only until
 * LIFE_PROMISE_MS */
static inline tg_life life_drawn(tg_life l) { l.beat &= LIFE_DRAWN; return l; }

static inline int life_ended(const life_watch *all, const life_watch *drawn) {
    const long promised = drawn->last.promise_ms > LIFE_PROMISE_MS ? LIFE_PROMISE_MS : (long)drawn->last.promise_ms;
    if (drawn->quiet_ms < LIFE_SLOW_MS || drawn->quiet_ms < promised) return 0;
    return all->quiet_ms >= LIFE_QUIET_MS || drawn->quiet_ms >= LIFE_PROMISE_MS;
}

/* It waits for nothing that comes by itself: asleep or halted in every round for LIFE_LOOK_MS, and silent for LIFE_QUIET_MS and longer
 * than it promised. One that waits for the storage or for its turn is not. p: NULL, nothing is known; asleep_ms: the caller's, 0 at first */
static inline int life_asleep(const life_watch *drawn, const life_proc *p, long round_ms, long *asleep_ms) {
    const long promised = drawn->last.promise_ms > LIFE_PROMISE_MS ? LIFE_PROMISE_MS : (long)drawn->last.promise_ms;
    const int still = p && p->start == drawn->last.start && (p->state == 'S' || p->state == 'T' || p->state == 't');
    *asleep_ms = !still || !drawn->quiet_ms ? 0 : *asleep_ms + (round_ms < 0 ? 0 : round_ms > LIFE_ROUND_MS ? LIFE_ROUND_MS : round_ms);
    return *asleep_ms >= LIFE_LOOK_MS && drawn->quiet_ms >= LIFE_QUIET_MS && drawn->quiet_ms >= promised;
}

/* The same process still, and not only its remains */
static inline int life_there(const tg_life *l) {
    life_proc p;
    return life_proc_read(l->pid, &p) == 0 && p.start == l->start && p.state != 'Z' && p.state != 'X';
}

#endif
