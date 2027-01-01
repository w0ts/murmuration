/* The three calls with which the authors' code reads its fonts, without the library: programs of ours may not need libz.
 * Only what gzip writes is read (RFC 1951, 1952), and only files that come with the module: the sum at the end is compared.
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef HUD_ZLIB_H
#define HUD_ZLIB_H

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { Z_OK = 0, GZ_MOST = 1 << 20, GZ_BITS = 15 };

typedef struct { uint8_t *in; size_t len; } *gzFile;

typedef struct {
    const uint8_t *in;
    size_t len, at;
    uint32_t held;
    int bits, bad;
    uint8_t *out;
    size_t have, room;
} gz_state;

typedef struct { uint16_t count[GZ_BITS + 1], symbol[288]; } gz_code;

static inline unsigned gz_bits(gz_state *s, int n) {
    while (s->bits < n) {
        if (s->at == s->len) { s->bad = 1; return 0; }
        s->held |= (uint32_t)s->in[s->at++] << s->bits, s->bits += 8;
    }
    const unsigned v = s->held & ((1u << n) - 1);
    s->held >>= n, s->bits -= n;
    return v;
}

/* 0: whole or with codes to spare; -1: more codes than there can be */
static inline int gz_make(gz_code *c, const uint8_t *length, int n) {
    uint16_t from[GZ_BITS + 2] = { 0 };
    int left = 1;
    memset(c, 0, sizeof *c);
    for (int i = 0; i < n; i++) c->count[length[i]]++;
    c->count[0] = 0;
    for (int b = 1; b <= GZ_BITS; b++) {
        if ((left = left * 2 - c->count[b]) < 0) return -1;
        from[b + 1] = (uint16_t)(from[b] + c->count[b]);
    }
    for (int i = 0; i < n; i++) if (length[i]) c->symbol[from[length[i]]++] = (uint16_t)i;
    return 0;
}

static inline int gz_symbol(gz_state *s, const gz_code *c) {
    int code = 0, first = 0, index = 0;
    for (int b = 1; b <= GZ_BITS && !s->bad; b++) {
        code |= (int)gz_bits(s, 1);
        if (code - c->count[b] < first) return c->symbol[index + code - first];
        index += c->count[b], first = (first + c->count[b]) * 2, code *= 2;
    }
    s->bad = 1;
    return -1;
}

static inline void gz_put(gz_state *s, uint8_t v) {
    if (s->have == s->room) s->bad = 1;
    else s->out[s->have++] = v;
}

static inline void gz_codes(gz_state *s, const gz_code *lit, const gz_code *dist) {
    static const uint16_t len_from[29] = { 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258 };
    static const uint8_t len_more[29] = { 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0 };
    static const uint16_t dist_from[30] = { 1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577 };
    while (!s->bad) {
        const int v = gz_symbol(s, lit);
        if (v < 0 || v == 256) return;
        if (v < 256) { gz_put(s, (uint8_t)v); continue; }
        if (v > 285) { s->bad = 1; return; }
        int n = len_from[v - 257] + (int)gz_bits(s, len_more[v - 257]);
        const int d = gz_symbol(s, dist);
        if (d < 0 || d > 29) { s->bad = 1; return; }
        const size_t back = dist_from[d] + gz_bits(s, d < 2 ? 0 : d / 2 - 1);
        if (back > s->have) { s->bad = 1; return; }
        while (n-- && !s->bad) gz_put(s, s->out[s->have - back]);
    }
}

