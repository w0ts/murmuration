/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * fpvos_ant_sel_test.c — Host unit tests for 6-antenna RX gain memory, autonomous 6R/4T
 * diversity selector (fpvos_ant_sel.h), and dynamic RFC TX route patching.
 */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "ar8030_tx.h"
#include "fpvos_ant_sel.h"
#include "fpvos_l1c_lite.h"

/* Helper: synthesize (atten_step, rx_power) that yields a given calibrated RSSI in dBm. */
static void make_rssi(int dbm, uint8_t *out_atten, uint32_t *out_pwr) {
    /* rssi_dbm = -85 + 2*atten_step (at rx_power = FPVOS_GAIN_TARGET = 158000). */
    int step = (dbm + 85) / 2;
    if (step < 0) step = 0;
    if (step > 43) step = 43;
    *out_atten = (uint8_t)step;
    /* Adjust power by +/-1 dB if odd dBm. */
    int rem = dbm - (-85 + 2 * step);
    if (rem > 0) *out_pwr = 199000u;      /* +1.0 dB */
    else if (rem < 0) *out_pwr = 125500u; /* -1.0 dB */
    else *out_pwr = 158000u;              /* 0.0 dB */
}

static void fill_in(struct fpvos_ant_sel_in *in, uint64_t now_us, uint8_t rx_b2,
                    const int ant_dbm[6], int therm_throt, uint32_t missed_streak) {
    memset(in, 0, sizeof *in);
    in->now_us        = now_us;
    in->linked        = 1;
    in->n_ant         = 4u;
    in->therm_throt   = therm_throt;
    in->missed_streak = missed_streak;
    for (uint32_t l = 0u; l < 4u; l++) {
        uint32_t pa = fpvos_ant_phys(l, rx_b2);
        in->lane_valid[l] = 1u;
        make_rssi(ant_dbm[pa], &in->lane_atten[l], &in->lane_pwr[l]);
    }
}

static void test_phys_map_and_gain_memory(void) {
    /* Verify Goggles 3 physical antenna wiring across all 4 Bank 2 states. */
    assert(fpvos_ant_phys(0u, 0u) == 4u && fpvos_ant_phys(1u, 0u) == 5u);
    assert(fpvos_ant_phys(0u, 3u) == 4u && fpvos_ant_phys(1u, 3u) == 5u);
    assert(fpvos_ant_phys(2u, 0u) == 0u && fpvos_ant_phys(3u, 0u) == 1u);
    assert(fpvos_ant_phys(2u, 1u) == 2u && fpvos_ant_phys(3u, 1u) == 1u);
    assert(fpvos_ant_phys(2u, 2u) == 0u && fpvos_ant_phys(3u, 2u) == 3u);
    assert(fpvos_ant_phys(2u, 3u) == 2u && fpvos_ant_phys(3u, 3u) == 3u);

    /* Per-physical-antenna gain swap: saves outgoing, seeds unknown incoming, recalls known. */
    struct fpvos_ant_sel s;
    fpvos_ant_sel_init(&s, FPVOS_ANT_RX_AUTO, FPVOS_ANT_TX_AUTO, 3u, 1u, 3u);
    uint32_t nb = 0u, nd = 0u;
    /* Lane 2 switching ANT2 (b2=3) -> ANT0 (b2=2): ANT0 unseen -> seeds from ANT2 (base=10, down=6). */
    fpvos_ant_gain_swap(&s, 2u, 3u, 2u, 10u, 6u, &nb, &nd);
    assert(nb == 10u && nd == 6u);
    assert(s.gain_known == (1u << 2));
    /* Suppose ANT0 AGC settles to (base=18, down=4); now switch back ANT0 (b2=2) -> ANT2 (b2=3). */
    fpvos_ant_gain_swap(&s, 2u, 2u, 3u, 18u, 4u, &nb, &nd);
    assert(nb == 10u && nd == 6u);
    assert(s.gain_known == ((1u << 2) | (1u << 0)));
    /* Switch ANT2 (b2=3) -> ANT0 (b2=2) again: ANT0 recalls (18, 4)! */
    fpvos_ant_gain_swap(&s, 2u, 3u, 2u, 11u, 5u, &nb, &nd);
    assert(nb == 18u && nd == 4u);
}

