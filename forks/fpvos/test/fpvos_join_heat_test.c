/*
 * fpvos_join_heat_test.c — The receiver itself (service/fpvos_join.c) in goggles that are too hot: it does not begin to transmit, and it ends
 * when they become so, with the reason that makes the session wait (FPVOS_END_HOT, FPVOS_END_BLIND). Everything is the real thing but the
 * radio, which only notes what it was asked for. Linux only.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define FPVOS_SOC_DIR "soc" /* this test's own folder is the working directory */
#define fpvos_radio_load     t_radio_load
#define fpvos_radio_leave    t_radio_leave
#define s2_bridge_tune_5g    t_tune
#define s2_bridge_tx_pwr_stage_region t_stage_region
#define s2_bridge_tx_pwr_init t_pwr_init
#define s2_bridge_tx_pwr_set  t_pwr_set
#define s2_bridge_sched_config t_sched_config
#define s2_bridge_sched_start  t_sched_start
#define s2_bridge_sched_ready  t_sched_ready
#define s2_bridge_tx_stage_at  t_stage_at
#define s2_bridge_tx_info      t_tx_info
#define s2_bridge_tx_pwr_query t_pwr_query
#define s2_bridge_stream_duplex t_stream
#define fpvos_video_open     t_video_open
#define fpvos_video_close    t_video_close
#define fpvos_video_show_ui  t_video_show_ui
#include "../service/fpvos_join.c" /* first: it says itself which functions of the system it wants */

#undef NDEBUG
#include <assert.h>
#include <sys/stat.h>

volatile sig_atomic_t g_stop;
const char *fpvos_run_root(void) { return "run"; }
static uint8_t *image(size_t *n) { return calloc(1, *n = 64u); }
uint8_t *fpvos_load_ap_image(size_t *n) { return image(n); }
uint8_t *fpvos_load_l1c_image(size_t *n) { return image(n); }
uint8_t *fpvos_load_cp_image(size_t *n) { return image(n); }
int fpvos_dsp_image_load(void) { return -1; }
int fpvos_burst_image_load(int m) { (void)m; return -1; }

static struct { int loads, leaves, pwr_inits, pwr_sets, sends; uint32_t reject, flags; } R;
static int g_no_region, g_no_init; /* the radio core refuses these */
int t_radio_load(const s2_load_plan *p, const volatile int *stop) { (void)p; (void)stop; R.loads++; return 0; }
int t_radio_leave(void) { R.leaves++; return 0; }
int t_tune(uint32_t mhz, uint32_t bw, s2_rx_stats *out, int ms) { (void)mhz; (void)bw; (void)out; (void)ms; return 0; }
int t_stage_region(uint32_t blk, int ms) { (void)blk; (void)ms; return g_no_region; }
int t_pwr_init(uint32_t blk, int32_t cap, struct fpvos_l1c_tx_tlm *out, int ms) { (void)blk; (void)cap; (void)out; (void)ms; R.pwr_inits++; return g_no_init; }
int t_pwr_set(uint32_t khz, uint8_t ant, uint8_t mode, uint8_t mimo, uint8_t papr, int8_t req, uint8_t lpf, int dry, struct fpvos_l1c_tx_tlm *out, int ms) {
    (void)khz; (void)ant; (void)mode; (void)mimo; (void)papr; (void)req; (void)lpf; (void)dry; (void)ms;
    R.pwr_sets++;
    out->reject_mask = R.reject;
    out->temp_flags = R.flags;
    return 0;
}
/* What happens once it transmits. on = 0: the radio refuses the replies */
static struct { int on, ms, end, stop; uint32_t flags, last; } F;
int t_sched_config(const s2_sched_cfg *cfg, s2_sched_tlm *out, int ms) { (void)cfg; (void)out; (void)ms; R.sends++; return F.on ? 0 : -1; }
int t_sched_start(uint32_t tx, uint32_t frac, uint32_t seq, s2_sched_tlm *out, int ms) { (void)tx; (void)frac; (void)seq; (void)out; (void)ms; R.sends++; return F.on ? 0 : -1; }
int t_sched_ready(uint32_t slot, uint32_t seq, s2_sched_tlm *out, int ms) { (void)slot; (void)seq; (void)out; (void)ms; return 0; }
int t_stage_at(uint32_t addr, const void *data, size_t len, int ms) { (void)addr; (void)data; (void)len; (void)ms; return 0; }
int t_tx_info(s2_tx_info *out, int ms) { (void)ms; memset(out, 0, sizeof *out); return 0; }
int t_pwr_query(struct fpvos_l1c_tx_tlm *out, int ms) {
    (void)ms;
    memset(out, 0, sizeof *out);
    out->magic = FPVOS_L1C_TX_TLM_MAGIC;
    out->temp_flags = F.last;
    return 0;
}
int t_stream(uint32_t ant, uint32_t n, s2_fiq_slot_cb cb, void *ctx, s2_duplex_pull_cb pull, void *pull_ctx, const volatile int *stop, uint32_t *got, int ms) {
    (void)ant; (void)n; (void)pull; (void)pull_ctx; (void)stop; (void)ms;
    static uint8_t slot[S2_FIQ_SLOT_BYTES];
    const uint32_t len = S2_FIQ_SEEK_BYTES;
    memset(slot, 0, sizeof slot);
    memcpy(slot + 28u, &len, 4u);
    memcpy(slot + S2_FIQ_TXFLAG_OFF, &F.flags, 4u);
    (void)cb(slot, ctx);
    *got = 1u;
    usleep((useconds_t)F.ms * 1000u);
    if (F.end) ((join_ctx *)ctx)->end = F.end;
    if (F.stop) g_stop = 1;
    return -1;
}
/* A panel and a decoder that do nothing: the session ends without them */
static int g_video[1u << 20];
fpvos_video_out *t_video_open(int codec, int w, int h, int gui, int strips) { (void)codec; (void)w; (void)h; (void)gui; (void)strips; return F.on ? (fpvos_video_out *)(void *)g_video : NULL; }
void t_video_close(fpvos_video_out *v) { (void)v; }
void t_video_show_ui(fpvos_video_out *v, int on) { (void)v; (void)on; }

