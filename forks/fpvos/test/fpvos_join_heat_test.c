/*
 * fpvos_join_heat_test.c — The receiver itself (service/fpvos_join.c) in goggles that are too hot: it does not begin to transmit, and it ends
 * when they become so, with the reason that makes the session wait (FPVOS_END_HOT, FPVOS_END_BLIND). Everything is the real thing but the
 * radio, which only notes what it was asked for. Linux only.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define FPVOS_SOC_DIR "soc" /* this test's own folder is the working directory */
#define fpvos_radio_load     t_radio_load
#define fpvos_radio_stock    t_radio_stock
#define fpvos_radio_maybe_ours t_radio_maybe_ours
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
#define s2_detect_region_block t_country
static int t_linked(void);
#define JOIN_LINKED_SAYS(linked) ((linked) || t_linked()) /* the control thread alone writes it: another one here made gaps in the link */
#define JOIN_START_MOST_US 700000u
#define calloc t_calloc
#define free t_free
#define fpvos_video_open     t_video_open
#define fpvos_video_close    t_video_close
#define fpvos_video_show_ui  t_video_show_ui
#define fpvos_video_lend     t_video_lend
#define fpvos_video_others_keys t_others_keys
#define fpvos_video_take     t_video_take
#define fpvos_video_again    t_video_again
#define fpvos_video_submit_au t_submit_au
#define FPVOS_BY_HOME "by_home"
#define JOIN_VIEW_MS 1500 /* not the 14 s of the goggles */
#include "../service/fpvos_join.c" /* first: it says itself which functions of the system it wants */
#include "power/word.h"

#undef calloc
#undef free
void *calloc(size_t n, size_t size);
void free(void *p);
#undef NDEBUG
#include <assert.h>
#include <sys/stat.h>

#include "tg_fpvos_contract.h"

volatile sig_atomic_t g_stop;
const char *fpvos_run_root(void) { return "run"; }
static uint8_t *image(size_t *n) { return calloc(1, *n = 64u); }
uint8_t *fpvos_load_ap_image(size_t *n) { return image(n); }
uint8_t *fpvos_load_l1c_image(size_t *n) { return image(n); }
uint8_t *fpvos_load_cp_image(size_t *n) { return image(n); }
int fpvos_asset_dir(const char *probe, char *out, size_t cap) { (void)probe; (void)out; (void)cap; return -1; }
int fpvos_dsp_image_load(void) { return -1; }
int fpvos_burst_image_load(int m) { (void)m; return -1; }

static struct { int loads, leaves, pwr_inits, pwr_sets, sends; uint32_t reject, flags, region; } R;
/* DJI's country, and what the receiver had made of everything when it ended */
static const char *g_country = "--";
static join_ctx G;
static void *g_ctx;
uint32_t t_country(char cc[4]) { snprintf(cc, 4u, "%s", g_country); return fpvos_tx_region_from_cc(cc); }
void *t_calloc(size_t n, size_t size) {
    void *p = calloc(n, size);
    if (size == sizeof(join_ctx)) g_ctx = p;
    return p;
}
void t_free(void *p) {
    if (g_ctx && p == g_ctx) memcpy(&G, g_ctx, sizeof G), g_ctx = NULL;
    free(p);
}
static int g_no_region, g_no_init; /* the radio core refuses these */
static void next_radio(void);
int t_radio_load(const s2_load_plan *p, const volatile int *stop) { (void)p; (void)stop; if (++R.loads == 2) next_radio(); return 0; }
int t_radio_stock(void) { R.leaves++; return 0; }
static int g_never; /* surely nothing of ours was on the radio */
int t_radio_maybe_ours(void) { return !g_never; }
int t_tune(uint32_t mhz, uint32_t bw, s2_rx_stats *out, int ms) { (void)mhz; (void)bw; (void)out; (void)ms; return 0; }
int t_stage_region(uint32_t blk, int ms) { (void)blk; (void)ms; return g_no_region; }
int t_pwr_init(uint32_t blk, int32_t cap, struct fpvos_l1c_tx_tlm *out, int ms) { (void)cap; (void)out; (void)ms; R.region = blk; R.pwr_inits++; return g_no_init; }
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
static struct { int lends, takes, agains, fed, keep, no_lend, no_take, others; } V; /* atomic, all */
int t_video_lend(fpvos_video_out *v, int keep) { (void)v; V.keep = keep; __atomic_fetch_add(&V.lends, 1, __ATOMIC_SEQ_CST); return V.no_lend; }
void t_others_keys(fpvos_video_out *v, int others) { (void)v; V.others = others; }
int t_video_take(fpvos_video_out *v) { (void)v; __atomic_fetch_add(&V.takes, 1, __ATOMIC_SEQ_CST); return V.no_take; }
int t_video_again(fpvos_video_out *v, int codec, int w, int h, int strips) { (void)v; (void)codec; (void)w; (void)h; (void)strips; __atomic_fetch_add(&V.agains, 1, __ATOMIC_SEQ_CST); return 0; }
int t_submit_au(fpvos_video_out *v, const uint8_t *au, size_t len, uint64_t pts) { (void)v; (void)au; (void)len; (void)pts; usleep(20000); __atomic_fetch_add(&V.fed, 1, __ATOMIC_SEQ_CST); return 0; }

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

/* A session begins the next link within the program: the radio is loaded anew and knows nothing of the heat, so it is told */
static struct { int on; uint32_t flags; } N; /* what that radio core says */
static int links(uint32_t first, uint32_t next) {
    char *av[] = { (char *)"x", (char *)"join", (char *)"--session", (char *)"--assets=assets", (char *)"--live-tx", (char *)"--no-tx-cal", (char *)"--free-run", (char *)"--seconds=1", NULL };
    soc("40000\n");
    memset(&R, 0, sizeof R);
    memset(&F, 0, sizeof F);
    R.flags = 1u;
    F.on = 1; F.end = FPVOS_END_NO_AIR_UNIT; F.flags = F.last = first;
    N.on = 1; N.flags = next;
    g_stop = 0;
    const int end = cmd_join(8, av);
    F.on = N.on = 0;
    return end;
}

static void next_radio(void) { if (N.on) R.flags = N.flags, F.flags = F.last = 1u, F.end = 0, F.stop = 1; }

static void test_next_link(void) {
    assert(links(1u, 3u) == FPVOS_END_STOPPED && R.loads == 2 && R.pwr_sets == 2 && R.sends == 4 && !fpvos_was_hot()); /* throttled, and was never cut off: it goes on */
    assert(links(7u, 3u) == FPVOS_END_HOT && R.loads == 2 && R.pwr_sets == 2 && R.sends == 2 && fpvos_was_hot()); /* was: not before it is below that */
    assert(fpvos_hot_note(0) == 0);
    assert(links(7u, 1u) == FPVOS_END_STOPPED && R.loads == 2 && R.sends == 4 && fpvos_was_hot()); /* cool. No link yet: the note stays */
    assert(fpvos_hot_note(0) == 0);
    assert(rename("run/fpvos", "run/away") == 0); /* it cannot be noted: the program remembers it */
    assert(links(7u, 3u) == FPVOS_END_HOT && R.sends == 2);
    assert(rename("run/away", "run/fpvos") == 0 && !fpvos_was_hot());
}

/* ---- While it transmits: the thread that looks once a second ---- */
typedef struct { join_ctx *c; join_ctl k; pthread_t t; } flight;

/* The air unit is there. A second ago: one that the control thread finds later than its own look is a loss, for the difference has no sign */
static void heard(join_ctx *c) { __atomic_store_n(&c->heard_us, join_now_us() - 1000000u, __ATOMIC_RELAXED); }

static void fly(flight *f, int live, uint32_t temps, uint32_t flags, uint64_t heard_ago_us) {
    memset(f, 0, sizeof *f);
    join_ctx *c = f->c = calloc(1, sizeof *c);
    assert(c);
    const uint8_t ground[4] = { 1, 2, 3, 4 };
    fpvos_link_init(&c->link, ground, 15, 0, 0);
    (void)fpvos_osd_link_open(&c->osd, fpvos_run_root());
    assert(!pthread_mutex_init(&c->rx_mu, NULL) && !pthread_mutex_init(&c->q_mu, NULL) && !pthread_mutex_init(&c->s_mu, NULL) &&
           !pthread_mutex_init(&c->a_mu, NULL) && !pthread_mutex_init(&c->au_mu, NULL));
    void *rxq = NULL;
    assert(posix_memalign(&rxq, S2_FIQ_SLOT_BYTES, (size_t)JOIN_RXQ_SLOTS * S2_FIQ_SLOT_BYTES) == 0);
    c->rxq = rxq;
    c->burst = calloc(1u, FPVOS_SLOT_MSG_AT);
    assert(c->rxq && c->burst);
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
    assert(join_fiq_cb(slot, c) == 0 && join_own_temps(c) == temps && join_own_flags(c) == flags);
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
    free(f->c->rxq);
    free(f->c->burst);
    fpvos_osd_link_close(&f->c->osd);
    free(f->c);
    return end;
}

