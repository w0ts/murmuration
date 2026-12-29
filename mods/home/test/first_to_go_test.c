/* The place of what plays a recording when the memory runs out.   first_to_go <empty folder>          SPDX-License-Identifier: AGPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include "first_to_go.h"

static int g_n, g_bad;
#define CHECK(x) do { g_n++; if (!(x)) { g_bad++; printf("%s:%d: %s\n", __FILE__, __LINE__, #x); } } while (0)

/* What its score is after the start, when it began with this one */
static int after(const char *path, int from) {
    int score = -1;
    FILE *f = fopen(path, "w");
    if (!f) return -1;
    fprintf(f, "%d\n", from);
    fclose(f);
    first_to_go();
    if (!(f = fopen(path, "r"))) return -1;
    if (fscanf(f, "%d", &score) != 1) score = -1;
    fclose(f);
    return score;
}

int main(int argc, char **argv) {
    char path[400];
    if (argc < 2) return 2;
    snprintf(path, sizeof path, "%s/score", argv[1]);
    setenv("HOME_OOM", path, 1);
    setenv("TG_ROOT", argv[1], 1);          /* no switch file: the order of the others is off */
    CHECK(!tg_oom_on());
    CHECK(FIRST_TO_GO > 0 && FIRST_TO_GO < 6);          /* before DJI's, and only below 8 MB: the kernel's levels are 0, 1, 6, 12 */
    CHECK(after(path, 0) == FIRST_TO_GO);
    CHECK(after(path, -1000) == FIRST_TO_GO);
    CHECK(after(path, -950) == FIRST_TO_GO);
    CHECK(after(path, TG_OOM_HOME) == TG_OOM_HOME);     /* started by Home while the order is on: never lower */
    CHECK(after(path, TG_OOM_PAGE) == TG_OOM_PAGE);
    setenv("HOME_OOM", "/nowhere/score", 1);
    first_to_go();                    /* not on Linux: goes on */
    printf("first to go: %d checks, %d failed\n", g_n, g_bad);
    return g_bad != 0;
}
