/*
 * fpvos_probe.c — the one that listens for the paired air unit (fpvos_probe.h).
 *
 * It takes the way of join's first stage: load, tune, samples, demodulator. Nothing here may transmit, or get ready to: only
 * receiving calls of the loader are used, which test/fpvos_probe_symbols.sh checks.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "fpvos_probe.h"

#include <pthread.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_channels.h"
#include "fpvos_ground.h"
#include "fpvos_rx.h"
#include "fpvos_session.h"
#include "fpvos_view_internal.h"

#define QUEUE_SLOTS 256u    /* 1 ms each: a whole block waits in it */
#define BLOCK_SLOTS 200u
#define ANTENNAS    (1u | S2_STREAM_F_RING | S2_STREAM_F_QUAD)  /* as join's */
#define RX_WORKERS  3
#define RX_NICE     (-15)
#define ALARM_S     60      /* nobody watches us any more and we hang: the preload puts the radio back */

typedef struct {
    pthread_mutex_t mu;     /* the queue */
    pthread_cond_t cv;
    uint8_t *slots;
    int64_t ns[QUEUE_SLOTS];
    unsigned head, tail, dropped;
    int done;
    fpvos_rx *rx;
    pthread_mutex_t ear_mu;
    fpvos_probe_ear ear;
    volatile int enough;    /* recognised, or told to stop, or the time is over: ends the stream */
    int64_t until;
} probe;

static int64_t mono_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

/* The address the air unit knows: from the pairing, else the one of these goggles (as join). 0, or -1 */
static int ground_load(const char *assets, uint8_t ground[4]) {
    char path[400], line[4096];
    unsigned v[4];
    snprintf(path, sizeof path, "%s/pair", assets);
    FILE *f = fopen(path, "re");
    int have = 0;
    while (f && fgets(line, sizeof line, f)) {
        if (sscanf(line, "ground %2x%2x%2x%2x", &v[0], &v[1], &v[2], &v[3]) != 4) continue;
        for (int i = 0; i < 4; i++) ground[i] = (uint8_t)v[i];
        have = 1;
    }
    if (f) fclose(f);
    if (have) return 0;
    f = fopen(TG_FPVOS_GROUND_SERIAL_FILE, "re");
    have = f && fgets(line, sizeof line, f) && fpvos_ground_from_cmdline(line, TG_FPVOS_GROUND_SERIAL_KEY, ground) == 0;
    if (f) fclose(f);
    return have ? 0 : -1;
}

static void on_mac(const open8030_mac_packet *pkt, void *ctx) {
    probe *p = ctx;
    pthread_mutex_lock(&p->ear_mu);
    if (fpvos_probe_heard(&p->ear, pkt, mono_ms())) p->enough = 1;
    pthread_mutex_unlock(&p->ear_mu);
}

static int on_slot(const uint8_t *slot, void *ctx) {
    probe *p = ctx;
    if (g_stop || mono_ms() >= p->until) p->enough = 1;
    pthread_mutex_lock(&p->mu);
    if (p->head - p->tail >= QUEUE_SLOTS) p->dropped++;
    else {
        s2_fiq_slot_copy(p->slots + (size_t)(p->head % QUEUE_SLOTS) * S2_FIQ_SLOT_BYTES, slot);
        p->ns[p->head++ % QUEUE_SLOTS] = fpvos_rx_host_ns();
        pthread_cond_signal(&p->cv);
    }
    pthread_mutex_unlock(&p->mu);
    return p->enough;
}

static void *demodulate(void *arg) {
    probe *p = arg;
    (void)setpriority(PRIO_PROCESS, 0, RX_NICE);
    for (;;) {
        pthread_mutex_lock(&p->mu);
        while (p->head == p->tail && !p->done) pthread_cond_wait(&p->cv, &p->mu);
        const int end = p->done;
        const unsigned at = p->tail % QUEUE_SLOTS;
        pthread_mutex_unlock(&p->mu);
        if (end) return NULL;
        (void)fpvos_rx_push_slot_at(p->rx, p->slots + (size_t)at * S2_FIQ_SLOT_BYTES, p->ns[at]);
        pthread_mutex_lock(&p->mu);
        p->tail++;
        pthread_mutex_unlock(&p->mu);
    }
}

static int queue_empty(probe *p) {
    pthread_mutex_lock(&p->mu);
    const int empty = p->head == p->tail;
    pthread_mutex_unlock(&p->mu);
    return empty;
}

