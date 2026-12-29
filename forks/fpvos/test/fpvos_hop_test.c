/* The air unit's hops: its control message read from the header's tones, and the search for one that is lost.
 *   cc -std=c11 -Wall -Wextra -Werror -Iinclude -Igen service/open8030_mac.c test/fpvos_hop_test.c -lm -o /tmp/fpvos_hop_test
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "fpvos_channels.h"
#include "fpvos_hop.h"
#include "fpvos_wide.h"
#include "open8030_mac.h"

static double noise(void) {
    const double u = (rand() + 1.0) / (RAND_MAX + 2.0), v = (rand() + 1.0) / (RAND_MAX + 2.0);
    return sqrt(-2.0 * log(u)) * cos(6.283185307 * v);
}

static void message(uint8_t m[7], unsigned cmd, unsigned count, unsigned len, unsigned a, unsigned b, unsigned c) {
    memset(m, 0, 7);
    m[1] = (uint8_t)(cmd | (count & 15u) << 4);
    m[2] = (uint8_t)(count >> 4 | len << 1);
    m[3] = (uint8_t)a, m[4] = (uint8_t)b, m[5] = (uint8_t)c;
    m[0] = open8030_phy_ctrl_check(m);
}

/* Header symbols 1 and 2: every tone 1000 of either sign, those of the message as it has them. At 5 MHz a pair that shares its places has
 * a bit on two of them each: whose they are does not matter, but both must be there. */
static void row(uint32_t mhz, const uint8_t m[7], double sigma, uint32_t said[2 * 1728]) {
    static double v[2 * 1728];
    const uint16_t (*at)[4] = fpvos_hop_places(mhz);
    for (int i = 0; i < 2 * 1728; i++) v[i] = rand() & 1 ? 1000.0 : -1000.0;
    for (unsigned i = 0; i < FPVOS_HOP_BITS; i++) {
        const int same = i + 1u < FPVOS_HOP_BITS && !memcmp(at[i], at[i + 1u], sizeof at[i]);
        for (unsigned k = 0; k < 4u; k++) {
            const unsigned from = same && k >= 2u ? i + 1u : i, bit = m[from >> 3] >> (from & 7u) & 1u;
            v[at[i][k] & 0x7fffu] = (bit ^ at[i][k] >> 15) ? -1000.0 : 1000.0;
        }
        i += same;
    }
    for (int i = 0; i < 2 * 1728; i++) {
        const int re = (int)lrint(v[i] + sigma * noise()), im = (int)lrint(sigma * noise());
        said[i] = (uint32_t)(re & 0xffff) | (uint32_t)im << 16;
    }
}

