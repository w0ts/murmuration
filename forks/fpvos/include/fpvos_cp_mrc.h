/*
 * Parts of this file are derived from fpvDROID (https://github.com/apoorv1in/fpvDROID): the places and signs of
 * the pilots, from native/ar8030/phy.cpp.
 * Copyright (C) 2026 apoorv1in and the fpvDROID contributors.
 * Those parts are free software under the GNU General Public License, version 2 or (at your option) any later
 * version, and come WITHOUT ANY WARRANTY. This mod uses them under version 3; see LICENSES/GPL-3.0-only.txt.
 * Changed for this mod since 2026-12-25.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later AND GPL-2.0-or-later
 */
/*
 * fpvos_cp_mrc.h — Per-subcarrier 4-antenna MRC + regularized 4x4 MMSE-IRC weight engine
 *                  and lock-free AP <-> CP (624 MHz Cortex-M7) shared-memory protocol.
 *
 * Pure freestanding C (no libc; uses single-precision float with hardware FPv5-SP on CP
 * and compiles identically on host C11 for unit tests and fade benchmarks).
 *
 * Signal & scaling contract (exact 1:1 match with service/ar8030_burst.c):
 *   - For each antenna a in 0..ants-1, the CEVA-XC DSP produces FFT tone bins Y_a[k]
 *     (shifted by a single burst-wide `up` determined from symbol 0 across active chains).
 *   - Header symbols 0..2 are scaled by LEAD (|LEAD| = 0.5) and smoothed over 11 tones
 *     with raised-cosine weights (sum = 2.0) -> per-antenna channel H_a[k].
 *   - Pre-burst quiet-gap 4x4 covariance R_nn (from OP_MEASURE) + clipping exclusion mask
 *     form the regularized spatial precision matrix Q = (R_nn + lambda * I)^-1 (MMSE-IRC)
 *     or diagonal inverse-noise Q = diag(1 / sigma_a^2) (pure MRC).
 *   - Per-subcarrier weights: W_a[k] = round(beta * (Q * h_k)_a) in Q15 int16.
 *   - CEVA-XC OP_MRC4_COMBINE computes:
 *       Z[k] = sum_a ((Y_a[k] * conj(W_a[k])) >> 15)
 *   - Effective matched-filter power:
 *       power[k] = sum_a ((H_a[k].i * W_a[k].i + H_a[k].q * W_a[k].q) >> 15) >= 0
 *   - Because E[Z[k] | s_k] = (1/c_h) * power[k] * s_k and Var(noise in Z[k]) = (beta/c_h^2) * power[k],
 *     Z[k] is ALREADY the exact SNR-weighted matched-filter equalized spectrum matching
 *     ar8030_burst.c's post-channel-multiply stage (for ants==1, Q=1, beta=1 it is bit-identical).
 *   - During data symbols d=0..23, per-antenna scattered pilots (4 x 24*m bins/sym) update
 *     each antenna's H_a[k] independently and refresh W[a][k] + power[k] asynchronously on CP.
 */
#ifndef FPVOS_CP_MRC_H
#define FPVOS_CP_MRC_H

#include <stddef.h>
#include <stdint.h>

#include "fpvos_burst.h"
#include "fpvos_combine.h"
#include "fpvos_hop.h"

#define FPVOS_CP_MRC_MAGIC        0x4d435046u /* 'FPCM' */
#define FPVOS_CP_MRC_VERSION      1u
#define FPVOS_CP_CLK_MHZ          624u        /* 1248 MHz / 2 via PMU 0x40004114 (stock cp_bllk 0xb8cc) */
#define FPVOS_CP_MRC_MAX_ANTS     4u
#define FPVOS_CP_MRC_MAX_TONES    (4u * FPVOS_BURST_TONES)  /* 1728 */
#define FPVOS_CP_MRC_MAX_PILOTS   (4u * FPVOS_BURST_PILOTS) /* 96 */

/* Uncached AP <-> CP control block in CP DTCM (624 MHz Cortex-M7 CP has 440 KiB DTCM). */
#define FPVOS_CP_CTRL_LOCAL       0x20000100u
#define FPVOS_CP_CTRL_GLOBAL      0x70200100u

/* CP request bitmask (written by AP before incrementing req_seq). */
#define FPVOS_CP_REQ_RESET        (1u << 0) /* reset state for new width/session */
#define FPVOS_CP_REQ_HEADER       (1u << 1) /* estimate H[a][k] from Y_head[3][4][tones] + build W_BUF */
#define FPVOS_CP_REQ_PILOTS       (1u << 2) /* update H[a][k] from data symbol d's 4-ant pilots + refresh W_BUF */

/* Mode flags in req_flags[31:16]. */
#define FPVOS_CP_F_IRC            (1u << 16) /* enable 4x4 regularized MMSE-IRC (else diagonal inverse-noise MRC) */
#define FPVOS_CP_F_FOLLOW         (1u << 17) /* enable per-antenna scattered-pilot channel tracking */
#define FPVOS_CP_F_NEED_HALF      (1u << 18) /* populate said[1] half-symbol check tones (first burst after width switch) */
#define FPVOS_CP_F_NEED_SAYS      (1u << 19) /* populate said[1] width-change says tones (width switch pending) */
#define FPVOS_CP_F_SKIP_SWAY      (1u << 20) /* skip said[0..2] 96-tone sway bins (sway disabled) */
#define FPVOS_CP_F_HOP_LATER      (1u << 21) /* of a hop's message only the command, the rest once the header is acknowledged: `said_seq` */

/* Bitmask of optional `said_out` tone sets computed by fpvos_cp_mrc_header_ex(). */
#define FPVOS_CP_SAID_SWAY        (1u << 0)
#define FPVOS_CP_SAID_HALF        (1u << 1)
#define FPVOS_CP_SAID_SAYS        (1u << 2)
#define FPVOS_CP_SAID_HOP         (1u << 3) /* said[1]: the control message's command, and all of it if that is a hop */
#define FPVOS_CP_SAID_HOP_LATER   (1u << 4) /* with it: the command only, fpvos_cp_said_hop() does the rest */
#define FPVOS_CP_SAID_ALL         (FPVOS_CP_SAID_SWAY | FPVOS_CP_SAID_HALF | FPVOS_CP_SAID_SAYS | FPVOS_CP_SAID_HOP)

/* Complex int16 matching ar8030_ci16 / CEVA-XC Q15 packing {int16 i, int16 q}. */
typedef struct {
    int16_t i;
    int16_t q;
} fpvos_cp_ci16;

/* Header mark descriptor (mirrors ar8030_burst_tables.mark). */
typedef struct {
    uint16_t at;
    uint8_t  positive;
    uint8_t  pad;
} fpvos_cp_mark;

/*
 * Lock-free AP <-> CP control mailbox in uncached CP DTCM (0x20000100 local / 0x70200100 global).
 * Strict single-writer per field: CP writes magic/ready/ack_seq/w_gen/w_slot/out_*;
 * AP writes req_* only when req_seq == ack_seq.
 */
struct fpvos_cp_ctrl {
    volatile uint32_t magic;            /* +0x00: FPVOS_CP_MRC_MAGIC */
    volatile uint32_t version;          /* +0x04: FPVOS_CP_MRC_VERSION */
    volatile uint32_t ready;            /* +0x08: 1 once CP main loop is ready */
    volatile uint32_t heartbeat;        /* +0x0c: incremented in CP main loop */
    volatile uint32_t req_seq;          /* +0x10: AP increments after filling req_* */
    volatile uint32_t ack_seq;          /* +0x14: CP sets = req_seq after finishing job */
    volatile uint32_t w_gen;            /* +0x18: CP increments after cleaning W_BUF[w_slot] */
    volatile uint32_t w_slot;           /* +0x1c: 0 or 1: active W_BUF slot for CEVA-XC */

    /* CP timing & health counters (624 MHz DWT cycles) */
    volatile uint32_t header_cnt;       /* +0x20 */
    volatile uint32_t pilot_cnt;        /* +0x24 */
    volatile uint32_t last_header_cyc;  /* +0x28 */
    volatile uint32_t max_header_cyc;   /* +0x2c */
    volatile uint32_t last_pilot_cyc;   /* +0x30 */
    volatile uint32_t irc_used_cnt;     /* +0x34: bursts where off-diag IRC was active */
    volatile uint32_t fault_cfsr;       /* +0x38 */
    volatile uint32_t fault_hfsr;       /* +0x3c */

    /* AP -> CP request arguments */
    uint32_t req_flags;                 /* +0x40: FPVOS_CP_REQ_* | FPVOS_CP_F_* */
    uint32_t req_m;                     /* +0x44: 2 (10 MHz) or 4 (20/40 MHz) */
    uint32_t req_ants;                  /* +0x48: 1, 2, or 4 */
    uint32_t req_sym_d;                 /* +0x4c: data symbol index 0..23 for REQ_PILOTS */
    uint32_t req_signs_hint;            /* +0x50: last good sym0 sign table (0 or 1) */
    uint32_t req_clip_mask;             /* +0x54: bit a = antenna a clipped -> exclude */
    uint32_t req_air_id;                /* +0x58: air unit XOR id for sym0 table */
    uint32_t req_y_head_addr;           /* +0x5c: SHARERAM addr of Y_head[3][4][tones] */
    uint32_t req_pilot_addr;            /* +0x60: SHARERAM addr of Y_pilots[4][24*m] */
    uint32_t req_w_buf_addr[2];         /* +0x64..+0x6b: SHARERAM addr of W_BUF[0..1] */
    uint32_t req_said_addr;             /* +0x6c: SHARERAM addr for output said[3][tones] (0=skip) */
    uint32_t req_rates_mask;            /* +0x70: bitmask of allowed rates (0x7f) */
    uint32_t req_lead[3];               /* +0x74..+0x7f: packed Q15 header phase LEAD[0..2] */
    fpvos_comb_cov req_quiet;           /* +0x80: pre-burst 4x4 quiet covariance R_nn */

    /* CP -> AP burst header results (mirrors FPVOS_BURST_AT_NUM fields) */
    int32_t  out_signs;                 /* chosen sym0 table (0 or 1) */
    int32_t  out_slope[2];              /* tone-to-tone phase slope sum */
    int32_t  out_power_sum;             /* sum of effective power[0..tones-1] */
    int32_t  out_along;                 /* sym0 coherence real sum */
    int32_t  out_all;                   /* sym0 coherence L1 sum */
    int32_t  out_rate;                  /* detected rate 1..7 */
    int32_t  out_less;                  /* soft-value border scale factor */
    int32_t  out_shift;                 /* soft-value shift */
    int32_t  out_due;                   /* expected pilot sum / (16 * m) */
    uint32_t out_share_q8[4];           /* per-antenna average combining share (sum ~256) */
    uint32_t out_irc_active;            /* 1 if 4x4 MMSE-IRC off-diag whitening was active */
    volatile uint32_t said_seq;         /* FPVOS_CP_F_HOP_LATER: the header whose hop message is in said[1] in full */
};

/*
 * SHARERAM W_BUF slot layout (64-byte aligned, written by CP + dcache_clean, read by CEVA-XC DDMA_IN):
 *   +0x0000: W[0][tones]      (4 * tones bytes; 6,912 B for m=4, stride 7,168 B = 0x1C00)
 *   +0x1C00: W[1][tones]
 *   +0x3800: W[2][tones]
 *   +0x5400: W[3][tones]
 *   +0x7000: power_dup[tones] (4 * tones bytes: each tone's int16 power duplicated in lo & hi 16b,
 *                              matching CEVA-XC DMEM POWER layout directly with zero DSP unpack!)
 *   Total per slot: 0x8C00 = 35,840 B (rounded to 0x9000 = 36 KiB; 2 slots = 72 KiB in 0x731a4000..0x731b5fff).
 */
#define FPVOS_CP_W_ANT_STRIDE     0x1c00u /* 7,168 B >= 4 * 1,728 = 6,912 B, 64B aligned */
#define FPVOS_CP_W_POWER_OFF      (4u * FPVOS_CP_W_ANT_STRIDE) /* 0x7000 */
#define FPVOS_CP_W_SLOT_BYTES     0x9000u /* 36 KiB per double-buffer slot */

/* Private CP DTCM working state (~92 KiB; CP has 440 KiB DTCM). */
struct fpvos_cp_mrc_state {
    uint32_t m;
    uint32_t tones;
    uint32_t n_pilots;
    uint32_t ants;
    uint32_t signs;
    uint32_t sure;                      /* the last header was the air unit's, by these signs */
    uint32_t air_id;
    uint32_t valid_tables;
    uint32_t cur_slot;
    uint32_t irc_active;
    uint32_t excl_mask;

    /* Regularized 4x4 spatial inverse Q = (R_nn + lambda*I)^-1 (Hermitian: Q[i][j] = conj(Q[j][i])). */
    float    q_re[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_ANTS];
    float    q_im[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_ANTS];
    float    q_max;                     /* max |Q_ij| */
    float    beta;                      /* burst-wide real positive weight scale */
    int32_t  q_q12_re[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_ANTS]; /* Q normalized to [-4096, 4096] */
    int32_t  q_q12_im[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_ANTS];
    uint32_t q_q12_conj[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_ANTS]; /* packed {re, -im} for SMLAD/SMLSDX */
    int32_t  bq_re[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_ANTS];    /* beta * Q * 2^bq_shift in [-4096, 4096] */
    int32_t  bq_im[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_ANTS];
    uint32_t bq_conj[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_ANTS];  /* packed {re, -im} for SMLAD/SMLSDX */
    int32_t  bq_shift;                  /* right-shift to recover Q15 W_a[k] from bq * H */
    int32_t  due;                       /* expected pilot sum / (16 * m) */

    /* Per-antenna, per-subcarrier complex channel estimate H_a[k] (matching ar8030_burst.c scale). */
    fpvos_cp_ci16 h[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_TONES];

    /* Cached burst geometry tables (regenerated only when m or air_id changes). */
    int8_t   sym0[2][FPVOS_CP_MRC_MAX_TONES];
    uint16_t pilots[24][FPVOS_CP_MRC_MAX_PILOTS];
    int8_t   pilot_signs[24][FPVOS_CP_MRC_MAX_PILOTS];
    uint32_t n_marks;
    fpvos_cp_mark marks[56];

    /* Scratch buffers kept in CP DTCM .bss (440 KiB) so stack usage stays < 2 KiB and
     * all 1,728-tone inner loops run at 0-wait-state DTCM speed with zero SHARERAM thrashing. */
    fpvos_cp_ci16 w_local[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_TONES];
    fpvos_cp_ci16 scratch_head[3][FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_TONES];
    fpvos_cp_ci16 scratch_first[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_TONES];
    fpvos_cp_ci16 scratch_h0[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_TONES];
    fpvos_cp_ci16 scratch_sum[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_TONES];
    fpvos_cp_ci16 scratch_said[3][FPVOS_CP_MRC_MAX_TONES];
};

/* ---- Freestanding scalar & ARMv7E-M SIMD DSP helpers ---- */

static inline uint32_t fpvos_cp_pack(int16_t lo, int16_t hi) {
    return ((uint32_t)(uint16_t)lo) | ((uint32_t)(uint16_t)hi << 16);
}

static inline uint32_t fpvos_cp_ci_u(fpvos_cp_ci16 c) {
    return fpvos_cp_pack(c.i, c.q);
}

static inline fpvos_cp_ci16 fpvos_cp_half_word(uint32_t w) {
    fpvos_cp_ci16 c;
    c.i = (int16_t)(w & 0xffffu);
    c.q = (int16_t)(w >> 16);
    return c;
}

#if defined(__arm__) && defined(__ARM_FEATURE_DSP)
static inline int16_t fpvos_cp_sat16(int32_t v) {
    int32_t r;
    __asm__("ssat %0, #16, %1" : "=r"(r) : "r"(v));
    return (int16_t)r;
}
static inline int32_t fpvos_cp_smuad(uint32_t a, uint32_t b) {
    int32_t r;
    __asm__("smuad %0, %1, %2" : "=r"(r) : "r"(a), "r"(b));
    return r;
}
static inline int32_t fpvos_cp_smlad(uint32_t a, uint32_t b, int32_t acc) {
    int32_t r;
    __asm__("smlad %0, %1, %2, %3" : "=r"(r) : "r"(a), "r"(b), "r"(acc));
    return r;
}
static inline int32_t fpvos_cp_smusdx(uint32_t a, uint32_t b) {
    int32_t r;
    __asm__("smusdx %0, %1, %2" : "=r"(r) : "r"(a), "r"(b));
    return r;
}
static inline int32_t fpvos_cp_smlsdx(uint32_t a, uint32_t b, int32_t acc) {
    int32_t r;
    __asm__("smlsdx %0, %1, %2, %3" : "=r"(r) : "r"(a), "r"(b), "r"(acc));
    return r;
}
static inline uint32_t fpvos_cp_pkhbt(int32_t lo, int32_t hi) {
    uint32_t r;
    __asm__("pkhbt %0, %1, %2, lsl #16" : "=r"(r) : "r"(lo), "r"(hi));
    return r;
}
static inline uint32_t fpvos_cp_qadd16(uint32_t a, uint32_t b) {
    uint32_t r;
    __asm__("qadd16 %0, %1, %2" : "=r"(r) : "r"(a), "r"(b));
    return r;
}
static inline uint32_t fpvos_cp_qsub16(uint32_t a, uint32_t b) {
    uint32_t r;
    __asm__("qsub16 %0, %1, %2" : "=r"(r) : "r"(a), "r"(b));
    return r;
}
static inline uint32_t fpvos_cp_shadd16(uint32_t a, uint32_t b) {
    uint32_t r;
    __asm__("shadd16 %0, %1, %2" : "=r"(r) : "r"(a), "r"(b));
    return r;
}
#else
static inline int16_t fpvos_cp_sat16(int32_t v) {
    if (v > 32767) return 32767;
    if (v < -32768) return -32768;
    return (int16_t)v;
}
static inline int32_t fpvos_cp_smuad(uint32_t a, uint32_t b) {
    int32_t ai = (int16_t)(a & 0xffffu), aq = (int16_t)(a >> 16);
    int32_t bi = (int16_t)(b & 0xffffu), bq = (int16_t)(b >> 16);
    return ai * bi + aq * bq;
}
static inline int32_t fpvos_cp_smlad(uint32_t a, uint32_t b, int32_t acc) {
    return acc + fpvos_cp_smuad(a, b);
}
static inline int32_t fpvos_cp_smusdx(uint32_t a, uint32_t b) {
    int32_t ai = (int16_t)(a & 0xffffu), aq = (int16_t)(a >> 16);
    int32_t bi = (int16_t)(b & 0xffffu), bq = (int16_t)(b >> 16);
    return ai * bq - aq * bi;
}
static inline int32_t fpvos_cp_smlsdx(uint32_t a, uint32_t b, int32_t acc) {
    return acc + fpvos_cp_smusdx(a, b);
}
static inline uint32_t fpvos_cp_pkhbt(int32_t lo, int32_t hi) {
    return ((uint32_t)(uint16_t)lo) | ((uint32_t)(uint16_t)hi << 16);
}
static inline uint32_t fpvos_cp_qadd16(uint32_t a, uint32_t b) {
    int32_t ri = (int16_t)(a & 0xffffu) + (int16_t)(b & 0xffffu);
    int32_t rq = (int16_t)(a >> 16) + (int16_t)(b >> 16);
    return fpvos_cp_pack(fpvos_cp_sat16(ri), fpvos_cp_sat16(rq));
}
static inline uint32_t fpvos_cp_qsub16(uint32_t a, uint32_t b) {
    int32_t ri = (int16_t)(a & 0xffffu) - (int16_t)(b & 0xffffu);
    int32_t rq = (int16_t)(a >> 16) - (int16_t)(b >> 16);
    return fpvos_cp_pack(fpvos_cp_sat16(ri), fpvos_cp_sat16(rq));
}
static inline uint32_t fpvos_cp_shadd16(uint32_t a, uint32_t b) {
    int32_t ri = ((int32_t)(int16_t)(a & 0xffffu) + (int32_t)(int16_t)(b & 0xffffu)) >> 1;
    int32_t rq = ((int32_t)(int16_t)(a >> 16) + (int32_t)(int16_t)(b >> 16)) >> 1;
    return fpvos_cp_pack((int16_t)ri, (int16_t)rq);
}
#endif

