/*
 * fpvos_tx_sched_test.c — host checks for the L1C one-reply-per-cycle TX scheduler math
 * (include/fpvos_tx_sched.h) and the AP CMD_SCHED_CTL safety gates against the real
 * ar8030_tx.c program / TXDFE descriptor builders.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "ar8030_tx.h"
#include "fpvos_l1c_lite.h"
#include "fpvos_track.h"
#include "fpvos_tx_sched.h"

static int g_fail;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "%s:%d: CHECK failed: %s\n", __FILE__, __LINE__, #c); \
            g_fail++;                                                    \
        }                                                                \
    } while (0)

_Static_assert(sizeof(struct fpvos_sched) == FPVOS_SCHED_SIZE, "sched block size");
_Static_assert(FPVOS_SCHED_BASE + FPVOS_SCHED_SIZE <= 0x733f8700u, "sched block inside zeroed range");

static void test_bb28(void) {
    CHECK(fpvos_sched_lin(0u) == 0u);
    CHECK(fpvos_sched_lin((1023u << 20) | 122879u) == FPVOS_SCHED_WRAP - 1u);
    for (uint32_t lin = 0u; lin < FPVOS_SCHED_WRAP; lin += 7919u * 13u)
        CHECK(fpvos_sched_lin(fpvos_sched_bb28(lin)) == lin);
    CHECK(fpvos_sched_sub(5u, 10u) == FPVOS_SCHED_WRAP - 5u);
    CHECK(fpvos_sched_sub(10u, 5u + FPVOS_SCHED_WRAP) == 5u);
}

static void test_split(void) {
    CHECK(FPVOS_SCHED_WAIT_WORDS == 4u && FPVOS_SCHED_WAIT_MIN == 4u);
    CHECK(FPVOS_SCHED_WAIT_MAX == 4u * 0xffffu);
    for (uint32_t w = FPVOS_SCHED_WAIT_MIN; w <= FPVOS_SCHED_WAIT_MAX; w++) {
        uint32_t ww[FPVOS_SCHED_WAIT_WORDS];
        fpvos_sched_split(w, ww);
        uint32_t sum = 0u;
        int bad = 0;
        for (uint32_t i = 0u; i < FPVOS_SCHED_WAIT_WORDS; i++) {
            if (ww[i] < 1u || ww[i] > 0xffffu) bad = 1;
            sum += ww[i];
        }
        if (bad || sum != w) {
            CHECK(0 && "split range");
            break;
        }
        uint32_t ref[AR8030_S2_RFC_WAIT_WORDS];
        if (ar8030_s2_rfc_split_wait(w, ref) != 0 ||
            ref[0] != ww[0] || ref[1] != ww[1] || ref[2] != ww[2] || ref[3] != ww[3]) {
            CHECK(0 && "agrees with ar8030_s2_rfc_split_wait range");
            break;
        }
    }
    CHECK(fpvos_sched_decide(3u) == FPVOS_SCHED_MISSED);
    CHECK(fpvos_sched_decide(4u) == FPVOS_SCHED_FIRE);
    CHECK(fpvos_sched_decide(FPVOS_SCHED_WAIT_MAX) == FPVOS_SCHED_FIRE);
    CHECK(fpvos_sched_decide(FPVOS_SCHED_WAIT_MAX + 1u) == FPVOS_SCHED_NOT_YET);
    CHECK(fpvos_sched_decide(FPVOS_SCHED_WRAP - 100u) == FPVOS_SCHED_MISSED);
}

/* One reply per cycle over many subframes: exactly one fire per cycle, each tick-exact
 * on air (sf base + lat_total + wait == target), across the 1024-sf bb28 wrap. */
static void test_schedule(double period_ticks, uint32_t lat_total, uint32_t start_sf) {
    uint32_t period_q8 = (uint32_t)llround(period_ticks * 256.0);
    uint32_t tx = (start_sf * FPVOS_SCHED_TICKS_SF + 400000u) % FPVOS_SCHED_WRAP, frac = 0u;
    double ideal = (double)tx;
    uint32_t fires = 0u, late = 0u;
    double max_err = 0.0;
    const uint32_t n_sf = 3u * 1024u + 17u;
    for (uint32_t i = 0; i < n_sf; i++) {
        uint32_t sf = (start_sf + i) & 1023u;
        uint32_t w = fpvos_sched_wait(tx, sf, lat_total);
        int d = fpvos_sched_decide(w);
        for (int g = 0; g < 4 && d == FPVOS_SCHED_MISSED; g++) {
            late++;
            fpvos_sched_advance(&tx, &frac, period_q8);
            ideal += period_ticks;
            w = fpvos_sched_wait(tx, sf, lat_total);
            d = fpvos_sched_decide(w);
        }
        if (d != FPVOS_SCHED_FIRE) continue;
        uint32_t on_air = (sf * FPVOS_SCHED_TICKS_SF + lat_total + w) % FPVOS_SCHED_WRAP;
        CHECK(on_air == tx);
        double e = (double)tx - fmod(ideal, (double)FPVOS_SCHED_WRAP);
        if (e > 0.5 * FPVOS_SCHED_WRAP) e -= FPVOS_SCHED_WRAP;
        if (e < -0.5 * FPVOS_SCHED_WRAP) e += FPVOS_SCHED_WRAP;
        double err = fabs(e);
        if (err > max_err) max_err = err;
        uint32_t hold = fpvos_sched_hold(lat_total, w, 204800u);
        CHECK(hold >= 3u && hold <= 7u);
        /* power-down is not before the burst end */
        CHECK((hold - 1u) * FPVOS_SCHED_TICKS_SF >= lat_total + w + 204800u ||
              hold == 7u);
        fires++;
        fpvos_sched_advance(&tx, &frac, period_q8);
        ideal += period_ticks;
    }
    double expect = (double)n_sf * FPVOS_SCHED_TICKS_SF / period_ticks;
    CHECK(fabs((double)fires - expect) <= 1.5);
    CHECK(late == 0u);
    CHECK(max_err < 1.5); /* integer tick (frac kept separately) + Q8 period rounding drift */
    printf("  schedule T=%.1f lat=%u: %u fires (expect %.1f) late=%u max_err=%.3f ticks\n",
           period_ticks, lat_total, fires, expect, late, max_err);
}

