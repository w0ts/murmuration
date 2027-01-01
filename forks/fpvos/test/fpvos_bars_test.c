/*
 * fpvos_bars_test.c — the signal bars (fpvos_bars.h): they fall long before the picture breaks, at every rate and width, stay calm, never
 * say more than the failed blocks do, and say nothing when they cannot know.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include "fpvos_bars.h"

#include <assert.h>
#include <stdio.h>

static fpvos_bars      b;
static fpvos_bars_seen s;
static uint64_t        now;
static int             before;  /* the bars by failed blocks alone */

static void anew(int mhz) {
    fpvos_bars_init(&b);
    memset(&s, 0, sizeof s);
    s.mhz = mhz;
    s.automatic = 1;
    now = 5000000u;
    before = 4;
}

/* `ms` at rate `r`, `db` in a tone, so many of 1000 half bursts failed. `dsp`: it says how many passes. The bars at the end */
static int go(int ms, int r, double db, int failed, int dsp) {
    static double left, bad;
    int level = b.level;
    for (int t = 0; t < ms; t += 50) {
        const int n = 18, k = k_fpvos_rate[r].stat;
        now += 50000u;
        s.blocks[k] += (uint64_t)n;
        bad += n * failed / 1000.0;
        s.bad[k] += (uint64_t)bad;
        bad -= (double)(uint64_t)bad;
        if (dsp) {
            left += n * (double)fpvos_width_pairs2(s.mhz, k_fpvos_rate[r].mcs) / 2.0 * fpvos_bars_curve(r, db) / 100.0;
            s.halves += (uint64_t)n;
            s.passes += (uint64_t)left;
            left -= (double)(uint64_t)left;
        }
        fpvos_bars_look(&b, now, &s);
        if (now % 1000000u == 0u) level = fpvos_bars_level(&b, now, before);
    }
    return level;
}

/* The bars and the reserve in dB, `db` in a tone at 5 MHz */
static void test_reserve(void) {
    static const int widths[4] = { 5, 10, 20, 40 };
    for (int w = 0; w < 4; w++) for (int r = 0; r < FPVOS_RATES; r++) for (int i = 0; i < FPVOS_BARS_POINTS - 1; i++) {
        const double db = 0.5 * (k_fpvos_bars_db[r][i] + k_fpvos_bars_db[r][i + 1]), over = db + 3.0 * w - k_fpvos_bars_db[0][0];
        uint32_t n;
        anew(widths[w]);
        const int level = go(9000, r, db, 0, 1);
        const double said = fpvos_bars_reserve(&b, now, &n);
        assert(said > over - 0.7 && said < over + 0.7);
        assert(level >= 1 && (over > 8.8 || level == 1) && (over < 15.8 || level == 4) && (over > 13.3 || level < 4));
    }
}

static void test_way_down(void) {
    /* The link gives up rate first: MCS 8 at its limit is no reason for one bar, MCS 0 at its is */
    anew(5);
    assert(go(9000, 5, 13.0, 0, 1) == 4 && go(3000, 3, 9.0, 0, 1) == 3 && go(3000, 2, 6.0, 0, 1) == 2 && go(3000, 1, 2.0, 0, 1) == 1);
    /* Nothing comes, or most of it fails: none */
    assert(go(3000, 0, -4.0, 800, 1) == 0);
    for (int t = 0; t < 40; t++) fpvos_bars_look(&b, now += 50000u, &s);
    assert(fpvos_bars_level(&b, now, 1) == 0);
    /* Up again: not before it has held for 5 s */
    assert(go(4000, 5, 16.0, 0, 1) == 0 && go(3000, 5, 16.0, 0, 1) == 4);
}

static void test_calm(void) {
    anew(5);
    assert(go(9000, 5, 16.0, 0, 1) == 4);
    for (int i = 0; i < 8; i++) { /* a slip every 6 s */
        assert(go(250, 2, 3.0, 300, 1) == 4);
        assert(go(5750, 5, 16.0, 0, 1) == 4);
    }
    assert(go(1000, 2, 3.0, 300, 1) == 1); /* four in a row are none */
    int changes = 0, was = go(9000, 3, 8.8, 0, 1);
    for (int i = 0; i < 60; i++) { /* to and fro by less than the hysteresis */
        const int is = go(1000, 3, i % 2 ? 8.4 : 8.9, 0, 1);
        changes += is != was;
        was = is;
    }
    assert(changes <= 1);
}

