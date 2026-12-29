/*
 * jpeg_tables.h: the tables of a baseline JPEG and the head of its scan, looked at for jpeg_ok.h: every length and count, and
 * that each table that is asked for is there (ITU-T T.81, B.2). SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_JPEG_TABLES_H
#define HOME_JPEG_TABLES_H

enum { JPEG_PARTS = 3, JPEG_DC_MOST = 11, JPEG_AC_MOST = 10 };      /* bits of a value with 8 bits a colour */

typedef struct {
    unsigned quant, codes[2];                   /* a bit for each table that is there; codes: DC, AC */
    unsigned char id[JPEG_PARTS], of[JPEG_PARTS];       /* the frame's parts, and which quantisation table each takes */
    int restarts;                               /* so many blocks from one restart mark to the next; 0: there are none */
} jpeg_tables;

/* The three all return 1 when it is right. b, n: what comes after the segment's length */
static inline int jpeg_quant(jpeg_tables *t, const unsigned char *b, int n) {
    enum { ONE = 65 };
    if (n < ONE || n % ONE) return 0;
    for (; n; b += ONE, n -= ONE) {
        if (b[0] > 3) return 0;                 /* 8 bits a value, tables 0 to 3 */
        for (int i = 1; i < ONE; i++) if (!b[i]) return 0;
        t->quant |= 1u << b[0];
    }
    return 1;
}

static inline int jpeg_symbol(int ac, unsigned char s) {
    const int bits = s & 15, run = s >> 4;
    return ac ? bits <= JPEG_AC_MOST && (bits || run == 0 || run == 15) : s <= JPEG_DC_MOST;
}

static inline int jpeg_codes(jpeg_tables *t, const unsigned char *b, int n) {
    enum { HEAD = 17, LENGTHS = 16 };
    if (n < HEAD) return 0;
    while (n >= HEAD) {
        const int ac = b[0] >> 4, which = b[0] & 15;
        int all = 0, room = 1;                  /* codes that are still free at this length */
        if (ac > 1 || which > 1) return 0;
        for (int i = 1; i <= LENGTHS; i++) {
            room = room * 2 - b[i];
            all += b[i];
            if (room < 1) return 0;             /* the one with only ones is never used */
        }
        if (!all || all > 256 || all > n - HEAD) return 0;
        for (int i = 0; i < all; i++) if (!jpeg_symbol(ac, b[HEAD + i])) return 0;
        t->codes[ac] |= 1u << which;
        b += HEAD + all;
        n -= HEAD + all;
    }
    return n == 0;
}

static inline int jpeg_scan_head(const jpeg_tables *t, const unsigned char *b, int n) {
    if (n != 4 + 2 * JPEG_PARTS || b[0] != JPEG_PARTS) return 0;
    for (int i = 0; i < JPEG_PARTS; i++) {
        const int dc = b[2 + 2 * i] >> 4, ac = b[2 + 2 * i] & 15;
        if (b[1 + 2 * i] != t->id[i] || dc > 1 || ac > 1) return 0;
        if (!(t->quant >> t->of[i] & 1) || !(t->codes[0] >> dc & 1) || !(t->codes[1] >> ac & 1)) return 0;
    }
    return b[7] == 0 && b[8] == 63 && b[9] == 0;
}

#endif
