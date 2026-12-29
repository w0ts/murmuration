/* Host driver for slide.h. argv: <from> <to> <dur> [<round>]; prints slide_x for t = -1, 0 .. dur + 1, one
 * per line. With <round> too: x after each round of that many ms, until it is there.
 * in <x> <y> <w> <h> <dur>: the edge, whether it slides out, then the place at t = 0 .. dur, for a 1920 x 1080 screen. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../slide.h"

int main(int argc, char **argv) {
    if (argc == 7 && !strcmp(argv[1], "in")) {
        const int x = atoi(argv[2]), y = atoi(argv[3]), w = atoi(argv[4]), h = atoi(argv[5]);
        const long all = atol(argv[6]);
        const slide_edge e = slide_from(x, y, w, h, 1920, 1080);
        printf("%s %d\n", (const char *const[]){ "right", "left", "top", "foot" }[e], slide_at_edge(x, w, h, 1920, 1080));
        for (long t = 0; t <= all; t++) { const slide_pos p = slide_in(e, x, y, w, h, 1920, 1080, t, all); printf("%d %d\n", p.x, p.y); }
        return 0;
    }
    if (argc != 4 && argc != 5) return 2;
    int from = atoi(argv[1]), to = atoi(argv[2]);
    long dur = atol(argv[3]);
    if (argc == 5) {
        long t = 0, round = atol(argv[4]);
        if (round <= 0) return 2;
        do printf("%d\n", slide_x(from, to, t = slide_time(t, round), dur)); while (t < dur);
        return 0;
    }
    for (long t = -1; t <= dur + 1; t++) printf("%d\n", slide_x(from, to, t, dur));
    return 0;
}
