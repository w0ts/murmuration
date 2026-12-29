/*
 * soft_known.c: is it the libavcodec that soft.c was written for? It has no build id, and its avcodec_version() ends the program,
 * so the whole file counts: its length and its FNV-1a sum. SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <stdio.h>
#include <stdlib.h>

#include "preview.h"

typedef struct { const char *firmware; uint64_t bytes, sum; } known;
static const known KNOWN[] = { { "01.00.1600", 2380608, 0xfcdd729e38a68ac6u } };       /* another one only after its disassembly was read */

static int fits(uint64_t bytes, uint64_t sum) {
    for (size_t i = 0; i < sizeof KNOWN / sizeof *KNOWN; i++) if (bytes == KNOWN[i].bytes && sum == KNOWN[i].sum) return 1;
#ifdef TG_HOST                          /* the tests' stand-in */
    const char *test = getenv("PLAYER_AVCODEC_SUM");
    if (test && sum == strtoull(test, NULL, 16)) return 1;
#endif
    return 0;
}

int soft_known(const char *path) {
    static uint8_t part[65536];
    uint64_t bytes = 0, sum = 0xcbf29ce484222325u;
    FILE *f = fopen(path, "rbe");
    if (!f) { fprintf(stderr, "picture: no %s on these goggles\n", path); return 0; }
    for (size_t n; (n = fread(part, 1, sizeof part, f)) > 0; bytes += n)
        for (size_t i = 0; i < n; i++) sum = (sum ^ part[i]) * 0x100000001b3u;
    const int bad = ferror(f);
    fclose(f);
    if (bad) { fprintf(stderr, "picture: %s cannot be read\n", path); return 0; }
    if (fits(bytes, sum)) return 1;
    fprintf(stderr, "picture: %s is not the one of firmware %s (%llu bytes, sum %016llx): not used\n", path, KNOWN[0].firmware, (unsigned long long)bytes, (unsigned long long)sum);
    return 0;
}
