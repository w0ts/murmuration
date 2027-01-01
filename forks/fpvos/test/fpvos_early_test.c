/*
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>
#include "fpvos_early.h"
#include "fpvos_wide.h"

#define PI_D 3.14159265358979323846 /* (M_PI is not C11's) */

#define WORD(a, took, b) ((uint32_t)(a) | (uint32_t)(took) << 12 | (uint32_t)(b) << 16)

/* The header of a 40 MHz burst as four antennas have it: a channel each, one bit a tone, the carrier `off` (as a step) away from the one it was
 * turned by, noise. The carrier measured from those rows, and from the rows combined and with their LEAD taken off as the CP makes them. */
static unsigned g_r = 1u;
static double rnd(void) { g_r = g_r * 1103515245u + 12345u; return ((g_r >> 8) & 0xffffffu) / 16777216.0 - 0.5; }
static int head_carrier(int32_t off, double noise, int32_t *raw, int32_t *said_is) {
    enum { N = 1728, ANTS = 4 };
    static uint32_t rows[3 * ANTS * N], said[3 * N];
    fpvos_wide_shape s;
    assert(fpvos_wide_shape_of(40u, &s) == 0 || s.m == 4u);
    const int32_t step = fpvos_wide_step(&s, 0);
    double h[ANTS][2];
    for (int a = 0; a < ANTS; a++) h[a][0] = 3.0 * rnd(), h[a][1] = 3.0 * rnd();
    static signed char bit[3][N];
    for (int k = 0; k < 3; k++) for (int i = 0; i < N; i++) bit[k][i] = rnd() > 0 ? 1 : -1;
    for (int k = 0; k < 3; k++) {
        /* on the air the symbols turn by the true carrier; LEAD is that of the carrier the bridge had, and the combined rows have it taken off */
        const double turn = 2.0 * PI_D * (double)((uint32_t)(step + off) * (uint32_t)k * s.symbol) / 4294967296.0;
        const double lead = 2.0 * PI_D * (double)((uint32_t)step * (uint32_t)k * s.symbol) / 4294967296.0;
        for (int i = 0; i < N; i++) {
            double zr = 0, zi = 0;
            for (int a = 0; a < ANTS; a++) {
                const double yr = 2000.0 * bit[k][i] * (h[a][0] * cos(turn) - h[a][1] * sin(turn)) + 2000.0 * noise * rnd();
                const double yi = 2000.0 * bit[k][i] * (h[a][0] * sin(turn) + h[a][1] * cos(turn)) + 2000.0 * noise * rnd();
                rows[(k * ANTS + a) * N + i] = ((uint32_t)(int32_t)lrint(yr) & 0xffffu) | (uint32_t)(int32_t)lrint(yi) << 16;
                zr += (yr * h[a][0] + yi * h[a][1]) / 8.0, zi += (yi * h[a][0] - yr * h[a][1]) / 8.0;
            }
            const double sr = zr * cos(lead) + zi * sin(lead), si = zi * cos(lead) - zr * sin(lead);
            said[k * N + i] = ((uint32_t)(int32_t)lrint(sr) & 0xffffu) | (uint32_t)(int32_t)lrint(si) << 16;
        }
    }
    fpvos_sway w;
    memset(&w, 0, sizeof w);
    fpvos_sway_begin(&w, step);
    for (int i = 0; i < 3; i++) w.step[i] = step;
    const int got = fpvos_sway_head_raw(&w, &s, rows, ANTS);
    *raw = fpvos_sway_due(&w, 3u, 10u) - step;
    w.points = 0u;
    const int got_said = fpvos_sway_head(&w, &s, said);
    *said_is = fpvos_sway_due(&w, 3u, 10u) - step;
    return got | got_said << 1;
}

