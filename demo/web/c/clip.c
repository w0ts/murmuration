/* A recording's flight as raw pictures, for the encoder: clip LOOK W H RATE. Only on the computer that builds (web/clips.sh).
 * SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>

#include "scene.h"

int main(int argc, char **argv) {
    if (argc != 5) return 2;
    const int look = atoi(argv[1]), w = atoi(argv[2]), h = atoi(argv[3]), rate = atoi(argv[4]);
    if (w <= 0 || h <= 0 || rate <= 0) return 2;
    const size_t n = (size_t)w * (size_t)h;
    uint32_t *px = malloc(n * sizeof *px);
    if (!px) return 1;
    for (int i = 0; i < SCENE_LOOP_MS / 1000 * rate; i++) {
        scene_flight(look, (int64_t)i * 1000 / rate, px, w, h);
        if (fwrite(px, sizeof *px, n, stdout) != n) return 1;       /* B G R 0 */
    }
    free(px);
    return fflush(stdout) ? 1 : 0;
}