/* Packed complex conjugate multiply: (a * conj(b)) >> 15 in 5 cycles on Cortex-M7. */
static inline uint32_t fpvos_cp_mulc16_u(uint32_t a, uint32_t b) {
    const int32_t re = fpvos_cp_smuad(a, b) >> 15;
    const int32_t im = fpvos_cp_smusdx(b, a) >> 15;
    return fpvos_cp_pkhbt(re, im);
}

static inline fpvos_cp_ci16 fpvos_cp_mulc16(fpvos_cp_ci16 a, fpvos_cp_ci16 b) {
    return fpvos_cp_half_word(fpvos_cp_mulc16_u(fpvos_cp_ci_u(a), fpvos_cp_ci_u(b)));
}

static inline float fpvos_cp_fabsf(float x) { return x < 0.0f ? -x : x; }

static inline float fpvos_cp_sqrtf(float x) {
    if (x <= 0.0f) return 0.0f;
#if defined(__arm__) && defined(__ARM_FP) && (__ARM_FP & 0x4)
    float r;
    __asm__("vsqrt.f32 %0, %1" : "=t"(r) : "t"(x));
    return r;
#else
    /* Fast IEEE-754 seed + 3 Newton-Raphson iterations (~24-bit precision, zero libm). */
    union { float f; uint32_t u; } u = { x };
    u.u = 0x1fbd1df5u + (u.u >> 1);
    float y = u.f;
    y = 0.5f * (y + x / y);
    y = 0.5f * (y + x / y);
    y = 0.5f * (y + x / y);
    return y;
#endif
}

static inline int16_t fpvos_cp_round_i16(float x) {
    int32_t v = (int32_t)(x >= 0.0f ? (x + 0.5f) : (x - 0.5f));
    return fpvos_cp_sat16(v);
}

/* ---- Wide-link pilot & rate-mark table generators (freestanding, mirrors ar8030_rx_wide.c) ---- */

static inline void fpvos_cp_mrc_init_tables(struct fpvos_cp_mrc_state *st, uint32_t m, uint32_t air_id,
                                            const fpvos_cp_mark *marks, uint32_t n_marks) {
    if (m != 1u && m != 2u && m != 4u) return;
    st->m = m;
    st->tones = m * FPVOS_BURST_TONES;
    st->n_pilots = m * FPVOS_BURST_PILOTS;
    st->air_id = air_id & 0xffu;

    /* Symbol 0 reference signs (both paired air_id and unpaired id=0). */
    uint8_t u[FPVOS_BURST_PERIOD], v[FPVOS_BURST_PERIOD];
    fpvos_burst_seq(u, v);
    for (uint32_t w = 0u; w < 2u; w++) {
        int id = (w == 0u) ? (int)(air_id & 0xffu) : 0;
        for (uint32_t i = 0u; i < st->tones; i++) {
            st->sym0[w][i] = (int8_t)fpvos_burst_sym0(u, v, (int)m, id, (int)i);
        }
    }

    /* Pilot positions & signs (exact match to ar8030_tones_wide / ar8030_burst_tables_make). */
    uint8_t aseq[FPVOS_BURST_PERIOD];
    static const uint8_t k_ainit[11] = { 0, 1, 0, 1, 1, 0, 1, 1, 1, 1, 0 };
    for (uint32_t i = 0u; i < 11u; i++) aseq[i] = k_ainit[i];
    for (uint32_t i = 11u; i < FPVOS_BURST_PERIOD; i++) {
        aseq[i] = aseq[i - 2u] ^ aseq[i - 3u] ^ aseq[i - 10u] ^ aseq[i - 11u];
    }

    const int mid = (int)(216u * m + 1u);
    const int p_start = (m >= 4u) ? 0 : (m == 2u ? 96 : 144);
    for (int s = 0; s < 24; s++) {
        const int j = s + 2, p = j / 2, even = (j % 2 == 0);
        const int phi = even ? (1903 + 1364 * p / 3) : (1903 + 1364 * (p - 1) / 3 - (p % 3 == 1));
        const int parity = even ? (p % 3 != 2) : (p % 3 == 2);
        int idx_m = 0, np = 0;
        for (int t = 1 - mid; t < mid; t++) {
            if (t == 0) continue;
            if ((t + 864) % 9 == (8 + 3 * p) % 9) {
                if ((t + 864) % 2 == parity && (uint32_t)np < st->n_pilots) {
                    int raw = t + mid; /* 1..2*mid-1, skipping mid */
                    int row_i = (m > 1u) ? (raw - 1 - (raw > mid ? 1 : 0)) : (raw - (raw > mid ? 1 : 0));
                    st->pilots[s][np] = (uint16_t)row_i;
                    st->pilot_signs[s][np] = aseq[(phi + p_start + idx_m) % FPVOS_BURST_PERIOD] ? 1 : -1;
                    np++;
                }
                idx_m++;
            }
        }
    }

    if (marks && n_marks <= 56u) {
        st->n_marks = n_marks;
        for (uint32_t i = 0u; i < n_marks; i++) st->marks[i] = marks[i];
    }
    st->valid_tables = 1u;
}

/* Built-in wide-link initializer (m = 2 for 10 MHz, m = 4 for 20/40 MHz) using exact ar8030_rx_wide.c marks. */
static inline void fpvos_cp_mrc_init_wide(struct fpvos_cp_mrc_state *st, uint32_t m, uint32_t air_id) {
    static const struct { int16_t tone; uint8_t pos; } k_marks_10m[27] = {
        { -391, 117 }, { -371, 10 }, { -349, 10 }, { -243, 117 }, { -184, 64 }, { -158, 117 }, { -155, 51 },
        { -112, 32 }, { -84, 60 }, { -60, 117 }, { 59, 76 }, { 73, 32 }, { 85, 60 }, { 164, 10 }, { 172, 60 },
        { 210, 10 }, { 284, 63 }, { 289, 117 }, { 299, 60 }, { 300, 76 }, { 309, 95 }, { 335, 76 }, { 355, 117 },
        { 363, 63 }, { 369, 64 }, { 381, 10 }, { 400, 32 },
    };
    static const struct { int16_t tone; uint8_t pos; } k_marks_20m[56] = {
        { 16, 10 }, { 42, 51 }, { 55, 117 }, { 57, 117 }, { 63, 76 }, { 84, 51 }, { 117, 10 }, { 119, 10 },
        { 132, 117 }, { 172, 117 }, { 189, 10 }, { 190, 51 }, { 248, 32 }, { 254, 117 }, { 264, 32 }, { 275, 76 },
        { 282, 67 }, { 317, 10 }, { 318, 95 }, { 321, 67 }, { 343, 117 }, { 382, 63 }, { 464, 60 }, { 474, 51 },
        { 475, 10 }, { 484, 117 }, { 505, 67 }, { 536, 10 }, { 556, 63 }, { 561, 63 }, { 565, 10 }, { 581, 10 },
        { 600, 63 }, { 605, 32 }, { 614, 64 }, { 618, 10 }, { 626, 10 }, { 637, 117 }, { 640, 63 }, { 641, 117 },
        { 652, 10 }, { 685, 64 }, { 688, 10 }, { 693, 95 }, { 697, 67 }, { 698, 32 }, { 708, 95 }, { 711, 10 },
        { 741, 60 }, { 787, 76 }, { 794, 67 }, { 813, 51 }, { 819, 117 }, { 828, 64 }, { 832, 67 }, { 841, 95 },
    };
    fpvos_cp_mark mk[56];
    uint32_t nm = 0u;
    if (m == 2u) {
        nm = 27u;
        for (uint32_t i = 0u; i < nm; i++) {
            int32_t t = k_marks_10m[i].tone;
            mk[i].at = (uint16_t)(t + 432 - (t > 0 ? 1 : 0));
            mk[i].positive = k_marks_10m[i].pos;
            mk[i].pad = 0u;
        }
    } else if (m == 4u) {
        nm = 56u;
        for (uint32_t i = 0u; i < nm; i++) {
            int32_t t = k_marks_20m[i].tone;
            mk[i].at = (uint16_t)(t + 864 - (t > 0 ? 1 : 0));
            mk[i].positive = k_marks_20m[i].pos;
            mk[i].pad = 0u;
        }
    }
    fpvos_cp_mrc_init_tables(st, m, air_id, mk, nm);
}

/* ---- Exact 4x4 Hermitian Cholesky & Regularized MMSE-IRC Spatial Precision Matrix ---- */

/*
 * Build regularized 4x4 spatial inverse Q = (R_nn + lambda*I)^-1 from pre-burst quiet covariance.
 * - Excludes antennas in `clip_mask` (row/col zeroed in Q -> guaranteed zero weight).
 * - If `irc_en == 0` or off-diagonal correlation is weak (< 0.12), uses clean diagonal inverse-noise
 *   Q = diag(1 / sigma_a^2) (exact inverse-noise MRC).
 * - Otherwise computes exact 4x4 Hermitian Cholesky L L^H = R_reg and solves L L^H Q = I.
 * Returns 1 if full off-diagonal MMSE-IRC is active, 0 if diagonal MRC was used.
 */