/* An anchor far in the past is caught up within a few RFC calls (4 cycles per call). */
static void test_catch_up(void) {
    uint32_t period_q8 = (uint32_t)llround(692293.6 * 256.0);
    uint32_t tx = 0u, frac = 0u, late = 0u;
    uint32_t sf = 40u; /* 4.9 M ticks ~ 7 cycles after the anchor */
    for (uint32_t call = 0; call < 4u; call++, sf++) {
        uint32_t w = fpvos_sched_wait(tx, sf, AR8030_S2_PRE_SLOT_ADVANCE);
        for (int g = 0; g < 4 && fpvos_sched_decide(w) == FPVOS_SCHED_MISSED; g++) {
            late++;
            fpvos_sched_advance(&tx, &frac, period_q8);
            w = fpvos_sched_wait(tx, sf, AR8030_S2_PRE_SLOT_ADVANCE);
        }
    }
    CHECK(late == 8u); /* cycles 0..7 lie before sf 40's commit: skipped, never fired */
    CHECK(tx > sf * FPVOS_SCHED_TICKS_SF);
}

/* Gain writes against the mute words of rx_mute, over whole cycles, across the timer's wrap and with next_tx either way round */
static void test_spi0_free(void) {
    const uint32_t pq8 = 177228834u, period = pq8 >> 8, burst = 221184u, G = FPVOS_SCHED_SPI0_GUARD;
    for (uint32_t start = 1000u; start < FPVOS_SCHED_WRAP; start += FPVOS_SCHED_WRAP / 7u) {
        uint32_t open = 0u, n = 0u;
        for (uint32_t t = 0u; t < period; t += 977u, n++) {
            const uint32_t now = (start + t) % FPVOS_SCHED_WRAP;
            const int want = t > burst + G && t < period - G;
            CHECK(fpvos_sched_spi0_free(now, start, pq8, burst) == want);                                  /* its own start */
            CHECK(fpvos_sched_spi0_free(now, (start + period) % FPVOS_SCHED_WRAP, pq8, burst) == want);     /* the one after */
            CHECK(fpvos_sched_spi0_free(now, (start + 2u * period) % FPVOS_SCHED_WRAP, pq8, burst) == want);
            open += (uint32_t)want;
        }
        CHECK(open > n / 2u);
    }
    CHECK(fpvos_sched_spi0_free(5u, 0u, 0u, 0u) == 1); /* no scheduler */
}

/* When no burst is on air, seen from any time in the cycle, before and after the block the place is given for */
static void test_pause(void) {
    fpvos_bins_sched s;
    memset(&s, 0, sizeof s);
    s.period = 129229504; /* 5633.96 us */
    s.pos = 1234 * 4096;
    const double at0 = 1234.0 * 122880 / 5600, period = 692301.0;
    for (uint32_t block = 5000u; block < FPVOS_SCHED_WRAP; block += FPVOS_SCHED_WRAP / 5u) {
        uint32_t open = 0u, n = 0u;
        for (int32_t t = -100000; t < 1500000; t += 1777, n++) {
            const uint32_t now = (uint32_t)(((int64_t)block + t + FPVOS_SCHED_WRAP) % FPVOS_SCHED_WRAP);
            double p = fmod(t - at0 + 4 * period, period);
            const int free_ = fpvos_track_pause(&s, block, now);
            if (p > 322331.0 + 7600 && p < period - 7600) CHECK(free_);
            if (p < 322331.0 + 7100 || p > period - 7100) CHECK(!free_);
            open += (uint32_t)free_;
        }
        CHECK(open > n * 4u / 10u);
    }
}

