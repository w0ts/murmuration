/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * fpvos_cp_mrc_test.c — Host unit tests & multipath/interference verification for
 *                       include/fpvos_cp_mrc.h (per-subcarrier 4-ant MRC + 4x4 MMSE-IRC).
 */
#include "ar8030_burst.h"
#include "fpvos_cp_mrc.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PI_D 3.14159265358979323846
enum { L = AR8030_LDPC_N, LEAD = 2048, LEN = LEAD + 27 * 2176 + 512, WORDS = AR8030_BURST_WORDS };

int  burst_test_air(const ar8030_burst_tables *t, int mcs, int which, int echo, uint32_t seed, ar8030_cf *air, uint8_t (*sent)[L]);
void burst_test_turns_n(double carrier, double loud, const int32_t w[][2], int ants, int symbol, uint32_t *turns, ar8030_ci16 *dc);

static int g_fail;
#define CHECK(cond) do { \
    if (!(cond)) { \
        fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); \
        g_fail++; \
    } \
} while (0)

static uint64_t g_rng = 0x123456789abcdef1ull;
static double urand(void) {
    g_rng ^= g_rng << 13; g_rng ^= g_rng >> 7; g_rng ^= g_rng << 17;
    return (double)(g_rng >> 11) / 9007199254740992.0;
}
static double nrand(void) { return sqrt(-2.0 * log(1.0 - urand())) * cos(2.0 * PI_D * urand()); }

/* Is a hop still read from the few tones that the header core hands over for it? The burst's header symbol 1 is made to say so first. */
static int g_hops;
static void hop_comes_through(struct fpvos_cp_mrc_state *cp, fpvos_cp_ci16 y[3][4][AR8030_BURST_TONES], const uint32_t *lead, const fpvos_comb_cov *quiet,
                              uint32_t ants, uint32_t clip, int irc, uint32_t rates) {
    static fpvos_cp_ci16 h[3][4][AR8030_BURST_TONES], w[4][AR8030_BURST_TONES], said[3][AR8030_BURST_TONES];
    static int16_t power[AR8030_BURST_TONES];
    const uint32_t mhz = 5u * cp->m;
    const uint16_t (*at)[4] = fpvos_hop_places(mhz);
    const fpvos_cp_ci16 *yp[3][4];
    fpvos_cp_ci16 *wp[4], *sp[3] = { said[0], said[1], said[2] };
    struct fpvos_cp_header_out out;
    uint8_t m[7] = { 0u, 4u | 9u << 4, 3u << 1, 0x70u, 24u, 0u, 5u };
    m[0] = fpvos_hop_check(m);
    memcpy(h, y, sizeof h);
    for (int a = 0; a < 4; a++) wp[a] = w[a];
    for (int s = 0; s < 3; s++) for (int a = 0; a < 4; a++) yp[s][a] = h[s][a];
    memset(said, 0, sizeof said);
    fpvos_cp_mrc_header_ex(cp, yp, lead, quiet, ants, clip, irc, 0u, rates, FPVOS_CP_SAID_HOP, wp, power, sp, &out);
    uint32_t bursts = 0u;
    CHECK(fpvos_hop_read(mhz, (const uint32_t *)(const void *)said[1], &bursts) <= 0); /* (these headers are random: one in 16 names the command) */
    /* What each tone says now, the antennas combined by hand, turned over where the hop has it the other way */
    for (uint32_t b = 0u; b < FPVOS_HOP_BITS; b++) for (uint32_t c = 0u; c < FPVOS_HOP_COPIES; c++) {
        const uint32_t i = at[b][c] & 0x7fffu;
        int32_t sum = 0;
        for (uint32_t a = 0u; a < ants; a++) sum += fpvos_cp_mulc16(fpvos_cp_mulc16(h[1][a][i], *(const fpvos_cp_ci16 *)(const void *)&lead[1]), w[a][i]).i;
        const int is = (sum < 0) ^ (at[b][c] >> 15 & 1);
        if (is != (m[b >> 3] >> (b & 7u) & 1)) for (uint32_t a = 0u; a < ants; a++) h[1][a][i].i = (int16_t)-h[1][a][i].i, h[1][a][i].q = (int16_t)-h[1][a][i].q;
    }
    memset(said, 0, sizeof said);
    fpvos_cp_mrc_header_ex(cp, yp, lead, quiet, ants, clip, irc, 0u, rates, FPVOS_CP_SAID_HOP, wp, power, sp, &out);
    CHECK(fpvos_hop_read(mhz, (const uint32_t *)(const void *)said[1], &bursts) == 5770 && bursts == 9u);
    if (ants == 4u) { /* the command alone first, and the rest after the header: the same */
        static fpvos_cp_ci16 all[AR8030_BURST_TONES];
        const fpvos_cp_ci16 *const wc[4] = { w[0], w[1], w[2], w[3] };
        memcpy(all, said[1], sizeof all);
        memset(said, 0, sizeof said);
        fpvos_cp_mrc_header_ex(cp, yp, lead, quiet, ants, clip, irc, 0u, rates, FPVOS_CP_SAID_HOP | FPVOS_CP_SAID_HOP_LATER, wp, power, sp, &out);
        CHECK(fpvos_hop_command(mhz, (const uint32_t *)(const void *)said[1]) == FPVOS_HOP_COMMAND);
        CHECK(memcmp(all, said[1], sizeof all) != 0);
        fpvos_cp_said_hop(cp->m, yp[1], wc, lead[1], (uint32_t *)(void *)said[1], 0u, FPVOS_HOP_BITS);
        CHECK(memcmp(all, said[1], sizeof all) == 0);
    }
    g_hops++;
}

