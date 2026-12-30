/* fpvos_air.c: an fpvOS air unit's bursts as samples, from the fork's own test generator (test/ar8030_burst_test.c), in their
 * rhythm. The pattern ahead of symbol 0 is not the real one, only its period is (256 samples of the 5 MHz link's).
 *
 *   ./fpvos_air MHZ(5|10|20|40|2) MCS LINKED BURSTS OUT    writes float I, Q; prints the rate in MS/s
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include "ar8030_burst.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { LEAD = 2048, MOST = LEAD + 27 * 2176 + 512 };
int burst_test_air(const ar8030_burst_tables *t, int mcs, int which, int echo, uint32_t seed, ar8030_cf *air, uint8_t (*sent)[AR8030_LDPC_N]);

int main(int argc, char **argv) {
    static ar8030_burst_tables t;
    static ar8030_cf air[MOST];
    static uint8_t sent[2 * AR8030_BURST_WORDS][AR8030_LDPC_N];
    if (argc != 6) return 2;
    const int mhz = atoi(argv[1]), mcs = atoi(argv[2]), linked = atoi(argv[3]), bursts = atoi(argv[4]);
    const int m = mhz == 40 || mhz == 20 ? 4 : mhz == 10 ? 2 : 1;
    if (ar8030_burst_tables_make(&t, m) != 0) return 1;
    const double per_carrier = mhz == 2 ? 2.8 / 512 : mhz == 40 ? 44.8 / 2048 : 5.6 / 512, rate = per_carrier * t.fft;
    const double cycle_us = mhz == 2 ? 11267.8 : mhz == 40 ? 4233.64 : 5633.963;
    const int before = t.fft * 1010 / 512, period = t.fft / 2;
    FILE *f = fopen(argv[5], "wb");
    if (!f) return 1;
    long at = 0;
    for (int b = 0; b < bursts; b++) {
        const long begin = lround(b * cycle_us * rate);
        const float none[2] = { 0, 0 };
        for (; at < begin; at++) fwrite(none, sizeof none, 1, f);
        (void)burst_test_air(&t, mcs, linked ? 0 : 1, 0, 77u + (uint32_t)b, air, sent);
        /* symbol 0 is on every other carrier, so it has this period too */
        for (int i = -before; i < 27 * t.symbol; i++, at++) {
            const ar8030_cf v = i < 0 ? air[LEAD + t.symbol - t.fft + ((i % period) + period) % period] : air[LEAD + i];
            const float to[2] = { v.re, v.im };
            fwrite(to, sizeof to, 1, f);
        }
    }
    printf("%.6f\n", rate);
    return fclose(f) != 0;
}
