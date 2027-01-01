/*
 * fpvos_probe_test.c — whose air unit was heard, from made-up packets, whole and broken; and cmd_probe() with a stand-in for the
 * radio and the demodulator. Then the whole look, with the listener as a process of its own.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#undef NDEBUG
#include <assert.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_probe.h"
#include "fpvos_rx.h"
#include "fpvos_session.h"
#include "fpvos_view_internal.h"
#include "tg_fpvos_contract.h"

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
    assert(!strcmp(t, "boot=b1 seq=7\nseen id=a1b2c3d4 channel=15 mhz=5839 age_ms=80 state=free\nend=ok listened_ms=900\n"));
    assert(fpvos_probe_say(t, "b1", 7, FPVOS_PROBE_NOTHING, &e, 15, 5839, 1080, 5000) > 0 && !strcmp(t, "boot=b1 seq=7\nend=nothing listened_ms=5000\n"));
    char most[64];
    memset(most, 'b', sizeof most);
    most[63] = 0;
    assert(fpvos_probe_say(t, most, 4294967295u, FPVOS_PROBE_OK, &e, 15, 5839, 2147483000, 5000) > 0);
}

/* ---- the look: this program is started anew as the listener, with a stand-in for the radio and the demodulator ---- */

volatile sig_atomic_t g_stop;
static void on_signal(int s) { (void)s; g_stop = 1; }

static struct { int load_fails, tune_fails, stream_fails, silent, at_slot, count, foreign, crash, deaf; } T; /* the packet comes `count` times from slot `at_slot` on */
static fpvos_rx_config g_cfg;
static wire g_wire;
static int g_slots;
static char g_dir[64];

static void in(char out[128], const char *name) { assert(snprintf(out, 128, "%s/%s", g_dir, name) < 128); }
static int there_is(const char *name) { char p[128]; in(p, name); return access(p, F_OK) == 0; }
static void put(const char *name, const char *text, const char *how) {
    char p[128];
    in(p, name);
    FILE *f = fopen(p, how);
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}
static const char *get(const char *name) {
    static char b[FPVOS_PROBE_TEXT];
    char p[128];
    in(p, name);
    FILE *f = fopen(p, "r");
    b[f ? fread(b, 1u, sizeof b - 1u, f) : 0u] = 0;
    if (f) fclose(f);
    return b;
}
const char *fpvos_run_root(void) { return g_dir; }
int fpvos_run_file(char *out, size_t cap, const char *name) { const int n = snprintf(out, cap, "%s/%s", g_dir, name); return n > 0 && (size_t)n < cap ? 0 : -1; }
static uint8_t *image(size_t *n) { *n = 4; return calloc(1, 4); }
uint8_t *fpvos_load_ap_image(size_t *n) { return image(n); }
uint8_t *fpvos_load_l1c_image(size_t *n) { return image(n); }
int fpvos_dsp_image_load(void) { return 0; }
int fpvos_radio_load(const s2_load_plan *p, const volatile int *stop) {
    (void)stop;
    assert(p->ap && p->l1c);
    put("events", "l", "a");
    put(TG_FPVOS_RADIO_FILE, "", "w");
    if (T.crash) abort();
    while (T.deaf) usleep(1000);
    return T.load_fails ? -1 : 0;
}
int fpvos_radio_stock(void) {
    char p[128];
    in(p, TG_FPVOS_RADIO_FILE);
    put("events", "s", "a");
    return unlink(p);
}
int s2_bridge_tune_5g(uint32_t mhz, uint32_t bw, s2_rx_stats *out, int ms) { (void)out; (void)ms; assert(mhz == 5839 && bw == 0x104); put("events", "t", "a"); return T.tune_fails ? -1 : 0; }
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
    if (++g_slots >= T.at_slot && g_slots < T.at_slot + T.count && open8030_mac_parse(g_wire.b, g_wire.n, &p) == 0) g_cfg.on_mac(&p, g_cfg.cb_ctx);
    return 0;
}

/* What it did to the radio, how long it took, and its answer without the first line; stop_ms: told to end then, by a file if below 0 */
static const char *run(const char *events, int stop_ms, int64_t most_ms, int code) {
    char p[128], data[80];
    struct timespec a, z;
    int st;
    in(p, "events"), (void)unlink(p);
    put(TG_FPVOS_SEEN_FILE, "an old one", "w");
    snprintf(data, sizeof data, "--data=%s", g_dir);
    char how[80];
    snprintf(how, sizeof how, "%d %d %d %d %d %d %d %d %d", T.load_fails, T.tune_fails, T.stream_fails, T.silent, T.at_slot, T.count, T.foreign, T.crash, T.deaf);
    assert(setenv("PROBE_TEST", how, 1) == 0 && setenv("PROBE_DIR", g_dir, 1) == 0);
    clock_gettime(CLOCK_MONOTONIC, &a);
    const pid_t pid = fork();
    if (pid == 0) {
        char *av[] = { (char *)"x", (char *)"look", data, (char *)"--channel=15", (char *)"--seq=9", NULL };
        _exit(cmd_look(5, av));
    }
    if (stop_ms) usleep((useconds_t)abs(stop_ms) * 1000u);
    if (stop_ms > 0) kill(pid, SIGTERM);
    if (stop_ms < 0) put(TG_FPVOS_LEAVE_FILE, "", "w");
    assert(waitpid(pid, &st, 0) == pid && WIFEXITED(st));
    clock_gettime(CLOCK_MONOTONIC, &z);
    const int64_t ms = (z.tv_sec - a.tv_sec) * 1000 + (z.tv_nsec - a.tv_nsec) / 1000000;
    if (strcmp(get("events"), events) || ms > most_ms || WEXITSTATUS(st) != code) {
        fprintf(stderr, "events %s, not %s; %lld ms, exit %d\n", get("events"), events, (long long)ms, WEXITSTATUS(st));
        abort();
    }
    const char *b = get(TG_FPVOS_SEEN_FILE), *second = strchr(b, '\n');
    assert(!strncmp(b, "boot=", 5) && second && !strncmp(second - 6, " seq=9", 6));
    return second + 1;
}
static int is(const char *text, const char *begins, const char *has) { if (!strncmp(text, begins, strlen(begins)) && strstr(text, has)) return 1; fprintf(stderr, "said: %s\n", text); return 0; }

