/*
 * fpvos_asset_test.c: the radio's programs are those of this package: one that is missing, empty or too long is not loaded, and not looked for
 * elsewhere (service/fpvos_view.c). assets.inc: its functions, taken out by the build.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "assets.inc"

static char g_root[1100];
static void put(const char *name, const char *text) {
    char p[1300];
    snprintf(p, sizeof p, "%s/%s", g_root, name);
    FILE *f = fopen(p, "w");
    assert(f && fputs(text, f) >= 0 && fclose(f) == 0);
}

int main(int argc, char **argv) {
    char to[1200], dir[1100];
    size_t n = 0;
    if (argc == 1) { /* as in a package: bin/, and assets/ beside it */
        char cmd[5000], self[1000];
        const ssize_t k = readlink("/proc/self/exe", self, sizeof self - 1u);
        assert(k > 0);
        self[k] = 0;
        snprintf(dir, sizeof dir, "%s.d", self);
        snprintf(cmd, sizeof cmd, "rm -rf '%s' && mkdir -p '%s/bin' && cp '%s' '%s/bin/view'", dir, dir, self, dir);
        assert(system(cmd) == 0);
        snprintf(to, sizeof to, "%s/bin/view", dir);
        execl(to, to, dir, (char *)NULL);
        return 1;
    }
    (void)argv;
    snprintf(g_root, sizeof g_root, "%s", argv[1]);
    assert(!load_asset_file("x.bin", 10u, &n) && !n && fpvos_asset_dir("x.bin", dir, sizeof dir) != 0); /* no folder */
    snprintf(to, sizeof to, "%s/assets", g_root);
    assert(mkdir(to, 0755) == 0);
    put("x.bin", "beside"), put("bin/x.bin", "here");
    assert(!load_asset_file("x.bin", 10u, &n) && !n);
    put("assets/x.bin", "");
    assert(!load_asset_file("x.bin", 10u, &n) && !n);
    put("assets/x.bin", "12345678901");
    assert(!load_asset_file("x.bin", 10u, &n) && !n);
    put("assets/x.bin", "1234567890");
    uint8_t *b = load_asset_file("x.bin", 10u, &n);
    assert(b && n == 10u && !memcmp(b, "1234567890", 10u) && fpvos_asset_dir("x.bin", dir, sizeof dir) == 0 && !strcmp(dir, to));
    free(b);
    printf("fpvos_asset_test: ok\n");
    return 0;
}
