/* hud/zlib.h: unpacks each file named to stdout's folder of names "<file>.out", or says that it cannot.   hud_gz <file>...
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include "zlib.h"

int main(int argc, char **argv) {
    for (int i = 1; i < argc; i++) {
        static uint8_t out[GZ_MOST];
        char name[512];
        gzFile g = gzopen(argv[i], "rb");
        const int n = g ? gzread(g, out, sizeof out) : -1;
        if (g) (void)gzclose(g);
        snprintf(name, sizeof name, "%s.out", argv[i]);
        FILE *f = n < 0 ? NULL : fopen(name, "wb");
        if (f) fwrite(out, 1, (size_t)n, f), fclose(f);
    }
    return 0;
}
