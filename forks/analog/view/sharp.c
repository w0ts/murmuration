// SPDX-License-Identifier: AGPL-3.0-or-later
#include "sharp.h"
#include <string.h>
#ifdef __ARM_NEON
#include <arm_neon.h>
#endif

int g_sharp = SHARP_AS_IS;

/* d = 2 y(x) - y(x-2) - y(x+2): 4 x the detail at a quarter of the pixel clock. What it is over `core` goes in by 1/2^shift */
static void line_sharp(uint8_t *y, int core, int shift, int softer)
{
    uint8_t in_[2 + FIELD_W + 16], *in = in_ + 2;
    memcpy(in, y, FIELD_W);
    in_[0] = in_[1] = in[0];
    memset(in + FIELD_W, in[FIELD_W - 1], 14);
#ifdef __ARM_NEON
    const int16x8_t by = vdupq_n_s16((int16_t)-shift), co = vdupq_n_s16((int16_t)core), most = vdupq_n_s16(SHARP_MOST), least = vdupq_n_s16(-SHARP_MOST);
    const int16x8_t turn = vdupq_n_s16(softer ? -1 : 1);
    for (int x = 0; x < FIELD_W; x += 16) {
        const uint8x16_t a = vld1q_u8(in + x - 2), b = vld1q_u8(in + x), c = vld1q_u8(in + x + 2);
        int16x8_t d[2] = { vreinterpretq_s16_u16(vsubq_u16(vshll_n_u8(vget_low_u8(b), 1), vaddl_u8(vget_low_u8(a), vget_low_u8(c)))),
                           vreinterpretq_s16_u16(vsubq_u16(vshll_high_n_u8(b, 1), vaddl_high_u8(a, c))) };
        for (int h = 0; h < 2; h++) {
            const int16x8_t over = vsubq_s16(d[h], vmaxq_s16(vminq_s16(d[h], co), vnegq_s16(co)));
            d[h] = vmulq_s16(vmaxq_s16(vminq_s16(vrshlq_s16(over, by), most), least), turn);
        }
        vst1q_u8(y + x, vcombine_u8(vqmovun_s16(vreinterpretq_s16_u16(vaddw_u8(vreinterpretq_u16_s16(d[0]), vget_low_u8(b)))),
                                    vqmovun_s16(vreinterpretq_s16_u16(vaddw_u8(vreinterpretq_u16_s16(d[1]), vget_high_u8(b))))));
    }
#else
    for (int x = 0; x < FIELD_W; x++) {
        int d = 2 * in[x] - in[x - 2] - in[x + 2];
        d = d > core ? d - core : d < -core ? d + core : 0;
        d = (d + (1 << (shift - 1))) >> shift;
        d = d > SHARP_MOST ? SHARP_MOST : d < -SHARP_MOST ? -SHARP_MOST : d;
        d = in[x] + (softer ? -d : d);
        y[x] = (uint8_t)(d < 0 ? 0 : d > 255 ? 255 : d);
    }
#endif
}

void field_sharp(field_t *f, int line0, int line1)
{
    const int s = __atomic_load_n(&g_sharp, __ATOMIC_RELAXED);
    if (s == SHARP_AS_IS) return;
    /* d's noise is 0.9 x the tip's (codes x4) behind field_calm: twice that, and 2 codes for what the comb filter leaves */
    for (int l = line0; l < line1; l++) line_sharp(f->y[l], s < SHARP_AS_IS ? 0 : 8 + 2 * f->tip[l], s == 0 || s == 4 ? 2 : 3, s < SHARP_AS_IS);
}
