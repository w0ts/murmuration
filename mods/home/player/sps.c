/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "sps.h"

#include "source.h"

enum { SIDE_MOST = 16384 };

typedef struct { const uint8_t *b; size_t n, at; int bit, zeros, bad; } bits;      /* over the 3 of "0 0 3" it goes */

static uint32_t take(bits *r, int count) {
    uint32_t v = 0;
    for (; count > 0; count--) {
        if (!r->bit) {
            if (r->zeros >= 2 && r->at < r->n && r->b[r->at] == 3) { r->at++; r->zeros = 0; }
            if (r->at >= r->n) { r->bad = 1; return 0; }
        }
        v = v << 1 | (uint32_t)(r->b[r->at] >> (7 - r->bit) & 1);
        if (++r->bit < 8) continue;
        r->zeros = r->b[r->at++] ? 0 : r->zeros + 1;
        r->bit = 0;
    }
    return v;
}

static uint32_t ue(bits *r) {
    int zeros = 0;
    while (!take(r, 1)) if (r->bad || ++zeros > 31) { r->bad = 1; return 0; }
    return (uint32_t)(((uint64_t)1 << zeros) - 1 + take(r, zeros));
}
static int se(bits *r) { const uint32_t v = ue(r); return v & 1 ? (int)(v / 2 + 1) : -(int)(v / 2); }

static void skip_list(bits *r, int size) {
    int last = 8, next = 8;
    for (int i = 0; i < size && !r->bad; i++) {
        if (next) next = (int)(((int64_t)last + se(r)) & 255);
        if (next) last = next;
    }
}

/* What is cut off, in steps of 2 pixels (4:2:0), or of 4 lines for H.264's half pictures */
static int cut(bits *r, sps *s, int lines) {
    uint32_t c[4] = { 0 };
    if (take(r, 1)) for (int i = 0; i < 4; i++) c[i] = ue(r);
    for (int i = 0; i < 4; i++) if (c[i] > SIDE_MOST) return 0;
    s->w = s->coded_w - 2 * (int)(c[0] + c[1]);
    s->h = s->coded_h - lines * (int)(c[2] + c[3]);
    return !r->bad && s->w > 0 && s->h > 0;
}

static int has_format(uint32_t profile) {
    static const uint8_t P[] = { 100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135 };
    for (size_t i = 0; i < sizeof P; i++) if (P[i] == profile) return 1;
    return 0;
}

static int read_h264(bits *r, sps *s) {
    const uint32_t profile = take(r, 8);
    (void)take(r, 16);
    (void)ue(r);
    if (has_format(profile)) {
        if (ue(r) != 1 || ue(r) || ue(r)) return 0;
        (void)take(r, 1);
        if (take(r, 1)) for (int i = 0; i < 8; i++) if (take(r, 1)) skip_list(r, i < 6 ? 16 : 64);
    }
    (void)ue(r);
    const uint32_t order = ue(r);
    if (order == 0) (void)ue(r);
    else if (order == 1) {
        (void)take(r, 1);
        (void)se(r);
        (void)se(r);
        const uint32_t n = ue(r);
        if (n > 255) return 0;
        for (uint32_t i = 0; i < n; i++) (void)se(r);
    } else if (order > 2) return 0;
    (void)ue(r);
    (void)take(r, 1);
    const uint32_t w = ue(r), h = ue(r);
    const int whole = (int)take(r, 1);
    if (!whole) (void)take(r, 1);
    (void)take(r, 1);
    if (r->bad || w >= SIDE_MOST / 16 || h >= SIDE_MOST / 32) return 0;
    s->coded_w = (int)(w + 1) * 16;
    s->coded_h = (int)(h + 1) * 16 * (2 - whole);
    return cut(r, s, whole ? 2 : 4);
}

static int read_h265(bits *r, sps *s) {
    int profile[8] = { 0 }, level[8] = { 0 };
    (void)take(r, 4);
    const int layers = (int)take(r, 3);
    if (layers > 6) return 0;
    (void)take(r, 1);
    for (int i = 0; i < 12; i++) (void)take(r, 8);         /* profile, tier, level */
    for (int i = 0; i < layers; i++) { profile[i] = (int)take(r, 1); level[i] = (int)take(r, 1); }
    if (layers) (void)take(r, 2 * (8 - layers));
    for (int i = 0; i < layers; i++) for (int k = 0; k < 11 * profile[i] + level[i]; k++) (void)take(r, 8);
    (void)ue(r);
    if (ue(r) != 1) return 0;
    const uint32_t w = ue(r), h = ue(r);
    if (r->bad || !w || !h || w > SIDE_MOST || h > SIDE_MOST) return 0;
    s->coded_w = (int)w;
    s->coded_h = (int)h;
    return cut(r, s, 2) && !ue(r) && !ue(r) && !r->bad;     /* 8 bit */
}

int sps_is(int codec, const uint8_t *part, size_t n) { return n > 0 && (codec == SOURCE_H264 ? (part[0] & 31) == 7 : (part[0] >> 1 & 63) == 33); }

int sps_read(int codec, const uint8_t *part, size_t n, sps *out) {
    const size_t head = codec == SOURCE_H264 ? 1 : 2;
    *out = (sps){ 0 };
    if (n <= head || !sps_is(codec, part, n)) return 0;
    bits r = { .b = part + head, .n = n - head };
    return codec == SOURCE_H264 ? read_h264(&r, out) : read_h265(&r, out);
}