static inline uint32_t fpvos_cp_build_precision(const fpvos_comb_cov *quiet, uint32_t ants,
                                                uint32_t clip_mask, int irc_en,
                                                float q_re[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_ANTS],
                                                float q_im[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_ANTS]) {
    if (ants > FPVOS_CP_MRC_MAX_ANTS) ants = FPVOS_CP_MRC_MAX_ANTS;
    for (uint32_t i = 0u; i < FPVOS_CP_MRC_MAX_ANTS; i++) {
        for (uint32_t j = 0u; j < FPVOS_CP_MRC_MAX_ANTS; j++) {
            q_re[i][j] = 0.0f;
            q_im[i][j] = 0.0f;
        }
    }
    if (!quiet || ants == 0u) {
        for (uint32_t i = 0u; i < ants; i++) {
            if (!(clip_mask & (1u << i))) q_re[i][i] = 1.0f;
        }
        return 0u;
    }

    /* Safety guard: never exclude every antenna. */
    uint32_t active_mask = ((1u << ants) - 1u) & ~clip_mask;
    if (active_mask == 0u) active_mask = (1u << ants) - 1u;

    float r_re[4][4], r_im[4][4];
    float max_d = 0.0f;
    for (uint32_t i = 0u; i < 4u; i++) {
        for (uint32_t j = 0u; j < 4u; j++) { r_re[i][j] = 0.0f; r_im[i][j] = 0.0f; }
    }
    for (uint32_t i = 0u; i < ants; i++) {
        if (!(active_mask & (1u << i))) continue;
        float d = (float)(quiet->p[i] > FPVOS_COMB_FLOOR ? quiet->p[i] : FPVOS_COMB_FLOOR);
        r_re[i][i] = d;
        if (d > max_d) max_d = d;
    }
    if (max_d <= 0.0f) {
        for (uint32_t i = 0u; i < ants; i++) {
            if (active_mask & (1u << i)) q_re[i][i] = 1.0f;
        }
        return 0u;
    }

    /* Normalize R_nn by max_d so all entries are O(1). */
    const float inv_max = 1.0f / max_d;
    for (uint32_t i = 0u; i < ants; i++) {
        if (active_mask & (1u << i)) {
            r_re[i][i] *= inv_max;
            if (r_re[i][i] < 0.02f) r_re[i][i] = 0.02f; /* prevent extreme single-chain boost */
        }
    }

    float max_rho2 = 0.0f;
    for (uint32_t i = 0u, k = 0u; i < ants; i++) {
        for (uint32_t j = i + 1u; j < ants; j++, k++) {
            if (!(active_mask & (1u << i)) || !(active_mask & (1u << j))) continue;
            float xr = (float)quiet->x[k][0] * inv_max;
            float xi = (float)quiet->x[k][1] * inv_max;
            /* Clamp cross-term magnitude strictly below Cauchy-Schwarz bound sqrt(r_ii * r_jj). */
            float mag2 = xr * xr + xi * xi;
            float bound2 = r_re[i][i] * r_re[j][j];
            if (bound2 > 1e-12f) {
                float rho2 = mag2 / bound2;
                if (rho2 > max_rho2) max_rho2 = rho2;
                if (rho2 > 0.999f) {
                    float sc = fpvos_cp_sqrtf(0.999f / rho2);
                    xr *= sc;
                    xi *= sc;
                }
            }
            /* Note: fpvos_comb_cov stores x[k] = E[x_i * conj(x_j)] = R_{ij}. */
            r_re[i][j] = xr;  r_im[i][j] = xi;
            r_re[j][i] = xr;  r_im[j][i] = -xi;
        }
    }

    /* If IRC disabled, single antenna, or negligible spatial correlation (rho < 0.12), use diagonal MRC. */
    if (!irc_en || ants < 2u || max_rho2 < 0.0144f) {
        for (uint32_t i = 0u; i < ants; i++) {
            if (active_mask & (1u << i)) q_re[i][i] = 1.0f / r_re[i][i];
        }
        return 0u;
    }

    /* Diagonal loading (regularized MMSE-IRC): R_reg = R_nn + lambda * I.
     * Small loading (0.5% of strongest noise variance) preserves >25 dB interferer nulling
     * while guaranteeing positive-definiteness even under rank-1 interference. */
    const float diag_load = 0.005f;
    for (uint32_t i = 0u; i < ants; i++) {
        if (active_mask & (1u << i)) r_re[i][i] += diag_load;
        else                         r_re[i][i] = 1.0f; /* identity dummy on excluded chain */
    }

    /* Hermitian Cholesky: R_reg = L * L^H (lower triangular L, real positive diagonal). */
    float l_re[4][4], l_im[4][4];
    for (uint32_t i = 0u; i < 4u; i++) {
        for (uint32_t j = 0u; j < 4u; j++) { l_re[i][j] = 0.0f; l_im[i][j] = 0.0f; }
    }
    for (uint32_t i = 0u; i < ants; i++) {
        for (uint32_t j = 0u; j <= i; j++) {
            float sr = r_re[i][j];
            float si = r_im[i][j];
            for (uint32_t p = 0u; p < j; p++) {
                /* -= L[i][p] * conj(L[j][p]) */
                sr -= l_re[i][p] * l_re[j][p] + l_im[i][p] * l_im[j][p];
                si -= l_im[i][p] * l_re[j][p] - l_re[i][p] * l_im[j][p];
            }
            if (i == j) {
                if (sr <= 1e-6f) {
                    /* Numerically singular -> fall back cleanly to diagonal inverse-noise MRC. */
                    for (uint32_t a = 0u; a < ants; a++) {
                        if (active_mask & (1u << a)) q_re[a][a] = 1.0f / r_re[a][a];
                    }
                    return 0u;
                }
                l_re[i][i] = fpvos_cp_sqrtf(sr);
                l_im[i][i] = 0.0f;
            } else {
                float inv_d = 1.0f / l_re[j][j];
                l_re[i][j] = sr * inv_d;
                l_im[i][j] = si * inv_d;
            }
        }
    }

    /* Solve L * L^H * q_col = e_c for each active column c. */
    for (uint32_t c = 0u; c < ants; c++) {
        if (!(active_mask & (1u << c))) continue;
        float yr[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
        float yi[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
        /* Forward solve: L * y = e_c */
        for (uint32_t i = c; i < ants; i++) {
            float sr = (i == c) ? 1.0f : 0.0f;
            float si = 0.0f;
            for (uint32_t p = c; p < i; p++) {
                sr -= l_re[i][p] * yr[p] - l_im[i][p] * yi[p];
                si -= l_re[i][p] * yi[p] + l_im[i][p] * yr[p];
            }
            float inv_d = 1.0f / l_re[i][i];
            yr[i] = sr * inv_d;
            yi[i] = si * inv_d;
        }
        /* Backward solve: L^H * x = y */
        float xr[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
        float xi[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
        for (int i = (int)ants - 1; i >= 0; i--) {
            float sr = yr[i];
            float si = yi[i];
            for (uint32_t p = (uint32_t)i + 1u; p < ants; p++) {
                /* (L^H)[i][p] = conj(L[p][i]) */
                sr -= l_re[p][i] * xr[p] + l_im[p][i] * xi[p];
                si -= l_re[p][i] * xi[p] - l_im[p][i] * xr[p];
            }
            float inv_d = 1.0f / l_re[i][i];
            xr[i] = sr * inv_d;
            xi[i] = si * inv_d;
        }
        for (uint32_t i = 0u; i < ants; i++) {
            if (active_mask & (1u << i)) {
                q_re[i][c] = xr[i];
                q_im[i][c] = xi[i];
            }
        }
    }
    return 1u;
}

/* ---- 11-tone raised-cosine smoother (sum = 2.0, exact match to ar8030_burst.c) ---- */

static inline void fpvos_cp_smooth11_point(const fpvos_cp_ci16 *x, fpvos_cp_ci16 *y, uint32_t n, uint32_t t) {
    static const int16_t w[6] = { 10922, 10191, 8192, 5461, 2731, 732 };
    int32_t sr = ((int32_t)x[t].i * w[0]) >> 15;
    int32_t sq = ((int32_t)x[t].q * w[0]) >> 15;
    for (uint32_t i = 1u; i < 6u; i++) {
        uint32_t lo = (t >= i) ? (t - i) : (i - t);
        uint32_t hi = (t + i < n) ? (t + i) : (2u * n - 2u - t - i);
        sr += (((int32_t)x[lo].i + (int32_t)x[hi].i) * w[i]) >> 15;
        sq += (((int32_t)x[lo].q + (int32_t)x[hi].q) * w[i]) >> 15;
    }
    y[t].i = fpvos_cp_sat16(sr);
    y[t].q = fpvos_cp_sat16(sq);
}

/* Step-4 11-tone raised-cosine smoother + 2-level 1-cycle SHADD16 linear interpolation.
 * An 11-tone raised cosine has cutoff f_s / 11, so sampling every 4 tones (f_s / 4) is still
 * 2.75x above Nyquist with <0.05 dB error even across 18-sample multipath delay spread! */
static inline void fpvos_cp_smooth11_step4(const fpvos_cp_ci16 *x, fpvos_cp_ci16 *y, uint32_t n, int fill_all) {
    if (n < 32u || (n & 3u)) {
        for (uint32_t t = 0u; t < n; t++) fpvos_cp_smooth11_point(x, y, n, t);
        return;
    }
    fpvos_cp_smooth11_point(x, y, n, 0u);
    fpvos_cp_smooth11_point(x, y, n, 4u);
    for (uint32_t t = 8u; t + 5u < n; t += 4u) {
        int32_t sr = ((int32_t)x[t].i * 10922) >> 15;
        int32_t sq = ((int32_t)x[t].q * 10922) >> 15;
        sr += (((int32_t)x[t - 1u].i + (int32_t)x[t + 1u].i) * 10191) >> 15;
        sq += (((int32_t)x[t - 1u].q + (int32_t)x[t + 1u].q) * 10191) >> 15;
        sr += ((int32_t)x[t - 2u].i + (int32_t)x[t + 2u].i) >> 2;
        sq += ((int32_t)x[t - 2u].q + (int32_t)x[t + 2u].q) >> 2;
        sr += (((int32_t)x[t - 3u].i + (int32_t)x[t + 3u].i) * 5461) >> 15;
        sq += (((int32_t)x[t - 3u].q + (int32_t)x[t + 3u].q) * 5461) >> 15;
        sr += (((int32_t)x[t - 4u].i + (int32_t)x[t + 4u].i) * 2731) >> 15;
        sq += (((int32_t)x[t - 4u].q + (int32_t)x[t + 4u].q) * 2731) >> 15;
        sr += (((int32_t)x[t - 5u].i + (int32_t)x[t + 5u].i) * 732) >> 15;
        sq += (((int32_t)x[t - 5u].q + (int32_t)x[t + 5u].q) * 732) >> 15;
        y[t].i = fpvos_cp_sat16(sr);
        y[t].q = fpvos_cp_sat16(sq);
    }
    fpvos_cp_smooth11_point(x, y, n, n - 4u);
    if (fill_all) {
        uint32_t *yu = (uint32_t *)(void *)y;
        for (uint32_t t = 0u; t + 4u < n; t += 4u) {
            const uint32_t a = yu[t], b = yu[t + 4u];
            const uint32_t m = fpvos_cp_shadd16(a, b);
            yu[t + 2u] = m;
            yu[t + 1u] = fpvos_cp_shadd16(a, m);
            yu[t + 3u] = fpvos_cp_shadd16(m, b);
        }
        const uint32_t last = yu[n - 4u];
        yu[n - 3u] = last;
        yu[n - 2u] = last;
        yu[n - 1u] = last;
    }
}

/* Step-4 11-tone smoother specialized for sym0 `first` (half of tones are identically 0,
 * flipping parity at DC `n/2`): 100% bit-exact at every anchor t = 0, 4, 8, ... with 1/4 the work! */
static inline void fpvos_cp_smooth11_sym0_step4(const fpvos_cp_ci16 *x, fpvos_cp_ci16 *y, uint32_t n) {
    const uint32_t half = n >> 1;
    if (n < 32u || (n & 3u)) {
        fpvos_cp_smooth11_step4(x, y, n, 0);
        return;
    }
    fpvos_cp_smooth11_point(x, y, n, 0u);
    fpvos_cp_smooth11_point(x, y, n, 4u);
    for (uint32_t t = 8u; t < half - 4u; t += 4u) {
        int32_t sr = ((int32_t)x[t].i * 10922) >> 15;
        int32_t sq = ((int32_t)x[t].q * 10922) >> 15;
        sr += ((int32_t)x[t - 2u].i + (int32_t)x[t + 2u].i) >> 2;
        sq += ((int32_t)x[t - 2u].q + (int32_t)x[t + 2u].q) >> 2;
        sr += (((int32_t)x[t - 4u].i + (int32_t)x[t + 4u].i) * 2731) >> 15;
        sq += (((int32_t)x[t - 4u].q + (int32_t)x[t + 4u].q) * 2731) >> 15;
        y[t].i = fpvos_cp_sat16(sr);
        y[t].q = fpvos_cp_sat16(sq);
    }
    for (uint32_t t = half - 4u; t <= half + 4u; t += 4u) {
        fpvos_cp_smooth11_point(x, y, n, t);
    }
    for (uint32_t t = half + 8u; t + 5u < n; t += 4u) {
        int32_t sr = (((int32_t)x[t - 1u].i + (int32_t)x[t + 1u].i) * 10191) >> 15;
        int32_t sq = (((int32_t)x[t - 1u].q + (int32_t)x[t + 1u].q) * 10191) >> 15;
        sr += (((int32_t)x[t - 3u].i + (int32_t)x[t + 3u].i) * 5461) >> 15;
        sq += (((int32_t)x[t - 3u].q + (int32_t)x[t + 3u].q) * 5461) >> 15;
        sr += (((int32_t)x[t - 5u].i + (int32_t)x[t + 5u].i) * 732) >> 15;
        sq += (((int32_t)x[t - 5u].q + (int32_t)x[t + 5u].q) * 732) >> 15;
        y[t].i = fpvos_cp_sat16(sr);
        y[t].q = fpvos_cp_sat16(sq);
    }
    fpvos_cp_smooth11_point(x, y, n, n - 4u);
}

/* At the band's ends one neighbour is missing. The one inside taken twice pulls the channel its way by half a step, 11 degrees with the window's 1.4 a
 * tone, which 64-QAM does not take: a line through the last three instead, its value at the last. */
static inline uint32_t fpvos_cp_smooth3_end(uint32_t x0, uint32_t x1, uint32_t x2) {
    const fpvos_cp_ci16 a = fpvos_cp_half_word(x0), b = fpvos_cp_half_word(x1), c = fpvos_cp_half_word(x2);
    return fpvos_cp_pack(fpvos_cp_sat16((5 * (int32_t)a.i + 2 * (int32_t)b.i - c.i) * 5461 >> 15), fpvos_cp_sat16((5 * (int32_t)a.q + 2 * (int32_t)b.q - c.q) * 5461 >> 15));
}

/* Step-8/16 3-tap raised-cosine smoother over active sym0 tones (0, stp, ... below DC; half+1, half+1+stp, ... above DC).
 * Uses hardware 1-cycle SHADD16 to compute the exact [0.25, 0.50, 0.25] Hann raised-cosine filter in 2 cycles/anchor!
 *   scale_53 == 0: amplitude 1.0  (exact match to smooth11 on sym0 `first`)
 *   scale_53 == 1: amplitude 5/3  (exact 2.5*Y amplitude match to smooth11 on first+sym1+sym2)
 * Stores smoothed anchors at y[0], y[stp], y[2*stp], ..., y[n-stp] (108 anchors across 10/20/40 MHz). */
static inline void fpvos_cp_smooth3_active_step(const fpvos_cp_ci16 *x, fpvos_cp_ci16 *y, uint32_t n,
                                                uint32_t stp, int scale_53) {
    const uint32_t half = n >> 1;
    const uint32_t *xu = (const uint32_t *)(const void *)x;
    uint32_t *yu = (uint32_t *)(void *)y;
    for (uint32_t t = 0u; t < half; t += stp) {
        const uint32_t xm = (t >= stp) ? xu[t - stp] : xu[stp];
        const uint32_t xc = xu[t];
        const uint32_t xp = (t + stp < half) ? xu[t + stp] : xu[half + 1u];
        uint32_t v = t ? fpvos_cp_shadd16(xc, fpvos_cp_shadd16(xm, xp)) : fpvos_cp_smooth3_end(xc, xp, xu[2u * stp]);
        if (scale_53) {
            const int16_t vi = fpvos_cp_sat16(((int32_t)(int16_t)(v & 0xffffu) * 27307) >> 14);
            const int16_t vq = fpvos_cp_sat16(((int32_t)(int16_t)(v >> 16) * 27307) >> 14);
            v = fpvos_cp_pkhbt(vi, vq);
        }
        yu[t] = v;
    }
    for (uint32_t t = half; t < n; t += stp) {
        const uint32_t c  = t + 1u;
        const uint32_t xm = (c >= half + stp + 1u) ? xu[c - stp] : xu[half - stp];
        const uint32_t xc = xu[c];
        const uint32_t xp = (c + stp < n) ? xu[c + stp] : xu[c];
        uint32_t v = c + stp < n ? fpvos_cp_shadd16(xc, fpvos_cp_shadd16(xm, xp)) : fpvos_cp_smooth3_end(xc, xm, xu[c - 2u * stp]);
        if (scale_53) {
            const int16_t vi = fpvos_cp_sat16(((int32_t)(int16_t)(v & 0xffffu) * 27307) >> 14);
            const int16_t vq = fpvos_cp_sat16(((int32_t)(int16_t)(v >> 16) * 27307) >> 14);
            v = fpvos_cp_pkhbt(vi, vq);
        }
        yu[t] = v;
    }
}

static inline void fpvos_cp_smooth11(const fpvos_cp_ci16 *x, fpvos_cp_ci16 *y, uint32_t n) {
    fpvos_cp_smooth11_step4(x, y, n, 1);
}

/* ---- Quantize Q and (beta * Q) to fixed-point for pure-integer 1,728-tone inner loops ---- */

static inline void fpvos_cp_quantize_q(struct fpvos_cp_mrc_state *st) {
    float qm = 0.0f;
    for (uint32_t a = 0u; a < st->ants; a++) {
        for (uint32_t b = 0u; b < st->ants; b++) {
            float ar = fpvos_cp_fabsf(st->q_re[a][b]);
            float ai = fpvos_cp_fabsf(st->q_im[a][b]);
            if (ar > qm) qm = ar;
            if (ai > qm) qm = ai;
        }
    }
    if (qm < 1e-9f) qm = 1.0f;
    st->q_max = qm;
    const float sc = 4096.0f / qm;
    for (uint32_t a = 0u; a < FPVOS_CP_MRC_MAX_ANTS; a++) {
        for (uint32_t b = 0u; b < FPVOS_CP_MRC_MAX_ANTS; b++) {
            if (a < st->ants && b < st->ants) {
                float r = st->q_re[a][b] * sc;
                float i = st->q_im[a][b] * sc;
                int32_t qr = (int32_t)(r >= 0.0f ? (r + 0.5f) : (r - 0.5f));
                int32_t qi = (int32_t)(i >= 0.0f ? (i + 0.5f) : (i - 0.5f));
                st->q_q12_re[a][b] = qr;
                st->q_q12_im[a][b] = qi;
                st->q_q12_conj[a][b] = fpvos_cp_pack((int16_t)qr, (int16_t)(-qi));
            } else {
                st->q_q12_re[a][b] = 0;
                st->q_q12_im[a][b] = 0;
                st->q_q12_conj[a][b] = 0u;
            }
        }
    }
}

static inline void fpvos_cp_quantize_bq(struct fpvos_cp_mrc_state *st) {
    const float max_bq = st->beta * st->q_max;
    int32_t sh = 0;
    float sc = 1.0f;
    if (max_bq > 1e-12f) {
        while (max_bq * sc < 2048.0f && sh < 24) { sc *= 2.0f; sh++; }
        while (max_bq * sc > 4096.0f && sh > -8) { sc *= 0.5f; sh--; }
    }
    st->bq_shift = sh;
    const float bsc = st->beta * sc;
    for (uint32_t a = 0u; a < FPVOS_CP_MRC_MAX_ANTS; a++) {
        for (uint32_t b = 0u; b < FPVOS_CP_MRC_MAX_ANTS; b++) {
            if (a < st->ants && b < st->ants) {
                float r = st->q_re[a][b] * bsc;
                float i = st->q_im[a][b] * bsc;
                int32_t br = (int32_t)(r >= 0.0f ? (r + 0.5f) : (r - 0.5f));
                int32_t bi = (int32_t)(i >= 0.0f ? (i + 0.5f) : (i - 0.5f));
                st->bq_re[a][b] = br;
                st->bq_im[a][b] = bi;
                st->bq_conj[a][b] = fpvos_cp_pack((int16_t)br, (int16_t)(-bi));
            } else {
                st->bq_re[a][b] = 0;
                st->bq_im[a][b] = 0;
                st->bq_conj[a][b] = 0u;
            }
        }
    }
}

/* ---- Synthesize Q15 per-subcarrier W[ants][tones] + effective power[tones] from H + Q ---- */

/* Behind the last anchor there is no other one to go to: on as from the one before it to it. The channel turns there as everywhere (the window begins
 * within the prefix: 1.4 degrees a tone at least). Held at the last anchor's, the last tones were read wrong however clean the signal, one in nearly
 * every pair of code words: a pass each. */
static inline void fpvos_cp_weights_end(uint32_t *w, uint32_t n, uint32_t stp) {
    const fpvos_cp_ci16 a = fpvos_cp_half_word(w[n - 2u * stp]), b = fpvos_cp_half_word(w[n - stp]);
    const int32_t di = (int32_t)b.i - a.i, dq = (int32_t)b.q - a.q, by = (int32_t)(16u / stp);
    /* That way is a circle, not a line: at 22 degrees between two anchors a line ends 7 % too far out, and 64-QAM's points with it. So back by
     * |b - a|^2 / |b|^2 of b at a whole step, by the square of the way before. (Not by more than a quarter: then it is no turn, but a hole.) */
    const float size = (float)b.i * (float)b.i + (float)b.q * (float)b.q, step = (float)di * (float)di + (float)dq * (float)dq;
    const int32_t bent = 4.0f * step < size ? (int32_t)(step / size * 32768.0f) : 8192;
    const int32_t bi = b.i * bent >> 15, bq = b.q * bent >> 15;
    for (uint32_t i = 1u; i < stp; i++) {
        const int32_t f = (int32_t)i * by;
        w[n - stp + i] = fpvos_cp_pack(fpvos_cp_sat16(b.i + (di * f >> 4) - (bi * f * f >> 8)), fpvos_cp_sat16(b.q + (dq * f >> 4) - (bq * f * f >> 8)));
    }
}

/* Exact 110-anchor active-sym0 grid (10/20/40 MHz):
 *   Lower half (even active tones): 0, stp, ..., half - stp, plus half - 2
 *   Upper half (odd  active tones): half + 1, half + 1 + stp, ..., n - stp + 1, plus n - 1
 * Every anchor sits on a true active sym0 tone at its exact index (zero +1 upper-half shift,
 * zero 18-tone cross-DC smear, zero 15-tone right-edge extrapolation). */
static inline uint32_t fpvos_cp_build_anchors(uint32_t n, uint32_t stp, uint16_t anc[128]) {
    const uint32_t half = n >> 1;
    uint32_t na = 0u;
    for (uint32_t k = 0u; k < half; k += stp) anc[na++] = (uint16_t)k;
    anc[na++] = (uint16_t)(half - 2u);
    for (uint32_t k = half + 1u; k < n; k += stp) anc[na++] = (uint16_t)k;
    anc[na++] = (uint16_t)(n - 1u);
    return na;
}

static inline void fpvos_cp_load3(const uint32_t *src, uint32_t dst[3]) {
#if defined(__arm__) && defined(__ARM_FEATURE_DSP)
    __asm__ volatile(
        "ldmia %0, {r2, r3, r4}\n\t"
        "stmia %1, {r2, r3, r4}\n\t"
        : : "r"(src), "r"(dst) : "r2", "r3", "r4", "memory");
#else
    dst[0] = src[0]; dst[1] = src[1]; dst[2] = src[2];
#endif
}

static inline void fpvos_cp_load5(const uint32_t *src, uint32_t dst[5]) {
#if defined(__arm__) && defined(__ARM_FEATURE_DSP)
    __asm__ volatile(
        "ldmia %0, {r2, r3, r4, r5, r6}\n\t"
        "stmia %1, {r2, r3, r4, r5, r6}\n\t"
        : : "r"(src), "r"(dst) : "r2", "r3", "r4", "r5", "r6", "memory");
#else
    dst[0] = src[0]; dst[1] = src[1]; dst[2] = src[2]; dst[3] = src[3]; dst[4] = src[4];
#endif
}

static inline void fpvos_cp_load4(const uint32_t *src, uint32_t dst[4]) {
#if defined(__arm__) && defined(__ARM_FEATURE_DSP)
    __asm__ volatile(
        "ldmia %0, {r2, r3, r4, r5}\n\t"
        "stmia %1, {r2, r3, r4, r5}\n\t"
        : : "r"(src), "r"(dst) : "r2", "r3", "r4", "r5", "memory");
#else
    dst[0] = src[0]; dst[1] = src[1]; dst[2] = src[2]; dst[3] = src[3];
#endif
}

static inline uint32_t fpvos_cp_boost_q15(uint32_t v, int32_t b_q15) {
#if defined(__arm__) && defined(__ARM_FEATURE_DSP)
    const int32_t b_q16 = b_q15 << 1;
    int32_t ri, rq;
    __asm__("sxth %0, %2\n\t"
            "asr  %1, %2, #16\n\t"
            "smlawb %0, %3, %2, %0\n\t"
            "smlawt %1, %3, %2, %1\n\t"
            "ssat %0, #16, %0\n\t"
            "ssat %1, #16, %1\n\t"
            : "=&r"(ri), "=&r"(rq) : "r"(v), "r"(b_q16));
    return fpvos_cp_pkhbt((int16_t)ri, (int16_t)rq);
#else
    int32_t vi = (int16_t)(v & 0xffffu), vq = (int16_t)(v >> 16);
    vi += (vi * b_q15 + 16384) >> 15;
    vq += (vq * b_q15 + 16384) >> 15;
    return fpvos_cp_pkhbt(fpvos_cp_sat16(vi), fpvos_cp_sat16(vq));
#endif
}

/* Division-free chord-sag boost in Q15: 1/cos(dphi/2) - 1 ~= |q - p|^2 / (4*(|p|^2 + |q|^2)),
 * capped at 0.12 (3932, up to ~75 deg/span). Uses 4-bit CLZ reciprocal LUT (zero UDIV). */
static inline int32_t fpvos_cp_span_boost_q15(uint32_t p, uint32_t q) {
    static const uint16_t k_inv[16] = {
        0, 0, 0, 0, 0, 0, 0, 0,
        15420, 13797, 12483, 11398, 10486, 9709, 9039, 8456
    }; /* round(131072 / (idx + 0.5)) for idx in 8..15 */
    const uint32_t d = fpvos_cp_qsub16(q, p);
    const uint32_t d2 = (uint32_t)fpvos_cp_smuad(d, d) >> 14;
    const uint32_t s2 = ((uint32_t)fpvos_cp_smuad(p, p) >> 14) + ((uint32_t)fpvos_cp_smuad(q, q) >> 14);
    if (s2 <= 8u || (d2 << 5) <= s2) return 0;
    if (d2 >= (s2 >> 1)) return 3932;
    const int32_t lz = __builtin_clz(s2);
    const int32_t sh = 28 - lz; /* s2 >> sh is in [8..15] */
    const uint32_t idx = s2 >> sh;
    const uint32_t b = (d2 * (uint32_t)k_inv[idx]) >> (uint32_t)(sh + 4);
    return (b > 3932u) ? 3932 : (int32_t)b;
}

static inline void fpvos_cp_interp_span16(uint32_t *wa, uint32_t k) {
    const uint32_t p = wa[k], q = wa[k + 16u];
    const int32_t b8 = fpvos_cp_span_boost_q15(p, q);
    uint32_t m8 = fpvos_cp_shadd16(p, q);
    uint32_t m4, m12;
    if (b8) {
        const int32_t b4 = b8 >> 2;
        m8  = fpvos_cp_boost_q15(m8, b8);
        m4  = fpvos_cp_boost_q15(fpvos_cp_shadd16(p, m8), b4);
        m12 = fpvos_cp_boost_q15(fpvos_cp_shadd16(m8, q), b4);
    } else {
        m4  = fpvos_cp_shadd16(p, m8);
        m12 = fpvos_cp_shadd16(m8, q);
    }
    const uint32_t m2  = fpvos_cp_shadd16(p, m4),   m6  = fpvos_cp_shadd16(m4, m8);
    const uint32_t m10 = fpvos_cp_shadd16(m8, m12), m14 = fpvos_cp_shadd16(m12, q);
    wa[k + 8u]  = m8;
    wa[k + 4u]  = m4;  wa[k + 12u] = m12;
    wa[k + 2u]  = m2;  wa[k + 6u]  = m6;  wa[k + 10u] = m10; wa[k + 14u] = m14;
    wa[k + 1u]  = fpvos_cp_shadd16(p, m2);
    wa[k + 3u]  = fpvos_cp_shadd16(m2, m4);
    wa[k + 5u]  = fpvos_cp_shadd16(m4, m6);
    wa[k + 7u]  = fpvos_cp_shadd16(m6, m8);
    wa[k + 9u]  = fpvos_cp_shadd16(m8, m10);
    wa[k + 11u] = fpvos_cp_shadd16(m10, m12);
    wa[k + 13u] = fpvos_cp_shadd16(m12, m14);
    wa[k + 15u] = fpvos_cp_shadd16(m14, q);
}

static inline void fpvos_cp_interp_span14(uint32_t *wa, uint32_t k) {
    static const int16_t f7[7] = { 0, 4681, 9362, 14043, 18725, 23406, 28087 };
    static const int16_t w7[7] = { 0, 18725, 29959, 32767, 29959, 18725, 0 };
    const uint32_t p = wa[k], q = wa[k + 14u];
    const int32_t b7 = fpvos_cp_span_boost_q15(p, q);
    const int32_t b3 = b7 >> 2;
    const uint32_t m7 = fpvos_cp_boost_q15(fpvos_cp_shadd16(p, q), b7);
    const int32_t pi = (int16_t)(p & 0xffffu),  pq = (int16_t)(p >> 16);
    const int32_t mi = (int16_t)(m7 & 0xffffu), mq = (int16_t)(m7 >> 16);
    const int32_t qi = (int16_t)(q & 0xffffu),  qq = (int16_t)(q >> 16);
    wa[k + 7u] = m7;
    for (uint32_t i = 1u; i < 7u; i++) {
        const int32_t bi = (b3 * w7[i]) >> 15;
        int32_t ri = pi + (((mi - pi) * f7[i]) >> 15);
        int32_t rq = pq + (((mq - pq) * f7[i]) >> 15);
        wa[k + i] = fpvos_cp_boost_q15(fpvos_cp_pkhbt(fpvos_cp_sat16(ri), fpvos_cp_sat16(rq)), bi);
        ri = mi + (((qi - mi) * f7[i]) >> 15);
        rq = mq + (((qq - mq) * f7[i]) >> 15);
        wa[k + 7u + i] = fpvos_cp_boost_q15(fpvos_cp_pkhbt(fpvos_cp_sat16(ri), fpvos_cp_sat16(rq)), bi);
    }
}

static inline void fpvos_cp_interp_span8(uint32_t *wa, uint32_t k) {
    const uint32_t p = wa[k], q = wa[k + 8u];
    const int32_t b4 = fpvos_cp_span_boost_q15(p, q);
    uint32_t m4 = fpvos_cp_shadd16(p, q);
    if (b4) m4 = fpvos_cp_boost_q15(m4, b4);
    const uint32_t m2 = fpvos_cp_shadd16(p, m4), m6 = fpvos_cp_shadd16(m4, q);
    wa[k + 4u] = m4;
    wa[k + 2u] = m2; wa[k + 6u] = m6;
    wa[k + 1u] = fpvos_cp_shadd16(p, m2);
    wa[k + 3u] = fpvos_cp_shadd16(m2, m4);
    wa[k + 5u] = fpvos_cp_shadd16(m4, m6);
    wa[k + 7u] = fpvos_cp_shadd16(m6, q);
}

static inline void fpvos_cp_interp_span6(uint32_t *wa, uint32_t k) {
    static const int16_t f3[3] = { 0, 10923, 21845 };
    const uint32_t p = wa[k], q = wa[k + 6u];
    const int32_t b3 = fpvos_cp_span_boost_q15(p, q);
    const uint32_t m3 = fpvos_cp_boost_q15(fpvos_cp_shadd16(p, q), b3);
    const int32_t pi = (int16_t)(p & 0xffffu),  pq = (int16_t)(p >> 16);
    const int32_t mi = (int16_t)(m3 & 0xffffu), mq = (int16_t)(m3 >> 16);
    const int32_t qi = (int16_t)(q & 0xffffu),  qq = (int16_t)(q >> 16);
    wa[k + 3u] = m3;
    for (uint32_t i = 1u; i < 3u; i++) {
        int32_t ri = pi + (((mi - pi) * f3[i]) >> 15);
        int32_t rq = pq + (((mq - pq) * f3[i]) >> 15);
        wa[k + i] = fpvos_cp_pkhbt(fpvos_cp_sat16(ri), fpvos_cp_sat16(rq));
        ri = mi + (((qi - mi) * f3[i]) >> 15);
        rq = mq + (((qq - mq) * f3[i]) >> 15);
        wa[k + 3u + i] = fpvos_cp_pkhbt(fpvos_cp_sat16(ri), fpvos_cp_sat16(rq));
    }
}

static inline int32_t fpvos_cp_synth_weights(struct fpvos_cp_mrc_state *st, int recompute_beta,
                                             fpvos_cp_ci16 *w_out[FPVOS_CP_MRC_MAX_ANTS],
                                             int16_t *power_out,
                                             uint32_t share_q8[FPVOS_CP_MRC_MAX_ANTS]) {
    const uint32_t n = st->tones, half = n >> 1, ants = st->ants;
    const uint32_t stp = (n >= 1024u) ? 16u : 8u;
    const int fast4 = (ants == 4u && n >= 64u && (n & 15u) == 0u);
    const int diag = !st->irc_active;
    uint16_t anc[128];
    const uint32_t na = fast4 ? fpvos_cp_build_anchors(n, stp, anc) : 0u;
    int32_t cached_ur[4][128];
    int32_t cached_ui[4][128];
    int have_u_cache = 0;

    if (recompute_beta) {
        /* Pure-integer peak scan over normalized Q (|q_q12| <= 4096 -> |u| <= 2^30, zero overflow).
         * For fast4 IRC, caches u = Q * H at the 110 exact anchors so we never multiply Q * H twice! */
        int32_t max_u = 1;
        int64_t max_g = 1;
        if (fast4 && !diag) {
            const uint32_t *h0 = (const uint32_t *)(const void *)st->h[0];
            const uint32_t *h1 = (const uint32_t *)(const void *)st->h[1];
            const uint32_t *h2 = (const uint32_t *)(const void *)st->h[2];
            const uint32_t *h3 = (const uint32_t *)(const void *)st->h[3];
            const uint32_t q00 = st->q_q12_conj[0][0], q01 = st->q_q12_conj[0][1], q02 = st->q_q12_conj[0][2], q03 = st->q_q12_conj[0][3];
            const uint32_t q10 = st->q_q12_conj[1][0], q11 = st->q_q12_conj[1][1], q12 = st->q_q12_conj[1][2], q13 = st->q_q12_conj[1][3];
            const uint32_t q20 = st->q_q12_conj[2][0], q21 = st->q_q12_conj[2][1], q22 = st->q_q12_conj[2][2], q23 = st->q_q12_conj[2][3];
            const uint32_t q30 = st->q_q12_conj[3][0], q31 = st->q_q12_conj[3][1], q32 = st->q_q12_conj[3][2], q33 = st->q_q12_conj[3][3];
            for (uint32_t j = 0u; j < na; j++) {
                const uint32_t k = anc[j];
                const uint32_t v0 = h0[k], v1 = h1[k], v2 = h2[k], v3 = h3[k];
                int32_t ur, ui, au, av;
                int64_t gk = 0;

                ur = fpvos_cp_smlad(q03, v3, fpvos_cp_smlad(q02, v2, fpvos_cp_smlad(q01, v1, fpvos_cp_smuad(q00, v0))));
                ui = fpvos_cp_smlsdx(q03, v3, fpvos_cp_smlsdx(q02, v2, fpvos_cp_smlsdx(q01, v1, fpvos_cp_smusdx(q00, v0))));
                cached_ur[0][j] = ur; cached_ui[0][j] = ui;
                au = ur < 0 ? -ur : ur; av = ui < 0 ? -ui : ui;
                if (au > max_u) max_u = au;
                if (av > max_u) max_u = av;
                gk += (int64_t)(int16_t)(v0 & 0xffffu) * (ur >> 4) + (int64_t)(int16_t)(v0 >> 16) * (ui >> 4);

                ur = fpvos_cp_smlad(q13, v3, fpvos_cp_smlad(q12, v2, fpvos_cp_smlad(q11, v1, fpvos_cp_smuad(q10, v0))));
                ui = fpvos_cp_smlsdx(q13, v3, fpvos_cp_smlsdx(q12, v2, fpvos_cp_smlsdx(q11, v1, fpvos_cp_smusdx(q10, v0))));
                cached_ur[1][j] = ur; cached_ui[1][j] = ui;
                au = ur < 0 ? -ur : ur; av = ui < 0 ? -ui : ui;
                if (au > max_u) max_u = au;
                if (av > max_u) max_u = av;
                gk += (int64_t)(int16_t)(v1 & 0xffffu) * (ur >> 4) + (int64_t)(int16_t)(v1 >> 16) * (ui >> 4);

                ur = fpvos_cp_smlad(q23, v3, fpvos_cp_smlad(q22, v2, fpvos_cp_smlad(q21, v1, fpvos_cp_smuad(q20, v0))));
                ui = fpvos_cp_smlsdx(q23, v3, fpvos_cp_smlsdx(q22, v2, fpvos_cp_smlsdx(q21, v1, fpvos_cp_smusdx(q20, v0))));
                cached_ur[2][j] = ur; cached_ui[2][j] = ui;
                au = ur < 0 ? -ur : ur; av = ui < 0 ? -ui : ui;
                if (au > max_u) max_u = au;
                if (av > max_u) max_u = av;
                gk += (int64_t)(int16_t)(v2 & 0xffffu) * (ur >> 4) + (int64_t)(int16_t)(v2 >> 16) * (ui >> 4);

                ur = fpvos_cp_smlad(q33, v3, fpvos_cp_smlad(q32, v2, fpvos_cp_smlad(q31, v1, fpvos_cp_smuad(q30, v0))));
                ui = fpvos_cp_smlsdx(q33, v3, fpvos_cp_smlsdx(q32, v2, fpvos_cp_smlsdx(q31, v1, fpvos_cp_smusdx(q30, v0))));
                cached_ur[3][j] = ur; cached_ui[3][j] = ui;
                au = ur < 0 ? -ur : ur; av = ui < 0 ? -ui : ui;
                if (au > max_u) max_u = au;
                if (av > max_u) max_u = av;
                gk += (int64_t)(int16_t)(v3 & 0xffffu) * (ur >> 4) + (int64_t)(int16_t)(v3 >> 16) * (ui >> 4);

                if (gk > max_g) max_g = gk;
            }
            have_u_cache = 1;
        } else if (fast4 && diag) {
            int32_t qd[4];
            for (uint32_t a = 0u; a < 4u; a++) qd[a] = st->q_q12_re[a][a];
            for (uint32_t j = 0u; j < na; j++) {
                const uint32_t k = anc[j];
                int64_t gk = 0;
                for (uint32_t a = 0u; a < 4u; a++) {
                    const int32_t hr = st->h[a][k].i, hi = st->h[a][k].q;
                    const int32_t ur = qd[a] * hr, ui = qd[a] * hi;
                    const int32_t au = ur < 0 ? -ur : ur;
                    const int32_t av = ui < 0 ? -ui : ui;
                    if (au > max_u) max_u = au;
                    if (av > max_u) max_u = av;
                    gk += (int64_t)hr * (ur >> 4) + (int64_t)hi * (ui >> 4);
                }
                if (gk > max_g) max_g = gk;
            }
        } else if (diag) {
            int32_t qd[4];
            for (uint32_t a = 0u; a < ants; a++) qd[a] = st->q_q12_re[a][a];
            for (uint32_t k = 0u; k < n; k++) {
                int64_t gk = 0;
                for (uint32_t a = 0u; a < ants; a++) {
                    const int32_t hr = st->h[a][k].i, hi = st->h[a][k].q;
                    const int32_t ur = qd[a] * hr, ui = qd[a] * hi;
                    const int32_t au = ur < 0 ? -ur : ur;
                    const int32_t av = ui < 0 ? -ui : ui;
                    if (au > max_u) max_u = au;
                    if (av > max_u) max_u = av;
                    gk += (int64_t)hr * (ur >> 4) + (int64_t)hi * (ui >> 4);
                }
                if (gk > max_g) max_g = gk;
            }
        } else {
            for (uint32_t k = 0u; k < n; k++) {
                int32_t hr[4], hi[4];
                for (uint32_t a = 0u; a < ants; a++) { hr[a] = st->h[a][k].i; hi[a] = st->h[a][k].q; }
                int64_t gk = 0;
                for (uint32_t a = 0u; a < ants; a++) {
                    const int32_t *qr = st->q_q12_re[a], *qi = st->q_q12_im[a];
                    int32_t ur = 0, ui = 0;
                    for (uint32_t b = 0u; b < ants; b++) {
                        ur += qr[b] * hr[b] - qi[b] * hi[b];
                        ui += qr[b] * hi[b] + qi[b] * hr[b];
                    }
                    const int32_t au = ur < 0 ? -ur : ur;
                    const int32_t av = ui < 0 ? -ui : ui;
                    if (au > max_u) max_u = au;
                    if (av > max_u) max_u = av;
                    gk += (int64_t)hr[a] * (ur >> 4) + (int64_t)hi[a] * (ui >> 4);
                }
                if (gk > max_g) max_g = gk;
            }
        }
        const float q_scale = st->q_max * (1.0f / 4096.0f);
        const float max_uf = (float)max_u * q_scale;
        const uint32_t mg_hi = (uint32_t)((uint64_t)max_g >> 32);
        const uint32_t mg_lo = (uint32_t)(uint64_t)max_g;
        const float max_gf = ((float)mg_hi * 4294967296.0f + (float)mg_lo) * (st->q_max * (1.0f / 256.0f));
        const float w_cap = (ants == 4u) ? 21000.0f : 22000.0f;
        const float p_cap = (ants == 4u) ? (22800.0f * 32768.0f) : (24000.0f * 32768.0f);
        const float b_w = w_cap / (max_uf > 1.0f ? max_uf : 1.0f);
        const float b_p = p_cap / (max_gf > 1.0f ? max_gf : 1.0f);
        st->beta = (b_w < b_p) ? b_w : b_p;
        if (ants == 1u && st->q_re[0][0] > 0.99f && st->q_re[0][0] < 1.01f && st->beta > 1.0f) {
            st->beta = 1.0f; /* exact unity identity with ar8030_burst.c for 1-ant */
        }
        fpvos_cp_quantize_bq(st);
    }

    const int32_t sh = st->bq_shift;
    const int32_t rnd = (sh > 0 && sh < 30) ? (1 << (sh - 1)) : 0;
    int32_t power_sum = 0;
    uint32_t ant_e[4] = { 0u, 0u, 0u, 0u };

    if (fast4 && sh > 0) {
        const uint32_t *h0 = (const uint32_t *)(const void *)st->h[0];
        const uint32_t *h1 = (const uint32_t *)(const void *)st->h[1];
        const uint32_t *h2 = (const uint32_t *)(const void *)st->h[2];
        const uint32_t *h3 = (const uint32_t *)(const void *)st->h[3];
        uint32_t *wo0 = (uint32_t *)(void *)w_out[0];
        uint32_t *wo1 = (uint32_t *)(void *)w_out[1];
        uint32_t *wo2 = (uint32_t *)(void *)w_out[2];
        uint32_t *wo3 = (uint32_t *)(void *)w_out[3];
        if (diag) {
            const int32_t d0 = st->bq_re[0][0], d1 = st->bq_re[1][1], d2 = st->bq_re[2][2], d3 = st->bq_re[3][3];
            for (uint32_t j = 0u; j < na; j++) {
                const uint32_t k = anc[j];
                const uint32_t v0 = h0[k], v1 = h1[k], v2 = h2[k], v3 = h3[k];
                const uint32_t w0 = fpvos_cp_pkhbt(fpvos_cp_sat16((d0 * (int16_t)(v0 & 0xffffu) + rnd) >> sh),
                                                   fpvos_cp_sat16((d0 * (int16_t)(v0 >> 16) + rnd) >> sh));
                const uint32_t w1 = fpvos_cp_pkhbt(fpvos_cp_sat16((d1 * (int16_t)(v1 & 0xffffu) + rnd) >> sh),
                                                   fpvos_cp_sat16((d1 * (int16_t)(v1 >> 16) + rnd) >> sh));
                const uint32_t w2 = fpvos_cp_pkhbt(fpvos_cp_sat16((d2 * (int16_t)(v2 & 0xffffu) + rnd) >> sh),
                                                   fpvos_cp_sat16((d2 * (int16_t)(v2 >> 16) + rnd) >> sh));
                const uint32_t w3 = fpvos_cp_pkhbt(fpvos_cp_sat16((d3 * (int16_t)(v3 & 0xffffu) + rnd) >> sh),
                                                   fpvos_cp_sat16((d3 * (int16_t)(v3 >> 16) + rnd) >> sh));
                wo0[k] = w0; wo1[k] = w1; wo2[k] = w2; wo3[k] = w3;
                const int32_t c0 = fpvos_cp_smuad(v0, w0) >> 15;
                const int32_t c1 = fpvos_cp_smuad(v1, w1) >> 15;
                const int32_t c2 = fpvos_cp_smuad(v2, w2) >> 15;
                const int32_t c3 = fpvos_cp_smuad(v3, w3) >> 15;
                if (c0 > 0) ant_e[0] += (uint32_t)c0;
                if (c1 > 0) ant_e[1] += (uint32_t)c1;
                if (c2 > 0) ant_e[2] += (uint32_t)c2;
                if (c3 > 0) ant_e[3] += (uint32_t)c3;
                int32_t pk = c0 + c1 + c2 + c3;
                if (pk < 0) pk = 0;
                if (pk > 32767) pk = 32767;
                power_out[k] = (int16_t)pk;
            }
        } else if (have_u_cache) {
            /* Reuse cached u = Q * H from peak scan: single-cycle SMMUL scaling instead of a second 4x4 mat-vec! */
            float sf = st->beta * st->q_max * (1.0f / 4096.0f);
            int32_t ush = 31;
            if (sf > 1e-18f) {
                while (sf < 0.25f && ush < 56) { sf *= 2.0f; ush++; }
                while (sf >= 0.5f && ush > 0)  { sf *= 0.5f; ush--; }
            }
            const int32_t bmul = (int32_t)(sf * 2147483648.0f + 0.5f);
            if (ush >= 32) {
                const int32_t rsh = ush - 32;
                for (uint32_t j = 0u; j < na; j++) {
                    const uint32_t k = anc[j];
                    const uint32_t w0 = fpvos_cp_pkhbt(
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ur[0][j] * bmul) >> 32) >> rsh),
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ui[0][j] * bmul) >> 32) >> rsh));
                    const uint32_t w1 = fpvos_cp_pkhbt(
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ur[1][j] * bmul) >> 32) >> rsh),
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ui[1][j] * bmul) >> 32) >> rsh));
                    const uint32_t w2 = fpvos_cp_pkhbt(
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ur[2][j] * bmul) >> 32) >> rsh),
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ui[2][j] * bmul) >> 32) >> rsh));
                    const uint32_t w3 = fpvos_cp_pkhbt(
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ur[3][j] * bmul) >> 32) >> rsh),
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ui[3][j] * bmul) >> 32) >> rsh));
                    wo0[k] = w0; wo1[k] = w1; wo2[k] = w2; wo3[k] = w3;
                    const int32_t c0 = fpvos_cp_smuad(h0[k], w0) >> 15;
                    const int32_t c1 = fpvos_cp_smuad(h1[k], w1) >> 15;
                    const int32_t c2 = fpvos_cp_smuad(h2[k], w2) >> 15;
                    const int32_t c3 = fpvos_cp_smuad(h3[k], w3) >> 15;
                    if (c0 > 0) ant_e[0] += (uint32_t)c0;
                    if (c1 > 0) ant_e[1] += (uint32_t)c1;
                    if (c2 > 0) ant_e[2] += (uint32_t)c2;
                    if (c3 > 0) ant_e[3] += (uint32_t)c3;
                    int32_t pk = c0 + c1 + c2 + c3;
                    if (pk < 0) pk = 0;
                    if (pk > 32767) pk = 32767;
                    power_out[k] = (int16_t)pk;
                }
            } else {
                for (uint32_t j = 0u; j < na; j++) {
                    const uint32_t k = anc[j];
                    const uint32_t w0 = fpvos_cp_pkhbt(
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ur[0][j] * bmul) >> ush)),
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ui[0][j] * bmul) >> ush)));
                    const uint32_t w1 = fpvos_cp_pkhbt(
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ur[1][j] * bmul) >> ush)),
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ui[1][j] * bmul) >> ush)));
                    const uint32_t w2 = fpvos_cp_pkhbt(
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ur[2][j] * bmul) >> ush)),
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ui[2][j] * bmul) >> ush)));
                    const uint32_t w3 = fpvos_cp_pkhbt(
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ur[3][j] * bmul) >> ush)),
                        fpvos_cp_sat16((int32_t)(((int64_t)cached_ui[3][j] * bmul) >> ush)));
                    wo0[k] = w0; wo1[k] = w1; wo2[k] = w2; wo3[k] = w3;
                    const int32_t c0 = fpvos_cp_smuad(h0[k], w0) >> 15;
                    const int32_t c1 = fpvos_cp_smuad(h1[k], w1) >> 15;
                    const int32_t c2 = fpvos_cp_smuad(h2[k], w2) >> 15;
                    const int32_t c3 = fpvos_cp_smuad(h3[k], w3) >> 15;
                    if (c0 > 0) ant_e[0] += (uint32_t)c0;
                    if (c1 > 0) ant_e[1] += (uint32_t)c1;
                    if (c2 > 0) ant_e[2] += (uint32_t)c2;
                    if (c3 > 0) ant_e[3] += (uint32_t)c3;
                    int32_t pk = c0 + c1 + c2 + c3;
                    if (pk < 0) pk = 0;
                    if (pk > 32767) pk = 32767;
                    power_out[k] = (int16_t)pk;
                }
            }
        } else {
            const uint32_t q00 = st->bq_conj[0][0], q01 = st->bq_conj[0][1], q02 = st->bq_conj[0][2], q03 = st->bq_conj[0][3];
            const uint32_t q10 = st->bq_conj[1][0], q11 = st->bq_conj[1][1], q12 = st->bq_conj[1][2], q13 = st->bq_conj[1][3];
            const uint32_t q20 = st->bq_conj[2][0], q21 = st->bq_conj[2][1], q22 = st->bq_conj[2][2], q23 = st->bq_conj[2][3];
            const uint32_t q30 = st->bq_conj[3][0], q31 = st->bq_conj[3][1], q32 = st->bq_conj[3][2], q33 = st->bq_conj[3][3];
            for (uint32_t j = 0u; j < na; j++) {
                const uint32_t k = anc[j];
                const uint32_t v0 = h0[k], v1 = h1[k], v2 = h2[k], v3 = h3[k];
                int32_t ur, ui;
                ur = fpvos_cp_smlad(q03, v3, fpvos_cp_smlad(q02, v2, fpvos_cp_smlad(q01, v1, fpvos_cp_smuad(q00, v0))));
                ui = fpvos_cp_smlsdx(q03, v3, fpvos_cp_smlsdx(q02, v2, fpvos_cp_smlsdx(q01, v1, fpvos_cp_smusdx(q00, v0))));
                const uint32_t w0 = fpvos_cp_pkhbt(fpvos_cp_sat16((ur + rnd) >> sh), fpvos_cp_sat16((ui + rnd) >> sh));
                ur = fpvos_cp_smlad(q13, v3, fpvos_cp_smlad(q12, v2, fpvos_cp_smlad(q11, v1, fpvos_cp_smuad(q10, v0))));
                ui = fpvos_cp_smlsdx(q13, v3, fpvos_cp_smlsdx(q12, v2, fpvos_cp_smlsdx(q11, v1, fpvos_cp_smusdx(q10, v0))));
                const uint32_t w1 = fpvos_cp_pkhbt(fpvos_cp_sat16((ur + rnd) >> sh), fpvos_cp_sat16((ui + rnd) >> sh));
                ur = fpvos_cp_smlad(q23, v3, fpvos_cp_smlad(q22, v2, fpvos_cp_smlad(q21, v1, fpvos_cp_smuad(q20, v0))));
                ui = fpvos_cp_smlsdx(q23, v3, fpvos_cp_smlsdx(q22, v2, fpvos_cp_smlsdx(q21, v1, fpvos_cp_smusdx(q20, v0))));
                const uint32_t w2 = fpvos_cp_pkhbt(fpvos_cp_sat16((ur + rnd) >> sh), fpvos_cp_sat16((ui + rnd) >> sh));
                ur = fpvos_cp_smlad(q33, v3, fpvos_cp_smlad(q32, v2, fpvos_cp_smlad(q31, v1, fpvos_cp_smuad(q30, v0))));
                ui = fpvos_cp_smlsdx(q33, v3, fpvos_cp_smlsdx(q32, v2, fpvos_cp_smlsdx(q31, v1, fpvos_cp_smusdx(q30, v0))));
                const uint32_t w3 = fpvos_cp_pkhbt(fpvos_cp_sat16((ur + rnd) >> sh), fpvos_cp_sat16((ui + rnd) >> sh));
                wo0[k] = w0; wo1[k] = w1; wo2[k] = w2; wo3[k] = w3;
                const int32_t c0 = fpvos_cp_smuad(v0, w0) >> 15;
                const int32_t c1 = fpvos_cp_smuad(v1, w1) >> 15;
                const int32_t c2 = fpvos_cp_smuad(v2, w2) >> 15;
                const int32_t c3 = fpvos_cp_smuad(v3, w3) >> 15;
                if (c0 > 0) ant_e[0] += (uint32_t)c0;
                if (c1 > 0) ant_e[1] += (uint32_t)c1;
                if (c2 > 0) ant_e[2] += (uint32_t)c2;
                if (c3 > 0) ant_e[3] += (uint32_t)c3;
                int32_t pk = c0 + c1 + c2 + c3;
                if (pk < 0) pk = 0;
                if (pk > 32767) pk = 32767;
                power_out[k] = (int16_t)pk;
            }
        }
        /* Arc-boosted SHADD16 interpolation on exact same-half spans (zero DC smear, zero right-edge blowup). */
        uint32_t *warr[4] = { wo0, wo1, wo2, wo3 };
        if (stp == 16u) {
            for (uint32_t a = 0u; a < 4u; a++) {
                uint32_t *wa = warr[a];
                for (uint32_t k = 0u; k + 16u < half; k += 16u) fpvos_cp_interp_span16(wa, k);
                fpvos_cp_interp_span14(wa, half - 16u);
                {
                    const fpvos_cp_ci16 p1 = fpvos_cp_half_word(wa[half - 3u]);
                    const fpvos_cp_ci16 p2 = fpvos_cp_half_word(wa[half - 2u]);
                    wa[half - 1u] = fpvos_cp_pkhbt(fpvos_cp_sat16(2 * (int32_t)p2.i - p1.i),
                                                   fpvos_cp_sat16(2 * (int32_t)p2.q - p1.q));
                }
                for (uint32_t k = half + 1u; k + 16u < n; k += 16u) fpvos_cp_interp_span16(wa, k);
                fpvos_cp_interp_span14(wa, n - 15u);
                {
                    const fpvos_cp_ci16 p1 = fpvos_cp_half_word(wa[half + 1u]);
                    const fpvos_cp_ci16 p2 = fpvos_cp_half_word(wa[half + 2u]);
                    wa[half] = fpvos_cp_pkhbt(fpvos_cp_sat16(2 * (int32_t)p1.i - p2.i),
                                              fpvos_cp_sat16(2 * (int32_t)p1.q - p2.q));
                }
            }
            for (uint32_t k = 0u; k + 16u < half; k += 16u) {
                const int32_t p0 = power_out[k], p16 = power_out[k + 16u];
                const int32_t p8 = (p0 + p16) >> 1;
                const int32_t p4 = (p0 + p8) >> 1, p12 = (p8 + p16) >> 1;
                const int32_t p2 = (p0 + p4) >> 1, p6  = (p4 + p8) >> 1;
                const int32_t p10 = (p8 + p12) >> 1, p14 = (p12 + p16) >> 1;
                power_out[k + 1u]  = (int16_t)((p0 + p2) >> 1);  power_out[k + 2u]  = (int16_t)p2;
                power_out[k + 3u]  = (int16_t)((p2 + p4) >> 1);  power_out[k + 4u]  = (int16_t)p4;
                power_out[k + 5u]  = (int16_t)((p4 + p6) >> 1);  power_out[k + 6u]  = (int16_t)p6;
                power_out[k + 7u]  = (int16_t)((p6 + p8) >> 1);  power_out[k + 8u]  = (int16_t)p8;
                power_out[k + 9u]  = (int16_t)((p8 + p10) >> 1); power_out[k + 10u] = (int16_t)p10;
                power_out[k + 11u] = (int16_t)((p10 + p12) >> 1); power_out[k + 12u] = (int16_t)p12;
                power_out[k + 13u] = (int16_t)((p12 + p14) >> 1); power_out[k + 14u] = (int16_t)p14;
                power_out[k + 15u] = (int16_t)((p14 + p16) >> 1);
                power_sum += 8 * (p0 + p16);
            }
            {
                const int32_t p0 = power_out[half - 16u], p14 = power_out[half - 2u];
                power_sum += p0;
                for (uint32_t i = 1u; i < 14u; i++) {
                    const int16_t v = (int16_t)(p0 + (((p14 - p0) * (int32_t)i * 2341) >> 15));
                    power_out[half - 16u + i] = v;
                    power_sum += v;
                }
                power_out[half - 1u] = (int16_t)p14;
                power_sum += 2 * p14;
            }
            power_out[half] = power_out[half + 1u];
            power_sum += power_out[half];
            for (uint32_t k = half + 1u; k + 16u < n; k += 16u) {
                const int32_t p0 = power_out[k], p16 = power_out[k + 16u];
                const int32_t p8 = (p0 + p16) >> 1;
                const int32_t p4 = (p0 + p8) >> 1, p12 = (p8 + p16) >> 1;
                const int32_t p2 = (p0 + p4) >> 1, p6  = (p4 + p8) >> 1;
                const int32_t p10 = (p8 + p12) >> 1, p14 = (p12 + p16) >> 1;
                power_out[k + 1u]  = (int16_t)((p0 + p2) >> 1);  power_out[k + 2u]  = (int16_t)p2;
                power_out[k + 3u]  = (int16_t)((p2 + p4) >> 1);  power_out[k + 4u]  = (int16_t)p4;
                power_out[k + 5u]  = (int16_t)((p4 + p6) >> 1);  power_out[k + 6u]  = (int16_t)p6;
                power_out[k + 7u]  = (int16_t)((p6 + p8) >> 1);  power_out[k + 8u]  = (int16_t)p8;
                power_out[k + 9u]  = (int16_t)((p8 + p10) >> 1); power_out[k + 10u] = (int16_t)p10;
                power_out[k + 11u] = (int16_t)((p10 + p12) >> 1); power_out[k + 12u] = (int16_t)p12;
                power_out[k + 13u] = (int16_t)((p12 + p14) >> 1); power_out[k + 14u] = (int16_t)p14;
                power_out[k + 15u] = (int16_t)((p14 + p16) >> 1);
                power_sum += 8 * (p0 + p16);
            }
            {
                const int32_t p0 = power_out[n - 15u], p14 = power_out[n - 1u];
                power_sum += p0;
                for (uint32_t i = 1u; i < 14u; i++) {
                    const int16_t v = (int16_t)(p0 + (((p14 - p0) * (int32_t)i * 2341) >> 15));
                    power_out[n - 15u + i] = v;
                    power_sum += v;
                }
                power_sum += p14;
            }
        } else {
            for (uint32_t a = 0u; a < 4u; a++) {
                uint32_t *wa = warr[a];
                for (uint32_t k = 0u; k + 8u < half; k += 8u) fpvos_cp_interp_span8(wa, k);
                fpvos_cp_interp_span6(wa, half - 8u);
                {
                    const fpvos_cp_ci16 p1 = fpvos_cp_half_word(wa[half - 3u]);
                    const fpvos_cp_ci16 p2 = fpvos_cp_half_word(wa[half - 2u]);
                    wa[half - 1u] = fpvos_cp_pkhbt(fpvos_cp_sat16(2 * (int32_t)p2.i - p1.i),
                                                   fpvos_cp_sat16(2 * (int32_t)p2.q - p1.q));
                }
                for (uint32_t k = half + 1u; k + 8u < n; k += 8u) fpvos_cp_interp_span8(wa, k);
                fpvos_cp_interp_span6(wa, n - 7u);
                {
                    const fpvos_cp_ci16 p1 = fpvos_cp_half_word(wa[half + 1u]);
                    const fpvos_cp_ci16 p2 = fpvos_cp_half_word(wa[half + 2u]);
                    wa[half] = fpvos_cp_pkhbt(fpvos_cp_sat16(2 * (int32_t)p1.i - p2.i),
                                              fpvos_cp_sat16(2 * (int32_t)p1.q - p2.q));
                }
            }
            for (uint32_t k = 0u; k + 8u < half; k += 8u) {
                const int32_t p0 = power_out[k], p8 = power_out[k + 8u];
                const int32_t p4 = (p0 + p8) >> 1;
                const int32_t p2 = (p0 + p4) >> 1, p6 = (p4 + p8) >> 1;
                const int32_t p1 = (p0 + p2) >> 1, p3 = (p2 + p4) >> 1;
                const int32_t p5 = (p4 + p6) >> 1, p7 = (p6 + p8) >> 1;
                power_out[k + 1u] = (int16_t)p1; power_out[k + 2u] = (int16_t)p2;
                power_out[k + 3u] = (int16_t)p3; power_out[k + 4u] = (int16_t)p4;
                power_out[k + 5u] = (int16_t)p5; power_out[k + 6u] = (int16_t)p6;
                power_out[k + 7u] = (int16_t)p7;
                power_sum += p0 + p1 + p2 + p3 + p4 + p5 + p6 + p7;
            }
            {
                const int32_t p0 = power_out[half - 8u], p6 = power_out[half - 2u];
                power_sum += p0;
                for (uint32_t i = 1u; i < 6u; i++) {
                    const int16_t v = (int16_t)(p0 + (((p6 - p0) * (int32_t)i * 5461) >> 15));
                    power_out[half - 8u + i] = v;
                    power_sum += v;
                }
                power_out[half - 1u] = (int16_t)p6;
                power_sum += 2 * p6;
            }
            power_out[half] = power_out[half + 1u];
            power_sum += power_out[half];
            for (uint32_t k = half + 1u; k + 8u < n; k += 8u) {
                const int32_t p0 = power_out[k], p8 = power_out[k + 8u];
                const int32_t p4 = (p0 + p8) >> 1;
                const int32_t p2 = (p0 + p4) >> 1, p6 = (p4 + p8) >> 1;
                const int32_t p1 = (p0 + p2) >> 1, p3 = (p2 + p4) >> 1;
                const int32_t p5 = (p4 + p6) >> 1, p7 = (p6 + p8) >> 1;
                power_out[k + 1u] = (int16_t)p1; power_out[k + 2u] = (int16_t)p2;
                power_out[k + 3u] = (int16_t)p3; power_out[k + 4u] = (int16_t)p4;
                power_out[k + 5u] = (int16_t)p5; power_out[k + 6u] = (int16_t)p6;
                power_out[k + 7u] = (int16_t)p7;
                power_sum += p0 + p1 + p2 + p3 + p4 + p5 + p6 + p7;
            }
            {
                const int32_t p0 = power_out[n - 7u], p6 = power_out[n - 1u];
                power_sum += p0;
                for (uint32_t i = 1u; i < 6u; i++) {
                    const int16_t v = (int16_t)(p0 + (((p6 - p0) * (int32_t)i * 5461) >> 15));
                    power_out[n - 7u + i] = v;
                    power_sum += v;
                }
                power_sum += p6;
            }
        }
    } else {
        for (uint32_t k = 0u; k < n; k++) {
            int32_t hr[4], hi[4];
            for (uint32_t a = 0u; a < ants; a++) {
                hr[a] = st->h[a][k].i;
                hi[a] = st->h[a][k].q;
            }
            int32_t pk = 0;
            for (uint32_t a = 0u; a < ants; a++) {
                int32_t ur = 0, ui = 0;
                for (uint32_t b = 0u; b < ants; b++) {
                    ur += st->bq_re[a][b] * hr[b] - st->bq_im[a][b] * hi[b];
                    ui += st->bq_re[a][b] * hi[b] + st->bq_im[a][b] * hr[b];
                }
                int16_t wi, wq;
                if (sh > 0) {
                    wi = fpvos_cp_sat16((ur + rnd) >> sh);
                    wq = fpvos_cp_sat16((ui + rnd) >> sh);
                } else if (sh < 0) {
                    int32_t ls = -sh;
                    int32_t vr = (ur > (32767 >> ls)) ? 32767 : (ur < (-32768 >> ls)) ? -32768 : (ur << ls);
                    int32_t vq = (ui > (32767 >> ls)) ? 32767 : (ui < (-32768 >> ls)) ? -32768 : (ui << ls);
                    wi = (int16_t)vr;
                    wq = (int16_t)vq;
                } else {
                    wi = fpvos_cp_sat16(ur);
                    wq = fpvos_cp_sat16(ui);
                }
                w_out[a][k].i = wi;
                w_out[a][k].q = wq;
                int32_t contrib = (hr[a] * wi + hi[a] * wq) >> 15;
                pk += contrib;
                if (contrib > 0) ant_e[a] += (uint32_t)contrib;
            }
            for (uint32_t a = ants; a < FPVOS_CP_MRC_MAX_ANTS; a++) {
                if (w_out[a]) { w_out[a][k].i = 0; w_out[a][k].q = 0; }
            }
            if (pk < 0) pk = 0;
            if (pk > 32767) pk = 32767;
            power_out[k] = (int16_t)pk;
            power_sum += pk;
        }
    }

    if (share_q8) {
        uint32_t tot = ant_e[0] + ant_e[1] + ant_e[2] + ant_e[3];
        for (uint32_t a = 0u; a < 4u; a++) {
            share_q8[a] = (tot > 0u) ? ((ant_e[a] * 256u + (tot >> 1)) / tot) : 0u;
        }
    }
    return power_sum;
}