static void whole(void) {
    put("pair", "ground 11223344\nair a1b2c3d4\n", "w");
    T.at_slot = 300; /* switched on a moment later */
    T.count = 1000;
    assert(is(run("lts", 0, 3000, 0), "seen id=a1b2c3d4 channel=15 mhz=5839 age_ms=", "state=free\nend=ok listened_ms=")); /* long before 5 s */
    T.count = 2;
    assert(is(run("lts", 0, 6500, 0), "end=nothing listened_ms=", "\n")); /* too few in all the time */
    T.count = 1000;
    T.foreign = 1;
    assert(is(run("lts", 700, 1700, 0), "end=stopped", "\n"));
    assert(is(run("lts", -700, 1700, 0), "end=stopped", "\n") && there_is(TG_FPVOS_LEAVE_FILE));
    assert(is(run("lts", 0, 6500, 0), "end=nothing", "\n")); /* that one is old now */
    T.silent = 1;
    assert(is(run("lts", 700, 1700, 0), "end=stopped", "\n"));
    assert(is(run("lts", 0, 4000, 0), "end=failed", "\n")); /* the radio sends nothing */
    T.silent = 0;
    T.stream_fails = 1;
    assert(is(run("lts", 0, 2000, 0), "end=failed", "\n"));
    T.stream_fails = 0;
    T.tune_fails = 1;
    assert(is(run("lts", 0, 2000, 0), "end=failed", "\n"));
    T.tune_fails = 0;
    T.load_fails = 1;
    assert(is(run("ls", 0, 2000, 0), "end=failed", "\n"));
    T.load_fails = 0;

    assert(!strcmp(get(TG_FPVOS_LOCK_FILE), FPVOS_LOCK_LOOKS "\n"));

    /* the listener is lost: who watches it puts the radio back, and answers */
    T.crash = 1;
    assert(is(run("ls", 0, 2000, 0), "end=failed", "\n") && !there_is(TG_FPVOS_RADIO_FILE));
    T.crash = 0;
    T.deaf = 1; /* it hangs */
    assert(is(run("ls", 500, 4000, 0), "end=stopped", "\n") && !there_is(TG_FPVOS_RADIO_FILE));
    T.deaf = 0;

    /* the radio stays as it is */
    char p[128];
    assert(close(open(FPVOS_BY_HOME, O_WRONLY | O_CREAT, 0644)) == 0); /* a home screen runs the product, and has not asked */
    assert(is(run("", 0, 1000, 1), "end=failed", "\n") && unlink(FPVOS_BY_HOME) == 0);
    put(TG_FPVOS_FLYING_FILE, "", "w");
    assert(is(run("", 0, 1000, 1), "end=failed", "\n"));
    in(p, TG_FPVOS_FLYING_FILE);
    assert(unlink(p) == 0);
    put(TG_FPVOS_RADIO_FILE, "", "w");
    assert(is(run("", 0, 1000, 1), "end=failed", "\n") && there_is(TG_FPVOS_RADIO_FILE));
    static const char *const all[] = { TG_FPVOS_RADIO_FILE, TG_FPVOS_SEEN_FILE, "events", "pair", TG_FPVOS_LOCK_FILE };
    for (size_t i = 0; i < sizeof all / sizeof *all; i++) in(p, all[i]), (void)unlink(p);
    assert(rmdir(g_dir) == 0);
}

int main(int argc, char **argv) {
    signal(SIGTERM, on_signal);
    if (argc > 1 && !strcmp(argv[1], "probe")) {
        const char *how = getenv("PROBE_TEST"), *dir = getenv("PROBE_DIR");
        assert(how && dir && sscanf(how, "%d %d %d %d %d %d %d %d %d", &T.load_fails, &T.tune_fails, &T.stream_fails, &T.silent, &T.at_slot, &T.count, &T.foreign, &T.crash, &T.deaf) == 9);
        snprintf(g_dir, sizeof g_dir, "%s", dir);
        g_wire = T.foreign ? packet(AIR2, THEIRS, IDLE) : packet(AIR, OURS, IDLE);
        return cmd_probe(argc, argv);
    }
    recognises();
    broken();
    says();
    strcpy(g_dir, "/tmp/fpvos_probe_XXXXXX");
    assert(mkdtemp(g_dir));
    whole();
    printf("fpvos_probe_test: ok\n");
    return 0;
}