/* The hint for symbol 0's signs is wrong: with four antennas they are found all the same, in the one estimate that there is time for */
static int g_hints;
static void hint_does_not_matter(struct fpvos_cp_mrc_state *cp, const fpvos_cp_ci16 *const yp[3][4], const uint32_t *lead, const fpvos_comb_cov *quiet,
                                 uint32_t clip, uint32_t rates) {
    static fpvos_cp_ci16 w[4][AR8030_BURST_TONES];
    static int16_t power[AR8030_BURST_TONES];
    fpvos_cp_ci16 *wp[4] = { w[0], w[1], w[2], w[3] };
    struct fpvos_cp_header_out out[2];
    for (uint32_t h = 0u; h < 2u; h++) {
        cp->sure = 0u;
        fpvos_cp_mrc_header(cp, yp, lead, quiet, 4u, clip, 1, h, rates, wp, power, NULL, &out[h]);
        CHECK(FPVOS_SYM0_SURE(out[h].along, out[h].all));
    }
    CHECK(out[0].signs == out[1].signs && out[0].rate == out[1].rate);
    CHECK(abs(out[0].along - out[1].along) <= out[0].along / 100 && abs(out[0].all - out[1].all) <= out[0].all / 100);
    g_hints++;
}

/* Verify fpvos_cp_mrc_init_tables matches ar8030_burst_tables_make bit-for-bit (m=2 & m=4). */
static void test_tables_match(void) {
    static ar8030_burst_tables bt;
    static struct fpvos_cp_mrc_state cp;
    for (int mi = 0; mi < 2; mi++) {
        int m = (mi == 0) ? 2 : 4;
        CHECK(ar8030_burst_tables_make(&bt, m) == 0);
        fpvos_cp_mark marks[56];
        for (int i = 0; i < bt.marks; i++) {
            marks[i].at = bt.mark[i].at;
            marks[i].positive = bt.mark[i].positive;
            marks[i].pad = 0u;
        }
        fpvos_cp_mrc_init_tables(&cp, (uint32_t)m, FPVOS_BURST_ID_BUILT, marks, (uint32_t)bt.marks);
        CHECK((int)cp.tones == bt.tones);
        CHECK((int)cp.n_pilots == m * FPVOS_BURST_PILOTS);
        for (int w = 0; w < 2; w++) {
            for (int i = 0; i < bt.tones; i++) {
                CHECK(cp.sym0[w][i] == bt.sym0[w][i]);
            }
        }
        for (int d = 0; d < 24; d++) {
            for (int j = 0; j < m * FPVOS_BURST_PILOTS; j++) {
                CHECK(cp.pilots[d][j] == bt.pilots[d][j]);
                CHECK(cp.pilot_signs[d][j] == bt.signs[d][j]);
            }
        }
    }
}