static inline void gz_made_codes(gz_state *s) {
    static const uint8_t order[19] = { 16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15 };
    uint8_t length[288 + 32] = { 0 };
    gz_code lit, dist;
    const int nlit = (int)gz_bits(s, 5) + 257, ndist = (int)gz_bits(s, 5) + 1, n = (int)gz_bits(s, 4) + 4;
    for (int i = 0; i < n; i++) length[order[i]] = (uint8_t)gz_bits(s, 3);
    if (s->bad || nlit > 286 || ndist > 30 || gz_make(&lit, length, 19)) { s->bad = 1; return; }
    memset(length, 0, sizeof length);
    for (int i = 0; i < nlit + ndist && !s->bad;) {
        const int v = gz_symbol(s, &lit);
        if (v < 0) return;
        if (v < 16) { length[i++] = (uint8_t)v; continue; }
        if (v == 16 && !i) { s->bad = 1; return; }
        const uint8_t same = v == 16 ? length[i - 1] : 0;
        int times = v == 16 ? 3 + (int)gz_bits(s, 2) : v == 17 ? 3 + (int)gz_bits(s, 3) : 11 + (int)gz_bits(s, 7);
        if (i + times > nlit + ndist) { s->bad = 1; return; }
        while (times--) length[i++] = same;
    }
    if (s->bad || gz_make(&lit, length, nlit) || gz_make(&dist, length + nlit, ndist)) { s->bad = 1; return; }
    gz_codes(s, &lit, &dist);
}

static inline void gz_fixed_codes(gz_state *s) {
    uint8_t length[288];
    gz_code lit, dist;
    for (int i = 0; i < 288; i++) length[i] = i < 144 ? 8 : i < 256 ? 9 : i < 280 ? 7 : 8;
    (void)gz_make(&lit, length, 288);
    memset(length, 5, 30);
    (void)gz_make(&dist, length, 30);
    gz_codes(s, &lit, &dist);
}

static inline void gz_stored(gz_state *s) {
    s->held = 0, s->bits = 0;
    if (s->len - s->at < 4) { s->bad = 1; return; }
    const uint8_t *p = s->in + s->at;
    const size_t n = p[0] | (size_t)p[1] << 8;
    if ((n ^ 0xffffu) != (p[2] | (size_t)p[3] << 8) || s->len - s->at - 4 < n || s->room - s->have < n) { s->bad = 1; return; }
    memcpy(s->out + s->have, p + 4, n);
    s->at += 4 + n, s->have += n;
}

static inline uint32_t gz_sum(const uint8_t *p, size_t n) {
    uint32_t c = 0xffffffffu;
    while (n--) {
        c ^= *p++;
        for (int i = 0; i < 8; i++) c = c >> 1 ^ (c & 1 ? 0xedb88320u : 0);
    }
    return ~c;
}

static inline gzFile gzopen(const char *path, const char *mode) {
    FILE *f = fopen(path, mode);
    if (!f) return NULL;
    gzFile g = calloc(1, sizeof *g);
    long n = -1;
    if (g && fseek(f, 0, SEEK_END) == 0 && (n = ftell(f)) > 18 && n <= GZ_MOST && fseek(f, 0, SEEK_SET) == 0 && (g->in = malloc((size_t)n)))
        g->len = fread(g->in, 1, (size_t)n, f);
    fclose(f);
    if (g && (!g->in || g->len != (size_t)n)) free(g->in), free(g), g = NULL;
    return g;
}

/* All of it in one call, as it is used here. -1: not a file of gzip, broken, or longer than `most` */
static inline int gzread(gzFile g, void *to, unsigned most) {
    gz_state s = { .in = g->in, .len = g->len, .at = 10, .out = to, .room = most };
    if (g->in[0] != 0x1f || g->in[1] != 0x8b || g->in[2] != 8 || (g->in[3] & ~8)) return -1;
    if (g->in[3] & 8) { /* its name */
        while (s.at < s.len && g->in[s.at]) s.at++;
        s.at++;
    }
    for (int last = 0; !last && !s.bad;) {
        last = (int)gz_bits(&s, 1);
        const unsigned kind = gz_bits(&s, 2);
        if (s.bad || kind == 3) return -1;
        if (kind == 0) gz_stored(&s);
        else if (kind == 1) gz_fixed_codes(&s);
        else gz_made_codes(&s);
    }
    if (s.bad || s.at > s.len || s.len - s.at < 8) return -1;
    const uint8_t *e = g->in + s.at;
    const uint32_t sum = e[0] | (uint32_t)e[1] << 8 | (uint32_t)e[2] << 16 | (uint32_t)e[3] << 24;
    return sum == gz_sum(to, s.have) ? (int)s.have : -1;
}

static inline int gzclose(gzFile g) {
    free(g->in);
    free(g);
    return Z_OK;
}

#endif
