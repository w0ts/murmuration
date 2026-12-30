/*
 * fpvos_probe_test.c — whose air unit was heard, from made-up packets, whole and broken; and cmd_probe() with a stand-in for the
 * radio and the demodulator. Built with a RADIO_ROOT of its own.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <errno.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_home.h"
#include "fpvos_probe.h"
#include "fpvos_rx.h"
#include "fpvos_session.h"
#include "fpvos_view_internal.h"
#include "tg_dji.h"

static const uint8_t OURS[4] = { 0x11, 0x22, 0x33, 0x44 }, THEIRS[4] = { 0x99, 0x88, 0x77, 0x66 }, AIR[4] = { 0xa1, 0xb2, 0xc3, 0xd4 }, AIR2[4] = { 1, 2, 3, 4 };

/* ---- a MAC packet as an air unit sends it ---- */

enum { IDLE = 1, GIVEN = 5, TAKEN = 3, PAIRING = 8 };
typedef struct { uint8_t b[64]; size_t n; } wire;

static void crc8_put(uint8_t *b) {
    uint8_t acc = 0;
    b[2] = 0;
    for (int i = 0; i < b[0]; i++) acc = open8030_crc8_step((uint8_t)(acc ^ b[i]));
    b[2] = acc;
}

static wire packet(const uint8_t air[4], const uint8_t ground[4], int slot) {
    wire w = { .n = 8 + 44 };
    uint8_t *h = w.b, *b = w.b + 8;
    h[0] = OPEN8030_MAC_MAGIC;
    h[6] = 44;
    b[0] = (uint8_t)(slot == GIVEN ? 43 : 37);
    memcpy(b + 8, air, 4);
    b[12] = (uint8_t)slot;
    if (slot == GIVEN) { /* the slot is given to this ground */
        b[28] = 1;
        b[32] = 10;
        b[32] |= 1;
        memcpy(b + 35, ground, 4);
    } else { /* the list of those it serves */
        b[28] = 4;
        b[32] = 1;
        memcpy(b + 33, ground, 4);
    }
    crc8_put(b);
    const uint16_t crc = open8030_crc16(h, 8); /* with zeros in its own place */
    h[2] = (uint8_t)crc;
    h[3] = (uint8_t)(crc >> 8);
    return w;
}

static int hear(fpvos_probe_ear *e, const wire *w, int64_t now) { /* as fpvos_rx.c: a packet that does not parse is never handed out */
    open8030_mac_packet p;
    return open8030_mac_parse(w->b, w->n, &p) == 0 ? fpvos_probe_heard(e, &p, now) : -1;
}

static fpvos_probe_ear ear(void) {
    fpvos_probe_ear e = { 0 };
    memcpy(e.ground, OURS, 4);
    return e;
}

static void recognises(void) {
    const wire idle = packet(AIR, OURS, IDLE), taken = packet(AIR, OURS, TAKEN), given = packet(AIR, OURS, GIVEN), foreign = packet(AIR2, THEIRS, IDLE),
               foreign_given = packet(AIR2, THEIRS, GIVEN), pairing = packet(AIR, OURS, IDLE | PAIRING), second = packet(AIR2, OURS, IDLE);
    fpvos_probe_ear e = ear();
    assert(hear(&e, &idle, 95) == 0 && hear(&e, &idle, 100) == 0 && e.packets == 2); /* too few prove nothing */
    assert(hear(&e, &idle, 106) == 1 && !e.busy && e.at_ms == 106 && !memcmp(e.air, AIR, 4));
    assert(hear(&e, &second, 110) == 1 && !memcmp(e.air, AIR, 4)); /* it stays with the one it has recognised */
    e = ear();
    assert(hear(&e, &taken, 1) == 0 && hear(&e, &taken, 2) == 0 && hear(&e, &taken, 3) == 1 && e.busy);
    e = ear();
    assert(hear(&e, &given, 1) == 0 && hear(&e, &given, 2) == 0 && hear(&e, &given, 3) == 1 && e.busy);
    e = ear();
    for (int i = 0; i < 50; i++) assert(hear(&e, &foreign, i) == 0 && hear(&e, &foreign_given, i) == 0);
    assert(e.foreign == 100 && !e.packets && !e.air[0] && !e.air[3]); /* nothing of it is kept */
    for (int i = 0; i < 50; i++) assert(hear(&e, &pairing, i) == 0);
    assert(!e.packets);
    e = ear();
    assert(hear(&e, &idle, 1) == 0 && hear(&e, &second, 2) == 0 && hear(&e, &idle, 3) == 0 && hear(&e, &idle, 4) == 0 && hear(&e, &idle, 5) == 1); /* of the same one */
}