/* Verify 4x4 Hermitian Cholesky precision matrix Q = (R_nn + lambda*I)^-1 + clip exclusion + MRC fallback. */
static void test_precision_matrix(void) {
    /* 1. Uncorrelated unequal noise -> diagonal MRC */
    fpvos_comb_cov q_diag;
    memset(&q_diag, 0, sizeof q_diag);
    q_diag.p[0] = 10000; q_diag.p[1] = 20000; q_diag.p[2] = 40000; q_diag.p[3] = 80000;
    float qr[4][4], qi[4][4];
    uint32_t irc = fpvos_cp_build_precision(&q_diag, 4u, 0u, 1, qr, qi);
    CHECK(irc == 0u);
    CHECK(fabsf(qr[0][0] / qr[1][1] - 2.0f) < 1e-3f);
    CHECK(fabsf(qr[0][0] / qr[2][2] - 4.0f) < 1e-3f);
    CHECK(fabsf(qr[0][0] / qr[3][3] - 8.0f) < 1e-3f);

    /* 2. Clipping exclusion on ANT1 -> zero row & column */
    (void)fpvos_cp_build_precision(&q_diag, 4u, (1u << 1), 1, qr, qi);
    for (int i = 0; i < 4; i++) {
        CHECK(qr[1][i] == 0.0f && qi[1][i] == 0.0f);
        CHECK(qr[i][1] == 0.0f && qi[i][1] == 0.0f);
    }
    CHECK(qr[0][0] > 0.0f && qr[2][2] > 0.0f && qr[3][3] > 0.0f);

    /* 3. Rank-1 strong interferer a = [1, j, -1, -j] + thermal noise -> Q nulls a! */
    const double ar[4] = { 1.0,  0.0, -1.0,  0.0 };
    const double ai[4] = { 0.0,  1.0,  0.0, -1.0 };
    const double p_int = 100000.0, p_th = 1000.0;
    fpvos_comb_cov q_int;
    memset(&q_int, 0, sizeof q_int);
    for (int i = 0; i < 4; i++) q_int.p[i] = (int32_t)(p_int * (ar[i] * ar[i] + ai[i] * ai[i]) + p_th);
    for (int i = 0, k = 0; i < 4; i++) {
        for (int j = i + 1; j < 4; j++, k++) {
            q_int.x[k][0] = (int32_t)(p_int * (ar[i] * ar[j] + ai[i] * ai[j]));
            q_int.x[k][1] = (int32_t)(p_int * (ai[i] * ar[j] - ar[i] * ai[j]));
        }
    }
    irc = fpvos_cp_build_precision(&q_int, 4u, 0u, 1, qr, qi);
    CHECK(irc == 1u);

    /* Desired signal steering vector h orthogonal to interferer a: h = [1, 1, 1, 1] (a^H h = 0)
     * plus a second non-orthogonal test h2 = [1, 0.5, 0.2, 0.8].
     * Check SINR gain of w = Q * h2 over plain MRC w_mrc = h2! */
    const double hr[4] = { 1.0, 0.5, 0.2, 0.8 };
    const double hi[4] = { 0.0, 0.3, -0.4, 0.2 };
    double wr[4] = { 0 }, wi[4] = { 0 };
    for (int i = 0; i < 4; i++) {
        for (int j = 0; j < 4; j++) {
            wr[i] += qr[i][j] * hr[j] - qi[i][j] * hi[j];
            wi[i] += qr[i][j] * hi[j] + qi[i][j] * hr[j];
        }
    }
    /* Compute |w^H h|^2 / (w^H R_true w) vs |h^H h|^2 / (h^H R_true h). */
    double sig_irc_r = 0.0, sig_irc_i = 0.0, int_irc_r = 0.0, int_irc_i = 0.0, th_irc = 0.0;
    double sig_mrc = 0.0, int_mrc_r = 0.0, int_mrc_i = 0.0, th_mrc = 0.0;
    for (int i = 0; i < 4; i++) {
        sig_irc_r += wr[i] * hr[i] + wi[i] * hi[i];
        sig_irc_i += wr[i] * hi[i] - wi[i] * hr[i];
        int_irc_r += wr[i] * ar[i] + wi[i] * ai[i];
        int_irc_i += wr[i] * ai[i] - wi[i] * ar[i];
        th_irc    += wr[i] * wr[i] + wi[i] * wi[i];

        sig_mrc   += hr[i] * hr[i] + hi[i] * hi[i];
        int_mrc_r += hr[i] * ar[i] + hi[i] * ai[i];
        int_mrc_i += hr[i] * ai[i] - hi[i] * ar[i];
        th_mrc    += hr[i] * hr[i] + hi[i] * hi[i];
    }
    double sinr_irc = (sig_irc_r * sig_irc_r + sig_irc_i * sig_irc_i)
                    / (p_int * (int_irc_r * int_irc_r + int_irc_i * int_irc_i) + p_th * th_irc);
    double sinr_mrc = (sig_mrc * sig_mrc)
                    / (p_int * (int_mrc_r * int_mrc_r + int_mrc_i * int_mrc_i) + p_th * th_mrc);
    double gain_db = 10.0 * log10(sinr_irc / sinr_mrc);
    printf("cp_mrc_test: 4x4 MMSE-IRC interferer nulling gain = %+.1f dB over MRC\n", gain_db);
    CHECK(gain_db > 15.0);
}

