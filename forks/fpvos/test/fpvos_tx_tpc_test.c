/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * fpvos_tx_tpc_test.c — Host unit tests for closed-loop dynamic TX power control (fpvos_tx_tpc.h).
 */
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "fpvos_tx_tpc.h"

static void test_pwr_rel_hdb(void) {
    assert(fpvos_tpc_pwr_rel_hdb(0u) == 0);
    assert(fpvos_tpc_pwr_rel_hdb(158000u) == 0);
    /* +7.0 dB = +14 hdb (FPVOS_GAIN_HIGH = 794000) */
    int32_t hi = fpvos_tpc_pwr_rel_hdb(794000u);
    assert(hi >= 13 && hi <= 15);
    /* -12.0 dB = -24 hdb (FPVOS_GAIN_LOW = 10000) */
    int32_t lo = fpvos_tpc_pwr_rel_hdb(10000u);
    assert(lo >= -25 && lo <= -23);
    /* -22.0 dB = -44 hdb */
    int32_t vlow = fpvos_tpc_pwr_rel_hdb(1000u);
    assert(vlow >= -45 && vlow <= -43);
    /* Saturation clamps */
    assert(fpvos_tpc_pwr_rel_hdb(1u) == -48);
    assert(fpvos_tpc_pwr_rel_hdb(0x40000000u) == 24);
}

static void test_disabled_noop(void) {
    struct fpvos_tx_tpc t;
    fpvos_tx_tpc_init(&t, 0, FPVOS_TPC_MIN_HDB, 58, 25);
    struct fpvos_tx_tpc_in in;
    memset(&in, 0, sizeof in);
    in.now_us = 10000000u;
    in.linked = 0;
    in.missed_bursts = 5u;
    in.lost_replies  = 3u;
    struct fpvos_tx_tpc_out out;
    fpvos_tx_tpc_step(&t, &in, &out);
    assert(out.changed == 0);
    assert(out.req_pwr_hdb == 25);
    assert(t.updates == 0u);
}

static void test_close_range_step_down(void) {
    struct fpvos_tx_tpc t;
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 25); /* +2..+29 dBm, start +12.5 dBm */
    struct fpvos_tx_tpc_in in;
    struct fpvos_tx_tpc_out out;
    memset(&in, 0, sizeof in);
    in.linked      = 1;
    in.gain_valid  = 1;
    in.atten_step  = 31u; /* -62 dB on bench */
    in.rx_power    = 158000u;
    in.air_dbm_hdb = 40;  /* +20.0 dBm */
    in.reg_cap_hdb = 58;  /* FCC +29.0 dBm */

    /* First 2.0 s link-up hold-off + 1.0 s downward hold -> zero step-downs before 3.0 s. */
    uint64_t now = 1000000u;
    for (int i = 0; i < 15; i++) { /* 0.0 .. 2.8 s after link-up */
        in.now_us = now + (uint64_t)i * 200000u;
        fpvos_tx_tpc_step(&t, &in, &out);
        assert(out.changed == 0);
        assert(t.cur_hdb == 25);
    }

    /* Continue stepping at 200 ms cadence for 10 more seconds: should walk gently to +2.0 dBm (4). */
    int32_t prev = t.cur_hdb;
    int saw_close = 0;
    for (int i = 15; i < 75; i++) {
        in.now_us = now + (uint64_t)i * 200000u;
        fpvos_tx_tpc_step(&t, &in, &out);
        if (out.changed) {
            assert(out.reason == FPVOS_TPC_WHY_CLOSE);
            assert(prev - out.req_pwr_hdb <= FPVOS_TPC_STEP_DOWN_HDB);
            assert(out.req_pwr_hdb >= FPVOS_TPC_MIN_HDB);
            prev = out.req_pwr_hdb;
            saw_close = 1;
        }
    }
    assert(saw_close);
    assert(t.cur_hdb == FPVOS_TPC_MIN_HDB);
    assert(t.est_pl_hdb >= 80 && t.est_pl_hdb <= 94); /* ~43 dB PL at -85 ref */
}

