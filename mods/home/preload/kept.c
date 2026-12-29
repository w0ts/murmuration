/* kept.c: kept.h. SPDX-License-Identifier: AGPL-3.0-or-later */
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "kept.h"

static int chosen(const tg_host *h, const char *key) {
    char p[256], line[128];
    const size_t len = strlen(key);
    int own = 0;
    FILE *f = h->path(TG_PATH_KIND_CONFIG, NULL, p, sizeof p) < 0 ? NULL : fopen(p, "re");
    while (f && !own && fgets(line, sizeof line, f)) own = !strncmp(line, key, len) && line[len] == '=';
    if (f) fclose(f);
    return own;
}

int kept_get(const tg_host *h, const char *key, const char *part, const char *old_key, char *v, int n) {
    if (!chosen(h, key)) {
        const int old = h->cfg_get(part, old_key, v, n);
        if (old > 0) return old;
    }
    return h->cfg_get(NULL, key, v, n);
}

/* All of them are loaded before the first one is started */
void *kept_other_acts(const tg_host *h, const char *part) {
    char dir[256], p[330];
    if (h->path(TG_PATH_KIND_FILES, part, dir, sizeof dir) < 0) return NULL;
    snprintf(p, sizeof p, "%s/%s.so", dir, part);
    return dlopen(p, RTLD_NOW | RTLD_NOLOAD);      /* it stays loaded for as long as this program runs */
}

int kept_file(const tg_host *h, const char *part, const char *name, char *out, int n) {
    const char *const from[] = { NULL, part };
    char dir[256];
    for (int i = 0; i < 2; i++) {
        if (h->path(TG_PATH_KIND_DATA, from[i], dir, sizeof dir) < 0) continue;
        if (snprintf(out, (size_t)n, "%s/%s", dir, name) < n && access(out, R_OK) == 0) return 1;
    }
    return 0;
}