int main(void) {
    { /* Motors move the carrier by 1 kHz and more from burst to burst. Noise 0.3: a strong link; 3.0: each antenna some 4 dB under its noise */
        const double hz = 44.8e6 / 4294967296.0, noise[3] = { 0.3, 1.5, 3.0 };
        for (int n = 0; n < 3; n++) {
            double worst = 0, worst_said = 0;
            int none = 0, none_said = 0, all = 0;
            for (int32_t f = -2000; f <= 2000; f += 50, all++) {
                int32_t raw, said;
                const int got = head_carrier((int32_t)(f / hz), noise[n], &raw, &said);
                const double e = fabs(raw * hz - f), es = fabs(said * hz - f);
                if (!(got & 1)) none++;
                else if (e > worst) worst = e;
                if (!(got & 2)) none_said++;
                else if (es > worst_said) worst_said = es;
            }
            printf("fpvos_early: the header's carrier, noise %.1f, %d bursts within 2 kHz: from the antennas' rows %.0f Hz off at worst (%d not told), "
                   "from the combined ones %.0f (%d)\n", noise[n], all, worst, none, worst_said, none_said);
            assert(n == 2 || (!none && worst < (n ? 400.0 : 100.0))); /* (40 MHz tones are 21.9 kHz apart, and the pilots take what is left) */
        }
    }
    /* right is right, whatever it took */
    assert(fpvos_early_pair(WORD(0, 0, 0), 5u, 12u) == FPVOS_EARLY_FINE && fpvos_early_pair(WORD(0, 12, 0), 12u, 12u) == FPVOS_EARLY_FINE);
    /* all the passes a pair may have: wrong, also if only one word is */
    assert(fpvos_early_pair(WORD(3, 12, 0), 14u, 12u) == FPVOS_EARLY_WRONG && fpvos_early_pair(WORD(0, 12, 1), 12u, 12u) == FPVOS_EARLY_WRONG);
    /* the job's passes ran out: cut, and with none left for the second pair as well */
    assert(fpvos_early_pair(WORD(40, 5, 60), 5u, 12u) == FPVOS_EARLY_CUT && fpvos_early_pair(WORD(300, 0, 310), 0u, 12u) == FPVOS_EARLY_CUT);
    /* the DSP gave it up with passes left (too far off at first) */
    assert(fpvos_early_pair(WORD(500, 0, 520), 9u, 12u) == FPVOS_EARLY_WRONG);
    assert(fpvos_early_least(WORD(40, 5, 60)) == 40u && fpvos_early_least(WORD(70, 5, 60)) == 60u && fpvos_early_least(WORD(0, 3, 9)) == 0u);

    /* the limits fall with the passes, and what a corrected half had at most stays below them (the replay's numbers) */
    static const uint16_t good[3][12] = {
        { 513, 241, 198, 168, 145, 128, 92, 76, 51, 17, 6, 0 },
        { 266, 128, 107,  92,  85,  75, 75, 60, 55, 32, 15, 4 },
        { 339, 160, 123, 112, 101,  82, 73, 69, 45, 16,  8, 2 },
    };
    static const uint32_t rate[3] = { 1u, 2u, 7u };
    for (uint32_t r = 0u; r < 3u; r++) {
        uint32_t before = 4096u;
        for (uint32_t n = 0u; n < 12u; n++) {
            assert(!fpvos_early_hopeless(rate[r], n, good[r][n]) && !fpvos_early_hopeless(rate[r], n, good[r][n] * 23u / 20u));
            uint32_t at = 0u;
            while (!fpvos_early_hopeless(rate[r], n, at)) at++;
            assert(at <= before && at > good[r][n]);
            before = at;
        }
        assert(fpvos_early_hopeless(rate[r], 2u, 400u) && !fpvos_early_hopeless(rate[r], 12u, 4000u));
    }
    /* other rates are not judged */
    for (uint32_t r = 3u; r <= 6u; r++) assert(!fpvos_early_hopeless(r, 3u, 4000u));
    assert(!fpvos_early_hopeless(0u, 3u, 4000u));

    /* passes out of the ring's time: two pairs cost 24 us before any pass, and one pass alone is not worth a job */
    assert(fpvos_early_passes(180, 2u, 12, 13) == 12u && fpvos_early_passes(49, 2u, 12, 13) == 0u && fpvos_early_passes(50, 2u, 12, 13) == 2u);
    assert(fpvos_early_passes(-30, 2u, 12, 13) == 0u && fpvos_early_passes(38, 1u, 12, 13) == 2u);
    puts("fpvos_early: ok");
    return 0;
}