static void test_target_minus65_range_budget(void) {
    struct fpvos_tx_tpc t;
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 25);
    struct fpvos_tx_tpc_in in;
    struct fpvos_tx_tpc_out out;
    memset(&in, 0, sizeof in);
    in.linked      = 1;
    in.gain_valid  = 1;
    in.rx_power    = 158000u;
    in.air_dbm_hdb = 40; /* +20.0 dBm */
    in.reg_cap_hdb = 58; /* FCC +29.0 dBm */

    /* At PL = 85 dB (atten_step = 10 -> rx_lvl = +20 dB -> rx = -65 dBm at -85 ref):
     * With -65 dBm air target, want = 85 - 65 = +20.0 dBm (40 hdb), NOT FCC cap (+29 dBm)! */
    in.atten_step = 10u;
    in.now_us     = 1000000u;
    fpvos_tx_tpc_step(&t, &in, &out);
    assert(out.est_pl_hdb == 170); /* 85.0 dB */
    assert(out.want_hdb == 40);    /* +20.0 dBm */

    /* At PL = 93 dB (atten_step = 6 -> rx_lvl = +12 dB -> rx = -73 dBm at -85 ref):
     * want = 93 - 65 = +28.0 dBm (56 hdb, just below FCC cap +29 dBm). */
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 25);
    in.atten_step = 6u;
    fpvos_tx_tpc_step(&t, &in, &out);
    assert(out.est_pl_hdb == 186); /* 93.0 dB */
    assert(out.want_hdb == 56);    /* +28.0 dBm */
}

static void test_air_power_toggle_invariance(void) {
    struct fpvos_tx_tpc t;
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 25);
    struct fpvos_tx_tpc_in in;
    struct fpvos_tx_tpc_out out;
    memset(&in, 0, sizeof in);
    in.linked      = 1;
    in.gain_valid  = 1;
    in.rx_power    = 158000u;
    in.reg_cap_hdb = 58;

    /* Medium range: PL = 74 dB. Air at +20 dBm -> atten = 13 (-26 dB -> rx = -54 dBm). */
    in.air_dbm_hdb = 40;
    in.atten_step  = 13u;
    in.now_us      = 1000000u;
    fpvos_tx_tpc_step(&t, &in, &out);
    int32_t pl_full = out.est_pl_hdb;
    int32_t want_full = out.want_hdb;

    /* Air unit switches to +12 dBm (-8 dB -> 4 fewer atten steps: atten = 9). Same physical PL! */
    in.air_dbm_hdb = 24;
    in.atten_step  = 9u;
    for (int i = 1; i <= 8; i++) {
        in.now_us = 1000000u + (uint64_t)i * 200000u;
        fpvos_tx_tpc_step(&t, &in, &out);
    }
    assert(abs(out.est_pl_hdb - pl_full) <= 2);
    assert(abs(out.want_hdb - want_full) <= 2);
}

static void test_range_ramp_and_ce_fcc_caps(void) {
    /* FCC: ramps from +2.0 dBm up to +29.0 dBm when moving to long range (atten -> 0). */
    struct fpvos_tx_tpc fcc;
    fpvos_tx_tpc_init(&fcc, 1, FPVOS_TPC_MIN_HDB, 62, 4);
    struct fpvos_tx_tpc_in in;
    struct fpvos_tx_tpc_out out;
    memset(&in, 0, sizeof in);
    in.linked      = 1;
    in.gain_valid  = 1;
    in.atten_step  = 0u;      /* max gain, weak signal */
    in.rx_power    = 10000u;  /* -12 dB below target -> PL = 112 dB */
    in.air_dbm_hdb = 40;
    in.reg_cap_hdb = 58;      /* FCC +29.0 dBm */

    for (int i = 0; i < 6; i++) {
        in.now_us = 1000000u + (uint64_t)i * 200000u;
        fpvos_tx_tpc_step(&fcc, &in, &out);
    }
    /* Fast attack should reach full +29.0 dBm ceiling within 1.0 s! */
    assert(fcc.cur_hdb == 58);

    /* CE: identical weak signal MUST stay hard-clamped at +12.5 dBm (25). */
    struct fpvos_tx_tpc ce;
    fpvos_tx_tpc_init(&ce, 1, FPVOS_TPC_MIN_HDB, 62, 4);
    in.reg_cap_hdb = 25; /* CE +12.5 dBm */
    for (int i = 0; i < 6; i++) {
        in.now_us = 1000000u + (uint64_t)i * 200000u;
        fpvos_tx_tpc_step(&ce, &in, &out);
        assert(ce.cur_hdb <= 25);
    }
    assert(ce.cur_hdb == 25);

    /* Mid-run regulatory cap drop clamps immediately with WHY_CAP. */
    in.reg_cap_hdb = 20;
    in.now_us = 3000000u;
    fpvos_tx_tpc_step(&ce, &in, &out);
    assert(out.changed == 1);
    assert(out.reason == FPVOS_TPC_WHY_CAP);
    assert(ce.cur_hdb == 20);
}

