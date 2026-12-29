/* Host driver for tg_icon.h. SPDX-License-Identifier: AGPL-3.0-or-later
 *   show <file> <maxw> <maxh> <pixels at a time>   "<w> <h>" and the pixels in hex, or "no"
 *   damage <file> <changes>   the file cut at every length, and with that many random changes: how many still read to the end.
 *                             The picture lies in memory of exactly its size, so the sanitizer sees a write past it. */
#include <stdio.h>
#include <stdlib.h>
#include "tg_icon.h"

static unsigned char *load(const char *path, int maxw, int maxh, size_t step, int *w, int *h) {
    tg_icon i;
    if (!tg_icon_open(&i, path, maxw, maxh)) return NULL;
    const size_t all = (size_t)i.w * (size_t)i.h;
    unsigned char *px = malloc(all * 4);
    int ok = 1;
    for (size_t at = 0; ok && at < all; at += step) ok = tg_icon_read(&i, px + at * 4, all - at < step ? all - at : step);
    *w = i.w;
    *h = i.h;
    tg_icon_close(&i);
    if (ok) return px;
    free(px);
    return NULL;
}

static int reads(const char *path, const unsigned char *data, size_t n) {
    int w, h;
    FILE *f = fopen(path, "wb");
    if (!f || fwrite(data, 1, n, f) != n || fclose(f)) exit(2);
    unsigned char *px = load(path, 256, 256, 200, &w, &h);
    free(px);
    return px != NULL;
}

int main(int argc, char **argv) {
    if (argc == 6 && !strcmp(argv[1], "show")) {
        int w = 0, h = 0;
        unsigned char *px = load(argv[2], atoi(argv[3]), atoi(argv[4]), (size_t)atoi(argv[5]), &w, &h);
        if (!px) return puts("no") < 0;
        printf("%d %d ", w, h);
        for (long i = 0; i < (long)w * h * 4; i++) printf("%02x", px[i]);
        free(px);
        return 0;
    }
    if (argc != 4 || strcmp(argv[1], "damage")) return 2;
    static unsigned char data[1 << 18];
    char out[512];
    FILE *f = fopen(argv[2], "rb");
    if (!f) return 2;
    const size_t n = fread(data, 1, sizeof data, f);
    fclose(f);
    snprintf(out, sizeof out, "%s.bad", argv[2]);
    int cut = 0, changed = 0;
    for (size_t k = 0; k < n; k++) cut += reads(out, data, k);
    srand(1);
    for (int k = 0; k < atoi(argv[3]); k++) {
        const size_t at = (size_t)rand() % (k % 2 ? n : 64);
        const unsigned char was = data[at];
        data[at] = (unsigned char)rand();
        changed += reads(out, data, n);
        data[at] = was;
    }
    printf("cut %d changed %d\n", cut, changed);
    return 0;
}