int main(void) {
    static const uint32_t widths[4] = { 5, 10, 20, 40 };
    static uint32_t said[2 * 1728];
    uint8_t m[7];
    uint32_t n;
    srand(1);

    /* The channel list and the modem have the same channels */
    for (int i = 0; i < FPVOS_NCH; i++) {
        assert(fpvos_hop_mhz((uint32_t)FPVOS_CH[i].index) == (uint32_t)FPVOS_CH[i].mhz);
        assert(fpvos_hop_channel((uint32_t)FPVOS_CH[i].mhz) == (uint32_t)FPVOS_CH[i].index);
        int in = 0;
        for (int k = 0; k < 4; k++) in += k_fpvos_hop_all[k] == FPVOS_CH[i].mhz;
        assert(in == 1);
    }

    for (int w = 0; w < 4; w++) {
        const uint32_t mhz = widths[w];
        /* Each hop, each count, and with noise as strong as the signal in I and Q together, where no data comes through */
        for (int i = 0; i < FPVOS_NCH; i++) {
            for (unsigned count = 1; count <= 16; count++) {
                message(m, 4, count, 3, 0x70, (unsigned)FPVOS_CH[i].index, 0);
                assert(m[0] == fpvos_hop_check(m));
                row(mhz, m, 150.0, said);
                assert(fpvos_hop_read(mhz, said, &n) == FPVOS_CH[i].mhz && n == count);
            }
        }
        int read = 0, wrong = 0;
        for (int i = 0; i < 4000; i++) {
            const unsigned count = 1u + (unsigned)i % 16u, k = (unsigned)i / 16u % 4u;
            message(m, 4, count, 3, 0x70, (unsigned)FPVOS_CH[k].index, 0);
            row(mhz, m, 700.0, said);
            const int32_t to = fpvos_hop_read(mhz, said, &n);
            read += to > 0;
            wrong += to > 0 && (to != FPVOS_CH[k].mhz || n != count);
        }
        printf("%2u MHz: at 0 dB a tone %.1f %% of the announcements are read, %d wrong\n", mhz, read / 40.0, wrong);
        assert(wrong <= 4 && read > 4000 / 4);
        /* Whole hops: two that agree of the 16 */
        int done = 0;
        for (int i = 0; i < 500; i++) {
            const unsigned k = (unsigned)i % 4u;
            fpvos_hop_told told = { 0, 0 };
            int went = 0;
            for (unsigned count = 16; count >= 1; count--) {
                message(m, 4, count, 3, 0x70, (unsigned)FPVOS_CH[k].index, (unsigned)0), m[6] = (uint8_t)(i & 15), m[0] = open8030_phy_ctrl_check(m);
                row(mhz, m, 700.0, said);
                const int32_t to = fpvos_hop_read(mhz, said, &n);
                const uint32_t at = (990u + 16u - count + n) % 1000u; /* bursts */
                if (to <= 0 || !fpvos_hop_agrees(&told, (uint32_t)to, at, 0u, 1000u)) continue;
                assert(to == FPVOS_CH[k].mhz && at == 6u);
                went = 1;
            }
            done += went;
        }
        printf("        and %d of 500 hops are followed\n", done);
        assert(done >= 490);

        /* Not to be followed: not ours to, a channel we may not use, another command, a broken one */
        message(m, 4, 5, 3, 0xf0, 24, 0), row(mhz, m, 50.0, said);
        assert(fpvos_hop_read(mhz, said, &n) == FPVOS_HOP_UNREAD);
        message(m, 4, 5, 3, 0x70, 26, 0), row(mhz, m, 50.0, said);
        assert(fpvos_hop_read(mhz, said, &n) == FPVOS_HOP_UNREAD);
        message(m, 4, 5, 3, 0x70, 24, 0), m[0] ^= 4u, row(mhz, m, 50.0, said);
        assert(fpvos_hop_read(mhz, said, &n) == FPVOS_HOP_UNREAD);
        memset(m, 0, 7), row(mhz, m, 50.0, said);
        assert(fpvos_hop_read(mhz, said, &n) == FPVOS_HOP_NO);
        for (unsigned count = 1; count <= 16; count++) {
            message(m, 5, count, 3, 0, 0x88, 0), row(mhz, m, 50.0, said);
            assert(fpvos_hop_read(mhz, said, &n) == FPVOS_HOP_NO);
        }
        for (int i = 0; i < 4000; i++) { /* nothing but noise */
            for (int k = 0; k < 2 * 1728; k++) said[k] = (uint32_t)rand() * 2u ^ (uint32_t)rand();
            assert(fpvos_hop_read(mhz, said, &n) <= 0);
        }
    }

    fpvos_hop_told t = { 5770, 5 };
    assert(fpvos_hop_agrees(&t, 5770, 995, 10, 1000) && !fpvos_hop_agrees(&t, 5805, 995, 10, 1000) && !fpvos_hop_agrees(&t, 5805, 50, 10, 1000) &&
           fpvos_hop_agrees(&t, 5805, 60, 10, 1000) && !fpvos_hop_agrees(&t, 5805, 40, 10, 1000));

    /* The tones that a change of width was seen to turn, found by themselves: they are command 5's bits here too, of the same sign */
    uint8_t change[7], none[7] = { 0 };
    message(change, 5, 2, 3, 0, 0x88, 0);
    for (int i = 0; i < 32; i++) {
        int bit = -1, sign = 0;
        for (unsigned b = 0; b < FPVOS_HOP_BITS; b++)
            for (int k = 0; k < 4; k++) if ((k_fpvos_hop20[b][k] & 0x7fffu) == (k_fpvos_says20[i] & 0x7fffu)) bit = (int)b, sign = k_fpvos_hop20[b][k] >> 15;
        if (bit < 0) continue; /* one of the four copies that are not read */
        assert((change[bit >> 3] >> (bit & 7) & 1) != (none[bit >> 3] >> (bit & 7) & 1));
        assert(sign == k_fpvos_says20[i] >> 15);
    }

    /* Lost: a while here, then every other look elsewhere, and all of them in turn */
    fpvos_hop_search s;
    fpvos_hop_search_at(&s, 5770, 100);
    assert(!fpvos_hop_search_next(&s, FPVOS_HOP_ALL, 5805, 1099));
    assert(fpvos_hop_search_next(&s, FPVOS_HOP_ALL, 5805, 1100) == 5805); /* back where it was, as the air unit does when it loses us */
    assert(!fpvos_hop_search_next(&s, FPVOS_HOP_ALL, 5805, 1399));
    static const uint32_t then[8] = { 5770, 5839, 5770, 5740, 5770, 5805, 5770, 5805 };
    for (uint32_t i = 0; i < 8; i++) {
        const uint32_t to = fpvos_hop_search_next(&s, FPVOS_HOP_ALL, 5805, 1400 + 300 * i);
        assert(to == then[i]);
    }
    fpvos_hop_search_at(&s, 5839, 0);
    assert(!fpvos_hop_search_next(&s, 0, 0, 9000));                       /* it is not to look */
    assert(fpvos_hop_search_next(&s, FPVOS_HOP_ALL, 0, 9000) == 5740);
    printf("fpvos_hop_test: ok\n");
    return 0;
}
