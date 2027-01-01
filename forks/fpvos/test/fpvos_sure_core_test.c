/*
 * fpvos_sure_core_test.c: fpvOS (include/fpvos_sure.h) and tinkerglass's core (runtime/common/tgc.c) agree on which settings page is damaged. If they did
 * not, one would go by values that the other replaces.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include "tgc.c"

#include <assert.h>

#include "fpvos_sure.h"

static int g_n, g_whole, g_red;
static void same(const char *text, size_t n, const char *what) {
    char exact[256]; /* not one byte more than the text */
    memcpy(exact, text, n);
    exact[n] = 0;
    const int ours = fpvos_sure_whole(exact, n) != 0, core = cfg_is_whole(exact, n) != 0;
    g_n++, g_whole += core;
    if (ours != core && g_red++ < 5) printf("%s: whole for %s only\n", what, ours ? "fpvOS" : "the core");
}

int main(void) {
    static const char *const page[] = { "air_power=Up to 500 mW\nmax_bandwidth=40 MHz\nx=a?b\n", "# mine\n\n  key = value \n\trotate=180 degrees\r\n", "a=1\n", "\n", "rubbish\nev=0\n", "video=\n#\n" };
    char t[256], what[80];
    for (size_t i = 0; i < sizeof page / sizeof page[0]; i++) {
        const size_t n = strlen(page[i]);
        for (size_t cut = 0; cut <= n; cut++) {
            (void)snprintf(what, sizeof what, "page %zu, its first %zu bytes", i, cut);
            same(page[i], cut, what);
        }
        for (size_t at = 0; at < n; at++)
            for (int b = 0; b < 256; b++) {
                (void)snprintf(what, sizeof what, "page %zu, byte 0x%02x at %zu", i, b, at);
                memcpy(t, page[i], n);
                t[at] = (char)b;
                same(t, n, what);                    /* in its place */
                memmove(t + at + 1u, page[i] + at, n - at);
                memcpy(t, page[i], at);
                t[at] = (char)b;
                same(t, n + 1u, what);               /* beside the others */
            }
    }
    assert(g_whole > g_n / 10 && g_whole < g_n * 9 / 10); /* both kinds were there */
    printf("fpvos_sure_core_test: %d pages, %d whole, %d not the same\n", g_n, g_whole, g_red);
    return g_red != 0;
}