/* It goes by the second lowest: neither by the lowest, nor by the third */
static void test_second_lowest(void) {
    uint32_t n;
    anew(5);
    now = 20000000u;
    for (uint32_t i = 0u; i < FPVOS_BARS_PARTS; i++) b.part[i] = 20.0, b.part_at[i] = now - i * FPVOS_BARS_PART_US;
    b.part[3] = -5.0;
    assert(fpvos_bars_reserve(&b, now, &n) == 20.0 && n == FPVOS_BARS_PARTS && fpvos_bars_level(&b, now, 4) == 4);
    b.part[11] = 9.5, b.part[15] = 12.5;
    assert(fpvos_bars_reserve(&b, now, &n) == 9.5 && fpvos_bars_level(&b, now, 4) == 2);
    b.part[3] = 20.0; /* whichever comes first */
    b.part[17] = -5.0;
    assert(fpvos_bars_reserve(&b, now, &n) == 9.5);
}

static void test_not_known(void) {
    anew(5);
    before = 4;
    assert(go(9000, 2, 0.0, 0, 0) == -1);   /* corrected on the ARM: no passes */
    before = 2;
    assert(go(1000, 2, 0.0, 0, 0) == 2);    /* but much fails: that is known */
    before = 4;
    anew(5);
    assert(go(500, 5, 16.0, 0, 1) == -1);   /* too soon */
    anew(5);
    assert(go(2000, 0, 9.0, 0, 1) == -1);   /* a base rate far above its limit: the next one will tell */
    assert(go(3000, 5, 16.0, 0, 1) == 4);
    anew(5);
    assert(go(9000, 0, 9.0, 0, 1) >= 1);    /* it stays there: at least so much */
}

/* A link begins after a silence: not known for a moment, never "none", and then what it is */
static void test_begins(void) {
    for (int again = 0; again < 2; again++) {
        anew(5);
        if (again) assert(go(9000, 5, 16.0, 0, 1) == 4);
        for (int t = 0; t < 200; t++) {
            fpvos_bars_look(&b, now += 50000u, &s);
            if (now % 1000000u == 0u) assert(fpvos_bars_level(&b, now, again && t > 40 ? 0 : 4) <= 4);
        }
        assert(again ? b.level == 0 || b.level == -1 : b.level == -1);
        for (int i = 0; i < 5; i++) {
            const int is = go(1000, 5, 16.0, 0, 1);
            assert(is == 4 || (is == -1 && !i));
        }
    }
    /* A shorter break within a link does count */
    anew(5);
    assert(go(9000, 5, 16.0, 0, 1) == 4);
    for (int t = 0; t < 40; t++) fpvos_bars_look(&b, now += 50000u, &s);
    assert(fpvos_bars_level(&b, now, 4) == 0 && go(2000, 5, 16.0, 0, 1) == 0 && go(5000, 5, 16.0, 0, 1) == 4);
}

static void test_never_more(void) {
    anew(20);
    for (int i = 0; i < 400; i++) {
        before = i * 7 % 5;
        const int is = go(1000, i % FPVOS_RATES, 3.0 * (i % 11), i % 4 * 60, i % 9 != 0);
        assert(is <= before && is >= -1);
    }
    anew(5); /* the counters begin anew, or the width changes: no part over it */
    assert(go(9000, 5, 16.0, 0, 1) == 4);
    s.mhz = 40;
    assert(go(3000, 5, 13.0, 0, 1) == 4);
    memset(s.blocks, 0, sizeof s.blocks);
    memset(s.bad, 0, sizeof s.bad);
    s.halves = s.passes = 0u;
    assert(go(3000, 5, 13.0, 0, 1) == 4);
}

/* DJI's own sign: never better than the bars, one bar warns (55 and less), "not known" leaves what the failed blocks say */
static void test_dji_sign(void) {
    for (int bars = 0, last = 0; bars <= FPVOS_BARS_MOST; bars++) {
        const int q = fpvos_bars_quality(bars, 100);
        assert(q > last && (q <= 55) == (bars <= 1));
        assert(fpvos_bars_quality(bars, 1) == 1);
        last = q;
    }
    assert(fpvos_bars_quality(FPVOS_BARS_MOST, 100) == 100 && fpvos_bars_quality(-1, 80) == 80);
}

int main(void) {
    test_reserve();
    test_way_down();
    test_calm();
    test_second_lowest();
    test_not_known();
    test_begins();
    test_never_more();
    test_dji_sign();
    printf("bars: all passed\n");
    return 0;
}