static void test_hysteresis_no_hunting(void) {
    struct fpvos_tx_tpc t;
    /* Settle at +15.0 dBm (30 hdb): air=40, margin=40, atten=12 (48 hdb), want=32 -> start at 32 (+16 dBm). */
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 32);
    struct fpvos_tx_tpc_in in;
    struct fpvos_tx_tpc_out out;
    memset(&in, 0, sizeof in);
    in.linked      = 1;
    in.gain_valid  = 1;
    in.air_dbm_hdb = 40;
    in.reg_cap_hdb = 58;

    /* Oscillate RX power +/- 1.5 dB around steady state for 10 seconds -> zero power chatter! */
    for (int i = 0; i < 50; i++) {
        in.now_us     = 1000000u + (uint64_t)i * 200000u;
        in.atten_step = 12u;
        in.rx_power   = (i & 1) ? 220000u : 112000u; /* +/- 1.5 dB */
        fpvos_tx_tpc_step(&t, &in, &out);
        assert(out.changed == 0);
    }
    assert(t.updates == 0u);
}

static void test_single_miss_does_not_boost(void) {
    struct fpvos_tx_tpc t;
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 4); /* settled at +2.0 dBm */
    struct fpvos_tx_tpc_in in;
    struct fpvos_tx_tpc_out out;
    memset(&in, 0, sizeof in);
    in.linked      = 1;
    in.gain_valid  = 1;
    in.atten_step  = 31u; /* strong signal */
    in.rx_power    = 158000u;
    in.air_dbm_hdb = 40;
    in.reg_cap_hdb = 58;

    /* Single isolated missed burst every 5 s must NOT drive TX power up at close range. */
    for (int i = 0; i < 300; i++) {
        in.now_us        = 1000000u + (uint64_t)i * 200000u;
        in.missed_bursts = (i % 25 == 10) ? 1u : 0u;
        in.missed_streak = in.missed_bursts;
        fpvos_tx_tpc_step(&t, &in, &out);
        assert(t.cur_hdb == 4);
    }
}

static void test_lost_reply_boost_and_recovery(void) {
    struct fpvos_tx_tpc t;
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 4); /* settled at +2.0 dBm */
    struct fpvos_tx_tpc_in in;
    struct fpvos_tx_tpc_out out;
    memset(&in, 0, sizeof in);
    in.linked      = 1;
    in.gain_valid  = 1;
    in.atten_step  = 31u; /* strong downlink, but uplink reply lost (e.g. antenna null / interference) */
    in.rx_power    = 158000u;
    in.air_dbm_hdb = 40;
    in.reg_cap_hdb = 58;

    in.now_us = 1000000u;
    fpvos_tx_tpc_step(&t, &in, &out);
    assert(t.cur_hdb == 4);

    /* Single lost reply -> immediate +3.0 dB step with WHY_REPLY. */
    in.now_us       = 1200000u;
    in.lost_replies = 1u;
    fpvos_tx_tpc_step(&t, &in, &out);
    assert(out.changed == 1);
    assert(out.reason == FPVOS_TPC_WHY_REPLY);
    assert(t.cur_hdb == 10); /* +2.0 -> +5.0 dBm */

    /* Burst of >= 2 lost replies -> immediate +6.0 dB fast jump with WHY_REPLY. */
    in.now_us       = 1400000u;
    in.lost_replies = 2u;
    fpvos_tx_tpc_step(&t, &in, &out);
    assert(out.changed == 1);
    assert(out.reason == FPVOS_TPC_WHY_REPLY);
    assert(t.cur_hdb == 22); /* +5.0 -> +11.0 dBm */

    /* Clean again -> holds, decays stress, and walks smoothly back down to +2.0 dBm. */
    in.lost_replies = 0u;
    for (int i = 1; i <= 120; i++) {
        in.now_us = 1400000u + (uint64_t)i * 200000u;
        fpvos_tx_tpc_step(&t, &in, &out);
    }
    assert(t.cur_hdb == FPVOS_TPC_MIN_HDB);
}

