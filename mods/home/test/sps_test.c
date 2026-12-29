/* sps.c: sizes from the video itself. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "source.h"
#include "sps.h"
#include "sps_sets.h"

static int bad, all;
#define CHECK(x) do { all++; if (!(x)) { bad++; printf("line %d: %s\n", __LINE__, #x); } } while (0)

static size_t bytes(const char *hex, uint8_t *b) {
    size_t n = 0;
    for (unsigned v; sscanf(hex + 2 * n, "%2x", &v) == 1; n++) b[n] = (uint8_t)v;
    return n;
}

/* Broken ones: never past the end, never a size that is none */
static int broken_ones(void) {
    uint8_t b[256];
    sps s;
    srand(1);
    for (int i = 0; i < 200000; i++) {
        const int codec = i & 1;
        const size_t n = 1 + (size_t)rand() % 60, have = bytes(SETS[(size_t)rand() % (sizeof SETS / sizeof *SETS)].hex, b);
        uint8_t *exact = malloc(n);
        if (!exact) return 0;
        for (size_t j = 0; j < n; j++) exact[j] = j < have && rand() % 8 ? b[j] : (uint8_t)rand();
        exact[0] = codec == SOURCE_H264 ? 0x67 : 0x42;
        const int r = sps_read(codec, exact, n, &s);
        free(exact);
        if (r && (s.w <= 0 || s.h <= 0 || s.w > s.coded_w || s.h > s.coded_h || s.coded_w > 16384 || s.coded_h > 16384)) return 0;
    }
    return 1;
}

int main(void) {
    uint8_t b[256];
    sps s;
    for (size_t i = 0; i < sizeof SETS / sizeof *SETS; i++) {
        const size_t n = bytes(SETS[i].hex, b);
        const int r = sps_read(SETS[i].codec, b, n, &s);
        CHECK(r == (SETS[i].w > 0) && (!r || (s.w == SETS[i].w && s.h == SETS[i].h && s.coded_h == SETS[i].coded_h)));
        if (r) CHECK(!sps_read(SETS[i].codec, b, 6, &s));
    }
    CHECK(broken_ones());
    printf("sps: %d checks, %d failed\n", all, bad);
    return bad != 0;
}