static void put(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}
static void soc(const char *hottest) { put("soc/temp3", hottest); }

/* ---- Beginning ---- */
static int begin_at_all(const char *hottest, uint32_t reject, uint32_t flags, int bench) {
    char *av[] = { (char *)"x", (char *)"join", (char *)"--session", (char *)"--assets=assets", (char *)"--live-tx", (char *)"--region=ce", (char *)"--no-tx-cal",
                   (char *)"--free-run", (char *)"--seconds=1", NULL }; /* the last two: a bench run without an air unit's rhythm */
    soc(hottest);
    memset(&R, 0, sizeof R);
    R.reject = reject;
    R.flags = flags;
    g_stop = 0;
    const int end = cmd_join(bench ? 9 : 7, av);
    assert(R.loads == 1 && R.leaves == 1); /* the radio is given back */
    return end;
}
static int begin(const char *hottest, uint32_t reject, uint32_t flags) {
    const int end = begin_at_all(hottest, reject, flags, 0);
    assert(R.sends == 0);
    return end;
}

static void test_begin(void) {
    (void)begin_at_all("89999\n", 0u, 1u, 1); /* cool enough: it goes on until the replies are due, which this radio then refuses */
    assert(R.pwr_sets == 1 && R.sends == 1);
    (void)begin_at_all("90000\n", 0u, 1u, 1);
    assert(R.pwr_sets == 0 && R.sends == 0);
    assert(begin("90000\n", 0u, 1u) == FPVOS_END_HOT && R.pwr_inits == 0 && R.pwr_sets == 0); /* the second stop: not even asked for power */
    for (int bench = 0; bench < 2; bench++) { /* no table for the region, or no start of the power: nothing after it, also on the bench */
        g_no_region = -1;
        (void)begin_at_all("40000\n", 0u, 1u, bench);
        assert(R.pwr_inits == 0 && R.pwr_sets == 0 && R.sends == 0);
        g_no_region = 0;
        g_no_init = -1;
        (void)begin_at_all("40000\n", 0u, 1u, bench);
        assert(R.pwr_inits == 1 && R.pwr_sets == 0 && R.sends == 0);
        g_no_init = 0;
    }
    /* one below, the radio core decides, and each of its reasons is told apart */
    assert(begin("89999\n", FPVOS_TX_REJ_THERMAL_TRIP, 7u) == FPVOS_END_HOT && R.pwr_inits == 1 && R.pwr_sets == 1);
    assert(begin("40000\n", FPVOS_TX_REJ_THERMAL_TRIP, 0u) == FPVOS_END_BLIND);
    assert(begin("40000\n", FPVOS_TX_REJ_THERMAL_TRIP | 0x40000000u, 7u) == FPVOS_END_RADIO); /* not for heat alone: waiting would not mend it */
    /* after a receiver that ended for heat: not between the throttle and the cut-off either */
    assert(setenv(FPVOS_WAS_HOT_ENV, "1", 1) == 0);
    assert(begin("40000\n", 0u, 3u) == FPVOS_END_HOT && R.pwr_sets == 1);
    (void)begin_at_all("40000\n", 0u, 1u, 1); /* cool again: it goes on */
    assert(R.pwr_sets == 1 && R.sends == 1);
    assert(unsetenv(FPVOS_WAS_HOT_ENV) == 0);
}

