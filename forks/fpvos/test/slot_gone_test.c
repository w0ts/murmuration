/*
 * slot_gone_test: the join's queue uses a slot's place again as soon as fpvos_rx_push_slot_at has returned, while the workers
 * still demodulate what came in it. Here the slot's memory is gone then, and every burst waits before a worker looks at it:
 * -fsanitize=address tells who still reads the slot, and what comes out must be the same as with the slots left alone.
 * All kinds of slot, and the receiver's own tests. -DKEPT=1 is a receiver that keeps a pointer: the test must then fail.
 *
 *   cc -std=gnu11 -g -O1 -fsanitize=address -pthread -Iinclude -Iservice -Igen -o /tmp/t test/slot_gone_test.c \
 *      $(ls service/ar8030_*.c) service/open8030_mac.c -lm && /tmp/t          (and the same with thread instead of address)
 *   -DFIXES: with fpvos_video_fixes_test.c instead of ar8030_dsp_rx_test.c
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define _GNU_SOURCE
#include <pthread.h>
#include <unistd.h>

static pthread_t g_feeder;              /* who pushes the slots */
static int g_slow;                      /* times a worker waited; atomic */
/* A worker takes a burst, lets go of the lock and then looks at it: it waits just there */
static int slow_unlock(pthread_mutex_t *m) {
    const int r = pthread_mutex_unlock(m);
    if (!pthread_equal(pthread_self(), g_feeder)) usleep(3000), __atomic_fetch_add(&g_slow, 1, __ATOMIC_RELAXED);
    return r;
}
#define pthread_mutex_unlock slow_unlock
#include "../service/fpvos_rx.c"
#undef pthread_mutex_unlock
#undef NDEBUG
#include <assert.h>

static int g_alone;                     /* 1: the slots are left alone */
static uint8_t *g_left[512];
static int g_left_n;
static int push_gone_at(fpvos_rx *rx, const uint8_t *slot, int64_t now_ns) {
    uint8_t *at = malloc(S2_FIQ_SLOT_BYTES);
    assert(at);
    memcpy(at, slot, S2_FIQ_SLOT_BYTES);
#if KEPT
    static const uint8_t *kept;
    static volatile uint8_t late;
    if (kept) late = kept[4096];
    kept = at;
#endif
    const int r = fpvos_rx_push_slot_at(rx, at, now_ns);
    if (g_alone) {
        assert(g_left_n < 512);
        g_left[g_left_n++] = at;
        return r;
    }
    memset(at, 0xa5, S2_FIQ_SLOT_BYTES);
    free(at);
    return r;
}
static int push_gone(fpvos_rx *rx, const uint8_t *slot) { return push_gone_at(rx, slot, fpvos_rx_host_ns()); }
static fpvos_rx *create_busy(const fpvos_rx_config *cfg) {
    fpvos_rx_config c = *cfg;
    c.workers = 3;                      /* as the join */
    return fpvos_rx_create(&c);
}

/* ---- every kind of slot, with anything in it ---- */
static uint32_t g_r;
static uint32_t rn(void) { g_r ^= g_r << 13; g_r ^= g_r >> 17; g_r ^= g_r << 5; return g_r; }
static void w32(uint8_t *p, uint32_t v) { memcpy(p, &v, 4u); }
static uint64_t g_sum;
static void sum(const void *p, size_t n) { for (size_t i = 0; i < n; i++) g_sum = (g_sum ^ ((const uint8_t *)p)[i]) * 1099511628211ull; }
static void any_burst(const fpvos_rx_burst_info *b, void *ctx) {
    (void)ctx;
    sum(&b->seq, sizeof b->seq); sum(&b->onset_tick64, sizeof b->onset_tick64); sum(&b->pcoh, sizeof b->pcoh); sum(&b->mcs, sizeof b->mcs);
}

