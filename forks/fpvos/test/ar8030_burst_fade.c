/*
 * ar8030_burst_fade.c — not a test but a measurement: bursts through reflections that move, into the burst receiver's C model.
 * How many half bursts are lost at which speed, the first and the second halves apart, and the passes a pair of code words: as the
 * receiver is without following the pilots, with the right channel for every symbol, and as it is with following them.
 *
 * The air unit moves at a steady speed. There is one direct path and `PATHS` reflections, each from a direction of its own, late by
 * an exponentially distributed time; `k_db` is the direct path over all reflections together. The antennas (1, 2 or 4) get the same paths
 * with other phases; `-DB` behind their number makes antennas 2 and 3 so much weaker. The antennas' weights are the bridge's
 * (fpvos_comb_weigh()), measured where it does, in symbol 0, and kept for the burst. The carrier follows the paths' mean Doppler, as the
 * tracker does from burst to burst.
 *
 *   cc -std=c11 -O2 -Iinclude -DFPVOS_BURST_LIB service/ar8030_burst.c service/ar8030_rx_wide.c service/ar8030_dsp_rx.c \
 *      service/ar8030_ldpc.c test/ar8030_burst_test.c test/ar8030_burst_fade.c -lm -o fade
 *   ./fade ANTS[-DB] MHZ MCS K_DB SPREAD_NS SNR_DB BURSTS SPEED...
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include "ar8030_burst.h"
#include "fpvos_combine.h"
#include "fpvos_cp_mrc.h"

#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PI_D    3.14159265358979323846
#define LAMBDA  (299792458.0 / 5839.0e6)

enum { L = AR8030_LDPC_N, LEAD = 2048, LEN = LEAD + 27 * 2176 + 512, WORDS = AR8030_BURST_WORDS, PATHS = 8, TAPS = 16, TAKEN = 1408, MOST = FPVOS_BURST_ANTS_MOST };

static int    g_ants = 2;
static double g_less = 1.0; /* antennas 2 and 3: their signal against that of 0 and 1 */
static const double k_off[MOST][2] = { { -7.0, 3.0 }, { 11.0, -5.0 }, { 4.0, -9.0 }, { -6.0, 8.0 } }; /* burst_test_turns_n()'s */

int  burst_test_air(const ar8030_burst_tables *t, int mcs, int which, int echo, uint32_t seed, ar8030_cf *air, uint8_t (*sent)[L]);
void burst_test_turns_n(double carrier, double loud, const int32_t w[][2], int ants, int symbol, uint32_t *turns, ar8030_ci16 *dc);

typedef struct { double re, im; } cd;
typedef struct {
    double delay, hz;       /* samples, against the direct path */
    cd     gain[MOST];
} path;

static uint64_t g_rng;
static double uniform(void) {
    g_rng ^= g_rng << 13, g_rng ^= g_rng >> 7, g_rng ^= g_rng << 17;
    return (double)(g_rng >> 11) / 9007199254740992.0;
}
static double normal(void) { return sqrt(-2.0 * log(1.0 - uniform())) * cos(2.0 * PI_D * uniform()); }
static cd     turn(double a) { return (cd){ cos(a), sin(a) }; }
static cd     mul(cd a, cd b) { return (cd){ a.re * b.re - a.im * b.im, a.re * b.im + a.im * b.re }; }

static void paths_make(path p[1 + PATHS], double k_db, double spread, double speed) {
    const double k = pow(10.0, k_db / 10.0), direct = k / (1.0 + k);
    double all = 0.0, mean = 0.0, power[1 + PATHS];
    p[0].delay = 0.0;
    power[0] = direct;
    for (int i = 1; i <= PATHS; i++) p[i].delay = -spread * log(1.0 - uniform()), all += power[i] = -log(1.0 - uniform());
    for (int i = 0; i <= PATHS; i++) {
        if (i) power[i] *= (1.0 - direct) / all;
        p[i].hz = speed / LAMBDA * cos(2.0 * PI_D * uniform());
        mean += power[i] * p[i].hz;
        for (int a = 0; a < g_ants; a++) {
            const cd c = turn(2.0 * PI_D * uniform());
            const double size = sqrt(power[i]) * (a >= 2 ? g_less : 1.0);
            p[i].gain[a] = (cd){ c.re * size, c.im * size };
        }
    }
    for (int i = 0; i <= PATHS; i++) p[i].hz -= mean;
}