/* ---- Cut off by the radio core, and then it ends for another reason: the next receiver has to be told ---- */
static int ends(int end, int stop, uint32_t flags, uint32_t last) {
    memset(&F, 0, sizeof F);
    F.on = 1; F.end = end; F.stop = stop; F.flags = flags; F.last = last;
    const int code = begin_at_all("40000\n", 0u, 1u, 1);
    assert(R.sends == 2);
    F.on = 0;
    return code;
}

static void test_end(void) {
    static const struct { int end, stop, with_heat; } WAYS[] = {
        { 0, 1, FPVOS_END_STOPPED },                     /* the pilot leaves, or another channel: the session knows why */
        { 0, 0, FPVOS_END_STREAM },                      /* the stream broke */
        { FPVOS_END_SETTING, 1, FPVOS_END_SETTING },
        { FPVOS_END_LOST, 1, FPVOS_END_HOT },            /* these two would say that it had cooled down */
        { FPVOS_END_NO_MODE, 1, FPVOS_END_HOT },
        { FPVOS_END_NO_AIR_UNIT, 1, FPVOS_END_NO_AIR_UNIT },
        { FPVOS_END_BLIND, 1, FPVOS_END_BLIND },
    };
    for (size_t i = 0; i < sizeof WAYS / sizeof *WAYS; i++) {
        const int plain = WAYS[i].end ? WAYS[i].end : WAYS[i].with_heat;
        assert(ends(WAYS[i].end, WAYS[i].stop, 1u, 1u) == plain && !fpvos_was_hot());
        assert(ends(WAYS[i].end, WAYS[i].stop, 3u, 3u) == plain && !fpvos_was_hot()); /* the throttle alone is no cut-off */
        assert(ends(WAYS[i].end, WAYS[i].stop, 7u, 7u) == WAYS[i].with_heat && fpvos_was_hot());
        assert(fpvos_hot_note(0) == 0 && !fpvos_was_hot());
        assert(ends(WAYS[i].end, WAYS[i].stop, 1u, 7u) == WAYS[i].with_heat && fpvos_was_hot()); /* in the very last moment */
        assert(fpvos_hot_note(0) == 0);
    }
    /* blind: the radio core does not say whether it was hot before */
    assert(ends(FPVOS_END_NO_MODE, 1, 4u, 4u) == FPVOS_END_BLIND && fpvos_was_hot() && fpvos_hot_note(0) == 0);
    assert(ends(0, 1, 4u, 4u) == FPVOS_END_STOPPED && fpvos_was_hot() && fpvos_hot_note(0) == 0);
    /* it cannot be noted: then the code has to say it */
    assert(rename("run/fpvos", "run/away") == 0);
    assert(ends(0, 1, 7u, 7u) == FPVOS_END_HOT);
    assert(rename("run/away", "run/fpvos") == 0 && !fpvos_was_hot());
    /* the note alone, without the session's word, is enough */
    assert(fpvos_hot_note(1) == 0);
    assert(begin("40000\n", 0u, 3u) == FPVOS_END_HOT && R.pwr_sets == 1);
    assert(fpvos_hot_note(0) == 0);
    /* cut off before it began */
    assert(begin("40000\n", FPVOS_TX_REJ_THERMAL_TRIP, 7u) == FPVOS_END_HOT && fpvos_was_hot());
    assert(fpvos_hot_note(0) == 0);
}

/* ---- While it transmits: the thread that looks once a second ---- */
typedef struct { join_ctx *c; join_ctl k; pthread_t t; } flight;

static void fly(flight *f, int live, uint32_t temps, uint32_t flags, uint64_t heard_ago_us) {
    memset(f, 0, sizeof *f);
    join_ctx *c = f->c = calloc(1, sizeof *c);
    assert(c);
    const uint8_t ground[4] = { 1, 2, 3, 4 };
    fpvos_link_init(&c->link, ground, 15, 0, 0);
    (void)fpvos_osd_link_open(&c->osd, fpvos_run_root());
    assert(!pthread_mutex_init(&c->rx_mu, NULL) && !pthread_mutex_init(&c->q_mu, NULL) && !pthread_mutex_init(&c->s_mu, NULL) &&
           !pthread_mutex_init(&c->a_mu, NULL) && !pthread_mutex_init(&c->au_mu, NULL) && !pthread_mutex_init(&c->say.mu, NULL));
    assert(slot_ring_open(&c->rxq, JOIN_RXQ_SLOTS, S2_FIQ_SLOT_BYTES) == 0);
    const fpvos_rx_config rcfg = { 0 };
    c->rx = fpvos_rx_create(&rcfg);
    assert(c->rx);
    c->live_tx = live;
    c->channel = 15;
    c->end = FPVOS_END_STOPPED;
    c->heard_us = join_now_us() - heard_ago_us;
    /* as a slot brings it */
    static uint8_t slot[S2_FIQ_SLOT_BYTES];
    const uint32_t len = S2_FIQ_SEEK_BYTES;
    memset(slot, 0, sizeof slot);
    memcpy(slot + 28u, &len, 4u);
    memcpy(slot + S2_FIQ_TXTEMP_OFF, &temps, 4u);
    memcpy(slot + S2_FIQ_TXFLAG_OFF, &flags, 4u);
    assert(join_fiq_cb(slot, c) == 0 && c->own_temps == temps && c->own_flags == flags);
    g_stop = 0;
    f->k.c = c;
    f->k.t0 = join_now_us();
    assert(pthread_create(&f->t, NULL, join_ctl_worker, &f->k) == 0);
}

