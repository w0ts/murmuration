/* SPDX-License-Identifier: AGPL-3.0-or-later AND MIT */
/*
 * chip_tune.h: what a radio chip of the Goggles 3 has in its registers (side.h) on a channel of the 5.8 GHz band.
 *
 * The synthesizer's formula, the two tables and the order with its waits are fpvOS's (include/fpvos_l1c_lite.h: fpvos_l1c_band4_pll,
 * fpvos_l1c_band4_b1_46, fpvos_l1c_band4_rf_lookup; dsp/m7/l1c/rfic.c: rfic_tune_port), MIT license, copyright the fpvOS authors.
 */
#ifndef TG_ANALOG_CHIP_TUNE_H
#define TG_ANALOG_CHIP_TUNE_H
#include <stdint.h>
#include <stdlib.h>
#include "side.h"

#define CHIP_MHZ_MIN 5470
#define CHIP_MHZ_MAX 5969
enum { CHIP_PLL = 4 };              /* v[4..7]: registers 07, 06, 05, 04 */

/* The synthesizer's number: 10 bits whole, 21 bits of a fraction */
static inline uint32_t chip_pll(const uint8_t *v)
{
    return ((uint32_t)v[CHIP_PLL] | (v[CHIP_PLL + 1] & 3u) << 8) << 21 | (uint32_t)(v[CHIP_PLL + 1] >> 2) << 16 | (uint32_t)v[CHIP_PLL + 2] << 8 | v[CHIP_PLL + 3];
}
static inline void chip_pll_set(uint8_t *v, uint32_t pll)
{
    v[CHIP_PLL] = (uint8_t)(pll >> 21); v[CHIP_PLL + 1] = (uint8_t)(pll >> 29 | (pll >> 16 & 0x1fu) << 2);
    v[CHIP_PLL + 2] = (uint8_t)(pll >> 8); v[CHIP_PLL + 3] = (uint8_t)pll;
}
static inline uint32_t chip_pll_of(uint32_t khz)
{
    const uint64_t lo = (uint64_t)(khz - 10000u) * 0x0142a386u;
    return (((uint32_t)(lo >> 40) - 64u) << 21) + ((uint32_t)((lo & ((UINT64_C(1) << 40) - 1u)) >> 19) + (uint32_t)((UINT64_C(10000000) * 0x5298u) >> 19) | 1u);
}
static inline int chip_khz(const uint8_t *v)
{
    const uint32_t at = chip_pll_of(5700000u);
    return 5700000 + (int)(((int64_t)chip_pll(v) - (int64_t)at) * 524288 / 0x0142a386);
}

/* The registers for a channel; the gains (v[SIDE_REGS] and the next) are left as they are. 0, or -1: not this band */
static inline int chip_regs_of(int mhz, uint8_t *v)
{
    static const struct { uint16_t below; uint8_t v; } coarse[] = { { 0x91e, 0x8b }, { 0x950, 0x8a }, { 0x982, 0x89 }, { 0x9b4, 0x88 },
        { 0x9e6, 0x86 }, { 0xa4a, 0x85 }, { 0xa7c, 0x84 }, { 0xab3, 0x82 }, { 0xffff, 0x80 } };
    static const struct { uint16_t nf; uint8_t b1_40, t0, t12, lna; } rf[] = {
        { 0x8e4, 0x0e, 8, 0x73, 0x10 }, { 0x8ec, 0x0c, 6, 0x50, 0x0e }, { 0x8fd, 0x0c, 5, 0x40, 0x0d }, { 0x915, 0x0b, 5, 0x40, 0x0d },
        { 0x92d, 0x0b, 4, 0x40, 0x0c }, { 0x946, 0x0a, 4, 0x30, 0x0c }, { 0x95e, 0x0a, 3, 0x30, 0x0b }, { 0x976, 0x0a, 3, 0x30, 0x0b },
        { 0x98e, 0x09, 2, 0x20, 0x0a }, { 0x9a6, 0x09, 2, 0x20, 0x09 }, { 0x9be, 0x08, 1, 0x10, 0x09 }, { 0x9d7, 0x08, 1, 0x10, 0x08 },
        { 0x9ef, 0x08, 0, 0x10, 0x08 }, { 0xa07, 0x07, 0, 0x00, 0x07 }, { 0xa18, 0x07, 0, 0x00, 0x07 }, { 0xa3a, 0x06, 0, 0x00, 0x06 },
        { 0xa50, 0x06, 0, 0x00, 0x06 }, { 0xa68, 0x06, 0, 0x00, 0x05 }, { 0xa80, 0x05, 0, 0x00, 0x05 }, { 0xa98, 0x05, 0, 0x00, 0x04 },
        { 0xab1, 0x04, 0, 0x00, 0x04 }, { 0xac9, 0x04, 0, 0x00, 0x03 } };
    const uint32_t nf = (uint32_t)mhz - 3186u;
    unsigned c = 0, r = 0;
    if (mhz < CHIP_MHZ_MIN || mhz > CHIP_MHZ_MAX) return -1;
    while (nf >= coarse[c].below) c++;
    while (r + 1 < sizeof rf / sizeof *rf && rf[r + 1].nf < nf) r++;
    v[0] = 0x1f; v[1] = 0xdd; v[2] = coarse[c].v; v[3] = rf[r].b1_40;
    chip_pll_set(v, chip_pll_of((uint32_t)mhz * 1000u + 500u));
    v[8] = v[10] = (uint8_t)(3u | rf[r].t0 << 3); v[9] = v[11] = 0x64;
    v[12] = v[14] = (uint8_t)(4u | (rf[r].t12 & 15u) << 3); v[13] = v[15] = (uint8_t)(4u | (rf[r].t12 >> 4) << 4);
    v[16] = (uint8_t)(0x60u | rf[r].lna); v[17] = (uint8_t)(0x20u | rf[r].lna);
    return 0;
}

/* v (with its gains) as words for the bus, in fpvOS's order. How many */
#define CHIP_SETTLE 80              /* 1/8 ms before it is listened to, or back in the picture. A guess */
static inline int chip_words(const uint8_t *v, uint16_t w[SIDE_WORDS])
{
    static const uint16_t reg[SIDE_REGS + SIDE_GAINS] = SIDE_LIST;
    int n = 0, page = 1;
#define CHIP_REG(i) (uint16_t)((reg[i] & 0xff) << 8 | v[i])
    w[n++] = SIDE_PAGE(1); w[n++] = CHIP_REG(2); w[n++] = CHIP_REG(3);
    w[n++] = SIDE_PAGE(0); w[n++] = 0x0000;
    for (int i = CHIP_PLL; i < CHIP_PLL + 4; i++) w[n++] = CHIP_REG(i);
    w[n++] = CHIP_REG(1); w[n++] = SIDE_WAIT(3); w[n++] = CHIP_REG(0); w[n++] = SIDE_WAIT(1);
    for (int i = 8; i < SIDE_REGS; i++) {
        if (reg[i] >> 8 != page) { page = reg[i] >> 8; w[n++] = (uint16_t)SIDE_PAGE(page); }
        w[n++] = CHIP_REG(i);
    }
    w[n++] = SIDE_PAGE(0);
    for (int i = SIDE_REGS; i < SIDE_REGS + SIDE_GAINS; i++) w[n++] = CHIP_REG(i);
    w[n++] = SIDE_WAIT(CHIP_SETTLE);
#undef CHIP_REG
    return n;
}
#endif
