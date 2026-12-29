/*
 * fpvos_sps.h — the picture size an H.265 stream says it has: from its sequence parameter set (ITU-T H.265, 7.3.2.2). A
 * strip's decoder is set up by it: how many rows it has is said nowhere else.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef FPVOS_SPS_H
#define FPVOS_SPS_H

#include <stddef.h>
#include <stdint.h>

typedef struct { const uint8_t *p; size_t n, bit; } fpvos_bits;

static inline uint32_t fpvos_bits_get(fpvos_bits *b, unsigned count) {
    uint32_t v = 0;
    while (count--) {
        const size_t i = b->bit++;
        v = v << 1 | (i / 8u < b->n ? (b->p[i / 8u] >> (7u - i % 8u)) & 1u : 0u);
    }
    return v;
}

/* Exp-Golomb; UINT32_MAX: no such number there */
static inline uint32_t fpvos_bits_ue(fpvos_bits *b) {
    unsigned zeros = 0;
    while (!fpvos_bits_get(b, 1))
        if (++zeros > 31u) return UINT32_MAX;
    return (1u << zeros) - 1u + fpvos_bits_get(b, zeros);
}

/* The size of the pictures in `au` (Annex B), as cropped for display. 1: found, 0: no sequence parameter set that can be
 * read in it, and `w`, `h` are left alone. */
static inline int fpvos_hevc_size(const uint8_t *au, size_t len, int *w, int *h) {
    size_t at = 0;
    for (; at + 5u < len; at++)
        if (!au[at] && !au[at + 1] && au[at + 2] == 1 && ((au[at + 3] >> 1) & 63u) == 33u) break;
    if (at + 5u >= len) return 0;
    uint8_t rbsp[160]; /* the size is well within: the NAL unit without its emulation prevention bytes */
    size_t n = 0;
    unsigned zeros = 0;
    for (size_t i = at + 5u; i < len && n < sizeof rbsp; i++) { /* 5: the start code and the NAL header */
        if (zeros >= 2u && au[i] == 3u) { zeros = 0; continue; }
        if (zeros >= 2u && au[i] == 1u) break; /* the next NAL unit */
        zeros = au[i] ? 0u : zeros + 1u;
        rbsp[n++] = au[i];
    }
    fpvos_bits b = { rbsp, n, 0 };
    (void)fpvos_bits_get(&b, 4); /* sps_video_parameter_set_id */
    const unsigned subs = fpvos_bits_get(&b, 3);
    (void)fpvos_bits_get(&b, 1);
    b.bit += 96u; /* profile_tier_level: the general part */
    unsigned profile[8] = { 0 }, level[8] = { 0 };
    for (unsigned i = 0; i < subs; i++) profile[i] = fpvos_bits_get(&b, 1), level[i] = fpvos_bits_get(&b, 1);
    if (subs) b.bit += 2u * (8u - subs);
    for (unsigned i = 0; i < subs; i++) b.bit += (profile[i] ? 88u : 0u) + (level[i] ? 8u : 0u);
    (void)fpvos_bits_ue(&b); /* sps_seq_parameter_set_id */
    const uint32_t chroma = fpvos_bits_ue(&b);
    if (chroma > 3u) return 0;
    if (chroma == 3u) (void)fpvos_bits_get(&b, 1);
    uint32_t width = fpvos_bits_ue(&b), height = fpvos_bits_ue(&b);
    if (width > 8192u || height > 8192u) return 0;
    if (fpvos_bits_get(&b, 1)) { /* conformance_window_flag: what is cut off, in chroma samples */
        const uint32_t l = fpvos_bits_ue(&b), r = fpvos_bits_ue(&b), t = fpvos_bits_ue(&b), bot = fpvos_bits_ue(&b);
        const uint32_t sx = chroma == 1u || chroma == 2u ? 2u : 1u, sy = chroma == 1u ? 2u : 1u;
        if (l > 4096u || r > 4096u || t > 4096u || bot > 4096u || sx * (l + r) >= width || sy * (t + bot) >= height) return 0;
        width -= sx * (l + r);
        height -= sy * (t + bot);
    }
    if (b.bit > 8u * n || width < 64u || height < 64u || width > 1920u || height > 1088u) return 0;
    *w = (int)width;
    *h = (int)height;
    return 1;
}

#endif /* FPVOS_SPS_H */