/* Decode a 4-antenna burst using our per-subcarrier MRC/IRC engine (with optional pilot tracking). */
static int decode_burst_per_tone(const ar8030_burst_tables *bt,
                                 const ar8030_ci16 x[4][LEN],
                                 const fpvos_comb_cov *quiet,
                                 uint32_t ants, uint32_t clip_mask,
                                 int irc_en, int follow_en,
                                 double loud,
                                 uint32_t *out_passes,
                                 uint32_t *out_irc_active) {
    static struct fpvos_cp_mrc_state cp;
    static ar8030_burst_state st;
    static fpvos_cp_ci16 y_head[3][4][AR8030_BURST_TONES];
    static fpvos_cp_ci16 w_buf[4][AR8030_BURST_TONES];
    static fpvos_cp_ci16 y_sym[4][AR8030_BURST_TONES];
    static fpvos_cp_ci16 y_pil[4][AR8030_BURST_PILOTS];
    static ar8030_ci16 z_row[AR8030_BURST_TONES];
    static uint8_t packed[FPVOS_BURST_PAIRS * 7 * 64];
    uint32_t head[FPVOS_BURST_HEAD_WORDS];

    fpvos_cp_mark marks[56];
    for (int i = 0; i < bt->marks; i++) {
        marks[i].at = bt->mark[i].at;
        marks[i].positive = bt->mark[i].positive;
        marks[i].pad = 0u;
    }
    fpvos_cp_mrc_init_tables(&cp, (uint32_t)bt->m, FPVOS_BURST_ID_BUILT, marks, (uint32_t)bt->marks);
    memset(&st, 0, sizeof st);

    /* Unity-weight carrier turns (for per-antenna FFTs without wideband pre-sum). */
    const int32_t unity_w[4][2] = { { 32767, 0 }, { 32767, 0 }, { 32767, 0 }, { 32767, 0 } };
    uint32_t turns[FPVOS_BURST_TURN_WORDS4];
    ar8030_ci16 dc[4];
    burst_test_turns_n(0.0, loud, unity_w, (int)ants, bt->symbol, turns, dc);
    for (uint32_t a = 0u; a < ants; a++) dc[a] = (ar8030_ci16){ 0, 0 };

    /* 1. Transform header symbols 0..2 per antenna, compute burst-wide shift `up` from sym 0. */
    int up = 0;
    for (int k = 0; k < 3; k++) {
        for (uint32_t a = 0u; a < ants; a++) {
            const ar8030_ci16 *from = x[a] + LEAD + 8 + bt->fft / 32 + k * bt->symbol;
            ar8030_burst_row_ant(bt, turns, dc[a], from, 1, (ar8030_ci16 *)y_head[k][a]);
        }
        if (k == 0) {
            int seen = 0;
            for (uint32_t a = 0u; a < ants; a++) {
                if (clip_mask & (1u << a)) continue;
                for (int i = 0; i < bt->tones; i++) {
                    seen |= (y_head[0][a][i].i ^ (y_head[0][a][i].i >> 15))
                          | (y_head[0][a][i].q ^ (y_head[0][a][i].q >> 15));
                }
            }
            up = seen >= 16384 ? -2 : seen >= 8192 ? -1 : 0;
            for (; up < 6 && seen < 4096; up++) seen *= 2;
            st.num[FPVOS_BURST_UP] = up;
        }
        for (uint32_t a = 0u; a < ants; a++) {
            for (int i = 0; i < bt->tones; i++) {
                y_head[k][a][i].i = up < 0 ? (int16_t)(y_head[k][a][i].i >> -up) : (int16_t)((uint32_t)y_head[k][a][i].i << up);
                y_head[k][a][i].q = up < 0 ? (int16_t)(y_head[k][a][i].q >> -up) : (int16_t)((uint32_t)y_head[k][a][i].q << up);
            }
        }
    }

    /* 2. CP header estimation + Q15 per-subcarrier W[4][tones] + effective power[tones]. */
    const fpvos_cp_ci16 *yh_ptr[3][4];
    fpvos_cp_ci16 *w_ptr[4];
    for (int s = 0; s < 3; s++) for (int a = 0; a < 4; a++) yh_ptr[s][a] = y_head[s][a];
    for (int a = 0; a < 4; a++) w_ptr[a] = w_buf[a];

    hop_comes_through(&cp, y_head, &turns[FPVOS_BURST_LEAD], quiet, ants, clip_mask, irc_en, bt->rates);
    if (irc_en && follow_en && ants == 4u) hint_does_not_matter(&cp, yh_ptr, &turns[FPVOS_BURST_LEAD], quiet, clip_mask, bt->rates);
    struct fpvos_cp_header_out hout;
    fpvos_cp_mrc_header(&cp, yh_ptr, &turns[FPVOS_BURST_LEAD], quiet, ants, clip_mask, irc_en,
                        0u, bt->rates, w_ptr, st.power, NULL, &hout);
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
    if (out_irc_active) *out_irc_active = hout.irc_active;

    /* 3. Data symbols 3..26: 4x FFT -> optional CP per-ant pilot follow -> OP_MRC4_COMBINE -> demap + LDPC. */
    int failed_words = 0;
    uint32_t total_passes = 0u;
    const fpvos_cp_ci16 *ys_ptr[4] = { y_sym[0], y_sym[1], y_sym[2], y_sym[3] };
    const fpvos_cp_ci16 *wc_ptr[4] = { w_buf[0], w_buf[1], w_buf[2], w_buf[3] };
    const fpvos_cp_ci16 *yp_ptr[4] = { y_pil[0], y_pil[1], y_pil[2], y_pil[3] };

    for (int k = 3; k < 27; k++) {
        const int d = k - 3;
        for (uint32_t a = 0u; a < ants; a++) {
            const ar8030_ci16 *from = x[a] + LEAD + 8 + bt->fft / 32 + k * bt->symbol;
            ar8030_burst_row_ant(bt, turns, dc[a], from, 1, (ar8030_ci16 *)y_sym[a]);
            for (int i = 0; i < bt->tones; i++) {
                y_sym[a][i].i = up < 0 ? (int16_t)(y_sym[a][i].i >> -up) : (int16_t)((uint32_t)y_sym[a][i].i << up);
                y_sym[a][i].q = up < 0 ? (int16_t)(y_sym[a][i].q >> -up) : (int16_t)((uint32_t)y_sym[a][i].q << up);
            }
            if (follow_en) {
                for (uint32_t j = 0u; j < cp.n_pilots; j++) {
                    y_pil[a][j] = y_sym[a][cp.pilots[d][j]];
                }
            }
        }
        if (follow_en) {
            (void)fpvos_cp_mrc_follow(&cp, (uint32_t)d, yp_ptr, wc_ptr, w_ptr, st.power);
        }
        fpvos_cp_mrc_combine_row(ys_ptr, wc_ptr, ants, (uint32_t)bt->tones, (fpvos_cp_ci16 *)z_row);
        ar8030_burst_symbol_eq(bt, &st, k, z_row);

        if (k == 14 || k == 26) {
            int pairs = (int)fpvos_burst_pairs((uint32_t)st.num[FPVOS_BURST_RATE], (uint32_t)bt->m);
            failed_words += ar8030_burst_decode(bt, &st, k == 26, 6 * pairs, head, packed);
            for (int p = 0; p < pairs; p++) total_passes += fpvos_burst_took(head[FPVOS_BURST_H_FAILS + p]);
        }
    }
    if (out_passes) *out_passes = total_passes;
    return failed_words;
}