/* Antenna a's channel at sample n and tone frequency f (turns a sample) */
static cd channel_at(const path *p, int a, double n, double f, double rate) {
    cd h = { 0.0, 0.0 };
    for (int i = 0; i <= PATHS; i++) {
        const cd v = mul(p[i].gain[a], turn(2.0 * PI_D * (p[i].hz / rate * n - f * p[i].delay)));
        h.re += v.re, h.im += v.im;
    }
    return h;
}

/* The burst by all paths, at antenna a. Late by parts of a sample: a windowed sinc. */
static void through(const ar8030_cf *air, int len, const path *p, int a, double rate, cd *y) {
    memset(y, 0, (size_t)len * sizeof *y);
    for (int i = 0; i <= PATHS; i++) {
        const int whole = (int)floor(p[i].delay);
        const double part = p[i].delay - whole;
        double tap[TAPS];
        for (int k = 0; k < TAPS; k++) {
            const double at = k - (TAPS / 2 - 1) - part;
            tap[k] = (fabs(at) < 1e-9 ? 1.0 : sin(PI_D * at) / (PI_D * at)) * (0.5 + 0.5 * cos(2.0 * PI_D * at / TAPS));
        }
        cd c = p[i].gain[a];
        const cd step = turn(2.0 * PI_D * p[i].hz / rate);
        for (int n = 0; n < len; n++) {
            double re = 0.0, im = 0.0;
            for (int k = 0; k < TAPS; k++) {
                const int from = n - whole - (k - (TAPS / 2 - 1));
                if (from < 0 || from >= len) continue;
                re += tap[k] * air[from].re, im += tap[k] * air[from].im;
            }
            y[n].re += re * c.re - im * c.im;
            y[n].im += re * c.im + im * c.re;
            c = mul(c, step);
        }
    }
}

/* As the DSP measures: counts^2 / 16, summed over TAKEN samples from `at` on */
static void covariance(const ar8030_ci16 x[MOST][LEN], int at, fpvos_comb_cov *r) {
    double p[MOST] = { 0.0 }, c[FPVOS_COMB_PAIRS][2] = { { 0.0 } };
    memset(r, 0, sizeof *r);
    for (int n = at; n < at + TAKEN; n++) {
        double v[MOST][2];
        for (int a = 0; a < g_ants; a++) {
            v[a][0] = x[a][n].i - k_off[a][0], v[a][1] = x[a][n].q - k_off[a][1];
            p[a] += v[a][0] * v[a][0] + v[a][1] * v[a][1];
        }
        for (int i = 0, k = 0; i < g_ants; i++) for (int j = i + 1; j < g_ants; j++, k++) {
            c[k][0] += v[i][0] * v[j][0] + v[i][1] * v[j][1];
            c[k][1] += v[i][1] * v[j][0] - v[i][0] * v[j][1];
        }
    }
    for (int a = 0; a < g_ants; a++) r->p[a] = (int32_t)(p[a] / 16.0);
    for (unsigned k = 0; k < FPVOS_COMB_PAIRS; k++) r->x[k][0] = (int32_t)(c[k][0] / 16.0), r->x[k][1] = (int32_t)(c[k][1] / 16.0);
}

typedef struct { int half[2]; long passes; } lost;

enum { AS_IS, KNOWN, PILOTS, PER_TONE, WAYS };