static void broken(void) {
    const wire good = packet(AIR, OURS, IDLE);
    for (size_t i = 0; i < 8 + 37; i++) { /* any one byte wrong */
        for (int bit = 0; bit < 8; bit++) {
            fpvos_probe_ear e = ear();
            wire w = good;
            w.b[i] ^= (uint8_t)(1u << bit);
            assert(hear(&e, &good, 1) <= 0 && hear(&e, &w, 2) <= 0); /* some get past the outband's checksum */
            const int r = hear(&e, &good, 3) | hear(&e, &good, 4) | hear(&e, &good, 5);
            assert(r == 1 && !memcmp(e.air, AIR, 4)); /* never another address */
        }
    }
    for (size_t n = 0; n < good.n; n++) { /* cut short: only what is there may be read */
        fpvos_probe_ear e = ear();
        uint8_t *b = malloc(n ? n : 1);
        open8030_mac_packet p;
        assert(b);
        memcpy(b, good.b, n);
        if (open8030_mac_parse(b, n, &p) == 0) (void)fpvos_probe_heard(&e, &p, 1);
        assert(!e.packets);
        free(b);
    }
    for (int len = 0; len < 64; len++) { /* a length that lies, with a checksum that is right */
        wire w = good;
        fpvos_probe_ear e = ear();
        w.b[8] = (uint8_t)len;
        crc8_put(w.b + 8);
        (void)hear(&e, &w, 1);
        w.b[8 + 32] = 200; /* more in the list than there is */
        crc8_put(w.b + 8);
        e = ear();
        (void)hear(&e, &w, 1);
        assert(!e.packets);
    }
    srand(7);
    for (int i = 0; i < 200000; i++) {
        uint8_t b[60];
        fpvos_probe_ear e = ear();
        for (size_t k = 0; k < sizeof b; k++) b[k] = (uint8_t)rand();
        const open8030_mac_packet p = { .outband = b, .outband_len = (uint8_t)(rand() % 61) };
        b[0] = (uint8_t)(32 + rand() % 28);
        memset(b + 29, 0, 3);
        crc8_put(b);
        assert(fpvos_probe_heard(&e, &p, 1) == 0 && !e.packets);
    }
    const open8030_mac_packet none = { 0 };
    fpvos_probe_ear e = ear();
    assert(fpvos_probe_heard(&e, &none, 1) == 0);
}

static void says(void) {
    char t[FPVOS_PROBE_TEXT];
    fpvos_probe_ear e = ear();
    memcpy(e.air, AIR, 4);
    e.at_ms = 1000;
    assert(fpvos_probe_say(t, "b1", 7, FPVOS_PROBE_OK, &e, 15, 5839, 1080, 900) > 0);
    assert(!strcmp(t, "boot=b1 seq=7 source=fpvos\nseen id=a1b2c3d4 channel=CH 15 mhz=5839 dbm=- age_ms=80 state=free name=\nend=ok listened_ms=900\n"));
    assert(fpvos_probe_say(t, "b1", 7, FPVOS_PROBE_NOTHING, &e, 15, 5839, 1080, 5000) > 0 && !strcmp(t, "boot=b1 seq=7 source=fpvos\nend=nothing listened_ms=5000\n"));
    char most[64];
    memset(most, 'b', sizeof most);
    most[63] = 0;
    assert(fpvos_probe_say(t, most, 4294967295u, FPVOS_PROBE_OK, &e, 15, 5839, 2147483000, 5000) > 0);
}

/* ---- cmd_probe() ---- */

