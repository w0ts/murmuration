/*
 * fpvos_relink_test.c — cmd_join() of a session with stand-ins for the radio, the receiver and the screen (Linux only: the radio's note needs /proc).
 *
 * The air unit goes away and comes back: the radio is loaded anew and has to be set up to transmit each time, while the screen stays. The radio
 * here forgets all it was told when it is loaded, as the real one.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define _GNU_SOURCE
#undef NDEBUG
#include <assert.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "fpvos_ui.h"
#include "fpvos_channels.h"
#include "fpvos_hud.h"
#include "fpvos_reply_loop.h"
#include "fpvos_rx.h"
#include "fpvos_session.h"
#include "fpvos_tx_cal.h"
#include "fpvos_view_internal.h"
#include "s2_loader.h"
#include "video_out.h"

volatile sig_atomic_t g_stop;
static char g_dir[64];
const char *fpvos_run_root(void) { return g_dir; }

static struct {
    int loads, stocks, opens, closes, links;   /* how often: ours loaded, DJI's back, the screen, links that streamed */
    int on, inited, powered, width_image;      /* of the radio as it is now */
    int fails_from;                            /* that load and those after it do not work, 0: all do */
    int air;                                   /* there is one to hear */
    int unheard;                               /* streams that found nothing */
    int stop_at;                               /* the user ends it during this link, 0: never */
    int change_at;                             /* after so many streams with nothing to hear the video setting changes */
    uint32_t tx_mode;                          /* times the modem was told to control our power */
    int huds;                                  /* it was started so often */
    int fed;                                   /* pictures the decoder got */
    uint64_t bursts;
    fpvos_rx_config cfg;
} T;

static uint64_t now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000u + (uint64_t)t.tv_nsec / 1000000u;
}