/* The same where the thread has been ended already */
static int landed_none(flight *f) {
    fpvos_rx_destroy(f->c->rx);
    free(f->c->rxq);
    free(f->c->burst);
    fpvos_osd_link_close(&f->c->osd);
    free(f->c);
    return 0;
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
        __atomic_store_n(&f.c->tx_tlm_w[3], SEEN[i].flags, __ATOMIC_RELAXED);
        __atomic_store_n(&f.c->heard_us, join_now_us(), __ATOMIC_RELAXED); /* the air unit stays there */
        usleep(1500000);
        assert(fpvos_was_hot() == SEEN[i].noted);
    }
    assert(landed(&f, 100, NULL) == -1);

    /* a receiver before this one was cut off: the first look that sees this one send takes that back, one that sees nothing yet does not */
    assert(fpvos_hot_note(1) == 0);
    (void)begin("40000\n", 0u, 1u);
    assert(G.own_cut == 1 && G.was_hot == 1 && fpvos_was_hot());
    fly(&f, 1, COOL, 0u, 0u);
    f.c->own_cut = f.c->was_hot = 1;
    usleep(1500000);
    assert(fpvos_was_hot());
    __atomic_store_n(&f.c->tx_tlm_w[3], 1u, __ATOMIC_RELAXED);
    __atomic_store_n(&f.c->heard_us, join_now_us(), __ATOMIC_RELAXED);
    usleep(1500000);
    assert(!fpvos_was_hot() && !f.c->was_hot);
    assert(landed(&f, 100, NULL) == -1);
}

/* ---- The region: what the air unit is asked for, whatever is set ---- */
static void settings_are(const char *text) { put("settings", text); }

static void hand_is(const char *name) {
    struct stat st;
    FILE *f = fopen("assets/" FPVOS_REGION_FILE, "w");
    assert(f && fstat(fileno(f), &st) == 0);
    fprintf(f, "%s\n%lld %lld\n", name, (long long)st.st_ino, (long long)time(NULL));
    assert(fclose(f) == 0);
}

/* DJI's UI, where the box is drawn: what it has been told since the last look */
#define UI_SOCKET "run/fpvos/" TG_OSD_UI_SOCKET_FILE
static int ui_open(void) {
    struct sockaddr_un at = { .sun_family = AF_UNIX, .sun_path = UI_SOCKET };
    const int fd = socket(AF_UNIX, SOCK_DGRAM | SOCK_NONBLOCK, 0);
    assert(fd >= 0 && bind(fd, (const struct sockaddr *)&at, sizeof at) == 0);
    return fd;
}
static void ui_close(int fd) { assert(close(fd) == 0 && unlink(UI_SOCKET) == 0); }
static int ui_told(int fd, int what, int *value) {
    fpvos_osd_msg m;
    int n = 0;
    while (recv(fd, &m, sizeof m, 0) >= (ssize_t)FPVOS_OSD_HEADER)
        if (m.type == FPVOS_OSD_SAY && m.kbps == what) n++, *value = m.quality;
    return n;
}

/* The flight controller's answer to MSP_STATUS, as it comes over the link */
static void fc_says(join_ctx *c, uint8_t flags) {
    uint8_t m[29] = { 0xfe, 0xa5, 0, 0, (18u << 4) & 0xffu, 18u >> 4, 2, '$', 'M', '>', 11, 101 };
    m[18] = flags;
    m[23] = (uint8_t)(11u ^ 101u ^ flags);
    pthread_mutex_lock(&c->rx_mu);
    join_on_osd_bytes(m, sizeof m, c);
    pthread_mutex_unlock(&c->rx_mu);
}

/* What would break the picture waits while the aircraft is armed by either word. None is none: it blocks nothing */
static void test_picture_armed(join_ctx *c) {
    static const struct { int fc, low_power, low_setting, armed; } T[] = {
        { 1, 1, 1, 1 }, { 1, -1, 0, 1 }, { 1, 0, 1, 1 }, /* the flight controller says so, though the air unit is at low power, for it is hot */
        { 0, 0, 1, 1 },                                  /* disarmed three seconds ago, and full power now */
        { 0, 1, 1, 0 }, { 0, -1, -1, 0 }, { 0, 0, 0, 0 },
        { -1, 0, 1, 1 }, { -1, 1, 1, 0 }, { -1, 0, 0, 0 }, { -1, -1, -1, 0 },
    };
    ar8030_air_report *r = (ar8030_air_report *)&fpvos_rx_osd(c->rx)->air;
    const ar8030_air_report was = *r;
    for (unsigned i = 0; i < sizeof T / sizeof *T; i++) {
        *r = (ar8030_air_report){ .temp_c = 50, .power = 25, .low_power = (int8_t)T[i].low_power, .low_setting = (int8_t)T[i].low_setting };
        c->armed = 0;
        fpvos_fc_said_new(&c->fc);
        if (T[i].fc >= 0) fc_says(c, (uint8_t)T[i].fc);
        join_air(c, 1, join_now_us());
        if (c->armed != T[i].armed) fprintf(stderr, "armed, row %u: %d\n", i, c->armed);
        assert(c->armed == T[i].armed);
    }
    c->fc.listed = 1u; /* told once in a link */
    assert(!c->list_told);
    join_air(c, 1, join_now_us());
    assert(c->list_told);
    fpvos_fc_said_new(&c->fc);
    /* armed, no flight controller, and it goes to low power because it is hot: no word on arming, and a while after that neither */
    const uint64_t t = join_now_us();
    c->armed = 1;
    c->hot_us = 0u;
    *r = (ar8030_air_report){ .temp_c = FPVOS_AIR_HOT_C, .power = 25, .low_power = 1, .low_setting = 1 };
    join_air(c, 1, t);
    assert(c->armed);
    r->temp_c = 50;
    join_air(c, 1, t + FPVOS_DISARMED_OLD_US - 1u);
    assert(c->armed);
    join_air(c, 1, t + FPVOS_DISARMED_OLD_US);
    assert(!c->armed);
    c->hot_us = 0u;
    *r = was;
}

/* ---- The channel: the air unit is moved only while it is known to be disarmed ---- */
static void place_anew(join_ctx *c) {
    memset(&c->place, 0, sizeof c->place);
    c->link.set_left = 0u;
}
static int place_tells(join_ctx *c, int fc, int low_power, int low_setting, int reports) { /* one look, once that has been so for long enough */
    ar8030_air_report *r = (ar8030_air_report *)&fpvos_rx_osd(c->rx)->air;
    r->low_power = (int8_t)low_power, r->low_setting = (int8_t)low_setting;
    c->armed_seen = (fpvos_armed_seen){ .links = c->link.links, .count = (uint32_t)r->count, .since = 1u, .count_us = 1u };
    if (reports) r->count++;
    if (r->temp_c == AR8030_NO_TEMP) r->temp_c = 50;
    fpvos_fc_said_new(&c->fc);
    if (fc >= 0) fc_says(c, (uint8_t)fc);
    join_place(c, 1);
    const int told = c->link.set_left != 0u;
    c->link.set_left = 0u;
    return told;
}
static void test_place_armed(join_ctx *c) {
    static const struct { int fc, low_power, low_setting, reports, moves; } T[] = {
        { -1, 0, 1, 1, 0 }, { -1, -1, -1, 1, 0 }, { -1, 0, 0, 1, 0 }, { -1, 1, 0, 1, 0 }, /* not said */
        { -1, 1, 1, 1, 0 },                       /* low power is no word on it: it goes there when it is hot, too */
        { 1, 1, 1, 1, 0 }, { 1, 0, 1, 1, 0 },     /* armed */
        { 0, 0, 1, 1, 0 },                        /* the two contradict each other */
        { 0, 1, 1, 1, 1 }, { 0, -1, -1, 1, 1 }, { 0, 0, 0, 1, 1 }, { 0, 1, 1, 0, 1 }, /* disarmed: the flight controller says so */
    };
    for (size_t i = 0; i < sizeof T / sizeof *T; i++) {
        place_anew(c);
        assert(place_tells(c, T[i].fc, T[i].low_power, T[i].low_setting, T[i].reports) == T[i].moves);
        assert(c->place.begun == T[i].moves);
    }
    /* low power, but it is hot: that may be why */
    ar8030_air_report *r = (ar8030_air_report *)&fpvos_rx_osd(c->rx)->air;
    r->temp_c = 90;
    place_anew(c);
    assert(!place_tells(c, -1, 1, 1, 1) && place_tells(c, 0, 1, 1, 1));
    r->temp_c = 50;
    /* on a new link: the word may be of the last one */
    place_anew(c);
    fc_says(c, 0);
    c->armed_seen = (fpvos_armed_seen){ .links = c->link.links - 1u, .since = 1u, .count_us = join_now_us() };
    r->count++;
    join_place(c, 1);
    assert(!c->link.set_left);
    c->armed_seen.link_us -= FPVOS_DISARMED_OLD_US; /* and one of its own, later */
    join_place(c, 1);
    assert(c->link.set_left);
    /* armed between the list and the order: it is not told to go, and nothing waits for it. Disarmed again: from the start */
    place_anew(c);
    assert(place_tells(c, 0, 1, 1, 1) && c->place.step == 2);
    assert(!place_tells(c, 1, 0, 1, 1) && c->place.step == 0 && !c->place.begun);
    assert(place_tells(c, 0, 1, 1, 1) && c->place.step == 2);
    assert(place_tells(c, 0, 1, 1, 1) && c->place.step == 3);
    /* armed on the way there: it is only watched. Does it not get there, nothing is said to it again */
    for (int i = 0; i < 3 * (FPVOS_PLACE_WAIT_S + 2); i++) assert(!place_tells(c, 1, 0, 1, 1));
    /* AUTO and AUTO HOP are orders, too */
    static const char *const AUTO[] = { "channel=auto\n", "channel=hop\n" };
    for (size_t i = 0; i < 2u; i++) {
        put("assets/" TG_FPVOS_CONF_FILE, AUTO[i]);
        place_anew(c);
        for (int s = 0; s < 5; s++) assert(!place_tells(c, 1, 0, 1, 1));
        assert(place_tells(c, 0, 1, 1, 1));
    }
}

