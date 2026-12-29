/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "source.h"

static int (*const KINDS[])(source *, const char *, const char **) = { mov_open };

int source_open(source *s, const char *path, const char **why) {
    *why = "Its format cannot be played here";
    for (size_t i = 0; i < sizeof KINDS / sizeof *KINDS; i++) {
        *s = (source){ .own = NULL };
        const int r = KINDS[i](s, path, why);
        if (r != SOURCE_NOT_MINE) return r;
    }
    return -1;
}

void source_close(source *s) {
    if (s->close) s->close(s);
    *s = (source){ .own = NULL };
}