/* ---- Single-pass per-subcarrier 4-ant MRC/IRC combiner (bit-exact C ref for CEVA-XC OP_MRC4_COMBINE) ---- */

static inline void fpvos_cp_mrc_combine_row(const fpvos_cp_ci16 *const y_in[FPVOS_CP_MRC_MAX_ANTS],
                                            const fpvos_cp_ci16 *const w_in[FPVOS_CP_MRC_MAX_ANTS],
                                            uint32_t ants, uint32_t n_tones,
                                            fpvos_cp_ci16 *z_out) {
    for (uint32_t k = 0u; k < n_tones; k++) {
        int32_t re = 0, im = 0;
        for (uint32_t a = 0u; a < ants; a++) {
            fpvos_cp_ci16 p = fpvos_cp_mulc16(y_in[a][k], w_in[a][k]);
            re += p.i;
            im += p.q;
        }
        z_out[k].i = fpvos_cp_sat16(re);
        z_out[k].q = fpvos_cp_sat16(im);
    }
}

/* ---- Full burst header estimation + weight synthesis (runs on CP once per burst) ---- */

struct fpvos_cp_header_out {
    int32_t  signs;
    int32_t  slope[2];
    int32_t  power_sum;
    int32_t  along;
    int32_t  all;
    int32_t  rate;
    int32_t  less;
    int32_t  shift;
    int32_t  due;
    uint32_t share_q8[4];
    uint32_t irc_active;
};