static void test_fade_and_unlink_emergency_boost(void) {
    struct fpvos_tx_tpc t;
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 4); /* settled low at +2.0 dBm */
    struct fpvos_tx_tpc_in in;
    struct fpvos_tx_tpc_out out;
    memset(&in, 0, sizeof in);
    in.linked      = 1;
    in.gain_valid  = 1;
    in.atten_step  = 31u; /* bench high atten, simulating artificial FPVOS_FADE */
    in.rx_power    = 158000u;
    in.air_dbm_hdb = 40;
    in.reg_cap_hdb = 58;

    in.now_us = 1000000u;
    fpvos_tx_tpc_step(&t, &in, &out);
    assert(t.cur_hdb == 4);

    /* Sudden deep fade, nothing heard any more -> immediate +6 dB jump! */
    in.now_us        = 1200000u;
    in.rx_power      = 0u;
    in.missed_bursts = 2u;
    in.missed_streak = 2u;
    fpvos_tx_tpc_step(&t, &in, &out);
    assert(out.changed == 1);
    assert(out.reason == FPVOS_TPC_WHY_FADE);
    assert(t.cur_hdb == 16); /* +2.0 -> +8.0 dBm immediately */

    /* Link drops completely -> immediately boosts to at least start_hdb or +6 dB! */
    in.now_us        = 1400000u;
    in.linked        = 0;
    in.missed_bursts = 0u;
    in.missed_streak = 0u;
    fpvos_tx_tpc_step(&t, &in, &out);
    assert(out.changed == 1);
    assert(out.reason == FPVOS_TPC_WHY_UNLINKED);
    assert(t.cur_hdb == 28); /* +8.0 -> +14.0 dBm */

    /* Prolonged unlink ramps up every 1.0 s until hitting cap! */
    for (int s = 1; s <= 12; s++) {
        in.now_us = 1400000u + (uint64_t)s * 1000000u;
        fpvos_tx_tpc_step(&t, &in, &out);
    }
    assert(t.cur_hdb == 58);

    /* Re-link at close range: holds, decays stress, and steps back down to floor! */
    in.linked     = 1;
    in.atten_step = 31u;
    in.rx_power   = 158000u;
    uint64_t relink_t = 15000000u;
    for (int i = 0; i < 160; i++) {
        in.now_us = relink_t + (uint64_t)i * 200000u;
        fpvos_tx_tpc_step(&t, &in, &out);
    }
    assert(t.cur_hdb == FPVOS_TPC_MIN_HDB);
}

/* Missed bursts while the signal is known: no further than the path loss and the stress margin ask for. */
static void test_misses_with_known_signal_are_limited(void) {
    struct fpvos_tx_tpc t;
    struct fpvos_tx_tpc_in in;
    struct fpvos_tx_tpc_out out;
    memset(&in, 0, sizeof in);
    in.linked      = 1;
    in.gain_valid  = 1;
    in.rx_power    = 158000u;
    in.air_dbm_hdb = 40;
    in.reg_cap_hdb = 58;

    /* Close by, two or more missed every second (interference at the goggles): stays at the floor */
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 4);
    in.atten_step = 31u;
    for (int i = 0; i < 300; i++) {
        in.now_us        = 1000000u + (uint64_t)i * 200000u;
        in.missed_bursts = (i % 5 == 2) ? 3u : 0u;
        in.missed_streak = (i % 25 == 2) ? 2u : 0u;
        fpvos_tx_tpc_step(&t, &in, &out);
        assert(t.cur_hdb == 4);
    }

    /* Further away (75 dB: +10 dBm wanted): at once up by the stress margin, and never more */
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 20);
    in.atten_step = 15u;
    for (int i = 0; i < 300; i++) {
        in.now_us        = 1000000u + (uint64_t)i * 200000u;
        in.missed_bursts = (i % 5 == 2) ? 3u : 0u;
        in.missed_streak = 0u;
        fpvos_tx_tpc_step(&t, &in, &out);
        assert(t.cur_hdb <= 20 + FPVOS_TPC_STRESS_MAX_HDB);
        if (i == 2) assert(t.cur_hdb == 20 + FPVOS_TPC_STRESS_MAX_HDB && out.reason == FPVOS_TPC_WHY_FADE);
    }

    /* The same misses with a lost reply: that is about us, up without that limit */
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 4);
    in.atten_step    = 31u;
    in.missed_bursts = 2u;
    in.lost_replies  = 1u;
    in.now_us        = 1000000u;
    fpvos_tx_tpc_step(&t, &in, &out);
    assert(t.cur_hdb == 16 && out.reason == FPVOS_TPC_WHY_REPLY);
}