/* Measure time-domain 4x4 quiet covariance over 1408 samples. */
static void measure_quiet(const ar8030_ci16 x[4][LEN], int at, fpvos_comb_cov *r) {
    double p[4] = { 0 }, c[6][2] = { { 0 } };
    memset(r, 0, sizeof *r);
    for (int n = at; n < at + 1408; n++) {
        for (int a = 0; a < 4; a++) p[a] += (double)x[a][n].i * x[a][n].i + (double)x[a][n].q * x[a][n].q;
        for (int i = 0, k = 0; i < 4; i++) {
            for (int j = i + 1; j < 4; j++, k++) {
                c[k][0] += (double)x[i][n].i * x[j][n].i + (double)x[i][n].q * x[j][n].q;
                c[k][1] += (double)x[i][n].q * x[j][n].i - (double)x[i][n].i * x[j][n].q;
            }
        }
    }
    for (int a = 0; a < 4; a++) r->p[a] = (int32_t)(p[a] / 16.0);
    for (int k = 0; k < 6; k++) { r->x[k][0] = (int32_t)(c[k][0] / 16.0); r->x[k][1] = (int32_t)(c[k][1] / 16.0); }
}

/* End-to-end AR8030 decode across 10 MHz (m=2) and 20/40 MHz (m=4) in frequency-selective multipath + interferer! */
static void test_end_to_end_multipath_and_irc(void) {
    static ar8030_burst_tables bt;
    static ar8030_cf air[LEN];
    static uint8_t sent[2 * WORDS][L];
    static ar8030_ci16 x[4][LEN];

    /* 1. Clean decode across m=2 (10 MHz) & m=4 (20 MHz), MCS 3, 6, 8, 10 with frequency-selective delays!
     *    Different integer delays per antenna (0, 3, 7, 11 samples) make wideband pre-FFT combining
     *    destructively cancel across the 20 MHz band, while per-subcarrier MRC combines coherently! */
    const int ant_delay[4] = { 0, 3, 7, 11 };
    const double ant_ph[4] = { 0.0, 1.3, -2.1, 0.7 };
    const int test_m[2] = { 2, 4 };
    const int test_mcs[4] = { 3, 6, 8, 10 };

    for (int mi = 0; mi < 2; mi++) {
        int m = test_m[mi];
        CHECK(ar8030_burst_tables_make(&bt, m) == 0);
        for (int ri = 0; ri < 4; ri++) {
            int mcs = test_mcs[ri];
            int len = burst_test_air(&bt, mcs, 0, 0, 42u + (uint32_t)(mi * 10 + ri), air, sent);
            double sum = 0.0;
            for (int i = LEAD; i < LEAD + 27 * bt.symbol; i++) sum += air[i].re * air[i].re + air[i].im * air[i].im;
            double scale = 260.0 / sqrt(sum / (27.0 * bt.symbol));
            /* 14 dB SNR for MCS 3/6/8, 21 dB for MCS 10 */
            double snr = (mcs == 10) ? 21.0 : 14.0;
            double noise = 260.0 * pow(10.0, -snr / 20.0) * sqrt((double)bt.fft / bt.tones / 2.0);
            for (int a = 0; a < 4; a++) {
                double cr = cos(ant_ph[a]), ci = sin(ant_ph[a]);
                int d = ant_delay[a];
                for (int i = 0; i < len; i++) {
                    double sr = (i >= d) ? air[i - d].re * scale : 0.0;
                    double si = (i >= d) ? air[i - d].im * scale : 0.0;
                    /* 2-ray frequency-selective channel per antenna (direct + 0.65 echo at d+4) */
                    int d2 = d + 4 + a;
                    double er = (i >= d2) ? 0.65 * air[i - d2].re * scale : 0.0;
                    double ei = (i >= d2) ? 0.65 * air[i - d2].im * scale : 0.0;
                    double rr = (sr * cr - si * ci) + (-er * ci - ei * cr) + noise * nrand();
                    double rq = (sr * ci + si * cr) + ( er * cr - ei * ci) + noise * nrand();
                    x[a][i].i = (int16_t)lround(fmax(-2048.0, fmin(2047.0, rr)));
                    x[a][i].q = (int16_t)lround(fmax(-2048.0, fmin(2047.0, rq)));
                }
            }
            fpvos_comb_cov quiet;
            measure_quiet(x, 256, &quiet);
            uint32_t passes = 0u;
            int fail = decode_burst_per_tone(&bt, x, &quiet, 4u, 0u, 1, 1, 300.0, &passes, NULL);
            printf("cp_mrc_test: m=%d MCS=%2d 4-ant freq-sel multipath -> failed=%d passes=%u\n", m, mcs, fail, passes);
            CHECK(fail == 0);
        }
    }

    /* 2. Co-channel strong interferer (+12 dB above signal!) at 20 MHz MCS 8:
     *    Compare pure MRC (irc_en=0) vs 4x4 MMSE-IRC (irc_en=1)! */
    CHECK(ar8030_burst_tables_make(&bt, 4) == 0);
    int len = burst_test_air(&bt, 8, 0, 0, 777u, air, sent);
    double sum = 0.0;
    for (int i = LEAD; i < LEAD + 27 * bt.symbol; i++) sum += air[i].re * air[i].re + air[i].im * air[i].im;
    double scale = 120.0 / sqrt(sum / (27.0 * bt.symbol));
    double th_noise = 120.0 * pow(10.0, -16.0 / 20.0) * sqrt((double)bt.fft / bt.tones / 2.0);
    double int_amp  = 120.0 * pow(10.0, +12.0 / 20.0); /* +12 dB stronger than desired signal! */
    const double ir_s[4] = { 1.0,  0.0, -1.0,  0.0 };
    const double ii_s[4] = { 0.0,  1.0,  0.0, -1.0 };
    const double sr_s[4] = { 1.0,  0.7,  0.3, -0.5 };
    const double si_s[4] = { 0.0, -0.5,  0.8,  0.6 };

    for (int i = 0; i < len; i++) {
        double jr = nrand() * 0.70710678 * int_amp;
        double ji = nrand() * 0.70710678 * int_amp;
        for (int a = 0; a < 4; a++) {
            double s_r = (air[i].re * sr_s[a] - air[i].im * si_s[a]) * scale;
            double s_i = (air[i].re * si_s[a] + air[i].im * sr_s[a]) * scale;
            double j_r = jr * ir_s[a] - ji * ii_s[a];
            double j_i = jr * ii_s[a] + ji * ir_s[a];
            double rr = s_r + j_r + th_noise * nrand();
            double rq = s_i + j_i + th_noise * nrand();
            x[a][i].i = (int16_t)lround(fmax(-2048.0, fmin(2047.0, rr)));
            x[a][i].q = (int16_t)lround(fmax(-2048.0, fmin(2047.0, rq)));
        }
    }
    fpvos_comb_cov quiet;
    measure_quiet(x, 256, &quiet);
    uint32_t pass_mrc = 0u, pass_irc = 0u, irc_on = 0u;
    int fail_mrc = decode_burst_per_tone(&bt, x, &quiet, 4u, 0u, 0, 0, 500.0, &pass_mrc, NULL);
    int fail_irc = decode_burst_per_tone(&bt, x, &quiet, 4u, 0u, 1, 0, 500.0, &pass_irc, &irc_on);
    printf("cp_mrc_test: 20 MHz MCS 8 +12 dB jammer -> MRC failed=%d (passes=%u), MMSE-IRC failed=%d (passes=%u, active=%u)\n",
           fail_mrc, pass_mrc, fail_irc, pass_irc, irc_on);
    CHECK(irc_on == 1u);
    CHECK(fail_mrc > 0);
    CHECK(fail_irc == 0);
}

