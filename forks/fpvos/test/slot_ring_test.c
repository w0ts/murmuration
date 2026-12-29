/*
 * slot_ring_test: the join's queue of slots becomes shorter while slots come and go: none is lost, mixed up or written into
 * memory that is gone, and the memory is given back. -DKEEP=1 is the queue as it was: the test must then fail.
 *
 *   cc -std=gnu11 -Wall -Wextra -pthread -Iservice -o /tmp/t test/slot_ring_test.c && /tmp/t
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <pthread.h>
#include <stdio.h>
#include <string.h>

#include "slot_ring.h"

enum { ALL = 256, LIVE = 64, BYTES = 65536, SLOTS = 20000 };

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

/* as in fpvos_join.c: join_enqueue, join_rx_worker, join_rxq_live */
static slot_ring g_ring;
static uint32_t g_head, g_tail;
static int g_live, g_done;
static long g_back = -2;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cv = PTHREAD_COND_INITIALIZER;

static void live(void) {
    pthread_mutex_lock(&g_mu);
#ifdef KEEP
    const int now = 0;
#else
    const int now = g_live && slot_ring_shrink(&g_ring, g_head, g_tail, LIVE);
#endif
    pthread_mutex_unlock(&g_mu);
    if (now) g_back = slot_ring_give_back(&g_ring);
}

static void *worker(void *arg) {
    uint32_t want = 0;
    int *bad = arg;
    for (;;) {
        pthread_mutex_lock(&g_mu);
        while (g_head == g_tail && !g_done) pthread_cond_wait(&g_cv, &g_mu);
        if (g_head == g_tail) { pthread_mutex_unlock(&g_mu); return NULL; }
        const uint8_t *s = slot_ring_at(&g_ring, g_tail);
        pthread_mutex_unlock(&g_mu);
        uint32_t first, last;
        memcpy(&first, s, 4);
        if (want % 50 == 0) usleep(300);                /* a slow one: some wait */
        memcpy(&last, s + BYTES - 4, 4);
        if (first != want || last != want) ++*bad;
        want++;
        pthread_mutex_lock(&g_mu);
        g_tail++;
        const int late = g_live && g_ring.slots != LIVE;
        pthread_mutex_unlock(&g_mu);
        if (late) live();
    }
}

static void put(uint32_t i) {
    for (;;) {
        pthread_mutex_lock(&g_mu);
        if (g_head - g_tail < (uint32_t)(g_live ? LIVE : ALL)) break;
        pthread_mutex_unlock(&g_mu);
        usleep(100);
    }
    slot_ring_restart(&g_ring, g_head, g_tail);
    uint8_t *d = slot_ring_at(&g_ring, g_head);
    memcpy(d, &i, 4);
    memcpy(d + BYTES - 4, &i, 4);
    g_head++;
    pthread_cond_signal(&g_cv);
    pthread_mutex_unlock(&g_mu);
}

static void while_it_runs(void) {
    pthread_t t;
    int bad = 0;
    CHECK(slot_ring_open(&g_ring, ALL, BYTES) == 0);
    memset(g_ring.mem, 1, (size_t)ALL * BYTES);         /* as raw slots leave it */
    CHECK(pthread_create(&t, NULL, worker, &bad) == 0);
    for (uint32_t i = 0; i < SLOTS; i++) {
        if (i == SLOTS / 4) { pthread_mutex_lock(&g_mu); g_live = 1; pthread_mutex_unlock(&g_mu); live(); }
        put(i);
    }
    pthread_mutex_lock(&g_mu);
    g_done = 1;
    pthread_cond_signal(&g_cv);
    pthread_mutex_unlock(&g_mu);
    pthread_join(t, NULL);
    printf("%ld KB given back\n", g_back);
    CHECK(bad == 0 && g_tail == SLOTS);
    CHECK(g_ring.slots == LIVE && g_ring.mapped == LIVE);
    CHECK(g_back == (long)(ALL - LIVE) * BYTES / 1024);
    slot_ring_close(&g_ring);
}

static void rules(void) {
    slot_ring r;
    CHECK(slot_ring_open(&r, ALL, BYTES) == 0);
    CHECK(!slot_ring_shrink(&r, 301, 300, LIVE) && r.slots == ALL);         /* one waits, or is being read */
    CHECK(slot_ring_shrink(&r, 301, 301, LIVE) && r.slots == LIVE && r.mapped == ALL);
    CHECK(!slot_ring_shrink(&r, 301, 301, LIVE));                           /* once */
    CHECK(slot_ring_at(&r, 301) == r.mem + 301 % LIVE * BYTES);
    slot_ring_restart(&r, 302, 301);                                        /* one waits, or is being read: nothing moves */
    CHECK(slot_ring_at(&r, 301) == r.mem + 301 % LIVE * BYTES);
    slot_ring_restart(&r, 302, 302);
    CHECK(slot_ring_at(&r, 302) == r.mem && slot_ring_at(&r, 303) == r.mem + BYTES);
    slot_ring_restart(&r, UINT32_MAX, UINT32_MAX);                          /* the counts begin again at 0: the places go on */
    CHECK(slot_ring_at(&r, UINT32_MAX) == r.mem && slot_ring_at(&r, 0) == r.mem + BYTES);
    CHECK(slot_ring_give_back(&r) == 0 && r.mapped == LIVE);                /* never written: nothing to win */
    slot_ring_close(&r);
    slot_ring_close(&r);
}

/* One that keeps up writes the same place again and again */
static void keeps_up(void) {
    slot_ring r;
    uint32_t at = 0;
    CHECK(slot_ring_open(&r, LIVE, BYTES) == 0);
    for (; at < 1000; at++) { slot_ring_restart(&r, at, at); slot_ring_at(&r, at)[0] = 1; }
    unsigned written = 0;
    for (uint32_t i = 0; i < LIVE; i++) written += r.mem[(size_t)i * BYTES];
    CHECK(written == 1);
    slot_ring_close(&r);
}

int main(void) {
    rules();
    keeps_up();
    while_it_runs();
    printf("slot_ring: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