/* Internal helper: combine raw 4-ant tone `i` with Q15 weights `w[0..3][i]` and rotate once by `conj(rot)`.
 * Mathematically equivalent to sum_a((y_a * conj(rot)) * conj(w_a)) with 4x fewer rotations and zero intermediate sat. */
static inline uint32_t fpvos_cp_combine_lead4(const uint32_t *y0, const uint32_t *y1,
                                              const uint32_t *y2, const uint32_t *y3,
                                              const uint32_t *w0, const uint32_t *w1,
                                              const uint32_t *w2, const uint32_t *w3,
                                              uint32_t i, uint32_t rot) {
    const uint32_t u0 = w0[i], u1 = w1[i], u2 = w2[i], u3 = w3[i];
    const int32_t re = (fpvos_cp_smuad(y0[i], u0) >> 15) + (fpvos_cp_smuad(y1[i], u1) >> 15)
                     + (fpvos_cp_smuad(y2[i], u2) >> 15) + (fpvos_cp_smuad(y3[i], u3) >> 15);
    const int32_t im = (fpvos_cp_smusdx(u0, y0[i]) >> 15) + (fpvos_cp_smusdx(u1, y1[i]) >> 15)
                     + (fpvos_cp_smusdx(u2, y2[i]) >> 15) + (fpvos_cp_smusdx(u3, y3[i]) >> 15);
    const int32_t ri = (int16_t)(rot & 0xffffu), rq = (int16_t)(rot >> 16);
    return fpvos_cp_pkhbt(fpvos_cp_sat16((re * ri + im * rq) >> 15),
                          fpvos_cp_sat16((im * ri - re * rq) >> 15));
}