/* The air unit goes up from 16 to 23 dBm and down again, on the same path: ours stays where it is */
static void test_air_power_change_moves_nothing(void) {
    struct fpvos_tx_tpc t;
    struct fpvos_tx_tpc_in in;
    struct fpvos_tx_tpc_out out;
    memset(&in, 0, sizeof in);
    in.linked      = 1;
    in.gain_valid  = 1;
    in.reg_cap_hdb = 58;
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 16); /* 16 dBm at 28 dB: 73 dB, +8 dBm wanted */
    for (int i = 0; i < 300; i++) {
        const int up = i >= 100 && i < 200;
        in.now_us      = 1000000u + (uint64_t)i * 200000u;
        in.air_dbm_hdb = up ? 46 : 32;
        in.atten_step  = up ? 17u : 14u;       /* 6 dB, */
        in.rx_power    = up ? 199000u : 158000u; /* and 1 */
        fpvos_tx_tpc_step(&t, &in, &out);
        assert(t.cur_hdb == 16);
    }
}

static void test_thermal_throttle_blocks_up_allows_down(void) {
    /* 1. While thermally throttled, range loss / lost replies / fade MUST NOT step power up. */
    struct fpvos_tx_tpc t;
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 25); /* +12.5 dBm */
    struct fpvos_tx_tpc_in in;
    struct fpvos_tx_tpc_out out;
    memset(&in, 0, sizeof in);
    in.linked           = 1;
    in.gain_valid       = 1;
    in.atten_step       = 0u;     /* weak signal -> wants +29 dBm */
    in.rx_power         = 10000u;
    in.air_dbm_hdb      = 40;
    in.reg_cap_hdb      = 58;
    in.thermal_throttle = 1;

    for (int i = 0; i < 10; i++) {
        in.now_us        = 1000000u + (uint64_t)i * 200000u;
        in.lost_replies  = (i == 3) ? 2u : 0u;
        in.missed_bursts = (i == 5) ? 3u : 0u;
        in.missed_streak = in.missed_bursts;
        fpvos_tx_tpc_step(&t, &in, &out);
        assert(out.changed == 0);
        assert(t.cur_hdb == 25);
    }

    /* Once PA cools and thermal_throttle clears, TPC resumes stepping up immediately. */
    in.thermal_throttle = 0;
    in.lost_replies     = 0u;
    in.missed_bursts    = 0u;
    in.missed_streak    = 0u;
    in.now_us           = 4000000u;
    fpvos_tx_tpc_step(&t, &in, &out);
    assert(out.changed == 1);
    assert(out.reason == FPVOS_TPC_WHY_RANGE);
    assert(t.cur_hdb > 25);

    /* 2. While thermally throttled at close range, cool-down step-down IS still allowed. */
    fpvos_tx_tpc_init(&t, 1, FPVOS_TPC_MIN_HDB, 58, 25);
    in.atten_step       = 31u;
    in.rx_power         = 158000u;
    in.thermal_throttle = 1;
    for (int i = 0; i < 75; i++) {
        in.now_us = 1000000u + (uint64_t)i * 200000u;
        fpvos_tx_tpc_step(&t, &in, &out);
    }
    assert(t.cur_hdb == FPVOS_TPC_MIN_HDB);
}

int main(void) {
    test_pwr_rel_hdb();
    test_disabled_noop();
    test_close_range_step_down();
    test_target_minus65_range_budget();
    test_air_power_toggle_invariance();
    test_range_ramp_and_ce_fcc_caps();
    test_hysteresis_no_hunting();
    test_single_miss_does_not_boost();
    test_lost_reply_boost_and_recovery();
    test_fade_and_unlink_emergency_boost();
    test_misses_with_known_signal_are_limited();
    test_air_power_change_moves_nothing();
    test_thermal_throttle_blocks_up_allows_down();
    printf("fpvos_tx_tpc_test: ALL PASS\n");
    return 0;
}