static void test_6r_single_spdt_probe_and_mixed_state(void) {
    struct fpvos_ant_sel s;
    fpvos_ant_sel_init(&s, FPVOS_ANT_RX_AUTO, FPVOS_ANT_TX_AUTO, 3u, 1u, 3u);
    /* Scenario: ANT0 (fold-up#1) is +8 dB stronger than ANT2 (nose#1),
     * while ANT3 (nose#2) is +6 dB stronger than ANT1 (fold-up#2).
     * Optimal RX Bank 2 is MIXED state 0x02 (ANT0 + ANT3 + headband ANT4/5)!
     * Optimal TX pair is 0+3 (b2=0x02), balanced within 2 dB -> 2T-CDD (cm=3)! */
    const int ant_dbm[6] = {
        -46, /* ANT0 (fold-up#1): STRONG */
        -54, /* ANT1 (fold-up#2): weaker than ANT3 */
        -54, /* ANT2 (nose#1): weaker than ANT0 */
        -48, /* ANT3 (nose#2): STRONG */
        -50, /* ANT4 (headband#1) */
        -50, /* ANT5 (headband#2) */
    };

    uint64_t t = 1000000u;
    for (int step = 0; step < 30; step++, t += 200000u) {
        struct fpvos_ant_sel_in in;
        struct fpvos_ant_sel_out out;
        uint8_t prev_b2 = s.rx_b2;
        fill_in(&in, t, s.rx_b2, ant_dbm, 0, 0u);
        fpvos_ant_sel_tick(&s, &in, &out);
        if (out.rx_change) {
            /* Single-SPDT invariant: NEVER flip both bits simultaneously! */
            uint8_t diff = (uint8_t)(prev_b2 ^ out.new_rx_b2);
            assert(diff == 1u || diff == 2u);
            assert(out.rx_changed_lane == (diff == 1u ? 2u : 3u));
        }
    }
    /* Must converge to mixed RX state 0x02 (ANT0 + ANT3) and 2T-CDD on 0+3 (tx_cm=3, tx_b2=2). */
    assert(s.active_rx_b2 == 0x02u);
    assert(s.tx_cm == 3u);
    assert(s.tx_b2 == 0x02u);
    assert(s.rx_switches == 1u);
    assert((s.rssi_known & 0x3fu) == 0x3fu);

    /* Verify telemetry packing carries all 4 TX-capable antennas + status bits. */
    uint32_t st = fpvos_ant_sel_pack_status(&s);
    uint32_t rs = fpvos_ant_sel_pack_rssi(&s);
    assert(((st >> 2) & 3u) == 3u); /* tx_cm = 3 */
    assert(((st >> 4) & 3u) == 2u); /* tx_b2 = 2 */
    assert(((st >> 6) & 3u) == 3u); /* mode = auto */
    for (uint32_t i = 0u; i < 4u; i++) {
        int dbm = (int)((rs >> (i * 8u)) & 0xffu) - 128;
        assert(dbm >= ant_dbm[i] - 2 && dbm <= ant_dbm[i] + 2);
    }
}