typedef struct { uint64_t sum, jobs, bins, words, wide; int slow; } any_t;
static any_t any(int alone) {
    static uint8_t slot[S2_FIQ_SLOT_BYTES];
    static const uint32_t k_kind[] = { S2_FIQ_PAYLOAD_BYTES, S2_FIQ_RAW2_BYTES, S2_FIQ_DDC_BYTES, S2_FIQ_BINS_BYTES, S2_FIQ_WORDS_BYTES, S2_FIQ_BURST_BYTES };
    const fpvos_rx_config cfg = { .on_burst = any_burst };
    any_t out = { 0 };
    fpvos_rx *rx = create_busy(&cfg);
    assert(rx && rx->n_workers == 3);
    g_r = 77u; g_sum = 14695981039346656037ull; g_alone = alone;
    const int slow = __atomic_load_n(&g_slow, __ATOMIC_RELAXED);
    uint32_t seq = 0u;
    for (int turn = 0; turn < 2; turn++) for (size_t kind = 0; kind < sizeof k_kind / sizeof *k_kind; kind++) for (int i = 0; i < 40; i++) {
        const uint32_t bytes = k_kind[kind];
        for (size_t k = 0; k < sizeof slot; k += 4u) w32(slot + k, bytes == S2_FIQ_BURST_BYTES ? rn() : rn() & 0x03ff03ffu);
        seq++;
        w32(slot, seq); w32(slot + 4, S2_FIQ_MAGIC); w32(slot + 8, seq); w32(slot + 12, ar8030_ticks_to_bb28((int64_t)seq * 122880));
        w32(slot + 20, seq & 3u); w32(slot + 28, bytes); w32(slot + S2_FIQ_SLOT_BYTES - 4u, seq);
        if (bytes == S2_FIQ_BINS_BYTES || bytes == S2_FIQ_WORDS_BYTES) {        /* a burst in three slots */
            static const uint8_t k_first[3] = { 0, 9, 18 };
            uint8_t *step = slot + (bytes == S2_FIQ_BINS_BYTES ? S2_FIQ_BINS_OFF : S2_FIQ_WORDS_OFF);
            w32(step, 40u); w32(step + 4, k_first[i % 3] | 9u << 8 | (uint32_t)(i / 3 + 1) << 16); w32(step + 8, 0u);
        } else if (bytes == S2_FIQ_BURST_BYTES) {
            uint8_t *head = slot + 64 + 4 * FPVOS_BURST_HEAD;
            const uint32_t rate = 1u + (uint32_t)(i / 2) % FPVOS_BURST_RATES;
            w32(slot + 36, 0u);
            w32(head + 4 * FPVOS_BURST_H_RATE, rate); w32(head + 4 * FPVOS_BURST_H_HALF, (uint32_t)i & 1u);
            w32(head + 4 * FPVOS_BURST_H_PAIRS, fpvos_burst_pairs(rate, 1u));
        }
        if (bytes != S2_FIQ_BURST_BYTES && !rx->gate_on) {      /* the workers' way: on a rhythm */
            jobs_reap(rx, 0u);
            rx->rhythm.locked = 1; rx->rhythm.initialized = 1; rx->rhythm.cycle_ticks = 5633.95 * AR8030_S2_TICKS_PER_US;
            rx->gate_on = 1; rx->gate_open = 0; rx->gate_miss = 0u; rx->gate_next = (int64_t)seq * 122880;
        }
        assert(push_gone_at(rx, slot, (int64_t)seq * 1000000) == 0);
    }
    fpvos_rx_flush(rx);
    fpvos_rx_stats st;
    fpvos_rx_get_stats(rx, &st);
    sum(&st.bursts_detected, sizeof st.bursts_detected); sum(&st.coded_bad, sizeof st.coded_bad); sum(&st.peak_iq, sizeof st.peak_iq);
    sum(&st.passes, sizeof st.passes);
    sum(rx->wide_data, sizeof rx->wide_data);
    for (unsigned j = 0; j < FPVOS_JOBS; j++) sum(rx->jobs[j].bins, (size_t)AR8030_DL_SYMBOLS * AR8030_FFT_5M * sizeof *rx->jobs[j].bins);
    out = (any_t){ .sum = g_sum, .bins = st.slots_bins, .words = st.slots_words, .wide = st.halves_wide, .slow = __atomic_load_n(&g_slow, __ATOMIC_RELAXED) - slow,
                   .jobs = rx->job_head };
    fpvos_rx_destroy(rx);
    while (g_left_n) free(g_left[--g_left_n]);
    g_alone = 0;
    return out;
}

/* ---- the receiver's own tests, with real bursts, the same way ---- */
#define fpvos_rx_push_slot push_gone
#define fpvos_rx_create create_busy
#define main own_tests
#ifdef FIXES
#include "fpvos_video_fixes_test.c"
#else
#include "ar8030_dsp_rx_test.c"
#endif
#undef main

int main(void) {
    g_feeder = pthread_self();
    const any_t a = any(1), b = any(0);
    printf("slot_gone_test: %llu jobs for the workers, %d waited, %llu slots of bins, %llu of words, %llu halves of a wide link\n",
           (unsigned long long)b.jobs, b.slow, (unsigned long long)b.bins, (unsigned long long)b.words, (unsigned long long)b.wide);
    assert(b.jobs > 10u && b.slow > 40 && b.bins == 160u && b.words == 80u && b.wide > 60u);
    assert(a.sum == b.sum && a.jobs == b.jobs);
    return own_tests();
}