static void test_gates(void) {
    ar8030_s2_rfc_tx_prog p;
    uint16_t raw_on[32];
    uint32_t spi[64];
    for (uint8_t cm = 1u; cm <= 3u; cm++) {
        CHECK(ar8030_s2_build_rfc_tx_prog(0u, cm, AR8030_S2_TX_GAIN_SAFE_MIN, 0x20u, 204800u, &p) == 0);
        CHECK(p.spi_count <= 64u && p.desc_count >= 4u && p.desc_count <= 32u);
        CHECK(fpvos_sched_spi_safe(p.spi_words, p.spi_count));
        /* without the TX-off tail the TX chain stays on: must be rejected */
        size_t n_on = ar8030_s2_build_tx_on_spi(cm, AR8030_S2_TX_GAIN_SAFE_MIN, 0x20u, raw_on, 32u);
        for (uint32_t i = 0; i < n_on; i++) spi[i] = raw_on[i];
        CHECK(!fpvos_sched_spi_safe(spi, (uint32_t)n_on));
    }
    uint32_t hot[4] = { 0x0780u, 0x7c05u, 0x25ffu, 0x7c00u };
    CHECK(!fpvos_sched_spi_safe(hot, 4u));
    uint32_t hot0[3] = { 0x0780u, 0x7c00u, 0x2516u };
    CHECK(!fpvos_sched_spi_safe(hot0, 3u));
    uint32_t other[4] = { 0x0780u, 0x7c06u, 0x1080u, 0x7c00u };
    CHECK(!fpvos_sched_spi_safe(other, 4u));
    uint32_t bad_rffe[2] = { 0x02000001u, 0x01u };
    CHECK(!fpvos_sched_spi_safe(bad_rffe, 2u));
    /* TX registers: gain within the clamp, known enable/mode values, must end off */
    uint32_t ok_onoff[8] = { 0x0780u, 0x7c00u, 0x1715u, 0x160fu, 0x1007u, 0x166bu, 0x1000u, 0x160fu };
    CHECK(fpvos_sched_spi_safe(ok_onoff, 8u));
    uint32_t route_ok[9] = { 0x0780u, 0x7c00u, 0x110bu, 0x1715u, 0x160fu, 0x1007u, 0x166bu, 0x1000u, 0x160fu };
    CHECK(fpvos_sched_spi_safe(route_ok, 9u));
    uint32_t route_lb[3] = { 0x0780u, 0x7c00u, 0x114bu };
    CHECK(!fpvos_sched_spi_safe(route_lb, 3u));                  /* loopback route is not allowed */
    CHECK(!fpvos_sched_spi_safe(ok_onoff, 6u));                  /* TX left on */
    uint32_t hi_gain[3] = { 0x0780u, 0x7c00u, 0x1741u };
    CHECK(!fpvos_sched_spi_safe(hi_gain, 3u));                   /* above the bench clamp */
    uint32_t en6[4] = { 0x0780u, 0x7c00u, 0x1006u, 0x1000u };
    CHECK(!fpvos_sched_spi_safe(en6, 4u));                       /* unknown enable value */
    uint32_t rx_bad[3] = { 0x0780u, 0x7c00u, 0x2005u };
    CHECK(!fpvos_sched_spi_safe(rx_bad, 3u));                    /* unknown RX enable value */
    uint32_t rx_left_off[3] = { 0x0780u, 0x7c00u, 0x2000u };
    CHECK(!fpvos_sched_spi_safe(rx_left_off, 3u));               /* RX chain must be restored */
    uint32_t rx_ok[6] = { 0x0780u, 0x7c00u, 0x2000u, 0x2001u, 0x217du, 0x217cu };
    CHECK(fpvos_sched_spi_safe(rx_ok, 6u));
    uint32_t wake_ok[11] = { 0x0780u, 0x78c3u, 0x7c02u, 0x4269u, 0x7800u, 0x7c00u, 0x78c3u, 0x7c02u, 0x4268u, 0x7800u, 0x7c00u };
    CHECK(fpvos_sched_spi_safe(wake_ok, 11u));
    CHECK(!fpvos_sched_spi_safe(wake_ok, 4u));                   /* broadcast left on */
    uint32_t wake_bad[5] = { 0x0780u, 0x78c3u, 0x7c02u, 0x4566u, 0x7800u };
    CHECK(!fpvos_sched_spi_safe(wake_bad, 5u));                  /* only reg 0x42 in TX-bank broadcast */
    uint32_t bank3_ok[5] = { 0x0780u, 0x7c03u, 0x4500u, 0x4100u, 0x7c00u };
    CHECK(fpvos_sched_spi_safe(bank3_ok, 5u));
    CHECK(!fpvos_sched_spi_safe(bank3_ok, 4u));                  /* must return to bank 0 */
    uint32_t bank3_bad[4] = { 0x0780u, 0x7c03u, 0x46ffu, 0x7c00u };
    CHECK(!fpvos_sched_spi_safe(bank3_bad, 4u));                 /* non-stock bias value */
    uint32_t bc_rx[5] = { 0x0780u, 0x783cu, 0x7c02u, 0x4269u, 0x7800u };
    CHECK(!fpvos_sched_spi_safe(bc_rx, 5u));                     /* RX-bank broadcast is not ours */
    /* full programs pass the gate */
    for (uint8_t cm = 1u; cm <= 3u; cm++) {
        ar8030_s2_rfc_tx_fe_opts fo; memset(&fo, 0, sizeof fo);
        fo.rx_off = 1u;
        ar8030_s2_rfc_tx_prog pp;
        CHECK(ar8030_s2_build_rfc_tx_prog_ex(0u, cm, 0x15u, 0x20u, 2000u, &fo, &pp) == 0);
        CHECK(fpvos_sched_spi_safe(pp.spi_words, pp.spi_count));
    }
#if !TG_S2DSP_BOARD_N3 /* on the N3 ant 0/1 are on the chip that transmits: test_rx_off() */
    /* rx_mute: ant 0/1 (the other RFIC, SPI port 0) off during the burst; nothing else in the program moves */
    for (uint32_t v = 0u; v < 4u; v++) {
        const uint32_t burst = (v & 1u) ? 2000u : AR8030_S2_MAX_TX_BURST_TICKS;
        ar8030_s2_rfc_tx_fe_opts fo; memset(&fo, 0, sizeof fo);
        fo.fem_bank1_en = 1u; fo.fem_bank1_tx = 0x57u; fo.fem_bank1_rx = 0x4bu;
        if (v & 2u) { fo.fem_bank2_en = 1u; fo.fem_bank2_tx = 1u; fo.fem_bank2_rx = 2u; }
        ar8030_s2_rfc_tx_prog a, b;
        CHECK(ar8030_s2_build_rfc_tx_prog_ex(1u, 1u, 0x15u, 0x20u, burst, &fo, &a) == 0);
        fo.rx_mute = 1u;
        CHECK(ar8030_s2_build_rfc_tx_prog_ex(1u, 1u, 0x15u, 0x20u, burst, &fo, &b) == 0);
        CHECK(b.spi_count <= 64u && b.desc_count <= 32u);
        CHECK(fpvos_sched_spi_safe(b.spi_words, b.spi_count));
        CHECK(!fpvos_sched_spi_safe(b.spi_words, b.spi_count - 7u)); /* chains left off */

        static const uint32_t off_w[4] = { 0x0780u, 0x7c00u, 0x2000u, 0x2800u };
        static const uint32_t on_w[8] = { 0x0780u, 0x7c00u, 0x2001u, 0x217du, 0x217cu, 0x2801u, 0x297du, 0x297cu };
        uint32_t left[32], n = 0u, port0 = 0u, start = 0u, stop = 0u, off_at = 0u, on_at = 0u, tx_off_at = 0u;
        for (uint32_t i = 0u; i < b.desc_count; i++) {
            const uint32_t w = b.desc_words[i];
            if (w == 0x30110a8cu) start = i;
            if (w == 0x301001eau) stop = i;
            if ((w & 0xfe000000u) == 0x92000000u && stop) tx_off_at = i;
            if ((w & 0xfe000000u) == 0x90000000u) {
                const uint32_t cnt = ((w >> 19) & 0x3fu) + 2u, at = w & 0xffffu;
                if (port0++ == 0u) {
                    off_at = i;
                    CHECK(cnt == 4u && memcmp(&b.spi_words[at], off_w, sizeof off_w) == 0);
                } else {
                    on_at = i;
                    CHECK(cnt == 8u && memcmp(&b.spi_words[at], on_w, sizeof on_w) == 0);
                    CHECK(b.desc_words[i - 1u] == 6u * AR8030_S2_RFC_SPI_WORD_TICKS); /* the TX-off burst has ended */
                    n--;                                                          /* that wait is ours too */
                }
                continue;
            }
            left[n++] = w;
        }
        CHECK(port0 == 2u);
        CHECK(off_at == start + 1u);                             /* after the start strobe: on-air time unchanged */
        const uint32_t post_fem = (v & 2u) ? 3u : 1u;            /* cold-switch: PA-off -> SPDT -> FEM-RX */
        CHECK(stop > off_at && tx_off_at > stop && on_at == tx_off_at + post_fem + 2u);
        CHECK(b.desc_words[on_at + 1u] == 0x0000000au);          /* then the stock tail */
        CHECK(fpvos_sched_desc_safe(a.desc_words, a.desc_count, AR8030_S2_MAX_TX_BURST_TICKS));
        CHECK(fpvos_sched_desc_safe(b.desc_words, b.desc_count, AR8030_S2_MAX_TX_BURST_TICKS));
        CHECK(n == a.desc_count && memcmp(left, a.desc_words, n * 4u) == 0);
        CHECK(memcmp(a.spi_words, b.spi_words, a.spi_count * 4u) == 0);
        CHECK(ar8030_s2_build_rfc_tx_prog_ex(0u, 1u, 0x15u, 0x20u, burst, &fo, &b) != 0); /* port 0 transmits */
    }
    /* Cold-switching & descriptor safety validator negative tests */
    {
        /* Hot-switching SPDT while FEM#0 PA is ON (0x57) must be rejected */
        uint32_t hot_sw[9] = { 0x383c0028u, 0x27u, 0x29570001u, 0x2a0100fau, 0x294b0001u, 0xau, 0x10000000u, 1u, 1u };
        CHECK(!fpvos_sched_desc_safe(hot_sw, 9u, AR8030_S2_MAX_TX_BURST_TICKS));
        /* Simultaneous FEM#0 TX+RX bits (0x5f -> f0=7 -> CTX+CRX) must be rejected */
        uint32_t txrx[8] = { 0x383c0028u, 0x27u, 0x295f0001u, 0x294b0001u, 0xau, 0x10000000u, 1u, 1u };
        CHECK(!fpvos_sched_desc_safe(txrx, 8u, AR8030_S2_MAX_TX_BURST_TICKS));
        /* PA left ON at end of descriptor list must be rejected */
        uint32_t pa_on[7] = { 0x383c0028u, 0x27u, 0x29570001u, 0xau, 0x10000000u, 1u, 1u };
        CHECK(!fpvos_sched_desc_safe(pa_on, 7u, AR8030_S2_MAX_TX_BURST_TICKS));
        /* Burst duration exceeding max_burst_ticks must be rejected */
        uint32_t long_b[9] = { 0x383c0028u, 0x27u, 0x30110a8cu, 0x0000ffffu, 0x301001eau, 0xau, 0x10000000u, 1u, 1u };
        CHECK(fpvos_sched_desc_safe(long_b, 9u, 70000u));
        CHECK(!fpvos_sched_desc_safe(long_b, 9u, 60000u));
        /* L1C authoritative gain patch updates Bank-0 0x17/0x3f independently */
        uint32_t spi_p[8] = { 0x0780u, 0x7c00u, 0x1715u, 0x160fu, 0x1007u, 0x166bu, 0x1000u, 0x160fu };
        CHECK(fpvos_sched_spi_patch_gain(spi_p, 8u, 0x52u) == 1u);
        CHECK(spi_p[2] == 0x1752u);
        CHECK(!fpvos_sched_spi_safe(spi_p, 8u));                  /* host cap 0x15 still rejects 0x52 */
        CHECK(fpvos_sched_spi_safe_ex(spi_p, 8u, 0x52u));         /* L1C solved cap accepts 0x52 */
        uint32_t spi_2t[14] = { 0x0780u, 0x7c00u, 0x1715u, 0x160fu, 0x1007u, 0x166bu,
                                0x3f15u, 0x3e0fu, 0x3807u, 0x3e6bu, 0x1000u, 0x160fu, 0x3800u, 0x3e0fu };
        CHECK(fpvos_sched_spi_patch_gain_pair(spi_2t, 14u, 0x42u, 0x55u) == 2u);
        CHECK(spi_2t[2] == 0x1742u && spi_2t[6] == 0x3f55u);
        CHECK(fpvos_sched_spi_safe_pair(spi_2t, 14u, 0x42u, 0x55u));
        CHECK(!fpvos_sched_spi_safe_pair(spi_2t, 14u, 0x41u, 0x55u));
        CHECK(!fpvos_sched_spi_safe_pair(spi_2t, 14u, 0x42u, 0x54u));
    }
#endif
    /* stock's second enable variant: exact words only, still must end off */
    uint32_t aux_ok[11] = { 0x0780u, 0x7c00u, 0x1715u, 0x160fu, 0x1007u, 0x7c03u, 0x7291u, 0x7c00u, 0x167bu, 0x1000u, 0x160fu };
    CHECK(fpvos_sched_spi_safe(aux_ok, 11u));
    CHECK(!fpvos_sched_spi_safe(aux_ok, 9u));                    /* TX left on */
    uint32_t aux_bad[4] = { 0x0780u, 0x7c03u, 0x72ffu, 0x7c00u };
    CHECK(!fpvos_sched_spi_safe(aux_bad, 4u));                   /* non-stock value */
    uint32_t bank1_bad[4] = { 0x0780u, 0x7c01u, 0x5400u, 0x7c00u };
    CHECK(!fpvos_sched_spi_safe(bank1_bad, 4u));                 /* sleep value would stop the LO */
    uint32_t rxbank_bad[6] = { 0x0780u, 0x783cu, 0x7c04u, 0x4368u, 0x7800u, 0x7c00u };
    CHECK(!fpvos_sched_spi_safe(rxbank_bad, 6u));                /* RX banks may only be woken */
    uint32_t bcast[3] = { 0x0780u, 0x78c3u, 0x7c00u };
    CHECK(!fpvos_sched_spi_safe(bcast, 3u));                     /* broadcast/bank writes */

    /* Dual-chain 1T (Ch0, Ch1) and 2T-CDD (Ch0+Ch1) RFC programs: TX mask, desc lane/PA match, per-chain gain patch. */
    static const uint8_t k_cm[3]  = { 1u, 2u, 3u };
    static const uint8_t k_b1t[3] = { 0x57u, 0xabu, 0xb7u };
    for (int ci = 0; ci < 3; ci++) {
        ar8030_s2_rfc_tx_fe_opts fe;
        memset(&fe, 0, sizeof fe);
        fe.fem_bank1_en = 1u; fe.fem_bank1_tx = k_b1t[ci]; fe.fem_bank1_rx = 0x4bu;
        fe.fem_bank2_en = 1u; fe.fem_bank2_tx = 0x03u; fe.fem_bank2_rx = 0x03u;
        fe.rx_off = 2u; fe.rx_mute = 1u;
        ar8030_s2_rfc_tx_prog p2;
        CHECK(ar8030_s2_build_rfc_tx_prog_ex(1u, k_cm[ci], 0x15u, 0x20u,
                                             ar8030_s2_txdfe_burst_ticks(9216u), &fe, &p2) == 0);
        CHECK(fpvos_sched_spi_tx_mask(p2.spi_words, p2.spi_count) == k_cm[ci]);
        CHECK(fpvos_sched_spi_safe(p2.spi_words, p2.spi_count));
        CHECK(fpvos_sched_desc_safe(p2.desc_words, p2.desc_count, AR8030_S2_MAX_TX_BURST_TICKS));
        CHECK(fpvos_sched_desc_tx_match(p2.desc_words, p2.desc_count, AR8030_S2_TXDFE_5G_LANE, k_cm[ci]));
        /* The antenna switch: only the antennas that the power was solved for */
        static const uint8_t k_ant[3][2] = { { 2u, 0u }, { 0u, 3u }, { 2u, 3u } };
        for (uint8_t a0 = 0u; a0 < 5u; a0++) for (uint8_t a1 = 0u; a1 < 5u; a1++) {
            const uint8_t ant[2] = { a0, a1 };
            const int same = (!(k_cm[ci] & 1u) || a0 == k_ant[ci][0]) && (!(k_cm[ci] & 2u) || a1 == k_ant[ci][1]);
            CHECK(fpvos_sched_desc_ant_match(p2.desc_words, p2.desc_count, k_cm[ci], ant) == same);
        }
        ar8030_s2_rfc_tx_prog no_switch = p2, other_state = p2, second = p2;
        for (uint32_t i = 0u; i < p2.desc_count; i++) {
            if (p2.desc_words[i] >> 24 == 0x2au) no_switch.desc_words[i] = 1u; /* it only waits instead */
            if ((p2.desc_words[i] >> 16) == (0x2900u | k_b1t[ci])) {
                other_state.desc_words[i] = p2.desc_words[i] & ~((k_cm[ci] & 1u) ? 0x00100000u : 0x00800000u); /* CTX without its amplifier */
                second.desc_words[i] = p2.desc_words[i] | 0x00b70000u;
            }
        }
        const uint8_t right[2] = { k_ant[ci][0], k_ant[ci][1] }, wrong[2] = { (uint8_t)(2u - k_ant[ci][0]), (uint8_t)(4u - k_ant[ci][1]) };
        CHECK(!fpvos_sched_desc_ant_match(no_switch.desc_words, no_switch.desc_count, k_cm[ci], right));
        CHECK(fpvos_sched_desc_ant_match(other_state.desc_words, other_state.desc_count, k_cm[ci], right));
        CHECK(!fpvos_sched_desc_ant_match(other_state.desc_words, other_state.desc_count, k_cm[ci], wrong));
        CHECK(fpvos_sched_desc_ant_match(second.desc_words, second.desc_count, k_cm[ci], right) == (k_cm[ci] == 3u));
        /* Cross-chain mismatch must be rejected */
        uint32_t wrong_cm = (k_cm[ci] == 3u) ? 1u : (k_cm[ci] ^ 3u);
        CHECK(!fpvos_sched_desc_tx_match(p2.desc_words, p2.desc_count, AR8030_S2_TXDFE_5G_LANE, wrong_cm));
        /* Independent Ch0 (0x12) and Ch1 (0x43) calibrated gain patching & validation */
        uint32_t want_p = ((k_cm[ci] & 1u) ? 1u : 0u) + ((k_cm[ci] & 2u) ? 1u : 0u);
        CHECK(fpvos_sched_spi_patch_gain_pair(p2.spi_words, p2.spi_count, 0x12u, 0x43u) == want_p);
        CHECK(fpvos_sched_spi_safe_pair(p2.spi_words, p2.spi_count, 0x12u, 0x43u));
        if (k_cm[ci] & 2u) CHECK(!fpvos_sched_spi_safe_pair(p2.spi_words, p2.spi_count, 0x12u, 0x42u));
        if (k_cm[ci] & 1u) CHECK(!fpvos_sched_spi_safe_pair(p2.spi_words, p2.spi_count, 0x11u, 0x43u));
    }

    uint32_t d[AR8030_S2_TXDFE_DESC_WORDS];
    const uint32_t slots[2] = { 0x73100000u, 0x7311e000u };
    for (int k = 0; k < 2; k++) {
        CHECK(ar8030_s2_build_txdfe_desc(slots[k], 25600u, (uint8_t)(0x50 + k), d) == 0);
        CHECK(fpvos_sched_txdfe_ok(d, slots[k], 25600u));
        CHECK(!fpvos_sched_txdfe_ok(d, slots[k ^ 1], 25600u));
        CHECK(!fpvos_sched_txdfe_ok(d, slots[k], 24576u));
    }
    /* both slots, at full size, fit the TXDFE0 window */
    CHECK(slots[0] + 25600u * 4u <= AR8030_S2_TXDFE_DMA_MAX_END);
    CHECK(slots[1] + 25600u * 4u <= AR8030_S2_TXDFE_DMA_MAX_END);

    /* Hold duration covers commit->next-sf offset when lat_total is uncalibrated (< 1 sf) */
    CHECK(fpvos_sched_hold(5280u, 2u, ar8030_s2_txdfe_burst_ticks(1024u)) == 3u);
    CHECK(fpvos_sched_hold(5280u, 2u, ar8030_s2_txdfe_burst_ticks(20864u)) == 4u);
    CHECK(fpvos_sched_hold(5280u, 100000u, ar8030_s2_txdfe_burst_ticks(25600u)) == 5u);
    CHECK(fpvos_sched_hold(128120u, 100000u, ar8030_s2_txdfe_burst_ticks(25600u)) == 5u);
}