/* The receiver gets another channel, turned and shaped as it is now but as strong in all as the header's. So the pilots' sum goes on
 * telling how loud a symbol is, for the borders of 16-QAM and for how much the symbol counts. */
static void put(ar8030_burst_state *st, const cd *h, int n, double was) {
    double is = 1e-9;
    for (int i = 0; i < n; i++) is += h[i].re * h[i].re + h[i].im * h[i].im;
    const double by = sqrt(was / is);
    for (int i = 0; i < n; i++) {
        st->h[i].i = (int16_t)lround(fmax(-32000.0, fmin(32000.0, h[i].re * by)));
        st->h[i].q = (int16_t)lround(fmax(-32000.0, fmin(32000.0, h[i].im * by)));
        st->power[i] = (int16_t)((st->h[i].i * st->h[i].i + st->h[i].q * st->h[i].q) >> 15);
    }
}

static void receive_per_tone(const ar8030_burst_tables *t, const ar8030_ci16 x[MOST][LEN], const fpvos_comb_cov *quiet,
                             double loud, lost *to) {
    static struct fpvos_cp_mrc_state cp;
    static ar8030_burst_state st;
    static fpvos_cp_ci16 y_head[3][MOST][AR8030_BURST_TONES];
    static fpvos_cp_ci16 w_buf[MOST][AR8030_BURST_TONES];
    static fpvos_cp_ci16 y_sym[MOST][AR8030_BURST_TONES];
    static fpvos_cp_ci16 y_pil[MOST][AR8030_BURST_PILOTS];
    static ar8030_ci16 z_row[AR8030_BURST_TONES];
    static uint8_t packed[FPVOS_BURST_PAIRS * 7 * 64];
    uint32_t head[FPVOS_BURST_HEAD_WORDS];
    const int pairs = 4 * t->m;

    if (!cp.valid_tables || (int)cp.m != t->m) {
        fpvos_cp_mark marks[56];
        for (int i = 0; i < t->marks; i++) {
            marks[i].at = t->mark[i].at;
            marks[i].positive = t->mark[i].positive;
            marks[i].pad = 0u;
        }
        fpvos_cp_mrc_init_tables(&cp, (uint32_t)t->m, FPVOS_BURST_ID_BUILT, marks, (uint32_t)t->marks);
    }
    memset(&st, 0, sizeof st);

    const int32_t unity_w[MOST][2] = { { 32767, 0 }, { 32767, 0 }, { 32767, 0 }, { 32767, 0 } };
    uint32_t turns[FPVOS_BURST_TURN_WORDS4];
    ar8030_ci16 dc[MOST];
    burst_test_turns_n(0.0, loud, unity_w, g_ants, t->symbol, turns, dc);

    int up = 0;
    for (int k = 0; k < 3; k++) {
        for (int a = 0; a < g_ants; a++) {
            const ar8030_ci16 *from = x[a] + LEAD + 8 + t->fft / 32 + k * t->symbol;
            ar8030_burst_row_ant(t, turns, dc[a], from, 1, (ar8030_ci16 *)y_head[k][a]);
        }
        if (k == 0) {
            int seen = 0;
            for (int a = 0; a < g_ants; a++) {
                for (int i = 0; i < t->tones; i++) {
                    seen |= (y_head[0][a][i].i ^ (y_head[0][a][i].i >> 15))
                          | (y_head[0][a][i].q ^ (y_head[0][a][i].q >> 15));
                }
            }
            up = seen >= 16384 ? -2 : seen >= 8192 ? -1 : 0;
            for (; up < 6 && seen < 4096; up++) seen *= 2;
            st.num[FPVOS_BURST_UP] = up;
        }
        for (int a = 0; a < g_ants; a++) {
            for (int i = 0; i < t->tones; i++) {
                y_head[k][a][i].i = up < 0 ? (int16_t)(y_head[k][a][i].i >> -up) : (int16_t)((uint32_t)y_head[k][a][i].i << up);
                y_head[k][a][i].q = up < 0 ? (int16_t)(y_head[k][a][i].q >> -up) : (int16_t)((uint32_t)y_head[k][a][i].q << up);
            }
        }
    }

    const fpvos_cp_ci16 *yh_ptr[3][MOST];
    fpvos_cp_ci16 *w_ptr[MOST];
    for (int s = 0; s < 3; s++) for (int a = 0; a < MOST; a++) yh_ptr[s][a] = y_head[s][a];
    for (int a = 0; a < MOST; a++) w_ptr[a] = w_buf[a];
    struct fpvos_cp_header_out hout;
    fpvos_cp_mrc_header(&cp, yh_ptr, &turns[FPVOS_BURST_LEAD], quiet, (uint32_t)g_ants, 0u, 1,
                        0u, t->rates, w_ptr, st.power, NULL, &hout);
    st.num[FPVOS_BURST_SIGNS]     = hout.signs;
    st.num[FPVOS_BURST_SLOPE]     = hout.slope[0];
    st.num[FPVOS_BURST_SLOPE + 1] = hout.slope[1];
    st.num[FPVOS_BURST_POWER]     = hout.power_sum;
    st.num[FPVOS_BURST_ALONG]     = hout.along;
    st.num[FPVOS_BURST_ALL]       = hout.all;
    st.num[FPVOS_BURST_RATE]      = hout.rate;
    st.num[FPVOS_BURST_LESS]      = hout.less;
    st.num[FPVOS_BURST_SHIFT]     = hout.shift;
    st.num[FPVOS_BURST_DUE]       = hout.due;

    const fpvos_cp_ci16 *ys_ptr[MOST] = { y_sym[0], y_sym[1], y_sym[2], y_sym[3] };
    const fpvos_cp_ci16 *wc_ptr[MOST] = { w_buf[0], w_buf[1], w_buf[2], w_buf[3] };
    const fpvos_cp_ci16 *yp_ptr[MOST] = { y_pil[0], y_pil[1], y_pil[2], y_pil[3] };
    for (int k = 3; k < 27; k++) {
        const int d = k - 3;
        for (int a = 0; a < g_ants; a++) {
            const ar8030_ci16 *from = x[a] + LEAD + 8 + t->fft / 32 + k * t->symbol;
            ar8030_burst_row_ant(t, turns, dc[a], from, 1, (ar8030_ci16 *)y_sym[a]);
            for (int i = 0; i < t->tones; i++) {
                y_sym[a][i].i = up < 0 ? (int16_t)(y_sym[a][i].i >> -up) : (int16_t)((uint32_t)y_sym[a][i].i << up);
                y_sym[a][i].q = up < 0 ? (int16_t)(y_sym[a][i].q >> -up) : (int16_t)((uint32_t)y_sym[a][i].q << up);
            }
            for (uint32_t j = 0u; j < cp.n_pilots; j++) y_pil[a][j] = y_sym[a][cp.pilots[d][j]];
        }
        (void)fpvos_cp_mrc_follow(&cp, (uint32_t)d, yp_ptr, wc_ptr, w_ptr, st.power);
        fpvos_cp_mrc_combine_row(ys_ptr, wc_ptr, (uint32_t)g_ants, (uint32_t)t->tones, (fpvos_cp_ci16 *)z_row);
        ar8030_burst_symbol_eq(t, &st, k, z_row);
        if (k != 14 && k != 26) continue;
        to->half[k == 26] += ar8030_burst_decode(t, &st, k == 26, 6 * pairs, head, packed) != 0;
        for (int i = 0; i < pairs; i++) to->passes += fpvos_burst_took(head[FPVOS_BURST_H_FAILS + i]);
    }
}

