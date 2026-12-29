// SPDX-License-Identifier: AGPL-3.0-or-later
/* The front ends during a burst, for each state of the four LNAs: the transmit program that is sent (the builder's, with the
 * live LNA state patched in as txdfe.c does) is played word by word against the switches it sets. While the amplifier is on,
 * or the RF chip sends, the front end that transmits is never in receive or bypass; the antenna switch only moves while it
 * is off; the other antennas get nothing but their own receive state. */
#include <stdio.h>
#include <string.h>

#include "ar8030_tx.h"
#include "fpvos_l1c_lite.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; if (g_bad < 20) printf("%s:%d: %s (lna %x, spdt %x, mute %d)\n", __FILE__, __LINE__, #x, lna, spdt, mute); } } while (0)

enum { FEM0 = 0x1c, FEM0_TX = 0x14, OTHERS = 0xe3 };

static void play(const uint32_t *d, uint32_t n, uint8_t rx, unsigned lna, unsigned spdt, int mute) {
    uint8_t b1 = rx, b2 = 0x02;             /* as the receiver left them */
    int rf = 0, pa = 0;                     /* the TX gate; bursts of the amplifier */
    for (uint32_t i = 0; i < n; i++) {
        const uint32_t op = d[i] >> 24, v = d[i] >> 16 & 255u;
        if (op == 0x29u) {
            const int was = (b1 & FEM0) == FEM0_TX;
            CHECK(!rf);                     /* nothing changes there while it sends */
            b1 = (uint8_t)v;
            const int is = (b1 & FEM0) == FEM0_TX;
            CHECK(!(was && (b1 & FEM0) && !is));        /* from the amplifier only to off, never at once to receive */
            CHECK((b1 & OTHERS) == (rx & OTHERS));      /* the others: their own state, no amplifier */
            CHECK((b1 >> 5) != 5u);
            pa += is && !was;
        } else if (op == 0x2au) {
            CHECK((b1 & FEM0) == 0);        /* the switch moves with front end 0 off */
            b2 = (uint8_t)v;
        } else if ((d[i] & 0xff030000u) == 0x30010000u) {
            rf = 1;
            CHECK((b1 & FEM0) == FEM0_TX && b2 == spdt);
        } else if ((d[i] & 0xff030000u) == 0x30000000u) rf = 0;
    }
    CHECK(pa == 1 && !rf && b1 == rx && b2 == 0x02);
}

int main(void) {
    for (unsigned lna = 0; lna < 16; lna++) for (unsigned spdt = 1; spdt <= 2; spdt++) for (int mute = 0; mute < 2; mute++) {
        const uint8_t rx = fpvos_l1c_fem_b1_rx(0x0fu, lna);
        ar8030_s2_rfc_tx_fe_opts fe;
        ar8030_s2_rfc_tx_prog p;
        uint32_t d[32];
        memset(&fe, 0, sizeof fe);
        fe.fem_bank1_en = fe.fem_bank2_en = 1u;
        fe.fem_bank1_tx = 0x57u; fe.fem_bank1_rx = 0x4bu;       /* service/fpvos_join.c */
        fe.fem_bank2_tx = (uint8_t)spdt; fe.fem_bank2_rx = 0x02u;
        fe.rx_mute = (uint8_t)mute;
        CHECK(ar8030_s2_build_rfc_tx_prog_ex(1u, 1u, 0x15u, 0x20u, 100000u, &fe, &p) == 0);
        CHECK(p.desc_count <= 32);
        fpvos_l1c_rfc_prepare_standalone(p.desc_words, p.desc_count, d);
        fpvos_l1c_rfc_patch_fem_rx(d, p.desc_count, rx);
        CHECK(fpvos_l1c_tx_safety_check_ex(p.spi_words, p.spi_count, d, p.desc_count, FPVOS_L1C_MAX_BURST_TICKS, 0x15u));
        play(d, p.desc_count, rx, lna, spdt, mute);
    }
    printf("fem: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
