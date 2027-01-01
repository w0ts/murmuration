/*
 * fpvos_txcal_heat_test.c — `tx-cal --live-tx` (service/fpvos_cmd_txcal.c) in goggles that are, or were, too hot: it fires no shot, and one that
 * was cut off tells the next receiver. Everything is the real thing but the radio. Linux only.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define _GNU_SOURCE
#define FPVOS_SOC_DIR "soc" /* this test's own folder is the working directory */
#define fpvos_radio_load     t_radio_load
#define fpvos_radio_stock    t_radio_stock
#define s2_bridge_tune_5g    t_tune
#define s2_bridge_tx_pwr_stage_region t_stage_region
#define s2_bridge_tx_pwr_init t_pwr_init
#define s2_bridge_tx_pwr_set  t_pwr_set
#define s2_bridge_tx_pwr_query t_pwr_query
#define s2_bridge_tx_stage   t_stage
#define s2_bridge_tx_info    t_tx_info
#define s2_bridge_rfc_txdfe_splice t_fire
#include "../service/fpvos_cmd_txcal.c"

#undef NDEBUG
#include <assert.h>
#include <signal.h>
#include <sys/stat.h>

volatile sig_atomic_t g_stop;
const char *fpvos_run_root(void) { return "run"; }
static uint8_t *image(size_t *n) { return calloc(1, *n = 64u); }
uint8_t *fpvos_load_ap_image(size_t *n) { return image(n); }
uint8_t *fpvos_load_l1c_image(size_t *n) { return image(n); }

static struct { int stocks, pwr_sets, shots; uint32_t flags, last; } R;
int t_radio_load(const s2_load_plan *p, const volatile int *stop) { (void)p; (void)stop; return 0; }
int t_radio_stock(void) { R.stocks++; return 0; }
int t_tune(uint32_t mhz, uint32_t bw, s2_rx_stats *out, int ms) { (void)mhz; (void)bw; (void)out; (void)ms; return 0; }
int t_stage_region(uint32_t blk, int ms) { (void)blk; (void)ms; return 0; }
int t_pwr_init(uint32_t blk, int32_t cap, struct fpvos_l1c_tx_tlm *out, int ms) { (void)blk; (void)cap; (void)out; (void)ms; return 0; }
int t_pwr_set(uint32_t khz, uint8_t ant, uint8_t mode, uint8_t mimo, uint8_t papr, int8_t req, uint8_t lpf, int dry, struct fpvos_l1c_tx_tlm *out, int ms) {
    (void)khz; (void)ant; (void)mode; (void)mimo; (void)papr; (void)req; (void)lpf; (void)dry; (void)ms;
    R.pwr_sets++;
    out->reject_mask = 0u;
    out->temp_flags = R.flags;
    return 0;
}
static int g_deaf; /* the radio does not answer */
int t_pwr_query(struct fpvos_l1c_tx_tlm *out, int ms) {
    (void)ms;
    memset(out, 0, sizeof *out);
    out->magic = FPVOS_L1C_TX_TLM_MAGIC;
    out->temp_flags = R.last;
    return g_deaf;
}
static double g_rms; /* of what was sent to the radio last */
int t_stage(const void *iq, size_t n, int ms) {
    const int16_t *v = iq;
    double sum = 0.0;
    (void)ms;
    for (size_t i = 0; i < 2u * n; i++) sum += (double)v[i] * v[i];
    g_rms = sqrt(sum / (double)n);
    return 0;
}
int t_tx_info(s2_tx_info *out, int ms) { (void)ms; memset(out, 0, sizeof *out); return 0; }
int t_fire(uint32_t sf, const uint32_t *spi, size_t spi_n, const uint32_t *desc, size_t desc_n, const uint32_t txdfe[36], s2_rfc_splice_res *out, int ms) {
    (void)sf; (void)spi; (void)spi_n; (void)desc; (void)desc_n; (void)txdfe; (void)out; (void)ms;
    R.shots++;
    return -1;
}

static void put(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}

static int shots(uint32_t flags, uint32_t last) {
    char *av[] = { (char *)"x", (char *)"tx-cal", (char *)"--live-tx", (char *)"--no-lock", (char *)"--region=ce", (char *)"--shots=1", NULL };
    memset(&R, 0, sizeof R);
    R.flags = flags;
    R.last = last;
    (void)cmd_tx_cal(6, av);
    assert(R.stocks == 1); /* the radio is given back */
    return R.shots;
}

int main(void) {
    char dir[] = "/tmp/fpvos_txcal_heat_XXXXXX";
    assert(mkdtemp(dir) && chdir(dir) == 0);
    assert(!mkdir("soc", 0755) && !mkdir("run", 0755) && !mkdir("run/fpvos", 0755));
    put("soc/start", "1\n");
    put("soc/temp0", "0\n");
    put("soc/temp3", "90000\n");
    assert(shots(1u, 1u) == 0 && R.pwr_sets == 0); /* the second stop */
    put("soc/temp3", "40000\n");
    assert(shots(1u, 1u) == 1 && !fpvos_was_hot());
    assert(shots(3u, 3u) == 1 && !fpvos_was_hot()); /* the throttle alone is no reason */

    assert(fpvos_hot_note(1) == 0); /* a receiver was cut off before it */
    assert(shots(3u, 3u) == 0 && R.pwr_sets == 1);
    assert(shots(1u, 1u) == 1 && fpvos_was_hot()); /* cool: it may. Only a link takes the note back */
    assert(fpvos_hot_note(0) == 0);
    assert(setenv(FPVOS_WAS_HOT_ENV, "1", 1) == 0);
    assert(shots(3u, 3u) == 0);
    assert(unsetenv(FPVOS_WAS_HOT_ENV) == 0);

    assert(shots(1u, 7u) == 1 && fpvos_was_hot()); /* cut off by its own shots */
    assert(shots(3u, 3u) == 0);
    assert(fpvos_hot_note(0) == 0);
    g_deaf = -1; /* nobody knows: the next one has to look */
    assert(shots(1u, 1u) == 1 && fpvos_was_hot());
    g_deaf = 0;

    /* the power that was solved for is that of a reply's level: no waveform is louder, and none of a file is sent */
    assert(fpvos_hot_note(0) == 0);
    assert(shots(1u, 1u) == 1 && g_rms > 400.0 && g_rms <= 501.0);
    char *file[] = { (char *)"x", (char *)"tx-cal", (char *)"--live-tx", (char *)"--no-lock", (char *)"--region=ce", (char *)"--shots=1", (char *)"--wave=loud", NULL };
    FILE *f = fopen("loud", "w");
    for (int i = 0; i < 60000; i++) assert(f && fputs("AAAA", f) >= 0);
    assert(fclose(f) == 0);
    memset(&R, 0, sizeof R);
    R.flags = R.last = 1u;
    assert(cmd_tx_cal(7, file) == 2 && !R.shots && !R.pwr_sets && !R.stocks);
    printf("fpvos_txcal_heat_test: ok\n");
    return 0;
}