/* The radio is loaded. ms of samples, or -1: the radio does not work */
static int listen_in(probe *p, int mhz) {
    s2_rx_stats st;
    int ms = 0, bad = 0;
    pthread_t t;
    memset(&st, 0, sizeof st);
    if (s2_bridge_tune_5g((uint32_t)mhz, 0x104u, &st, 5000) != 0) return -1;
    if (fpvos_dsp_image_load() != 0) printf("probe: without the DSP's image\n"); /* samples come without it too */
    const fpvos_rx_config cfg = { .workers = RX_WORKERS, .worker_nice = RX_NICE, .on_mac = on_mac, .cb_ctx = p };
    p->slots = malloc((size_t)QUEUE_SLOTS * S2_FIQ_SLOT_BYTES);
    p->rx = p->slots ? fpvos_rx_create(&cfg) : NULL;
    if (!p->rx || pthread_create(&t, NULL, demodulate, p) != 0) return -1;
    const int64_t most = mono_ms() + FPVOS_PROBE_LISTEN_MS;
    if (most < p->until) p->until = most;
    while (!p->enough && !g_stop && !bad && mono_ms() < p->until) {
        uint32_t got = 0;
        const int r = s2_bridge_stream_fiq_cb(ANTENNAS, BLOCK_SLOTS, on_slot, p, &g_stop, &got, 2000);
        ms += (int)got;
        bad = r != 0 && !p->enough && !g_stop;
        while (!queue_empty(p) && !p->enough && !g_stop && mono_ms() < p->until) usleep(1000);
    }
    pthread_mutex_lock(&p->mu);
    p->done = 1;
    pthread_cond_signal(&p->cv);
    pthread_mutex_unlock(&p->mu);
    pthread_join(t, NULL);
    return bad ? -1 : ms;
}

static int verdict(const fpvos_probe_ear *ear, int ms) {
    if (ear->packets >= FPVOS_PROBE_PACKETS) return FPVOS_PROBE_OK;
    if (g_stop) return FPVOS_PROBE_STOPPED;
    return ms <= 0 ? FPVOS_PROBE_FAILED : FPVOS_PROBE_NOTHING;
}

/* *tried: from here on the radio may be ours. Refused or stopped before that, nothing is touched */
static int radio_load(int *tried) {
    size_t ap_len = 0, l1c_len = 0;
    uint8_t *ap = fpvos_load_ap_image(&ap_len), *l1c = fpvos_load_l1c_image(&l1c_len);
    const s2_load_plan plan = { .ap = ap, .ap_len = ap_len, .l1c = l1c, .l1c_len = l1c_len };
    const char *why = fpvos_look_refused(); /* again, at the last moment */
    if (why) printf("probe: not now: %s\n", why);
    *tried = ap && l1c && !why && !g_stop;
    const int ok = *tried && fpvos_radio_load(&plan, &g_stop) == 0;
    free(ap);
    free(l1c);
    return ok ? 0 : -1;
}

int cmd_probe(int argc, char **argv) {
    static probe p = { .mu = PTHREAD_MUTEX_INITIALIZER, .cv = PTHREAD_COND_INITIALIZER, .ear_mu = PTHREAD_MUTEX_INITIALIZER };
    const char *assets = NULL;
    int channel = -1;
    unsigned seq = 0;
    p.until = mono_ms() + FPVOS_PROBE_SPAN_MS;
    for (int i = 3; i < argc; i++) {
        if (!strncmp(argv[i], "--assets=", 9)) assets = argv[i] + 9;
        else if (!strncmp(argv[i], "--channel=", 10)) channel = atoi(argv[i] + 10);
        else if (!strncmp(argv[i], "--seq=", 6)) seq = (unsigned)strtoul(argv[i] + 6, NULL, 10);
    }
    const int row = fpvos_ch_row(channel);
    if (!assets || row < 0) { fprintf(stderr, "usage: fpvos_view probe --session --assets=DIR --channel=N --seq=N\n"); return 2; }
    const int mhz = FPVOS_CH[row].mhz;
    alarm(ALARM_S);
    if (ground_load(assets, p.ear.ground) != 0) { printf("probe: no address\n"); return 1; }

    int tried = 0;
    const int loaded = radio_load(&tried) == 0, ms = loaded ? listen_in(&p, mhz) : -1;
    pthread_mutex_lock(&p.ear_mu); /* the demodulator's own threads may still be at it */
    const fpvos_probe_ear ear = p.ear;
    pthread_mutex_unlock(&p.ear_mu);
    const int end = verdict(&ear, ms);
    /* Said before the radio is given back; the home screen reads it once the lock is free. No address of ours in the log */
    if (fpvos_look_answer(seq, end, &ear, channel, mhz, mono_ms(), ms > 0 ? ms : 0) != 0) printf("probe: the answer cannot be written\n");
    printf("probe: CH %d, %d ms, %d packets of ours, %d of others, %u slots dropped\n", channel, ms, ear.packets, ear.foreign, p.dropped);
    const int back = !tried || !fpvos_radio_taken() || fpvos_radio_stock() == 0;
    return back && end != FPVOS_PROBE_FAILED ? 0 : 1;
}