/* Its reason if it ended by itself within `ms`, else -1; `took`: ms */
static int landed(flight *f, int ms, int *took) {
    int t = 0;
    while (t < ms && !g_stop) { usleep(10000); t += 10; }
    const int by_itself = g_stop != 0;
    f->k.stop = 1;
    pthread_join(f->t, NULL);
    const int end = by_itself ? f->c->end : -1;
    if (took) *took = t;
    fpvos_rx_destroy(f->c->rx);
    slot_ring_close(&f->c->rxq);
    fpvos_osd_link_close(&f->c->osd);
    free(f->c);
    return end;
}

#define COOL   (50u | 50u << 8 | 600u << 16)
#define HOT    (88u | 60u << 8 | 700u << 16)
#define LOST   6000000u /* longer than the receiver goes on without the air unit */

static void test_flight(void) {
    flight f;
    int took;
    soc("80000\n");
    fly(&f, 1, COOL, 1u, 0u);
    assert(landed(&f, 2500, NULL) == -1); /* nothing is too hot: goes on */

    soc("95000\n");
    fly(&f, 1, COOL, 1u, 0u);
    assert(landed(&f, 5000, &took) == FPVOS_END_HOT && took >= 1500); /* the second stop alone, at its second look */

    fly(&f, 1, COOL, 1u, 0u); /* one odd reading ends no flight */
    usleep(1400000);
    soc("80000\n");
    assert(landed(&f, 2000, NULL) == -1);

    soc("95000\n");
    fly(&f, 0, COOL, 1u, 0u); /* it does not transmit: nothing to stop */
    assert(landed(&f, 2500, NULL) == -1);

    /* the radio core has stopped the replies, so the air unit goes away: the reason is the heat, not the air unit */
    soc("80000\n");
    fly(&f, 1, HOT, 7u, LOST);
    assert(landed(&f, 3000, NULL) == FPVOS_END_HOT);
    fly(&f, 1, COOL, 8u, LOST);
    assert(landed(&f, 3000, NULL) == FPVOS_END_BLIND);
    fly(&f, 1, COOL, 1u, LOST);
    assert(landed(&f, 3000, NULL) == FPVOS_END_LOST);

    /* it notes the cut-off at once, for a crash asks nobody; and takes it back when the radio core sends again, which is below the throttle */
    assert(fpvos_hot_note(0) == 0);
    fly(&f, 1, HOT, 3u, 0u);
    static const struct { uint32_t flags; int noted; } SEEN[] = { { 3u, 0 }, { 7u, 1 }, { 12u, 1 } /* blind on top of it: not cool */, { 1u, 0 } };
    for (size_t i = 0; i < sizeof SEEN / sizeof *SEEN; i++) {
        __atomic_store_n(&f.c->own_flags, SEEN[i].flags, __ATOMIC_RELAXED);
        __atomic_store_n(&f.c->heard_us, join_now_us(), __ATOMIC_RELAXED); /* the air unit stays there */
        usleep(1500000);
        assert(fpvos_was_hot() == SEEN[i].noted);
    }
    assert(landed(&f, 100, NULL) == -1);
}

int main(void) {
    char dir[] = "/tmp/fpvos_join_heat_XXXXXX";
    assert(mkdtemp(dir) && chdir(dir) == 0);
    assert(!mkdir("soc", 0755) && !mkdir("run", 0755) && !mkdir("run/fpvos", 0755) && !mkdir("assets", 0755));
    assert(setenv("TG_RUN_ROOT", "run", 1) == 0 && setenv("TG_DATA_DIR", "assets", 1) == 0);
    put("soc/start", "1\n");
    put("soc/temp0", "0\n");
    test_begin();
    assert(fpvos_hot_note(0) == 0);
    test_end();
    test_flight();
    printf("fpvos_join_heat_test: ok\n");
    return 0;
}