volatile sig_atomic_t g_stop;
static void on_signal(int s) { (void)s; g_stop = 1; }

static struct { int load_fails, tune_fails, stream_fails, silent, at_slot, count; wire w; } T;   /* the packet comes `count` times from slot `at_slot` on */
static fpvos_rx_config g_cfg;
static int g_slots;

static void note(const char *what) {
    FILE *f = fopen(RADIO_ROOT "/events", "a");
    assert(f && fputs(what, f) >= 0 && fclose(f) == 0);
}
static uint8_t *image(size_t *n) { *n = 4; return calloc(1, 4); }
uint8_t *fpvos_load_ap_image(size_t *n) { return image(n); }
uint8_t *fpvos_load_l1c_image(size_t *n) { return image(n); }
int fpvos_dsp_image_load(void) { return 0; }
#define TAKEN_FILE RADIO_ROOT "/taken"
int fpvos_radio_taken(void) { return access(TAKEN_FILE, F_OK) == 0; }
int fpvos_radio_load(const s2_load_plan *p, const volatile int *stop) {
    (void)stop;
    assert(p->ap && p->l1c);
    note("l");
    assert(radio_text_store(TAKEN_FILE, "") == 0);
    return T.load_fails ? -1 : 0;
}
int fpvos_radio_stock(void) { note("s"); return unlink(TAKEN_FILE); }
int fpvos_session_left(void) { return 0; }
int s2_bridge_tune_5g(uint32_t mhz, uint32_t bw, s2_rx_stats *out, int ms) { (void)out; (void)ms; assert(mhz == 5839 && bw == 0x104); note("t"); return T.tune_fails ? -1 : 0; }
void s2_fiq_slot_copy(uint8_t dst[S2_FIQ_SLOT_BYTES], const uint8_t src[S2_FIQ_SLOT_BYTES]) { memcpy(dst, src, S2_FIQ_SLOT_BYTES); }
int s2_bridge_stream_fiq_cb(uint32_t ant, uint32_t n, s2_fiq_slot_cb cb, void *ctx, const volatile int *stop, uint32_t *got, int ms) {
    static uint8_t slot[S2_FIQ_SLOT_BYTES];
    assert(ant == (1u | S2_STREAM_F_RING | S2_STREAM_F_QUAD) && n <= S2_FIQ_MAX_FRAMES);
    *got = 0;
    if (T.stream_fails) return -1;
    for (int i = 0; T.silent && i < ms && !*stop; i++) usleep(1000);
    if (T.silent) return -1;
    for (uint32_t i = 0; i < n; i++) {
        if (*stop) return -1;
        usleep(1000);
        (*got)++;
        if (cb(slot, ctx)) return -1;
    }
    return 0;
}
fpvos_rx *fpvos_rx_create(const fpvos_rx_config *cfg) { g_cfg = *cfg; assert(cfg->on_mac && !cfg->on_au); return (fpvos_rx *)&g_cfg; }
int64_t fpvos_rx_host_ns(void) { return 1; }
int fpvos_rx_push_slot_at(fpvos_rx *rx, const uint8_t slot[S2_FIQ_SLOT_BYTES], int64_t ns) {
    (void)rx; (void)slot; (void)ns;
    open8030_mac_packet p;
    if (++g_slots >= T.at_slot && g_slots < T.at_slot + T.count && open8030_mac_parse(T.w.b, T.w.n, &p) == 0) g_cfg.on_mac(&p, g_cfg.cb_ctx);
    return 0;
}

#define FILE_DJI  RADIO_ROOT "/run/radio/dji"
#define FILE_SEEN RADIO_ROOT "/run/radio/seen"
#define FILE_ANSWERED RADIO_ROOT "/run/radio/answered"
static char g_boot[64];
static int g_age; /* ms since it was said */
static void dji(int linked, int lost, const char *boot, int pid) {
    char t[240];
    snprintf(t, sizeof t, "boot=%s\npid=%d\nlinked=%d\narmed=-1\nlost=%d\ntype=152\naircraft=Avata 2\n", boot, pid, linked, lost);
    assert(tg_dji_stamp(t, sizeof t, tg_dji_now_ms() - g_age) == 0);
    assert(radio_text_store(FILE_DJI, t) == 0);
}

