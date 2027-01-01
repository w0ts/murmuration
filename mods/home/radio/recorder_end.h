/*
 * recorder_end.h: a receiver's picture is about to go. Its recording is ended first, and DJI's recorder gets a moment to close the file:
 * the picture and the panel change right after, and with them what the recorder takes. Not longer than RECORDER_END_MS, whoever
 * wants to go is not kept by a slow card.
 *
 * With a card that hangs, DJI's recorder may not even come back from the call. So its stop is called on a thread of its own, and only
 * waited for.
 *
 * The same file is in each fork that uses it; the original is the home mod's (mods/home/radio), test/run.sh compares them.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef RADIO_RECORDER_END_H
#define RADIO_RECORDER_END_H

#include <pthread.h>
#include <stdint.h>
#include <time.h>
#include <unistd.h>

#include "tg.h"

#define RECORDER_END_MS 500
#define RECORDER_SLOW_MS 2000           /* a stop that took longer does not tell when the recording ended */
#define RECORDER_KEPT_MS 20000          /* Record, pressed while the receiver starts again: so long it counts */

typedef struct { void (*stop)(void); int runs; } recorder_closer;

static inline int64_t recorder_end_now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static inline int recorder_closes(const recorder_closer *c) { return __atomic_load_n(&c->runs, __ATOMIC_ACQUIRE); }
static inline void *recorder_close_run(void *closer) {
    recorder_closer *c = closer;
    c->stop();
    __atomic_store_n(&c->runs, 0, __ATOMIC_RELEASE);
    return NULL;
}
/* 0: stop() is under way, -1: there is no thread for it */
static inline int recorder_close(recorder_closer *c) {
    pthread_t th;
    if (__atomic_exchange_n(&c->runs, 1, __ATOMIC_ACQ_REL)) return 0;
    if (pthread_create(&th, NULL, recorder_close_run, c) != 0) { __atomic_store_n(&c->runs, 0, __ATOMIC_RELEASE); return -1; }
    pthread_detach(th);
    return 0;
}

/* state: what DJI's recorder says of itself, `idle` once the file is closed. Not asked before the stop has come back */
static inline int recorder_is_closed(const recorder_closer *c, int (*state)(void), int idle) { return !recorder_closes(c) && state() == idle; }
static inline void recorder_end_wait(const tg_host *host, const recorder_closer *c, int (*state)(void), int idle, int ms) {
    const int64_t from = recorder_end_now();
    int64_t took = 0;
    int closed;
    while (!(closed = recorder_is_closed(c, state, idle)) && (took = recorder_end_now() - from) < ms) usleep(10000);
    if (closed) TG_LOG(host, TG_INFO, "recording: closed after %d ms", (int)took);
    else TG_LOG(host, TG_WARN, "recording: not closed after %d ms, the picture goes all the same", (int)took);
}

#endif