static void receive(const ar8030_burst_tables *t, const ar8030_ci16 x[MOST][LEN], const uint32_t *turns, const ar8030_ci16 *dc, const int32_t w[MOST][2],
                    const path *p, double rate, int way, lost *to) {
    static ar8030_ci16 row[AR8030_BURST_TONES];
    static ar8030_burst_state st;
    static uint8_t packed[FPVOS_BURST_PAIRS * 7 * 64];
    static cd h[AR8030_BURST_TONES];
    uint32_t head[FPVOS_BURST_HEAD_WORDS];
    const int n = t->tones, pairs = 4 * t->m;
    double was = 0.0;
    memset(&st, 0, sizeof st);
    st.follow = way == PILOTS;
    for (int k = 0; k < 27; k++) {
        const ar8030_ci16 *from[MOST];
        for (int a = 0; a < g_ants; a++) from[a] = x[a] + LEAD + 8 + t->fft / 32 + k * t->symbol;
        ar8030_burst_row_n(t, turns, dc, from, g_ants, 1, row);
        if (k == 3) for (int i = 0; i < n; i++) h[i] = (cd){ st.h[i].i, st.h[i].q }, was += h[i].re * h[i].re + h[i].im * h[i].im;
        if (k >= 3 && way == KNOWN) { /* for the weights there are, in the middle of the window */
            const double at = LEAD + 8 + t->fft / 32 + k * t->symbol + t->fft / 2;
            for (int i = 0; i < n; i++) {
                const double f = (i - n / 2 + (i >= n / 2)) / (double)t->fft;
                /* the window begins 8 samples behind the prefix's middle, and the row is turned back by half a prefix */
                const cd late = turn(2.0 * PI_D * f * (8.0 - t->fft / 32.0 + t->fft / 32.0));
                h[i] = (cd){ 0.0, 0.0 };
                for (int a = 0; a < g_ants; a++) {
                    const cd v = mul(mul(channel_at(p, a, at, f, rate), late), (cd){ w[a][0], w[a][1] });
                    h[i].re += v.re, h[i].im += v.im;
                }
            }
            put(&st, h, n, was);
        }
        ar8030_burst_symbol(t, &st, turns, k, row);
        if (k != 14 && k != 26) continue;
        to->half[k == 26] += ar8030_burst_decode(t, &st, k == 26, 6 * pairs, head, packed) != 0;
        for (int i = 0; i < pairs; i++) to->passes += fpvos_burst_took(head[FPVOS_BURST_H_FAILS + i]);
    }
}