/* The probe as a process of its own. What it did, and its answer without the first line; stop_ms: told to end then */
static int g_noted; /* a note was there before, and stays */
static const char *run(const char *events, int stop_ms, int64_t most_ms) {
    static char b[FPVOS_PROBE_TEXT];
    char ev[32] = "";
    struct timespec a, z;
    int st;
    (void)unlink(RADIO_ROOT "/events");
    (void)unlink(FILE_SEEN);
    clock_gettime(CLOCK_MONOTONIC, &a);
    const pid_t pid = fork();
    if (pid == 0) {
        char *av[] = { (char *)"x", (char *)"probe", (char *)"--session", (char *)"--assets=" RADIO_ROOT, (char *)"--channel=15", (char *)"--seq=9", NULL };
        signal(SIGTERM, on_signal);
        _exit(cmd_probe(6, av));
    }
    if (stop_ms) { usleep((useconds_t)stop_ms * 1000u); kill(pid, SIGTERM); }
    assert(waitpid(pid, &st, 0) == pid && WIFEXITED(st));
    clock_gettime(CLOCK_MONOTONIC, &z);
    const int64_t ms = (z.tv_sec - a.tv_sec) * 1000 + (z.tv_nsec - a.tv_nsec) / 1000000;
    (void)radio_read(RADIO_ROOT "/events", ev, sizeof ev);
    if (strcmp(ev, events) || ms > most_ms || fpvos_radio_taken() != g_noted) { fprintf(stderr, "events %s, not %s; %lld ms\n", ev, events, (long long)ms); abort(); }
    if (radio_read(FILE_SEEN, b, sizeof b) <= 0) return "";
    char first[128];
    snprintf(first, sizeof first, "boot=%s seq=9 source=fpvos\n", g_boot);
    assert(!strncmp(b, first, strlen(first)));
    return b + strlen(first);
}
static int is(const char *text, const char *begins, const char *has) { if (!strncmp(text, begins, strlen(begins)) && strstr(text, has)) return 1; fprintf(stderr, "said: %s\n", text); return 0; }