/* The tones behind the last anchor go on turning as those before it do: 1.4 degrees a tone and more */
static void test_weights_end(void) {
    static uint32_t w[1728];
    for (int stp = 8; stp <= 16; stp += 8) {
        const int n = stp == 8 ? 864 : 1728;
        const double a = 2.0 * PI_D * 8.0 / (stp == 8 ? 1024.0 : 2048.0);
        for (int k = 0; k < n; k++) w[k] = k % stp ? 0u : fpvos_cp_pack((int16_t)lrint(12000.0 * cos(a * k)), (int16_t)lrint(12000.0 * sin(a * k)));
        fpvos_cp_weights_end(w, (uint32_t)n, (uint32_t)stp);
        double worst = 0.0;
        for (int k = n - stp; k < n; k++) {
            const fpvos_cp_ci16 v = fpvos_cp_half_word(w[k]);
            worst = fmax(worst, hypot(v.i - 12000.0 * cos(a * k), v.q - 12000.0 * sin(a * k)) / 12000.0);
        }
        printf("weights behind the last anchor, step %d: off by %.1f %% at most\n", stp, 100.0 * worst);
        CHECK(worst < 0.03); /* the same between any two anchors; along a line: 0.13; held: 0.36 */
    }
}

/* So does the channel at the band's ends, where the average has one neighbour only */
static void test_smooth_ends(void) {
    static fpvos_cp_ci16 x[1728], y[1728];
    for (int stp = 8; stp <= 16; stp += 8) {
        const int n = stp == 8 ? 864 : 1728;
        const double a = 2.0 * PI_D * 8.0 / (stp == 8 ? 1024.0 : 2048.0);
        for (int k = 0; k < n; k++) x[k].i = (int16_t)lrint(8000.0 * cos(a * k)), x[k].q = (int16_t)lrint(8000.0 * sin(a * k));
        fpvos_cp_smooth3_active_step(x, y, (uint32_t)n, (uint32_t)stp, 0);
        double worst = 0.0;
        for (int k = 0; k < n; k += stp) { /* above the middle it is the next tone's */
            const double at = a * (k + (k >= n / 2)), turn = atan2(y[k].q * cos(at) - y[k].i * sin(at), y[k].i * cos(at) + y[k].q * sin(at));
            worst = fmax(worst, fabs(turn) * 180.0 / PI_D);
        }
        printf("the channel at the anchors, step %d: turned by %.1f degrees at most\n", stp, worst);
        CHECK(worst < 1.5); /* the inner neighbour taken twice: 11 */
    }
}