static void test_schedule_nonidle(double period_ticks, uint32_t lat_total) {
    uint32_t period_q8 = (uint32_t)llround(period_ticks * 256.0);
    uint32_t tx = 400000u, frac = 0u, fires = 0u, late = 0u;
    const uint32_t n_sf = 3u * 1024u;
    for (uint32_t i = 0; i < n_sf; i++) {
        /* 1 in 6 subframes (~17%) is non-idle (stock RFC program); 4-word wait skips cleanly over it. */
        if ((i % 6u) == 0u) continue;
        uint32_t sf = i & 1023u;
        uint32_t w = fpvos_sched_wait(tx, sf, lat_total);
        int d = fpvos_sched_decide(w);
        for (int g = 0; g < 4 && d == FPVOS_SCHED_MISSED; g++) {
            late++;
            fpvos_sched_advance(&tx, &frac, period_q8);
            w = fpvos_sched_wait(tx, sf, lat_total);
            d = fpvos_sched_decide(w);
        }
        if (d != FPVOS_SCHED_FIRE) continue;
        fires++;
        fpvos_sched_advance(&tx, &frac, period_q8);
    }
    double expect = (double)n_sf * FPVOS_SCHED_TICKS_SF / period_ticks;
    CHECK(fabs((double)fires - expect) <= 1.5);
    CHECK(late == 0u);
    printf("  schedule-nonidle (17%% busy) T=%.1f: %u fires (expect %.1f) late=%u\n",
           period_ticks, fires, expect, late);
}