static void whole(void) {
    const int me = (int)getpid();
    assert(system("rm -rf '" RADIO_ROOT "' && mkdir -p '" RADIO_HOME_DIR "' '" RADIO_ROOT "/run/radio'") == 0);
    radio_boot_id(RADIO_BOOT_ID, g_boot, sizeof g_boot);
    assert(g_boot[0]);
    assert(radio_text_store(RADIO_ROOT "/pair", "ground 11223344\nair a1b2c3d4\n") == 0);
    dji(0, 0, g_boot, me);

    T.w = packet(AIR, OURS, IDLE);
    T.at_slot = 300; /* switched on a moment later */
    T.count = 1000;
    assert(is(run("lts", 0, 3000), "seen id=a1b2c3d4 channel=CH 15 mhz=5839 dbm=- age_ms=", "state=free name=\nend=ok listened_ms=")); /* long before 5 s */
    T.count = 2;
    assert(is(run("lts", 0, 6500), "end=nothing listened_ms=", "\n")); /* too few in all the time */
    T.count = 1000;
    T.w = packet(AIR2, THEIRS, IDLE);
    assert(is(run("lts", 700, 1500), "end=stopped", "\n")); /* the home screen wants something else */
    T.silent = 1;
    assert(is(run("lts", 700, 1500), "end=stopped", "\n"));
    assert(is(run("lts", 0, 4000), "end=failed", "\n")); /* the radio sends nothing */
    T.silent = 0;
    T.stream_fails = 1;
    assert(is(run("lts", 0, 2000), "end=failed", "\n"));
    T.stream_fails = 0;
    T.tune_fails = 1;
    assert(is(run("lts", 0, 2000), "end=failed", "\n"));
    T.tune_fails = 0;
    T.load_fails = 1;
    assert(is(run("ls", 0, 2000), "end=failed", "\n"));
    T.load_fails = 0;

    /* the radio stays with DJI, unless its link is surely free */
    dji(1, 0, g_boot, me);
    assert(is(run("", 0, 2000), "end=failed", "\n") && strstr(fpvos_look_refused(), "drone connected"));
    assert(radio_text_store(TAKEN_FILE, "") == 0); /* refused with a note that the radio is ours: not reset either */
    g_noted = 1;
    assert(is(run("", 0, 2000), "end=failed", "\n"));
    g_noted = 0;
    assert(unlink(TAKEN_FILE) == 0);
    dji(0, 3, g_boot, me);
    assert(is(run("", 0, 2000), "end=failed", "\n") && strstr(fpvos_look_refused(), "lost"));
    /* Home keeps what the user answered: good for that loss only, and until the goggles are switched off */
    char said[160];
    static const struct { int lost, other_boot, goes; } A[] = { { 3, 0, 1 }, { 2, 0, 0 }, { 4, 0, 0 }, { 3, 1, 0 }, { 0, 0, 0 } };
    for (size_t i = 0; i < sizeof A / sizeof *A; i++) {
        snprintf(said, sizeof said, "boot=%s\nlost=%d\n", A[i].other_boot ? "another-boot" : g_boot, A[i].lost);
        assert(radio_text_store(FILE_ANSWERED, said) == 0 && (fpvos_look_refused() == NULL) == A[i].goes);
    }
    snprintf(said, sizeof said, "boot=%s\nlost=3x\n", g_boot);
    assert(radio_text_store(FILE_ANSWERED, said) == 0 && fpvos_look_refused());
    snprintf(said, sizeof said, "boot=%s\nlost=3\n", g_boot);
    assert(radio_text_store(FILE_ANSWERED, said) == 0);
    dji(1, 3, g_boot, me);
    assert(strstr(fpvos_look_refused(), "drone connected")); /* never while one is linked */
    dji(0, 3, g_boot, me);
    assert(unlink(FILE_ANSWERED) == 0 && fpvos_look_refused());
    dji(-1, 0, g_boot, me);
    assert(fpvos_look_refused());
    dji(0, 0, "another-boot", me);
    assert(fpvos_look_refused());
    dji(0, 0, g_boot, 0);
    assert(fpvos_look_refused());
    const pid_t gone = fork(); /* DJI's UI has ended */
    if (gone == 0) _exit(0);
    assert(waitpid(gone, NULL, 0) == gone);
    dji(0, 0, g_boot, (int)gone);
    assert(fpvos_look_refused());
    g_age = 7300; /* DJI's UI was slow for 5 s */
    dji(0, 0, g_boot, me);
    assert(!fpvos_look_refused());
    g_age = 11000; /* it hangs: nobody knows, and an aircraft that was there is there */
    dji(0, 0, g_boot, me);
    assert(fpvos_look_refused() && strstr(fpvos_look_refused(), "unknown"));
    dji(1, 0, g_boot, me);
    assert(strstr(fpvos_look_refused(), "drone connected"));
    g_age = 0;
    char t[200];
    snprintf(t, sizeof t, "boot=%s\npid=%d\nlinked=0\n", g_boot, me); /* cut short */
    assert(radio_text_store(FILE_DJI, t) == 0 && fpvos_look_refused());
    snprintf(t, sizeof t, "boot=%s\npid=%d\nlinked=0x\nlost=0\n", g_boot, me);
    assert(radio_text_store(FILE_DJI, t) == 0 && fpvos_look_refused());
    assert(radio_text_store(FILE_DJI, "") == 0 && fpvos_look_refused());
    assert(unlink(FILE_DJI) == 0 && fpvos_look_refused());
    dji(0, 0, g_boot, me);
    assert(!fpvos_look_refused());
    assert(radio_text_store(RADIO_ROOT "/" RADIO_FLYING_FILE, "1\n") == 0 && strstr(fpvos_look_refused(), "armed"));
    assert(system("rm -rf '" RADIO_ROOT "'") == 0);
}

int main(void) {
    recognises();
    broken();
    says();
    whole();
    printf("fpvos_probe_test: OK\n");
    return 0;
}