/* What this comes to: a clean signal at MCS 10 needs hardly a pass, and took one for nearly every pair */
static void test_clean_mcs10(void) {
    static ar8030_burst_tables bt;
    static ar8030_cf air[LEN];
    static uint8_t sent[2 * WORDS][L];
    static ar8030_ci16 x[4][LEN];
    CHECK(ar8030_burst_tables_make(&bt, 4) == 0);
    uint32_t all = 0u;
    for (uint32_t b = 0u; b < 4u; b++) {
        const int len = burst_test_air(&bt, 10, 0, 0, 900u + b, air, sent);
        double sum = 0.0;
        for (int i = LEAD; i < LEAD + 27 * bt.symbol; i++) sum += air[i].re * air[i].re + air[i].im * air[i].im;
        const double size = 260.0 / sqrt(sum / (27.0 * bt.symbol)), noise = 260.0 * pow(10.0, -32.0 / 20.0) * sqrt((double)bt.fft / bt.tones / 2.0);
        for (int a = 0; a < 4; a++) for (int i = 0; i < len; i++) {
            const double c = cos(1.7 * a + b), s = sin(1.7 * a + b);
            x[a][i].i = (int16_t)lround(fmax(-2048.0, fmin(2047.0, (air[i].re * c - air[i].im * s) * size + noise * nrand())));
            x[a][i].q = (int16_t)lround(fmax(-2048.0, fmin(2047.0, (air[i].re * s + air[i].im * c) * size + noise * nrand())));
        }
        fpvos_comb_cov quiet;
        measure_quiet(x, 256, &quiet);
        uint32_t passes = 0u;
        CHECK(decode_burst_per_tone(&bt, x, &quiet, 4u, 0u, 1, 1, 300.0, &passes, NULL) == 0);
        all += passes;
    }
    printf("cp_mrc_test: MCS 10, clean: %u passes in 4 bursts\n", all);
    CHECK(all <= 8u);
}