static uint32_t count_spi(const ar8030_s2_rfc_tx_prog *p, uint32_t w) {
    uint32_t n = 0u;
    for (uint32_t i = 0u; i < p->spi_count; i++) n += p->spi_words[i] == w;
    return n;
}

/* rx_off: 1 is the receiver of the chain that transmits, 2 both of that chip; each off once and on again once. */
static void test_rx_off(void) {
    for (uint8_t off = 0u; off <= 2u; off++) {
        ar8030_s2_rfc_tx_fe_opts fe;
        ar8030_s2_rfc_tx_prog p;
        memset(&fe, 0, sizeof fe);
        fe.rx_off = off;
        CHECK(ar8030_s2_build_rfc_tx_prog_ex(1u, 1u, AR8030_S2_TX_GAIN_SAFE_MIN, 0x20u, 8192u, &fe, &p) == 0);
        CHECK(count_spi(&p, 0x2000u) == (off >= 1u) && count_spi(&p, 0x2001u) == (off >= 1u));
        CHECK(count_spi(&p, 0x2800u) == (off == 2u) && count_spi(&p, 0x2801u) == (off == 2u));
        CHECK(fpvos_sched_spi_safe(p.spi_words, p.spi_count));
    }
}

/* The N3's program: only its own amplifier pins, chip and lane, and always back to receive. */
static void test_n3_program(void) {
    const uint32_t lane = AR8030_S2_TXDFE_5G_LANE, port = AR8030_S2_TX_5G_SPI_PORT;
    ar8030_s2_rfc_tx_fe_opts fe;
    ar8030_s2_rfc_tx_prog p;
    memset(&fe, 0, sizeof fe);
    fe.fem_bank1_en = 1u;
    fe.fem_bank1_tx = 0x14u;
    fe.fem_bank1_rx = 0x4bu;
    fe.rx_off = 2u;
    fe.tx_off_first = 1u;
    CHECK(FPVOS_SCHED_SPI_WORD_TICKS == AR8030_S2_RFC_SPI_WORD_TICKS);
    for (uint32_t burst = 8192u; burst <= 245760u; burst += 237568u) {
        CHECK(ar8030_s2_build_rfc_tx_prog_ex((uint8_t)port, 1u, 0x80u, 0x20u, burst, &fe, &p) == 0 ||
              ar8030_s2_build_rfc_tx_prog_ex((uint8_t)port, 1u, AR8030_S2_TX_GAIN_SAFE_MIN, 0x20u, burst, &fe, &p) == 0);
        CHECK(fpvos_sched_spi_safe(p.spi_words, p.spi_count));
        CHECK(fpvos_sched_n3_safe(p.spi_words, p.spi_count, p.desc_words, p.desc_count, lane, port, 0x14u, 0x4bu, burst));
    }
#define N3_OK(d, n) fpvos_sched_n3_safe(p.spi_words, p.spi_count, d, n, lane, port, 0x14u, 0x4bu, p.burst_ticks)
    uint32_t d[AR8030_S2_RFC_MAX_DESC_WORDS];
    uint32_t i_tx = 0u, i_rx = 0u, n_gate = 0u;
    for (uint32_t i = 0u; i < p.desc_count; i++) {
        if (p.desc_words[i] == FPVOS_SCHED_BANK1(0x14u)) i_tx = i;
        if (p.desc_words[i] == FPVOS_SCHED_BANK1(0x4bu)) i_rx = i;
    }
    CHECK(i_tx && i_rx > i_tx);
    /* every other value of the pins, either way round */
    for (uint32_t v = 0u; v < 256u; v++) {
        memcpy(d, p.desc_words, sizeof d);
        d[i_tx] = FPVOS_SCHED_BANK1(v);
        CHECK(N3_OK(d, p.desc_count) == (v == 0x14u));
        memcpy(d, p.desc_words, sizeof d);
        d[i_rx] = FPVOS_SCHED_BANK1(v);
        CHECK(N3_OK(d, p.desc_count) == (v == 0x4bu));
    }
    /* another pin, bank 2, MIPI, the other chip, or a word nobody knows, at every place */
    const uint32_t bad[] = { 0x2a010001u, 0x2a020001u, 0x20000001u | 1u << 23 | 2u << 17 | 1u << 16, 0x20000001u | 22u << 17,
                             0x90000000u | (port ^ 1u) << 25, 0x98000000u, 0x38800000u | 1u << (18u + ((lane + 1u) & 3u)),
                             0x30010000u | 0xfu << 18, 0xffffffffu };
    for (uint32_t b = 0u; b < sizeof bad / sizeof bad[0]; b++) {
        for (uint32_t i = 0u; i < p.desc_count; i++) {
            memcpy(d, p.desc_words, sizeof d);
            d[i] = bad[b];
            CHECK(!N3_OK(d, p.desc_count));
        }
    }
    /* cut short: never left transmitting */
    for (uint32_t n = 0u; n <= i_rx + 1u; n++) CHECK(!N3_OK(p.desc_words, n));
    /* an end mark anywhere else, or none */
    for (uint32_t i = 0u; i < p.desc_count; i++) {
        memcpy(d, p.desc_words, sizeof d);
        if (d[i] == 0x10000000u) d[i] = 1u;
        else d[i] = 0x10000000u;
        /* behind the real one it would only end the ended program again: refused as well */
        CHECK(!N3_OK(d, p.desc_count) || (i > i_rx && p.desc_words[i] == 0x0000000au));
    }
    /* a longer burst than the one declared */
    CHECK(!fpvos_sched_n3_safe(p.spi_words, p.spi_count, p.desc_words, p.desc_count, lane, port, 0x14u, 0x4bu, 8192u));
    /* pins on for longer than a burst */
    memcpy(d, p.desc_words, sizeof d);
    for (uint32_t i = i_tx; i + 2u < i_rx; i++) {
        if ((d[i] & 0xffff0000u) == 0u || (d[i] & 0xffc30000u) == 0x38800000u) { d[i] |= 0xffffu; n_gate++; }
    }
    CHECK(n_gate && !N3_OK(d, p.desc_count));
    /* TX off first, its SPI wait, then the pins */
    const uint32_t i_off = i_rx - 2u, i_wait = i_rx - 1u;
    CHECK((p.desc_words[i_off] & 0xf8070000u) == 0x90000000u);
    const uint32_t need = (((p.desc_words[i_off] >> 19) & 0x3fu) + 2u) * AR8030_S2_RFC_SPI_WORD_TICKS;
    CHECK(p.desc_words[i_wait] == need);
    memcpy(d, p.desc_words, sizeof d);
    d[i_wait] = need - 1u; /* too short */
    CHECK(!N3_OK(d, p.desc_count));
    d[i_wait] = FPVOS_SCHED_N3_SETTLE_MAX + 1u; /* pins left on too long */
    CHECK(!N3_OK(d, p.desc_count));
    memcpy(d, p.desc_words, sizeof d); /* the old order: pins, then TX off */
    d[i_off] = p.desc_words[i_rx];
    d[i_wait] = p.desc_words[i_off];
    d[i_rx] = p.desc_words[i_wait];
    CHECK(!N3_OK(d, p.desc_count));
    memcpy(d, p.desc_words, sizeof d); /* no wait between TX off and the pins */
    d[i_wait] = p.desc_words[i_rx];
    d[i_rx] = need;
    CHECK(!N3_OK(d, p.desc_count));
    memcpy(d, p.desc_words, sizeof d); /* a gate word once TX is off */
    d[i_wait] = 0x38800000u | (1u << (18u + lane)) | need;
    CHECK(!N3_OK(d, p.desc_count));
    /* the Goggles 3's order, which stays the builder's default */
    fe.tx_off_first = 0u;
    CHECK(ar8030_s2_build_rfc_tx_prog_ex((uint8_t)port, 1u, AR8030_S2_TX_GAIN_SAFE_MIN, 0x20u, 8192u, &fe, &p) == 0);
    CHECK(!N3_OK(p.desc_words, p.desc_count));
    fe.tx_off_first = 1u;
    /* the Goggles 3's program */
    fe.fem_bank1_tx = 0x57u;
    CHECK(ar8030_s2_build_rfc_tx_prog_ex((uint8_t)port, 1u, AR8030_S2_TX_GAIN_SAFE_MIN, 0x20u, 8192u, &fe, &p) == 0);
    CHECK(!N3_OK(p.desc_words, p.desc_count));
    CHECK(!fpvos_sched_n3_quiet(p.spi_words, p.spi_count, p.desc_words, p.desc_count));
#undef N3_OK
    /* the dry run's */
    const uint32_t spi[2] = { 0x0780u, 0x7c00u };
    uint32_t q[7] = { 0x383c0028u, 0x27u, 0x90000000u, 0xau, 0x10000000u, 1u, 1u };
    CHECK(fpvos_sched_n3_quiet(spi, 2u, q, 7u));
    q[3] = FPVOS_SCHED_BANK1(0x4bu);
    CHECK(!fpvos_sched_n3_quiet(spi, 2u, q, 7u));
}