static void test_hysteresis_and_shadow_1t_and_thermal(void) {
    struct fpvos_ant_sel s;
    fpvos_ant_sel_init(&s, FPVOS_ANT_RX_AUTO, FPVOS_ANT_TX_AUTO, 3u, 3u, 3u);

    /* 1. Standby only +1 dB better (< 3 dB hysteresis) -> must NOT switch RX. */
    int ant_dbm[6] = { -49, -49, -50, -50, -50, -50 };
    uint64_t t = 1000000u;
    for (int step = 0; step < 30; step++, t += 200000u) {
        struct fpvos_ant_sel_in in;
        struct fpvos_ant_sel_out out;
        fill_in(&in, t, s.rx_b2, ant_dbm, 0, 0u);
        fpvos_ant_sel_tick(&s, &in, &out);
    }
    assert(s.active_rx_b2 == 0x03u);
    assert(s.rx_switches == 0u);
    assert(s.tx_cm == 3u);

    /* 2. Shadow Ch1 completely (-62 dBm vs Ch0 -48 dBm -> 14 dB delta >= 7 dB leave threshold):
     *    must automatically fall back from 2T-CDD to 1T on Ch0! */
    ant_dbm[0] = -48; ant_dbm[2] = -48;
    ant_dbm[1] = -64; ant_dbm[3] = -62;
    for (int step = 0; step < 15; step++, t += 200000u) {
        struct fpvos_ant_sel_in in;
        struct fpvos_ant_sel_out out;
        fill_in(&in, t, s.rx_b2, ant_dbm, 0, 0u);
        fpvos_ant_sel_tick(&s, &in, &out);
    }
    assert(s.tx_cm == 1u); /* 1T Ch0 */

    /* 3. Unshadow Ch1 to -51 dBm (3 dB delta <= 5 dB enter threshold) -> re-enters 2T-CDD! */
    ant_dbm[1] = -53; ant_dbm[3] = -51;
    for (int step = 0; step < 15; step++, t += 200000u) {
        struct fpvos_ant_sel_in in;
        struct fpvos_ant_sel_out out;
        fill_in(&in, t, s.rx_b2, ant_dbm, 0, 0u);
        fpvos_ant_sel_tick(&s, &in, &out);
    }
    assert(s.tx_cm == 3u);

    /* 4. Thermal throttle triggers: must IMMEDIATELY drop from 2T-CDD to stronger 1T chain
     *    on the very next non-probing tick (even within dwell!). */
    for (int step = 0; step < 5; step++, t += 200000u) {
        struct fpvos_ant_sel_in in;
        struct fpvos_ant_sel_out out;
        fill_in(&in, t, s.rx_b2, ant_dbm, 1 /* therm_throt */, 0u);
        fpvos_ant_sel_tick(&s, &in, &out);
        if (!s.probing) break;
    }
    assert(s.tx_cm == 1u); /* Ch0 (-48) > Ch1 (-51) */
}

static void test_probe_abort_on_missed_bursts(void) {
    struct fpvos_ant_sel s;
    fpvos_ant_sel_init(&s, FPVOS_ANT_RX_AUTO, FPVOS_ANT_TX_FIXED, 3u, 1u, 3u);
    int ant_dbm[6] = { -40, -40, -50, -50, -50, -50 };
    uint64_t t = 1000000u;
    int saw_probe = 0;
    for (int step = 0; step < 10; step++, t += 200000u) {
        struct fpvos_ant_sel_in in;
        struct fpvos_ant_sel_out out;
        fill_in(&in, t, s.rx_b2, ant_dbm, 0, 0u);
        fpvos_ant_sel_tick(&s, &in, &out);
        if (s.probing) { saw_probe = 1; break; }
    }
    assert(saw_probe);
    /* Inject missed_streak = 3 during probe -> must immediately abort & restore active_rx_b2! */
    struct fpvos_ant_sel_in in;
    struct fpvos_ant_sel_out out;
    fill_in(&in, t + 50000u, s.rx_b2, ant_dbm, 0, 3u);
    fpvos_ant_sel_tick(&s, &in, &out);
    assert(!s.probing);
    assert(out.rx_change == 1);
    assert(out.new_rx_b2 == 3u);
    assert(s.active_rx_b2 == 3u);
}

/* A standby antenna that gets better is taken after its next probe, however weak it was before */
static void test_better_standby_is_taken_at_once(void) {
    struct fpvos_ant_sel s;
    fpvos_ant_sel_init(&s, FPVOS_ANT_RX_AUTO, FPVOS_ANT_TX_AUTO, 3u, 1u, 3u);
    int ant_dbm[6] = { -79, -79, -55, -55, -55, -55 };
    uint64_t t = 1000000u, better = 0u;
    for (int step = 0; step < 400; step++, t += 200000u) {
        struct fpvos_ant_sel_in in;
        struct fpvos_ant_sel_out out;
        if (step == 200) ant_dbm[0] = -49, better = t;
        fill_in(&in, t, s.rx_b2, ant_dbm, 0, 0u);
        fpvos_ant_sel_tick(&s, &in, &out);
        if (better && !(s.active_rx_b2 & 1u)) break;
    }
    assert(!(s.active_rx_b2 & 1u));
    assert(t - better <= FPVOS_ANT_PROBE_FAR_US + 2u * FPVOS_ANT_PROBE_DWELL_US);
}