/* Regression test: timing offsets inside the CP (+8..+20, -24 samples) create a linear phase
 * slope across tones (2.0..3.7 deg/tone). Smoothing over +-2 active tones + exact anchor
 * alignment + arc-boosted interpolation must keep MCS 10 near 0 passes (was 27..144/fail). */
static void test_timing_offset_mcs10(void) {
    static ar8030_burst_tables bt;
    static ar8030_cf air[LEN];
    static uint8_t sent[2 * WORDS][L];
    static ar8030_ci16 x[4][LEN];
    CHECK(ar8030_burst_tables_make(&bt, 4) == 0);
    const int len = burst_test_air(&bt, 10, 0, 0, 942u, air, sent);
    double sum = 0.0;
    for (int i = LEAD; i < LEAD + 27 * bt.symbol; i++) sum += air[i].re * air[i].re + air[i].im * air[i].im;
    const double scale = 450.0 / sqrt(sum / (27.0 * bt.symbol));
    const double noise = 450.0 * pow(10.0, -45.0 / 20.0) * sqrt((double)bt.fft / bt.tones / 2.0);
    const double ant_gain[4] = { 0.85, 0.40, 1.00, 0.90 };
    const double ant_ph[4]   = { 0.0, 1.3, -2.1, 0.7 };
    const int shifts[5] = { -24, 8, 12, 16, 20 };
    for (int si = 0; si < 5; si++) {
        const int shift = shifts[si];
        for (int a = 0; a < 4; a++) {
            const double c = cos(ant_ph[a]), s = sin(ant_ph[a]);
            for (int i = 0; i < len; i++) {
                const int j = i + shift;
                const double sr = (j >= 0 && j < len) ? air[j].re * scale * ant_gain[a] : 0.0;
                const double si_v = (j >= 0 && j < len) ? air[j].im * scale * ant_gain[a] : 0.0;
                x[a][i].i = (int16_t)lround(fmax(-2048.0, fmin(2047.0, sr * c - si_v * s + noise * nrand())));
                x[a][i].q = (int16_t)lround(fmax(-2048.0, fmin(2047.0, sr * s + si_v * c + noise * nrand())));
            }
        }
        fpvos_comb_cov quiet;
        measure_quiet(x, 256, &quiet);
        uint32_t passes = 0u;
        const int fail = decode_burst_per_tone(&bt, x, &quiet, 4u, 0u, 1, 1, 450.0, &passes, NULL);
        printf("cp_mrc_test: MCS 10 timing=%+3d -> failed=%d passes=%u\n", shift, fail, passes);
        CHECK(fail == 0 && passes <= 8u);
    }
}

int main(void) {
    test_weights_end();
    test_smooth_ends();
    test_clean_mcs10();
    test_timing_offset_mcs10();
    test_tables_match();
    test_precision_matrix();
    test_end_to_end_multipath_and_irc();
    printf("cp_mrc_test: %d hops read, %d headers with either hint\n", g_hops, g_hints);
    CHECK(g_hints > 0);
    if (g_fail) {
        fprintf(stderr, "fpvos_cp_mrc_test: %d failure(s)\n", g_fail);
        return 1;
    }
    printf("fpvos_cp_mrc_test: OK\n");
    return 0;
}