#define UNIT 0x0a1b2c3du
#include "power/frames.h"

static void test_region(void) {
    static const struct { const char *cc; int mw, mhz, ch, width, power, most; } T[] = {
        { "US", 201, 20, 25, 20, 201, 22 }, { "US", 201, 20, 15, 20, 201, 22 }, { "US", 201, 20, 23, 20, 201, 22 },
        { "DE", 201, 20, 25, 20, 25, 0 }, { "CN", 201, 20, 15, 20, 25, 0 }, { "--", 201, 20, 24, 20, 25, 0 }, { "", 201, 20, 15, 20, 25, 0 },
        { "US", 201, 40, 25, 40, 201, 22 }, { "US", 201, 40, 15, 20, 201, 22 }, { "US", 201, 40, 23, 20, 201, 22 }, /* 40 MHz chosen: where it fits */
        { "DE", 201, 40, 25, 40, 25, 0 }, { "DE", 201, 40, 15, 40, 25, 0 }, { "DE", 201, 40, 23, 20, 25, 0 },
        { "CN", 201, 40, 25, 40, 25, 0 }, { "CN", 201, 40, 15, 20, 25, 0 }, { "--", 201, 40, 24, 40, 25, 0 }, { "", 201, 40, 15, 20, 25, 0 },
        { "US", 25, 20, 25, 20, 25, 0 }, { "US", 501, 40, 25, 40, 501, 26 }, { "DE", 501, 5, 15, 5, 25, 0 }, { "--", 200, 40, 15, 20, 25, 0 },
    };
    assert(setenv("FPVOS_SETTINGS", "settings", 1) == 0);
    for (size_t i = 0; i < sizeof T / sizeof *T; i++) {
        flight f;
        settings_are("max_bandwidth=5 MHz\nair_power=Up to 100 mW\n"); /* the old way's: nobody reads it */
        fly(&f, 0, COOL, 1u, 0u);
        f.k.stop = 1;
        pthread_join(f.t, NULL);
        join_ctx *c = f.c;
        c->session = 1;
        c->data = "assets";
        c->region = fpvos_region_of(T[i].cc);
        c->channel = (uint8_t)T[i].ch;
        c->place = (fpvos_place){ .begun = 1, .chosen = FPVOS_CH_AUTO, .links = c->link.links }; /* it is where it was told to go */
        fpvos_width_init(&c->widths, 40, 0);
        rv_word(c, UNIT, T[i].mw, T[i].mhz);
        rv_unit(c, UNIT);
        join_width_setting(c);
        assert(c->widths.most == T[i].width);
        /* an air unit that has kept 500 mW from another pilot */
        ar8030_air_report *r = (ar8030_air_report *)&fpvos_rx_osd(c->rx)->air;
        *r = (ar8030_air_report){ .temp_c = 50, .power = 501, .low_power = 0, .low_setting = 1 };
        join_air(c, 0, 1u);
        r->count = r->models = r->infos = r->versions = 1u;
        r->fine_power = 1;
        (void)snprintf(r->model, sizeof r->model, "Nexus X5"); /* one whose list goes up to 500 mW */
        join_air(c, 1, 2u);
        assert(g_test_linked == (FPVOS_HELD_LINKED | UNIT)); /* the session is told whose power is wanted */
        if (T[i].power != 501) assert(c->link.power_left && (c->link.power[0] | c->link.power[1] << 8) == T[i].power);
        else assert(!c->link.power_left);
        assert(c->air_most == (T[i].power == 501 ? T[i].most : 0)); /* nothing is asked of the modem before it has taken it */
        r->power = (uint16_t)T[i].power;
        r->count++;
        join_air(c, 1, 3u);
        assert(c->air_most == T[i].most);
        join_air(c, 0, 4u);
        assert(!g_test_linked);
        (void)landed_none(&f);
    }
    /* where the link may move: narrow before it goes, and all the time while the air unit chooses */
    flight f;
    settings_are("");
    fly(&f, 0, COOL, 1u, 0u);
    f.k.stop = 1;
    pthread_join(f.t, NULL);
    join_ctx *c = f.c;
    c->session = 1;
    c->data = "assets";
    c->channel = 25;
    c->region = fpvos_region_of("DE");
    static const struct { const char *conf; int chosen, fit; } M[] = {
        { "channel=25\n", 25, 40 }, { "channel=15\n", 15, 40 }, { "channel=23\n", 23, 20 }, { "channel=hop\n", FPVOS_CH_HOP, 20 }, { "channel=auto\n", FPVOS_CH_AUTO, 40 },
    };
    for (size_t i = 0; i < sizeof M / sizeof *M; i++) {
        put("assets/" TG_FPVOS_CONF_FILE, M[i].conf);
        c->channel = 25;
        memset(&c->place, 0, sizeof c->place);
        c->place_on = 0; /* as join_link_new() */
        assert(join_width_fits(c, 40) == 20); /* it may be in AUTO HOP still, from another receiver */
        c->place = (fpvos_place){ .begun = 1, .chosen = M[i].chosen, .links = c->link.links }; /* it is where it was told to go */
        assert(join_width_fits(c, 40) == M[i].fit);
        c->place.step = 2; /* on the way */
        assert(join_width_fits(c, 40) == 20);
        c->place.step = 0;
        c->place.failed = FPVOS_PLACE_TRIES; /* it does not take it */
        assert(join_width_fits(c, 40) == 20);
        c->place.failed = 0;
        c->link.links++; /* a new link: it may have forgotten */
        assert(join_width_fits(c, 40) == 20);
        c->place.links = c->link.links;
        c->place.chosen = M[i].chosen == FPVOS_CH_HOP ? 25 : FPVOS_CH_HOP; /* another one is chosen: AUTO HOP goes on until it has heard */
        c->width_free = 1; /* disarmed: it is told next */
        assert(join_width_fits(c, 40) == 20);
        c->width_free = 0; /* armed: it is not told, and stays where it is, on 5805 or in AUTO HOP */
        assert(join_width_fits(c, 40) == (M[i].chosen == FPVOS_CH_HOP ? 40 : 20));
        c->place.chosen = M[i].chosen;
        c->channel = 23;
        assert(join_width_fits(c, 40) == 20);
    }
    /* nothing begun yet, though all else looks as if it were in AUTO already */
    put("assets/" TG_FPVOS_CONF_FILE, "channel=auto\n");
    c->channel = 25;
    c->place = (fpvos_place){ .begun = 0, .chosen = FPVOS_CH_AUTO, .links = c->link.links };
    assert(join_width_fits(c, 40) == 20);
    /* it is told where to go only once it is narrow enough for that */
    put("assets/" TG_FPVOS_CONF_FILE, "channel=23\n");
    c->channel = 25;
    c->live_tx = 1;
    c->track |= S2_FIQ_TRACK_REPLIES;
    c->width_seek = 1;
    memset(&c->place, 0, sizeof c->place);
    c->link.set_left = 0u;
    c->burst_us = join_now_us() + 60000000u; /* bursts of 40 MHz come */
    c->burst_head[6] = 40u;
    join_place(c, 1);
    assert(!c->place.begun && !c->link.set_left);
    c->burst_head[6] = 20u;
    test_place_armed(c);

    test_picture_armed(c);

    /* one that does not take the limit is asked on and on, the pilot is told, and the link stays */
    c->armed = 0;
    g_stop = 0;
    ar8030_air_report *r = (ar8030_air_report *)&fpvos_rx_osd(c->rx)->air;
    *r = (ar8030_air_report){ .temp_c = 50, .power = 501, .low_power = 0, .low_setting = 1 };
    join_air(c, 0, 1000000u);
    int asked = 0, told = 0, told_at = 0, value = 0, ui = ui_open();
    for (int s = 2; s < 602; s++) {
        r->count++;
        r->low_power = s >= 13 && s < 20; /* another message in the very second: the box has room for one */
        c->link.power_left = 0u;
        join_air(c, 1, (uint64_t)s * 1000000u);
        asked += c->link.power_left != 0u;
        assert((c->over != 0) == (s >= 13) && (!c->over || c->over == 500));
        const int n = ui_told(ui, FPVOS_AIR_SAY_OVER, &value);
        if (n) told += n, told_at = s;
    }
    assert(told == 1 && told_at == 14 && value == 500); /* once, and in the next second then */
    ui_close(ui);
    assert(asked >= 195 && asked <= 201 && !g_stop);
    r->power = 25;
    r->count++;
    c->link.power_left = 0u;
    join_air(c, 1, 700000000u);
    assert(!c->over && !c->link.power_left);
    r->power = 100; /* the next level already is too much */
    told = 0;
    ui = ui_open();
    for (int s = 0; s < 15; s++) {
        r->count++;
        join_air(c, 1, 700100000u + (uint64_t)s * 1000000u);
        assert(c->over == (s >= 10 ? 100 : 0));
        told += ui_told(ui, FPVOS_AIR_SAY_OVER, &value);
    }
    assert(told == 1 && value == 100);
    ui_close(ui);
    /* the goggles' own heat in that very second goes first, from either place; a second later it is said, however warm they stay */
    for (int chip = 0; chip < 2; chip++) {
        const uint64_t from = 700200000u + (uint64_t)chip * 100000u;
        ui = ui_open();
        memset(&c->own, 0, sizeof c->own);
        memset(&c->soc, 0, sizeof c->soc);
        __atomic_store_n(&c->tx_tlm_w[3], 1u, __ATOMIC_RELAXED);
        r->power = 25;
        r->count++;
        join_air(c, 1, from);
        r->power = 100;
        for (int s = 0; s < 15; s++) {
            const uint32_t pa = s >= 10 && !chip ? 76u : 50u;
            __atomic_store_n(&c->tx_tlm_w[2], pa | 50u << 8 | 500u << 16, __ATOMIC_RELAXED);
            soc(s >= 10 && chip ? "91000\n" : "40000\n");
            assert(!join_own_heat(c) && ui_told(ui, FPVOS_AIR_SAY_OWN_WARM, &value) == (s == 10));
            r->count++;
            join_air(c, 1, from + (uint64_t)s * 1000000u);
            assert(ui_told(ui, FPVOS_AIR_SAY_OVER, &value) == (s == 11) && c->over == (s >= 10 ? 100 : 0));
        }
        ui_close(ui);
    }
    soc("40000\n");
    c->region = fpvos_region_of("US"); /* within the limit: three times, as ever */
    rv_word(c, UNIT, 25, 20);
    rv_unit(c, UNIT);
    r->power = 501;
    join_air(c, 0, 715500000u);
    asked = 0;
    for (int s = 716; s < 760; s++) {
        r->count++;
        c->link.power_left = 0u;
        join_air(c, 1, (uint64_t)s * 1000000u);
        asked += c->link.power_left != 0u;
    }
    assert(asked == (int)FPVOS_AIR_TRIES && !c->over);
    r->power = 4001; /* a GT Pro that never says what it has, set to 4 W */
    rv_word(c, UNIT, 201, 20);
    join_air(c, 0, 760000000u);
    told = 0;
    for (int s = 761; s < 780; s++) { /* nobody listens at first: it is said when somebody does, once */
        if (s == 776) ui = ui_open();
        r->count++;
        c->link.power_left = 0u;
        join_air(c, 1, (uint64_t)s * 1000000u);
        asked = c->link.power_left ? (c->link.power[0] | c->link.power[1] << 8) : asked;
        if (s >= 776) told += ui_told(ui, FPVOS_AIR_SAY_OVER, &value);
    }
    assert(asked == 101 && c->over == 4000 && told == 1 && value == 4000);
    ui_close(ui);
    settings_are("");
    assert(unlink("assets/" TG_FPVOS_CONF_FILE) == 0);
    (void)landed_none(&f);

    /* the receiver as it starts: a bench command that would send out of the band does not begin to transmit */
    static const struct { const char *width, *ch; int goes; } B[] = { { "--width=40", "--channel=23", 0 }, { "--width=40", "--channel=25", 1 }, { "--width=auto:40", "--channel=23", 1 } };
    for (size_t i = 0; i < sizeof B / sizeof *B; i++) {
        char *av[] = { (char *)"x", (char *)"join", (char *)"--assets=assets", (char *)"--live-tx", (char *)"--no-tx-cal", (char *)B[i].width, (char *)B[i].ch, NULL };
        soc("40000\n");
        memset(&R, 0, sizeof R);
        R.flags = 1u;
        g_stop = 0;
        const int end = cmd_join(7, av);
        assert(B[i].goes ? R.pwr_sets == 1 : end == 2 && R.loads == 0 && R.pwr_sets == 0);
    }
    /* what it goes by, from DJI's country on */
    static const struct { const char *cc, *ch, *air; int goes, mw, to, most, fixed; uint32_t blk; } S[] = {
        { "US", "--channel=25", "--air-power=26", 1, 1000, 5850, 40, 26, FPVOS_TX_REGION_FCC }, { "US", "--channel=15", "--air-power=13", 1, 1000, 5850, 20, 13, FPVOS_TX_REGION_FCC },
        { "DE", "--channel=15", "--air-power=26", 1, 25, 5875, 40, 13, FPVOS_TX_REGION_CE }, { "HR", "--channel=23", "--air-power=19", 1, 25, 5875, 20, 13, FPVOS_TX_REGION_CE },
        { "RU", "--channel=15", "--air-power=19", 1, 25, 5850, 20, 13, FPVOS_TX_REGION_CE }, { "--", "--channel=15", "--air-power=26", 1, 25, 5850, 20, 13, FPVOS_TX_REGION_CE },
        { "DE", "--channel=22", "--air-power=13", 0, 0, 0, 0, 0, 0u }, { "US", "--channel=26", "--air-power=13", 0, 0, 0, 0, 0, 0u }, /* 5695 and 5878 MHz: not even at 5 */
    };
    for (size_t i = 0; i < sizeof S / sizeof *S; i++) {
        char *av[] = { (char *)"x", (char *)"join", (char *)"--assets=assets", (char *)"--live-tx", (char *)"--no-tx-cal", (char *)"--width=auto:40", (char *)S[i].ch, (char *)S[i].air, NULL };
        g_country = S[i].cc;
        memset(&R, 0, sizeof R);
        R.flags = 1u;
        R.region = 99u;
        g_stop = 0;
        const int end = cmd_join(8, av);
        if (!S[i].goes) assert(end == 2 && !R.loads && !R.pwr_sets);
        else assert(R.pwr_sets == 1 && G.region.mw == S[i].mw && G.region.from == 5725 && G.region.to == S[i].to && G.widths.most == S[i].most && G.air_fixed == S[i].fixed);
    }
    g_country = "--";
    /* the bench's probe of a width, the same */
    assert(!setenv("FPVOS_JOIN_RING", "ring", 1) && !setenv("FPVOS_JOIN_RING_N", "16", 1) && !setenv("FPVOS_JOIN_PROBE", "0", 1) && !setenv("FPVOS_JOIN_PROBE_WIDTH", "40", 1));
    static const struct { const char *ch; int goes; } P[] = { { "--channel=23", 0 }, { "--channel=25", 1 } };
    for (size_t i = 0; i < sizeof P / sizeof *P; i++) {
        char *av[] = { (char *)"x", (char *)"join", (char *)"--assets=assets", (char *)"--live-tx", (char *)"--no-tx-cal", (char *)P[i].ch, NULL };
        memset(&R, 0, sizeof R);
        R.flags = 1u;
        g_stop = 0;
        const int end = cmd_join(6, av);
        assert(P[i].goes ? R.pwr_sets == 1 : end == 2 && !R.loads && !R.pwr_sets);
    }
    assert(!unsetenv("FPVOS_JOIN_RING") && !unsetenv("FPVOS_JOIN_RING_N") && !unsetenv("FPVOS_JOIN_PROBE") && !unsetenv("FPVOS_JOIN_PROBE_WIDTH"));
    (void)unlink("ring");
    /* and a bench run without a session tells the air unit its limit, too */
    fly(&f, 1, COOL, 1u, 0u);
    pthread_mutex_lock(&f.c->rx_mu);
    f.c->region = fpvos_region_of("DE");
    r = (ar8030_air_report *)&fpvos_rx_osd(f.c->rx)->air;
    r->temp_c = 50, r->power = 501, r->low_power = 0, r->low_setting = 1, r->count = 1u;
    pthread_mutex_unlock(&f.c->rx_mu);
    pthread_mutex_lock(&f.c->s_mu);
    f.c->link.have_air = 1; /* linked */
    f.c->link.login = 0;
    pthread_mutex_unlock(&f.c->s_mu);
    for (int i = 0; i < 5; i++) {
        usleep(1000000);
        pthread_mutex_lock(&f.c->rx_mu);
        r->count++;
        __atomic_store_n(&f.c->heard_us, join_now_us(), __ATOMIC_RELAXED);
        pthread_mutex_unlock(&f.c->rx_mu);
    }
    f.k.stop = 1;
    pthread_join(f.t, NULL);
    assert(f.c->air.power_tries && (f.c->link.power[0] | f.c->link.power[1] << 8) == 25);
    (void)landed_none(&f);

    /* the region by hand decides for the air unit, also as the receiver starts; our own transmitter keeps DJI's block (none here: CE) */
    static const struct { const char *name, *width, *ch; int goes; } H[] = {
        { "Europe", "--width=40", "--channel=15", 1 }, { "Europe", "--width=40", "--channel=23", 0 }, { "USA and Canada", "--width=40", "--channel=15", 0 },
        { "USA and Canada", "--width=40", "--channel=25", 1 }, { "Other", "--width=40", "--channel=15", 0 }, { "Mars", "--width=40", "--channel=15", 0 },
    };
    for (size_t i = 0; i < sizeof H / sizeof *H; i++) {
        const char *by;
        hand_is(H[i].name);
        char *av[] = { (char *)"x", (char *)"join", (char *)"--assets=assets", (char *)"--live-tx", (char *)"--no-tx-cal", (char *)H[i].width, (char *)H[i].ch, NULL };
        memset(&R, 0, sizeof R);
        R.flags = 1u;
        R.region = 99u;
        g_stop = 0;
        const int end = cmd_join(7, av);
        assert(H[i].goes ? R.pwr_sets == 1 && R.region == FPVOS_TX_REGION_CE : end == 2 && R.loads == 0 && R.pwr_sets == 0);
        const fpvos_region r = join_region_of(i & 1u ? "US" : "CN", &by); /* (Mars: US) */
        assert(r.mw == (!strcmp(H[i].name, "USA and Canada") ? 1000 : 25) && !strcmp(by, !strcmp(H[i].name, "Mars") ? "region file invalid" : H[i].name));
    }
    assert(unlink("assets/" FPVOS_REGION_FILE) == 0);
    assert(unsetenv("FPVOS_SETTINGS") == 0);
}