/* The N3's second antenna and both: each only with its own pins, lanes and chains, whichever way they are mixed up; and all three made
 * out of the program for both, as the L1C does while it chooses the antenna. */
static void test_n3_chains(void) {
    static const uint8_t pins[4] = { 0u, 0x14u, 0xa0u, 0xb4u };
    const uint32_t lane = AR8030_S2_TXDFE_5G_LANE, port = 1u, burst = 232887u;
    ar8030_s2_rfc_tx_fe_opts fe;
    memset(&fe, 0, sizeof fe);
    fe.fem_bank1_en = 1u;
    fe.fem_bank1_rx = 0x4bu;
    fe.rx_off = 2u;
    fe.tx_off_first = 1u;
    ar8030_s2_rfc_tx_prog both, p;
    fe.fem_bank1_tx = pins[3];
    CHECK(ar8030_s2_build_rfc_tx_prog_ex((uint8_t)port, 3u, 0x10u, 0x20u, burst, &fe, &both) == 0);
    for (uint32_t cm = 1u; cm <= 3u; cm++) {
        fe.fem_bank1_tx = pins[cm];
        CHECK(ar8030_s2_build_rfc_tx_prog_ex((uint8_t)port, (uint8_t)cm, 0x10u, 0x20u, burst, &fe, &p) == 0);
        uint32_t spi[64], desc[32];
        for (uint32_t made = 0u; made < 2u; made++) {
            const ar8030_s2_rfc_tx_prog *src = made ? &both : &p;
            memcpy(spi, src->spi_words, src->spi_count * 4u);
            fpvos_l1c_rfc_prepare_standalone(src->desc_words, src->desc_count, desc);
            if (made) fpvos_l1c_rfc_select_tx_route(spi, src->spi_count, desc, src->desc_count, lane, cm, pins[cm], 0u, 0u);
            const uint32_t sc = src->spi_count, dc = src->desc_count;
            CHECK(fpvos_sched_spi_tx_mask(spi, sc) == cm);
            const uint8_t g0 = (cm & 1u) ? 0x15u : 0u, g1 = (cm & 2u) ? 0x41u : 0u;
            CHECK(fpvos_sched_spi_patch_gain_pair(spi, sc, g0, g1) >= (cm == 3u ? 2u : 1u));
            for (uint32_t as = 0u; as <= 4u; as++) {
                for (uint32_t v = 0u; v < 256u; v++) {
                    CHECK(fpvos_sched_n3_safe_cm(spi, sc, desc, dc, lane, as, port, v, 0x4bu, burst) == (as == cm && v == pins[cm]));
                }
            }
            CHECK(!fpvos_sched_n3_safe_cm(spi, sc, desc, dc, lane, cm, 0u, pins[cm], 0x4bu, burst)); /* the other chip */
            CHECK(!fpvos_sched_n3_safe_cm(spi, sc, desc, dc, lane ^ 2u, cm, port, pins[cm], 0x4bu, burst)); /* the other lanes */
            CHECK(fpvos_sched_desc_tx_match(desc, dc, lane, cm));
            /* whatever the receive amplifiers go back to */
            for (uint32_t lna = 0u; lna < 16u; lna++) {
                uint32_t d[32];
                memcpy(d, desc, sizeof d);
                for (uint32_t i = 0u; i < dc; i++) {
                    if (d[i] == FPVOS_SCHED_BANK1(0x4bu)) d[i] = FPVOS_SCHED_BANK1(fpvos_l1c_fem_b1_rx(0x0fu, lna));
                }
                CHECK(fpvos_l1c_tx_safety_check_pair(spi, sc, d, dc, burst, g0, g1));
            }
        }
    }
}