static void put(const char *name, const char *text) {
    char p[128];
    snprintf(p, sizeof p, "%s/%s", g_dir, name);
    FILE *f = fopen(p, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}

/* ---- the HUD ---- */

static fpvos_hud_sample g_hud;
static void *g_hud_ctx;
void fpvos_hud_start(const char *root, fpvos_hud_sample sample, void *ctx, fpvos_hud_settings set) { (void)root; (void)set; g_hud = sample; g_hud_ctx = ctx; T.huds++; }
void fpvos_hud_leave(void) { }
void fpvos_hud_stop(void) { g_hud = NULL; }
int fpvos_hud_battery_known(void) { return 0; }

/* ---- the radio ---- */

int s2_radio_load_volatile(const s2_load_plan *p, const volatile int *stop) {
    assert(p->ap && p->l1c && p->cp && !*stop && !T.on);
    T.loads++;
    fpvos_hud_in in;
    memset(&in, 0, sizeof in);
    g_hud(&in, g_hud_ctx);
    assert(!in.video && !in.levels && in.quality == 0); /* nothing of the last link */
    T.inited = T.powered = T.width_image = 0;
    if (T.fails_from && T.loads >= T.fails_from) return -1;
    T.on = 1;
    return 0;
}
int s2_radio_stock(int wait) { (void)wait; T.on = 0; T.stocks++; return 0; }
int s2_bridge_tune_5g(uint32_t mhz, uint32_t bw, s2_rx_stats *out, int ms) { (void)mhz; (void)bw; (void)out; (void)ms; return T.on ? 0 : -1; }
int s2_bridge_set_ant_sw(uint32_t b2, uint32_t flags, uint32_t gain, struct fpvos_l1c_tx_tlm *out, int ms) { (void)b2; (void)flags; (void)gain; (void)out; (void)ms; return T.on ? 0 : -1; }
uint32_t s2_detect_region_block(char cc[4]) { memcpy(cc, "DE", 3); return 0; }
int s2_bridge_tx_pwr_stage_region(uint32_t r, int ms) { (void)r; (void)ms; return 0; }
int s2_bridge_tx_pwr_init(uint32_t r, int32_t cap, struct fpvos_l1c_tx_tlm *out, int ms) { (void)r; (void)cap; (void)out; (void)ms; T.inited = T.on; return T.on ? 0 : -1; }
int fpvos_tx_cal_run(uint8_t lane, int32_t gain, int verbose, fpvos_tx_cal_result *out) { (void)lane; (void)gain; (void)verbose; (void)out; return 0; }
int s2_bridge_tx_pwr_set(uint32_t khz, uint8_t ant, uint8_t mode, uint8_t mimo, uint8_t papr, int8_t hdb, uint8_t lpf, int dry, struct fpvos_l1c_tx_tlm *out, int ms) {
    (void)khz; (void)ant; (void)mode; (void)mimo; (void)papr; (void)hdb; (void)lpf; (void)ms;
    memset(out, 0, sizeof *out);
    T.powered = T.inited && !dry;
    return T.powered ? 0 : -1;
}
int s2_bridge_tx_pwr_query(struct fpvos_l1c_tx_tlm *out, int ms) { (void)out; (void)ms; return -1; }
int s2_bridge_read_shm(uint32_t at, void *out, size_t n, int ms) { (void)at; (void)out; (void)n; (void)ms; return -1; }
int s2_bridge_write_shm(uint32_t at, const void *d, size_t n, int ms) { (void)at; (void)d; (void)n; (void)ms; return 0; }
int s2_bridge_l1c_stat(s2_l1c_stat *out, int ms) { (void)out; (void)ms; return -1; }
int s2_bridge_tx_info(s2_tx_info *out, int ms) { (void)ms; memset(out, 0, sizeof *out); return 0; }
int s2_bridge_tx_stage_at(uint32_t at, const void *d, size_t n, int ms) { (void)at; (void)d; (void)n; (void)ms; return 0; }
int s2_bridge_sched_config(const s2_sched_cfg *c, s2_sched_tlm *out, int ms) { (void)ms; (void)out; assert(c->flags & S2_SCHED_F_LIVE); return 0; }
int s2_bridge_sched_start(uint32_t tx, uint32_t frac, uint32_t seq, s2_sched_tlm *out, int ms) { (void)tx; (void)frac; (void)out; (void)ms; assert(seq == 0u); return 0; }
int s2_bridge_sched_stop(s2_sched_tlm *out, int ms) { (void)out; (void)ms; return 0; }
int s2_bridge_sched_ready(uint32_t slot, uint32_t seq, s2_sched_tlm *out, int ms) { (void)slot; (void)seq; (void)out; (void)ms; return 0; }
uint32_t s2_bridge_dsp_maps(const uint32_t *m, size_t n) { (void)m; (void)n; return 1u; }
uint32_t s2_bridge_burst_sym0(const uint32_t *row, size_t n) { (void)row; (void)n; return 4u; }
int s2_bridge_burst_check(void) { return 0; }
void s2_dsp_image_report(void) { }
int fpvos_dsp_image_load(void) { assert(T.on); return 0; }
int fpvos_burst_image_load(int m) { assert(T.on && m == 4); T.width_image = 1; return 0; }
void s2_fiq_slot_copy(uint8_t d[S2_FIQ_SLOT_BYTES], const uint8_t s[S2_FIQ_SLOT_BYTES]) { memcpy(d, s, S2_FIQ_SLOT_BYTES); }
void s2_sched_tlm_from_slot(const uint8_t s[S2_FIQ_SLOT_BYTES], s2_sched_tlm *out) { (void)s; memset(out, 0, sizeof *out); }

static uint8_t *image(size_t *n) { *n = 4096u; return calloc(1, 4096u); }
int fpvos_tx_parse_region(const char *s, uint32_t *blk, int *is_auto, char cc[4]) { (void)s; (void)cc; *blk = 0u; *is_auto = 1; return 0; }
void fpvos_tx_fmt_reject(uint32_t mask, char *out, size_t cap) { snprintf(out, cap, "%x", mask); }
uint8_t *fpvos_load_ap_image(size_t *n) { return image(n); }
uint8_t *fpvos_load_l1c_image(size_t *n) { return image(n); }
uint8_t *fpvos_load_cp_image(size_t *n) { return image(n); }

int s2_bridge_stream_fiq_cb(uint32_t ant, uint32_t n, s2_fiq_slot_cb cb, void *ctx, const volatile int *stop, uint32_t *out, int ms) {
    (void)ant; (void)cb; (void)ctx; (void)stop; (void)ms;
    assert(T.on);
    if (!T.air && ++T.unheard == T.change_at) put(TG_FPVOS_VIDEO_FILE, "1280x720@60\n");
    *out = n;
    return 0;
}

int s2_bridge_stream_duplex(uint32_t ant, uint32_t n, s2_fiq_slot_cb cb, void *ctx, s2_duplex_pull_cb pull, void *pull_ctx, const volatile int *stop, uint32_t *out, int ms) {
    static uint8_t slot[S2_FIQ_SLOT_BYTES];
    const uint64_t t0 = now_ms();
    (void)ant; (void)ms;
    *out = 0u;
    if (n != S2_DUPLEX_CONTINUOUS) { /* the search */
        T.bursts += (uint64_t)T.air;
        return 0;
    }
    assert(T.powered && T.width_image); /* else the real one does not transmit, and the air unit never logs in */
    T.links++;
    memset(slot, 0, sizeof slot);
    memset(slot + S2_FIQ_LEVELS_OFF, 50, 4u);
    const uint8_t au[8] = { 0 };
    const int fed = T.fed;
    T.cfg.on_au(au, sizeof au, 0, T.cfg.cb_ctx);
    usleep(20000);
    assert(T.fed == fed + (T.links == 1)); /* a picture that builds on the last link's is not for the decoder */
    T.cfg.on_au(au, sizeof au, 1, T.cfg.cb_ctx);
    T.cfg.on_au(au, sizeof au, 0, T.cfg.cb_ctx);
    while (!*stop) {
        s2_duplex_pkt pk;
        memset(&pk, 0, sizeof pk);
        if (pull(pull_ctx, &pk) && pk.op == S2_DUPLEX_OP_SAY) {
            const uint32_t done = pk.a0 >> 16;
            memcpy(slot + S2_FIQ_SAY_OFF, &done, sizeof done);
            T.tx_mode += (pk.a0 & 0xffu) == FPVOS_SAY_TX_MODE;
        }
        assert(cb(slot, ctx) == 0);
        ++*out;
        if (now_ms() - t0 < 1500u) T.bursts++; /* then the air unit is gone */
        else if (T.links == T.stop_at) g_stop = 1;
        usleep(1000);
    }
    usleep(20000);
    assert(T.fed >= fed + 2);
    return 0;
}

/* ---- the receiver ---- */

struct fpvos_rx { ar8030_rhythm_tracker rhythm; ar8030_osd_parser osd; int known, probe; };
fpvos_rx *fpvos_rx_create(const fpvos_rx_config *cfg) {
    fpvos_rx *rx = calloc(1, sizeof *rx);
    assert(rx);
    rx->rhythm.cycle_ticks = AR8030_TDD_CYCLE_5M_US * 122.88;
    rx->osd.air.strips = -1;
    rx->probe = cfg->mode_2m5;
    if (!cfg->mode_2m5) T.cfg = *cfg, T.bursts = 0u;
    return rx;
}
void fpvos_rx_destroy(fpvos_rx *rx) { free(rx); }
void fpvos_rx_use_air(fpvos_rx *rx, uint8_t id) { (void)id; rx->known = 1; }
int fpvos_rx_use_search(fpvos_rx *rx, int on) { (void)on; return rx->known; }
int fpvos_rx_searches(const fpvos_rx *rx) { return rx->known; }
int fpvos_rx_takes_resampled(const fpvos_rx *rx) { return rx->known; }
void fpvos_rx_use_bins(fpvos_rx *rx, int how) { (void)rx; (void)how; }
void fpvos_rx_maps(const fpvos_rx *rx, uint32_t out[FPVOS_MAPS_WORDS]) { (void)rx; memset(out, 0, 4u * FPVOS_MAPS_WORDS); }
void fpvos_rx_use_maps(fpvos_rx *rx, uint32_t at) { (void)rx; (void)at; }
int fpvos_rx_next_order(fpvos_rx *rx, fpvos_rx_order *o) { (void)rx; (void)o; return 0; }
size_t fpvos_rx_order_notes(const fpvos_rx *rx, uint32_t *said, char *out, size_t n) { (void)rx; (void)said; (void)out; (void)n; return 0; }
int fpvos_rx_push_slot_at(fpvos_rx *rx, const uint8_t slot[S2_FIQ_SLOT_BYTES], int64_t ns) { (void)rx; (void)slot; (void)ns; return 0; }
int64_t fpvos_rx_host_ns(void) { return 0; }
int fpvos_rx_unwrap_now(const fpvos_rx *rx, uint32_t lin, int64_t *t) { (void)rx; *t = lin; return 0; }
const ar8030_osd_parser *fpvos_rx_osd(const fpvos_rx *rx) { return &rx->osd; }
const ar8030_air_times *fpvos_rx_air_times(const fpvos_rx *rx) { (void)rx; return NULL; }
ar8030_picture_mode fpvos_rx_picture_mode(const fpvos_rx *rx) { (void)rx; return (ar8030_picture_mode){ 1920, 1080, 60 }; }
const ar8030_rhythm_tracker *fpvos_rx_rhythm(const fpvos_rx *rx) {
    ((fpvos_rx *)(uintptr_t)rx)->rhythm.locked = T.air;
    return &rx->rhythm;
}
void fpvos_rx_get_stats(const fpvos_rx *rx, fpvos_rx_stats *out) {
    memset(out, 0, sizeof *out);
    out->air = rx->osd.air;
    out->rhythm_locked = !rx->probe && T.air;
    out->bursts_locked = rx->probe ? 0u : T.bursts;
}

/* ---- the screen ---- */

struct fpvos_video_out { int x; };
static struct fpvos_video_out g_out;
fpvos_video_out *fpvos_video_open(int codec, int w, int h, int hide, int strips) { (void)codec; (void)hide; (void)strips; assert(w == 1920 && h == 1080); T.opens++; return &g_out; }
void fpvos_video_close(fpvos_video_out *v) { (void)v; T.closes++; }
int fpvos_video_submit_au(fpvos_video_out *v, const uint8_t *au, size_t n, uint64_t pts) { (void)v; (void)au; (void)n; (void)pts; __atomic_fetch_add(&T.fed, 1, __ATOMIC_SEQ_CST); return 0; }
int fpvos_video_submit_strip(fpvos_video_out *v, unsigned k, unsigned o, const uint8_t *au, size_t n, uint64_t pts) { (void)v; (void)k; (void)o; (void)au; (void)n; (void)pts; assert(0); return -1; }
void fpvos_video_show_ui(fpvos_video_out *v, int show) { (void)v; assert(show); }
int fpvos_video_strips_failed(const fpvos_video_out *v) { (void)v; return 0; }
uint32_t fpvos_video_strips_joined(const fpvos_video_out *v) { (void)v; return 0; }
int fpvos_video_again(fpvos_video_out *v, int c, int w, int h, int s) { (void)v; (void)c; (void)w; (void)h; (void)s; assert(0); return -1; }
int fpvos_video_decoder_failed(const fpvos_video_out *v) { (void)v; return 0; }
int fpvos_video_open_failed_decoder(void) { return 0; }
void fpvos_video_stats(const fpvos_video_out *v, uint32_t *d, uint32_t *p, uint32_t *s, uint32_t *e) { (void)v; if (d) *d = 0; if (p) *p = 0; if (s) *s = 0; if (e) *e = 0; }
int fpvos_video_follow(fpvos_video_out *v, unsigned fps) { (void)v; (void)fps; return 0; }
void fpvos_video_lead_camera(fpvos_video_out *v, double hz, int tight) { (void)v; (void)hz; (void)tight; }
uint32_t fpvos_video_lead(fpvos_video_out *v, uint32_t *p, uint32_t *a) { (void)v; *p = *a = 0u; return 0; }
void fpvos_video_captured(fpvos_video_out *v, uint64_t pts, uint64_t us) { (void)v; (void)pts; (void)us; }
void fpvos_video_rates(fpvos_video_out *v, double *chz, double *cs, double *shz, double *ss) { (void)v; *chz = *cs = *shz = *ss = 0.0; }
int fpvos_video_lend(fpvos_video_out *v, int keep) { (void)v; (void)keep; assert(0); return -1; }
int fpvos_video_take(fpvos_video_out *v) { (void)v; assert(0); return -1; }
int fpvos_video_lease(int others) { assert(!others); return 0; }
void fpvos_video_lease_end(void) {}
void fpvos_video_panel(fpvos_video_out *v, const char *run_root, int weak) { (void)v; (void)run_root; (void)weak; }
void fpvos_video_others_keys(fpvos_video_out *v, int others) { (void)v; assert(!others); }
int fpvos_video_timing(fpvos_video_out *v, uint64_t *pts, uint32_t *d, uint32_t *p) { (void)v; (void)pts; (void)d; (void)p; return 0; }

/* ---- */

static int join(int channel, int pair) {
    char assets[96], ch[24];
    snprintf(assets, sizeof assets, "--assets=%s", g_dir);
    snprintf(ch, sizeof ch, "--channel=%d", channel);
    char *av[] = { (char *)"x", (char *)"join", (char *)"--session", assets, ch, (char *)"--live-tx", (char *)"--width=auto:20", (char *)"--quad",
                   (char *)"--video=1920x1080@60", (char *)"--bind", NULL };
    char path[128];
    assert(fpvos_run_file(path, sizeof path, TG_FPVOS_CHANNEL_FILE) == 0);
    fpvos_ch_note(path, channel);
    g_stop = 0;
    const int code = cmd_join(pair ? 10 : 9, av);
    assert(T.opens == T.closes && T.opens <= 1 && T.huds == 1); /* the screen: once, however many links */
    assert(!T.on);                               /* and DJI's radio at the end */
    fflush(stdout);
    return code;
}

/* the fpvOS UI: off */
int fpvos_ui_au(fpvos_ui *ui, const uint8_t *annexb, size_t len, int keyframe, uint64_t time_us) { (void)ui; (void)annexb; (void)len; (void)keyframe; (void)time_us; return 0; }
void fpvos_ui_video_prepare(const char *data_dir) { (void)data_dir; }
fpvos_ui *fpvos_ui_start(const fpvos_ui_cfg *cfg) { (void)cfg; return NULL; }
int fpvos_ui_stop(fpvos_ui *ui) { (void)ui; return 0; }
int fpvos_ui_hangs(const fpvos_ui *ui, uint64_t last_video_us, uint64_t now_us) { (void)ui; (void)last_video_us; (void)now_us; return FPVOS_UI_RUNS; }
int fpvos_ui_armed(const fpvos_ui *ui) { (void)ui; return -1; }
int fpvos_ui_lead_tight(const fpvos_ui *ui) { (void)ui; return 0; }
void fpvos_ui_osd(fpvos_ui *ui, const ar8030_osd_screen *screen) { (void)ui; (void)screen; }
void fpvos_ui_air_bytes(fpvos_ui *ui, const uint8_t *data, size_t len) { (void)ui; (void)data; (void)len; }
void fpvos_ui_picture(fpvos_ui *ui, const fpvos_lat_one *one, uint64_t shown_us, uint32_t lost) { (void)ui; (void)one; (void)shown_us; (void)lost; }
int fpvos_ui_quiet(const fpvos_ui *ui, int tone) { (void)ui; (void)tone; return 0; }
int fpvos_ui_gone(const fpvos_ui *ui) { (void)ui; return 1; }
void fpvos_ui_others_keys(fpvos_ui *ui, int on) { (void)ui; (void)on; }

int main(void) {
    char p[128];
    snprintf(g_dir, sizeof g_dir, "/tmp/fpvos_relink_XXXXXX");
    assert(mkdtemp(g_dir) && setenv("TG_DATA_DIR", g_dir, 1) == 0);
    snprintf(p, sizeof p, "%s/fpvos", g_dir);
    assert(mkdir(p, 0700) == 0);
    snprintf(p, sizeof p, "%s/settings", g_dir);
    setenv("FPVOS_SETTINGS", p, 1);
    put(TG_FPVOS_VIDEO_FILE, "1920x1080@60\n");
    put("pair", "ground 01020304\nair 05060708\n");

    /* lost twice, the user ends the third link */
    T.air = 1;
    T.stop_at = 3;
    assert(join(24, 0) == FPVOS_END_STOPPED);
    assert(T.links == 3 && T.loads == 3 && T.stocks == 3 && T.opens == 1);
    assert(T.tx_mode == 3u); /* told in each of them */

    /* nothing to hear: loaded anew for as long as that works, then the session is to know */
    memset(&T, 0, sizeof T);
    T.fails_from = 3;
    assert(join(15, 0) == FPVOS_END_RADIO);
    assert(T.links == 0 && T.loads == 3 && T.opens == 1 && T.unheard == 300);

    /* the same while pairing, which goes on */
    memset(&T, 0, sizeof T);
    T.fails_from = 3;
    assert(join(TG_FPVOS_PAIRING_CHANNEL, 1) == FPVOS_END_RADIO);
    assert(T.loads == 3 && T.unheard == 300);

    /* another video mode is chosen meanwhile: that is for a new start */
    memset(&T, 0, sizeof T);
    T.change_at = 200;
    assert(join(15, 0) == FPVOS_END_NO_AIR_UNIT);
    assert(T.loads == 2 && T.opens == 1 && T.unheard == 300);

    snprintf(p, sizeof p, "rm -rf '%s'", g_dir);
    assert(system(p) == 0);
    printf("fpvos_relink_test: OK\n");
    return 0;
}
