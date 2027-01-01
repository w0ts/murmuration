/*
 * fpvos_heat_watch_test.c: the log of `tx-safe heat` names every sensor that the rule for stuck ones looks at, and says how long each stood still.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#undef NDEBUG
#include <assert.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "tg_contract.h"
#include "tg_fpvos_contract.h"
#include "fpvos_goggles_heat.h"
#include "fpvos_heat.h"
#include "fpvos_l1c_lite.h"
#include "fpvos_tx_pwr.h"
#include "s2_loader.h"

static volatile sig_atomic_t g_stop;
static uint32_t g_looks;
static int fast(useconds_t us) { (void)us; return 0; }
static int t_tune(uint32_t mhz, uint32_t bw, s2_rx_stats *out, int ms) { (void)mhz; (void)bw; (void)out; (void)ms; return 0; }
static int t_query(struct fpvos_l1c_tx_tlm *out, int ms) { (void)ms; out->temp_flags = 1u; return 0; }
/* All change with every look but the fifth of the chip: that one after 30 looks, 2.9 s from the first to the last */
static int t_read(uint32_t addr, void *out, size_t len, int ms) {
    (void)ms;
    memset(out, 0, len);
    if (addr == FPVOS_L1C_TEMP_GLOBAL) {
        struct fpvos_l1c_temp t;
        memset(&t, 0, sizeof t);
        assert(len == sizeof t);
        g_looks++;
        t.magic = FPVOS_L1C_TEMP_MAGIC;
        t.pa0_seq = t.pa1_seq = t.die_seq = g_looks;
        for (uint32_t i = 0u; i < 12u; i++) t.adc_raw[i] = (uint16_t)(500u + (g_looks & 1u));
        for (uint32_t i = 0u; i < 4u; i++) t.tsen_raw[i] = (uint16_t)(400u + (g_looks & 1u));
        memcpy(out, &t, sizeof t);
    } else if (addr == FPVOS_HEAT_TSEN4_GLOBAL) {
        const uint32_t fifth = 777u + g_looks / 31u;
        assert(len == 4u);
        memcpy(out, &fifth, 4u);
    }
    return 0;
}
#define usleep fast
#define s2_bridge_tune_5g t_tune
#define s2_bridge_read_shm t_read
#define s2_bridge_tx_pwr_query t_query
#include "../service/fpvos_heat_watch.h"

int main(void) {
    char name[] = "/tmp/fpvos_heat_watch_XXXXXX", text[4096];
    const int to = mkstemp(name), out = dup(1);
    assert(to >= 0 && out >= 0 && fflush(stdout) == 0 && dup2(to, 1) == 1);
    const int bad = tx_heat_watch(5839000u, 6u);
    assert(fflush(stdout) == 0 && dup2(out, 1) == 1);
    const ssize_t n = pread(to, text, sizeof text - 1u, 0);
    assert(n > 0 && unlink(name) == 0);
    text[n] = 0;
    assert(!bad);
    assert(strstr(text, " raw=[501,501|401,401,401,401,777]\n"));
    assert(strstr(text, "heat: chip3: raw 400 to 401, the same for up to 0.0 s\n"));
    assert(strstr(text, "heat: chip4: raw 777 to 778, the same for up to 2.9 s\n"));
    printf("fpvos_heat_watch_test: ok\n");
    return 0;
}
