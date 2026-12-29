/*
 * fpvos_sps_test.c — the size of a picture from its stream.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "fpvos_sps.h"

static uint8_t rbsp[128];
static size_t bits;

static void put(uint32_t v, unsigned n) {
    while (n--) {
        if ((v >> n) & 1u) rbsp[bits / 8u] |= (uint8_t)(0x80u >> (bits % 8u));
        bits++;
    }
}

static void ue(uint32_t v) {
    unsigned n = 0;
    while ((v + 1u) >> (n + 1u)) n++;
    put(0, n);
    put(v + 1u, n + 1u);
}

/* A start code, a parameter set of another kind, then the SPS with its emulation prevention bytes */
static size_t stream(uint8_t *out, uint32_t w, uint32_t h, uint32_t crop_bottom, unsigned subs) {
    memset(rbsp, 0, sizeof rbsp);
    bits = 0;
    put(0, 4); put(subs, 3); put(1, 1);
    put(0x01, 8); put(0x60000000u, 32); put(0, 32); put(0, 16); put(93, 8); /* general: 96 bits, many zeros */
    for (unsigned i = 0; i < subs; i++) put(3, 2);
    if (subs) put(0, 2u * (8u - subs));
    for (unsigned i = 0; i < subs; i++) { put(0, 32); put(0, 32); put(0, 24); put(90, 8); }
    ue(0); ue(1); ue(w); ue(h);
    put(crop_bottom != 0, 1);
    if (crop_bottom) { ue(0); ue(0); ue(0); ue(crop_bottom); }
    ue(0); ue(0); put(1, 1);
    static const uint8_t vps[] = { 0, 0, 0, 1, 0x40, 0x01, 0x0c, 0x01, 0, 0, 1, 0x42, 0x01 };
    size_t n = sizeof vps;
    memcpy(out, vps, n);
    unsigned zeros = 0;
    for (size_t i = 0; i < (bits + 7u) / 8u; i++) {
        if (zeros >= 2u && rbsp[i] <= 3u) out[n++] = 3, zeros = 0;
        zeros = rbsp[i] ? 0u : zeros + 1u;
        out[n++] = rbsp[i];
    }
    return n;
}

int main(void) {
    uint8_t au[256];
    int w = 1, h = 2;
    size_t n = stream(au, 1280, 720, 0, 0);
    assert(fpvos_hevc_size(au, n, &w, &h) && w == 1280 && h == 720);
    n = stream(au, 1920, 1088, 4, 0); /* 1080 lines are coded as 1088 and cropped */
    assert(fpvos_hevc_size(au, n, &w, &h) && w == 1920 && h == 1080);
    n = stream(au, 1280, 720, 0, 2);
    assert(fpvos_hevc_size(au, n, &w, &h) && w == 1280 && h == 720);
    w = 1, h = 2;
    assert(!fpvos_hevc_size(au, 8, &w, &h));   /* no SPS in it */
    assert(!fpvos_hevc_size(au, 20, &w, &h));  /* cut off */
    n = stream(au, 4096, 2160, 0, 0);          /* more than the decoder is set up for here */
    assert(!fpvos_hevc_size(au, n, &w, &h) && w == 1 && h == 2);
    puts("fpvos_sps_test: ok");
    return 0;
}