/* ---- Another program shows what the receiver knows (include/fpvos_front.h) ---- */
static void front_says(const char *what) {
    char text[128];
    snprintf(text, sizeof text, "%sat=%lld\n", what, (long long)(join_now_us() / 1000u));
    put("run/fpvos/front", text);
}
static const char *front_reads(const char *path) {
    static char text[4096];
    FILE *f = fopen(path, "r");
    if (!f) return NULL;
    text[fread(text, 1u, sizeof text - 1u, f)] = 0;
    assert(fclose(f) == 0);
    return text;
}
static void test_front(void) {
    flight f;
    join_front_run r;
    assert(fpvos_hot_note(0) == 0);
    soc("60000\n");
    put("run/fpvos/readings", "left by a crash\n");
    fly(&f, 1, HOT, 3u, 0u);
    join_ctx *c = f.c;
    c->vout = (fpvos_video_out *)(void *)g_video;
    (void)fpvos_setting_video(&c->mode_set); /* it is as set */
    c->strips = fpvos_setting_strips();
    c->session = 1;
    c->channel = 15;
    ((ar8030_osd_parser *)fpvos_rx_osd(c->rx))->screen.count = 1u;
    join_front_start(c, &r);
    assert(r.k.runs);
    usleep(300000);
    assert(!front_reads("run/fpvos/readings")); /* nobody asks */
    for (int i = 0; i < 5; i++) {
        front_says("readings=1\n");
        usleep(300000);
    }
    const char *text = front_reads("run/fpvos/readings");
    assert(text && !strncmp(text, "linked=0\n", 9) && strstr(text, "channel=15\nmhz=5839\n") && strstr(text, "\nwarn=Goggles hot (") && !strstr(text, "armed="));
    text = front_reads("run/fpvos/letters");
    assert(text && !strncmp(text, "at=", 3) && strstr(text, " cols=53 rows=20\n"));
    /* pairing: only from one that has the keys */
    put("run/fpvos/pair", "1");
    front_says("readings=1\n");
    usleep(400000);
    assert(!g_stop);
    front_says("readings=1\nkeys=1\n");
    usleep(400000);
    assert(g_stop && __atomic_load_n(&c->end, __ATOMIC_SEQ_CST) == FPVOS_END_SETTING);
    g_stop = 0;
    __atomic_store_n(&c->end, 0, __ATOMIC_SEQ_CST);
    assert(unlink("run/fpvos/pair") == 0);
    /* the first picture, and that no other comes, are told at once */
    front_says("readings=1\n");
    for (int i = 0, had = 0; i < 6; i++) {
        const uint64_t said = r.k.said_us;
        while (r.k.said_us == said) usleep(1000); /* in step with it */
        if (had) break;
        usleep(200000);
        const uint64_t came = join_now_us();
        __atomic_store_n(&c->last_video_us, came, __ATOMIC_RELAXED);
        usleep(150000);
        assert(strstr(front_reads("run/fpvos/readings"), "\nlast="));
        const uint64_t first = r.k.said_us;
        usleep(480000);
        assert(r.k.said_us > first && r.k.said_us - came < 620000u);
        had = 1;
    }
    __atomic_store_n(&c->last_video_us, 0u, __ATOMIC_RELAXED);
    usleep((FPVOS_FRONT_OLD_MS + 500) * 1000); /* the other program hangs */
    assert(!front_reads("run/fpvos/readings") && !front_reads("run/fpvos/letters"));
    front_says("readings=1\n");
    usleep(1500000);
    assert(front_reads("run/fpvos/readings"));
    pthread_mutex_lock(&c->rx_mu); /* the next link begins: no receiver for a while */
    fpvos_rx *rx = c->rx;
    c->rx = NULL;
    pthread_mutex_unlock(&c->rx_mu);
    front_says("readings=1\n");
    usleep(1200000);
    pthread_mutex_lock(&c->rx_mu);
    c->rx = rx;
    pthread_mutex_unlock(&c->rx_mu);
    join_front_stop(&r);
    assert(!front_reads("run/fpvos/readings") && !front_reads("run/fpvos/letters"));
    c->session = 0; /* --no-session: no thread */
    join_front_start(c, &r);
    assert(!r.k.runs);
    join_front_stop(&r);
    (void)unlink("run/fpvos/front");
    (void)landed(&f, 0, NULL);
    assert(fpvos_hot_note(0) == 0);
}