int main(int argc, char **argv) {
    static ar8030_burst_tables t;
    static ar8030_cf air[LEN];
    static uint8_t sent[2 * WORDS][L];
    static cd y[MOST][LEN];
    static ar8030_ci16 x[MOST][LEN];
    double less_db = 0.0;
    if (argc < 9 || sscanf(argv[1], "%d-%lf", &g_ants, &less_db) < 1 || (g_ants != 1 && g_ants != 2 && g_ants != 4)) {
        fprintf(stderr, "fade ANTS[-DB] MHZ MCS K_DB SPREAD_NS SNR_DB BURSTS SPEED...\n");
        return 2;
    }
    g_less = pow(10.0, -less_db / 20.0);
    argc--, argv++;
    const int mhz = atoi(argv[1]), mcs = atoi(argv[2]), bursts = atoi(argv[6]);
    const double k_db = atof(argv[3]), spread = atof(argv[4]), snr_db = atof(argv[5]), rate = mhz == 40 ? 44.8e6 : mhz == 20 ? 22.4e6 : 11.2e6;
    if (ar8030_burst_tables_make(&t, mhz == 40 ? 4 : mhz / 5) != 0) return 2;
    for (int v = 7; v < argc; v++) {
        const double speed = atof(argv[v]);
        lost got[WAYS];
        memset(got, 0, sizeof got);
        g_rng = 0x9e3779b97f4a7c15ull; /* the same reflections at every speed */
        for (int b = 0; b < bursts; b++) {
            path p[1 + PATHS];
            const int len = burst_test_air(&t, mcs, 0, 0, 100u + (uint32_t)b, air, sent);
            double sum = 0.0, most = 0.0;
            for (int i = LEAD; i < LEAD + 27 * t.symbol; i++) sum += air[i].re * air[i].re + air[i].im * air[i].im;
            const double size = 1.0 / sqrt(sum / (27.0 * t.symbol));
            for (int i = 0; i < len; i++) air[i].re = (float)(air[i].re * size), air[i].im = (float)(air[i].im * size);
            paths_make(p, k_db, spread * 1e-9 * rate, speed);
            for (int a = 0; a < g_ants; a++) {
                double all = 0.0;
                through(air, len, p, a, rate, y[a]);
                for (int i = LEAD; i < LEAD + 27 * t.symbol; i++) all += y[a][i].re * y[a][i].re + y[a][i].im * y[a][i].im;
                most = fmax(most, all / (27.0 * t.symbol));
            }
            /* The noise is that of the mean signal, the gain that for the louder antenna */
            const double loud = 300.0, gain = loud / sqrt(most), hiss = pow(10.0, -snr_db / 20.0) * sqrt((double)t.fft / t.tones / 2.0);
            for (int i = 0; i < len; i++) for (int a = 0; a < g_ants; a++) {
                const double re = (y[a][i].re + hiss * normal()) * gain + k_off[a][0], im = (y[a][i].im + hiss * normal()) * gain + k_off[a][1];
                x[a][i].i = (int16_t)lround(fmax(-2048.0, fmin(2047.0, re)));
                x[a][i].q = (int16_t)lround(fmax(-2048.0, fmin(2047.0, im)));
            }
            fpvos_comb c;
            fpvos_comb_cov quiet, burst;
            int32_t top = 0;
            fpvos_comb_init_n(&c, (uint32_t)g_ants, 0u);
            covariance((const ar8030_ci16 (*)[LEN])x, 256, &quiet);
            covariance((const ar8030_ci16 (*)[LEN])x, LEAD + 512, &burst);
            c.least[0] = 1;
            for (int a = 0; a < g_ants; a++) c.least[0] += quiet.p[a], top = burst.p[a] > top ? burst.p[a] : top;
            c.quiet[0] = quiet;
            if (g_ants > 1) fpvos_comb_weigh(&c, &burst, 3);
            uint32_t turns[FPVOS_BURST_TURN_WORDS4];
            ar8030_ci16 dc[MOST];
            burst_test_turns_n(0.0, sqrt((double)top / 88.0), (const int32_t (*)[2])c.w, g_ants, t.symbol, turns, dc);
            for (int way = 0; way < WAYS; way++) {
                if (way == PER_TONE) receive_per_tone(&t, (const ar8030_ci16 (*)[LEN])x, &quiet, sqrt((double)top / 88.0), &got[way]);
                else receive(&t, (const ar8030_ci16 (*)[LEN])x, turns, dc, (const int32_t (*)[2])c.w, p, rate, way, &got[way]);
            }
        }
        const double all = 100.0 / bursts, pairs = 2.0 * 4.0 * t.m * bursts;
        printf("%d ant %2d MHz MCS %d K %+3.0f dB %4.0f ns SNR %4.1f dB %3.0f m/s |", g_ants, mhz, mcs, k_db, spread, snr_db, speed);
        for (int way = 0; way < WAYS; way++) {
            const char *nm = way == AS_IS ? "as it is" : way == KNOWN ? "known" : way == PILOTS ? "by pilots" : "per-tone";
            printf(" %s %5.1f %5.1f %% %4.2f%s", nm, all * got[way].half[0],
                   all * got[way].half[1], (double)got[way].passes / pairs, way + 1 < WAYS ? " |" : "\n");
        }
        fflush(stdout);
    }
    return 0;
}