/* tx-cal's one burst: the L1C takes its length from the descriptor, which says at what rate it is sent. */
static void test_n3_oneshot_length(void) {
    const uint32_t tail = AR8030_S2_TXDFE_TAIL_TICKS;
    const double hz[] = { 3.9e6, 5.6e6, 11.2e6, 15.36e6 };
    for (uint32_t r = 0u; r < 4u; r++) {
        for (uint32_t n = 1024u; n <= 10240u; n += 1024u) {
            uint32_t td[AR8030_S2_TXDFE_DESC_WORDS];
            const uint32_t want = ar8030_s2_txdfe_burst_ticks_at(n, hz[r]);
            if (want > FPVOS_SCHED_N3_BURST_MAX) break;
            CHECK(ar8030_s2_build_txdfe_desc(AR8030_S2_TXDFE_DMA_BASE, n, 0x60u, td) == 0);
            CHECK(ar8030_s2_txdfe_rate(td, hz[r]) == 0);
            const uint32_t got = fpvos_txdfe_play_ticks(td[1], td[12]) + tail;
            CHECK(got + 32u >= want && got <= want + 32u);
        }
    }
    CHECK(fpvos_txdfe_play_ticks(1u << 14, 0u) == 0u);
    CHECK(fpvos_txdfe_play_ticks(1u << 14, FPVOS_TXDFE_RATIO_MIN - 1u) == 0u);
    CHECK(fpvos_txdfe_play_ticks(1u << 14, FPVOS_TXDFE_RATIO_MAX + 1u) == 0u);

    /* as printed by tx-cal --shots=1 --burst=1024 --tx-gain=0x00 on an N3, which refused it at the old length */
    static const uint32_t spi[20] = { 0x0780u, 0x7c00u, 0x2000u, 0x2800u, 0x1700u, 0x160fu, 0x1007u, 0x166bu, 0x0780u, 0x7c00u,
                                      0x1000u, 0x160fu, 0x3800u, 0x3e0fu, 0x2001u, 0x217du, 0x217cu, 0x2801u, 0x297du, 0x297cu };
    static const uint32_t desc[19] = { 0x383c0028u, 0x27u, 1u, 1u, 1u, 1u, 0x92300000u, 0x29140001u, 0x38840001u, 0x30050a8cu,
                                       0x3884cf8bu, 0x300401eau, 0x92500008u, 0x360u, 0x294b0001u, 0xau, 0x10000000u, 1u, 1u };
    uint32_t td[AR8030_S2_TXDFE_DESC_WORDS];
    CHECK(ar8030_s2_build_txdfe_desc(AR8030_S2_TXDFE_DMA_BASE, 1024u, 0x60u, td) == 0);
    CHECK(ar8030_s2_txdfe_rate(td, 5.6e6) == 0);
    CHECK(fpvos_sched_n3_safe(spi, 20u, desc, 19u, 0u, 1u, 0x14u, 0x4bu, fpvos_txdfe_play_ticks(td[1], td[12]) + tail));
    CHECK(!fpvos_sched_n3_safe(spi, 20u, desc, 19u, 0u, 1u, 0x14u, 0x4bu, (2u << 13) + tail));
    uint32_t longer[19]; /* left on for longer than the burst: still refused */
    memcpy(longer, desc, sizeof longer);
    longer[10] += 2000u;
    CHECK(!fpvos_sched_n3_safe(spi, 20u, longer, 19u, 0u, 1u, 0x14u, 0x4bu, fpvos_txdfe_play_ticks(td[1], td[12]) + tail));
}

