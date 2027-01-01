/* The antenna choice on the Goggles N3 (built with -DS2_BOARD_N3): it transmits on ANT0, ANT1 or both, never by way of a switch. */
#undef NDEBUG
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include "fpvos_ant_sel.h"

static uint64_t now;

/* A second at these levels (dBm) on ANT0..3; how often the transmitter changed. */
static uint32_t second(struct fpvos_ant_sel *s, const int dbm[4], uint32_t n_ant, int hot) {
    uint32_t n = 0u;
    for (uint32_t t = 0u; t < 20u; t++) {
        struct fpvos_ant_sel_in in;
        struct fpvos_ant_sel_out out;
        memset(&in, 0, sizeof in);
        in.now_us = now += 50000u;
        in.linked = 1;
        in.n_ant = n_ant;
        in.therm_throt = hot;
        for (uint32_t l = 0u; l < n_ant; l++) {
            in.lane_valid[l] = 1u;
            in.lane_atten[l] = 10u;
            in.lane_pwr[l] = (uint32_t)(1.0e6 * pow(10.0, (dbm[l] + 60) / 10.0));
        }
        fpvos_ant_sel_tick(s, &in, &out);
        assert(!out.rx_change && !s->probing && s->rx_b2 == 0u && s->tx_b2 == 0u);
        assert(s->tx_cm >= 1u && s->tx_cm <= 3u);
        if (out.tx_change) {
            assert(out.new_tx_b2 == 0u && out.new_tx_cm == s->tx_cm);
            n++;
        }
    }
    return n;
}

int main(void) {
    static const int even[4] = { -60, -60, -60, -60 }, a0[4] = { -55, -70, -60, -60 }, a1[4] = { -70, -55, -60, -60 };
    static const int rx_only[4] = { -62, -72, -40, -40 }; /* ANT2/3 are far better, but cannot transmit */
    for (uint32_t l = 0u; l < 4u; l++) {
        for (uint32_t b2 = 0u; b2 < 4u; b2++) assert(fpvos_ant_phys(l, b2) == l);
        assert(fpvos_ant_tpc_lane(l, 0u, FPVOS_ANT_LANE_NONE) == (l < 2u ? l : FPVOS_ANT_LANE_NONE));
    }
    for (uint32_t n_ant = 2u; n_ant <= 4u; n_ant += 2u) {
        struct fpvos_ant_sel s;
        now = 1000000u;
        fpvos_ant_sel_init(&s, FPVOS_ANT_RX_FIXED, FPVOS_ANT_TX_AUTO, 0u, 1u, 0u);
        for (int i = 0; i < 3; i++) second(&s, a1, n_ant, 0);
        assert(s.tx_cm == 2u && fpvos_ant_primary_tx(&s) == 1u);
        assert(second(&s, a1, n_ant, 0) == 0u); /* and stays */
        for (int i = 0; i < 3; i++) second(&s, a0, n_ant, 0);
        assert(s.tx_cm == 1u && fpvos_ant_primary_tx(&s) == 0u);
        for (int i = 0; i < 3; i++) second(&s, even, n_ant, 0);
        assert(s.tx_cm == 3u);
        for (int i = 0; i < 3; i++) second(&s, even, n_ant, 1); /* hot: one is enough */
        assert(s.tx_cm != 3u);
        for (int i = 0; i < 3; i++) second(&s, rx_only, n_ant, 0);
        assert(s.tx_cm == 1u);

        fpvos_ant_sel_init(&s, FPVOS_ANT_RX_FIXED, FPVOS_ANT_TX_FIXED, 0u, 1u, 0u);
        for (int i = 0; i < 3; i++) assert(second(&s, a1, n_ant, 0) == 0u);
        assert(s.tx_cm == 1u);
        fpvos_ant_sel_init(&s, FPVOS_ANT_RX_FIXED, FPVOS_ANT_TX_AUTO_1T, 0u, 1u, 0u);
        for (int i = 0; i < 3; i++) second(&s, even, n_ant, 0);
        assert(s.tx_cm != 3u);
    }
    puts("fpvos_ant_sel_n3_test: ALL PASS");
    return 0;
}
