/*
 * fpvos_tx_limit_test.c: nothing that is asked for, no region's table and no cap gets the solver over include/fpvos_tx_limit.h, on another antenna or
 * on two, hot or cool. Built with the limits as they are delivered; with the authors' own (-DFPVOS_TX_LIMIT_HDB=62 ...) it has to fail.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#define main power_test_main /* its made-up calibration files are used here */
#include "fpvos_tx_pwr_test.c"
#undef main

/* What is delivered. Written out here: a changed header has to be changed here too */
#define MOST_HDB 21
#define ANT      2

int main(void) {
    static uint8_t pwr[8192], rf[10240], amt[24576];
    static const uint8_t k_level[] = { 25, 36, 58, 62, 127 }; /* half dBm the region allows */
    static const int k_cap[] = { -2147483647, -100, 0, 16, 25, 26, 62, 127, 2147483647 };
    unsigned long n = 0u, sent = 0u, over = 0u, elsewhere = 0u;
    int top = -128;
    (void)power_test_main;
    make_synthetic_blobs(pwr, rf, amt);
    for (size_t l = 0u; l < sizeof k_level; l++) {
        memset(pwr + FPVOS_TX_PWR_B3_OFF, k_level[l], 2550u);
        memset(pwr + FPVOS_TX_PWR_B4_OFF, k_level[l], 1500u);
        memset(pwr + FPVOS_TX_PWR_B5_OFF, k_level[l], 500u);
        for (int mhz = 5460; mhz <= 5930; mhz += 5) for (unsigned ant = 0u; ant < 5u; ant++) for (unsigned two = 0u; two < 2u; two++)
            for (unsigned hot = 0u; hot < 2u; hot++) for (int req = -128; req < 128; req += 3) for (size_t c = 0u; c < sizeof k_cap / sizeof k_cap[0]; c++) {
                const struct fpvos_tx_pwr_query q = { .freq_khz = (uint32_t)mhz * 1000u, .ant_idx = (uint8_t)ant, .mimo_2tx = (uint8_t)two, .req_pwr_hdb = (int8_t)req };
                struct fpvos_tx_temps t;
                struct fpvos_tx_pwr_solution s;
                fpvos_tx_temps_eval(hot ? 84 : 40, 40, 400, &t);
                fpvos_tx_pwr_solve(&q, pwr, rf, amt, 0x07u, k_cap[c], &t, &s);
                n++;
                if (s.reject_mask) continue;
                sent++;
                if (s.eff_target_hdb > top) top = s.eff_target_hdb;
                over += s.eff_target_hdb > MOST_HDB - (hot ? 12 : 0);
                elsewhere += ant != ANT || two;
            }
    }
    printf("fpvos_tx_limit_test: %lu tried, %lu allowed, %lu over the limit, %lu on another antenna or two, highest %+.1f dBm\n", n, sent, over, elsewhere, 0.5 * top);
    return !sent || over || elsewhere || top != MOST_HDB;
}
