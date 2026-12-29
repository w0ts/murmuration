/* enlarge.c: how large a recording is shown. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>

#include "enlarge.h"

int main(void) {
    static const struct { int w, h, wide, high, to_w, to_h; } T[] = {
        { 1920, 1080, 0, 0, 1920, 1080 }, { 1280, 720, 1, 1, 1920, 1080 }, { 960, 540, 0, 0, 1920, 1080 }, { 640, 360, 0, 0, 1920, 1080 },
        { 960, 720, 1, 1, 1440, 1080 }, { 640, 480, 0, 0, 1440, 1080 }, { 1440, 1080, 1, 1, 1440, 1080 },       /* 4:3 stays 4:3 */
        { 1440, 1080, 4, 3, 1920, 1080 }, { 720, 576, 16, 15, 1440, 1080 }, { 720, 480, 8, 9, 1440, 1080 }, { 720, 576, 64, 45, 1920, 1080 },    /* pixels that are not square */
        { 1280, 544, 0, 0, 1920, 816 }, { 608, 1080, 0, 0, 608, 1080 }, { 1080, 1920, 0, 0, 1080, 1920 },
        { 1904, 1072, 0, 0, 1904, 1072 }, { 1916, 1076, 0, 0, 1916, 1076 }, { 1000, 500, 0, 0, 1000, 500 },     /* not worth it; not a width for the engine */
        { 1920, 1080, 4, 3, 1920, 1080 }, { 1280, 720, 1000, 1, 1920, 1080 }, { 1280, 720, -1, 5, 1920, 1080 }, { 0, 0, 0, 0, 0, 0 },
    };
    int bad = 0;
    for (size_t i = 0; i < sizeof T / sizeof *T; i++) {
        const fit f = enlarge_fit(T[i].w, T[i].h, T[i].wide, T[i].high);
        if (f.w == T[i].to_w && f.h == T[i].to_h) continue;
        bad++;
        printf("%d x %d, %d:%d: %d x %d\n", T[i].w, T[i].h, T[i].wide, T[i].high, f.w, f.h);
    }
    printf("enlarge: %d checks, %d failed\n", (int)(sizeof T / sizeof *T), bad);
    return bad != 0;
}