static const uint16_t k_fpvos_cp_says20_idx[32] = {
    885, 929, 942, 994, 998, 1004, 1018, 1048, 1104, 1131, 1134, 1277, 1297, 1305, 1323, 1342,
    1359, 1361, 1405, 1409, 1430, 1434, 1461, 1469, 1479, 1486, 1495, 1620, 1628, 1644, 1680, 1710,
};

typedef uint32_t __attribute__((may_alias)) fpvos_cp_word; /* two int16 read as one word */

/* Which of the two symbols 0 is it? `first` has symbol 0 at the anchors by the signs `is`. By the right ones an anchor and the next one turn alike all over
 * the band, whatever the channel; by the wrong ones, or without a burst, they do not. Takes the other ones only if they clearly fit, and turns `first`
 * and `sum` over for them. Only after a burst that was not surely the air unit's: the data's symbols come as fast as they are taken, so what the header
 * takes longer is never made up for, and at 40 MHz there are some 0.2 ms to spare. (Until 2026-12-28 the whole estimate was made anew for the other
 * signs, and for the first ones again: 0.85 and 1.35 ms in place of 0.5, so a single lost burst cost four and a search.) */
static inline uint32_t fpvos_cp_pick_signs(const struct fpvos_cp_mrc_state *st, fpvos_cp_ci16 (*first)[FPVOS_CP_MRC_MAX_TONES],
                                           fpvos_cp_ci16 (*sum)[FPVOS_CP_MRC_MAX_TONES], uint32_t is, uint32_t stp) {
    const uint32_t n = st->tones, half = n >> 1;
    const int8_t *s = st->sym0[is], *o = st->sym0[is ^ 1u];
    int32_t re[2] = { 0, 0 }, im[2] = { 0, 0 }, all = 0; /* of the pairs that the other signs leave as they are, and of those that they turn over */
    uint32_t was[4] = { 0u, 0u, 0u, 0u };
    int turned = 0;
    for (uint32_t i = 0u; i < n; i += stp) {
        const uint32_t j = i + (i >= half ? 1u : 0u);
        const int turns = s[j] != o[j], k = turns != turned;
        int32_t r = 0, q = 0, p = 0;
        for (uint32_t a = 0u; a < 4u; a++) {
            const uint32_t v = *(const fpvos_cp_word *)(const void *)&first[a][j];
            r += fpvos_cp_smuad(was[a], v) >> 10;
            q += fpvos_cp_smusdx(was[a], v) >> 10;
            p += fpvos_cp_smuad(v, v) >> 10;
            was[a] = v;
        }
        re[k] += r, im[k] += q, all += p;
        turned = turns;
    }
    const float r0 = (float)(re[0] + re[1]), q0 = (float)(im[0] + im[1]), r1 = (float)(re[0] - re[1]), q1 = (float)(im[0] - im[1]), whole = (float)all;
    const float by_is = r0 * r0 + q0 * q0, by_other = r1 * r1 + q1 * q1;
    if (!(by_other > 1.5f * by_is && by_other > 0.06f * whole * whole)) return is; /* a quarter of it: noise alone gets to a twentieth */
    for (uint32_t a = 0u; a < 4u; a++) {
        for (uint32_t i = 0u; i < n; i += stp) {
            const uint32_t j = i + (i >= half ? 1u : 0u);
            if (s[j] == o[j]) continue;
            fpvos_cp_word *f = (fpvos_cp_word *)(void *)&first[a][j];
            *f = fpvos_cp_qsub16(0u, *f);
            *(fpvos_cp_word *)(void *)&sum[a][j] = *f;
        }
    }
    return is ^ 1u;
}

/* Bits `from` to `to` of a hop's message, the antennas combined: to said[1] */
static inline void fpvos_cp_said_hop(uint32_t m, const fpvos_cp_ci16 *const y1[4], const fpvos_cp_ci16 *const w[4], uint32_t lead1, uint32_t *so1, uint32_t from, uint32_t to) {
    const uint32_t *y1_0 = (const uint32_t *)(const void *)y1[0], *y1_1 = (const uint32_t *)(const void *)y1[1];
    const uint32_t *y1_2 = (const uint32_t *)(const void *)y1[2], *y1_3 = (const uint32_t *)(const void *)y1[3];
    const uint32_t *w0 = (const uint32_t *)(const void *)w[0], *w1 = (const uint32_t *)(const void *)w[1];
    const uint32_t *w2 = (const uint32_t *)(const void *)w[2], *w3 = (const uint32_t *)(const void *)w[3];
    const uint16_t (*at)[4] = fpvos_hop_places(5u * m);
    for (uint32_t b = from; b < to; b++) {
        for (uint32_t c = 0u; c < FPVOS_HOP_COPIES; c++) {
            const uint32_t idx = at[b][c] & 0x7fffu;
            so1[idx] = fpvos_cp_combine_lead4(y1_0, y1_1, y1_2, y1_3, w0, w1, w2, w3, idx, lead1);
        }
    }
}

/* Internal helper: run channel estimation for one sym0 sign table (0 or 1).
 * For ants==4, operates strictly on the 864 active sym0 tones (even below DC, odd above DC)
 * for LEAD[0..2], BPSK voting, and 3-tap step-4 channel smoothing (~0.5 ms total on 624 MHz CP). */
