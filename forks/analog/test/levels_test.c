// SPDX-License-Identifier: AGPL-3.0-or-later
/* Noise reduction, grain and sharpness at every level (view/picture.c, grain.c, sharp.c), NEON and plain C to the same LEVELS_SUM. */
#include "../view/picture.c"
#include "../view/grain.c"
#include "../view/sharp.c"
#include <stdio.h>
#define LEVELS_SUM 0x70c88077u

static int fails;
#define CHECK(c, ...) do { if (!(c)) { fails++; printf("FAIL %s: ", #c); printf(__VA_ARGS__); puts(""); } } while (0)
static uint32_t rng;
static int rnd(int most) { rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5; return (int)(rng % (2u * (unsigned)most + 1u)) - most; }

static field_t f;
static uint32_t sum;
/* rms noise left of a still grey scene with noise of `codes`, after 12 fields */
static double left(int calm, int grain, int sharp, int codes)
{
    static calm_t m; static grain_t g;
    memset(&m, 0, sizeof m); memset(&g, 0, sizeof g); memset(&f, 0, sizeof f);
    f.h = 240; rng = 0x1234u; g_calm = calm; g_grain = grain; g_sharp = sharp;
    double q = 0;
    for (int i = 0; i < 12; i++) {
        f.lower = i & 1;
        memset(f.c, 128, sizeof f.c); memset(f.tip, codes * 2, sizeof f.tip);
        for (int l = 0; l < 240; l++) for (int x = 0; x < FIELD_W; x++) f.y[l][x] = (uint8_t)(120 + (codes ? rnd(codes) + rnd(codes) : 0));
        for (int l = 0; l < 240; l += 8) { field_calm(&m, &f, l, l + 8); field_grain(&g, &f, l, l + 8); field_sharp(&f, l, l + 8); }
    }
    for (int l = 0; l < 240; l++) for (int x = 0; x < FIELD_W; x++) { q += (f.y[l][x] - 120.0) * (f.y[l][x] - 120.0); sum = (sum ^ f.y[l][x]) * 16777619u; }
    return sqrt(q / (240 * FIELD_W));
}

static void levels(void)
{
    double was = 99, now;
    for (int k = 0; k < 4; k++, was = now) { now = left(k, 0, 2, 6); CHECK(now < was * 0.95, "noise %d: %.2f after %.2f", k, now, was); }
    was = 99;
    for (int k = 0; k < 4; k++, was = now) { now = left(2, k, 2, 6); CHECK(now < was * 0.95, "grain %d: %.2f after %.2f", k, now, was); }
    for (int k = 0; k < 5; k++) CHECK(left(2, 2, k, 0) == 0, "a flat picture stays so at sharpness %d", k);
    CHECK(left(2, 0, 4, 6) < left(2, 0, 2, 6) * 1.15, "sharpness does not raise the noise: %.2f, %.2f", left(2, 0, 4, 6), left(2, 0, 2, 6));
}

/* k of shares() is multiplied in 16 bits */
static void shares_fit(void)
{
    static const int PER[2] = { NOISE_CALM, NOISE_BARE };
    for (int on = 1; on < 4; on++) for (int p = 0; p < 2; p++) for (int tip = FROM + 1; tip < 256; tip++) {
        const int most = tip >= FULL ? MOST[on] : (tip - FROM) * MOST[on] / (FULL - FROM), all = tip * tip * PER[p] / 8 * WIDE[on] / 4;
        const int whole = all > 32767 ? 32767 : all;
        CHECK(most * 32768 / whole <= 32767, "grain %d, tip %d: %d", on, tip, most * 32768 / whole);
    }
}

static void sharpness(void)
{
    int swing[5];
    for (int k = 0; k < 5; k++) {
        static uint8_t before[FIELD_H][FIELD_W];
        memset(&f, 0, sizeof f); f.h = 240; g_sharp = k;
        for (int x = 0; x < FIELD_W; x++) for (int l = 0; l < 240; l++) f.y[l][x] = (uint8_t)(x < 320 ? 120 + (x & 2 ? 10 : -10) : x < 480 ? 60 : 180);
        memcpy(before, f.y, sizeof before);
        field_sharp(&f, 0, 240);
        swing[k] = f.y[9][102] - f.y[9][100];
        int lo = 255, hi = 0;
        for (int x = 400; x < 600; x++) { lo = f.y[9][x] < lo ? f.y[9][x] : lo; hi = f.y[9][x] > hi ? f.y[9][x] : hi; }
        CHECK(lo >= 60 - SHARP_MOST && hi <= 180 + SHARP_MOST, "%d: a rim of %d and %d", k, 60 - lo, hi - 180);
        CHECK(k < 3 || (lo < 60 && hi > 180), "%d: no rim at all", k);
        CHECK(k != 2 || !memcmp(before, f.y, sizeof before), "2 changes nothing");
        CHECK(f.y[9][420] == 60 && f.y[9][540] == 180, "%d: away from the edge", k);
    }
    CHECK(swing[0] < swing[1] && swing[1] < swing[2] && swing[2] < swing[3] && swing[3] < swing[4], "%d %d %d %d %d", swing[0], swing[1], swing[2], swing[3], swing[4]);
    rng = 0x77u;
    for (int k = 0; k < 5; k++) {
        g_sharp = k;
        for (int l = 0; l < 240; l++) { f.tip[l] = (uint8_t)l; for (int x = 0; x < FIELD_W; x++) f.y[l][x] = (uint8_t)rnd(255); }
        field_sharp(&f, 0, 240);
        for (int l = 0; l < 240; l++) for (int x = 0; x < FIELD_W; x++) sum = (sum ^ f.y[l][x]) * 16777619u;
    }
}

int main(void)
{
    levels();
    shares_fit();
    sharpness();
    CHECK(sum == LEVELS_SUM, "checksum %08x, expected %08x", sum, LEVELS_SUM);
    if (fails) { printf("%d failed\n", fails); return 1; }
    puts("levels: ok");
    return 0;
}