/* Both switched antennas weak: probes follow each other without a pause, and power control has to go on all the same, by the
 * antennas we send on and not by the ones that are probed. As reply_tpc() in dsp/m7/ap_fpvos.c does it. */
static void test_power_control_runs_while_probing(void) {
    struct fpvos_ant_sel s;
    struct fpvos_tx_tpc tpc;
    fpvos_ant_sel_init(&s, FPVOS_ANT_RX_AUTO, FPVOS_ANT_TX_AUTO, 3u, 1u, 3u);
    fpvos_tx_tpc_init(&tpc, 1, FPVOS_TPC_MIN_HDB, FPVOS_TPC_MAX_HDB, FPVOS_TPC_MIN_HDB);
    const int ant_dbm[6] = { -95, -95, -80, -80, -78, -78 }; /* the fold-ups, on standby, much weaker */
    uint64_t t = 1000000u;
    int probes = 0, gap = 0, moved = 0;
    int32_t settled = 0;
    for (int step = 0; step < 300; step++, t += 200000u) {
        struct fpvos_ant_sel_in in;
        struct fpvos_ant_sel_out out;
        const uint32_t seen_b2 = s.rx_b2, probed = s.probing ? 2u + s.probe_ch : FPVOS_ANT_LANE_NONE;
        fill_in(&in, t, s.rx_b2, ant_dbm, 0, 0u);
        fpvos_ant_sel_tick(&s, &in, &out);
        probes += s.probing;
        const uint32_t lane = fpvos_ant_tpc_lane(fpvos_ant_primary_tx(&s), seen_b2, probed);
        if (lane == FPVOS_ANT_LANE_HIDDEN) {
            assert(++gap <= 1); /* never two ticks in a row */
            continue;
        }
        gap = 0;
        assert(lane == 2u || lane == 3u);
        assert(lane != probed); /* the standby's level is not the one we go by */
        struct fpvos_tx_tpc_in ti;
        struct fpvos_tx_tpc_out to;
        memset(&ti, 0, sizeof ti);
        ti.now_us = t, ti.linked = 1, ti.gain_valid = 1, ti.air_dbm_hdb = 26, ti.reg_cap_hdb = 60;
        ti.atten_step = in.lane_atten[lane], ti.rx_power = in.lane_pwr[lane];
        fpvos_tx_tpc_step(&tpc, &ti, &to);
        if (step < 50) continue;
        if (!settled) settled = tpc.cur_hdb;
        if (tpc.cur_hdb != settled) moved++;
    }
    assert(probes > 100);
    assert(settled >= FPVOS_TPC_MIN_HDB + 20 && settled < 60); /* up, and not at the end: a jump would show */
    assert(!moved);                            /* and steady: no jump with the probes */

    assert(fpvos_ant_tpc_lane(2u, 3u, FPVOS_ANT_LANE_NONE) == 2u && fpvos_ant_tpc_lane(3u, 3u, FPVOS_ANT_LANE_NONE) == 3u);
    assert(fpvos_ant_tpc_lane(2u, 2u, 2u) == FPVOS_ANT_LANE_HIDDEN);              /* ANT2's lane is away at ANT0 */
    assert(fpvos_ant_tpc_lane(0u, 2u, 2u) == 2u);                                 /* a probe that was taken: ANT0 is seen */
    assert(fpvos_ant_tpc_lane(2u, 2u, 3u) == FPVOS_ANT_LANE_NONE);
    assert(fpvos_ant_tpc_lane(4u, 3u, FPVOS_ANT_LANE_NONE) == FPVOS_ANT_LANE_NONE);
}