int main(void) {
    {   /* anchor word carries the measured period; 0 keeps it, implausible values are ignored */
        const uint32_t nom = 177230321u, meas = 177229146u; /* 5634.000 us, 5633.9626 us */
        CHECK((fpvos_sched_anchor_word(0x5au, meas) & 0xffu) == 0x5au);
        CHECK(fpvos_sched_anchor_period(nom, fpvos_sched_anchor_word(0x5au, meas)) == meas);
        CHECK(fpvos_sched_anchor_period(meas, fpvos_sched_anchor_word(0u, nom)) == nom);
        CHECK(fpvos_sched_anchor_period(nom, 0x5au) == nom);
        CHECK(fpvos_sched_anchor_period(nom, fpvos_sched_anchor_word(0u, nom + 400000u)) == nom);
        CHECK(fpvos_sched_anchor_period(nom, fpvos_sched_anchor_word(0u, nom - 400000u)) == nom);
        CHECK(fpvos_sched_anchor_period(0x0b000010u, fpvos_sched_anchor_word(0u, 0x0afffff0u)) == 0x0afffff0u); /* 24-bit wrap */
    }

    test_bb28();
    test_split();
    test_schedule(692293.6, AR8030_S2_PRE_SLOT_ADVANCE, 0u);
    test_schedule(692293.6, AR8030_S2_PRE_SLOT_ADVANCE + 2000u, 1000u);
    test_schedule(1384587.2, AR8030_S2_PRE_SLOT_ADVANCE, 513u);
    test_schedule_nonidle(692293.6, AR8030_S2_PRE_SLOT_ADVANCE);
    test_rx_off();
    test_n3_program();
    test_n3_chains();
    test_n3_oneshot_length();
    test_catch_up();
    test_gates();
    test_spi0_free();
    test_pause();
    if (g_fail) {
        fprintf(stderr, "fpvos_tx_sched_test: %d failure(s)\n", g_fail);
        return 1;
    }
    printf("fpvos_tx_sched_test: OK\n");
    return 0;
}