static inline void fpvos_cp_est_header_once(struct fpvos_cp_mrc_state *st,
                                            const fpvos_cp_ci16 *const y_raw[3][FPVOS_CP_MRC_MAX_ANTS],
                                            const uint32_t lead[3],
                                            const fpvos_cp_ci16 *const head12[2][FPVOS_CP_MRC_MAX_ANTS],
                                            uint32_t signs, uint32_t said_mask,
                                            fpvos_cp_ci16 *w_out[FPVOS_CP_MRC_MAX_ANTS],
                                            int16_t *power_out,
                                            fpvos_cp_ci16 *said_out[3],
                                            struct fpvos_cp_header_out *res) {
    const uint32_t n = st->tones, half = n >> 1, ants = st->ants;
    fpvos_cp_ci16 (*first)[FPVOS_CP_MRC_MAX_TONES] = st->scratch_first;
    fpvos_cp_ci16 (*h0)[FPVOS_CP_MRC_MAX_TONES]    = st->scratch_h0;
    fpvos_cp_ci16 (*sum)[FPVOS_CP_MRC_MAX_TONES]   = st->scratch_sum;

    /* 1. Initial channel estimate per antenna from symbol 0 (fused LEAD[0] * sym0_ref on anchor tones only). */
    const int32_t l0i = (int16_t)(lead[0] & 0xffffu), l0q = (int16_t)(lead[0] >> 16);
    const int16_t p0i = (int16_t)((l0i * FPVOS_BURST_SYM0_RE - l0q * FPVOS_BURST_SYM0_IM) >> 15);
    const int16_t p0q = (int16_t)((l0i * FPVOS_BURST_SYM0_IM + l0q * FPVOS_BURST_SYM0_RE) >> 15);
    const uint32_t ref_pos = fpvos_cp_pack(p0i, p0q);
    const uint32_t ref_neg = fpvos_cp_pack((int16_t)(-p0i), (int16_t)(-p0q));
    const int8_t *s0 = st->sym0[signs];
    const int fast4 = (ants == 4u && n >= 64u && (n & 15u) == 0u);
    const uint32_t stp = (n >= 1024u) ? 16u : 8u;

    const int diag = !st->irc_active;
    if (fast4) {
        /* 1. Only pre-load sym0 anchors when signs are not yet sure (skipped 99.9% of bursts!). */
        const uint32_t *y0_0 = (const uint32_t *)(const void *)y_raw[0][0];
        const uint32_t *y0_1 = (const uint32_t *)(const void *)y_raw[0][1];
        const uint32_t *y0_2 = (const uint32_t *)(const void *)y_raw[0][2];
        const uint32_t *y0_3 = (const uint32_t *)(const void *)y_raw[0][3];
        const uint32_t *y1_0 = (const uint32_t *)(const void *)y_raw[1][0];
        const uint32_t *y1_1 = (const uint32_t *)(const void *)y_raw[1][1];
        const uint32_t *y1_2 = (const uint32_t *)(const void *)y_raw[1][2];
        const uint32_t *y1_3 = (const uint32_t *)(const void *)y_raw[1][3];
        const uint32_t *y2_0 = (const uint32_t *)(const void *)y_raw[2][0];
        const uint32_t *y2_1 = (const uint32_t *)(const void *)y_raw[2][1];
        const uint32_t *y2_2 = (const uint32_t *)(const void *)y_raw[2][2];
        const uint32_t *y2_3 = (const uint32_t *)(const void *)y_raw[2][3];
        uint32_t *fa0 = (uint32_t *)(void *)first[0], *fa1 = (uint32_t *)(void *)first[1];
        uint32_t *fa2 = (uint32_t *)(void *)first[2], *fa3 = (uint32_t *)(void *)first[3];
        if (!st->sure || st->signs != signs) {
            for (uint32_t i = 0u; i < half; i += stp) {
                const uint32_t r = s0[i] > 0 ? ref_pos : ref_neg;
                fa0[i] = fpvos_cp_mulc16_u(y0_0[i], r); fa1[i] = fpvos_cp_mulc16_u(y0_1[i], r);
                fa2[i] = fpvos_cp_mulc16_u(y0_2[i], r); fa3[i] = fpvos_cp_mulc16_u(y0_3[i], r);
            }
            for (uint32_t i = half + 1u; i < n; i += stp) {
                const uint32_t r = s0[i] > 0 ? ref_pos : ref_neg;
                fa0[i] = fpvos_cp_mulc16_u(y0_0[i], r); fa1[i] = fpvos_cp_mulc16_u(y0_1[i], r);
                fa2[i] = fpvos_cp_mulc16_u(y0_2[i], r); fa3[i] = fpvos_cp_mulc16_u(y0_3[i], r);
            }
            signs = fpvos_cp_pick_signs(st, first, sum, signs, stp);
            s0 = st->sym0[signs];
        }

        /* 2. Burst-loaded (LDMIA) per-anchor local smoother + 4-ant BPSK vote at the 110 exact anchors:
         *    - sym0: 5-word LDMIA per antenna over active tones (c-2, c, c+2)
         *    - sym1 & sym2: 3-word LDMIA per antenna over contiguous tones (c-1, c, c+1) so both even
         *      and odd tones are averaged with minimal phase-slope rolloff and 1 AXI burst per antenna!
         *    - 32-bit int32 accumulation for v0 + sm12 prevents any 16-bit QADD16 clipping at high power. */
        uint16_t anc[128];
        const uint32_t na = fpvos_cp_build_anchors(n, stp, anc);
        const uint32_t ld1 = lead[1], ld2 = lead[2];
        const uint32_t q00 = st->q_q12_conj[0][0], q01 = st->q_q12_conj[0][1], q02 = st->q_q12_conj[0][2], q03 = st->q_q12_conj[0][3];
        const uint32_t q10 = st->q_q12_conj[1][0], q11 = st->q_q12_conj[1][1], q12 = st->q_q12_conj[1][2], q13 = st->q_q12_conj[1][3];
        const uint32_t q20 = st->q_q12_conj[2][0], q21 = st->q_q12_conj[2][1], q22 = st->q_q12_conj[2][2], q23 = st->q_q12_conj[2][3];
        const uint32_t q30 = st->q_q12_conj[3][0], q31 = st->q_q12_conj[3][1], q32 = st->q_q12_conj[3][2], q33 = st->q_q12_conj[3][3];
        const int32_t d0 = st->q_q12_re[0][0], d1 = st->q_q12_re[1][1], d2 = st->q_q12_re[2][2], d3 = st->q_q12_re[3][3];
        uint32_t *ch0 = (uint32_t *)(void *)st->h[0], *ch1 = (uint32_t *)(void *)st->h[1];
        uint32_t *ch2 = (uint32_t *)(void *)st->h[2], *ch3 = (uint32_t *)(void *)st->h[3];

        for (uint32_t ai = 0u; ai < na; ai++) {
            const uint32_t c = anc[ai];
            const uint32_t lo = (c < half) ? 0u : (half + 1u);
            const uint32_t hi = (c < half) ? (half - 2u) : (n - 1u);
            const int is_end = (c == lo || c == hi);
            const uint32_t b0 = !is_end ? (c - 2u) : (c == lo ? c : (c - 4u));
            uint32_t raw0[4][5];
            fpvos_cp_load5(y0_0 + b0, raw0[0]);
            fpvos_cp_load5(y0_1 + b0, raw0[1]);
            fpvos_cp_load5(y0_2 + b0, raw0[2]);
            fpvos_cp_load5(y0_3 + b0, raw0[3]);

            /* Active sym0 taps: interior {0,2,4} = {c-2,c,c+2}; lo {0,2,4} = {c,c+2,c+4}; hi {4,2,0} = {c,c-2,c-4}. */
            const uint32_t p_off[3] = {
                (is_end && c == hi) ? 4u : 0u,
                2u,
                (is_end && c == hi) ? 0u : 4u
            };
            uint32_t f_loc[3][4];
            for (uint32_t m = 0u; m < 3u; m++) {
                const uint32_t off = p_off[m];
                const uint32_t ref = s0[b0 + off] > 0 ? ref_pos : ref_neg;
                f_loc[m][0] = fpvos_cp_mulc16_u(raw0[0][off], ref);
                f_loc[m][1] = fpvos_cp_mulc16_u(raw0[1][off], ref);
                f_loc[m][2] = fpvos_cp_mulc16_u(raw0[2][off], ref);
                f_loc[m][3] = fpvos_cp_mulc16_u(raw0[3][off], ref);
            }
            /* Save anchor sym0 into first[0..3][c] for Step 4a coherence (zero extra SHARERAM reads!). */
            const uint32_t cm = is_end ? 0u : 1u;
            fa0[c] = f_loc[cm][0]; fa1[c] = f_loc[cm][1];
            fa2[c] = f_loc[cm][2]; fa3[c] = f_loc[cm][3];

            /* Smoothed sym0 reference at anchor c for joint 4-ant BPSK voting */
            uint32_t v0, v1, v2, v3;
            if (!is_end) {
                v0 = fpvos_cp_shadd16(f_loc[1][0], fpvos_cp_shadd16(f_loc[0][0], f_loc[2][0]));
                v1 = fpvos_cp_shadd16(f_loc[1][1], fpvos_cp_shadd16(f_loc[0][1], f_loc[2][1]));
                v2 = fpvos_cp_shadd16(f_loc[1][2], fpvos_cp_shadd16(f_loc[0][2], f_loc[2][2]));
                v3 = fpvos_cp_shadd16(f_loc[1][3], fpvos_cp_shadd16(f_loc[0][3], f_loc[2][3]));
            } else {
                v0 = fpvos_cp_smooth3_end(f_loc[0][0], f_loc[1][0], f_loc[2][0]);
                v1 = fpvos_cp_smooth3_end(f_loc[0][1], f_loc[1][1], f_loc[2][1]);
                v2 = fpvos_cp_smooth3_end(f_loc[0][2], f_loc[1][2], f_loc[2][2]);
                v3 = fpvos_cp_smooth3_end(f_loc[0][3], f_loc[1][3], f_loc[2][3]);
            }
            uint32_t u0, u1, u2, u3;
            if (diag) {
                u0 = fpvos_cp_pkhbt(fpvos_cp_sat16((d0 * (int16_t)(v0 & 0xffffu)) >> 13), fpvos_cp_sat16((d0 * (int16_t)(v0 >> 16)) >> 13));
                u1 = fpvos_cp_pkhbt(fpvos_cp_sat16((d1 * (int16_t)(v1 & 0xffffu)) >> 13), fpvos_cp_sat16((d1 * (int16_t)(v1 >> 16)) >> 13));
                u2 = fpvos_cp_pkhbt(fpvos_cp_sat16((d2 * (int16_t)(v2 & 0xffffu)) >> 13), fpvos_cp_sat16((d2 * (int16_t)(v2 >> 16)) >> 13));
                u3 = fpvos_cp_pkhbt(fpvos_cp_sat16((d3 * (int16_t)(v3 & 0xffffu)) >> 13), fpvos_cp_sat16((d3 * (int16_t)(v3 >> 16)) >> 13));
            } else {
                int32_t ur, ui;
                ur = fpvos_cp_smlad(q03, v3, fpvos_cp_smlad(q02, v2, fpvos_cp_smlad(q01, v1, fpvos_cp_smuad(q00, v0))));
                ui = fpvos_cp_smlsdx(q03, v3, fpvos_cp_smlsdx(q02, v2, fpvos_cp_smlsdx(q01, v1, fpvos_cp_smusdx(q00, v0))));
                u0 = fpvos_cp_pkhbt(fpvos_cp_sat16(ur >> 13), fpvos_cp_sat16(ui >> 13));
                ur = fpvos_cp_smlad(q13, v3, fpvos_cp_smlad(q12, v2, fpvos_cp_smlad(q11, v1, fpvos_cp_smuad(q10, v0))));
                ui = fpvos_cp_smlsdx(q13, v3, fpvos_cp_smlsdx(q12, v2, fpvos_cp_smlsdx(q11, v1, fpvos_cp_smusdx(q10, v0))));
                u1 = fpvos_cp_pkhbt(fpvos_cp_sat16(ur >> 13), fpvos_cp_sat16(ui >> 13));
                ur = fpvos_cp_smlad(q23, v3, fpvos_cp_smlad(q22, v2, fpvos_cp_smlad(q21, v1, fpvos_cp_smuad(q20, v0))));
                ui = fpvos_cp_smlsdx(q23, v3, fpvos_cp_smlsdx(q22, v2, fpvos_cp_smlsdx(q21, v1, fpvos_cp_smusdx(q20, v0))));
                u2 = fpvos_cp_pkhbt(fpvos_cp_sat16(ur >> 13), fpvos_cp_sat16(ui >> 13));
                ur = fpvos_cp_smlad(q33, v3, fpvos_cp_smlad(q32, v2, fpvos_cp_smlad(q31, v1, fpvos_cp_smuad(q30, v0))));
                ui = fpvos_cp_smlsdx(q33, v3, fpvos_cp_smlsdx(q32, v2, fpvos_cp_smlsdx(q31, v1, fpvos_cp_smusdx(q30, v0))));
                u3 = fpvos_cp_pkhbt(fpvos_cp_sat16(ur >> 13), fpvos_cp_sat16(ui >> 13));
            }

            /* Burst-load 3 contiguous tones of sym1 & sym2 (c-1, c, c+1; or c, c+1, c+2 / c-2, c-1, c at ends). */
            const uint32_t b12 = !is_end ? (c - 1u) : (c == lo ? c : (c - 2u));
            uint32_t raw1[4][3], raw2[4][3];
            fpvos_cp_load3(y1_0 + b12, raw1[0]);
            fpvos_cp_load3(y1_1 + b12, raw1[1]);
            fpvos_cp_load3(y1_2 + b12, raw1[2]);
            fpvos_cp_load3(y1_3 + b12, raw1[3]);
            fpvos_cp_load3(y2_0 + b12, raw2[0]);
            fpvos_cp_load3(y2_1 + b12, raw2[1]);
            fpvos_cp_load3(y2_2 + b12, raw2[2]);
            fpvos_cp_load3(y2_3 + b12, raw2[3]);

            const uint32_t s_off[3] = {
                (is_end && c == hi) ? 2u : 0u,
                1u,
                (is_end && c == hi) ? 0u : 2u
            };
            int32_t s12_i[3][4], s12_q[3][4];
            for (uint32_t m = 0u; m < 3u; m++) {
                const uint32_t off = s_off[m];
                const uint32_t a0 = fpvos_cp_mulc16_u(raw1[0][off], ld1), a1 = fpvos_cp_mulc16_u(raw1[1][off], ld1);
                const uint32_t a2 = fpvos_cp_mulc16_u(raw1[2][off], ld1), a3 = fpvos_cp_mulc16_u(raw1[3][off], ld1);
                const int32_t v_1 = (fpvos_cp_smuad(a0, u0) >> 2) + (fpvos_cp_smuad(a1, u1) >> 2)
                                  + (fpvos_cp_smuad(a2, u2) >> 2) + (fpvos_cp_smuad(a3, u3) >> 2);
                const uint32_t b0v = fpvos_cp_mulc16_u(raw2[0][off], ld2), b1v = fpvos_cp_mulc16_u(raw2[1][off], ld2);
                const uint32_t b2v = fpvos_cp_mulc16_u(raw2[2][off], ld2), b3v = fpvos_cp_mulc16_u(raw2[3][off], ld2);
                const int32_t v_2 = (fpvos_cp_smuad(b0v, u0) >> 2) + (fpvos_cp_smuad(b1v, u1) >> 2)
                                  + (fpvos_cp_smuad(b2v, u2) >> 2) + (fpvos_cp_smuad(b3v, u3) >> 2);
                const uint32_t aa[4] = { a0, a1, a2, a3 };
                const uint32_t bb[4] = { b0v, b1v, b2v, b3v };
                for (uint32_t a = 0u; a < 4u; a++) {
                    int32_t ri = (int16_t)(aa[a] & 0xffffu), rq = (int16_t)(aa[a] >> 16);
                    if (v_1 < 0) { ri = -ri; rq = -rq; }
                    int32_t bi = (int16_t)(bb[a] & 0xffffu), bq = (int16_t)(bb[a] >> 16);
                    if (v_2 < 0) { ri -= bi; rq -= bq; } else { ri += bi; rq += bq; }
                    s12_i[m][a] = ri;
                    s12_q[m][a] = rq;
                }
            }
            /* Combine smoothed sym0 + smoothed sym1+sym2 in 32-bit int32 (zero intermediate QADD16 clipping),
             * scaled by 3 - sqrt(2) = 25982 / 16384 (exact smooth11 amplitude match). */
            const uint32_t v_arr[4] = { v0, v1, v2, v3 };
            uint32_t *ch_a[4] = { ch0, ch1, ch2, ch3 };
            for (uint32_t a = 0u; a < 4u; a++) {
                int32_t sm12_i, sm12_q;
                if (!is_end) {
                    sm12_i = (s12_i[0][a] + 2 * s12_i[1][a] + s12_i[2][a]) >> 2;
                    sm12_q = (s12_q[0][a] + 2 * s12_q[1][a] + s12_q[2][a]) >> 2;
                } else {
                    sm12_i = ((5 * s12_i[0][a] + 2 * s12_i[1][a] - s12_i[2][a]) * 5461) >> 15;
                    sm12_q = ((5 * s12_q[0][a] + 2 * s12_q[1][a] - s12_q[2][a]) * 5461) >> 15;
                }
                const int32_t tot_i = (int16_t)(v_arr[a] & 0xffffu) + sm12_i;
                const int32_t tot_q = (int16_t)(v_arr[a] >> 16) + sm12_q;
                const int16_t vi = fpvos_cp_sat16((tot_i * 25982) >> 14);
                const int16_t vq = fpvos_cp_sat16((tot_q * 25982) >> 14);
                ch_a[a][c] = fpvos_cp_pkhbt(vi, vq);
            }
        }
    } else {
        for (uint32_t a = 0u; a < ants; a++) {
            const uint32_t *h0in = (const uint32_t *)(const void *)y_raw[0][a];
            uint32_t *fa = (uint32_t *)(void *)first[a];
            uint32_t *sa = (uint32_t *)(void *)sum[a];
            for (uint32_t i = 0u; i < n; i++) {
                const int32_t sg = s0[i];
                if (sg == 0) {
                    fa[i] = 0u;
                    sa[i] = 0u;
                } else {
                    const uint32_t v = fpvos_cp_mulc16_u(h0in[i], sg > 0 ? ref_pos : ref_neg);
                    fa[i] = v;
                    sa[i] = v;
                }
            }
            fpvos_cp_smooth11_sym0_step4(first[a], h0[a], n);
        }
        for (uint32_t i = 0u; i < n; i++) {
            const uint32_t ei = i & ~3u;
            int32_t u0r[4], u0i[4];
            if (diag) {
                for (uint32_t a = 0u; a < ants; a++) {
                    const int32_t qd = st->q_q12_re[a][a];
                    u0r[a] = (qd * (int32_t)h0[a][ei].i) >> 12;
                    u0i[a] = (qd * (int32_t)h0[a][ei].q) >> 12;
                }
            } else {
                for (uint32_t a = 0u; a < ants; a++) {
                    const int32_t *qr = st->q_q12_re[a], *qi = st->q_q12_im[a];
                    int32_t ur = 0, ui = 0;
                    for (uint32_t b = 0u; b < ants; b++) {
                        const int32_t hr = h0[b][ei].i, hi = h0[b][ei].q;
                        ur += qr[b] * hr - qi[b] * hi;
                        ui += qr[b] * hi + qi[b] * hr;
                    }
                    u0r[a] = ur >> 12;
                    u0i[a] = ui >> 12;
                }
            }
            for (uint32_t s = 0u; s < 2u; s++) {
                int64_t vote = 0;
                for (uint32_t a = 0u; a < ants; a++) {
                    vote += (int64_t)head12[s][a][i].i * u0r[a] + (int64_t)head12[s][a][i].q * u0i[a];
                }
                const int neg = (vote < 0) ? 1 : 0;
                for (uint32_t a = 0u; a < ants; a++) {
                    int32_t vi = head12[s][a][i].i;
                    int32_t vq = head12[s][a][i].q;
                    if (neg) { vi = -vi; vq = -vq; }
                    sum[a][i].i = fpvos_cp_sat16((int32_t)sum[a][i].i + vi);
                    sum[a][i].q = fpvos_cp_sat16((int32_t)sum[a][i].q + vq);
                }
            }
        }
        for (uint32_t a = 0u; a < ants; a++) {
            fpvos_cp_smooth11_step4(sum[a], st->h[a], n, 1);
        }
    }

    /* 3. Synthesize per-subcarrier Q15 MRC/IRC weights W[a][k] + effective power[k]. */
    res->power_sum = fpvos_cp_synth_weights(st, 1, w_out, power_out, res->share_q8);

    /* 4. Combined header symbols `said[0..2]` (exact tones needed by AP sway/half/says/marks)
     *    + tone-to-tone slope + sym0 coherence (`along`/`all`). */
    int32_t slope_r = 0, slope_i = 0, along = 0, all = 0;
    if (fast4) {
        const uint32_t *w0 = (const uint32_t *)(const void *)w_out[0];
        const uint32_t *w1 = (const uint32_t *)(const void *)w_out[1];
        const uint32_t *w2 = (const uint32_t *)(const void *)w_out[2];
        const uint32_t *w3 = (const uint32_t *)(const void *)w_out[3];
        const uint32_t *f0 = (const uint32_t *)(const void *)first[0];
        const uint32_t *f1 = (const uint32_t *)(const void *)first[1];
        const uint32_t *f2 = (const uint32_t *)(const void *)first[2];
        const uint32_t *f3 = (const uint32_t *)(const void *)first[3];
        const uint32_t *ch0 = (const uint32_t *)(const void *)st->h[0];
        const uint32_t *ch1 = (const uint32_t *)(const void *)st->h[1];
        const uint32_t *ch2 = (const uint32_t *)(const void *)st->h[2];
        const uint32_t *ch3 = (const uint32_t *)(const void *)st->h[3];
        uint32_t *so0 = (said_out && said_out[0]) ? (uint32_t *)(void *)said_out[0] : NULL;
        uint32_t *so1 = (said_out && said_out[1]) ? (uint32_t *)(void *)said_out[1] : NULL;
        uint32_t *so2 = (said_out && said_out[2]) ? (uint32_t *)(void *)said_out[2] : NULL;

        /* 4a. Symbol 0 coherence (108 main anchors) + exact same-half 1-tone channel slope (106 spans). */
        for (uint32_t i = 0u; i < n; i += stp) {
            const uint32_t j = i + (i >= half ? 1u : 0u);
            const uint32_t u0 = w0[j], u1 = w1[j], u2 = w2[j], u3 = w3[j];
            const int32_t r0 = (fpvos_cp_smuad(f0[j], u0) >> 15) + (fpvos_cp_smuad(f1[j], u1) >> 15)
                             + (fpvos_cp_smuad(f2[j], u2) >> 15) + (fpvos_cp_smuad(f3[j], u3) >> 15);
            const int32_t q0 = (fpvos_cp_smusdx(u0, f0[j]) >> 15) + (fpvos_cp_smusdx(u1, f1[j]) >> 15)
                             + (fpvos_cp_smusdx(u2, f2[j]) >> 15) + (fpvos_cp_smusdx(u3, f3[j]) >> 15);
            const int16_t zi = fpvos_cp_sat16(r0), zq = fpvos_cp_sat16(q0);
            if (so0) so0[j] = fpvos_cp_pkhbt(zi, zq);
            along += zi;
            all += (zi < 0 ? -zi : zi) + (zq < 0 ? -zq : zq);
            const uint32_t limit = (i < half) ? half : n;
            if (j + stp < limit) {
                /* Exact same-half H[j+1] via 3- or 4-cycle SHADD16 linear step from span [j, j+stp]. */
                const uint32_t a0 = ch0[j], a1 = ch1[j], a2 = ch2[j], a3 = ch3[j];
                uint32_t n0 = fpvos_cp_shadd16(a0, fpvos_cp_shadd16(a0, fpvos_cp_shadd16(a0, ch0[j + stp])));
                uint32_t n1 = fpvos_cp_shadd16(a1, fpvos_cp_shadd16(a1, fpvos_cp_shadd16(a1, ch1[j + stp])));
                uint32_t n2 = fpvos_cp_shadd16(a2, fpvos_cp_shadd16(a2, fpvos_cp_shadd16(a2, ch2[j + stp])));
                uint32_t n3 = fpvos_cp_shadd16(a3, fpvos_cp_shadd16(a3, fpvos_cp_shadd16(a3, ch3[j + stp])));
                if (stp == 16u) {
                    n0 = fpvos_cp_shadd16(a0, n0); n1 = fpvos_cp_shadd16(a1, n1);
                    n2 = fpvos_cp_shadd16(a2, n2); n3 = fpvos_cp_shadd16(a3, n3);
                }
                slope_r += (fpvos_cp_smuad(n0, u0) >> 15) + (fpvos_cp_smuad(n1, u1) >> 15)
                         + (fpvos_cp_smuad(n2, u2) >> 15) + (fpvos_cp_smuad(n3, u3) >> 15);
                slope_i += (fpvos_cp_smusdx(u0, n0) >> 15) + (fpvos_cp_smusdx(u1, n1) >> 15)
                         + (fpvos_cp_smusdx(u2, n2) >> 15) + (fpvos_cp_smusdx(u3, n3) >> 15);
            }
        }
        along *= (int32_t)(stp >> 1);
        all *= (int32_t)(stp >> 1);
        slope_r *= (int32_t)stp;
        slope_i *= (int32_t)stp;

        /* 4b. Sparse said[0..2]: combine raw y_head[s][0..3] with W[0..3] first, then rotate ONCE by lead[s]! */
        if (so1 && so2) {
            const uint32_t *y0_0 = (const uint32_t *)(const void *)y_raw[0][0];
            const uint32_t *y0_1 = (const uint32_t *)(const void *)y_raw[0][1];
            const uint32_t *y0_2 = (const uint32_t *)(const void *)y_raw[0][2];
            const uint32_t *y0_3 = (const uint32_t *)(const void *)y_raw[0][3];
            const uint32_t *y1_0 = (const uint32_t *)(const void *)y_raw[1][0];
            const uint32_t *y1_1 = (const uint32_t *)(const void *)y_raw[1][1];
            const uint32_t *y1_2 = (const uint32_t *)(const void *)y_raw[1][2];
            const uint32_t *y1_3 = (const uint32_t *)(const void *)y_raw[1][3];
            const uint32_t *y2_0 = (const uint32_t *)(const void *)y_raw[2][0];
            const uint32_t *y2_1 = (const uint32_t *)(const void *)y_raw[2][1];
            const uint32_t *y2_2 = (const uint32_t *)(const void *)y_raw[2][2];
            const uint32_t *y2_3 = (const uint32_t *)(const void *)y_raw[2][3];
            const uint32_t ld1 = lead[1], ld2 = lead[2];
            for (uint32_t k = 0u; k < st->n_marks; k++) {
                const uint32_t at = st->marks[k].at;
                if (at < n) so1[at] = fpvos_cp_combine_lead4(y1_0, y1_1, y1_2, y1_3, w0, w1, w2, w3, at, ld1);
                else        so2[at - n] = fpvos_cp_combine_lead4(y2_0, y2_1, y2_2, y2_3, w0, w1, w2, w3, at - n, ld2);
            }
            if (said_mask & FPVOS_CP_SAID_SWAY) {
                for (uint32_t j = 0u; j < 96u; j++) {
                    uint32_t idx = (j * (n / 96u)) & ~1u;
                    if (idx >= half) idx++;
                    if (idx < n) {
                        if (so0) so0[idx] = fpvos_cp_combine_lead4(y0_0, y0_1, y0_2, y0_3, w0, w1, w2, w3, idx,
                                                                   s0[idx] > 0 ? ref_pos : ref_neg);
                        so1[idx] = fpvos_cp_combine_lead4(y1_0, y1_1, y1_2, y1_3, w0, w1, w2, w3, idx, ld1);
                        so2[idx] = fpvos_cp_combine_lead4(y2_0, y2_1, y2_2, y2_3, w0, w1, w2, w3, idx, ld2);
                    }
                }
            }
            if (said_mask & FPVOS_CP_SAID_HALF) {
                const uint32_t half_base = 225u * st->m;
                for (uint32_t idx = half_base; idx < half_base + 128u && idx < n; idx++) {
                    so1[idx] = fpvos_cp_combine_lead4(y1_0, y1_1, y1_2, y1_3, w0, w1, w2, w3, idx, ld1);
                }
            }
            if ((said_mask & FPVOS_CP_SAID_SAYS) && st->m == 4u) {
                for (uint32_t j = 0u; j < 32u; j++) {
                    const uint32_t idx = k_fpvos_cp_says20_idx[j];
                    so1[idx] = fpvos_cp_combine_lead4(y1_0, y1_1, y1_2, y1_3, w0, w1, w2, w3, idx, ld1);
                }
            }
            if (said_mask & FPVOS_CP_SAID_HOP) {
                const fpvos_cp_ci16 *const w[4] = { w_out[0], w_out[1], w_out[2], w_out[3] };
                fpvos_cp_said_hop(st->m, y_raw[1], w, ld1, so1, 8u, 12u);
                if (!(said_mask & FPVOS_CP_SAID_HOP_LATER) && fpvos_hop_command(5u * st->m, so1) == FPVOS_HOP_COMMAND)
                    fpvos_cp_said_hop(st->m, y_raw[1], w, ld1, so1, 0u, FPVOS_HOP_BITS);
            }
        }
    } else {
        for (uint32_t i = 0u; i < n; i++) {
            int32_t s0r = 0, s0i = 0, s1r = 0, s1i = 0, s2r = 0, s2i = 0;
            int32_t slr = 0, sli = 0;
            for (uint32_t a = 0u; a < ants; a++) {
                const fpvos_cp_ci16 w = w_out[a][i];
                const fpvos_cp_ci16 p0 = fpvos_cp_mulc16(first[a][i], w);
                const fpvos_cp_ci16 p1 = fpvos_cp_mulc16(head12[0][a][i], w);
                const fpvos_cp_ci16 p2 = fpvos_cp_mulc16(head12[1][a][i], w);
                s0r += p0.i; s0i += p0.q;
                s1r += p1.i; s1i += p1.q;
                s2r += p2.i; s2i += p2.q;
                if (i + 1u < n) {
                    const fpvos_cp_ci16 sl = fpvos_cp_mulc16(st->h[a][i + 1u], w);
                    slr += sl.i;
                    sli += sl.q;
                }
            }
            fpvos_cp_ci16 z0 = { fpvos_cp_sat16(s0r), fpvos_cp_sat16(s0i) };
            fpvos_cp_ci16 z1 = { fpvos_cp_sat16(s1r), fpvos_cp_sat16(s1i) };
            fpvos_cp_ci16 z2 = { fpvos_cp_sat16(s2r), fpvos_cp_sat16(s2i) };
            if (said_out && said_out[0]) said_out[0][i] = z0;
            if (said_out && said_out[1]) said_out[1][i] = z1;
            if (said_out && said_out[2]) said_out[2][i] = z2;
            slope_r += slr;
            slope_i += sli;
            along += z0.i;
            all += (z0.i < 0 ? -z0.i : z0.i) + (z0.q < 0 ? -z0.q : z0.q);
        }
    }
    res->signs = (int32_t)signs;
    res->slope[0] = slope_r;
    res->slope[1] = slope_i;
    res->along = along;
    res->all = all;
}

