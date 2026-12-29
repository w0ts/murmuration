/*
 * jpeg_ok.h: may this file go to DJI's hardware decoder? It is asked for at every start of DJI's UI, so a file that it
 * cannot take could keep the UI from starting. So only what the pictures that are known to work have: a whole baseline JPEG
 * of 1920 x 1080 in colour, 4:4:4 (ours) or 4:2:0, with its tables (jpeg_tables.h), one scan, and its end where the file ends.
 * What is damaged inside the scan is not seen here: that is what trial.h is for.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#ifndef HOME_JPEG_OK_H
#define HOME_JPEG_OK_H

#include <stdio.h>
#include <string.h>
#include <sys/stat.h>

#include "jpeg_tables.h"

enum { JPEG_W = 1920, JPEG_H = 1080, JPEG_MOST = 4096 * 1024 };      /* mod.json: max_kb */
#define JPEG_BROKEN "it is damaged"

/* The frame's own part, without its length. NULL: good */
static inline const char *jpeg_frame(jpeg_tables *t, const unsigned char *b, int n) {
    if (n != 15) return "it is not in colour";
    const int h = b[1] << 8 | b[2], w = b[3] << 8 | b[4];
    if (w != JPEG_W || h != JPEG_H) return "it is not 1920 x 1080";
    if (b[0] != 8 || b[5] != 3) return "it is not in colour";
    if ((b[7] != 0x11 && b[7] != 0x22) || b[10] != 0x11 || b[13] != 0x11) return "it is stored in a way not known to work";
    for (int i = 0; i < JPEG_PARTS; i++) {
        t->id[i] = b[6 + 3 * i];
        t->of[i] = b[8 + 3 * i];
        if (t->of[i] > 3 || (i && t->id[i] == t->id[i - 1]) || (i == 2 && t->id[2] == t->id[0])) return JPEG_BROKEN;
    }
    return NULL;
}

/* From the first byte after the head of the scan to the end of the file */
static inline const char *jpeg_scan(FILE *f, int restarts) {
    int mark = 0;
    for (int c; (c = getc(f)) != EOF;) {
        if (c != 0xff) continue;
        while ((c = getc(f)) == 0xff) { }
        if (c == 0xd9) return getc(f) == EOF ? NULL : "something follows its end";
        if (c == EOF) break;
        if (!c) continue;
        if (!restarts || c != 0xd0 + mark) return JPEG_BROKEN;       /* 0 to 7, in turn */
        mark = (mark + 1) & 7;
    }
    return "it is cut off";
}

static inline const char *jpeg_read(FILE *f) {
    static unsigned char part[65536];
    jpeg_tables t = { .restarts = 0 };
    int frame = 0;
    if (getc(f) != 0xff || getc(f) != 0xd8) return "it is not a JPEG";
    for (;;) {
        int kind = getc(f) == 0xff ? getc(f) : 0;
        while (kind == 0xff) kind = getc(f);
        const int high = getc(f), low = getc(f), n = high * 256 + low - 2;
        if (kind == EOF || high == EOF || low == EOF) return "it is cut off";
        if (kind < 0xc0 || (kind >= 0xd0 && kind <= 0xd9) || n < 0) return JPEG_BROKEN;
        if (fread(part, 1, (size_t)n, f) != (size_t)n) return "it is cut off";
        if (kind == 0xda) return frame && jpeg_scan_head(&t, part, n) ? jpeg_scan(f, t.restarts) : JPEG_BROKEN;
        if ((kind == 0xdb && !jpeg_quant(&t, part, n)) || (kind == 0xc4 && !jpeg_codes(&t, part, n)) || (kind == 0xdd && n != 2)) return JPEG_BROKEN;
        if (kind == 0xdd) t.restarts = part[0] << 8 | part[1];
        else if (kind == 0xc0) {
            const char *why = frame++ ? JPEG_BROKEN : jpeg_frame(&t, part, n);
            if (why) return why;
        } else if (kind >= 0xc1 && kind <= 0xcf && kind != 0xc4) return "it is not a baseline JPEG";
    }
}

/* NULL: good. Else why not, for the screen: "Not used: it ..." */
static inline const char *jpeg_why(const char *path) {
    struct stat st;
    if (stat(path, &st) != 0 || !S_ISREG(st.st_mode)) return "it cannot be read";
    if (st.st_size > JPEG_MOST) return "it is larger than 4 MB";
    FILE *f = fopen(path, "re");
    if (!f) return "it cannot be read";
    const char *why = jpeg_read(f);
    fclose(f);
    return why;
}

#endif