/* ---- Another program has the screen for a while (include/fpvos_screen.h) ---- */
static int ask(const char *path) {
    const int fd = open(path, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    assert(fd >= 0);
    while (flock(fd, LOCK_EX | LOCK_NB) != 0) usleep(1000); /* it may just be looked at */
    return fd;
}
static int answers(const char *want) { /* NULL: there is none */
    for (int i = 0; i < 100; i++) {
        const char *is = front_reads("run/fpvos/screen");
        if (want ? is && !strcmp(is, want) : !is) return 1;
        usleep(10000);
    }
    return 0;
}
static void picture(join_ctx *c, int key) {
    const uint8_t au[8] = { 0 };
    pthread_mutex_lock(&c->au_mu);
    (void)join_queue(c, au, sizeof au, 1u, join_now_us(), key, 0u, 0u, 1u);
    pthread_mutex_unlock(&c->au_mu);
}
static void *waits(void *arg) { join_screen_wait((join_ctx *)arg); return NULL; }
static void *let_go(void *arg) { usleep(400000); close(*(int *)arg); return NULL; }

static int g_reports = 1, g_link, g_fc = -1;   /* atomic: the air unit says how it is, a few times a second; the control thread has no link to tell of */
static int t_linked(void) { return __atomic_load_n(&g_link, __ATOMIC_SEQ_CST); }
static void *reports(void *arg) {
    join_ctx *c = (join_ctx *)arg;
    while (__atomic_load_n(&g_reports, __ATOMIC_SEQ_CST)) {
        pthread_mutex_lock(&c->rx_mu);
        ((ar8030_air_report *)&fpvos_rx_osd(c->rx)->air)->count++;
        pthread_mutex_unlock(&c->rx_mu);
        heard(c);
        const int fc = __atomic_load_n(&g_fc, __ATOMIC_SEQ_CST);   /* the flight controller answers all the time. -1: it is not asked */
        if (fc >= 0) fc_says(c, (uint8_t)fc);
        usleep(20000);
    }
    return NULL;
}
/* A link, or none. The control thread tells the others once a second: until then there is nothing to be seen of it */
static void link_is(join_ctx *c, int on) {
    __atomic_store_n(&g_link, on, __ATOMIC_SEQ_CST);
    for (int i = 0; i < 1000 && __atomic_load_n(&c->ui_linked, __ATOMIC_RELAXED) != on; i++) usleep(10000);
    assert(__atomic_load_n(&c->ui_linked, __ATOMIC_RELAXED) == on);
}
/* The receiver ends for something, and the session starts the next one. Its control thread is to end each time: if only g_stop were taken back, it would
 * have seen that or not, as the computer's load has it, and nobody would tell of the link any more */
static flight *g_flight;
static void goes_on(join_ctx *c) {
    assert(c == g_flight->c && !g_flight->k.stop);
    if (g_stop) {
        assert(!pthread_join(g_flight->t, NULL));
        g_stop = 0;
        memset(&g_flight->k, 0, sizeof g_flight->k);
        g_flight->k.c = c;
        g_flight->k.t0 = join_now_us();
        assert(!pthread_create(&g_flight->t, NULL, join_ctl_worker, &g_flight->k));
    }
    __atomic_store_n(&c->end, 0, __ATOMIC_SEQ_CST);
}
/* Pairing ends the link: another program gets it only with a unit that is known to be disarmed, or none that may be flying. What was asked for in
 * vain is gone, or it would come true after landing. Returns 1: it was taken */
static int pairs(join_ctx *c) {
    put("run/fpvos/pair", "1");
    front_says("readings=1\nkeys=1\n");
    for (int i = 0; i < 100 && !g_stop && access("run/fpvos/pair", F_OK) == 0; i++) usleep(10000);
    const int taken = g_stop && __atomic_load_n(&c->end, __ATOMIC_SEQ_CST) == FPVOS_END_SETTING;
    assert(taken == g_stop && taken == (access("run/fpvos/pair", F_OK) == 0)); /* taken: the session's to remove */
    (void)unlink("run/fpvos/pair");
    return taken;
}
/* The readings, once they have this line */
static const char *read_with(const char *line) {
    for (int i = 0; i < 30; i++) {
        front_says("readings=1\n");
        usleep(100000);
        const char *text = front_reads("run/fpvos/readings");
        if (text && strstr(text, line)) return text;
    }
    return NULL;
}
/* Bind in the menu: 1 if it can be pressed as the receiver knows it now */
static int may_bind(join_ctx *c) {
    static join_figures k;
    fpvos_ui_link l;
    join_sample(c, &k, &l);
    return !l.linked && l.can_send && !l.pair_no;
}

/* The menu's Bind, on whatever picture of it: 1 when the receiver ends for it */
static int binds(join_ctx *c) {
    join_ui_act(FPVOS_UI_DO_PAIR, c);
    const int is = g_stop && c->end == FPVOS_END_SETTING && unlink("run/fpvos/pair") == 0;
    assert(is || (!g_stop && access("run/fpvos/pair", F_OK) != 0));
    goes_on(c);
    return is;
}

/* The setting HUD, changed on the console or in Home's settings. 1: the receiver ends for it, and the session starts it with the other one */
static int hud_set(join_ctx *c, const char *name) {
    char line[60];
    snprintf(line, sizeof line, "hud_menu=%s\n", name);
    put("hud-setting.new", line);
    assert(rename("hud-setting.new", "hud-setting") == 0);
    for (int i = 0; i < 150 && !g_stop; i++) usleep(10000);
    const int is = g_stop && __atomic_load_n(&c->end, __ATOMIC_SEQ_CST) == FPVOS_END_SETTING;
    assert(is == g_stop);
    goes_on(c);
    return is;
}

static void test_pair(void) {
    flight f;
    join_front_run r;
    pthread_t says;
    fly(&f, 1, COOL, 1u, 0u);
    g_flight = &f;
    join_ctx *c = f.c;
    c->vout = (fpvos_video_out *)(void *)g_video;
    (void)fpvos_setting_video(&c->mode_set);
    c->strips = c->strips_use = fpvos_setting_strips();
    c->session = 1;
    put("hud-setting", "hud_menu=Murmuration\n");
    assert(setenv("FPVOS_SETTINGS", "hud-setting", 1) == 0);
    c->hud_set = fpvos_setting_ui();
    ar8030_air_report *air = (ar8030_air_report *)&fpvos_rx_osd(c->rx)->air;
    __atomic_store_n(&g_reports, 1, __ATOMIC_SEQ_CST);
    link_is(c, 1);
    assert(!pthread_create(&says, NULL, reports, c));
    join_front_start(c, &r);
    assert(r.k.runs);
    usleep(1300000);
    assert(!pairs(c)); /* linked, and nothing says whether it is armed */
    assert(!hud_set(c, "fpvOS") && !hud_set(c, "Murmuration")); /* not known counts as armed */
    const char *text = front_reads("run/fpvos/readings");
    for (int i = 0; i < 30 && !(text && strstr(text, "\nwarn=No pairing: ")); i++) {
        front_says("readings=1\nkeys=1\n");
        usleep(100000);
        text = front_reads("run/fpvos/readings");
    }
    assert(text && strstr(text, "\nwarn=No pairing: "));
    air->low_power = 0, air->low_setting = 1, air->temp_c = 50; /* armed */
    usleep(1300000);
    assert(!pairs(c) && !binds(c)); /* a press that had waited */
    assert(!hud_set(c, "fpvOS")); /* not in the air */
    text = read_with("\narmed=1\n"); /* by its power: that is no word of the flight controller's */
    assert(text && !strstr(text, "fc_armed="));
    fc_says(c, 0);
    text = read_with("\nfc_armed=0\n");
    assert(text && strstr(text, "\narmed=1\n"));
    fc_says(c, 1);
    assert(read_with("\nfc_armed=1\n"));
    usleep(FPVOS_DISARMED_OLD_US + 2u * JOIN_FRONT_SAY_US); /* and the next readings are written */
    text = read_with("\narmed=1\n");
    assert(text && !strstr(text, "fc_armed=")); /* silent since */
    link_is(c, 0); /* and lost so: it flies out there */
    usleep(300000);
    assert(!pairs(c));
    join_front_stop(&r); /* the receiver starts again: another program, that knows nothing of it but the note */
    join_front_start(c, &r);
    assert(r.k.runs);
    usleep(200000);
    assert(!pairs(c) && !may_bind(c) && !binds(c));
    r.may_fly_us -= 71000000u; /* long ago */
    for (int i = 0; i < 300 && !may_bind(c); i++) usleep(10000); /* its next look */
    assert(pairs(c) && may_bind(c));
    c->live_tx = 0; /* a receiver that only listens cannot pair */
    goes_on(c);
    assert(!may_bind(c) && !binds(c));
    c->live_tx = 1;
    assert(may_bind(c) && binds(c));
    assert(!hud_set(c, "Murmuration") && !hud_set(c, "fpvOS")); /* it was lost armed: another HUD waits, however long ago that was */
    link_is(c, 1);
    air->low_power = 1; /* low power: disarmed, or hot. No word of the flight controller's */
    usleep(1300000);
    assert(!pairs(c) && !hud_set(c, "Murmuration") && !hud_set(c, "fpvOS"));
    __atomic_store_n(&g_fc, 1, __ATOMIC_SEQ_CST);
    usleep(200000);
    assert(!pairs(c) && !hud_set(c, "Murmuration") && !hud_set(c, "fpvOS")); /* and that one says armed */
    __atomic_store_n(&g_fc, 0, __ATOMIC_SEQ_CST);
    usleep(1300000);
    assert(!g_stop); /* what was changed in the air waits for the next start: no break in the picture on landing */
    assert(pairs(c));
    goes_on(c);
    assert(!hud_set(c, "Murmuration") && hud_set(c, "fpvOS"));
    assert(!hud_set(c, "fpvOS")); /* once is enough */
    __atomic_store_n(&g_fc, -1, __ATOMIC_SEQ_CST);
    usleep(FPVOS_DISARMED_OLD_US + 200000);
    assert(!hud_set(c, "Murmuration") && !hud_set(c, "fpvOS")); /* silent since: not known */
    __atomic_store_n(&g_fc, 0, __ATOMIC_SEQ_CST);
    usleep(200000);
    __atomic_store_n(&c->end, 0, __ATOMIC_SEQ_CST);
    r.may_fly_us -= 71000000u; /* its first second, in which that was not known yet, is long ago too */
    link_is(c, 0); /* and switched off so */
    usleep(300000);
    assert(pairs(c));
    goes_on(c);
    __atomic_store_n(&g_fc, -1, __ATOMIC_SEQ_CST);
    assert(!hud_set(c, "Murmuration") && hud_set(c, "fpvOS")); /* disarmed to the last */
    join_front_stop(&r);
    __atomic_store_n(&g_reports, 0, __ATOMIC_SEQ_CST);
    assert(!pthread_join(says, NULL));
    __atomic_store_n(&g_reports, 1, __ATOMIC_SEQ_CST);
    __atomic_store_n(&c->ui_linked, 0, __ATOMIC_RELAXED);
    c->session = 0;
    assert(unsetenv("FPVOS_SETTINGS") == 0 && unlink("hud-setting") == 0);
    (void)landed(&f, 0, NULL);
}

/* What DJI's UI was told last */
static int osd_shows(int fd, const char *word) {
    static fpvos_osd_msg m, last;
    while (recv(fd, &m, sizeof m, 0) >= (ssize_t)FPVOS_OSD_HEADER) if (m.type == FPVOS_OSD_SCREEN) last = m;
    return memcmp(last.cell[3], word, strlen(word)) == 0;
}
/* The receiver's queue: in order, whatever waits, and after the lock phase only the few places in memory that are used */
static uint32_t queue_kb(const join_ctx *c) {
    static unsigned char in[JOIN_RXQ_SLOTS * S2_FIQ_SLOT_BYTES / 4096u];
    const size_t page = (size_t)sysconf(_SC_PAGESIZE), n = (size_t)JOIN_RXQ_SLOTS * S2_FIQ_SLOT_BYTES / page;
    uint32_t pages = 0u;
    assert(mincore(c->rxq, n * page, in) == 0);
    for (size_t i = 0; i < n; i++) pages += in[i] & 1u;
    return pages * (uint32_t)(page / 1024u);
}
static void test_queue(void) {
    flight f;
    fly(&f, 0, COOL, 0u, 0u);
    join_ctx *c = f.c;
    static uint8_t slot[S2_FIQ_SLOT_BYTES];
    const uint32_t len = 61440u;
    memcpy(slot + 28u, &len, 4u);
    c->rxq_tail = c->rxq_head; /* fly() brought one */
    uint32_t put_in = 0u, taken = 0u;
    for (int round = 0; round < 2; round++) { /* the second: another link */
        c->rxq_live = 0;
        for (; put_in - taken < JOIN_RXQ_SLOTS; put_in++) memcpy(slot + 64u, &put_in, 4u), join_enqueue(c, slot);
        for (uint32_t waits = 0u; waits < 4000u; waits++) {
            const uint32_t left = waits < 200u ? JOIN_RXQ_SLOTS - 1u - waits : waits < 3000u ? (waits * 7u) % 60u : 0u; /* so many wait on */
            while (put_in - taken > left) {
                uint32_t is;
                pthread_mutex_lock(&c->q_mu);
                memcpy(&is, c->rxq + (size_t)join_rxq_place(c, c->rxq_tail) * S2_FIQ_SLOT_BYTES + 64u, 4u);
                assert(is == taken++);
                if (++c->rxq_tail == c->rxq_head) join_rxq_empty(c);
                pthread_mutex_unlock(&c->q_mu);
            }
            if (waits == 256u) c->rxq_live = 1;
            if (put_in - taken < 60u || waits < 200u) memcpy(slot + 64u, &put_in, 4u), join_enqueue(c, slot), put_in++;
        }
        assert(!c->rxq_ovf);
        const uint32_t kb = queue_kb(c);
        printf("the queue: %u KB in memory of %u\n", kb, JOIN_RXQ_SLOTS * S2_FIQ_SLOT_BYTES / 1024u);
        assert(kb <= JOIN_RXQ_LIVE * S2_FIQ_SLOT_BYTES / 1024u);
    }
    (void)landed(&f, 0, NULL);
}

/* The flight controller's OSD: silence takes it off the screen, whoever draws it, and the next data brings it back */
static void test_osd(void) {
    flight f;
    join_front_run r;
    const int fd = ui_open();
    fly(&f, 1, COOL, 1u, 0u);
    join_ctx *c = f.c;
    c->vout = (fpvos_video_out *)(void *)g_video;
    (void)fpvos_setting_video(&c->mode_set);
    c->strips = c->strips_use = fpvos_setting_strips();
    c->session = 1;
    static ar8030_osd_screen s;
    memcpy(s.cell[3], "DISARMED", 8u);
    s.count = 1u;
    join_front_start(c, &r);
    assert(r.k.runs);
    static const struct { const char *front; int shown_ms, off_ms; } T[] = { { "", 3300, 3800 }, { "osd=5\n", 5300, 5800 }, { "osd=off\n", 9000, 0 }, { "", 3300, 3800 } };
    for (size_t i = 0; i < sizeof T / sizeof *T; i++) {
        pthread_mutex_lock(&c->rx_mu);
        ((ar8030_osd_parser *)fpvos_rx_osd(c->rx))->screen = s;
        join_on_osd(&s, c);
        pthread_mutex_unlock(&c->rx_mu);
        const uint64_t t0 = join_now_us();
        for (int ms = 0; ms <= (T[i].off_ms ? T[i].off_ms : T[i].shown_ms); ms += 100) {
            char text[40];
            snprintf(text, sizeof text, "readings=1\n%s", T[i].front);
            front_says(text);
            const int now = (int)((join_now_us() - t0) / 1000u);
            const int shown = osd_shows(fd, "DISARMED");
            heard(c);
            if (now < T[i].shown_ms) assert(shown == 1);
            else if (T[i].off_ms && now >= T[i].off_ms) assert(!shown);
            usleep(100000);
        }
        if (T[i].off_ms) assert(!osd_shows(fd, "DISARMED"));
        const char *text = front_reads("run/fpvos/letters");
        assert(text && atoll(text + 3) <= (long long)(t0 / 1000u)); /* when it came, not when it was written */
    }
    join_front_stop(&r);
    c->session = 0;
    assert(!g_stop);
    (void)landed(&f, 0, NULL);
    ui_close(fd);
}

/* A reply's digital level: the power was solved for 500, and nothing louder is taken */
static void test_level(void) {
    static const struct { const char *say; float is; } k[] = { { "500", 500.0f }, { "20", 20.0f }, { "501", 0.0f }, { "2000", 0.0f }, { "19", 0.0f }, { "", 0.0f }, { "nan", 0.0f } };
    for (size_t i = 0; i < sizeof k / sizeof *k; i++) {
        float rms = 0.0f;
        assert(join_rms(k[i].say, &rms) == (k[i].is > 0.0f) && rms == k[i].is);
    }
    char *loud[] = { (char *)"fpvos_view", (char *)"join", (char *)"--assets=assets", (char *)"--live-tx", (char *)"--tx-rms=501", NULL };
    assert(cmd_join(5, loud) == 2);
}

/* The radio's start hangs: DJI's screen comes back after a while, and the status says why. One that goes well keeps it hidden */
static void test_start_hangs(void) {
    join_start_watch w;
    join_ctx *c = calloc(1, sizeof *c); /* no other thread of the receiver runs yet */
    assert(c);
    c->channel = 15;
    c->end = FPVOS_END_STOPPED;
    c->session = 1;
    const char *hide = "run/display/gui_hide";
    (void)mkdir("run/display", 0755);
    fpvos_session_status_on();
    assert(fpvos_video_lease(0) == 0 && fpvos_lock_held(hide));
    join_start_begin(&w, c);
    usleep(100000);
    join_start_end(&w); /* in time */
    usleep(900000);
    assert(fpvos_lock_held(hide) && !g_stop && c->end == FPVOS_END_STOPPED);
    join_start_begin(&w, c);
    usleep(400000);
    assert(fpvos_lock_held(hide));
    for (int i = 0; i < 200 && fpvos_lock_held(hide); i++) usleep(20000);
    assert(!fpvos_lock_held(hide));
    for (int i = 0; i < 100 && !g_stop; i++) usleep(20000);
    const char *text = front_reads("run/fpvos/status");
    assert(g_stop && c->end == FPVOS_END_RADIO && text && strstr(text, "Not started") && strstr(text, "The radio did not start"));
    join_start_end(&w); /* it came back after all: once is enough */
    fpvos_video_lease_end();
    g_stop = 0;
    __atomic_store_n(&c->end, FPVOS_END_STOPPED, __ATOMIC_SEQ_CST);
    free(c);
}

static void test_screen(void) {
    flight f;
    join_front_run r;
    pthread_t au;
    soc("60000\n");
    put("run/fpvos/screen", "lent"); /* left by one that crashed */
    fly(&f, 1, COOL, 1u, 0u);
    join_ctx *c = f.c;
    c->vout = (fpvos_video_out *)(void *)g_video;
    c->session = 1;
    ar8030_air_report *air = (ar8030_air_report *)&fpvos_rx_osd(c->rx)->air;
    c->mode_rate = fpvos_setting_video(&c->mode_set); /* or it starts anew by itself */
    c->strips = c->strips_use = fpvos_setting_strips();
    assert(!pthread_cond_init(&c->au_cv, NULL) && !pthread_create(&au, NULL, join_au_worker, c));
    c->au_run = 1;
    join_front_start(c, &r);
    assert(r.k.runs && answers(NULL) && !V.lends && !V.takes);

    picture(c, 1);
    usleep(100000);
    assert(V.fed == 1);
    picture(c, 0); /* in the decoder's hand, and one that waits */
    picture(c, 0);
    /* nothing says whether it is armed: not. Known to be disarmed: yes */
    int fd = ask("run/fpvos/lend");
    assert(answers("kept") && !V.lends);
    close(fd);
    assert(answers(NULL));
    air->low_power = 1, air->low_setting = 1, air->temp_c = 50;
    __atomic_store_n(&g_fc, 0, __ATOMIC_SEQ_CST);
    pthread_t says;
    assert(!pthread_create(&says, NULL, reports, c));
    usleep(1300000);
    fd = ask("run/fpvos/lend");
    assert(answers("kept") && !V.lends); /* no link */
    close(fd);
    link_is(c, 1);
    usleep(1300000);
    fd = ask("run/fpvos/lend");
    assert(answers("lent") && V.lends == 1 && !V.keep);
    link_is(c, 0); /* lost: there is no picture to miss */
    usleep(300000);
    assert(answers("lent"));
    link_is(c, 1);
    const int fed = V.fed;
    assert(fed <= 3 && c->auq_head == c->auq_tail);
    picture(c, 1);
    usleep(100000);
    assert(V.fed == fed);
    pthread_mutex_lock(&c->au_mu); /* another video mode: it waits, for no decoder may begin now */
    c->again = 2;
    pthread_cond_broadcast(&c->au_cv);
    pthread_mutex_unlock(&c->au_mu);
    usleep(200000);
    assert(V.fed == fed && !V.agains);
    V.no_take = 1;
    close(fd);
    usleep(200000);
    assert(V.takes >= 2 && c->lent && !V.agains && answers("lent")); /* the plane is not free yet */
    V.no_take = 0;
    assert(answers(NULL) && !c->lent);
    usleep(100000);
    assert(V.agains == 1 && !c->again);
    picture(c, 0);
    usleep(50000);
    assert(V.fed == fed); /* from a keyframe on */
    picture(c, 1);
    usleep(100000);
    assert(V.fed == fed + 1);

    /* armed: not, and not any more */
    __atomic_store_n(&g_fc, 1, __ATOMIC_SEQ_CST); /* though it is hot, and so at low power */
    usleep(100000);
    fd = ask("run/fpvos/lend");
    assert(answers("kept") && V.lends == 1);
    close(fd);
    assert(answers(NULL));
    __atomic_store_n(&g_fc, 0, __ATOMIC_SEQ_CST);
    fd = ask("run/fpvos/lend");
    assert(answers("lent") && V.lends == 2);
    __atomic_store_n(&g_fc, 1, __ATOMIC_SEQ_CST);
    assert(answers("kept"));
    usleep(100000);
    assert(!c->lent);
    picture(c, 0);
    usleep(50000);
    assert(V.fed == fed + 1); /* from a keyframe on, here too */
    close(fd);
    assert(answers(NULL));

    /* DJI's camera view: armed all the same, with the lease; not while the goggles record */
    fd = ask("run/fpvos/away");
    assert(pwrite(fd, "       17\n", 10u, 0) == 10 && answers("away 17") && V.lends == 3 && V.keep);
    assert(pwrite(fd, "       18\n", 10u, 0) == 10 && answers("away 18") && V.lends == 3 && ftruncate(fd, 0) == 0 && answers("away"));
    usleep(100000);
    assert(V.others == FPVOS_OTHERS_BACK);
    close(fd);
    assert(answers(NULL));
    usleep(100000);
    assert(!V.others);
    put("run/fpvos/recording", "");
    fd = ask("run/fpvos/away");
    assert(answers("kept") && V.lends == 3);
    close(fd);
    assert(answers(NULL) && unlink("run/fpvos/recording") == 0);
    V.no_lend = -1; /* the video output cannot */
    fd = ask("run/fpvos/away");
    assert(answers("kept") && !c->lent);
    close(fd);
    V.no_lend = 0;
    assert(answers(NULL));

    /* the receiver ends meanwhile, and the next one waits before it opens anything */
    fd = ask("run/fpvos/away");
    assert(answers("away"));
    join_front_stop(&r);
    assert(answers("away"));
    pthread_t t;
    assert(!pthread_create(&t, NULL, let_go, &fd));
    const uint64_t t0 = join_now_us();
    join_screen_wait(c);
    assert(join_now_us() - t0 >= 300000u && answers(NULL) && !pthread_join(t, NULL));
    fpvos_video_lease_end();
    /* DJI's UI is hidden meanwhile, but by whom the screen is lent to, not by us */
    (void)mkdir("run/display", 0755);
    fd = ask("run/fpvos/away");
    int lend = ask("run/fpvos/lend");
    assert(!pthread_create(&t, NULL, waits, c));
    assert(answers("away") && fpvos_lock_held("run/display/gui_hide"));
    close(fd);
    assert(answers("lent"));
    assert(!fpvos_lock_held("run/display/gui_hide"));
    close(lend);
    assert(!pthread_join(t, NULL) && answers(NULL) && fpvos_lock_held("run/display/gui_hide"));
    fpvos_video_lease_end();
    assert(!fpvos_lock_held("run/display/gui_hide"));
    /* another program has it for longer than DJI's camera view may: it still waits, and nothing has ended it. Then the view, which does not close:
     * the receiver ends with that reason, and nobody reads an answer of one that is gone */
    lend = ask("run/fpvos/lend");
    assert(!pthread_create(&t, NULL, waits, c));
    usleep((JOIN_VIEW_MS + 700) * 1000);
    assert(answers("lent") && !g_stop && c->end == FPVOS_END_STOPPED);
    fd = ask("run/fpvos/away"); /* its time begins now */
    close(lend);
    const uint64_t t1 = join_now_us();
    assert(!pthread_join(t, NULL));
    const uint64_t took = join_now_us() - t1;
    assert(took >= (JOIN_VIEW_MS - 300) * 1000u && took < (JOIN_VIEW_MS + 1500) * 1000u);
    assert(g_stop == JOIN_STOP_LINK && c->end == FPVOS_END_VIEW && answers(NULL));
    close(fd);
    g_stop = 0;
    c->end = FPVOS_END_STOPPED;
    fpvos_video_lease_end();

    pthread_mutex_lock(&c->au_mu);
    c->au_done = 2;
    pthread_cond_broadcast(&c->au_cv);
    pthread_mutex_unlock(&c->au_mu);
    assert(!pthread_join(au, NULL));
    __atomic_store_n(&g_reports, 0, __ATOMIC_SEQ_CST);
    __atomic_store_n(&c->ui_linked, 0, __ATOMIC_RELAXED);
    assert(!pthread_join(says, NULL));
    c->session = 0;
    c->au_run = 0;
    assert(!g_stop);
    (void)landed(&f, 0, NULL);
}

/* A session that gives no memory, or whose word is not valid, and the pilot chooses another channel: what the band leaves room for there counts as before,
 * and the receiver does not end */
static void test_width_unsure(void) {
    flight f;
    fly(&f, 0, COOL, 1u, 0u);
    f.k.stop = 1;
    pthread_join(f.t, NULL);
    join_ctx *c = f.c;
    c->session = 1;
    c->data = "assets";
    c->region = fpvos_region_of("US");
    g_stop = 0;
    for (int i = 0; i < 2 * FPVOS_NCH; i++) {
        c->channel = FPVOS_CH[i / 2].index;
        c->place = (fpvos_place){ .begun = 1, .chosen = FPVOS_CH_AUTO, .links = c->link.links };
        rv_word(c, 0u, 25, 20);
        if (i & 1) c->mine.words = (fpvos_keep_words){ 0 }, c->mine.mhz = 20;
        const int fits = join_width_fits(c, 20);
        fpvos_width_init(&c->widths, fits, 0);
        c->width = fits == 5 ? 20 : fits;
        for (int k = 0; k < 4; k++) {
            settings_are(k & 1 ? "max_bandwidth=40 MHz\n" : "rubbish");
            join_width_setting(c);
            assert(!g_stop && c->widths.most == fits);
        }
    }
    settings_are("");
    c->session = 0;
    (void)landed_none(&f);
}

/* The end: DJI's firmware is put back, but for one case: our session is gone, and a home screen asks for us */
static void test_radio_back(void) {
    char boot[64];
    static const struct { int session, gone, home; const char *source, *end; int back, view, never; } k[] = {
        { 1, 0, 1, "fpvos", "\n", 1 },   /* the session ends it */
        { 1, 1, 1, "fpvos", "\n", 0 },
        { 1, 1, 1, "none", "\n", 1 },
        { 1, 1, 1, "analog", "\n", 1 },
        { 1, 1, 1, "fpvos", "", 1 },     /* not whole */
        { 1, 1, 0, "fpvos", "\n", 1 },   /* no home screen that decides */
        { 0, 1, 1, "fpvos", "\n", 1 },   /* by hand, on the bench */
        { 1, 0, 1, "fpvos", "\n", 0, 1 }, /* DJI's camera view stayed open: the radio was never taken */
        { 1, 0, 1, "fpvos", "\n", 0, 0, 1 }, /* told to end while it waited for that: neither */
        { 1, 0, 1, "analog", "\n", 0, 0, 1 },
        { 1, 1, 0, "none", "\n", 0, 0, 1 },
        { 0, 0, 1, "fpvos", "\n", 1, 0, 1 }, /* by hand: always */
    };
    assert(fpvos_boot_read(boot, sizeof boot) == 0);
    boot[strcspn(boot, "\n")] = 0;
    (void)mkdir("run/radio", 0755);
    static join_ctx c;
    for (size_t i = 0; i < sizeof k / sizeof k[0]; i++) {
        char text[300];
        snprintf(text, sizeof text, "boot=%s\nseq=3\nsource=%s\nup=1\nchannel=CH 15\nmhz=5839%s", boot, k[i].source, k[i].end);
        put("run/radio/want", text);
        if (k[i].home) put("by_home", ""); else (void)unlink("by_home");
        c.session = k[i].session;
        c.end = k[i].view ? FPVOS_END_VIEW : FPVOS_END_STOPPED;
        c.parent = k[i].gone ? getppid() + 1 : getppid();
        g_never = k[i].never;
        const int was = R.leaves;
        join_radio_back(&c);
        if (R.leaves - was != k[i].back) { printf("the radio at the end, case %zu: given back %d times\n", i, R.leaves - was); abort(); }
    }
    g_never = 0;
    (void)unlink("by_home"), (void)unlink("run/radio/want");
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
    test_next_link();
    test_flight();
    test_region();
    test_frames();
    test_front();
    test_level();
    test_queue();
    test_pair();
    test_osd();
    test_screen();
    test_width_unsure();
    test_start_hangs();
    test_radio_back();
    printf("fpvos_join_heat_test: ok\n");
    return 0;
}