static inline void fpvos_cp_mrc_header_ex(struct fpvos_cp_mrc_state *st,
                                          const fpvos_cp_ci16 *const y_head[3][FPVOS_CP_MRC_MAX_ANTS],
                                          const uint32_t lead[3],
                                          const fpvos_comb_cov *quiet,
                                          uint32_t ants, uint32_t clip_mask, int irc_en,
                                          uint32_t signs_hint, uint32_t rates_mask,
                                          uint32_t said_mask,
                                          fpvos_cp_ci16 *w_out[FPVOS_CP_MRC_MAX_ANTS],
                                          int16_t *power_out,
                                          fpvos_cp_ci16 *said_out[3],
                                          struct fpvos_cp_header_out *res) {
    const uint32_t n = st->tones;
    if (ants < 1u) ants = 1u;
    if (ants > FPVOS_CP_MRC_MAX_ANTS) ants = FPVOS_CP_MRC_MAX_ANTS;
    st->ants = ants;
    st->excl_mask = clip_mask;
    st->irc_active = fpvos_cp_build_precision(quiet, ants, clip_mask, irc_en, st->q_re, st->q_im);
    fpvos_cp_quantize_q(st);
    res->irc_active = st->irc_active;

    /* Apply header symbol phase LEAD[1..2] into scratch_head for non-fast4 paths (fast4 rotates in registers). */
    const fpvos_cp_ci16 *head12[2][FPVOS_CP_MRC_MAX_ANTS];
    const int fast4 = (ants == 4u && n >= 64u && (n & 15u) == 0u);
    if (!fast4) {
        for (uint32_t s = 1u; s < 3u; s++) {
            const uint32_t ld = lead[s];
            for (uint32_t a = 0u; a < ants; a++) {
                const uint32_t *ys = (const uint32_t *)(const void *)y_head[s][a];
                uint32_t *ds = (uint32_t *)(void *)st->scratch_head[s][a];
                for (uint32_t i = 0u; i < n; i++) ds[i] = fpvos_cp_mulc16_u(ys[i], ld);
                head12[s - 1u][a] = st->scratch_head[s][a];
            }
        }
    } else {
        for (uint32_t s = 0u; s < 2u; s++)
            for (uint32_t a = 0u; a < FPVOS_CP_MRC_MAX_ANTS; a++)
                head12[s][a] = y_head[s + 1u][a];
    }

    /* Scratch said buffer if caller didn't supply one (needed for rate mark detection). */
    fpvos_cp_ci16 *sp[3];
    for (uint32_t s = 0u; s < 3u; s++) {
        sp[s] = (said_out && said_out[s]) ? said_out[s] : st->scratch_said[s];
    }

    uint32_t sg = signs_hint & 1u;
    fpvos_cp_est_header_once(st, y_head, lead, head12, sg, said_mask, w_out, power_out, sp, res);
    sg = (uint32_t)res->signs;
    if (!fast4 && !FPVOS_SYM0_SURE(res->along, res->all)) { /* (four antennas have picked them: fpvos_cp_pick_signs()) */
        int32_t along0 = res->along, all0 = res->all;
        sg ^= 1u;
        fpvos_cp_est_header_once(st, y_head, lead, head12, sg, said_mask, w_out, power_out, sp, res);
        if (FPVOS_SYM0_FITS(along0, all0) &&
            (int64_t)(res->along >> 11) * (all0 >> 11) < (int64_t)(along0 >> 11) * (res->all >> 11)) {
            sg ^= 1u;
            fpvos_cp_est_header_once(st, y_head, lead, head12, sg, said_mask, w_out, power_out, sp, res);
        }
    }
    st->signs = sg;
    st->sure = FPVOS_SYM0_SURE(res->along, res->all) ? 1u : 0u;
    res->signs = (int32_t)sg;

    /* Rate detection from header marks (exact match to ar8030_burst.c header()). */
    int32_t rsum[FPVOS_BURST_RATES] = { 0, 0, 0, 0, 0, 0, 0 };
    int32_t best_r = -2147483647;
    res->rate = 1;
    for (uint32_t k = 0u; k < st->n_marks; k++) {
        uint32_t at = st->marks[k].at;
        int32_t v = sp[1u + at / n][at % n].i;
        for (uint32_t r = 0u; r < FPVOS_BURST_RATES; r++) {
            rsum[r] += ((st->marks[k].positive >> r) & 1u) ? v : -v;
        }
    }
    for (uint32_t r = 0u; r < FPVOS_BURST_RATES; r++) {
        if (((rates_mask >> r) & 1u) && rsum[r] > best_r) {
            best_r = rsum[r];
            res->rate = (int32_t)(r + 1u);
        }
    }

    /* Soft-value scaling factors (exact match to ar8030_burst.c header()). */
    const int32_t pwr = res->power_sum / (int32_t)st->m;
    const int32_t mean = pwr >> 4;
    const int32_t due = ((pwr >> 9) * 21183) >> 15;
    int32_t less = (mean > 5829) ? (191010960 / mean) : 32767;
    if (res->rate == 7) less = (less * 31978) >> 15; /* MCS 10: 4/sqrt(42) */
    int32_t up = -8;
    uint64_t due2 = (uint64_t)(int64_t)due * (uint64_t)(int64_t)due;
    uint32_t high = (uint32_t)((due2 + due2 / 2u) >> 8);
    for (; up < 15 && high < (1u << 23); up++) high <<= 1;

    res->less = less;
    res->shift = up;
    res->due = due;
    st->due = due;
}

static inline void fpvos_cp_mrc_header(struct fpvos_cp_mrc_state *st,
                                       const fpvos_cp_ci16 *const y_head[3][FPVOS_CP_MRC_MAX_ANTS],
                                       const uint32_t lead[3],
                                       const fpvos_comb_cov *quiet,
                                       uint32_t ants, uint32_t clip_mask, int irc_en,
                                       uint32_t signs_hint, uint32_t rates_mask,
                                       fpvos_cp_ci16 *w_out[FPVOS_CP_MRC_MAX_ANTS],
                                       int16_t *power_out,
                                       fpvos_cp_ci16 *said_out[3],
                                       struct fpvos_cp_header_out *res) {
    fpvos_cp_mrc_header_ex(st, y_head, lead, quiet, ants, clip_mask, irc_en,
                           signs_hint, rates_mask, FPVOS_CP_SAID_ALL,
                           w_out, power_out, said_out, res);
}

/* ---- Per-antenna scattered-pilot channel tracking within a burst (runs on CP) ---- */

static inline int32_t fpvos_cp_doubled(int32_t *re, int32_t *im) {
    int32_t seen = (*re ^ (*re >> 31)) | (*im ^ (*im >> 31));
    int32_t n = 0;
    for (; n < 6 && seen < 8192; n++) { seen *= 2; *re *= 2; *im *= 2; }
    return n;
}

/*
 * Update per-antenna channel estimates H[a][0..tones-1] from data symbol `d` (0..23)'s
 * scattered pilot bins `y_pilots[a][0..n_pilots-1]` (4x96 at 20/40 MHz, 4x48 at 10 MHz),
 * reading active combining weights `w_in` (may alias `w_out`) and writing refreshed Q15
 * W_BUF (`w_out`, `power_out`) using the burst's fixed `Q` and `beta`.
 *
 * Uses one joint common-phase reference across all active antennas (so relative inter-antenna
 * phases track true differential Doppler/multipath without per-antenna phase drift!) and
 * per-antenna 7-pilot raised-cosine residual smoothing with noise-adaptive step gain.
 * Returns 1 if weights were updated, 0 if symbol SNR was too weak to update safely.
 */
static inline int fpvos_cp_mrc_follow(struct fpvos_cp_mrc_state *st, uint32_t d,
                                      const fpvos_cp_ci16 *const y_pilots[FPVOS_CP_MRC_MAX_ANTS],
                                      const fpvos_cp_ci16 *const w_in[FPVOS_CP_MRC_MAX_ANTS],
                                      fpvos_cp_ci16 *w_out[FPVOS_CP_MRC_MAX_ANTS],
                                      int16_t *power_out) {
    static const int16_t kw[4] = { 8192, 6992, 4096, 1200 }; /* raised cosine over 7 pilots, sum 1 */
    if (d >= 24u || st->due <= 0) return 0;
    const uint32_t np = st->n_pilots, n = st->tones, ants = st->ants;

    /* 1. Burst-load scattered pilots from uncached SHARERAM into DTCM, then compute joint pilot sum. */
    fpvos_cp_ci16 yp_loc[FPVOS_CP_MRC_MAX_ANTS][FPVOS_CP_MRC_MAX_PILOTS];
    for (uint32_t a = 0u; a < ants; a++) {
        const uint32_t *src = (const uint32_t *)(const void *)y_pilots[a];
        uint32_t *dst = (uint32_t *)(void *)yp_loc[a];
        uint32_t j = 0u;
        for (; j + 3u < np; j += 4u) fpvos_cp_load4(src + j, dst + j);
        for (; j < np; j++) dst[j] = src[j];
    }
    int32_t cre = 0, cim = 0;
    for (uint32_t j = 0u; j < np; j++) {
        uint32_t pt = st->pilots[d][j];
        int32_t sg = st->pilot_signs[d][j];
        for (uint32_t a = 0u; a < ants; a++) {
            fpvos_cp_ci16 v = fpvos_cp_mulc16(yp_loc[a][j], w_in[a][pt]);
            cre += v.i * sg;
            cim += v.q * sg;
        }
    }
    cre >>= (4u + st->m / 2u);
    cim >>= (4u + st->m / 2u);
    int32_t dbl = fpvos_cp_doubled(&cre, &cim);
    int32_t half = (st->due << dbl) >> 1;
    int32_t size = (int32_t)(((uint32_t)(cre * cre) + (uint32_t)(cim * cim)) >> 13);
    if (half > 32767 || size < 4096 || size < ((half * half) >> 13)) return 0;

    /* Common derotation + scale factor g (shared across all 4 antennas -> preserves inter-antenna phase!). */
    const int32_t r = (half * 22528) / size;
    fpvos_cp_ci16 g;
    g.i = (int16_t)((cre * r) >> 13);
    g.q = (int16_t)((cim * r) >> 13);

    /* 2. Per-antenna residual estimation, 7-pilot raised-cosine smoothing, and piecewise-linear update. */
    const uint32_t n_nodes = n / 16u + 1u;
    const int32_t first = (int32_t)st->pilots[d][0];
    fpvos_cp_ci16 off[FPVOS_CP_MRC_MAX_PILOTS];
    fpvos_cp_ci16 even[FPVOS_CP_MRC_MAX_PILOTS];
    fpvos_cp_ci16 node[FPVOS_CP_MRC_MAX_TONES / 16u + 2u];

    const int fast4 = (ants == 4u && n >= 64u && (n & 15u) == 0u);
    const uint32_t stp = (n >= 1024u) ? 16u : 8u;
    const uint32_t half_n = n >> 1;
    uint16_t anc[128];
    const uint32_t na = fast4 ? fpvos_cp_build_anchors(n, stp, anc) : 0u;
    int any_updated = 0;
    for (uint32_t a = 0u; a < ants; a++) {
        if (st->excl_mask & (1u << a)) continue;
        int32_t raw = 0, left = 0;
        for (uint32_t j = 0u; j < np; j++) {
            uint32_t pt = st->pilots[d][j];
            int32_t sg = st->pilot_signs[d][j];
            fpvos_cp_ci16 z = fpvos_cp_mulc16(yp_loc[a][j], g);
            fpvos_cp_ci16 was;
            if (fast4) {
                uint32_t k0, k1;
                if (pt < half_n) {
                    k0 = pt & ~(stp - 1u);
                    k1 = (k0 + stp < half_n) ? (k0 + stp) : (half_n - 2u);
                } else {
                    const uint32_t off_u = (pt > half_n) ? (pt - (half_n + 1u)) : 0u;
                    k0 = (half_n + 1u) + (off_u & ~(stp - 1u));
                    k1 = (k0 + stp < n) ? (k0 + stp) : (n - 1u);
                }
                const int32_t span = (int32_t)(k1 - k0);
                const int32_t f = (int32_t)pt - (int32_t)k0;
                const fpvos_cp_ci16 h0 = st->h[a][k0], h1 = st->h[a][k1];
                if (span == (int32_t)stp) {
                    const uint32_t stp_sh = (stp == 16u) ? 4u : 3u;
                    was.i = (int16_t)(h0.i + (((int32_t)(h1.i - h0.i) * f) >> stp_sh));
                    was.q = (int16_t)(h0.q + (((int32_t)(h1.q - h0.q) * f) >> stp_sh));
                } else if (span > 0) {
                    const int32_t inv = (span == 14) ? 2341 : 5461; /* 32768 / 14 or 32768 / 6 */
                    was.i = (int16_t)(h0.i + ((((int32_t)(h1.i - h0.i) * f) * inv) >> 15));
                    was.q = (int16_t)(h0.q + ((((int32_t)(h1.q - h0.q) * f) * inv) >> 15));
                } else {
                    was = h0;
                }
            } else {
                was = st->h[a][pt];
            }
            off[j].i = fpvos_cp_sat16(2 * sg * z.i - (was.i >> 2));
            off[j].q = fpvos_cp_sat16(2 * sg * z.q - (was.q >> 2));
            raw += (off[j].i < 0 ? -off[j].i : off[j].i) + (off[j].q < 0 ? -off[j].q : off[j].q);
        }
        if (raw <= 0) continue;
        for (uint32_t j = 0u; j < np; j++) {
            int32_t er = ((int32_t)off[j].i * kw[0]) >> 15;
            int32_t eq = ((int32_t)off[j].q * kw[0]) >> 15;
            for (uint32_t k = 1u; k < 4u; k++) {
                uint32_t lo = (j >= k) ? (j - k) : (k - j);
                uint32_t hi = (j + k < np) ? (j + k) : (2u * np - 2u - j - k);
                er += (((int32_t)off[lo].i + (int32_t)off[hi].i) * kw[k]) >> 15;
                eq += (((int32_t)off[lo].q + (int32_t)off[hi].q) * kw[k]) >> 15;
            }
            even[j].i = fpvos_cp_sat16(er);
            even[j].q = fpvos_cp_sat16(eq);
            left += (even[j].i < 0 ? -even[j].i : even[j].i) + (even[j].q < 0 ? -even[j].q : even[j].q);
        }
        /* Adaptive step size (matches ar8030_burst.c FOLLOW_LITTLE=31, FOLLOW_SOME=36). */
        int32_t up = (64 * left < 31 * raw) ? -2 : (64 * left < 36 * raw) ? 0 : 1;
        if (fast4) {
            /* Update the 110 exact anchors directly (division-free monotonic scan). */
            int32_t j = 0, j18 = 0;
            for (uint32_t ai = 0u; ai < na; ai++) {
                const uint32_t c = anc[ai];
                const int32_t at = (int32_t)(c + (c >= half_n ? 1u : 0u)) - first;
                while (j + 1 < (int32_t)np && at >= j18 + 18) { j++; j18 += 18; }
                const int32_t k = (j + 1 < (int32_t)np) ? (j + 1) : j;
                const int32_t frac = (at < 0) ? 0 : (((at - j18) * 1820) & 32767);
                const int32_t ci = fpvos_cp_sat16((int32_t)even[j].i + ((((int32_t)even[k].i - even[j].i) * frac) >> 15));
                const int32_t cq = fpvos_cp_sat16((int32_t)even[j].q + ((((int32_t)even[k].q - even[j].q) * frac) >> 15));
                const int32_t di = (up < 0) ? (ci >> 2) : (ci << up);
                const int32_t dq = (up < 0) ? (cq >> 2) : (cq << up);
                st->h[a][c].i = fpvos_cp_sat16((int32_t)st->h[a][c].i + di);
                st->h[a][c].q = fpvos_cp_sat16((int32_t)st->h[a][c].q + dq);
            }
        } else {
            for (uint32_t v = 0u; v < n_nodes; v++) {
                int32_t at = (int32_t)(16u * v + (16u * v >= half_n ? 1u : 0u)) - first;
                int32_t j = (at < 0) ? 0 : (at / 18 < (int32_t)np - 1 ? at / 18 : (int32_t)np - 1);
                int32_t k = (j + 1 < (int32_t)np) ? (j + 1) : j;
                int32_t frac = (at < 0) ? 0 : (((at - 18 * j) * 1820) & 32767);
                node[v].i = fpvos_cp_sat16((int32_t)even[j].i + ((((int32_t)even[k].i - even[j].i) * frac) >> 15));
                node[v].q = fpvos_cp_sat16((int32_t)even[j].q + ((((int32_t)even[k].q - even[j].q) * frac) >> 15));
            }
            for (uint32_t i = 0u; i < n; i++) {
                fpvos_cp_ci16 n0 = node[i >> 4];
                fpvos_cp_ci16 n1 = node[(i >> 4) + 1u];
                int32_t frac = (int32_t)(i & 15u) * 2048;
                int32_t ci = (int32_t)n0.i + ((((int32_t)n1.i - n0.i) * frac) >> 15);
                int32_t cq = (int32_t)n0.q + ((((int32_t)n1.q - n0.q) * frac) >> 15);
                int32_t di = (up < 0) ? (ci >> 2) : (ci << up);
                int32_t dq = (up < 0) ? (cq >> 2) : (cq << up);
                st->h[a][i].i = fpvos_cp_sat16((int32_t)st->h[a][i].i + di);
                st->h[a][i].q = fpvos_cp_sat16((int32_t)st->h[a][i].q + dq);
            }
        }
        any_updated = 1;
    }

    if (any_updated) {
        (void)fpvos_cp_synth_weights(st, 0, w_out, power_out, NULL);
    }
    return any_updated;
}

#endif /* FPVOS_CP_MRC_H */