static void test_rfc_select_tx_route_matrix(void) {
    ar8030_s2_rfc_tx_fe_opts fe;
    memset(&fe, 0, sizeof fe);
    fe.rx_off       = 2u;
    fe.rx_mute      = 1u;
    fe.fem_bank1_en = 1u;
    fe.fem_bank1_tx = 0xb7u;
    fe.fem_bank1_rx = 0x4bu;
    fe.fem_bank2_en = 1u;
    fe.fem_bank2_tx = 0x03u;
    fe.fem_bank2_rx = 0x03u;

    ar8030_s2_rfc_tx_prog tpl;
    assert(ar8030_s2_build_rfc_tx_prog_ex(AR8030_S2_TX_5G_SPI_PORT, 3u, 0x10u, 0x20u,
                                          232887u, &fe, &tpl) == 0);

    for (uint32_t want_cm = 1u; want_cm <= 3u; want_cm++) {
        for (uint8_t tx_b2 = 0u; tx_b2 < 4u; tx_b2++) {
            for (uint8_t rx_b2 = 0u; rx_b2 < 4u; rx_b2++) {
                uint32_t spi[64], desc[32];
                for (uint32_t i = 0u; i < tpl.spi_count; i++) spi[i] = tpl.spi_words[i];
                fpvos_l1c_rfc_prepare_standalone(tpl.desc_words, tpl.desc_count, desc);

                fpvos_l1c_rfc_select_tx_route(spi, tpl.spi_count, desc, tpl.desc_count,
                                              2u /* G3 TXDFE_LANE */, want_cm,
                                              want_cm == 1u ? 0x57u : want_cm == 2u ? 0xabu : 0xb7u, tx_b2, rx_b2);
                fpvos_l1c_rfc_patch_fem_rx(desc, tpl.desc_count, 0x4bu);
                fpvos_l1c_rfc_patch_fem_rx_b2(desc, tpl.desc_count, rx_b2);

                uint32_t detected_cm = fpvos_sched_spi_tx_mask(spi, tpl.spi_count);
                assert(detected_cm == want_cm);

                uint8_t g0 = (want_cm & 1u) ? 0x15u : 0u;
                uint8_t g1 = (want_cm & 2u) ? 0x41u : 0u;
                uint32_t want_p = ((want_cm & 1u) ? 1u : 0u) + ((want_cm & 2u) ? 1u : 0u);
                assert(fpvos_sched_spi_patch_gain_pair(spi, tpl.spi_count, g0, g1) >= want_p);
                assert(fpvos_l1c_tx_safety_check_pair(spi, tpl.spi_count, desc, tpl.desc_count,
                                                      232887u, g0, g1));
                assert(fpvos_sched_desc_tx_match(desc, tpl.desc_count, 2u, want_cm));

                /* Verify pre-TX Bank 2 and post-TX Bank 2 values in descriptor. */
                uint32_t want_b2_tx = ((uint32_t)rx_b2 & ~want_cm) | ((uint32_t)tx_b2 & want_cm);
                int seen_pa = 0, pre_ok = 0, post_ok = 0;
                for (uint32_t i = 0u; i < tpl.desc_count; i++) {
                    uint32_t w = desc[i], op = w >> 24, v = (w >> 16) & 0xffu;
                    if (op == 0x29u && ((((v >> 2) & 7u) == 5u) || (((v >> 5) & 7u) == 5u))) {
                        uint8_t exp_b1 = (want_cm == 1u) ? 0x57u : ((want_cm == 2u) ? 0xabu : 0xb7u);
                        assert(v == exp_b1);
                        seen_pa = 1;
                    } else if (op == 0x2au) {
                        if (!seen_pa) { assert(v == want_b2_tx); pre_ok = 1; }
                        else { assert(v == rx_b2); post_ok = 1; }
                    }
                }
                assert(seen_pa && pre_ok && post_ok);
            }
        }
    }
}

int main(void) {
    test_phys_map_and_gain_memory();
    test_6r_single_spdt_probe_and_mixed_state();
    test_hysteresis_and_shadow_1t_and_thermal();
    test_probe_abort_on_missed_bursts();
    test_better_standby_is_taken_at_once();
    test_power_control_runs_while_probing();
    test_rfc_select_tx_route_matrix();
    printf("fpvos_ant_sel_test: ALL PASS\n");
    return 0;
}
